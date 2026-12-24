//! Prompt Log (Python's `modules/promptlog.py`): browse, search and delete command history.
//!
//! The sources are the fish, bash and zsh histories, PowerShell's on Windows, and everything the Dashboard
//! launched; `lum_core::history` reads and writes them. Pinned commands (`data/promptlog.json`) stay at the top of
//! every list. Each row shows when the command ran, where the history keeps that. "Save to Dashboard" turns a
//! command into a dashboard item that runs it in a terminal.
//!
//! Files are read and written on a thread of their own, so a long history never holds up the UI.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{Align, Id, Layout, Rect, Sense, Ui, pos2, vec2};
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use lum_core::actions::Action;
use lum_core::history::{self, Entry, Kind, Places};
use lum_core::module::{Module, ModuleCx, StartError};
use serde_json::{Map, Value, json};

use crate::dialog::{AskDialog, Icon, Outcome};
use crate::fonts::Weight;
use crate::module::Reply;
use crate::panel::{FloatingPanel, Geometry};
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::{Button, Checkbox, Combo, TextInput, list, menu};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule, paint};

pub const TITLE: &str = "Prompt Log";
pub const SEARCH_HINT: &str = "🔍  Search commands…";
pub const HINT: &str = "Pinned commands stay at the top of every list. Shows your fish, bash and zsh history and \
                        what Luminescent launched.";
pub const COPY: &str = "Copy";
pub const RUN: &str = "Run in a terminal";
pub const PIN: &str = "📌 Pin / unpin";
pub const TO_DASHBOARD: &str = "Save to Dashboard…";
pub const DELETE: &str = "Delete selected…";
pub const CLEAR: &str = "Clear all…";
/// More rows than this is more than anyone scrolls through; the search finds the rest.
const MOST_SHOWN: usize = 3000;
const ROW: f32 = 26.0;
/// How far Page Up and Page Down go.
const PAGE: i32 = 10;

/// A source as read on the loading thread.
#[derive(Debug)]
struct Loaded {
    serial: u64,
    sources: Vec<(String, PathBuf)>,
    path: PathBuf,
    entries: Vec<Entry>,
    /// When each entry ran, as its row shows it.
    whens: Vec<String>,
    pins: Vec<String>,
}

#[derive(Debug)]
enum Cmd {
    Toggle,
    Terminal,
    Loaded(Box<Loaded>),
    WriteFailed(String),
}

/// A board's boxes that take items, as (id, title).
type Boxes = Vec<(String, String)>;

/// A row of the list: a pinned command (no index) or an entry of the file.
#[derive(Debug, Clone)]
struct Row {
    index: Option<usize>,
    command: String,
    text: String,
}

enum Ask {
    Message(AskDialog),
    /// The entries to delete, and the pinned commands to unpin with them.
    Delete(AskDialog, BTreeSet<usize>, Vec<String>),
    Run(AskDialog, String),
    Clear(AskDialog),
    Box(AskDialog, Vec<(String, String)>, String),
    /// The name for a new item, the box it goes in (`None`: a new "Commands" box) and that box's title.
    Name(AskDialog, Option<String>, String, String),
}

/// What Enter and a double-click do (`promptlog.enter_action`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnEnter {
    Copy,
    CopyClose,
    Run,
}

impl OnEnter {
    fn from_setting(id: &str) -> OnEnter {
        match id {
            "copy_close" => OnEnter::CopyClose,
            "run" => OnEnter::Run,
            _ => OnEnter::Copy,
        }
    }

    fn hint(self) -> &'static str {
        match self {
            OnEnter::Copy => "Enter or a double-click copies, Ctrl+Enter runs, Del deletes, Ctrl+P pins.",
            OnEnter::CopyClose => {
                "Enter or a double-click copies and closes, Ctrl+Enter runs, Del deletes, Ctrl+P pins."
            }
            OnEnter::Run => "Enter or a double-click runs, Ctrl+C copies, Del deletes, Ctrl+P pins.",
        }
    }
}

enum Act {
    Source(usize),
    /// Enter or a double-click.
    Enter,
    Fill,
    Copy(Vec<String>),
    Run(String),
    RunSelected,
    Pin(Vec<String>),
    PinSelected,
    Dashboard(String),
    DashboardSelected,
    Delete,
    Clear,
}

pub struct PromptLogModule {
    services: Services,
    inbox: Inbox<Cmd>,
    places: Places,
    pins_path: PathBuf,
    panel: Option<FloatingPanel>,
    dedupe_setting: bool,
    terminal: String,
    confirm_run: bool,
    on_enter: OnEnter,
    sources: Vec<(String, PathBuf)>,
    source: usize,
    path: PathBuf,
    entries: Vec<Entry>,
    whens: Vec<String>,
    pins: Vec<String>,
    dedupe: bool,
    search: String,
    rows: Vec<Row>,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    /// The row the arrow keys go on from.
    at: Option<usize>,
    /// The arrow keys moved there: the list scrolls to it.
    show_row: Option<usize>,
    count: String,
    /// Waiting for the file to be read (or written): changing it now would work on a stale list.
    busy: bool,
    serial: u64,
    ask: Option<Ask>,
    /// Waiting for the app's list of boxes, for this command.
    boxes: Option<(Receiver<Boxes>, String)>,
    focus_search: bool,
    bottom_height: f32,
}

impl std::fmt::Debug for PromptLogModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromptLogModule").field("path", &self.path).finish_non_exhaustive()
    }
}

/// How a command shows in the list: pinned ones marked, the time right-aligned, line breaks as ⏎.
fn row_text(command: &str, when: &str, pinned: bool) -> String {
    let pin = if pinned { "📌  " } else { "" };
    let when = if when.is_empty() { String::new() } else { format!("{when:>13}   ") };
    format!("{pin}{when}{}", command.replace('\n', "  ⏎ "))
}

fn base_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn load(places: &Places, pins_path: &Path, wanted: Option<PathBuf>, serial: u64) -> Loaded {
    let sources = history::sources(places);
    let path = wanted
        .filter(|w| sources.iter().any(|(_, p)| p == w))
        .or_else(|| sources.first().map(|(_, p)| p.clone()))
        .unwrap_or_default();
    let kind = history::kind_of(&path, &places.command_log);
    let entries = history::read_entries(&path, kind);
    let tz = TimeZone::system();
    let now = ZonedDateTime::now().datetime();
    let whens = entries
        .iter()
        .map(|e| history::when_text(history::entry_time(kind, &e.raw_text(), &tz), now))
        .collect();
    Loaded { serial, sources, path, entries, whens, pins: history::load_pins(pins_path) }
}

impl PromptLogModule {
    /// With `live` off (`--smoke`) it looks for histories in a home of its own inside the data folder, so a
    /// check never opens the real ones.
    pub fn new(services: &Services, live: bool) -> PromptLogModule {
        let command_log = services.data_file("command_log.txt");
        let places = if live {
            Places::from_env(&command_log)
        } else {
            Places { home: services.data_file("smoke-home"), command_log, ..Places::default() }
        };
        PromptLogModule::with_places(services, places)
    }

    /// Histories looked for in `places` (tests use a temporary home).
    pub fn with_places(services: &Services, places: Places) -> PromptLogModule {
        PromptLogModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            places,
            pins_path: services.data_file("promptlog.json"),
            panel: None,
            dedupe_setting: true,
            terminal: String::new(),
            confirm_run: true,
            on_enter: OnEnter::Copy,
            sources: Vec::new(),
            source: 0,
            path: PathBuf::new(),
            entries: Vec::new(),
            whens: Vec::new(),
            pins: Vec::new(),
            dedupe: true,
            search: String::new(),
            rows: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            at: None,
            show_row: None,
            count: String::new(),
            busy: false,
            serial: 0,
            ask: None,
            boxes: None,
            focus_search: false,
            bottom_height: 110.0,
        }
    }

    pub fn is_open(&self) -> bool {
        self.panel.as_ref().is_some_and(FloatingPanel::is_open)
    }

    /// The rows' texts, top to bottom.
    pub fn rows(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.text.clone()).collect()
    }

    /// The line under the list ("12 shown · 40 in .bash_history", or what was just copied).
    pub fn count(&self) -> &str {
        &self.count
    }

    /// The commands selected, top to bottom.
    pub fn selected(&self) -> Vec<String> {
        self.selected_commands()
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// The history shown.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn toggle(&mut self, ctx: &egui::Context) {
        if self.is_open() {
            if let Some(panel) = &mut self.panel {
                panel.close();
            }
            return;
        }
        if self.panel.is_none() {
            let screens = crate::window::screens();
            let screen = crate::window::cursor_screen(&screens)
                .and_then(|i| screens.get(i).cloned())
                .unwrap_or_else(|| crate::window::fallback_screen(ctx));
            let at = crate::panel::centred_on(vec2(760.0, 560.0), screen.work);
            let mut panel =
                FloatingPanel::new("promptlog", TITLE, Geometry { x: at.x, y: at.y, w: 760.0, h: 560.0 })
                    .min_size(vec2(520.0, 360.0))
                    .drag_needs_edit_mode(false);
            panel.opacity = 0.97;
            self.panel = Some(panel);
            self.dedupe = self.dedupe_setting;
        }
        // the list of sources is looked at again each time, in case a shell made its history since
        let wanted = (!self.path.as_os_str().is_empty()).then(|| self.path.clone());
        self.reload(wanted);
        if let Some(panel) = &mut self.panel {
            panel.open();
        }
        self.focus_search = true;
    }

    fn reload(&mut self, wanted: Option<PathBuf>) {
        self.serial += 1;
        self.busy = true;
        let (places, pins_path, serial) = (self.places.clone(), self.pins_path.clone(), self.serial);
        self.on_thread("promptlog-read", move |inbox| {
            inbox.push(Cmd::Loaded(Box::new(load(&places, &pins_path, wanted, serial))));
        });
    }

    fn on_thread(&self, name: &str, work: impl FnOnce(Inbox<Cmd>) + Send + 'static) {
        let inbox = self.inbox.clone();
        if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(move || work(inbox)) {
            tracing::warn!("could not start {name}: {e}");
        }
    }

    fn loaded(&mut self, loaded: Loaded) {
        if loaded.serial != self.serial {
            return;
        }
        self.busy = false;
        self.source = loaded.sources.iter().position(|(_, p)| *p == loaded.path).unwrap_or(0);
        self.sources = loaded.sources;
        self.path = loaded.path;
        self.entries = loaded.entries;
        self.whens = loaded.whens;
        self.pins = loaded.pins;
        self.fill();
    }

    fn fill(&mut self) {
        let query = self.search.trim().to_lowercase();
        let matches = |c: &str| query.is_empty() || c.to_lowercase().contains(&query);
        let mut rows: Vec<Row> = self
            .pins
            .iter()
            .filter(|c| matches(c))
            .map(|c| Row { index: None, command: c.clone(), text: row_text(c, "", true) })
            .collect();
        let mut seen: HashSet<&str> =
            if self.dedupe { self.pins.iter().map(String::as_str).collect() } else { HashSet::new() };
        let mut shown = 0;
        for (i, entry) in self.entries.iter().enumerate().rev() {
            let command = entry.command.as_str();
            if self.dedupe && !seen.insert(command) {
                continue;
            }
            if !matches(command) {
                continue;
            }
            let when = self.whens.get(i).map_or("", String::as_str);
            rows.push(Row {
                index: Some(i),
                command: command.to_owned(),
                text: row_text(command, when, false),
            });
            shown += 1;
            if shown >= MOST_SHOWN {
                break;
            }
        }
        self.count = format!("{shown} shown · {} in {}", self.entries.len(), base_name(&self.path));
        self.rows = rows;
        self.selected.clear();
        // what was searched for is ready for Enter
        let first = (!query.is_empty() && !self.rows.is_empty()).then_some(0);
        self.selected.extend(first);
        (self.anchor, self.at) = (first, first);
    }

    /// Selects these commands again after the list was made anew.
    fn reselect(&mut self, commands: &[String]) {
        let again: BTreeSet<usize> =
            (0..self.rows.len()).filter(|&i| commands.contains(&self.rows[i].command)).collect();
        if let Some(&first) = again.first() {
            self.selected = again;
            (self.anchor, self.at, self.show_row) = (Some(first), Some(first), Some(first));
        }
    }

    /// The arrow keys: `by` rows from the last one, with Shift taking the rows on the way along.
    fn step(&mut self, by: i32, extend: bool) {
        let Some(last) = self.rows.len().checked_sub(1) else { return };
        let to = match self.at {
            Some(at) => at.saturating_add_signed(by as isize).min(last),
            None => 0,
        };
        let from = self.anchor.filter(|_| extend).unwrap_or(to);
        self.selected = (from.min(to)..=from.max(to)).collect();
        (self.anchor, self.at, self.show_row) = (Some(from), Some(to), Some(to));
    }

    /// The keys of the list, which work while the search box has the keyboard: that is where it is on opening.
    fn keys(&mut self, ui: &Ui, search_id: Id, acts: &mut Vec<Act>) {
        use egui::{Key, Modifiers};
        let focused = ui.memory(|m| m.focused());
        // Enter on a button is that button's, and the arrows in an open list are the list's
        if self.ask.is_some() || focused.is_some_and(|f| f != search_id) || egui::Popup::is_any_open(ui.ctx())
        {
            return;
        }
        // Del and Ctrl+C are the search box's while there is text for them
        let caret = focused.and_then(|id| egui::TextEdit::load_state(ui.ctx(), id));
        let caret = caret.and_then(|s| s.cursor.char_range());
        let marked = caret.is_some_and(|c| !c.is_empty());
        let at_end = caret.is_none_or(|c| c.primary.index.0 >= self.search.chars().count());
        let any = !self.selected.is_empty();
        let steps = ui.input_mut(|i| {
            let mut steps = Vec::new();
            // with Shift first: a plain arrow would take those too
            for extend in [true, false] {
                let with = if extend { Modifiers::SHIFT } else { Modifiers::NONE };
                for (key, by) in
                    [(Key::ArrowUp, -1), (Key::ArrowDown, 1), (Key::PageUp, -PAGE), (Key::PageDown, PAGE)]
                {
                    while i.consume_key(with, key) {
                        steps.push((by, extend));
                    }
                }
            }
            if any && i.consume_key(Modifiers::COMMAND, Key::Enter) {
                acts.push(Act::RunSelected);
            }
            // also without a row: the box would give the keyboard away
            if i.consume_key(Modifiers::NONE, Key::Enter) && any {
                acts.push(Act::Enter);
            }
            if any && i.consume_key(Modifiers::COMMAND, Key::P) {
                acts.push(Act::PinSelected);
            }
            if any && !marked && at_end && i.consume_key(Modifiers::NONE, Key::Delete) {
                acts.push(Act::Delete);
            }
            if any && !marked && i.events.contains(&egui::Event::Copy) {
                i.events.retain(|e| *e != egui::Event::Copy);
                acts.push(Act::Copy(self.selected_commands()));
            }
            steps
        });
        for (by, extend) in steps {
            self.step(by, extend);
        }
    }

    fn selected_commands(&self) -> Vec<String> {
        self.selected.iter().filter_map(|&i| self.rows.get(i)).map(|r| r.command.clone()).collect()
    }

    fn tell(&mut self, title: &str, text: &str) {
        self.ask =
            Some(Ask::Message(AskDialog::message(Id::unique("promptlog-tell"), title, text, Icon::None)));
    }

    /// The one selected command, or a word that one is needed.
    fn one(&mut self, what: &str) -> Option<String> {
        let chosen = self.selected_commands();
        if chosen.len() == 1 {
            chosen.into_iter().next()
        } else {
            self.tell(what, "Select one command.");
            None
        }
    }

    fn copy(&mut self, commands: Vec<String>) {
        if commands.is_empty() {
            return;
        }
        let n = commands.len();
        crate::tools::clip::copy(commands.join("\n"));
        self.count = if n == 1 { "Copied.".to_owned() } else { format!("Copied {n} commands.") };
    }

    fn ask_run(&mut self, command: String) {
        if !self.confirm_run {
            self.run(&command);
            return;
        }
        let mut shown: String = command.chars().take(600).collect();
        if shown.len() < command.len() {
            shown.push('…');
        }
        let text = format!("Run this in a terminal?\n\n{shown}");
        let id = Id::unique("promptlog-ask-run");
        let dialog = AskDialog::confirm(id, "Run", &text, "Run", "Cancel", false);
        self.ask = Some(Ask::Run(dialog, command));
    }

    /// Runs a command of the history shown, or only opens a terminal when it is empty.
    fn run(&mut self, command: &str) {
        let home = lum_core::paths::user_home();
        let started = if command.is_empty() {
            lum_platform::runner::open_terminal(&home, "", "", &self.terminal)
        } else {
            let shell = match history::kind_of(&self.path, &self.places.command_log) {
                kind @ (Kind::Fish | Kind::Bash | Kind::Zsh) => kind.name(),
                Kind::PowerShell | Kind::Log => "",
            };
            lum_platform::runner::open_terminal_in(shell, &home, command, &self.terminal)
        };
        if let Err(e) = started {
            self.ask = Some(Ask::Message(AskDialog::error(Id::unique("promptlog-run"), "Run", &e)));
        }
    }

    fn toggle_pins(&mut self, commands: Vec<String>) {
        if commands.is_empty() {
            return;
        }
        let selected = self.selected_commands();
        for c in commands {
            if let Some(at) = self.pins.iter().position(|p| *p == c) {
                self.pins.remove(at);
            } else {
                self.pins.push(c);
            }
        }
        let (path, pins) = (self.pins_path.clone(), self.pins.clone());
        let services = self.services.clone();
        self.on_thread("promptlog-pins", move |_| {
            if let Err(e) = history::save_pins(&path, &pins) {
                let text = format!("Could not save the pins: {e}");
                services.send(Request::Notify { title: TITLE.into(), text, ms: 4000 });
            }
        });
        self.fill();
        self.reselect(&selected);
    }

    /// The entries to delete: the selected rows, and with "Hide repeats" on every copy of a selected command. A pinned
    /// row stands for all of its copies, which are hidden behind it.
    fn to_drop(&self) -> BTreeSet<usize> {
        let chosen: Vec<&Row> = self.selected.iter().filter_map(|&i| self.rows.get(i)).collect();
        let commands: HashSet<&str> =
            chosen.iter().filter(|r| self.dedupe || r.index.is_none()).map(|r| r.command.as_str()).collect();
        let copies = self.entries.iter().enumerate().filter(|(_, e)| commands.contains(e.command.as_str()));
        copies.map(|(i, _)| i).chain(chosen.iter().filter_map(|r| r.index)).collect()
    }

    /// The selected commands that are pinned rows.
    fn pinned_selected(&self) -> Vec<String> {
        let rows = self.selected.iter().filter_map(|&i| self.rows.get(i));
        rows.filter(|r| r.index.is_none()).map(|r| r.command.clone()).collect()
    }

    fn delete(&mut self) {
        let (drop, pinned) = (self.to_drop(), self.pinned_selected());
        if (drop.is_empty() && pinned.is_empty()) || self.busy {
            return;
        }
        let n = drop.len();
        let mut text =
            format!("Delete {n} entr{} from {}?", if n == 1 { "y" } else { "ies" }, base_name(&self.path));
        let yes = if pinned.is_empty() { "Delete" } else { "Delete and unpin" };
        if !pinned.is_empty() {
            let them = if pinned.len() == 1 { "command is" } else { "commands are" };
            text.push_str(&format!(" {} pinned {them} unpinned too.", pinned.len()));
        }
        let dialog = AskDialog::confirm(Id::unique("promptlog-delete"), "Delete", &text, yes, "Cancel", true);
        self.ask = Some(Ask::Delete(dialog, drop, pinned));
    }

    fn clear(&mut self) {
        if self.entries.is_empty() || self.busy {
            return;
        }
        let text = format!(
            "Delete all {} commands in {}? This cannot be undone.",
            self.entries.len(),
            base_name(&self.path)
        );
        let dialog = AskDialog::confirm(
            Id::unique("promptlog-clear"),
            "Clear all",
            &text,
            "Clear all",
            "Cancel",
            true,
        );
        self.ask = Some(Ask::Clear(dialog));
    }

    /// Takes these entries out of the file (`None`: all of them) and saves the pins, then reads both again.
    fn write(&mut self, drop: Option<Vec<(usize, Vec<u8>)>>) {
        self.serial += 1;
        self.busy = true;
        let (places, pins_path, serial, path) =
            (self.places.clone(), self.pins_path.clone(), self.serial, self.path.clone());
        let pins = self.pins.clone();
        self.on_thread("promptlog-write", move |inbox| {
            if history::load_pins(&pins_path) != pins
                && let Err(e) = history::save_pins(&pins_path, &pins)
            {
                tracing::warn!("could not save the pins: {e}");
            }
            let kind = history::kind_of(&path, &places.command_log);
            let written = match &drop {
                Some(drop) if drop.is_empty() => Ok(()),
                Some(drop) => history::delete_entries(&path, kind, drop),
                None => history::write_entries(&path, &[]),
            };
            if let Err(e) = written {
                inbox.push(Cmd::WriteFailed(e.to_string()));
            }
            inbox.push(Cmd::Loaded(Box::new(load(&places, &pins_path, Some(path), serial))));
        });
    }

    /// "Save to Dashboard…" starts by asking the app which boxes there are.
    fn save_to_dashboard(&mut self, command: String) {
        let (reply, answer) = Reply::new();
        self.services.send(Request::DashboardBoxes(reply));
        self.boxes = Some((answer, command));
    }

    fn boxes_arrived(&mut self, ctx: &egui::Context) {
        let Some((answer, command)) = self.boxes.take() else { return };
        let boxes = match answer.try_recv() {
            Ok(boxes) => boxes,
            Err(TryRecvError::Empty) => {
                self.boxes = Some((answer, command));
                ctx.request_repaint();
                return;
            }
            Err(TryRecvError::Disconnected) => return,
        };
        match boxes.len() {
            0 => self.ask_name(None, "Commands".into(), command),
            1 => {
                let (id, title) = boxes.into_iter().next().expect("there is one box");
                self.ask_name(Some(id), title, command);
            }
            _ => {
                let titles: Vec<&str> = boxes.iter().map(|(_, t)| t.as_str()).collect();
                let dialog = AskDialog::ask_choice(
                    Id::unique("promptlog-box"),
                    TO_DASHBOARD_TITLE,
                    "Which box?",
                    &titles,
                );
                self.ask = Some(Ask::Box(dialog, boxes, command));
            }
        }
    }

    fn ask_name(&mut self, tab: Option<String>, title: String, command: String) {
        let dialog = AskDialog::ask_text(
            Id::unique("promptlog-name"),
            TO_DASHBOARD_TITLE,
            "Name:",
            &first_line(&command),
        );
        self.ask = Some(Ask::Name(dialog, tab, title, command));
    }

    fn add_to_dashboard(&mut self, tab: Option<String>, title: &str, name: &str, command: &str) {
        let name = if name.trim().is_empty() { first_line(command) } else { name.trim().to_owned() };
        let mut item = Map::new();
        item.insert("kind".into(), json!("item"));
        item.insert("name".into(), json!(name));
        item.insert("path".into(), json!(command.trim()));
        item.insert("terminal".into(), Value::Bool(true));
        self.services.send(Request::DashboardAdd { tab, item });
        let text = format!("Added “{name}” to {title}.");
        self.services.send(Request::Notify { title: TITLE.into(), text, ms: 4000 });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(ask) = self.ask.take() else { return };
        // back to the keys once it is answered
        self.focus_search = true;
        self.ask = match ask {
            Ask::Message(mut dialog) => (dialog.show(ctx) == Outcome::Open).then_some(Ask::Message(dialog)),
            Ask::Run(mut dialog, command) => match dialog.show(ctx) {
                Outcome::Open => Some(Ask::Run(dialog, command)),
                Outcome::Accepted(_) => {
                    self.run(&command);
                    self.ask.take()
                }
                Outcome::Cancelled => None,
            },
            Ask::Delete(mut dialog, drop, pinned) => match dialog.show(ctx) {
                Outcome::Open => Some(Ask::Delete(dialog, drop, pinned)),
                Outcome::Accepted(_) => {
                    self.pins.retain(|p| !pinned.contains(p));
                    let drop = drop.iter().filter_map(|&i| Some((i, self.entries.get(i)?.raw.clone())));
                    self.write(Some(drop.collect()));
                    None
                }
                Outcome::Cancelled => None,
            },
            Ask::Clear(mut dialog) => match dialog.show(ctx) {
                Outcome::Open => Some(Ask::Clear(dialog)),
                Outcome::Accepted(_) => {
                    self.write(None);
                    None
                }
                Outcome::Cancelled => None,
            },
            Ask::Box(mut dialog, boxes, command) => match dialog.show(ctx) {
                Outcome::Open => Some(Ask::Box(dialog, boxes, command)),
                Outcome::Accepted(_) => {
                    let chosen = dialog.chosen().to_owned();
                    if let Some((id, title)) = boxes.into_iter().find(|(_, t)| *t == chosen) {
                        self.ask_name(Some(id), title, command);
                    }
                    self.ask.take()
                }
                Outcome::Cancelled => None,
            },
            Ask::Name(mut dialog, tab, title, command) => match dialog.show(ctx) {
                Outcome::Open => Some(Ask::Name(dialog, tab, title, command)),
                Outcome::Accepted(_) => {
                    let name = dialog.text().to_owned();
                    self.add_to_dashboard(tab, &title, &name, &command);
                    None
                }
                Outcome::Cancelled => None,
            },
        };
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Source(i) => {
                if let Some((_, path)) = self.sources.get(i) {
                    let path = path.clone();
                    self.reload(Some(path));
                }
            }
            Act::Enter => match self.on_enter {
                OnEnter::Copy => self.copy(self.selected_commands()),
                OnEnter::CopyClose => {
                    self.copy(self.selected_commands());
                    let text = self.count.clone();
                    self.services.send(Request::Notify { title: TITLE.into(), text, ms: 1500 });
                    if let Some(panel) = &mut self.panel {
                        panel.close();
                    }
                }
                OnEnter::Run => self.act(Act::RunSelected),
            },
            Act::Fill => self.fill(),
            Act::Copy(commands) => self.copy(commands),
            Act::Run(command) => self.ask_run(command),
            Act::RunSelected => {
                if let Some(command) = self.one("Run") {
                    self.ask_run(command);
                }
            }
            Act::Pin(commands) => self.toggle_pins(commands),
            Act::PinSelected => self.toggle_pins(self.selected_commands()),
            Act::Dashboard(command) => self.save_to_dashboard(command),
            Act::DashboardSelected => {
                if let Some(command) = self.one(TO_DASHBOARD_TITLE) {
                    self.save_to_dashboard(command);
                }
            }
            Act::Delete => self.delete(),
            Act::Clear => self.clear(),
        }
    }

    /// A click on row `i`: on its own, with Ctrl to add or take it away, with Shift to reach it from the last.
    fn click(&mut self, i: usize, modifiers: egui::Modifiers) {
        if modifiers.shift
            && let Some(anchor) = self.anchor
        {
            self.selected = (anchor.min(i)..=anchor.max(i)).collect();
            self.at = Some(i);
            return;
        }
        if modifiers.command {
            if !self.selected.remove(&i) {
                self.selected.insert(i);
            }
        } else {
            self.selected = BTreeSet::from([i]);
        }
        (self.anchor, self.at) = (Some(i), Some(i));
    }

    fn body(&mut self, ui: &mut Ui, tokens: &Tokens, acts: &mut Vec<Act>) {
        let rect = ui.max_rect();
        let inner = Rect::from_min_max(rect.min + vec2(12.0, 10.0), rect.max - vec2(12.0, 12.0));
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        let width = ui.available_width();

        ui.horizontal(|ui| {
            let names: Vec<&str> = self.sources.iter().map(|(n, _)| n.as_str()).collect();
            let mut source = self.source;
            let check_width = 130.0;
            ui.add(
                Combo::new(Id::unique("promptlog-source"), &mut source, &names)
                    .width(width - check_width - 8.0),
            );
            if source != self.source {
                self.source = source;
                acts.push(Act::Source(source));
            }
            let before = self.dedupe;
            ui.add(Checkbox::new(&mut self.dedupe, "Hide repeats"));
            if self.dedupe != before {
                acts.push(Act::Fill);
            }
        });
        let search_id = Id::unique("promptlog-search");
        self.keys(ui, search_id, acts);
        let before = self.search.clone();
        ui.add(TextInput::new(&mut self.search).search().hint(SEARCH_HINT).width(width).id(search_id));
        if self.focus_search && self.ask.is_none() {
            ui.memory_mut(|m| m.request_focus(search_id));
            self.focus_search = false;
        }
        if self.search != before {
            acts.push(Act::Fill);
        }

        let list_height = (ui.available_height() - self.bottom_height).max(ROW * 2.0);
        list::list_frame(ui, |ui| {
            ui.set_min_height(list_height - 6.0);
            self.list(ui, tokens, list_height - 6.0, acts);
        });

        let top = ui.cursor().min.y;
        ui.add(Text::new(self.count.as_str()).px(11.0).tone(Tone::Muted));
        ui.horizontal_wrapped(|ui| {
            let buttons = [
                (COPY, false),
                (RUN, false),
                (PIN, false),
                (TO_DASHBOARD, false),
                (DELETE, true),
                (CLEAR, true),
            ];
            for (label, danger) in buttons {
                let button = if danger { Button::danger(label) } else { Button::new(label) };
                if ui.add(button).clicked() {
                    acts.push(match label {
                        COPY => Act::Copy(self.selected_commands()),
                        RUN => Act::RunSelected,
                        PIN => Act::PinSelected,
                        TO_DASHBOARD => Act::DashboardSelected,
                        DELETE => Act::Delete,
                        _ => Act::Clear,
                    });
                }
            }
        });
        ui.add(Text::new(format!("{} {HINT}", self.on_enter.hint())).px(11.0).tone(Tone::Help).wrap());
        let used = ui.min_rect().max.y - top + 8.0;
        if (used - self.bottom_height).abs() > 0.5 {
            self.bottom_height = used;
            ui.ctx().request_repaint();
        }
    }

    fn list(&mut self, ui: &mut Ui, tokens: &Tokens, height: f32, acts: &mut Vec<Act>) {
        let font = tokens.font(12.0, Weight::Regular, true);
        let modifiers = ui.input(|i| i.modifiers);
        let mut clicked = None;
        let mut menu_on = None;
        let show = self.show_row.take();
        let rows = &self.rows;
        let selected = &self.selected;
        let pins = &self.pins;
        let id = Id::unique("promptlog-list");
        list::virtual_list_at(ui, id, rows.len(), ROW, height, show, |ui, i| {
            let row = &rows[i];
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
            let on = selected.contains(&i);
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &row.text));
            let colour = tokens.p.text_primary;
            let galley = ui.painter().layout_no_wrap(row.text.clone(), font.clone(), colour);
            if ui.is_rect_visible(rect) {
                let role = if on {
                    Some(Role::PrimaryMuted)
                } else if response.hovered() {
                    Some(Role::BgCardHover)
                } else {
                    None
                };
                if let Some(role) = role {
                    paint::fill(ui.painter(), rect, tokens.rs(), tokens, role, 1.0);
                }
                let at = pos2(rect.min.x + 8.0, rect.center().y - galley.size().y / 2.0);
                ui.painter().with_clip_rect(rect.shrink2(vec2(8.0, 0.0))).galley(at, galley, colour);
            }
            if response.clicked() || response.secondary_clicked() {
                clicked = Some((i, response.secondary_clicked()));
            }
            if response.double_clicked() {
                acts.push(Act::Enter);
            }
            response.context_menu(|ui| {
                menu_on = Some(i);
                let command = &row.command;
                if menu::item(ui, COPY).clicked() {
                    acts.push(Act::Copy(vec![command.clone()]));
                }
                if menu::item(ui, RUN).clicked() {
                    acts.push(Act::Run(command.clone()));
                }
                let pin = if pins.contains(command) { "Unpin" } else { "📌  Pin to the top" };
                if menu::item(ui, pin).clicked() {
                    acts.push(Act::Pin(vec![command.clone()]));
                }
                if menu::item(ui, TO_DASHBOARD).clicked() {
                    acts.push(Act::Dashboard(command.clone()));
                }
            });
            let tip: String = row.command.chars().take(2000).collect();
            response.on_hover_text(tip)
        });
        if let Some((i, right)) = clicked {
            // a right click keeps a selection it lands in, so the menu can act on it
            if !(right && self.selected.contains(&i)) {
                self.click(i, if right { egui::Modifiers::NONE } else { modifiers });
            }
        }
        let _ = menu_on;
    }
}

const TO_DASHBOARD_TITLE: &str = "Save to Dashboard";

/// The first line of a command, at most 40 characters: the name it gets on the Dashboard unless one is typed.
fn first_line(command: &str) -> String {
    let trimmed = command.trim();
    let first = if trimmed.is_empty() { command } else { trimmed.lines().next().unwrap_or("") };
    first.chars().take(40).collect()
}

impl Module for PromptLogModule {
    fn key(&self) -> &'static str {
        "promptlog"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.apply_settings(cx)
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.panel = None;
        self.ask = None;
        self.boxes = None;
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.dedupe_setting = cx.settings.get_bool("promptlog.dedupe", true);
        self.confirm_run = cx.settings.get_bool("promptlog.confirm_run", true);
        self.on_enter =
            OnEnter::from_setting(cx.settings.get_str("promptlog.enter_action").unwrap_or_default());
        self.terminal = cx.settings.get_str("dashboard.terminal").unwrap_or_default().to_owned();
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("open", "Prompt Log (command history)", || Cmd::Toggle),
            self.inbox.action("terminal", "Open a Luminescent terminal", || Cmd::Terminal),
        ]
    }
}

impl UiModule for PromptLogModule {
    fn binds(&self) -> Vec<Bind> {
        vec![Bind { setting: "hotkey", id: "open", label: "prompt log" }]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "open" {
            self.inbox.push(Cmd::Toggle);
        }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Toggle => self.toggle(cx.ctx),
                Cmd::Terminal => self.run(""),
                Cmd::Loaded(loaded) => self.loaded(*loaded),
                Cmd::WriteFailed(e) => {
                    let text = format!("Could not write the file:\n{e}");
                    self.ask =
                        Some(Ask::Message(AskDialog::error(Id::unique("promptlog-write"), TITLE, &text)));
                }
            }
        }
        self.boxes_arrived(cx.ctx);

        let Some(mut panel) = self.panel.take() else { return };
        if !panel.is_open() {
            self.panel = Some(panel);
            return;
        }
        let tokens = Tokens::of(cx.ctx);
        let mut acts = Vec::new();
        let response = panel.show(cx.ctx, |ui| {
            self.body(ui, &tokens, &mut acts);
            self.dialogs(ui.ctx());
        });
        if response.escape && self.ask.is_none() {
            panel.close();
        }
        self.panel = Some(panel);
        for act in acts {
            self.act(act);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_like_python() {
        assert_eq!(row_text("ls -la", "", false), "ls -la");
        assert_eq!(row_text("ls", "14:05", false), "        14:05   ls");
        assert_eq!(row_text("for x\ndo y", "", true), "📌  for x  ⏎ do y");
        assert_eq!(first_line("  echo one\necho two  "), "echo one");
        assert_eq!(first_line(&"x".repeat(50)).len(), 40);
    }

    #[test]
    fn the_glyphs_are_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        for mono in [false, true] {
            let font = crate::fonts::font(12.0, Weight::Regular, mono);
            for glyph in ['📌', '⏎', '🔍', '…', '·', '“', '”'] {
                assert!(ctx.fonts_mut(|f| f.has_glyph(&font, glyph)), "{glyph} is missing (mono {mono})");
            }
        }
    }
}
