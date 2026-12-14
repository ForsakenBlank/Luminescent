//! The keys dialog (Python's `_KeysDialog`): a key combination or mouse button, and for a new Hyprland bind the
//! command it runs, or for one of your own keybinds what it does, its name and "Works while other keys are held".

use egui::{Align, Context, Id, Layout, PointerButton, Sense, Stroke, StrokeKind, Ui, vec2};
use lum_platform::hotkeys::{Os, keys, normalize, pretty};
use serde_json::{Map, Value, json};

use super::{DOES, OLD_VOLUME, SHORTCUTS};
use crate::dialog::{self, Outcome};
use crate::module::{Request, Services};
use crate::paint;
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::{Button, Checkbox, Combo, HotkeyField, TextInput, recorded_key, tip};

pub const HINT: &str = "Click the keys to type a combo (super+shift+g), press Record, or click the box above with \
                        a mouse button. A button or key with no name is recorded by its number (Key 191). Record \
                        can not see combos Hyprland already uses, so type those.";
pub const MOUSE_PAD: &str = "Click here with a mouse button (hold Ctrl, Alt, Shift or SUPER too if you like)";
pub const ALWAYS: &str = "Works while other keys are held";
const ALWAYS_TIP: &str = "Also fires while you hold other keys or Ctrl / Shift: walking (W) and sprinting (Ctrl) in a \
                          game and pressing a side button for a hotbar slot.";
const COMMAND_HINT: &str = "e.g. kitty, or uwsm app -- zen-browser";
const LABEL_WIDTH: f32 = 64.0;
const WIDTH: f32 = 560.0;
/// How many suggestions show under a search box at once.
const SUGGESTIONS: usize = 6;

/// A key combination: shown as key caps, typed after a click on them, or recorded.
#[derive(Debug, Clone, Default)]
struct KeyField {
    combo: String,
    recording: bool,
    /// The text box that replaces the caps while a combo is typed.
    typing: Option<String>,
    focus: bool,
}

impl KeyField {
    fn new(combo: &str) -> KeyField {
        KeyField { combo: normalize(combo), ..KeyField::default() }
    }

    fn value(&self) -> String {
        normalize(self.typing.as_deref().unwrap_or(&self.combo))
    }

    fn record(&mut self, on: bool, services: &Services) {
        if self.recording != on {
            self.recording = on;
            services.send(Request::SuspendKeys(on));
        }
    }

    fn show(&mut self, ui: &mut Ui, id: Id, name: &str, services: &Services) {
        if let Some(text) = self.typing.as_mut() {
            let response = ui.add(
                TextInput::new(text).mono().hint("super+shift+g").width(260.0).id(id).name(name.to_owned()),
            );
            if std::mem::take(&mut self.focus) {
                response.request_focus();
            }
            if response.lost_focus() {
                self.combo = normalize(text);
                self.typing = None;
            }
            return;
        }
        let response = HotkeyField::new(&self.combo).recording(self.recording).show(ui);
        if response.field.clicked() {
            self.record(false, services);
            self.typing = Some(self.combo.clone());
            self.focus = true;
        }
        if response.record.clicked() {
            self.record(!self.recording, services);
        }
        if response.clear.clicked() {
            self.combo.clear();
        }
        let waiting = self.recording && !response.record.clicked();
        if waiting && let Some(recorded) = recorded_key(ui) {
            self.record(false, services);
            if let Some(combo) = recorded {
                self.combo = combo;
            }
        }
    }
}

/// A text box that suggests entries of a list as you type (Python's editable combo box with a completer). What
/// is typed and not in the list is kept as typed.
#[derive(Debug, Clone, Default)]
struct Search {
    text: String,
    /// (label, value) pairs.
    choices: Vec<(String, String)>,
    open: bool,
}

impl Search {
    fn value(&self) -> String {
        let text = self.text.trim();
        match self.choices.iter().find(|(label, _)| label == text) {
            Some((_, value)) if !value.is_empty() => value.clone(),
            _ => text.to_owned(),
        }
    }

    /// Shows the entry whose value is `value`, or `value` itself when it is not in the list.
    fn set_value(&mut self, value: &str) {
        self.text =
            self.choices.iter().find(|(_, v)| v == value).map_or(value, |(l, _)| l.as_str()).to_owned();
    }

    /// Takes a new list, showing its first entry when nothing was chosen yet (as a combo box starts).
    fn set_choices(&mut self, choices: Vec<(String, String)>, value: &str) {
        self.choices = choices;
        if value.is_empty() {
            if self.text.is_empty()
                && let Some((label, _)) = self.choices.first()
            {
                self.text = label.clone();
            }
        } else {
            self.set_value(value);
        }
    }

    fn show(&mut self, ui: &mut Ui, id: Id, hint: &str, name: &str) {
        let width = ui.available_width();
        let response =
            ui.add(TextInput::new(&mut self.text).hint(hint).width(width).id(id).name(name.to_owned()));
        if response.changed() {
            self.open = true;
        }
        if !self.open {
            return;
        }
        let query = self.text.trim().to_lowercase();
        let matches: Vec<&(String, String)> = self
            .choices
            .iter()
            .filter(|(label, _)| label.to_lowercase().contains(&query))
            .take(SUGGESTIONS)
            .collect();
        if matches.is_empty() || matches.iter().any(|(label, _)| label.trim().to_lowercase() == query) {
            return;
        }
        let mut chosen = None;
        let tokens = Tokens::of(ui.ctx());
        let font = tokens.font(12.5, crate::fonts::Weight::Regular, false);
        crate::widgets::list::list_frame(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (label, _) in matches {
                let (rect, row) = ui.allocate_exact_size(vec2(width - 12.0, 24.0), Sense::click());
                row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, label));
                if row.hovered() {
                    paint::fill(ui.painter(), rect, tokens.rs(), &tokens, Role::BgCardHover, 1.0);
                }
                let at = rect.left_center() + vec2(8.0, 0.0);
                ui.painter().text(at, egui::Align2::LEFT_CENTER, label, font.clone(), tokens.p.text_primary);
                if row.clicked() {
                    chosen = Some(label.clone());
                }
            }
        });
        if let Some(label) = chosen {
            self.text = label;
            self.open = false;
        }
    }
}

/// What one of your own keybinds does, as the dialog edits it.
#[derive(Debug)]
struct Mine {
    /// (key, label) of each kind this system offers.
    kinds: Vec<(&'static str, &'static str)>,
    kind: usize,
    app: Search,
    command: String,
    tool: Search,
    keys: KeyField,
    shortcuts: Vec<(&'static str, &'static str)>,
    shortcut: usize,
    name: String,
    always: bool,
    apps_wanted: Option<String>,
}

impl Mine {
    fn new(entry: &Map<String, Value>, tools: &[(String, String)]) -> Mine {
        let text = |k: &str| entry.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
        let (mut does, mut value) = (text("does"), text("value"));
        if does == "volume" {
            value =
                OLD_VOLUME.iter().find(|(old, _)| *old == value).map_or("vol_up", |(_, new)| *new).to_owned();
            does = "shortcut".to_owned();
        }
        if does.is_empty() {
            does = "app".to_owned();
        }
        let kinds: Vec<_> = DOES.iter().copied().filter(|(k, _)| !(cfg!(windows) && *k == "keys")).collect();
        let shortcuts: Vec<_> =
            SHORTCUTS.iter().copied().filter(|(k, _)| !(cfg!(windows) && *k == "mic")).collect();
        let kind = kinds.iter().position(|(k, _)| *k == does).unwrap_or(0);
        let mut mine = Mine {
            kinds,
            kind,
            app: Search::default(),
            command: String::new(),
            tool: Search::default(),
            keys: KeyField::default(),
            shortcuts,
            shortcut: 0,
            name: text("name"),
            always: entry.get("always").is_some_and(|v| v.as_bool().unwrap_or(false)),
            apps_wanted: None,
        };
        let pick = |kind: &str| if does == kind { value.clone() } else { String::new() };
        mine.apps_wanted = Some(pick("app"));
        mine.command = pick("command");
        mine.tool.set_choices(tools.to_vec(), &pick("tool"));
        mine.keys = KeyField::new(&pick("keys"));
        if does == "shortcut" {
            mine.shortcut = mine.shortcuts.iter().position(|(k, _)| *k == value).unwrap_or(0);
        }
        mine
    }

    fn does(&self) -> &'static str {
        self.kinds.get(self.kind).map_or("app", |(k, _)| k)
    }

    fn value(&self) -> String {
        match self.does() {
            "app" => self.app.value(),
            "command" => self.command.trim().to_owned(),
            "tool" => self.tool.value(),
            "keys" => self.keys.value(),
            _ => self.shortcuts.get(self.shortcut).map_or("", |(k, _)| k).to_owned(),
        }
    }

    /// What the value is called in the list ("Firefox", "Next song").
    fn label(&self) -> String {
        match self.does() {
            "app" => self.app.text.trim().to_owned(),
            "tool" => self.tool.text.trim().to_owned(),
            "shortcut" => self.shortcuts.get(self.shortcut).map_or("", |(_, l)| l).to_owned(),
            _ => self.value(),
        }
    }

    fn show_value(&mut self, ui: &mut Ui, id: Id, services: &Services) {
        match self.does() {
            "app" => self.app.show(ui, id.with("app"), "Type to search your apps, or a program name", "App"),
            "command" => {
                let width = ui.available_width();
                ui.add(
                    TextInput::new(&mut self.command)
                        .hint("e.g. grim -g \"$(slurp)\" ~/shot.png")
                        .width(width)
                        .name("Command"),
                );
            }
            "tool" => self.tool.show(ui, id.with("tool"), "", "Tool"),
            "keys" => self.keys.show(ui, id.with("keys"), "Keys to press", services),
            _ => {
                let labels: Vec<&str> = self.shortcuts.iter().map(|(_, l)| *l).collect();
                let width = ui.available_width();
                ui.add(Combo::new(id.with("shortcut"), &mut self.shortcut, &labels).width(width));
            }
        }
    }
}

/// Asks for keys (and maybe what they do). [`KeysDialog::show`] says when it is done.
#[derive(Debug)]
pub struct KeysDialog {
    id: Id,
    title: String,
    keys: KeyField,
    with_command: bool,
    command: String,
    command_hint: String,
    mine: Option<Mine>,
    mouse_seen: String,
    /// Binds that exist already, (combo, what it does), for "already used by" when a mouse button is heard.
    taken: Vec<(String, String)>,
}

impl KeysDialog {
    pub fn new(title: &str, combo: &str) -> KeysDialog {
        KeysDialog {
            id: Id::unique(("keybinds-keys", title)),
            title: title.to_owned(),
            keys: KeyField::new(combo),
            with_command: false,
            command: String::new(),
            command_hint: String::new(),
            mine: None,
            mouse_seen: String::new(),
            taken: Vec::new(),
        }
    }

    /// The binds that exist already, (combo, what it does), so the mouse pad can warn about a clash.
    pub fn set_taken(&mut self, taken: Vec<(String, String)>) {
        self.taken = taken.into_iter().map(|(c, what)| (keys::normalize(&c), what)).collect();
    }

    /// A "Runs" box, with this command in it and this hint while it is empty.
    pub fn with_command(mut self, command: &str, hint: &str) -> KeysDialog {
        self.with_command = true;
        self.command = command.to_owned();
        self.command_hint = hint.to_owned();
        self
    }

    /// One of your own keybinds (`entry` as `keybinds.custom` keeps it, empty for a new one): Does, Name and
    /// "Works while other keys are held".
    pub fn mine(mut self, entry: &Map<String, Value>, tools: &[(String, String)]) -> KeysDialog {
        self.mine = Some(Mine::new(entry, tools));
        self
    }

    /// The dialog wants the list of apps (it shows "Open an app" for one of your own keybinds).
    pub fn wants_apps(&self) -> bool {
        self.mine.as_ref().is_some_and(|m| m.apps_wanted.is_some())
    }

    /// The apps found on this system as (name, path), for "Open an app".
    pub fn set_apps(&mut self, apps: Vec<(String, String)>) {
        if let Some(mine) = self.mine.as_mut()
            && let Some(value) = mine.apps_wanted.take()
        {
            mine.app.set_choices(apps, &value);
        }
    }

    /// The keys, as Luminescent writes them (`ctrl+alt+k`).
    pub fn combo(&self) -> String {
        self.keys.value()
    }

    pub fn command(&self) -> String {
        self.command.trim().to_owned()
    }

    /// Lets go of the hotkeys if the dialog closes while it was recording.
    pub fn stop_recording(&mut self, services: &Services) {
        self.keys.record(false, services);
        if let Some(mine) = self.mine.as_mut() {
            mine.keys.record(false, services);
        }
    }

    /// The keybind as `keybinds.custom` keeps it: keys, does, value, name and always.
    pub fn entry(&self) -> Map<String, Value> {
        let Some(mine) = &self.mine else { return Map::new() };
        let does = mine.does();
        let mut name = mine.name.trim().to_owned();
        if name.is_empty() {
            let label = mine.label();
            name = match does {
                "app" => format!("Open {label}"),
                "command" => format!("Run {label}"),
                "keys" => format!("Press {}", pretty(&label, Os::current())),
                _ => label,
            };
        }
        let mut entry = Map::new();
        entry.insert("keys".into(), json!(self.combo()));
        entry.insert("does".into(), json!(does));
        entry.insert("value".into(), json!(mine.value()));
        entry.insert("name".into(), json!(name));
        entry.insert("always".into(), json!(mine.always));
        entry
    }

    /// A mouse button keeps the modifiers already typed: ctrl + side button.
    fn mouse(&mut self, button: &str) {
        let combo = self.keys.value();
        let mut parts: Vec<String> =
            combo.split('+').filter(|p| keys::is_modifier(p)).map(str::to_owned).collect();
        parts.push(button.to_owned());
        self.keys.typing = None;
        self.keys.combo = parts.join("+");
    }

    pub fn show(&mut self, ctx: &Context, services: &Services) -> Outcome {
        let mut outcome = Outcome::Open;
        let id = self.id;
        let title = self.title.clone();
        let (_, closed) = dialog::rounded(ctx, id, &title, WIDTH, |ui| {
            let tokens = Tokens::of(ui.ctx());
            ui.spacing_mut().item_spacing.y = 8.0;
            row(ui, "Keys", |ui| self.keys.show(ui, id.with("keys"), "Keys", services));
            if !cfg!(windows) {
                row(ui, "", |ui| self.mouse_pad(ui, &tokens));
            }
            if self.with_command {
                let hint = if self.command_hint.is_empty() { COMMAND_HINT } else { &self.command_hint };
                let hint = hint.to_owned();
                row(ui, "Runs", |ui| {
                    let width = ui.available_width();
                    ui.add(TextInput::new(&mut self.command).hint(hint).width(width).name("Runs"));
                });
            }
            if let Some(mine) = self.mine.as_mut() {
                let labels: Vec<&str> = mine.kinds.iter().map(|(_, l)| *l).collect();
                row(ui, "Does", |ui| {
                    ui.add(Combo::new(id.with("does"), &mut mine.kind, &labels).width(260.0));
                });
                row(ui, "", |ui| mine.show_value(ui, id.with("value"), services));
                row(ui, "Name", |ui| {
                    let width = ui.available_width();
                    ui.add(
                        TextInput::new(&mut mine.name)
                            .hint("A name for the list (optional)")
                            .width(width)
                            .name("Name"),
                    );
                });
                row(ui, "", |ui| {
                    tip(ui.add(Checkbox::new(&mut mine.always, ALWAYS)), ALWAYS_TIP);
                });
            }
            ui.add(Text::new(HINT).px(11.0).tone(Tone::Muted).wrap());
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ui.add(Button::primary("Save").min_width(84.0)).clicked() {
                        outcome = Outcome::Accepted("Save".into());
                    }
                    if ui.add(Button::ghost("Cancel").min_width(84.0)).clicked() {
                        outcome = Outcome::Cancelled;
                    }
                });
            });
            if !self.recording() && self.keys.typing.is_none() && dialog::enter_saves(ui.ctx()) {
                outcome = Outcome::Accepted("Save".into());
            }
        });
        if closed {
            outcome = Outcome::Cancelled;
        }
        if outcome != Outcome::Open {
            self.stop_recording(services);
        }
        outcome
    }

    fn recording(&self) -> bool {
        self.keys.recording || self.mine.as_ref().is_some_and(|m| m.keys.recording)
    }

    /// "Click here with the mouse button you want": any button the mouse has, by its own number (mouse:274 the
    /// middle one, 275 and 276 the usual side buttons, gaming mice's extra buttons above), with the modifiers
    /// held. Left and right only count with a modifier, so a plain click on the pad does nothing surprising.
    fn mouse_pad(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let width = ui.available_width();
        let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, MOUSE_PAD));
        if ui.is_rect_visible(rect) {
            let role = if response.hovered() { Role::BgCardHover } else { Role::BgCard };
            paint::fill(ui.painter(), rect, tokens.rs(), tokens, role, 1.0);
            ui.painter().rect_stroke(
                rect,
                tokens.rs(),
                Stroke::new(1.0, tokens.p.border),
                StrokeKind::Inside,
            );
            let font = tokens.font(12.0, crate::fonts::Weight::Regular, false);
            ui.painter().text(
                rect.left_center() + vec2(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                MOUSE_PAD,
                font.clone(),
                tokens.p.text_muted,
            );
            if !self.mouse_seen.is_empty() {
                ui.painter().text(
                    rect.right_center() - vec2(10.0, 0.0),
                    egui::Align2::RIGHT_CENTER,
                    &self.mouse_seen,
                    font,
                    tokens.p.text_muted,
                );
            }
        }
        let presses = crate::window::take_raw_buttons();
        if !ui.rect_contains_pointer(rect) {
            return;
        }
        let held = ui.input(|i| i.modifiers);
        let fallback = ui.input(|i| {
            [(PointerButton::Middle, 274), (PointerButton::Extra1, 275), (PointerButton::Extra2, 276)]
                .into_iter()
                .find(|(b, _)| i.pointer.button_pressed(*b))
                .map(|(_, n)| crate::window::RawButton { code: n, logo: false })
        });
        // the raw code where the system gave one (it tells the side buttons apart); egui's button otherwise
        let press = presses.last().copied().or(fallback);
        let Some(press) = press else { return };
        let mut mods = Vec::new();
        if held.ctrl {
            mods.push("ctrl");
        }
        if held.alt {
            mods.push("alt");
        }
        if held.shift {
            mods.push("shift");
        }
        if press.logo {
            mods.push("super");
        }
        let Some(combo) = mouse_combo(press.code, &mods) else { return };
        let button = combo.rsplit('+').next().unwrap_or(&combo).to_owned();
        self.mouse_seen = format!("got {} ({button})", pretty(&combo, Os::current()));
        let wanted = keys::normalize(&combo);
        if let Some((_, user)) = self.taken.iter().find(|(c, _)| *c == wanted) {
            self.mouse_seen.push_str(&format!(", already used: {user}"));
        }
        if mods.is_empty() {
            self.mouse(&button);
        } else {
            self.keys.typing = None;
            self.keys.combo = combo;
        }
    }
}

/// A row of the form: the label in a column of its own, then the field.
fn row(ui: &mut Ui, label: &str, field: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL_WIDTH, 30.0), Sense::hover());
        if !label.is_empty() {
            let tokens = Tokens::of(ui.ctx());
            let font = tokens.font(12.5, crate::fonts::Weight::Regular, false);
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                label,
                font,
                tokens.p.text_primary,
            );
        }
        ui.vertical(field);
    });
}

/// The combo for a press of the mouse button with Linux code `code` with `mods` held: `SUPER+mouse:279`. Left
/// and right alone are clicks on the pad, not a bind.
pub fn mouse_combo(code: u32, mods: &[&str]) -> Option<String> {
    if (code == 0x110 || code == 0x111) && mods.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = mods.to_vec();
    let button = format!("mouse:{code}");
    parts.push(&button);
    Some(parts.join("+"))
}

#[cfg(test)]
mod mouse_tests {
    use super::*;

    #[test]
    fn every_button_keeps_its_own_number_with_the_modifiers_held() {
        assert_eq!(mouse_combo(0x117, &["super"]).as_deref(), Some("super+mouse:279"));
        assert_eq!(mouse_combo(0x113, &[]).as_deref(), Some("mouse:275"));
        assert_eq!(mouse_combo(0x116, &[]).as_deref(), Some("mouse:278"));
        assert_eq!(mouse_combo(0x110, &[]), None, "a plain left click is a click on the pad");
        assert_eq!(mouse_combo(0x111, &["ctrl"]).as_deref(), Some("ctrl+mouse:273"));
    }
}
