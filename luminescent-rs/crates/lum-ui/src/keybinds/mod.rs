//! Keybinds (Python's `modules/keybinds.py`): every keybind on the system in one searchable list.
//!
//! Hyprland's own binds (from your config, with what they really do: "SUPER + G → Open BROWSER: zen-browser")
//! and Luminescent's hotkeys, with clashes marked. Double-click a Hyprland bind to open its line in an editor,
//! or a Luminescent one to jump to its settings. Hyprland binds can be re-keyed, removed (the line is commented
//! out) or added from here; every edit keeps a backup in data/hypr-backups and is undone if Hyprland reports a
//! config error. The parsing and editing live in `lum_hypr::hyprbinds`; they run on short threads, since an edit
//! reloads Hyprland and waits for it.
//!
//! My keybinds: keys or mouse buttons (the side buttons of a Logitech mouse...) that Luminescent itself binds
//! while it runs, to open an app, run a command, use a Luminescent tool, a media shortcut (play / pause, next
//! song, next YouTube Short...) or press other keys. "Always" ones also fire while other keys are held (W to
//! walk and Ctrl to sprint in a game, then a side button for a hotbar slot). They are kept in the setting
//! `keybinds.custom`: `[{"id", "keys", "does", "value", "name", "always"}]`, registered under the owner
//! "mykeys", and on Windows they go through the same keyboard hook as every other hotkey.

mod dialog;
mod map;
mod run;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{Align, Id, Key, Layout, Rect, Sense, Ui, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::settings::Settings;
use lum_core::settings::schema::{FieldType, Schema};
use lum_hypr::hyprbinds::{self, Bind as HyprBind, OwnBind, Places};
use lum_platform::hotkeys::{Os, keys, normalize, pretty};
use serde_json::{Map, Value};

pub use dialog::{ALWAYS, HINT as KEYS_HINT, KeysDialog, MOUSE_PAD};

use crate::dialog::{AskDialog, Icon, Outcome};
use crate::fonts::Weight;
use crate::module::{CustomBind, HotkeyRow, MY_KEYS, Reply};
use crate::panel::{FloatingPanel, Geometry};
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::{Button, Combo, EmptyState, IconButton, IconShape, TextInput, list, menu, tip};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule, paint};

pub const KEY: &str = "keybinds";
pub const TITLE: &str = "Keybinds";
pub const SEARCH_HINT: &str = "🔍  Search keys, actions, commands…";
// the fonts have no ＋, so a plain plus it is
pub const NEW: &str = "+  New keybind";
pub const ADD: &str = "Add to Hyprland config…";
pub const EDIT: &str = "Edit…";
pub const TEST: &str = "Test";
pub const OPEN: &str = "Open in editor";
pub const REMOVE: &str = "Remove…";
pub const HINT: &str = "✎ edits a bind (its keys, and what it does or runs), ✕ removes it. New keybind works while \
                        Luminescent runs and can use any mouse button; Add to Hyprland config writes the bind into \
                        your config file. Red rows share their keys with another bind. Double-click opens a bind's \
                        line in your config, and the keyboard works too: ↑ ↓, Enter opens, F2 edits, Delete removes.";
pub const HINT_NO_HYPR: &str =
    "Every Luminescent hotkey. ✎ edits it, ✕ turns it off; red rows share their keys.";

pub const FILTERS: [(&str, &str); 5] = [
    ("all", "All keybinds"),
    ("mine", "My keybinds"),
    ("hyprland", "Hyprland (your config)"),
    ("luminescent", "Luminescent"),
    ("conflicts", "Clashes only"),
];
pub const DOES: [(&str, &str); 5] = [
    ("app", "Open an app"),
    ("command", "Run a command"),
    ("tool", "Use a Luminescent tool"),
    ("shortcut", "Media & shortcuts"),
    ("keys", "Press other keys"),
];
pub const SHORTCUTS: [(&str, &str); 13] = [
    ("play_pause", "Play / pause"),
    ("next", "Next song"),
    ("previous", "Previous song"),
    ("stop", "Stop playing"),
    ("forward", "Skip forward 10 s"),
    ("back", "Skip back 10 s"),
    ("short_next", "Next video (YouTube Shorts, TikTok, Reels)"),
    ("short_prev", "Previous video (YouTube Shorts, TikTok, Reels)"),
    ("fullscreen", "Video full screen on / off"),
    ("vol_up", "Volume up 5 %"),
    ("vol_down", "Volume down 5 %"),
    ("mute", "Mute on / off"),
    ("mic", "Microphone mute on / off"),
];
/// "Change the volume" before 1.8.4.
const OLD_VOLUME: [(&str, &str); 3] = [("up", "vol_up"), ("down", "vol_down"), ("mute", "mute")];
const COLUMNS: [&str; 4] = ["Keys", "Action", "Details", "Where"];
const ROW: f32 = 26.0;
const BUTTONS_WIDTH: f32 = 60.0;

/// What the panel needs from Hyprland: the binds it reports (with the Lua registry's values), and reloading
/// the config after an edit. `lum_hypr::Hypr` is the real one; tests hand in a stand-in.
pub trait Session: hyprbinds::Hyprland + Send + Sync {
    fn binds(&self) -> Vec<Value>;
}

#[cfg(unix)]
impl Session for lum_hypr::Hypr {
    fn binds(&self) -> Vec<Value> {
        hyprbinds::runtime_binds(self)
    }
}

#[derive(Debug)]
enum Cmd {
    Toggle,
    /// The binds, and what Hyprland has to say against its config as it is.
    Loaded(u64, Vec<HyprBind>, Vec<String>),
    Edited(Result<(), String>, String),
    Apps(Vec<(String, String)>),
    /// The apps of the windows that are open.
    Classes(Vec<String>),
}

/// A row of the table: the bind it shows and its four texts.
#[derive(Debug, Clone)]
struct Shown {
    index: usize,
    cols: [String; 4],
    conflict: bool,
}

/// What a dialog was opened for.
#[derive(Debug)]
enum KeysJob {
    AddHyprland,
    AddMine,
    EditMine(Map<String, Value>),
    /// One of Luminescent's own hotkeys: the setting that holds it.
    EditOwn {
        path: String,
        bind: Box<HyprBind>,
    },
    EditHyprland {
        bind: Box<HyprBind>,
        command: String,
    },
}

/// A yes / no question and what a yes does.
#[derive(Debug)]
enum Then {
    AddHyprland {
        keys: String,
        command: String,
    },
    EditHyprland {
        bind: Box<HyprBind>,
        /// `None`: as they are.
        keys: Option<String>,
        command: Option<String>,
        ok: String,
    },
    RemoveMine {
        id: String,
        keys: String,
    },
    TurnOff {
        path: String,
        keys: String,
    },
    RemoveHyprland(Box<HyprBind>),
    /// Just an OK, then open the bind (its file or its settings).
    Open(Box<HyprBind>),
}

#[derive(Debug)]
enum Ask {
    Message(AskDialog),
    Confirm(AskDialog, Then),
    Keys(Box<KeysDialog>, KeysJob),
    /// What was wrong with the keys dialog's answer; it shows again after OK.
    KeysError(AskDialog, Box<KeysDialog>, KeysJob),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Fill,
    Refresh,
    Select(usize),
    Open,
    Change,
    Delete,
    AddHyprland,
    AddMine,
    Sort(usize),
    Test,
    ShowAll,
    CopyKeys,
    CopyDetails,
}

/// What the app answered about its hotkeys and actions.
type Answers = (Receiver<Vec<HotkeyRow>>, Receiver<Vec<(String, String)>>);

pub struct KeybindsModule {
    services: Services,
    inbox: Inbox<Cmd>,
    places: Places,
    session: Option<Arc<dyn Session>>,
    command_log: PathBuf,
    panel: Option<FloatingPanel>,
    custom: Vec<Map<String, Value>>,
    rows: Vec<HyprBind>,
    config_errors: Vec<String>,
    shown: Vec<Shown>,
    selected: Option<usize>,
    hotkeys: Vec<HotkeyRow>,
    /// (owner, combo, the setting that holds it) of each Luminescent hotkey listed.
    paths: Vec<(String, String, String)>,
    tools: Vec<(String, String)>,
    search: String,
    filter: usize,
    /// The column the table is sorted by and whether it goes down; config order until a header is clicked.
    sort: Option<(usize, bool)>,
    count: String,
    answers: Option<Answers>,
    serial: u64,
    busy: bool,
    ask: Option<Ask>,
    apps: Option<Vec<(String, String)>>,
    apps_asked: bool,
    focus_search: bool,
    /// The arrows moved the selection: bring it into view.
    scroll_to_selected: bool,
    bottom_height: f32,
    /// The keyboard and mouse in place of the table (`keybinds.view`).
    as_map: bool,
    /// The modifiers the picture is of: Super, Ctrl, Alt, Shift.
    layer: [bool; 4],
    /// The free key that was clicked, for the dialog.
    new_combo: String,
}

impl std::fmt::Debug for KeybindsModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeybindsModule").field("places", &self.places).finish_non_exhaustive()
    }
}

/// Where Hyprland's config lives (`$XDG_CONFIG_HOME/hypr`).
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map_or_else(|| lum_core::paths::user_home().join(".config"), PathBuf::from);
    base.join("hypr")
}

/// "SUPER + SHIFT + G" for `super+shift+g` (one key plus modifiers), or what is wrong with the combo. Hyprland knows
/// many more keys than Luminescent has names for (`period`, `mouse_down`, `XF86Tools`), so a key we do not know goes
/// through as it was typed.
fn hypr_keys(combo: &str) -> Result<String, String> {
    let combo = normalize(combo);
    if combo.is_empty() {
        return Err("Press Record or type the keys.".into());
    }
    let parts = keys::parts(&combo);
    let single: Vec<&str> = parts.iter().copied().filter(|p| !keys::is_modifier(p)).collect();
    match single[..] {
        [] => {}
        [key] if !keys::keysym(key, Os::Linux).is_empty() => {}
        [key] if key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':')) => {
            let mods = parts.iter().filter_map(|p| keys::hypr_modifier(p));
            return Ok(mods.chain([key]).collect::<Vec<_>>().join(" + "));
        }
        [key] => return Err(format!("Hyprland has no key called {key}.")),
        _ => return Err("Use one key plus modifiers (super+shift+g).".into()),
    }
    keys::to_hyprland(&combo).into_iter().next().ok_or_else(|| "Press Record or type the keys.".into())
}

/// The keys of a Hyprland bind as the dialog shows them.
fn dialog_keys(bind: &HyprBind) -> String {
    let mods = bind.mods.iter().map(|m| if m == "SUPER" { "windows".to_owned() } else { m.to_lowercase() });
    mods.chain([bind.key.to_lowercase()]).collect::<Vec<_>>().join("+")
}

/// "SUPER + G" as [`HyprBind::combo_id`] writes it, for a press.
fn combo_of_keys(keys: &str) -> Option<(Vec<String>, String, bool)> {
    let parts: Vec<&str> = keys.split('+').map(str::trim).collect();
    let (last, mods) = parts.split_last()?;
    let mut mods: Vec<String> = mods
        .iter()
        .map(|p| {
            let upper = p.to_uppercase();
            hyprbinds::list::mod_name(&upper).map_or(upper.clone(), str::to_owned)
        })
        .collect();
    mods.sort();
    Some((mods, last.to_lowercase(), false))
}

fn text_of(entry: &Map<String, Value>, key: &str) -> String {
    entry.get(key).and_then(Value::as_str).unwrap_or("").to_owned()
}

/// "notes" for Notes' hotkeys, "general" for the launcher's.
pub fn owner_section(owner: &str) -> &str {
    match owner {
        "launcher" => "general",
        hyprbinds::WORKSPACES_OWNER => "syscontrol",
        other => other,
    }
}

/// The file and line a config error names ("binds.lua:3: ..."), or the main config file.
fn error_place(error: &str, config: &std::path::Path) -> (std::path::PathBuf, usize) {
    for word in error.split_whitespace() {
        let mut parts = word.trim_matches(|c: char| "\"'()[],".contains(c)).split(':');
        let (Some(name), Some(line)) = (parts.next(), parts.next().and_then(|n| n.parse().ok())) else {
            continue;
        };
        let file = config.join(name);
        if file.is_file() {
            return (file, line);
        }
    }
    let lua = config.join("hyprland.lua");
    (if lua.is_file() { lua } else { config.join("hyprland.conf") }, 1)
}

/// Which setting holds this Luminescent hotkey ("notes.hotkey"), or `None` (a dashboard item...).
pub fn setting_path(settings: &Settings, owner: &str, combo: &str) -> Option<String> {
    if owner == MY_KEYS {
        return None;
    }
    let combo = normalize(combo);
    let sections: &[&str] = if owner == "launcher" { &["general", "ui"] } else { &[owner_section(owner)] };
    for section in &Schema::get().sections {
        if !sections.contains(&section.key.as_str()) {
            continue;
        }
        for field in section.fields.iter().filter(|f| f.kind == FieldType::Hotkey) {
            let path = format!("{}.{}", section.key, field.key);
            if normalize(settings.get_str(&path).unwrap_or("")) == combo {
                return Some(path);
            }
        }
    }
    None
}

impl KeybindsModule {
    /// With `live` off (`--smoke`) it looks for a config in a home of its own inside the data folder and talks
    /// to no Hyprland, so a check never reads or edits the real config.
    pub fn new(services: &Services, live: bool) -> KeybindsModule {
        let backups = services.data_file("hypr-backups");
        if !live {
            let config = services.data_file("smoke-home").join(".config").join("hypr");
            return KeybindsModule::with(services, Places { config, backups }, None);
        }
        #[cfg(unix)]
        let session = lum_hypr::Hypr::from_env().map(|h| Arc::new(h) as Arc<dyn Session>);
        #[cfg(not(unix))]
        let session = None;
        KeybindsModule::with(services, Places { config: config_dir(), backups }, session)
    }

    /// The config in `places` and Hyprland as `session` (tests use a temporary copy and a stand-in).
    pub fn with(services: &Services, places: Places, session: Option<Arc<dyn Session>>) -> KeybindsModule {
        KeybindsModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            places,
            session,
            command_log: services.data_file("command_log.txt"),
            panel: None,
            custom: Vec::new(),
            rows: Vec::new(),
            config_errors: Vec::new(),
            shown: Vec::new(),
            selected: None,
            hotkeys: Vec::new(),
            paths: Vec::new(),
            tools: Vec::new(),
            search: String::new(),
            filter: 0,
            sort: None,
            count: String::new(),
            answers: None,
            serial: 0,
            busy: false,
            ask: None,
            apps: None,
            apps_asked: false,
            focus_search: false,
            scroll_to_selected: false,
            bottom_height: 120.0,
            as_map: false,
            layer: [true, false, false, false],
            new_combo: String::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.panel.as_ref().is_some_and(FloatingPanel::is_open)
    }

    /// Waiting for the list (or an edit) to finish.
    pub fn busy(&self) -> bool {
        self.busy || self.answers.is_some()
    }

    /// The table's rows, top to bottom, as "keys | action | details | where".
    pub fn rows(&self) -> Vec<String> {
        self.shown.iter().map(|s| s.cols.join(" | ")).collect()
    }

    /// The rows drawn in red.
    pub fn clashing(&self) -> Vec<String> {
        self.shown.iter().filter(|s| s.conflict).map(|s| s.cols[0].clone()).collect()
    }

    /// "12 shown · 40 keybinds · 2 clashing".
    pub fn count(&self) -> &str {
        &self.count
    }

    /// The list of apps for "Open an app" has been read.
    pub fn apps_loaded(&self) -> bool {
        self.apps.is_some()
    }

    /// Hyprland is there to edit: adding to it and opening its config make sense.
    fn editable(&self) -> bool {
        self.session.is_some()
    }

    /// The keybind a row of the list shows. Several can have the same keys, each for another app.
    fn custom_for(&self, bind: &HyprBind) -> Option<Map<String, Value>> {
        let combo = normalize(&bind.combo);
        let mine: Vec<_> = self.custom.iter().filter(|e| normalize(&text_of(e, "keys")) == combo).collect();
        let named = mine.iter().find(|e| {
            let label = mine_label(e);
            bind.action == label || bind.detail == label
        });
        named.or(mine.first()).map(|e| (*e).clone())
    }

    /// Whether other keybinds of yours have these keys, for another app.
    fn shares_keys(&self, combo: &str) -> bool {
        self.custom.iter().filter(|e| normalize(&text_of(e, "keys")) == combo).count() > 1
    }

    fn owner_title(&self, owner: &str) -> String {
        match owner {
            "launcher" => "Luminescent".into(),
            "dashboard" => "Dashboard".into(),
            hyprbinds::WORKSPACES_OWNER => "Workspaces".into(),
            MY_KEYS => "My keybinds".into(),
            _ => self
                .hotkeys
                .iter()
                .find(|h| h.owner == owner)
                .map_or_else(|| owner.to_owned(), |h| h.owner_title.clone()),
        }
    }

    fn owner_of(&self, combo: &str) -> Option<String> {
        let combo = normalize(combo);
        self.hotkeys.iter().find(|h| normalize(&h.combo) == combo).map(|h| h.owner.clone())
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
            let at = crate::panel::centred_on(vec2(980.0, 620.0), screen.work);
            let mut panel = FloatingPanel::new(KEY, TITLE, Geometry { x: at.x, y: at.y, w: 980.0, h: 620.0 })
                .min_size(vec2(640.0, 380.0))
                .drag_needs_edit_mode(false);
            panel.opacity = 0.97;
            self.panel = Some(panel);
        }
        self.reload();
        if let Some(panel) = &mut self.panel {
            panel.open();
        }
        self.focus_search = true;
    }

    /// Asks the app for its hotkeys and actions; the binds are read once they are here.
    fn reload(&mut self) {
        self.serial += 1;
        let (hotkeys, hotkeys_answer) = Reply::new();
        let (tools, tools_answer) = Reply::new();
        self.services.send(Request::Hotkeys(hotkeys));
        self.services.send(Request::Tools(tools));
        self.answers = Some((hotkeys_answer, tools_answer));
    }

    /// Reads the binds on a thread once the app has said which hotkeys it has.
    fn answers_arrived(&mut self, ctx: &egui::Context) {
        let Some((hotkeys, tools)) = self.answers.take() else { return };
        let listing = match hotkeys.try_recv() {
            Ok(listing) => listing,
            Err(TryRecvError::Empty) => {
                self.answers = Some((hotkeys, tools));
                ctx.request_repaint();
                return;
            }
            Err(TryRecvError::Disconnected) => Vec::new(),
        };
        if let Ok(list) = tools.try_recv() {
            self.tools = list;
        }
        self.hotkeys = listing;
        let row = |h: &HotkeyRow, label: String| OwnBind {
            combo: h.combo.clone(),
            owner: h.owner.clone(),
            label,
            keys: keys::to_hyprland(&h.combo),
        };
        let own: Vec<OwnBind> = self
            .hotkeys
            .iter()
            .flat_map(|h| {
                let combo = normalize(&h.combo);
                let mine = |e: &&Map<String, Value>| normalize(&text_of(e, "keys")) == combo;
                let all: Vec<_> = self.custom.iter().filter(mine).collect();
                if h.owner == MY_KEYS && !all.is_empty() {
                    // the app registers keys once, whoever they are for
                    all.into_iter().map(|e| row(h, mine_label(e))).collect()
                } else {
                    vec![row(h, h.label.clone())]
                }
            })
            .collect();
        let (config, session, serial) = (self.places.config.clone(), self.session.clone(), self.serial);
        self.busy = true;
        self.on_thread("keybinds-read", move |inbox| {
            let runtime = session.as_ref().map(|s| s.binds()).unwrap_or_default();
            let errors = session.map(|s| s.config_errors()).unwrap_or_default();
            inbox.push(Cmd::Loaded(serial, hyprbinds::load(&config, &runtime, &own), errors));
        });
    }

    fn on_thread(&self, name: &str, work: impl FnOnce(Inbox<Cmd>) + Send + 'static) {
        let inbox = self.inbox.clone();
        if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(move || work(inbox)) {
            tracing::warn!("could not start {name}: {e}");
        }
    }

    fn loaded(&mut self, serial: u64, rows: Vec<HyprBind>, settings: &Settings) {
        if serial != self.serial {
            return;
        }
        self.busy = false;
        self.paths = rows
            .iter()
            .filter(|r| r.origin == "luminescent")
            .filter_map(|r| {
                Some((r.owner.clone(), normalize(&r.combo), setting_path(settings, &r.owner, &r.combo)?))
            })
            .collect();
        self.rows = rows;
        for h in self.hotkeys.iter().filter(|h| !h.refused.is_empty()) {
            let mine = |r: &&mut HyprBind| r.owner == h.owner && normalize(&r.combo) == normalize(&h.combo);
            for row in self.rows.iter_mut().filter(mine) {
                row.detail = format!("Not active: {}", h.refused);
                row.conflict = true;
            }
        }
        // the same keys for another app are no clash
        let shared: Vec<bool> = self
            .rows
            .iter()
            .map(|r| {
                let same = |o: &&HyprBind| o.combo_id() == r.combo_id();
                r.owner == MY_KEYS
                    && self.shares_keys(&normalize(&r.combo))
                    && self.rows.iter().filter(same).all(|o| o.owner == MY_KEYS)
                    && !r.detail.starts_with("Not active")
            })
            .collect();
        for (row, shared) in self.rows.iter_mut().zip(shared) {
            row.conflict &= !shared;
        }
        self.selected = None;
        self.fill();
    }

    fn where_text(&self, row: &HyprBind) -> String {
        if row.origin == "luminescent" {
            return format!("Luminescent · {}", self.owner_title(&row.owner));
        }
        if row.file.as_os_str().is_empty() {
            return "Hyprland".into();
        }
        let rel = row.file.strip_prefix(&self.places.config).unwrap_or(&row.file);
        let looped = if row.call.as_ref().is_some_and(|c| c.in_loop) { "  (loop)" } else { "" };
        format!("{}:{}{looped}", rel.to_string_lossy(), row.line)
    }

    fn fill(&mut self) {
        let query = self.search.trim().to_lowercase();
        let mode = FILTERS[self.filter].0;
        let mut shown = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            let wanted = match mode {
                "hyprland" => row.origin == "hyprland",
                "luminescent" => row.origin == "luminescent",
                "mine" => row.origin == "luminescent" && row.owner == MY_KEYS,
                "conflicts" => row.conflict,
                _ => true,
            };
            if !wanted {
                continue;
            }
            let action = if row.origin == "hyprland" || row.owner == MY_KEYS {
                row.action.clone()
            } else {
                format!("{}: {}", self.owner_title(&row.owner), row.action)
            };
            let flags =
                if row.flags.is_empty() { String::new() } else { format!("   [{}]", row.flags.join(", ")) };
            let cols = [row.keys.clone(), action, format!("{}{flags}", row.detail), self.where_text(row)];
            if !query.is_empty() && !cols.join(" ").to_lowercase().contains(&query) {
                continue;
            }
            shown.push(Shown { index, cols, conflict: row.conflict });
        }
        if let Some((col, down)) = self.sort {
            shown.sort_by_key(|s| s.cols[col].to_lowercase());
            if down {
                shown.reverse();
            }
        }
        let clashing = self.rows.iter().filter(|r| r.conflict).count();
        self.count = format!(
            "{} shown · {} keybinds{}",
            shown.len(),
            self.rows.len(),
            if clashing > 0 { format!(" · {clashing} clashing") } else { String::new() }
        );
        self.shown = shown;
    }

    fn selected_bind(&self) -> Option<HyprBind> {
        self.selected.and_then(|i| self.rows.get(i)).cloned()
    }

    fn tell(&mut self, text: &str) {
        self.ask =
            Some(Ask::Message(AskDialog::message(Id::unique("keybinds-tell"), TITLE, text, Icon::None)));
    }

    fn error(&mut self, text: &str) {
        self.ask = Some(Ask::Message(AskDialog::error(Id::unique("keybinds-error"), TITLE, text)));
    }

    fn confirm(&mut self, title: &str, text: &str, yes: &str, then: Then) {
        let danger = !matches!(then, Then::AddHyprland { .. } | Then::EditHyprland { .. });
        let dialog =
            AskDialog::confirm(Id::unique(("keybinds-confirm", title)), title, text, yes, "Cancel", danger);
        self.ask = Some(Ask::Confirm(dialog, then));
    }

    fn open_dialog(&mut self, dialog: KeysDialog, job: KeysJob) {
        let mut dialog = Box::new(dialog);
        let hypr = self.rows.iter().map(|b| {
            let mut parts: Vec<String> = b.mods.iter().map(|m| m.to_lowercase()).collect();
            parts.push(b.key.to_lowercase());
            (parts.join("+"), format!("{} {}", b.action, b.detail).trim().to_owned())
        });
        let ours = self.hotkeys.iter().map(|h| (h.combo.clone(), format!("{}: {}", h.owner_title, h.label)));
        dialog.set_taken(hypr.chain(ours).collect());
        if dialog.wants_apps() {
            self.ensure_apps();
            if let Some(apps) = &self.apps {
                dialog.set_apps(apps.clone());
            }
            self.on_thread("keybinds-windows", |inbox| {
                inbox.push(Cmd::Classes(crate::caelestia::open_classes()));
            });
        }
        self.ask = Some(Ask::Keys(dialog, job));
    }

    /// The apps for "Open an app", found once on a thread (there can be hundreds of desktop files).
    fn ensure_apps(&mut self) {
        if std::mem::replace(&mut self.apps_asked, true) {
            return;
        }
        self.on_thread("keybinds-apps", |inbox| {
            #[cfg(not(windows))]
            let apps = lum_platform::apps::apps()
                .into_iter()
                .map(|(name, path)| (name, path.to_string_lossy().into_owned()))
                .collect();
            #[cfg(windows)]
            let apps = Vec::new();
            inbox.push(Cmd::Apps(apps));
        });
    }

    /// Opens the bind: its line in an editor, or the settings of a Luminescent hotkey.
    fn open(&mut self, bind: &HyprBind) {
        if bind.origin == "luminescent" {
            if let Some(panel) = &mut self.panel {
                panel.close();
            }
            self.services.send(Request::OpenSettings(owner_section(&bind.owner).to_owned()));
            return;
        }
        if bind.file.as_os_str().is_empty() {
            self.tell(hyprbinds::edit::NOT_FOUND);
            return;
        }
        if let Err(e) = lum_platform::runner::open_in_editor(&bind.file, bind.line) {
            self.error(&e);
        }
    }

    /// "SUPER + G is already used by: Open BROWSER zen-browser", or nothing.
    fn clash(&self, keys: &str, release: bool, ignore: Option<&HyprBind>) -> String {
        let Some((mods, key, _)) = combo_of_keys(keys) else { return String::new() };
        let wanted = (mods, key, release);
        let ignored = ignore.map(HyprBind::combo_id);
        let other = self.rows.iter().find(|r| Some(r.combo_id()) != ignored && r.combo_id() == wanted);
        match other {
            Some(other) => {
                format!("{keys} is already used by: {} {}", other.action, other.detail).trim().to_owned()
            }
            None => String::new(),
        }
    }

    /// An edit finished: what went wrong, or a word that it worked, then the list again.
    fn done(&mut self, result: Result<(), String>, ok: &str) {
        match result {
            Err(e) => self.error(&e),
            Ok(()) => {
                self.services.send(Request::Notify { title: TITLE.into(), text: ok.to_owned(), ms: 2500 })
            }
        }
        self.reload();
    }

    /// Runs a config edit on a thread: it reloads Hyprland and waits to see if Hyprland took it.
    fn edit_config(
        &mut self,
        ok: String,
        work: impl FnOnce(&dyn hyprbinds::Hyprland, &Places) -> Result<(), String> + Send + 'static,
    ) {
        // one edit at a time: a second would work on the list from before the first
        if self.busy {
            return;
        }
        let Some(session) = self.session.clone() else { return };
        let places = self.places.clone();
        self.busy = true;
        self.on_thread("keybinds-edit", move |inbox| {
            let result = work(&*session, &places);
            inbox.push(Cmd::Edited(result, ok));
        });
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Fill => self.fill(),
            Act::Refresh => self.reload(),
            Act::Select(i) => self.selected = Some(i),
            Act::Sort(col) => {
                // up, down, and back to the order of the config
                self.sort = match self.sort {
                    Some((c, false)) if c == col => Some((col, true)),
                    Some((c, true)) if c == col => None,
                    _ => Some((col, false)),
                };
                self.fill();
            }
            Act::Open => {
                if let Some(bind) = self.selected_bind() {
                    self.open(&bind);
                }
            }
            Act::Test => self.test(),
            Act::ShowAll => {
                self.search.clear();
                self.filter = 0;
                self.focus_search = true;
                self.fill();
            }
            Act::CopyKeys => self.copy(|bind| bind.keys.clone()),
            Act::CopyDetails => self.copy(|bind| bind.detail.clone()),
            Act::Change => self.change(),
            Act::Delete => self.delete(),
            Act::AddHyprland => {
                let dialog = KeysDialog::new("Add a Hyprland keybind", "").with_command("", "");
                self.open_dialog(dialog, KeysJob::AddHyprland);
            }
            Act::AddMine => {
                let combo = std::mem::take(&mut self.new_combo);
                let dialog = KeysDialog::new("New keybind", &combo).mine(&Map::new(), &self.tools);
                self.open_dialog(dialog, KeysJob::AddMine);
            }
        }
    }

    fn copy(&mut self, what: impl Fn(&HyprBind) -> String) {
        let Some(text) = self.selected_bind().map(|bind| what(&bind)) else { return };
        self.services.copy(TITLE, text);
    }

    /// The arrows, Enter, F2 and Delete on the list. Delete is the search box's while there is text in it.
    fn keys(&mut self, ui: &Ui, acts: &mut Vec<Act>) {
        let search_id = Id::unique("keybinds-search");
        let focused = ui.memory(|m| m.focused());
        if self.ask.is_some() || self.shown.is_empty() || focused.is_some_and(|id| id != search_id) {
            return;
        }
        let typing = focused.is_some() && !self.search.is_empty();
        let at = self.selected.and_then(|i| self.shown.iter().position(|s| s.index == i));
        let last = self.shown.len() - 1;
        let page = 10;
        let (to, enter, edit, remove) = ui.input_mut(|i| {
            let mut pressed = |key| i.consume_key(egui::Modifiers::NONE, key);
            let to = if pressed(Key::ArrowDown) {
                Some(at.map_or(0, |at| (at + 1).min(last)))
            } else if pressed(Key::ArrowUp) {
                Some(at.map_or(last, |at| at.saturating_sub(1)))
            } else if pressed(Key::PageDown) {
                Some(at.map_or(0, |at| (at + page).min(last)))
            } else if pressed(Key::PageUp) {
                Some(at.map_or(0, |at| at.saturating_sub(page)))
            } else {
                None
            };
            let on_one = at.is_some();
            (
                to,
                on_one && pressed(Key::Enter),
                on_one && pressed(Key::F2),
                on_one && !typing && pressed(Key::Delete),
            )
        });
        if let Some(to) = to {
            self.selected = Some(self.shown[to].index);
            self.scroll_to_selected = true;
        }
        if enter {
            acts.push(Act::Open);
        } else if edit {
            acts.push(Act::Change);
        } else if remove {
            acts.push(Act::Delete);
        }
    }

    /// Does what the selected keybind does, without its keys.
    fn test(&mut self) {
        let Some(bind) = self.selected_bind() else { return };
        if bind.owner == MY_KEYS {
            if let Some(entry) = self.custom_for(&bind) {
                run::run_custom(&entry, &self.services, &self.command_log);
            }
            return;
        }
        let runs = bind.origin == "hyprland" && (bind.action == "Run" || bind.action.starts_with("Open "));
        if runs && !bind.detail.is_empty() {
            let mut entry = Map::new();
            entry.insert("does".into(), "command".into());
            entry.insert("name".into(), bind.action.clone().into());
            entry.insert("value".into(), bind.detail.clone().into());
            entry.insert("keys".into(), bind.keys.clone().into());
            run::run_custom(&entry, &self.services, &self.command_log);
        } else {
            self.tell("Only keybinds that run something can be tested from here. Press its keys instead.");
        }
    }

    fn change(&mut self) {
        let Some(bind) = self.selected_bind() else { return };
        if bind.origin == "luminescent" && bind.owner == MY_KEYS {
            let Some(entry) = self.custom_for(&bind) else { return };
            let dialog = KeysDialog::new("Edit keybind", &text_of(&entry, "keys")).mine(&entry, &self.tools);
            self.open_dialog(dialog, KeysJob::EditMine(entry));
            return;
        }
        if bind.origin == "luminescent" {
            let path = self.setting_of(&bind);
            let Some(path) = path else {
                self.open(&bind);
                return;
            };
            let title = format!("Keys for: {}: {}", self.owner_title(&bind.owner), bind.action);
            let dialog = KeysDialog::new(&title, &bind.combo);
            self.open_dialog(dialog, KeysJob::EditOwn { path, bind: Box::new(bind) });
            return;
        }
        if !bind.editable() {
            let text = "This bind is made in a loop (or was not found), so it can not be changed here. Opening the \
                        file instead.";
            let dialog = AskDialog::message(Id::unique("keybinds-loop"), TITLE, text, Icon::None);
            self.ask = Some(Ask::Confirm(dialog, Then::Open(Box::new(bind))));
            return;
        }
        let command = hyprbinds::runs_command(&bind).unwrap_or_default();
        let hint = if command.is_empty() {
            format!(
                "{}), or type a command",
                format!("Empty keeps what it does now ({} {}", bind.action, bind.detail).trim()
            )
        } else {
            String::new()
        };
        let title = format!("Edit: {} {}", bind.action, bind.detail).trim().to_owned();
        let dialog = KeysDialog::new(&title, &dialog_keys(&bind)).with_command(&command, &hint);
        self.open_dialog(dialog, KeysJob::EditHyprland { bind: Box::new(bind), command });
    }

    /// The setting that holds a Luminescent hotkey, as it was when the list was read.
    fn setting_of(&self, bind: &HyprBind) -> Option<String> {
        let combo = normalize(&bind.combo);
        self.paths.iter().find(|(o, c, _)| *o == bind.owner && *c == combo).map(|(_, _, p)| p.clone())
    }

    fn delete(&mut self) {
        let Some(bind) = self.selected_bind() else { return };
        if bind.origin == "luminescent" && bind.owner == MY_KEYS {
            if let Some(entry) = self.custom_for(&bind) {
                let text = format!("Remove {} ({})?", bind.keys, text_of(&entry, "name"));
                let then = Then::RemoveMine { id: text_of(&entry, "id"), keys: bind.keys.clone() };
                self.confirm("Remove keybind", &text, "Remove", then);
            }
            return;
        }
        if bind.origin == "luminescent" {
            let Some(path) = self.setting_of(&bind) else {
                let text = "This hotkey is set somewhere else (a dashboard item...). Opening its settings.";
                let dialog = AskDialog::message(Id::unique("keybinds-elsewhere"), TITLE, text, Icon::None);
                self.ask = Some(Ask::Confirm(dialog, Then::Open(Box::new(bind))));
                return;
            };
            let text = format!(
                "Turn off {} ({}: {})? You can set it again later.",
                bind.keys,
                self.owner_title(&bind.owner),
                bind.action
            );
            self.confirm(
                "Turn off hotkey",
                &text,
                "Turn off",
                Then::TurnOff { path, keys: bind.keys.clone() },
            );
            return;
        }
        if !bind.editable() {
            let text = "This bind is made in a loop (or was not found); remove it in the file. Opening it.";
            let dialog = AskDialog::message(Id::unique("keybinds-loop"), TITLE, text, Icon::None);
            self.ask = Some(Ask::Confirm(dialog, Then::Open(Box::new(bind))));
            return;
        }
        let file = bind.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = format!(
            "Remove {} ({} {})?\n\nThe line is commented out in {file}, and a backup is kept.",
            bind.keys, bind.action, bind.detail
        );
        self.confirm("Remove keybind", &text, "Remove", Then::RemoveHyprland(Box::new(bind)));
    }

    fn check_mine(&self, entry: &Map<String, Value>, ignore: Option<&Map<String, Value>>) -> String {
        let combo = text_of(entry, "keys");
        if combo.is_empty() {
            return "Press Record, type the keys or click the box with a mouse button.".into();
        }
        let invalid = keys::validate(&combo, Os::current());
        if !invalid.is_empty() {
            return invalid;
        }
        if text_of(entry, "value").is_empty() {
            return "Choose what it does.".into();
        }
        let only = text_of(entry, "only").trim().to_lowercase();
        let another = self.custom.iter().find(|e| {
            normalize(&text_of(e, "keys")) == normalize(&combo)
                && text_of(e, "only").trim().to_lowercase() == only
                && ignore.is_none_or(|i| text_of(i, "id") != text_of(e, "id"))
        });
        if let Some(other) = another {
            let keys = pretty(&combo, Os::current());
            let name = text_of(other, "name");
            return if only.is_empty() {
                format!("{keys} is already your keybind {name}. Say for which app this one is, to have both.")
            } else {
                format!("{keys} is already your keybind {name} in that app.")
            };
        }
        let same = ignore.is_some_and(|i| normalize(&text_of(i, "keys")) == normalize(&combo));
        match self.owner_of(&combo) {
            Some(owner) if !same && owner != MY_KEYS => {
                format!(
                    "{} is already a Luminescent hotkey ({}).",
                    pretty(&combo, Os::current()),
                    self.owner_title(&owner)
                )
            }
            _ if same => String::new(),
            // Hyprland's own binds win: this one would be refused
            _ => match hypr_keys(&combo).ok().and_then(|keys| self.hyprland_user(&keys)) {
                Some(user) => format!(
                    "Your Hyprland config uses {} for: {user}. Choose other keys, or remove that keybind first.",
                    pretty(&combo, Os::current())
                ),
                None => String::new(),
            },
        }
    }

    /// What your Hyprland config does with these keys.
    fn hyprland_user(&self, keys: &str) -> Option<String> {
        let wanted = combo_of_keys(keys)?;
        let user = self.rows.iter().find(|r| {
            (r.origin == "hyprland" || r.owner == hyprbinds::WORKSPACES_OWNER) && r.combo_id() == wanted
        })?;
        if user.owner == hyprbinds::WORKSPACES_OWNER {
            return Some("the workspace sets (System Settings, Workspaces)".to_owned());
        }
        Some(format!("{} {}", user.action, user.detail).trim().to_owned())
    }

    /// Adds (`id` None), replaces or removes (`entry` None) one of your keybinds; the app saves the setting and
    /// every module binds its hotkeys again.
    fn save_custom(&mut self, id: Option<&str>, entry: Option<Map<String, Value>>) {
        let mut items = self.custom.clone();
        match (id, entry) {
            (None, Some(mut entry)) => {
                let mut new_id = uuid_hex();
                new_id.truncate(8);
                entry.insert("id".into(), Value::String(new_id));
                items.push(entry);
            }
            (Some(id), Some(mut entry)) => {
                entry.insert("id".into(), Value::String(id.to_owned()));
                for item in &mut items {
                    if text_of(item, "id") == id {
                        *item = entry.clone();
                    }
                }
            }
            (Some(id), None) => items.retain(|e| text_of(e, "id") != id),
            (None, None) => return,
        }
        self.custom = items.clone();
        let value = Value::Array(items.into_iter().map(Value::Object).collect());
        self.services.send(Request::SaveSetting { key: "keybinds.custom".into(), value });
    }

    fn set_setting(&self, path: &str, combo: &str) {
        self.services
            .send(Request::SaveSetting { key: path.to_owned(), value: Value::String(combo.to_owned()) });
    }

    /// Says what is wrong with what the keys dialog holds; the dialog comes back after it.
    fn dialog_error(&mut self, text: &str, dialog: Box<KeysDialog>, job: KeysJob) {
        let error = AskDialog::error(Id::unique("keybinds-mine-error"), TITLE, text);
        self.ask = Some(Ask::KeysError(error, dialog, job));
    }

    /// The keys dialog was saved.
    fn keys_saved(&mut self, dialog: Box<KeysDialog>, job: KeysJob) {
        match job {
            KeysJob::AddHyprland => {
                let command = dialog.command();
                let keys = match hypr_keys(&dialog.combo()) {
                    Ok(keys) if !command.is_empty() => keys,
                    Ok(_) => {
                        return self.dialog_error("Give it a command to run.", dialog, KeysJob::AddHyprland);
                    }
                    Err(e) => return self.dialog_error(&e, dialog, KeysJob::AddHyprland),
                };
                let clash = self.clash(&keys, false, None);
                if clash.is_empty() {
                    self.add_hyprland(keys, command);
                } else {
                    let text = format!("{clash}\n\nAdd it anyway?");
                    self.confirm(TITLE, &text, "Yes", Then::AddHyprland { keys, command });
                }
            }
            KeysJob::AddMine | KeysJob::EditMine(_) => {
                let entry = dialog.entry();
                let old = if let KeysJob::EditMine(old) = &job { Some(old.clone()) } else { None };
                let err = match self.check_mine(&entry, old.as_ref()) {
                    fine if fine.is_empty() => dialog.unknown_app().unwrap_or_default(),
                    err => err,
                };
                if !err.is_empty() {
                    return self.dialog_error(&err, dialog, job);
                }
                let (keys, name) = (pretty(&text_of(&entry, "keys"), Os::current()), text_of(&entry, "name"));
                match old {
                    None => {
                        self.save_custom(None, Some(entry));
                        self.done(Ok(()), &format!("{keys} now does: {name}"));
                    }
                    Some(old) => {
                        self.save_custom(Some(&text_of(&old, "id")), Some(entry));
                        self.done(Ok(()), &format!("Saved: {keys} → {name}"));
                    }
                }
            }
            KeysJob::EditOwn { path, bind } => {
                let new = dialog.combo();
                let invalid = keys::validate(&new, Os::current());
                if !invalid.is_empty() {
                    return self.dialog_error(&invalid, dialog, KeysJob::EditOwn { path, bind });
                }
                let owner = if new.is_empty() { None } else { self.owner_of(&new) };
                if let Some(owner) = owner
                    && normalize(&new) != normalize(&bind.combo)
                {
                    let text = format!(
                        "{} is already used by {}.",
                        pretty(&new, Os::current()),
                        self.owner_title(&owner)
                    );
                    self.error(&text);
                    return;
                }
                self.set_setting(&path, &new);
                let ok = if new.is_empty() {
                    format!("{} has no hotkey now", bind.action)
                } else {
                    format!("{} is now on {}", bind.action, pretty(&new, Os::current()))
                };
                self.done(Ok(()), &ok);
            }
            KeysJob::EditHyprland { bind, command } => {
                // keys that were not touched stay as the config writes them, whatever we make of them
                let new_keys = if normalize(&dialog.combo()) == normalize(&dialog_keys(&bind)) {
                    None
                } else {
                    match hypr_keys(&dialog.combo()) {
                        Ok(keys) => Some(keys),
                        Err(e) => {
                            return self.dialog_error(&e, dialog, KeysJob::EditHyprland { bind, command });
                        }
                    }
                };
                let new_command = dialog.command();
                let clash = new_keys
                    .as_ref()
                    .map_or_else(String::new, |keys| self.clash(keys, bind.release, Some(&bind)));
                let keys = new_keys.clone().unwrap_or_else(|| bind.keys.clone());
                let changed = (!new_command.is_empty() && new_command != command).then_some(new_command);
                let ok = match &changed {
                    Some(c) => format!("{keys} now runs {c}"),
                    None => format!("{} is now on {keys}", bind.action),
                };
                if clash.is_empty() {
                    self.edit_hyprland(bind, new_keys, changed, ok);
                } else {
                    let text = format!("{clash}\n\nUse these keys anyway?");
                    self.confirm(
                        TITLE,
                        &text,
                        "Yes",
                        Then::EditHyprland { bind, keys: new_keys, command: changed, ok },
                    );
                }
            }
        }
    }

    fn add_hyprland(&mut self, keys: String, command: String) {
        let ok = format!("{keys} now runs {command}");
        self.edit_config(ok, move |hypr, places| hyprbinds::add(hypr, places, &keys, &command));
    }

    fn edit_hyprland(
        &mut self,
        bind: Box<HyprBind>,
        keys: Option<String>,
        command: Option<String>,
        ok: String,
    ) {
        self.edit_config(ok, move |hypr, places| {
            hyprbinds::edit(hypr, places, &bind, keys.as_deref(), command.as_deref())
        });
    }

    fn confirmed(&mut self, then: Then) {
        match then {
            Then::AddHyprland { keys, command } => self.add_hyprland(keys, command),
            Then::EditHyprland { bind, keys, command, ok } => self.edit_hyprland(bind, keys, command, ok),
            Then::RemoveMine { id, keys } => {
                self.save_custom(Some(&id), None);
                self.done(Ok(()), &format!("{keys} removed"));
            }
            Then::TurnOff { path, keys } => {
                self.set_setting(&path, "");
                self.done(Ok(()), &format!("{keys} is off"));
            }
            Then::RemoveHyprland(bind) => {
                let ok = format!("{} removed", bind.keys);
                self.edit_config(ok, move |hypr, places| hyprbinds::delete(hypr, places, &bind));
            }
            Then::Open(bind) => self.open(&bind),
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(ask) = self.ask.take() else { return };
        self.ask = match ask {
            Ask::Message(mut dialog) => (dialog.show(ctx) == Outcome::Open).then_some(Ask::Message(dialog)),
            Ask::Confirm(mut dialog, then) => match dialog.show(ctx) {
                Outcome::Open => Some(Ask::Confirm(dialog, then)),
                Outcome::Accepted(_) => {
                    self.confirmed(then);
                    self.ask.take()
                }
                Outcome::Cancelled => None,
            },
            Ask::Keys(mut dialog, job) => match dialog.show(ctx, &self.services) {
                Outcome::Open => Some(Ask::Keys(dialog, job)),
                Outcome::Accepted(_) => {
                    self.keys_saved(dialog, job);
                    self.ask.take()
                }
                Outcome::Cancelled => None,
            },
            Ask::KeysError(mut error, dialog, job) => match error.show(ctx) {
                Outcome::Open => Some(Ask::KeysError(error, dialog, job)),
                _ => Some(Ask::Keys(dialog, job)),
            },
        };
    }

    /// "Your Hyprland config already has errors", with the first one and its line in an editor.
    fn config_banner(&mut self, ui: &mut Ui) {
        let Some(first) = self.config_errors.first().map(|e| e.trim().to_owned()) else { return };
        let more = self.config_errors.len() - 1;
        let mut open = false;
        ui.horizontal(|ui| {
            open = ui.add(Button::new("Open in editor")).clicked();
            let more = if more > 0 { format!("  (and {more} more)") } else { String::new() };
            let text = format!("Your Hyprland config already has errors: {first}{more}");
            tip(ui.add(Text::new(text).px(12.0).tone(crate::theme::Tone::Danger).elide()), &first);
        });
        if open {
            let (file, line) = error_place(&first, &self.places.config);
            if let Err(e) = lum_platform::runner::open_in_editor(&file, line) {
                self.error(&e);
            }
        }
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
            let filter_width = 200.0;
            let refresh_width = 80.0 + 118.0;
            let search_id = Id::unique("keybinds-search");
            let before = self.search.clone();
            ui.add(
                TextInput::new(&mut self.search)
                    .search()
                    .hint(SEARCH_HINT)
                    .width(width - filter_width - refresh_width - 16.0)
                    .id(search_id),
            );
            if std::mem::take(&mut self.focus_search) {
                ui.memory_mut(|m| m.request_focus(search_id));
            }
            if self.search != before {
                acts.push(Act::Fill);
            }
            let labels: Vec<&str> = FILTERS.iter().map(|(_, l)| *l).collect();
            let filter = self.filter;
            ui.add(Combo::new(Id::unique("keybinds-filter"), &mut self.filter, &labels).width(filter_width));
            if self.filter != filter {
                acts.push(Act::Fill);
            }
            if ui.add(Button::new("Refresh")).clicked() {
                acts.push(Act::Refresh);
            }
            let view = crate::widgets::segmented(ui, &["List", "Map"], usize::from(self.as_map));
            if let Some(view) = view {
                self.as_map = view == 1;
                let value = if self.as_map { "map" } else { "list" };
                self.services.send(Request::SaveSetting { key: "keybinds.view".into(), value: value.into() });
            }
        });

        self.config_banner(ui);
        self.keys(ui, acts);

        let list_height = (ui.available_height() - self.bottom_height).max(ROW * 3.0);
        if self.as_map {
            self.map(ui, tokens, list_height, acts);
        } else {
            list::list_frame(ui, |ui| {
                ui.set_min_height(list_height - 6.0);
                self.table(ui, tokens, list_height - 6.0, acts);
            });
        }

        let top = ui.cursor().min.y;
        ui.add(Text::new(self.count.as_str()).px(11.0).tone(Tone::Muted));
        let editable = self.editable();
        ui.horizontal_wrapped(|ui| {
            let new = ui.add(Button::primary(NEW));
            if tip(new, "Keys or a mouse button that open an app, run a command, use a Luminescent tool…")
                .clicked()
            {
                acts.push(Act::AddMine);
            }
            for (label, act, danger) in [
                (ADD, Act::AddHyprland, false),
                (EDIT, Act::Change, false),
                (TEST, Act::Test, false),
                (OPEN, Act::Open, false),
                (REMOVE, Act::Delete, true),
            ] {
                if !editable && !matches!(act, Act::Change | Act::Test | Act::Delete) {
                    continue;
                }
                let button = if danger { Button::danger(label) } else { Button::new(label) };
                if ui.add(button).clicked() {
                    acts.push(act);
                }
            }
        });
        ui.add(Text::new(if editable { HINT } else { HINT_NO_HYPR }).px(11.0).tone(Tone::Help).wrap());
        let used = ui.min_rect().max.y - top + 8.0;
        if (used - self.bottom_height).abs() > 0.5 {
            self.bottom_height = used;
            ui.ctx().request_repaint();
        }
    }

    /// The widths of Keys, Action and Where (as wide as their longest text) and Details (what is left).
    fn widths(&self, ui: &Ui, tokens: &Tokens, width: f32) -> [f32; 4] {
        let font = tokens.font(12.0, Weight::Regular, false);
        let measure = |col: usize| {
            let header =
                ui.painter().layout_no_wrap(COLUMNS[col].to_owned(), font.clone(), tokens.p.text_primary);
            self.shown
                .iter()
                .map(|s| {
                    ui.painter()
                        .layout_no_wrap(s.cols[col].clone(), font.clone(), tokens.p.text_primary)
                        .size()
                        .x
                })
                .fold(header.size().x, f32::max)
                + 20.0
        };
        let room = (width - BUTTONS_WIDTH).max(200.0);
        let (keys, action, place) =
            (measure(0).min(room * 0.3), measure(1).min(room * 0.3), measure(3).min(room * 0.25));
        [keys, action, (room - keys - action - place).max(60.0), place]
    }

    fn table(&mut self, ui: &mut Ui, tokens: &Tokens, height: f32, acts: &mut Vec<Act>) {
        let width = ui.available_width();
        let widths = self.widths(ui, tokens, width);
        let font = tokens.font(12.0, Weight::Regular, false);
        let head_font = tokens.font(12.0, Weight::SemiBold, false);
        let (head, _) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
        let mut x = head.min.x;
        for (col, w) in widths.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(x, head.min.y), vec2(*w, ROW));
            let response = ui.interact(cell, Id::unique(("keybinds-head", col)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, COLUMNS[col]));
            let mark = match self.sort {
                Some((c, false)) if c == col => " ▲",
                Some((c, true)) if c == col => " ▼",
                _ => "",
            };
            ui.painter().text(
                cell.left_center() + vec2(8.0, 0.0),
                egui::Align2::LEFT_CENTER,
                format!("{}{mark}", COLUMNS[col]),
                head_font.clone(),
                tokens.p.text_muted,
            );
            if response.clicked() {
                acts.push(Act::Sort(col));
            }
            x += w;
        }
        ui.painter().hline(head.x_range(), head.max.y - 0.5, tokens.p.line());
        if self.shown.is_empty() {
            self.nothing(ui, height - ROW, acts);
            return;
        }
        let shown = &self.shown;
        let selected = self.selected;
        let show = std::mem::take(&mut self.scroll_to_selected)
            .then(|| shown.iter().position(|s| Some(s.index) == selected))
            .flatten();
        crate::widgets::virtual_list_at(
            ui,
            Id::unique("keybinds-list"),
            shown.len(),
            ROW,
            height - ROW,
            show,
            |ui, i| {
                let row = &shown[i];
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                let on = selected == Some(row.index);
                let label = row.cols.join("  ");
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &label));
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
                    let colour = if row.conflict { tokens.p.danger } else { tokens.p.text_primary };
                    let mut x = rect.min.x;
                    for (col, w) in widths.iter().enumerate() {
                        let cell = Rect::from_min_size(pos2(x, rect.min.y), vec2(*w, ROW));
                        let galley = ui.painter().layout_no_wrap(row.cols[col].clone(), font.clone(), colour);
                        let at = pos2(cell.min.x + 8.0, cell.center().y - galley.size().y / 2.0);
                        ui.painter().with_clip_rect(cell.shrink2(vec2(4.0, 0.0))).galley(at, galley, colour);
                        x += w;
                    }
                }
                let edit_rect =
                    Rect::from_center_size(pos2(rect.max.x - 44.0, rect.center().y), vec2(24.0, 24.0));
                let remove_rect =
                    Rect::from_center_size(pos2(rect.max.x - 18.0, rect.center().y), vec2(24.0, 24.0));
                let edit =
                    ui.put(edit_rect, IconButton::new("✎").size(24.0).font_px(11.0).ghost().tooltip("Edit"));
                let remove = ui.put(
                    remove_rect,
                    IconButton::new("✕").size(24.0).font_px(11.0).ghost().tooltip("Remove"),
                );
                if edit.clicked() {
                    acts.extend([Act::Select(row.index), Act::Change]);
                } else if remove.clicked() {
                    acts.extend([Act::Select(row.index), Act::Delete]);
                } else if response.double_clicked() {
                    acts.extend([Act::Select(row.index), Act::Open]);
                } else if response.clicked() {
                    acts.push(Act::Select(row.index));
                }
                response.context_menu(|ui| {
                    let mut pick = |ui: &mut Ui, label: &str, act: Act| {
                        if menu::item(ui, label).clicked() {
                            acts.extend([Act::Select(row.index), act]);
                        }
                    };
                    pick(ui, "Edit…", Act::Change);
                    pick(ui, "Open", Act::Open);
                    pick(ui, "Test", Act::Test);
                    menu::separator(ui);
                    pick(ui, "Copy keys", Act::CopyKeys);
                    if !row.cols[2].is_empty() {
                        pick(ui, "Copy command", Act::CopyDetails);
                    }
                    menu::separator(ui);
                    if menu::danger(ui, "Remove…").clicked() {
                        acts.extend([Act::Select(row.index), Act::Delete]);
                    }
                });
                if row.conflict {
                    response.on_hover_text("Another bind uses the same keys")
                } else {
                    response
                }
            },
        );
    }
}

impl KeybindsModule {
    /// What the table shows without rows: still reading, or a search that found nothing.
    fn nothing(&self, ui: &mut Ui, height: f32, acts: &mut Vec<Act>) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let mut room = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let reading = self.rows.is_empty() && (self.busy || self.answers.is_some());
        if reading {
            EmptyState::new(IconShape::Search, "Reading your keybinds…").show(&mut room);
        } else if self.rows.is_empty() {
            EmptyState::new(IconShape::Search, "No keybinds were found").show(&mut room);
        } else {
            let empty = EmptyState::new(IconShape::Search, "No keybind matches")
                .button(Button::new("Clear search"))
                .show(&mut room);
            if empty.is_some() {
                acts.push(Act::ShowAll);
            }
        }
    }
}

fn uuid_hex() -> String {
    let mut id = lum_core::notes::new_id();
    id.truncate(8);
    id
}

/// The name of one of your keybinds in the list, with the app it is for.
fn mine_label(entry: &Map<String, Value>) -> String {
    let (name, only) = (text_of(entry, "name"), text_of(entry, "only"));
    if only.trim().is_empty() { name } else { format!("{name} (only in {})", only.trim()) }
}

impl Module for KeybindsModule {
    fn key(&self) -> &'static str {
        KEY
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.apply_settings(cx)
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        if let Some(Ask::Keys(dialog, _) | Ask::KeysError(_, dialog, _)) = self.ask.as_mut() {
            dialog.stop_recording(&self.services);
        }
        self.panel = None;
        self.ask = None;
        self.answers = None;
    }

    /// Only your own keybinds are read again: the panel stays open.
    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.as_map = cx.settings.get_str("keybinds.view") == Some("map");
        self.custom = cx
            .settings
            .get("keybinds.custom")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(|e| e.as_object().cloned()).collect())
            .unwrap_or_default();
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![self.inbox.action("open", "Keybinds (every hotkey on the system)", || Cmd::Toggle)]
    }
}

impl UiModule for KeybindsModule {
    fn binds(&self) -> Vec<Bind> {
        vec![Bind { setting: "hotkey", id: "open", label: "keybinds" }]
    }

    fn custom_binds(&self) -> Vec<CustomBind> {
        let mut out: Vec<CustomBind> = Vec::new();
        for e in &self.custom {
            let combo = text_of(e, "keys");
            let always = e.get("always").is_some_and(|v| v.as_bool().unwrap_or(false));
            // keys with several keybinds, each for another app, are one hotkey
            let there = out.iter_mut().find(|b| normalize(&b.combo) == normalize(&combo));
            if let Some(there) = there.filter(|_| !combo.is_empty()) {
                there.name = format!("{} / {}", there.name, text_of(e, "name"));
                there.always |= always;
                continue;
            }
            out.push(CustomBind {
                combo,
                id: format!("mine:{}", text_of(e, "id")),
                name: text_of(e, "name"),
                always,
            });
        }
        out
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "open" {
            self.inbox.push(Cmd::Toggle);
        } else if let Some(mine) = id.strip_prefix("mine:")
            && let Some(entry) = self.custom.iter().find(|e| text_of(e, "id") == mine)
        {
            let combo = normalize(&text_of(entry, "keys"));
            let all =
                self.custom.iter().filter(|e| normalize(&text_of(e, "keys")) == combo).cloned().collect();
            run::run_for_app(all, &self.services, &self.command_log);
        }
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("open".into(), TITLE.into())]
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Toggle => self.toggle(cx.ctx),
                Cmd::Loaded(serial, rows, errors) => {
                    if serial == self.serial {
                        self.config_errors = errors;
                    }
                    self.loaded(serial, rows, cx.settings);
                }
                Cmd::Edited(result, ok) => {
                    self.busy = false;
                    self.done(result, &ok);
                }
                Cmd::Classes(classes) => {
                    if let Some(Ask::Keys(dialog, _) | Ask::KeysError(_, dialog, _)) = self.ask.as_mut() {
                        dialog.set_classes(classes);
                    }
                }
                Cmd::Apps(apps) => {
                    if let Some(Ask::Keys(dialog, _) | Ask::KeysError(_, dialog, _)) = self.ask.as_mut() {
                        dialog.set_apps(apps.clone());
                    }
                    self.apps = Some(apps);
                }
            }
        }
        self.answers_arrived(cx.ctx);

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
    fn hyprland_keys_and_sections() {
        assert_eq!(hypr_keys("windows+shift+g").as_deref(), Ok("SUPER + SHIFT + g"));
        // Hyprland's own names, which Luminescent has none for
        assert_eq!(hypr_keys("super+period").as_deref(), Ok("SUPER + period"));
        assert_eq!(hypr_keys("super+mouse_down").as_deref(), Ok("SUPER + mouse_down"));
        assert_eq!(hypr_keys("ctrl++").as_deref(), Ok("CTRL + plus"));
        for wrong in ["", "super+a+b", "super+(oops)"] {
            assert!(hypr_keys(wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(owner_section("launcher"), "general");
        assert_eq!(owner_section("notes"), "notes");
    }

    #[test]
    fn the_glyphs_are_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        let font = crate::fonts::font(12.0, Weight::Regular, false);
        for glyph in ['✎', '✕', '🔍', '…', '·', '▲', '▼', '→'] {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, glyph)), "{glyph} is missing");
        }
    }

    #[test]
    fn a_path_for_a_setting_that_holds_the_combo() {
        let dir = tempfile::tempdir().expect("temp");
        let paths = lum_core::Paths::custom(dir.path().to_path_buf());
        paths.create_dirs().expect("dirs");
        let mut settings = Settings::load(&paths);
        settings.set("notes.hotkey", Value::String("ctrl+alt+n".into()));
        assert_eq!(setting_path(&settings, "notes", "Ctrl+Alt+N").as_deref(), Some("notes.hotkey"));
        assert_eq!(setting_path(&settings, "notes", "ctrl+alt+q"), None);
        assert_eq!(setting_path(&settings, MY_KEYS, "ctrl+alt+n"), None);
    }
}
