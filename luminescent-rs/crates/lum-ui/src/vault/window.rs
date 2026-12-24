//! The unlocked vault (Python's `VaultWindow`): a breadcrumb with search, a grid of file cards four wide, the
//! drop zone, the action bar and the progress row. Everything it does goes to the vault thread as a [`Job`];
//! the window only reads the thread's snapshot.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, CursorIcon, Layout, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle,
    Ui, pos2, vec2,
};
use lum_platform::power;
use lum_vault::service::{Job, Snapshot, View};
use lum_vault::store::Fact;
use lum_vault::thumbs::{PICTURES, Thumb};
use lum_vault::{Index, Mode};
use serde_json::Value;

use crate::dialog::{AskDialog, Outcome};
use crate::fonts::Weight;
use crate::panel::{FloatingPanel, Geometry};
use crate::password::{Answer, PasswordDialog, RecoveryKeyDialog, Secret};
use crate::text::{Text, label};
use crate::theme::{Tokens, Tone};
use crate::vault::viewer::{self, Viewer};
use crate::widgets::{Button, IconButton, TextInput, menu};

/// Files the vault opens with their app (decrypted to a temporary copy first).
pub const OPENABLE: [&str; 25] = [
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".mp4", ".mov", ".avi", ".mkv", ".mp3", ".wav",
    ".flac", ".ogg", ".pdf", ".txt", ".md", ".py", ".js", ".html", ".csv", ".docx", ".xlsx", ".pptx",
    ".json",
];

/// Files the window shows itself, without a copy on the disk.
const TEXTS: [&str; 14] = [
    ".txt", ".md", ".json", ".csv", ".py", ".js", ".html", ".log", ".toml", ".yaml", ".yml", ".ini", ".sh",
    ".xml",
];

const CARD_HEIGHT: f32 = 52.0;
const ROW_HEIGHT: f32 = 34.0;
const THUMB: f32 = 40.0;
/// How many search results are listed.
const FOUND: usize = 300;
const COLUMNS: usize = 4;

pub fn extension(name: &str) -> String {
    lum_vault::files::split_ext(name).1.to_lowercase()
}

pub fn openable(name: &str) -> bool {
    OPENABLE.contains(&extension(name).as_str())
}

pub fn viewable(name: &str) -> bool {
    let ext = extension(name);
    PICTURES.contains(&ext.as_str()) || TEXTS.contains(&ext.as_str())
}

/// What the files are sorted by; folders come first in any case.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Name,
    Date,
    Size,
    Kind,
}

impl Sort {
    const ALL: [(Sort, &str); 4] = [
        (Sort::Name, "Name"),
        (Sort::Date, "Newest first"),
        (Sort::Size, "Largest first"),
        (Sort::Kind, "Kind"),
    ];

    pub fn key(self) -> &'static str {
        match self {
            Sort::Name => "name",
            Sort::Date => "date",
            Sort::Size => "size",
            Sort::Kind => "kind",
        }
    }

    pub fn from_key(key: &str) -> Sort {
        Sort::ALL.iter().map(|(s, _)| *s).find(|s| s.key() == key).unwrap_or_default()
    }
}

/// "12.3 MB", and "3 items" for a folder.
fn size_of(val: &Value, facts: &HashMap<String, Fact>) -> String {
    match val {
        Value::Object(sub) if sub.len() == 1 => "1 item".to_owned(),
        Value::Object(sub) => format!("{} items", sub.len()),
        Value::String(blob) => {
            facts.get(blob).map(|f| crate::metadata::size_text(f.size)).unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// "24 Dec 2026", where you are.
fn date_of(val: &Value, facts: &HashMap<String, Fact>) -> String {
    let at = val.as_str().and_then(|b| facts.get(b)).and_then(|f| jiff::Timestamp::from_second(f.at).ok());
    at.map(|at| jiff::tz::TimeZone::system().to_datetime(at).strftime("%-d %b %Y").to_string())
        .unwrap_or_default()
}

/// The card's icon, as Python's `ICONS` (without the emoji presentation selectors, which the fonts lack).
pub fn icon(name: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "📁";
    }
    match extension(name).as_str() {
        ".png" | ".jpg" | ".jpeg" | ".gif" | ".webp" => "🖼",
        ".mp4" | ".mov" | ".avi" | ".mkv" => "🎬",
        ".mp3" | ".wav" | ".flac" => "🎵",
        ".pdf" => "📕",
        ".txt" => "📝",
        ".py" => "🐍",
        // no font we bundle has 🗜 (D20)
        ".zip" | ".rar" | ".7z" => "📦",
        _ => "📄",
    }
}

/// "🔐 locks in 5 min": whole minutes left, rounded up as the Python label does.
pub fn lock_label(left: Duration) -> String {
    format!("🔐 locks in {} min", left.as_secs() / 60 + 1)
}

/// What the window wants done that it can not do itself.
#[derive(Debug)]
pub enum Act {
    /// The vault locks soon and files of it are open elsewhere.
    WarnOfLock,
    Job(Job),
    /// Pick files to add with the system's dialog.
    Browse,
    OpenFolder(PathBuf),
    OpenSettings,
    /// How the files are shown from now on.
    Arrange {
        as_list: bool,
        sort: Sort,
    },
    /// Lock and close (Esc, ✕, the dim, Lock now, the timer).
    Close,
}

#[derive(Debug)]
enum Dialog {
    AddChoice(AskDialog, Vec<PathBuf>),
    Delete(AskDialog, Vec<String>),
    NewFolder(AskDialog),
    Rename(AskDialog, String),
    Message(AskDialog),
    ChangePassword(PasswordDialog),
    Decoy(PasswordDialog),
    DecoyReplace(AskDialog, Secret),
    RemoveDecoy(AskDialog),
    NewRecovery(AskDialog),
    RecoveryKey(RecoveryKeyDialog),
    RecoveryCopy(AskDialog),
}

/// As long as egui takes two clicks for a double click, in seconds.
const SETTLES: f64 = 0.35;
/// How long before the vault locks by itself it says so, while files of it are open elsewhere.
const WARN_BEFORE: Duration = Duration::from_secs(30);

pub struct VaultWindow {
    pub panel: FloatingPanel,
    path: Vec<String>,
    selected: BTreeSet<String>,
    search: String,
    /// The search result clicked on: its folder and name.
    picked: Option<(Vec<String>, String)>,
    /// When another folder was opened (egui's time).
    entered: Option<f64>,
    now: f64,
    /// On the clock that goes on while the computer sleeps.
    touched: Instant,
    /// "Locks in 30 seconds" was said since the last touch.
    warned: bool,
    /// A file of the vault was opened in another app: the dim would be in front of it.
    pub opened: bool,
    lock_after: Duration,
    thumbnails: bool,
    dialog: Option<Dialog>,
    /// Close as soon as the running job ends.
    pub close_pending: bool,
    /// A line for the progress row once a job is done ("Temporary copies are wiped when the vault locks.").
    pub note: String,
    /// With the thumbnail each was made from: a file that was encrypted anew has another one under the same name.
    textures: HashMap<String, (Arc<Thumb>, TextureHandle)>,
    as_list: bool,
    sort: Sort,
    /// Where the arrow keys are, and where a range with Shift starts.
    cursor: Option<String>,
    anchor: Option<String>,
    /// The cursor moved: bring it into view.
    follow: bool,
    /// The names in the order they are drawn, from the last frame.
    order: Vec<String>,
    /// Cards beside each other.
    columns: usize,
    viewer: Option<Viewer>,
    /// The search box has the keyboard.
    searching: bool,
    /// The folder and index revision thumbnails were last asked for.
    thumbs_asked: Option<(Vec<String>, u64)>,
}

impl std::fmt::Debug for VaultWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultWindow").field("path", &self.path).finish_non_exhaustive()
    }
}

/// What a card was asked to do this frame.
enum CardAct {
    Click(String, bool),
    /// With Shift: everything up to here.
    Range(String),
    Double(String),
    Menu(String, MenuAct),
    MoveInto(String, Option<String>),
    /// Select a search result.
    Pick(Vec<String>, String),
    /// Go to a search result; the last is whether to open it too.
    Reveal(Vec<String>, String, bool),
    Up,
}

enum MenuAct {
    Toggle,
    View,
    Rename,
    DecryptFolder(bool),
    Unpack,
    Delete,
    Open,
    Decrypt(bool),
    Reencrypt,
}

impl VaultWindow {
    pub fn new(mode: Mode, screen: Rect, lock_minutes: i64, thumbnails: bool) -> VaultWindow {
        let title = if mode == Mode::Decoy { "🔒 Ghost Vault  (decoy)" } else { "🔒 Ghost Vault" };
        let at = crate::panel::centred_on(vec2(920.0, 620.0), screen);
        let mut panel = FloatingPanel::new("vault", title, Geometry { x: at.x, y: at.y, w: 920.0, h: 620.0 })
            .min_size(vec2(700.0, 480.0))
            .drag_needs_edit_mode(false);
        panel.opacity = 1.0;
        panel.open();
        VaultWindow {
            panel,
            path: Vec::new(),
            selected: BTreeSet::new(),
            search: String::new(),
            picked: None,
            entered: None,
            now: 0.0,
            touched: power::now(),
            warned: false,
            opened: false,
            lock_after: Duration::from_secs(lock_minutes.clamp(1, 240) as u64 * 60),
            thumbnails,
            dialog: None,
            close_pending: false,
            note: String::new(),
            textures: HashMap::new(),
            as_list: false,
            sort: Sort::Name,
            cursor: None,
            anchor: None,
            follow: false,
            order: Vec::new(),
            columns: COLUMNS,
            viewer: None,
            searching: false,
            thumbs_asked: None,
        }
    }

    pub fn arrange(&mut self, as_list: bool, sort: Sort) {
        (self.as_list, self.sort) = (as_list, sort);
    }

    /// A file came back to be looked at.
    pub fn viewed(&mut self, ctx: &egui::Context, view: Arc<View>) {
        if view.at == self.path {
            self.cursor = Some(view.name.clone());
            self.selected = BTreeSet::from([view.name.clone()]);
            self.viewer = Some(Viewer::new(ctx, view));
        }
    }

    pub fn touch(&mut self) {
        self.touched = power::now();
        self.warned = false;
    }

    /// Time left before the vault locks by itself.
    pub fn lock_left(&self, now: Instant) -> Duration {
        self.lock_after.saturating_sub(now.saturating_duration_since(self.touched))
    }

    pub fn show_message(&mut self, title: &str, text: &str, error: bool) {
        let id = egui::Id::unique(("vault-message", title, text));
        let dialog = if error {
            AskDialog::error(id, title, text)
        } else {
            AskDialog::message(id, title, text, crate::dialog::Icon::Information)
        };
        self.dialog = Some(Dialog::Message(dialog));
    }

    pub fn show_recovery_key(&mut self, key: &str, saved_to: &str) {
        self.dialog = Some(Dialog::RecoveryKey(RecoveryKeyDialog::new(key, saved_to, None)));
    }

    /// The vault was opened, and a recovery key lies in the decrypted-files folder.
    pub fn warn_of_recovery_copy(&mut self, file: &std::path::Path) {
        let text = format!(
            "A copy of a recovery key is in\n{}\n\nAnyone who finds it can open this vault. Once you have the key \
             somewhere safe, delete the copy.",
            file.display()
        );
        let id = egui::Id::unique("vault-recovery-copy");
        let ask = AskDialog::confirm(id, "Recovery key", &text, "Delete the copy", "Keep it", true);
        self.dialog = Some(Dialog::RecoveryCopy(ask));
    }

    /// Files dropped or picked: ask whether to move or copy them in.
    pub fn ask_add(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.touch();
        let text = format!(
            "Add {} item(s) to the vault.\n\nMove = originals are securely deleted.\nCopy = originals are left alone.",
            paths.len()
        );
        let ask = AskDialog::choose(
            egui::Id::unique("vault-add"),
            "Add to vault",
            &text,
            &["Move", "Copy"],
            "Cancel",
        );
        self.dialog = Some(Dialog::AddChoice(ask, paths));
    }

    /// The window let go of the key: thumbnails go with it.
    pub fn forget_pictures(&mut self) {
        self.textures.clear();
        self.viewer = None;
    }

    fn node<'a>(&self, index: &'a Index) -> Option<&'a lum_vault::store::Folder> {
        index.node(&self.path).ok()
    }

    fn is_dir(&self, index: &Index, name: &str) -> bool {
        self.node(index).and_then(|n| n.get(name)).is_some_and(Value::is_object)
    }

    fn selected_files(&self, index: &Index) -> Vec<String> {
        self.selected.iter().filter(|n| !self.is_dir(index, n)).cloned().collect()
    }

    fn jump(&mut self, path: Vec<String>) {
        self.touch();
        self.path = path;
        self.selected.clear();
        self.picked = None;
        (self.cursor, self.anchor) = (None, None);
        self.entered = Some(self.now);
    }

    /// Another folder was opened a moment ago: the second click of a double click lands on whatever came up under the
    /// mouse, and is not meant for it.
    fn settling(&self) -> bool {
        self.entered.is_some_and(|at| self.now - at < SETTLES)
    }

    /// Draws the window for this frame and gives back what it wants done.
    pub fn show(&mut self, ctx: &egui::Context, snap: &Snapshot, acts: &mut Vec<Act>) {
        let now = power::now();
        self.now = ctx.input(|i| i.time);
        // the folder shown may have gone (deleted, moved): go up until one is there
        while !self.path.is_empty() && snap.index.node(&self.path).is_err() {
            self.path.pop();
        }
        self.selected.retain(|n| snap.index.node(&self.path).is_ok_and(|f| f.contains_key(n)));
        self.ask_thumbnails(snap, acts);
        self.load_textures(ctx, &snap.thumbs);

        let left = self.lock_left(now);
        if left.is_zero() {
            acts.push(Act::Close);
        }
        let warn = snap.temp_copies > 0 && !self.warned;
        if warn && left <= WARN_BEFORE {
            self.warned = true;
            acts.push(Act::WarnOfLock);
        }
        let mut panel = self.panel.clone();
        let tokens = Tokens::of(ctx);
        let mut card_acts = Vec::new();
        let mut options = Vec::new();
        let lock = lock_label(left);
        let response = panel.show_with(
            ctx,
            |ui| {
                ui.add(Text::new(lock.as_str()).px(10.0).tone(Tone::Muted));
                let gear =
                    ui.add(IconButton::new("⚙").size(24.0).font_px(13.0).ghost().tooltip("Vault options"));
                egui::Popup::menu(&gear).show(|ui| options_menu(ui, snap, &mut options));
            },
            |ui| {
                if ui.input(|i| {
                    i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { .. }))
                }) {
                    self.touch();
                }
                self.body(ui, snap, &tokens, &mut card_acts, acts);
                self.dialogs(ui.ctx(), snap, acts);
            },
        );
        self.panel = panel;
        if response.escape && self.dialog.is_none() || response.closed {
            acts.push(Act::Close);
        }
        for act in options {
            self.option(act, acts);
        }
        for act in card_acts {
            self.card_act(act, snap, acts);
        }
        // the minute on the label, and the lock itself, come due by themselves
        let mut to_next_minute = Duration::from_secs(left.as_secs() % 60 + 1);
        if warn && left > WARN_BEFORE {
            to_next_minute = to_next_minute.min(left - WARN_BEFORE);
        }
        ctx.request_repaint_after(to_next_minute.min(left.max(Duration::from_millis(50))));
    }

    fn ask_thumbnails(&mut self, snap: &Snapshot, acts: &mut Vec<Act>) {
        if !self.thumbnails || !self.search.trim().is_empty() {
            return;
        }
        let asked = (self.path.clone(), snap.revision);
        if self.thumbs_asked.as_ref() == Some(&asked) {
            return;
        }
        self.thumbs_asked = Some(asked);
        let Ok(folder) = snap.index.node(&self.path) else { return };
        let names: Vec<String> = folder
            .iter()
            .filter(|(n, v)| v.is_string() && PICTURES.contains(&extension(n).as_str()))
            .map(|(n, _)| n.clone())
            .collect();
        if !names.is_empty() {
            acts.push(Act::Job(Job::Thumbs { at: self.path.clone(), names }));
        }
    }

    fn load_textures(&mut self, ctx: &egui::Context, thumbs: &HashMap<String, Arc<Thumb>>) {
        self.textures.retain(|blob, _| thumbs.contains_key(blob));
        for (blob, thumb) in thumbs {
            if !self.textures.get(blob).is_some_and(|(of, _)| Arc::ptr_eq(of, thumb)) {
                let side = thumb.side as usize;
                let image = egui::ColorImage::from_rgba_unmultiplied([side, side], &thumb.rgba);
                let texture =
                    ctx.load_texture(format!("vault-thumb-{blob}"), image, egui::TextureOptions::LINEAR);
                self.textures.insert(blob.clone(), (thumb.clone(), texture));
            }
        }
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        snap: &Snapshot,
        tokens: &Tokens,
        cards: &mut Vec<CardAct>,
        acts: &mut Vec<Act>,
    ) {
        let full = ui.max_rect();
        let busy = snap.busy.clone();
        let progress_h = if busy.is_some() || !self.note.is_empty() { 24.0 } else { 0.0 };
        let crumb_rect = Rect::from_min_size(full.min, vec2(full.width(), 38.0));
        let bar_rect = Rect::from_min_max(
            pos2(full.min.x, full.max.y - 52.0 - progress_h),
            pos2(full.max.x, full.max.y - progress_h),
        );
        let grid_rect =
            Rect::from_min_max(pos2(full.min.x, crumb_rect.max.y), pos2(full.max.x, bar_rect.min.y));

        let round = (tokens.r() - 1.0).max(0.0);
        let corners = crate::paint::Corners::inside(crumb_rect, full, round);
        crate::paint::fill(ui.painter(), crumb_rect, corners, tokens, crate::theme::Role::BgFrame, 1.0);
        ui.painter().hline(crumb_rect.x_range(), crumb_rect.max.y - 0.5, Stroke::new(1.0, tokens.p.border));
        let mut crumb_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(crumb_rect.shrink2(vec2(10.0, 4.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        self.breadcrumb(&mut crumb_ui, tokens, acts);
        if self.dialog.is_none() && self.viewer.is_none() {
            self.keys(ui, snap, cards);
        }

        let mut grid_ui =
            ui.new_child(egui::UiBuilder::new().max_rect(grid_rect).layout(Layout::top_down(Align::Min)));
        ScrollArea::vertical().id_salt("vault-grid").auto_shrink([false, false]).show(&mut grid_ui, |ui| {
            ui.add_space(12.0);
            self.grid(ui, snap, tokens, cards);
            if self.search.trim().is_empty() {
                self.drop_zone(ui, tokens, acts);
            }
        });
        let viewer = self.viewer.as_ref().filter(|_| self.dialog.is_none());
        let looked = viewer.and_then(|v| v.show(ui, grid_rect, tokens));
        match looked {
            Some(viewer::Act::Close) => self.viewer = None,
            Some(viewer::Act::Step(by)) => self.view_next(by, acts),
            None => {}
        }
        // files dropped from the file manager anywhere on the window
        let dropped: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if !dropped.is_empty() && self.dialog.is_none() {
            self.ask_add(dropped);
        }

        let corners = crate::paint::Corners::inside(bar_rect, full, round);
        crate::paint::fill(ui.painter(), bar_rect, corners, tokens, crate::theme::Role::BgHeader, 1.0);
        ui.painter().hline(bar_rect.x_range(), bar_rect.min.y + 0.5, Stroke::new(1.0, tokens.p.border));
        let mut bar_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar_rect.shrink2(vec2(14.0, 10.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        self.action_bar(&mut bar_ui, snap, acts);

        if progress_h > 0.0 {
            let row = Rect::from_min_max(
                pos2(full.min.x + 14.0, bar_rect.max.y + 4.0),
                pos2(full.max.x - 14.0, full.max.y - 4.0),
            );
            let (text, done) = match &busy {
                Some((label, done)) => {
                    let text = if self.close_pending {
                        "Locking as soon as this finishes…"
                    } else {
                        label.as_str()
                    };
                    (text.to_owned(), Some(*done))
                }
                None => (self.note.clone(), None),
            };
            let galley = ui.painter().layout_no_wrap(
                text.clone(),
                tokens.font(10.0, Weight::Regular, false),
                tokens.p.text_secondary,
            );
            let width = galley.size().x;
            ui.painter().galley(
                pos2(row.min.x, row.center().y - galley.size().y / 2.0),
                galley,
                tokens.p.text_secondary,
            );
            if let Some(done) = done {
                let track = Rect::from_min_max(
                    pos2(row.min.x + width + 10.0, row.center().y - 2.5),
                    pos2(row.max.x, row.center().y + 2.5),
                );
                ui.painter().rect_filled(track, 2.5, tokens.p.border);
                let fill = Rect::from_min_size(
                    track.min,
                    vec2(track.width() * f32::from(done) / 100.0, track.height()),
                );
                ui.painter().rect_filled(fill, 2.5, tokens.p.primary);
            }
            ui.interact(row, ui.scope_id().with("vault-progress"), Sense::hover())
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
        }
    }

    fn breadcrumb(&mut self, ui: &mut Ui, tokens: &Tokens, acts: &mut Vec<Act>) {
        let mut jump = None;
        ui.spacing_mut().item_spacing.x = 4.0;
        let crumb = |ui: &mut Ui, text: &str, last: bool| {
            let colour = if last { tokens.p.text_primary } else { tokens.p.primary };
            ui.add(Text::new(text).px(11.0).colour(colour).sense(Sense::click()))
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
        };
        if crumb(ui, "Vault", self.path.is_empty()) {
            jump = Some(Vec::new());
        }
        for (i, part) in self.path.iter().enumerate() {
            ui.add(Text::new("›").tone(Tone::Muted));
            if crumb(ui, part, i + 1 == self.path.len()) {
                jump = Some(self.path[..=i].to_vec());
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let before = self.search.clone();
            let search = ui.add(
                TextInput::new(&mut self.search)
                    .search()
                    .hint("Search the vault")
                    .width(220.0)
                    .id(ui.scope_id().with("vault-search")),
            );
            let find = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::F);
            if ui.input_mut(|i| i.consume_shortcut(&find)) {
                search.request_focus();
            }
            self.searching = search.has_focus();
            if before != self.search {
                self.touch();
                self.selected.clear();
                self.picked = None;
                self.viewer = None;
            }
            let view = if self.as_list { "List" } else { "Cards" };
            let button = ui.add(Button::ghost(format!("{view} ▾")));
            let (mut as_list, mut sort) = (self.as_list, self.sort);
            egui::Popup::menu(&button).show(|ui| {
                for (list, name) in [(false, "Cards"), (true, "List with size and date")] {
                    if menu::check_item(ui, name, &mut (as_list == list)).clicked() {
                        as_list = list;
                    }
                }
                menu::separator(ui);
                for (by, name) in Sort::ALL {
                    if menu::check_item(ui, name, &mut (sort == by)).clicked() {
                        sort = by;
                    }
                }
            });
            if (as_list, sort) != (self.as_list, self.sort) {
                self.arrange(as_list, sort);
                self.touch();
                acts.push(Act::Arrange { as_list, sort });
            }
        });
        if let Some(path) = jump {
            self.search.clear();
            self.jump(path);
        }
    }

    /// The names in the folder as they are shown.
    fn sorted<'a>(
        &self,
        folder: &'a lum_vault::store::Folder,
        snap: &Snapshot,
    ) -> Vec<(&'a String, &'a Value)> {
        let fact = |v: &Value| v.as_str().and_then(|b| snap.facts.get(b)).copied();
        let mut items: Vec<(&String, &Value)> = folder.iter().collect();
        items.sort_by_cached_key(|(name, val)| {
            let by = match self.sort {
                Sort::Name => (0, String::new()),
                Sort::Date => (-fact(val).map_or(0, |f| f.at), String::new()),
                Sort::Size => (-fact(val).map_or(0, |f| f.size as i64), String::new()),
                Sort::Kind => (0, extension(name)),
            };
            (!val.is_object(), by, name.to_lowercase())
        });
        items
    }

    /// Working the files with the keyboard. Not while something is typed.
    fn keys(&mut self, ui: &Ui, snap: &Snapshot, acts: &mut Vec<CardAct>) {
        use egui::{Key, Modifiers};
        if self.searching {
            return;
        }
        let pressed = |modifiers: Modifiers, key: Key| ui.input_mut(|i| i.consume_key(modifiers, key));
        // Shift first: a key asked for without it also answers with it
        let moves = [
            (Key::ArrowLeft, -1),
            (Key::ArrowRight, 1),
            (Key::ArrowUp, -(self.columns as isize)),
            (Key::ArrowDown, self.columns as isize),
        ];
        let step = |m: Modifiers| moves.iter().find(|(k, _)| pressed(m, *k)).map(|(_, by)| *by);
        if !self.search.trim().is_empty() {
            if let Some(by) = step(Modifiers::NONE) {
                let found = snap.index.find(self.search.trim(), FOUND);
                let at = self
                    .picked
                    .as_ref()
                    .and_then(|p| found.iter().position(|f| (&f.0, &f.1) == (&p.0, &p.1)));
                if let Some(n) = stepped(at, by, found.len()) {
                    self.picked = Some((found[n].0.clone(), found[n].1.clone()));
                    self.follow = true;
                }
            }
            return;
        }
        let at = |name: &Option<String>| name.as_ref().and_then(|n| self.order.iter().position(|o| o == n));
        let (extend, plain) = (step(Modifiers::SHIFT), step(Modifiers::NONE));
        if let Some(by) = extend.or(plain)
            && let Some(n) = stepped(at(&self.cursor), by, self.order.len())
        {
            let name = self.order[n].clone();
            if extend.is_some() {
                self.select_to(&name);
            } else {
                self.selected = BTreeSet::from([name.clone()]);
                self.anchor = Some(name.clone());
            }
            self.cursor = Some(name);
            self.follow = true;
            self.touch();
        }
        if pressed(Modifiers::COMMAND, Key::A) {
            self.selected = self.order.iter().cloned().collect();
        }
        if pressed(Modifiers::NONE, Key::Backspace) && !self.path.is_empty() {
            acts.push(CardAct::Up);
        }
        if pressed(Modifiers::NONE, Key::Delete) && !self.selected.is_empty() {
            self.ask_delete(self.selected.iter().cloned().collect());
        }
        let only = if self.selected.len() == 1 { self.selected.first().cloned() } else { None };
        let Some(name) = only else { return };
        if pressed(Modifiers::NONE, Key::Enter) {
            acts.push(CardAct::Double(name));
        } else if pressed(Modifiers::NONE, Key::F2) {
            acts.push(CardAct::Menu(name, MenuAct::Rename));
        } else if viewable(&name) && pressed(Modifiers::NONE, Key::Space) {
            acts.push(CardAct::Menu(name, MenuAct::View));
        }
    }

    /// Selects everything from where the range starts to `name`.
    fn select_to(&mut self, name: &str) {
        let at = |n: &str| self.order.iter().position(|o| o == n);
        let start = self.anchor.as_deref().or(self.cursor.as_deref()).and_then(at);
        let Some(to) = at(name) else { return };
        let from = start.unwrap_or(to);
        self.anchor = Some(self.order[from].clone());
        self.selected = self.order[from.min(to)..=from.max(to)].iter().cloned().collect();
    }

    /// The next picture or text in the folder.
    fn view_next(&mut self, by: isize, acts: &mut Vec<Act>) {
        let shown: Vec<&String> = self.order.iter().filter(|n| viewable(n)).collect();
        let now = self.viewer.as_ref().map(|v| v.view.name.clone());
        let at = shown.iter().position(|n| Some(*n) == now.as_ref());
        if let Some(n) = stepped(at, by, shown.len())
            && Some(shown[n]) != now.as_ref()
        {
            acts.push(Act::Job(Job::View { at: self.path.clone(), name: shown[n].clone() }));
        }
        self.touch();
    }

    fn grid(&mut self, ui: &mut Ui, snap: &Snapshot, tokens: &Tokens, acts: &mut Vec<CardAct>) {
        let width = (ui.available_width() - 24.0).max(200.0);
        let as_list = self.as_list;
        let columns = if as_list { 1 } else { COLUMNS };
        self.columns = columns;
        let (height, gap) = if as_list { (ROW_HEIGHT, 3.0) } else { (CARD_HEIGHT, 8.0) };
        let card_w = (width - gap * (columns as f32 - 1.0)) / columns as f32;
        let follow = std::mem::take(&mut self.follow);
        let origin = ui.cursor().min + vec2(12.0, 0.0);
        let mut placed = 0usize;
        let mut place = |ui: &mut Ui| {
            let (row, col) = (placed / columns, placed % columns);
            placed += 1;
            let rect = Rect::from_min_size(
                origin + vec2(col as f32 * (card_w + gap), row as f32 * (height + gap)),
                vec2(card_w, height),
            );
            ui.allocate_rect(rect, Sense::hover());
            rect
        };
        let query = self.search.trim().to_owned();
        if !query.is_empty() {
            let found = snap.index.find(&query, FOUND);
            if let Some((path, name)) = self.picked.clone()
                && self.dialog.is_none()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                acts.push(CardAct::Reveal(path, name, true));
            }
            for (path, name, is_dir) in &found {
                let where_ = if path.is_empty() { "the top".to_owned() } else { path.join("/") };
                let rect = place(ui);
                let card = Card {
                    name,
                    is_dir: *is_dir,
                    kept: None,
                    up: false,
                    selected: self.picked.as_ref().is_some_and(|(p, n)| p == path && n == name),
                    where_: Some(&where_),
                    thumb: None,
                    size: String::new(),
                    date: String::new(),
                    as_list,
                };
                if follow && card.selected {
                    ui.scroll_to_rect(rect, None);
                }
                let r = card.draw(ui, rect, tokens);
                if r.double_clicked() {
                    acts.push(CardAct::Reveal(path.clone(), name.clone(), true));
                } else if r.clicked() {
                    acts.push(CardAct::Pick(path.clone(), name.clone()));
                }
                let kept = !is_dir && snap.index.perm_copy(path, name).is_some();
                r.context_menu(|ui| {
                    let mut chosen = Vec::new();
                    if menu::item(ui, "Show in its folder").clicked() {
                        acts.push(CardAct::Reveal(path.clone(), name.clone(), false));
                    }
                    self.card_menu(ui, name, *is_dir, kept, true, &mut chosen);
                    if !chosen.is_empty() {
                        // the menu's entries work on the folder shown
                        acts.push(CardAct::Reveal(path.clone(), name.clone(), false));
                        acts.append(&mut chosen);
                    }
                });
            }
            if found.is_empty() {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.add(
                        label(format!("Nothing in the vault is called anything like \"{query}\"."))
                            .tone(Tone::Muted),
                    );
                });
            }
            ui.add_space(4.0);
            return;
        }
        let Ok(folder) = snap.index.node(&self.path) else { return };
        let settling = self.settling();
        if !self.path.is_empty() {
            let rect = place(ui);
            let card = Card {
                name: "..",
                is_dir: true,
                kept: None,
                up: true,
                selected: false,
                where_: None,
                thumb: None,
                size: String::new(),
                date: String::new(),
                as_list,
            };
            let r = card.draw(ui, rect, tokens);
            if let Some(dragged) = r.dnd_release_payload::<String>() {
                acts.push(CardAct::MoveInto((*dragged).clone(), None));
            } else if r.clicked() && !settling {
                acts.push(CardAct::Up);
            }
        }
        let items = self.sorted(folder, snap);
        self.order = items.iter().map(|(name, _)| (*name).clone()).collect();
        for (name, val) in items {
            let is_dir = val.is_object();
            let kept = (!is_dir).then(|| snap.index.perm_copy(&self.path, name).is_some());
            let thumb = val.as_str().and_then(|blob| self.textures.get(blob)).map(|(_, texture)| texture);
            let rect = place(ui);
            let card = Card {
                name,
                is_dir,
                kept,
                up: false,
                selected: self.selected.contains(name),
                where_: None,
                thumb,
                size: size_of(val, &snap.facts),
                date: date_of(val, &snap.facts),
                as_list,
            };
            if follow && self.cursor.as_ref() == Some(name) {
                ui.scroll_to_rect(rect, None);
            }
            let r = card.draw(ui, rect, tokens);
            r.dnd_set_drag_payload(name.clone());
            if is_dir
                && let Some(dragged) = r.dnd_release_payload::<String>()
                && *dragged != *name
            {
                acts.push(CardAct::MoveInto((*dragged).clone(), Some(name.clone())));
            }
            if settling {
                // the end of the double click that opened this folder
            } else if r.double_clicked() {
                acts.push(CardAct::Double(name.clone()));
            } else if r.clicked() && ui.input(|i| i.modifiers.shift) {
                acts.push(CardAct::Range(name.clone()));
            } else if r.clicked() {
                acts.push(CardAct::Click(name.clone(), ui.input(|i| i.modifiers.command)));
            }
            let kept = kept == Some(true) || (is_dir && !snap.index.kept_under(&self.path, name).is_empty());
            r.context_menu(|ui| self.card_menu(ui, name, is_dir, kept, false, acts));
        }
        if folder.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.add(label("Empty. Drop files below to encrypt them.").tone(Tone::Muted));
            });
        }
        ui.add_space(4.0);
    }

    /// `found`: a search result, which is selected where it is.
    fn card_menu(
        &self,
        ui: &mut Ui,
        name: &str,
        is_dir: bool,
        kept: bool,
        found: bool,
        acts: &mut Vec<CardAct>,
    ) {
        let mut act = |a: MenuAct| acts.push(CardAct::Menu(name.to_owned(), a));
        if !found && menu::item(ui, "☑ Select / deselect").clicked() {
            act(MenuAct::Toggle);
        }
        if menu::item(ui, "✎ Rename…").clicked() {
            act(MenuAct::Rename);
        }
        menu::separator(ui);
        if is_dir {
            if menu::item(ui, "⏱ Decrypt folder (temp)").clicked() {
                act(MenuAct::DecryptFolder(true));
            }
            if menu::item(ui, "💾 Decrypt folder (keep)").clicked() {
                act(MenuAct::DecryptFolder(false));
            }
            if kept && menu::item(ui, "🔒 Re-encrypt kept copies").clicked() {
                act(MenuAct::Reencrypt);
            }
            menu::separator(ui);
            if menu::item(ui, "📤 Unpack files here, remove folder").clicked() {
                act(MenuAct::Unpack);
            }
            if menu::item(ui, "🗑 Delete folder and contents…").clicked() {
                act(MenuAct::Delete);
            }
        } else {
            if viewable(name) && menu::item(ui, "🖼 Look at it here").clicked() {
                act(MenuAct::View);
            }
            if openable(name) && menu::item(ui, "▶ Open").clicked() {
                act(MenuAct::Open);
            }
            if menu::item(ui, "⏱ Decrypt (temp)").clicked() {
                act(MenuAct::Decrypt(true));
            }
            if menu::item(ui, "💾 Decrypt (keep)").clicked() {
                act(MenuAct::Decrypt(false));
            }
            if kept && menu::item(ui, "🔒 Re-encrypt kept copy").clicked() {
                act(MenuAct::Reencrypt);
            }
            menu::separator(ui);
            if menu::item(ui, "🗑 Delete…").clicked() {
                act(MenuAct::Delete);
            }
        }
    }

    fn drop_zone(&mut self, ui: &mut Ui, tokens: &Tokens, acts: &mut Vec<Act>) {
        let width = ui.available_width() - 24.0;
        let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), 98.0), Sense::hover());
        let rect = Rect::from_min_size(outer.min + vec2(12.0, 0.0), vec2(width, 90.0));
        let r = ui
            .interact(rect, ui.scope_id().with("vault-drop"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                "Drop files or folders here, or click to browse",
            )
        });
        let hover = r.hovered() || ui.input(|i| !i.raw.hovered_files.is_empty());
        let p = ui.painter();
        p.rect_filled(rect, tokens.r(), if hover { tokens.p.primary_muted } else { tokens.p.bg_card });
        dashed(p, rect, tokens.r(), if hover { tokens.p.primary } else { tokens.p.border });
        p.text(
            rect.center() - vec2(0.0, 12.0),
            Align2::CENTER_CENTER,
            "⬆",
            tokens.font(22.0, Weight::Regular, false),
            tokens.p.text_muted,
        );
        p.text(
            rect.center() + vec2(0.0, 18.0),
            Align2::CENTER_CENTER,
            "Drop files or folders here, or click to browse",
            tokens.font(11.0, Weight::Regular, false),
            tokens.p.text_muted,
        );
        if r.clicked() && !self.settling() {
            self.touch();
            acts.push(Act::Browse);
        }
    }

    fn action_bar(&mut self, ui: &mut Ui, snap: &Snapshot, acts: &mut Vec<Act>) {
        ui.spacing_mut().item_spacing.x = 8.0;
        let index = &snap.index;
        let files = self.selected_files(index);
        let has_sel = !self.selected.is_empty();
        let has_kept = self.selected.iter().any(|n| !index.kept_under(&self.path, n).is_empty());
        if ui.add(Button::new("📁 New folder")).clicked() {
            self.touch();
            if self.busy(snap) {
                return;
            }
            self.dialog = Some(Dialog::NewFolder(AskDialog::ask_text(
                egui::Id::unique("vault-new-folder"),
                "New folder",
                "Folder name:",
                "",
            )));
        }
        if has_sel {
            ui.add(Text::new(format!("{} selected", self.selected.len())).tone(Tone::Muted));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if has_sel && ui.add(Button::danger("🗑 Delete")).clicked() {
                self.ask_delete(self.selected.iter().cloned().collect());
            }
            if has_kept
                && ui
                    .add(Button::new("🔒 Re-encrypt"))
                    .on_hover_text("Pull the kept copies back in and wipe them from disk")
                    .clicked()
            {
                self.touch();
                acts.push(Act::Job(Job::Reencrypt {
                    at: self.path.clone(),
                    names: self.selected.iter().cloned().collect(),
                }));
            }
            if has_sel
                && ui
                    .add(Button::primary("💾 Decrypt (keep)"))
                    .on_hover_text("Decrypted copy stays on disk until you re-encrypt it")
                    .clicked()
            {
                self.decrypt_selected(index, false, acts);
            }
            if has_sel
                && ui
                    .add(Button::new("⏱ Decrypt (temp)"))
                    .on_hover_text("Decrypted copy is wiped when the vault locks")
                    .clicked()
            {
                self.decrypt_selected(index, true, acts);
            }
            if files.iter().any(|n| openable(n)) && ui.add(Button::new("▶ Open")).clicked() {
                self.touch();
                for n in files.iter().filter(|n| openable(n)) {
                    acts.push(Act::Job(Job::Open { at: self.path.clone(), name: n.clone() }));
                }
            }
        });
    }

    fn busy(&mut self, snap: &Snapshot) -> bool {
        if snap.busy.is_some() {
            self.show_message("Busy", "Please wait for the current operation to finish.", false);
            return true;
        }
        false
    }

    fn decrypt_selected(&mut self, index: &Index, temp: bool, acts: &mut Vec<Act>) {
        self.touch();
        let files = self.selected_files(index);
        if !files.is_empty() {
            acts.push(Act::Job(Job::Decrypt { at: self.path.clone(), names: files, temp }));
        }
        for folder in self.selected.iter().filter(|n| self.is_dir(index, n)) {
            acts.push(Act::Job(Job::DecryptFolder { at: self.path.clone(), name: folder.clone(), temp }));
        }
    }

    fn ask_delete(&mut self, names: Vec<String>) {
        self.touch();
        let text = format!(
            "Securely delete {} item(s) from the vault?\nKept decrypted copies are wiped too. This cannot be undone.",
            names.len()
        );
        let ask =
            AskDialog::confirm(egui::Id::unique("vault-delete"), "Delete", &text, "Delete", "Cancel", true);
        self.dialog = Some(Dialog::Delete(ask, names));
    }

    fn card_act(&mut self, act: CardAct, snap: &Snapshot, acts: &mut Vec<Act>) {
        self.touch();
        let index = &snap.index;
        match act {
            CardAct::Up => {
                let mut up = self.path.clone();
                up.pop();
                self.jump(up);
            }
            CardAct::Click(name, ctrl) => {
                if self.is_dir(index, &name) && !self.selected.contains(&name) && !ctrl {
                    let mut inner = self.path.clone();
                    inner.push(name);
                    self.jump(inner);
                } else {
                    (self.cursor, self.anchor) = (Some(name.clone()), Some(name.clone()));
                    if !self.selected.remove(&name) {
                        self.selected.insert(name);
                    }
                }
            }
            CardAct::Range(name) => {
                self.select_to(&name);
                self.cursor = Some(name);
            }
            CardAct::Double(name) => {
                if self.is_dir(index, &name) {
                    let mut inner = self.path.clone();
                    inner.push(name);
                    self.jump(inner);
                } else if openable(&name) {
                    acts.push(Act::Job(Job::Open { at: self.path.clone(), name }));
                }
            }
            CardAct::Pick(path, name) => self.picked = Some((path, name)),
            CardAct::Reveal(path, name, open_it) => {
                self.search.clear();
                self.jump(path);
                let is_dir = self.is_dir(index, &name);
                if open_it && is_dir {
                    self.path.push(name);
                } else if open_it {
                    if openable(&name) {
                        acts.push(Act::Job(Job::Open { at: self.path.clone(), name }));
                    }
                } else {
                    self.selected = BTreeSet::from([name]);
                }
            }
            CardAct::MoveInto(name, folder) => {
                if self.busy(snap) {
                    return;
                }
                let to = match folder {
                    Some(f) => {
                        let mut to = self.path.clone();
                        to.push(f);
                        to
                    }
                    None => self.path[..self.path.len().saturating_sub(1)].to_vec(),
                };
                acts.push(Act::Job(Job::Move { from: self.path.clone(), name, to }));
            }
            CardAct::Menu(name, what) => match what {
                MenuAct::Toggle => {
                    if !self.selected.remove(&name) {
                        self.selected.insert(name);
                    }
                }
                MenuAct::View => acts.push(Act::Job(Job::View { at: self.path.clone(), name })),
                MenuAct::Rename => {
                    if !self.busy(snap) {
                        let ask = AskDialog::ask_text(
                            egui::Id::unique("vault-rename"),
                            "Rename",
                            "New name:",
                            &name,
                        );
                        self.dialog = Some(Dialog::Rename(ask, name));
                    }
                }
                MenuAct::DecryptFolder(temp) => {
                    acts.push(Act::Job(Job::DecryptFolder { at: self.path.clone(), name, temp }));
                }
                MenuAct::Unpack => {
                    if !self.busy(snap) {
                        acts.push(Act::Job(Job::Unpack { at: self.path.clone(), name }));
                    }
                }
                MenuAct::Delete => self.ask_delete(vec![name]),
                MenuAct::Open => acts.push(Act::Job(Job::Open { at: self.path.clone(), name })),
                MenuAct::Decrypt(temp) => {
                    acts.push(Act::Job(Job::Decrypt { at: self.path.clone(), names: vec![name], temp }));
                }
                MenuAct::Reencrypt => {
                    acts.push(Act::Job(Job::Reencrypt { at: self.path.clone(), names: vec![name] }));
                }
            },
        }
    }
}

/// Where a step of `by` ends up among `all`; the first one when nothing was there yet.
fn stepped(at: Option<usize>, by: isize, all: usize) -> Option<usize> {
    let last = all.checked_sub(1)?;
    Some(at.map_or(0, |at| at.saturating_add_signed(by).min(last)))
}

fn options_menu(ui: &mut Ui, snap: &Snapshot, picked: &mut Vec<Opt>) {
    if snap.mode == Some(Mode::Real) {
        if menu::item(ui, "Change password…").clicked() {
            picked.push(Opt::ChangePassword);
        }
        if menu::item(ui, "Set / change decoy password…").clicked() {
            picked.push(Opt::Decoy);
        }
        if snap.has_decoy && menu::danger(ui, "Remove decoy password").clicked() {
            picked.push(Opt::RemoveDecoy);
        }
        if menu::item(ui, "Generate a new recovery key…").clicked() {
            picked.push(Opt::NewRecovery);
        }
        menu::separator(ui);
    }
    if menu::item(ui, "Check vault (look for lost files)").clicked() {
        picked.push(Opt::Check);
    }
    if menu::item(ui, "Open decrypted-files folder").clicked() {
        picked.push(Opt::OutFolder(snap.out.clone()));
    }
    if menu::item(ui, "Vault settings…").clicked() {
        picked.push(Opt::Settings);
    }
    menu::separator(ui);
    if menu::item(ui, "🔒 Lock now").clicked() {
        picked.push(Opt::Lock);
    }
}

impl VaultWindow {
    fn option(&mut self, opt: Opt, acts: &mut Vec<Act>) {
        self.touch();
        match opt {
            Opt::ChangePassword => {
                let d = PasswordDialog::new("Change vault password", "New password:").confirm();
                self.dialog = Some(Dialog::ChangePassword(d));
            }
            Opt::Decoy => {
                let d =
                    PasswordDialog::new("Decoy password", "Decoy password (opens an empty-looking vault):")
                        .confirm();
                self.dialog = Some(Dialog::Decoy(d));
            }
            Opt::RemoveDecoy => {
                let ask = AskDialog::confirm(
                    egui::Id::unique("vault-remove-decoy"),
                    "Decoy",
                    "Remove the decoy password and its contents?",
                    "Remove",
                    "Cancel",
                    true,
                );
                self.dialog = Some(Dialog::RemoveDecoy(ask));
            }
            Opt::NewRecovery => {
                let ask = AskDialog::confirm(
                    egui::Id::unique("vault-new-recovery"),
                    "Recovery key",
                    "The old recovery key will stop working. Continue?",
                    "Yes",
                    "No",
                    false,
                );
                self.dialog = Some(Dialog::NewRecovery(ask));
            }
            Opt::OutFolder(path) => acts.push(Act::OpenFolder(path)),
            Opt::Settings => acts.push(Act::OpenSettings),
            Opt::Check => acts.push(Act::Job(Job::Check)),
            Opt::Lock => acts.push(Act::Close),
        }
    }

    /// The window's own dialogs, drawn inside it.
    fn dialogs(&mut self, ctx: &egui::Context, snap: &Snapshot, acts: &mut Vec<Act>) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let path = self.path.clone();
        let keep = match &mut dialog {
            Dialog::Message(d) => d.show(ctx) == Outcome::Open,
            Dialog::RecoveryKey(d) => d.show_here(ctx) == Outcome::Open,
            Dialog::AddChoice(d, paths) => match d.show(ctx) {
                Outcome::Open => true,
                Outcome::Accepted(choice) => {
                    let move_them = choice == "Move";
                    acts.push(Act::Job(Job::Add { paths: std::mem::take(paths), at: path, move_them }));
                    false
                }
                Outcome::Cancelled => false,
            },
            Dialog::Delete(d, names) => match d.show(ctx) {
                Outcome::Open => true,
                Outcome::Accepted(_) => {
                    acts.push(Act::Job(Job::Delete { at: path, names: std::mem::take(names) }));
                    false
                }
                Outcome::Cancelled => false,
            },
            Dialog::NewFolder(d) => match d.show(ctx) {
                Outcome::Open => true,
                Outcome::Accepted(_) => {
                    let name = d.text().trim().to_owned();
                    if bad_name(d, &name, "Folder name:") {
                        true
                    } else {
                        if !name.is_empty() {
                            acts.push(Act::Job(Job::NewFolder { at: path, name }));
                        }
                        false
                    }
                }
                Outcome::Cancelled => false,
            },
            Dialog::Rename(d, old) => match d.show(ctx) {
                Outcome::Open => true,
                Outcome::Accepted(_) => {
                    let new_name = d.text().trim().to_owned();
                    if bad_name(d, &new_name, "New name:") {
                        true
                    } else {
                        if !new_name.is_empty() {
                            acts.push(Act::Job(Job::Rename { at: path, name: old.clone(), new_name }));
                        }
                        false
                    }
                }
                Outcome::Cancelled => false,
            },
            Dialog::ChangePassword(d) => match d.show_here(ctx) {
                Answer::Open => true,
                Answer::Ok(pw) => {
                    acts.push(Act::Job(Job::SetPassword(pw)));
                    false
                }
                _ => false,
            },
            Dialog::Decoy(d) => match d.show_here(ctx) {
                Answer::Open => true,
                Answer::Ok(pw) if snap.has_decoy => {
                    let ask = AskDialog::confirm(
                        egui::Id::unique("vault-replace-decoy"),
                        "Decoy",
                        "Replacing the decoy password discards the decoy vault's current contents. Continue?",
                        "Yes",
                        "No",
                        false,
                    );
                    self.dialog = Some(Dialog::DecoyReplace(ask, pw));
                    return;
                }
                Answer::Ok(pw) => {
                    acts.push(Act::Job(Job::SetDecoy(Some(pw))));
                    false
                }
                _ => false,
            },
            Dialog::DecoyReplace(d, pw) => match d.show(ctx) {
                Outcome::Open => true,
                Outcome::Accepted(_) => {
                    acts.push(Act::Job(Job::SetDecoy(Some(std::mem::take(pw)))));
                    false
                }
                Outcome::Cancelled => false,
            },
            Dialog::RemoveDecoy(d) => match d.show(ctx) {
                Outcome::Open => true,
                Outcome::Accepted(_) => {
                    acts.push(Act::Job(Job::SetDecoy(None)));
                    false
                }
                Outcome::Cancelled => false,
            },
            Dialog::RecoveryCopy(d) => match d.show(ctx) {
                Outcome::Open => true,
                Outcome::Accepted(_) => {
                    acts.push(Act::Job(Job::DeleteRecoveryCopy));
                    false
                }
                Outcome::Cancelled => false,
            },
            Dialog::NewRecovery(d) => match d.show(ctx) {
                Outcome::Open => true,
                Outcome::Accepted(_) => {
                    acts.push(Act::Job(Job::NewRecoveryKey));
                    false
                }
                Outcome::Cancelled => false,
            },
        };
        if keep {
            self.dialog = Some(dialog);
        }
    }

    pub fn has_dialog(&self) -> bool {
        self.dialog.is_some()
    }
}

/// Says in the dialog itself why a name will not do; what was typed stays.
fn bad_name(dialog: &mut AskDialog, name: &str, label: &str) -> bool {
    if name.is_empty() || lum_vault::files::is_name(name) {
        return false;
    }
    dialog.set_message(&format!("{}\n\n{label}", lum_vault::VaultError::BadName(name.to_owned())));
    true
}

enum Opt {
    Check,
    ChangePassword,
    Decoy,
    RemoveDecoy,
    NewRecovery,
    OutFolder(PathBuf),
    Settings,
    Lock,
}

/// A file or folder in the grid.
struct Card<'a> {
    name: &'a str,
    is_dir: bool,
    /// For files: whether a kept decrypted copy exists.
    kept: Option<bool>,
    up: bool,
    selected: bool,
    /// Search results say which folder they are in.
    where_: Option<&'a str>,
    thumb: Option<&'a TextureHandle>,
    size: String,
    date: String,
    as_list: bool,
}

impl Card<'_> {
    fn draw(&self, ui: &mut Ui, rect: Rect, tokens: &Tokens) -> egui::Response {
        let id = ui.scope_id().with(("vault-card", self.name, self.where_));
        let r = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        let label = if self.up { ".. (up)".to_owned() } else { self.name.to_owned() };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let drop_target = self.is_dir && r.dnd_hover_payload::<String>().is_some_and(|d| *d != self.name);
        let hot = self.selected || drop_target;
        let (fill, border) = if hot {
            (tokens.p.primary_muted, tokens.p.primary)
        } else if r.hovered() {
            (tokens.p.bg_card_hover, tokens.p.primary)
        } else {
            (tokens.p.bg_card, tokens.p.border)
        };
        let p = ui.painter();
        p.rect_filled(rect, tokens.r(), fill);
        p.rect_stroke(rect, tokens.r(), Stroke::new(1.0, border), StrokeKind::Inside);
        let side = if self.as_list { rect.height() - 8.0 } else { THUMB };
        let icon_rect =
            Rect::from_min_size(pos2(rect.min.x + 10.0, rect.center().y - side / 2.0), vec2(side, side));
        match self.thumb {
            Some(texture) => {
                p.image(
                    texture.id(),
                    icon_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let glyph = if self.up { "⬆" } else { icon(self.name, self.is_dir) };
                p.text(
                    icon_rect.center(),
                    Align2::CENTER_CENTER,
                    glyph,
                    tokens.font(18.0, Weight::Regular, false),
                    tokens.p.text_primary,
                );
            }
        }
        let mut right = if self.kept.is_some() { rect.max.x - 30.0 } else { rect.max.x - 8.0 };
        let small = tokens.font(10.5, Weight::Regular, false);
        if self.as_list && self.where_.is_none() && !self.up {
            for (text, x) in [(&self.date, 40.0), (&self.size, 140.0)] {
                let at = pos2(rect.max.x - x, rect.center().y);
                p.text(at, Align2::RIGHT_CENTER, text, small.clone(), tokens.p.text_muted);
            }
            right = rect.max.x - 230.0;
        }
        let text_left = icon_rect.max.x + 8.0;
        let max_w = (right - text_left).max(10.0);
        let name_job = Text::new(label.as_str()).px(13.0).elide().job(tokens);
        let mut name_job = name_job;
        name_job.wrap.max_width = max_w;
        name_job.wrap.max_rows = 1;
        name_job.wrap.break_anywhere = true;
        let name_galley = p.layout_job(name_job);
        let under = self.where_.map(|w| format!("in {w}")).filter(|_| !self.as_list);
        let under = under.or_else(|| (!self.as_list && !self.size.is_empty()).then(|| self.size.clone()));
        match under {
            Some(under) => {
                let mut job = Text::new(under).px(10.0).tone(Tone::Muted).job(tokens);
                job.wrap.max_width = max_w;
                job.wrap.max_rows = 1;
                let where_galley = p.layout_job(job);
                let total = name_galley.size().y + where_galley.size().y;
                let top = rect.center().y - total / 2.0;
                let name_h = name_galley.size().y;
                p.galley(pos2(text_left, top), name_galley, tokens.p.text_primary);
                p.galley(pos2(text_left, top + name_h), where_galley, tokens.p.text_muted);
            }
            None => {
                p.galley(
                    pos2(text_left, rect.center().y - name_galley.size().y / 2.0),
                    name_galley,
                    tokens.p.text_primary,
                );
            }
        }
        if let Some(kept) = self.kept {
            let lock = if kept { "🔓" } else { "🔒" };
            let at = pos2(rect.max.x - 18.0, rect.center().y);
            p.text(
                at,
                Align2::CENTER_CENTER,
                lock,
                tokens.font(12.0, Weight::Regular, false),
                tokens.p.text_secondary,
            );
        }
        let tip = match (self.where_, self.kept) {
            (Some(w), _) => format!("{w}/{}", self.name),
            (None, Some(true)) => format!("{}\n{}\nA decrypted copy exists on disk", self.name, self.date),
            (None, Some(false)) => format!("{}\n{}\nEncrypted", self.name, self.date),
            (None, None) => self.name.to_owned(),
        };
        r.on_hover_text(tip)
    }
}

/// A dashed rounded border, as the drop zone's `2px dashed`.
pub(crate) fn dashed(p: &egui::Painter, rect: Rect, radius: f32, colour: Color32) {
    let r = rect.shrink(1.0);
    let stroke = Stroke::new(2.0, colour);
    let (dash, gap) = (6.0, 4.0);
    let line = |from: egui::Pos2, to: egui::Pos2| {
        p.extend(egui::Shape::dashed_line(&[from, to], stroke, dash, gap));
    };
    line(pos2(r.min.x + radius, r.min.y), pos2(r.max.x - radius, r.min.y));
    line(pos2(r.min.x + radius, r.max.y), pos2(r.max.x - radius, r.max.y));
    line(pos2(r.min.x, r.min.y + radius), pos2(r.min.x, r.max.y - radius));
    line(pos2(r.max.x, r.min.y + radius), pos2(r.max.x, r.max.y - radius));
    for (c, a0) in [
        (pos2(r.min.x + radius, r.min.y + radius), 180.0f32),
        (pos2(r.max.x - radius, r.min.y + radius), 270.0),
        (pos2(r.max.x - radius, r.max.y - radius), 0.0),
        (pos2(r.min.x + radius, r.max.y - radius), 90.0),
    ] {
        let points: Vec<egui::Pos2> = (0..=6)
            .map(|i| {
                let a = (a0 + 15.0 * i as f32).to_radians();
                c + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        p.add(egui::Shape::line(points, stroke));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_icons_and_the_lock_label() {
        assert!(openable("Photo.JPG"));
        assert!(!openable("archive.zip"));
        assert!(!openable(".png"), "a dot file has no extension");
        assert_eq!(icon("a.mp3", false), "🎵");
        assert_eq!(icon("a.7z", false), "📦");
        assert_eq!(icon("a", false), "📄");
        assert_eq!(icon("a.png", true), "📁");
        assert_eq!(lock_label(Duration::from_secs(300)), "🔐 locks in 6 min");
        assert_eq!(lock_label(Duration::from_secs(299)), "🔐 locks in 5 min");
        assert_eq!(lock_label(Duration::ZERO), "🔐 locks in 1 min");
    }

    #[test]
    fn the_glyphs_are_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        let font = crate::fonts::font(18.0, Weight::Regular, false);
        for glyph in [
            '📁', '🖼', '🎬', '🎵', '📕', '📝', '🐍', '📦', '📄', '🔒', '🔓', '🔐', '⬆', '⚙', '💾', '⏱', '▶',
            '🗑', '☑', '✎', '📤', '›',
        ] {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, glyph)), "{glyph} is missing");
        }
    }
}
