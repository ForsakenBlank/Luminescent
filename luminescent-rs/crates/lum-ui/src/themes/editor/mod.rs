//! The theme editor (`ThemeDialog` in `ui/themes_page.py`): everything about one theme in three columns.
//! Left: the parts of it (General, Colours, every module, Notifications…); middle: that part's settings;
//! right: a live preview. Drag the lines between the columns to resize them. Changes show in the preview at
//! once but only reach the theme when Save is pressed; Undo and Redo walk through the steps meanwhile.

use std::path::PathBuf;

use egui::{Align, Context, Id, Key, Layout, Modifiers, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use lum_theme::history::{History, Recent, note_change};
use lum_theme::{Role, Theme, ThemeStore};
use serde_json::{Map, Value, json};

use crate::dialog::{AskDialog, Outcome};
use crate::panel::{FloatingPanel, Geometry};
use crate::picker::{ColourDialog, Picked, PickerEvent, PickerKind};
use crate::text::caps;
use crate::theme::{Palette, Tokens, Tone};
use crate::themes::page::{FileAsk, FileJob};
use crate::themes::previews::Reg;
use crate::themes::{EditorAsk, Env, MODULES};
use crate::widgets::{Button, IconButton, tip};
use desktop::put as desktop_put;
use tools::{BulkDialog, Tool};
use values::{Fields, picked_from_value, value_of};

mod desktop;
mod nav;
mod pages;
mod preview;
pub mod tools;
mod values;

/// How long a run of small edits (dragging in the colour picker) counts as one step to undo.
const BURST: f64 = 0.7;
const FOOTER: f32 = 54.0;
const SIDE_MIN: f32 = 170.0;
const PREVIEW_MIN: f32 = 260.0;
const MIDDLE_MIN: f32 = 380.0;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Page {
    General,
    Colours,
    Applied,
    /// The navigation bar the theme brings.
    Bar,
    /// A page of the desktop around Luminescent (`caelestia_colours`, `caelestia_look`, `glass`, `borders`,
    /// `terminal`, `extras`).
    Desktop(&'static str),
    /// The look of one module, or of `toasts` or `alerts`.
    Section(String),
}

pub(super) const DESKTOP: [(&str, &str, &str); 6] = [
    ("caelestia_colours", "◐", "Caelestia colours"),
    ("caelestia_look", "◐", "Caelestia look"),
    ("glass", "▢", "Glass"),
    ("borders", "▭", "Window borders"),
    ("terminal", "▣", "Terminal"),
    ("extras", "✧", "Cursor and more"),
];

/// Parts of a theme that can have their own look besides the modules: key, title, icon, what it covers.
pub(super) const EXTRA: [(&str, &str, &str, &str); 2] = [
    ("toasts", "Notifications", "◔", "The notification cards in the corner of the screen."),
    ("alerts", "Warnings on screen", "⚠", "The big warnings in the middle of the screen (Automation)."),
];

/// What a question the editor asked is for.
#[derive(Debug)]
enum Ask {
    Reset(String),
    Discard,
    /// Another theme's settings were asked for while there are changes here.
    Switch(String),
    Message,
    /// The Caelestia extras on (`true`) or off.
    Extras(bool),
    Lock,
}

/// A colour being picked in the shared dialog, and what it was before, for Cancel (`None`: it was not set).
#[derive(Debug)]
struct Picking {
    target: String,
    before: Option<Picked>,
}

/// What the app has to do after a frame of the editor.
#[derive(Debug, Default)]
pub struct EditorOut {
    pub files: Vec<FileAsk>,
    /// Hotkeys must not fire while a key is being recorded (`Some(true)`), and may again afterwards.
    pub suspend_keys: Option<bool>,
    pub asks: Vec<EditorAsk>,
    /// "Save and use": switch to this theme.
    pub apply: Option<String>,
}

#[derive(Debug)]
pub struct ThemeEditor {
    panel: FloatingPanel,
    id: String,
    t: Theme,
    fields: Fields,
    /// The theme as it was when the editor opened.
    saved: Value,
    history: History,
    /// The theme as the last step left it.
    stepped: Value,
    recents: Vec<Recent>,
    page: Page,
    /// The filter over the pages, and "Only changed".
    page_search: String,
    only_changed: bool,
    /// The background picture and the font, for the preview.
    pictures: crate::themes::pictures::Pictures,
    /// The colour the pointer is on (lit up in the preview), and one the preview was clicked on (its row
    /// scrolls into view and flashes).
    hover: Option<Role>,
    jump: Option<Role>,
    flash: Option<(Role, f64)>,
    reg: Reg,
    status: String,
    /// Something changed this frame.
    changed: bool,
    /// When the last edit was made, until it is a step of its own.
    edited_at: Option<f64>,
    restoring: bool,
    picking: Option<Picking>,
    ask: Option<(Ask, AskDialog)>,
    tool: Option<BulkDialog>,
    recording: bool,
    /// The box that records was on screen this frame.
    recording_seen: bool,
    key_warning: String,
    wallpaper_missing: bool,
    checked_wallpaper: bool,
    left: f32,
    right: f32,
    /// "Keep my colour in the shades", read from the store every frame.
    keep_shades: bool,
    /// What the desktop pages ask of the app, handed over at the end of the frame.
    asks: Vec<EditorAsk>,
    /// The colours of the scheme Caelestia uses now.
    cael_now: Vec<(String, String)>,
    cael_search: String,
    cael_only_set: bool,
    /// The Caelestia colour the pointer is on (lit up in the preview), one the preview was clicked on, and one
    /// that flashes after the jump.
    cael_hover: Option<String>,
    cael_jump: Option<String>,
    cael_flash: Option<(String, f64)>,
    /// How solid Caelestia's panels are with this theme, for the quick tools' picture.
    cael_solid_now: f32,
    /// `appearance.contrast_warnings`: say when a text is hard to read.
    contrast: bool,
    /// Closed by Save or by giving up.
    pub finished: bool,
    /// The theme to open once this one is closed.
    pub next: Option<String>,
}

/// The theme to store: what was edited since `base`, over what the store has `now` (a rename, another folder or a new
/// accent made while the editor was open).
fn merged(base: &Value, edited: Map<String, Value>, now: &Map<String, Value>) -> Map<String, Value> {
    let empty = Map::new();
    let base = base.as_object().unwrap_or(&empty);
    let mut out = now.clone();
    let keys: std::collections::BTreeSet<&String> = edited.keys().chain(base.keys()).collect();
    for key in keys {
        match (edited.get(key), base.get(key)) {
            (new, old) if new == old => {}
            // colour by colour, gradient by gradient
            (Some(Value::Object(new)), Some(old @ Value::Object(_)))
                if matches!(key.as_str(), "colours" | "gradients" | "modules" | "status") =>
            {
                let there = now.get(key).and_then(Value::as_object).unwrap_or(&empty);
                out.insert(key.clone(), Value::Object(merged(old, new.clone(), there)));
            }
            (Some(new), _) => {
                out.insert(key.clone(), new.clone());
            }
            (None, _) => {
                out.shift_remove(key);
            }
        }
    }
    out
}

impl ThemeEditor {
    pub fn new(theme: &Theme, recents: Vec<Recent>, near: Rect) -> ThemeEditor {
        let mut t = theme.clone();
        t.colours_mut();
        let gradients = t.gradients();
        t.set_gradients(&gradients);
        let fields = Fields::of(&t);
        let size = vec2(
            1240.0f32.min(near.width() - 40.0).max(820.0),
            820.0f32.min(near.height() - 40.0).max(540.0),
        );
        let mut panel = FloatingPanel::new(
            "theme-editor",
            "Theme settings",
            Geometry::from_rect(Rect::from_center_size(near.center(), size)),
        )
        .glass("dialogs")
        .min_size(vec2(820.0, 540.0));
        panel.opacity = 1.0;
        let mut editor = ThemeEditor {
            panel,
            id: theme.id().to_owned(),
            t,
            fields,
            saved: Value::Null,
            history: History::new(&Value::Null),
            stepped: Value::Null,
            recents,
            page: Page::General,
            page_search: String::new(),
            only_changed: false,
            pictures: crate::themes::pictures::Pictures::with_largest(640),
            hover: None,
            jump: None,
            flash: None,
            reg: Reg::default(),
            status: String::new(),
            changed: false,
            edited_at: None,
            restoring: false,
            picking: None,
            ask: None,
            tool: None,
            recording: false,
            recording_seen: false,
            key_warning: String::new(),
            wallpaper_missing: false,
            checked_wallpaper: false,
            left: 210.0,
            right: 380.0,
            keep_shades: false,
            asks: Vec::new(),
            cael_now: Vec::new(),
            cael_search: String::new(),
            cael_only_set: false,
            cael_hover: None,
            cael_jump: None,
            cael_flash: None,
            cael_solid_now: 1.0,
            contrast: true,
            finished: false,
            next: None,
        };
        let first = editor.snapshot();
        editor.saved = first.clone();
        editor.stepped = first.clone();
        editor.history = History::new(&first);
        editor.panel.open();
        editor
    }

    fn snapshot(&self) -> Value {
        Value::Object(self.result().0)
    }

    pub fn theme_id(&self) -> &str {
        &self.id
    }

    /// Every page by key, in the order of the left column.
    pub fn page_keys() -> Vec<String> {
        let mut keys =
            vec!["general".to_owned(), "colours".to_owned(), "applied".to_owned(), "nav".to_owned()];
        keys.extend(DESKTOP.iter().map(|d| d.0.to_owned()));
        keys.extend(EXTRA.iter().map(|e| e.0.to_owned()));
        keys.extend(MODULES.iter().map(|m| m.0.to_owned()));
        keys
    }

    /// Shows a page by key (for `--smoke` and the tests, which have no mouse).
    pub fn show_page(&mut self, key: &str) {
        self.page = match key {
            "general" => Page::General,
            "colours" => Page::Colours,
            "applied" => Page::Applied,
            "nav" => Page::Bar,
            other => match DESKTOP.iter().find(|d| d.0 == other) {
                Some(d) => Page::Desktop(d.0),
                None => Page::Section(other.to_owned()),
            },
        };
    }

    /// The picture tool, open on this picture.
    pub fn start_from_picture(&mut self, picture: PathBuf) {
        self.open_tool_with(Tool::Picture, Some(picture), self.panel.geometry.rect());
    }

    /// Opens quick tool number `index` of the Colours page (for `--smoke`); the picture tool reads `picture`.
    pub fn show_tool(&mut self, index: usize, picture: Option<PathBuf>) {
        self.show_tool_in("lum", index, picture);
    }

    /// The same for the quick tools of the Caelestia colours (`cael`) and terminal (`term`) pages.
    pub fn show_tool_in(&mut self, scope: &str, index: usize, picture: Option<PathBuf>) {
        if let Some((tool, _, _)) = tools::TOOLS.get(index) {
            let near = self.panel.geometry.rect();
            self.open_tool_in(tools::Scope::from_key(scope), *tool, picture, near);
        }
    }

    fn change(&mut self) {
        self.changed = true;
    }

    fn dirty(&self) -> bool {
        self.snapshot() != self.saved
    }

    // ── undo, redo and recent changes ──────────────────────────────────────

    fn commit(&mut self, label: &str) {
        self.edited_at = None;
        let now = self.snapshot();
        self.history.record(&now, label);
        self.stepped = now;
    }

    /// The edits since the last step, named after what they changed.
    fn commit_step(&mut self) {
        let now = self.snapshot();
        let label = values::step_label(&self.stepped, &now);
        self.commit(&label);
    }

    fn undo(&mut self) {
        self.commit_step();
        if let Some((label, value)) = self.history.undo() {
            self.restore(value);
            self.status = format!("UNDID: {}", label.to_uppercase());
        }
    }

    fn redo(&mut self) {
        self.commit_step();
        if let Some((label, value)) = self.history.redo() {
            self.restore(value);
            self.status = format!("REDID: {}", label.to_uppercase());
        }
    }

    /// Puts a snapshot back: the theme and the fields.
    fn restore(&mut self, value: Value) {
        let Value::Object(map) = value else { return };
        self.restoring = true;
        self.t = Theme(map);
        self.t.colours_mut();
        self.fields = Fields::of(&self.t);
        self.wallpaper_missing = false;
        self.checked_wallpaper = false;
        self.key_warning.clear();
        self.stepped = self.snapshot();
        self.change();
    }

    /// Many colours at once (a quick tool, putting one back): one step to undo and one entry in recent changes.
    /// `scope` is the theme's own colours (`lum`), Caelestia's (`cael`) or the terminal's (`term`). In the
    /// last two a `null` gives the colour back to Caelestia or to the theme.
    fn apply_bulk_in(&mut self, scope: &str, changes: Map<String, Value>, label: &str) {
        if changes.is_empty() {
            return;
        }
        if scope != "lum" {
            self.commit_step();
            self.close_recent();
            self.edit_desktop_colours(scope, changes, label);
            self.close_recent();
            self.commit(label);
            return;
        }
        self.commit_step();
        let old: Map<String, Value> = changes
            .keys()
            .filter_map(|k| Some((k.clone(), value_of(&self.global(Role::from_key(k)?)))))
            .collect();
        for (key, value) in &changes {
            if let (Some(role), Some(picked)) = (Role::from_key(key), picked_from_value(value)) {
                self.set_global(role, &picked);
            }
        }
        self.close_recent();
        note_change(&mut self.recents, "lum", old, changes, label, Map::new());
        self.close_recent();
        self.change();
        self.commit(label);
    }

    /// The newest entry of the recent changes is finished: the next change to the same colour is a new one.
    fn close_recent(&mut self) {
        if let Some(top) = self.recents.first_mut() {
            top.live = false;
        }
    }

    /// Changes colours of the `cael` or `term` scope and notes them. The step to undo is the caller's: a colour
    /// being dragged in the dialog calls this every frame, and the pause after it makes one step of the drag.
    fn edit_desktop_colours(&mut self, scope: &str, changes: Map<String, Value>, label: &str) {
        let path: &[&str] =
            if scope == "cael" { &["caelestia", "colours"] } else { &["terminal", "colours"] };
        let own = self.part(path);
        let new: Map<String, Value> = changes
            .into_iter()
            .map(|(k, v)| {
                let v =
                    v.as_str().and_then(lum_theme::Rgb::parse_strict).map_or(Value::Null, |c| json!(c.hex()));
                (k, v)
            })
            .filter(|(k, v)| own.get(k).unwrap_or(&Value::Null) != v)
            .collect();
        if new.is_empty() {
            return;
        }
        let old: Map<String, Value> =
            new.keys().map(|k| (k.clone(), own.get(k).cloned().unwrap_or(Value::Null))).collect();
        let base: Map<String, Value> = if scope == "cael" {
            new.keys()
                .filter_map(|k| {
                    self.cael_now.iter().find(|(n, _)| n == k).map(|(_, v)| (k.clone(), json!(v)))
                })
                .collect()
        } else {
            Map::new()
        };
        self.edit_part(path, |d| {
            for (k, v) in &new {
                desktop_put(d, k, v.clone());
            }
        });
        note_change(&mut self.recents, scope, old, new, label, base);
    }

    fn reset_recent(&mut self, index: usize) {
        let Some(r) = self.recents.get(index).cloned() else { return };
        self.apply_bulk_in(&r.scope, r.old, &format!("Back: {}", r.label));
    }

    // ── the colour dialog ──────────────────────────────────────────────────

    /// Opens the shared colour dialog for `target`. `before` is what Cancel puts back, which is not always what
    /// the dialog starts on: `None` for a part's colour that followed the theme, the plain colour for ◐.
    #[allow(clippy::too_many_arguments)]
    fn pick(
        &mut self,
        picker: &mut ColourDialog,
        target: String,
        title: &str,
        start: Picked,
        gradient: bool,
        before: Option<Picked>,
    ) {
        picker.open(&target, title, start, gradient, self.panel.geometry.rect());
        self.picking = Some(Picking { target, before });
    }

    /// Opens the colour dialog for a colour that may be unset (`was_set` false): Cancel unsets it again.
    fn pick_optional(
        &mut self,
        picker: &mut ColourDialog,
        target: String,
        title: &str,
        start: Picked,
        was_set: bool,
    ) {
        picker.open(&target, title, start.clone(), false, self.panel.geometry.rect());
        self.picking = Some(Picking { target, before: was_set.then_some(start) });
    }

    /// What the colour dialog said; false when the colour was not asked for by the editor.
    pub fn picked(&mut self, event: &PickerEvent) -> bool {
        let Some(target) = event.target.strip_prefix("editor:") else { return false };
        match &event.kind {
            PickerKind::Live(p) | PickerKind::Done(p) => self.set_by_target(target, Some(p.clone())),
            PickerKind::Cancelled => {
                let before = self.picking.take().filter(|p| p.target == event.target).and_then(|p| p.before);
                match (target.strip_prefix("tool:"), &mut self.tool) {
                    (Some(key), Some(tool)) => tool.cancel_pick(key),
                    _ => self.set_by_target(target, before),
                }
            }
        }
        if matches!(event.kind, PickerKind::Done(_)) {
            self.picking = None;
            // the next pick of the same colour is a change of its own
            self.close_recent();
        }
        true
    }

    fn set_by_target(&mut self, target: &str, value: Option<Picked>) {
        let mut parts = target.splitn(3, ':');
        match (parts.next(), parts.next(), parts.next()) {
            (Some("role"), Some(role), _) => {
                if let (Some(role), Some(value)) = (Role::from_key(role), value) {
                    self.set_global_tracked(role, &value);
                }
            }
            (Some("section"), Some(key), Some(part)) => {
                if part == "accent" {
                    self.set_section_accent(key, value.map(|v| v.first()));
                } else if let Some(role) = Role::from_key(part) {
                    self.set_section_role(key, role, value.as_ref());
                }
            }
            (Some("tool"), Some(key), _) => {
                if let (Some(tool), Some(value)) = (&mut self.tool, value) {
                    tool.picked(key, value.first());
                }
            }
            (Some("status"), Some(key), _) => {
                let v = value.map_or(Value::Null, |v| json!(v.first().hex()));
                let key = key.to_owned();
                self.edit_part(&["status"], |d| desktop_put(d, &key, v));
            }
            (Some("cael"), Some(key), _) => self.set_cael(key, value.map(|v| v.first())),
            (Some("term"), Some(key), _) => self.set_term_colour(key, value.map(|v| v.first())),
            (Some("border"), Some(key), _) => {
                let v = value.map_or(Value::Null, |v| json!(v.first().hex()));
                let key = key.to_owned();
                self.edit_part(&["borders"], |d| {
                    desktop_put(d, &key, v);
                    if d.contains_key("active2") && !d.contains_key("angle") {
                        d.insert("angle".into(), json!(45));
                    }
                });
            }
            (Some(part @ ("cursor" | "cmatrix")), Some(key), _) => {
                let v = value.map_or(Value::Null, |v| json!(v.first().hex()));
                let key = key.to_owned();
                self.edit_part(&[part], |d| desktop_put(d, &key, v));
            }
            _ => {}
        }
    }

    /// A file dialog the editor asked for came back.
    pub fn file_chosen(&mut self, field: &str, path: Option<PathBuf>, near: Rect) {
        let Some(path) = path else { return };
        if let Some(field) = field.strip_prefix("desktop:") {
            self.desktop_file(field, &path);
            return;
        }
        if let Some(scope) = field.strip_prefix("tool:picture:") {
            let scope = tools::Scope::from_key(scope);
            self.open_tool_in(scope, Tool::Picture, Some(path), near);
            return;
        }
        let text = path.to_string_lossy().into_owned();
        match field {
            "background_image" => self.fields.background_image = text,
            "icon" => self.fields.icon = text,
            "wallpaper" => {
                self.fields.wallpaper = text;
                self.wallpaper_missing = false;
            }
            "tool:picture" => {
                self.open_tool_with(Tool::Picture, Some(path), near);
                return;
            }
            _ => return,
        }
        self.change();
    }

    // ── the quick tools ────────────────────────────────────────────────────

    fn open_tool(&mut self, tool: Tool, out: &mut EditorOut) {
        if tool == Tool::Picture {
            let request = lum_platform::dialogs::Request::new("Choose a picture")
                .folder(Some(lum_core::paths::user_home()))
                .filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp", "gif"]);
            out.files.push(FileAsk { job: FileJob::Browse("tool:picture".into()), save: false, request });
        } else {
            self.open_tool_with(tool, None, self.panel.geometry.rect());
        }
    }

    fn open_tool_with(&mut self, tool: Tool, picture: Option<PathBuf>, near: Rect) {
        self.open_tool_in(tools::Scope::Lum, tool, picture, near);
    }

    /// A quick tool on the theme's own colours, Caelestia's or the terminal's.
    fn open_tool_in(&mut self, scope: tools::Scope, tool: Tool, picture: Option<PathBuf>, near: Rect) {
        let before = match scope {
            tools::Scope::Lum => lum_theme::tones::Colours::from_iter(
                Role::ALL.iter().map(|role| (role.key().to_owned(), self.t.role_value(*role).solid().hex())),
            ),
            tools::Scope::Cael => self.cael_values(),
            tools::Scope::Term => self.term_values(),
        };
        let terminal = self.t.0.get("terminal").and_then(|v| v.as_object()).cloned().unwrap_or_default();
        let mut dialog = BulkDialog::new_in(scope, tool, before, self.t.palette(), picture, self.keep_shades)
            .with_look(self.cael_solid_now, terminal);
        dialog.open(near);
        self.tool = Some(dialog);
    }

    /// A quick tool of a desktop page; the picture tool asks for its picture first.
    fn open_scoped_tool_out(&mut self, scope: tools::Scope, tool: Tool, out: &mut EditorOut) {
        if tool == Tool::Picture {
            let request = lum_platform::dialogs::Request::new("Choose a picture")
                .folder(Some(lum_core::paths::user_home()))
                .filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp", "gif"]);
            let job = FileJob::Browse(format!("tool:picture:{}", scope.key()));
            out.files.push(FileAsk { job, save: false, request });
        } else {
            self.open_tool_in(scope, tool, None, self.panel.geometry.rect());
        }
    }

    fn open_scoped_tool(&mut self, scope: tools::Scope, tool: Tool) {
        self.open_tool_in(scope, tool, None, self.panel.geometry.rect());
    }

    // ── closing ────────────────────────────────────────────────────────────

    /// Save: the theme goes back into the store, and the recent changes stay with it for next time.
    fn save(&mut self, store: &mut ThemeStore) {
        let mut t = self.result();
        match store.get(&self.id) {
            Some(now) => t = Theme(merged(&self.saved, t.0, &now.0)),
            None => {
                // deleted meanwhile: the edits come back as the theme they were made on
                store.add(t.clone());
                let text =
                    format!("{} was deleted while you were editing it, so it was added again.", t.name());
                self.asks.push(EditorAsk::Notify("Themes".into(), text));
            }
        }
        store.update_theme(t);
        store.set_recent_changes(&self.id, &self.recents);
        self.panel.close();
        self.finished = true;
    }

    /// Cancel, the ✕ and Esc: asks first when there are changes.
    fn cancel(&mut self, ctx: &Context) {
        if self.dirty() {
            let dialog = AskDialog::confirm(
                Id::unique("theme-editor-ask"),
                "Unsaved changes",
                "Close without saving your changes to this theme?",
                "Discard",
                "Keep editing",
                true,
            );
            self.ask = Some((Ask::Discard, dialog));
            ctx.request_repaint();
        } else {
            self.panel.close();
            self.finished = true;
        }
    }

    /// Another theme's settings were asked for. True when this window can go at once; else it asks first.
    pub fn leave_for(&mut self, id: &str) -> bool {
        if !self.dirty() {
            return true;
        }
        let text = format!("Save your changes to {} first?", self.fields.name);
        let dialog = AskDialog::choose(
            Id::unique("theme-editor-ask"),
            "Unsaved changes",
            &text,
            &["Save", "Discard"],
            "Keep editing",
        );
        self.ask = Some((Ask::Switch(id.to_owned()), dialog));
        self.raise();
        false
    }

    /// Brings the window to the front.
    pub fn raise(&mut self) {
        self.panel.open();
    }

    /// What picking an accent does, for tests, which have no colour dialog to click in.
    pub fn set_accent_for_test(&mut self, hex: &str) {
        self.set_by_target("role:primary", picked_from_value(&json!(hex)));
    }

    /// The theme as the last pause in the editing left it.
    pub fn as_it_is(&self) -> Theme {
        Theme(self.stepped.as_object().cloned().unwrap_or_default())
    }

    pub fn is_recording(&self) -> bool {
        self.recording
    }

    fn message(&mut self, title: &str, text: &str) {
        self.ask = Some((Ask::Message, AskDialog::error(Id::unique("theme-editor-ask"), title, text)));
    }

    // ── a frame ────────────────────────────────────────────────────────────

    pub fn show(
        &mut self,
        ctx: &Context,
        store: &mut ThemeStore,
        picker: &mut ColourDialog,
        env: &Env<'_>,
    ) -> EditorOut {
        let mut out = EditorOut::default();
        self.keep_shades = store.keep_shades();
        if let Some(now) = env.now
            && now.scheme != self.cael_now
        {
            self.cael_now = now.scheme.clone();
        }
        let was_recording = self.recording;
        self.recording_seen = false;
        let mut panel = self.panel.clone();
        panel.set_title(&format!("Theme settings · {}", self.fields.name), "");
        let response = panel.show(ctx, |ui| self.body(ui, store, picker, env, &mut out));
        let was_open = self.panel.is_open();
        self.panel = panel;
        // the Esc that ends a recording is not the window's
        if response.escape && !self.finished && !was_recording && self.free(picker) {
            self.cancel(ctx);
        }
        if response.closed && was_open && self.ask.is_none() {
            // the ✕ was pressed: ask first when there is something to lose
            if self.dirty() {
                self.panel.open();
                self.cancel(ctx);
            } else {
                self.finished = true;
            }
        }
        self.tool_frame(ctx, picker);
        self.after_frame(ctx, picker);
        if self.recording && (!self.recording_seen || self.finished) {
            // another page, or closed: nothing is left that could end it, and every hotkey stayed off
            self.recording = false;
            out.suspend_keys = Some(false);
        }
        out.asks.append(&mut self.asks);
        out
    }

    /// Nothing is open over the editor, so Enter and Esc are its own.
    fn free(&self, picker: &ColourDialog) -> bool {
        self.ask.is_none() && !picker.is_open() && self.tool.is_none()
    }

    fn tool_frame(&mut self, ctx: &Context, picker: &mut ColourDialog) {
        let Some(tool) = &mut self.tool else { return };
        tool.show(ctx, picker);
        let applied = tool.applied.take();
        let finished = tool.finished;
        let scope = tool.scope().key();
        if let Some((changes, label)) = applied {
            self.apply_bulk_in(scope, changes, &label);
        }
        if finished {
            self.tool = None;
        }
    }

    fn ask_frame(&mut self, ctx: &Context, store: &mut ThemeStore) {
        let Some((kind, mut dialog)) = self.ask.take() else { return };
        match dialog.show(ctx) {
            Outcome::Open => self.ask = Some((kind, dialog)),
            Outcome::Cancelled => {}
            Outcome::Accepted(answer) => match kind {
                Ask::Switch(id) => {
                    if answer == "Save" {
                        self.save(store);
                    }
                    self.panel.close();
                    self.finished = true;
                    self.next = Some(id);
                }
                Ask::Reset(key) if DESKTOP.iter().any(|d| d.0 == key) => self.clear_desktop(&key),
                Ask::Reset(key) => self.clear_section(&key),
                Ask::Discard => {
                    self.panel.close();
                    self.finished = true;
                }
                Ask::Message => {}
                Ask::Extras(on) => {
                    self.asks.push(EditorAsk::Extras(on));
                    self.asks.push(EditorAsk::ReadNow);
                }
                Ask::Lock => self.asks.push(EditorAsk::LockScreen),
            },
        }
    }

    /// What follows from the changes of this frame: the unsaved note, the step to undo after a pause.
    fn after_frame(&mut self, ctx: &Context, _picker: &mut ColourDialog) {
        let now = ctx.input(|i| i.time);
        if std::mem::take(&mut self.changed) {
            self.status = if self.dirty() { "UNSAVED CHANGES".to_owned() } else { String::new() };
            if !std::mem::take(&mut self.restoring) {
                self.edited_at = Some(now);
            }
            ctx.request_repaint();
        }
        if let Some(at) = self.edited_at {
            if now - at >= BURST {
                self.commit_step();
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after_secs((BURST - (now - at)) as f32);
            }
        }
        if let Some((_, until)) = &self.cael_flash {
            if now >= *until {
                self.cael_flash = None;
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after_secs((until - now) as f32);
            }
        }
        if let Some((_, until)) = self.flash {
            if now >= until {
                self.flash = None;
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after_secs((until - now) as f32);
            }
        }
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        store: &mut ThemeStore,
        picker: &mut ColourDialog,
        env: &Env<'_>,
        out: &mut EditorOut,
    ) {
        let tokens = Tokens::of(ui.ctx());
        self.shortcuts(ui);
        let full = ui.available_rect_before_wrap();
        let footer = Rect::from_min_max(pos2(full.min.x, full.max.y - FOOTER), full.max);
        let main = Rect::from_min_max(full.min, pos2(full.max.x, footer.min.y));

        let total = main.width();
        self.left = self.left.clamp(SIDE_MIN, (total - MIDDLE_MIN - PREVIEW_MIN).max(SIDE_MIN));
        self.right = self.right.clamp(PREVIEW_MIN, (total - self.left - MIDDLE_MIN).max(PREVIEW_MIN));
        let side = Rect::from_min_size(main.min, vec2(self.left, main.height()));
        let preview = Rect::from_min_max(pos2(main.max.x - self.right, main.min.y), main.max);
        let middle = Rect::from_min_max(pos2(side.max.x, main.min.y), pos2(preview.min.x, main.max.y));

        self.hover = None;
        self.cael_hover = None;
        ui.scope_builder(UiBuilder::new().max_rect(side.shrink2(vec2(10.0, 0.0))), |ui| {
            self.sidebar(ui, env)
        });
        ui.scope_builder(UiBuilder::new().max_rect(middle), |ui| {
            self.middle(ui, store, picker, env, out);
        });
        ui.scope_builder(UiBuilder::new().max_rect(preview.shrink2(vec2(14.0, 14.0))), |ui| {
            self.preview(ui, env);
        });
        self.splitters(ui, main, side.max.x, preview.min.x, &tokens);
        self.footer(ui, footer, store, &tokens, env, out);
        // here and not after the panel: outside it `ctx` is the hidden main window, where nobody sees a question
        // and no key arrives
        if self.free(picker) && !self.recording && crate::dialog::enter_saves(ui.ctx()) {
            self.save(store);
        }
        self.ask_frame(ui.ctx(), store);
    }

    fn splitters(&mut self, ui: &mut Ui, main: Rect, left_x: f32, right_x: f32, tokens: &Tokens) {
        for (i, x) in [left_x, right_x].into_iter().enumerate() {
            let rect = Rect::from_min_max(pos2(x - 4.5, main.min.y), pos2(x + 4.5, main.max.y));
            let response = ui.interact(rect, Id::unique(("theme-editor-split", i)), Sense::drag());
            if response.hovered() || response.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            let colour =
                if response.hovered() || response.dragged() { tokens.p.primary } else { tokens.p.border };
            ui.painter().vline(x, main.y_range(), Stroke::new(1.0, colour));
            if response.dragged() {
                let dx = response.drag_delta().x;
                if i == 0 {
                    self.left += dx;
                } else {
                    self.right -= dx;
                }
            }
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui) {
        let redo = ui.input_mut(|i| {
            i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::COMMAND, Key::Y)
        });
        let undo = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z));
        if redo {
            self.redo();
        } else if undo {
            self.undo();
        }
    }

    fn footer(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        store: &mut ThemeStore,
        tokens: &Tokens,
        env: &Env<'_>,
        out: &mut EditorOut,
    ) {
        let round = (tokens.r() - 1.0).max(0.0) as u8;
        let low = egui::CornerRadius { nw: 0, ne: 0, sw: round, se: round };
        ui.painter().rect_filled(rect, low, tokens.p.bg_header);
        ui.painter().hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(1.0, tokens.p.border));
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(rect.shrink2(vec2(16.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if let Page::Section(key) = self.page.clone() {
                    let reset = ui.add(Button::danger("Reset this part"));
                    if tip(reset, "Everything on this page back to the theme's own look").clicked() {
                        self.ask_reset(key);
                    }
                }
                let undo = IconButton::new("↶").size(30.0).font_px(14.0).ghost();
                let label_undo = self.history.undo_label().map_or_else(
                    || "Nothing to undo".to_owned(),
                    |l| format!("Undo {} (Ctrl+Z)", l.to_lowercase()),
                );
                ui.add_enabled_ui(self.history.can_undo(), |ui| {
                    if tip(ui.add(undo), label_undo).clicked() {
                        self.undo();
                    }
                });
                let redo = IconButton::new("↷").size(30.0).font_px(14.0).ghost();
                let label_redo = self.history.redo_label().map_or_else(
                    || "Nothing to redo".to_owned(),
                    |l| format!("Redo {} (Ctrl+Shift+Z)", l.to_lowercase()),
                );
                ui.add_enabled_ui(self.history.can_redo(), |ui| {
                    if tip(ui.add(redo), label_redo).clicked() {
                        self.redo();
                    }
                });
                let mut live = env.live;
                let switch = ui.add(crate::widgets::Checkbox::new(&mut live, "Try it live"));
                if tip(switch, "Luminescent itself takes these colours while you work. Nothing is saved, and Cancel puts everything back.").changed() {
                    self.asks.push(EditorAsk::Setting("appearance.editor_live".into(), json!(live)));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui.add(Button::primary("Save")).clicked() {
                        self.save(store);
                    }
                    if store.active_id() != self.id
                        && tip(ui.add(Button::new("Save and use")), "Saves it and switches to it").clicked()
                    {
                        self.save(store);
                        out.apply = Some(self.id.clone());
                    }
                    if ui.add(Button::ghost("Cancel")).clicked() {
                        let ctx = ui.ctx().clone();
                        self.cancel(&ctx);
                    }
                    ui.add_space(8.0);
                    ui.add(crate::text::mono(self.status.clone()).px(10.5).spacing(0.04).tone(Tone::Muted));
                });
            },
        );
    }

    fn ask_reset(&mut self, key: String) {
        let text = format!("Put {} back to the theme's own look?", self.section_title(&key));
        let id = Id::unique("theme-editor-ask");
        self.ask = Some((Ask::Reset(key), AskDialog::confirm(id, "Reset", &text, "Reset", "Cancel", true)));
    }

    // ── the left column ────────────────────────────────────────────────────

    fn sidebar(&mut self, ui: &mut Ui, env: &Env<'_>) {
        ui.add_space(12.0);
        let width = ui.available_width();
        let search = crate::widgets::TextInput::new(&mut self.page_search).search();
        ui.add(search.hint("Find a page…").width(width).name("Find a page"));
        ui.add_space(6.0);
        if env.markers {
            ui.add(crate::widgets::Checkbox::new(&mut self.only_changed, "Only changed"));
        } else {
            self.only_changed = false;
        }
        let there = |key: &str| match key {
            "caelestia_colours" | "caelestia_look" | "glass" => env.caelestia && !cfg!(windows),
            "borders" => env.hyprland && !cfg!(windows),
            _ => true,
        };
        let theme = [
            (Page::General, "General"),
            (Page::Colours, "Colours"),
            (Page::Applied, "When it is applied"),
            (Page::Bar, "Navigation bar"),
        ];
        let desktop = DESKTOP.iter().filter(|(key, _, _)| there(key));
        let groups: [(&str, Vec<(Page, String)>); 4] = [
            ("THEME", theme.into_iter().map(|(page, title)| (page, title.to_owned())).collect()),
            (
                "DESKTOP",
                desktop.map(|(key, icon, title)| (Page::Desktop(key), format!("{icon}  {title}"))).collect(),
            ),
            (
                "PARTS",
                EXTRA
                    .iter()
                    .map(|(key, title, icon, _)| {
                        (Page::Section((*key).to_owned()), format!("{icon}  {title}"))
                    })
                    .collect(),
            ),
            (
                "MODULES",
                MODULES
                    .iter()
                    .map(|(key, icon, title)| (Page::Section((*key).to_owned()), format!("{icon}  {title}")))
                    .collect(),
            ),
        ];
        let now = self.result();
        let q = self.page_search.trim().to_lowercase();
        egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt("theme-editor-side").show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut any = false;
                for (heading, pages) in groups {
                    let shown: Vec<(Page, String, bool)> = pages
                        .into_iter()
                        .map(|(page, title)| {
                            let marked = env.markers && self.is_marked(&page, &now);
                            (page, title, marked)
                        })
                        .filter(|(_, title, marked)| {
                            title.to_lowercase().contains(&q) && (*marked || !self.only_changed)
                        })
                        .collect();
                    if shown.is_empty() {
                        continue;
                    }
                    any = true;
                    self.heading(ui, heading);
                    for (page, title, marked) in shown {
                        self.side_button(ui, page, &title, marked);
                    }
                }
                if !any {
                    ui.add_space(12.0);
                    let words =
                        if self.only_changed { "Nothing is changed here." } else { "No page matches." };
                    ui.add(crate::text::hint(words).wrap());
                }
                ui.add_space(12.0);
            },
        );
    }

    fn heading(&self, ui: &mut Ui, text: &str) {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.add(caps(text).px(10.5).semibold().spacing(0.14).tone(Tone::Muted));
        });
        ui.add_space(4.0);
    }

    fn side_button(&mut self, ui: &mut Ui, page: Page, text: &str, marked: bool) {
        let tokens = Tokens::of(ui.ctx());
        let selected = self.page == page;
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
        let role = if selected {
            Some(Role::PrimaryMuted)
        } else if response.hovered() {
            Some(Role::BgCardHover)
        } else {
            None
        };
        if let Some(role) = role {
            crate::paint::fill(ui.painter(), rect, tokens.rs(), &tokens, role, 1.0);
        }
        crate::widgets::focus::inner_ring(ui, &response, rect, tokens.rs(), &tokens);
        let colour = if selected { tokens.p.primary_text } else { tokens.p.text_secondary };
        ui.painter().text(
            pos2(rect.min.x + 10.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            tokens.font(12.5, crate::fonts::Weight::Regular, false),
            colour,
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let name = text.to_owned();
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &name));
        if marked {
            let dot = pos2(rect.max.x - 10.0, rect.center().y);
            ui.painter().circle_filled(dot, 3.0, tokens.p.primary);
            let key = match &page {
                Page::Desktop(key) => (*key).to_owned(),
                Page::Section(key) => key.clone(),
                _ => String::new(),
            };
            if !key.is_empty() {
                response.context_menu(|ui| {
                    if crate::widgets::menu::item(ui, "Reset this part…").clicked() {
                        self.ask_reset(key.clone());
                    }
                });
            }
            tip(response.clone(), "This theme gives it a look of its own");
        }
        if response.clicked() {
            self.page = page;
        }
    }

    pub(super) fn section_title(&self, key: &str) -> String {
        if let Some((_, _, title)) = DESKTOP.iter().find(|d| d.0 == key) {
            return (*title).to_owned();
        }
        if let Some((_, title, _, _)) = EXTRA.iter().find(|e| e.0 == key) {
            return (*title).to_owned();
        }
        MODULES.iter().find(|m| m.0 == key).map_or_else(|| key.to_owned(), |m| m.2.to_owned())
    }

    /// The palette of the theme as it is being edited.
    pub(super) fn palette(&self) -> lum_theme::Palette {
        self.result().palette()
    }

    pub(super) fn ui_palette(&self) -> Palette {
        Palette::from(&self.palette())
    }
}

#[cfg(test)]
mod tests {
    use lum_theme::Rgb;

    use super::*;

    fn editor() -> ThemeEditor {
        let theme = Theme::builtin("dark", "Dark");
        ThemeEditor::new(&theme, Vec::new(), Rect::from_min_size(pos2(0.0, 0.0), vec2(1360.0, 900.0)))
    }

    fn picker(dir: &tempfile::TempDir) -> ColourDialog {
        ColourDialog::new(dir.path().join("picker.json"), dir.path().join("colours.json"))
    }

    fn say(e: &mut ThemeEditor, target: &str, kind: PickerKind) {
        assert!(e.picked(&PickerEvent { target: target.to_owned(), kind }));
    }

    fn shade(n: u32) -> Picked {
        Picked::Colour(Rgb::from_u32(0x203040 + n))
    }

    #[test]
    fn steps_are_named_after_what_they_changed() {
        let mut e = editor();
        e.fields.radius = 22.0;
        e.commit_step();
        assert_eq!(e.history.undo_label(), Some("Corner radius"));
        e.set_section_accent("notes", Some(Rgb::from_u32(0x00FF_8800)));
        e.commit_step();
        assert_eq!(e.history.undo_label(), Some("Notes"));
        e.undo();
        assert_eq!(e.history.undo_label(), Some("Corner radius"));
        assert_eq!(e.history.redo_label(), Some("Notes"));
        e.set_global(Role::Primary, &Picked::Colour(Rgb::from_u32(0x0012_3456)));
        e.fields.glow = !e.fields.glow;
        e.commit_step();
        assert_eq!(e.history.undo_label(), Some("2 changes"));
    }

    #[test]
    fn the_second_pick_of_a_colour_is_a_change_of_its_own() {
        let mut e = editor();
        for n in [0x0011_1111, 0x0022_2222] {
            e.set_by_target("role:primary", Some(Picked::Colour(Rgb::from_u32(n))));
            say(&mut e, "editor:role:primary", PickerKind::Done(Picked::Colour(Rgb::from_u32(n))));
        }
        assert_eq!(e.recents.len(), 2);
    }

    #[test]
    fn a_key_that_can_not_be_used_leaves_the_old_one() {
        let mut theme = Theme::builtin("dark", "Dark");
        theme.set("hotkey", json!("ctrl+1"));
        let near = Rect::from_min_size(pos2(0.0, 0.0), vec2(1360.0, 900.0));
        let mut e = ThemeEditor::new(&theme, Vec::new(), near);
        e.fields.hotkey = "ctrl+2".to_owned();
        e.key_warning = "Already used by Notes".to_owned();
        assert_eq!(e.result().hotkey(), "ctrl+1");
        e.key_warning.clear();
        assert_eq!(e.result().hotkey(), "ctrl+2");
        e.fields.hotkey.clear();
        assert_eq!(e.result().hotkey(), "");
    }

    #[test]
    fn parts_with_a_look_of_their_own_are_marked_until_they_are_reset() {
        let mut e = editor();
        let notes = Page::Section("notes".to_owned());
        assert!(!e.is_marked(&notes, &e.result()));
        e.set_section_accent("notes", Some(Rgb::from_u32(0x00FF_8800)));
        assert!(e.is_marked(&notes, &e.result()));
        e.clear_section("notes");
        assert!(!e.is_marked(&notes, &e.result()));
        e.edit_part(&["borders"], |b| {
            b.insert("active".to_owned(), json!("#FF0000"));
        });
        assert!(e.is_marked(&Page::Desktop("borders"), &e.result()));
        e.clear_desktop("borders");
        assert!(!e.is_marked(&Page::Desktop("borders"), &e.result()));
    }

    #[test]
    fn cancel_leaves_a_parts_colour_following_the_theme() {
        let dir = tempfile::tempdir().expect("a folder");
        let (mut e, mut p) = (editor(), picker(&dir));
        let start = e.global(Role::BgCard);
        for (target, before) in [("section:notes:bg_card", None), ("section:notes:accent", None)] {
            let target = format!("editor:{target}");
            e.pick(&mut p, target.clone(), "Cards", start.clone(), true, before);
            say(&mut e, &target, PickerKind::Live(shade(1)));
            assert!(e.dirty());
            say(&mut e, &target, PickerKind::Cancelled);
            assert!(!e.dirty(), "{target} follows the theme again");
        }
    }

    #[test]
    fn cancel_after_making_a_gradient_gives_the_plain_colour_back() {
        let dir = tempfile::tempdir().expect("a folder");
        let (mut e, mut p) = (editor(), picker(&dir));
        let plain = e.global(Role::Primary);
        let gradient = Picked::Gradient(lum_theme::Gradient::from_colour(plain.first()));
        e.set_global_tracked(Role::Primary, &gradient);
        let target = "editor:role:primary";
        e.pick(&mut p, target.into(), "Accent", gradient, true, Some(plain.clone()));
        say(&mut e, target, PickerKind::Cancelled);
        assert_eq!(e.global(Role::Primary), plain);
        assert!(!e.dirty() && e.recents.is_empty(), "nothing is left of it: {:?}", e.recents);
    }

    #[test]
    fn a_drag_on_a_caelestia_or_terminal_colour_is_one_step_and_one_recent_change() {
        for target in ["editor:cael:primary", "editor:term:background"] {
            let mut e = editor();
            let clean = e.snapshot();
            for n in 0..50 {
                say(&mut e, target, PickerKind::Live(shade(n)));
            }
            say(&mut e, target, PickerKind::Done(shade(49)));
            assert_eq!(e.recents.len(), 1, "{target}");
            assert_ne!(e.snapshot(), clean);
            e.undo();
            assert_eq!(e.snapshot(), clean, "{target}: one undo goes back to before the drag");
        }
    }
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    #[test]
    fn saving_keeps_what_was_changed_elsewhere_meanwhile() {
        let map = |v: Value| v.as_object().cloned().unwrap_or_default();
        let base = json!({"name": "A", "folder": "", "radius": 10, "hotkey": "f9",
            "colours": {"primary": "#111111", "bg_base": "#222222"}});
        // here: another radius, another background, and the key taken away
        let edited = map(json!({"name": "A", "folder": "", "radius": 4,
            "colours": {"primary": "#111111", "bg_base": "#333333"}}));
        // meanwhile: renamed, moved, and "Use as accent"
        let now = map(json!({"name": "B", "folder": "work", "radius": 10, "hotkey": "f9",
            "colours": {"primary": "#AA0000", "bg_base": "#222222"}}));
        assert_eq!(
            Value::Object(merged(&base, edited, &now)),
            json!({"name": "B", "folder": "work", "radius": 4,
                "colours": {"primary": "#AA0000", "bg_base": "#333333"}})
        );
    }
}
