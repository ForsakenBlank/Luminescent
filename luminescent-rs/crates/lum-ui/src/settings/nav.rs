//! Settings → Navigation bar: the preview, the ready-made styles and your own, and what sits at the bar's ends.

use egui::{Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use lum_core::settings::{Field, Section};
use serde_json::{Value, json};

use super::{Ask, SettingsUi, dialog_id};
use crate::dialog::AskDialog;
use crate::overlay::ChromeData;
use crate::overlay::nav::{self, NavStyle};
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::{Button, Checkbox, IconButton, icons::IconShape};

pub(crate) const EXTRAS: &[(&str, &str)] = &[
    ("logo", "The sparkle"),
    ("clock", "Clock"),
    ("date", "Date"),
    ("battery", "Battery"),
    ("media", "What is playing"),
    ("timers", "The next timer"),
    ("search", "Search"),
    ("edit", "✎ Edit the layout"),
    ("close", "✕ Hide"),
];

/// The pages on the pictures of the styles.
const FEW: [&str; 3] = ["dashboard", "themes", "settings"];

/// What a preview shows for the clock and the rest.
fn sample() -> ChromeData {
    ChromeData {
        time: "14:30".into(),
        date: "MONDAY 23 NOVEMBER".into(),
        battery: "84 %".into(),
        media: vec![("▶".into(), "Weird Fishes · Radiohead".into())],
        timers: vec![("⏱".into(), "Tea 2:41".into())],
        ..ChromeData::default()
    }
}

/// A piece of the overlay with the bar on it, as big as it is on the screen.
pub(crate) fn preview(ui: &mut Ui, tokens: &Tokens, style: &NavStyle, pages: &[String]) {
    let height = if style.side.lies() { 150.0 } else { 320.0 };
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    screen(ui, area, tokens, 10.0);
    let open = pages.iter().position(|p| p == "themes").unwrap_or(0);
    nav::picture(ui.painter(), area.shrink(1.0), style, tokens, pages, open, &sample());
    ui.painter().rect_stroke(area, 10.0, Stroke::new(1.0, tokens.p.border), StrokeKind::Inside);
}

/// Something like a wallpaper with the dim over it.
fn screen(ui: &Ui, area: Rect, tokens: &Tokens, round: f32) {
    let p = &tokens.p;
    let wall = crate::theme::Gradient {
        kind: crate::theme::GradientKind::Linear,
        angle: 120.0,
        stops: vec![
            (0.0, crate::theme::mix(p.bg_base, p.primary, 0.30)),
            (1.0, crate::theme::mix(p.bg_base, p.text_muted, 0.42)),
        ],
    };
    crate::paint::gradient(ui.painter(), area, round, &wall, 1.0);
    ui.painter().rect_filled(area, round, crate::theme::alpha(tokens.scrim(), 0.25));
}

/// The card of one style; gives back whether it was clicked and whether its ✕ was.
fn card(
    ui: &mut Ui,
    look: &Tokens,
    name: &str,
    style: &NavStyle,
    chosen: bool,
    own: bool,
    width: f32,
) -> (bool, bool) {
    let tokens = Tokens::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(width, 108.0), Sense::click());
    let radius = tokens.rs();
    let role = if response.hovered() { Role::BgCardHover } else { Role::BgCard };
    crate::paint::fill(ui.painter(), rect, radius, &tokens, role, 1.0);
    let picture = Rect::from_min_max(rect.min + vec2(6.0, 6.0), rect.max - vec2(6.0, 28.0));
    screen(ui, picture, look, 5.0);
    let pages: Vec<String> = FEW.iter().map(|p| (*p).to_owned()).collect();
    nav::picture(ui.painter(), picture, &style.scaled(0.42), look, &pages, 1, &ChromeData::default());
    let stroke = if chosen { Stroke::new(2.0, tokens.p.primary) } else { Stroke::new(1.0, tokens.p.border) };
    ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    let tone = if chosen { Tone::Primary } else { Tone::Secondary };
    let mut job = Text::new(name).px(12.0).tone(tone).job(&tokens);
    job.wrap =
        egui::text::TextWrapping::truncate_at_width(rect.width() - 20.0 - if own { 22.0 } else { 0.0 });
    let words = ui.painter().layout_job(job);
    let at = egui::pos2(rect.min.x + 10.0, rect.max.y - 14.0 - words.size().y / 2.0);
    ui.painter().galley(at, words, tokens.p.text_primary);
    let mut removed = false;
    if own {
        let place =
            Rect::from_center_size(egui::pos2(rect.max.x - 15.0, rect.max.y - 14.0), vec2(20.0, 20.0));
        let button =
            IconButton::shape(IconShape::Close).size(20.0).ghost().tooltip(format!("Delete “{name}”"));
        removed = ui.put(place, button).clicked();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, chosen, name));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (response.clicked() && !removed, removed)
}

/// The ready-made styles and `own` as a wall of pictures. Gives back the style picked, and the number of the own
/// one to delete. The bars are drawn with the colours of `look`.
pub(crate) fn gallery(
    ui: &mut Ui,
    look: &Tokens,
    style: &NavStyle,
    own: &[(String, NavStyle)],
) -> (Option<NavStyle>, Option<usize>) {
    let mut picked = None;
    let mut removed = None;
    let ready = nav::presets().filter_map(|(key, name)| Some((name.to_owned(), nav::preset(key)?)));
    let all: Vec<(String, NavStyle)> = ready.chain(own.iter().cloned()).collect();
    let first_own = all.len() - own.len();
    let chosen = all.iter().position(|(_, s)| s == style);
    let columns = ((ui.available_width() + 8.0) / 176.0).floor().max(1.0) as usize;
    let width = ((ui.available_width() + 8.0) / columns as f32 - 8.0).floor();
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
    for (row, cards) in all.chunks(columns).enumerate() {
        ui.horizontal(|ui| {
            for (i, (name, this)) in cards.iter().enumerate() {
                let n = row * columns + i;
                let (clicked, remove) = card(ui, look, name, this, chosen == Some(n), n >= first_own, width);
                if clicked {
                    picked = Some(this.clone());
                }
                if remove {
                    removed = Some(n - first_own);
                }
            }
        });
    }
    (picked, removed)
}

fn own_styles(value: Option<&Value>) -> Vec<(String, NavStyle)> {
    let list = value.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let one = |v: &Value| {
        let options = v.get("options")?.as_object()?;
        Some((v.get("name")?.as_str()?.to_owned(), NavStyle::from_map(options)))
    };
    list.iter().filter_map(one).collect()
}

impl SettingsUi {
    fn bar_style(&self) -> NavStyle {
        NavStyle::read(|key| self.value("nav", key).cloned())
    }

    fn set_bar_style(&mut self, style: &NavStyle) {
        for (key, value) in style.to_map() {
            self.set_value("nav", &key, value);
        }
    }

    fn set_own_styles(&mut self, list: &[(String, NavStyle)]) {
        let list = list.iter().map(|(name, s)| json!({"name": name, "options": s.to_map()})).collect();
        self.set_value("nav", "styles", Value::Array(list));
    }

    pub(super) fn bar_styles(&mut self, ui: &mut Ui) {
        let tokens = Tokens::of(ui.ctx());
        let style = self.bar_style();
        let own = own_styles(self.value("nav", "styles"));
        ui.spacing_mut().item_spacing.y = 10.0;
        preview(ui, &tokens, &style, &self.nav.value());
        let theme_has = tokens.nav.is_some();
        if theme_has && self.value("nav", "themes").and_then(Value::as_bool).unwrap_or(true) {
            let text = "This theme brings its own bar, so that one is on the overlay. Turn off “Themes can bring their own bar” below to have yours.";
            ui.add(Text::new(text).px(12.0).tone(Tone::Accent).wrap());
        }
        let (picked, removed) = gallery(ui, &tokens, &style, &own);
        if let Some(style) = picked {
            self.set_bar_style(&style);
        }
        if let Some(i) = removed {
            let mut own = own.clone();
            own.remove(i);
            self.set_own_styles(&own);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let known = nav::preset_of(&style).is_some() || own.iter().any(|(_, s)| *s == style);
            if ui.add_enabled(!known, Button::new("Save as my own style…")).clicked() {
                let dialog = AskDialog::ask_text(dialog_id(), "Your own style", "Name:", "");
                self.ask(Ask::KeepBarStyle, dialog);
            }
            if ui.add(Button::ghost("Copy style")).on_hover_text("As a line of text, to share").clicked() {
                ui.ctx().copy_text(style.to_text());
                self.note = "STYLE COPIED".to_owned();
            }
            if ui.add(Button::ghost("Paste style…")).clicked() {
                let text = "Paste the line that “Copy style” made:";
                self.ask(Ask::PasteBarStyle, AskDialog::ask_text(dialog_id(), "Paste a style", text, ""));
            }
        });
    }

    pub(super) fn keep_bar_style(&mut self, name: &str) {
        if name.is_empty() {
            return;
        }
        let mut own = own_styles(self.value("nav", "styles"));
        // a name used again is the same style, changed
        own.retain(|(n, _)| n != name);
        own.push((name.to_owned(), self.bar_style()));
        self.set_own_styles(&own);
    }

    pub(super) fn paste_bar_style(&mut self, text: &str) {
        match NavStyle::from_text(text) {
            Some(style) => self.set_bar_style(&style),
            None => self.message(
                "Paste a style",
                "That is not a style of the navigation bar. It starts with “luminescent-bar:”.",
            ),
        }
    }

    /// What is at one end of the bar, as tick boxes.
    pub(super) fn bar_end(&mut self, ui: &mut Ui, section: &Section, field: &Field) {
        let chosen = self.value(&section.key, &field.key).map(super::strings).unwrap_or_default();
        if let Some(list) = extras(ui, &chosen) {
            self.set_value(&section.key, &field.key, json!(list));
        }
    }
}

/// Tick boxes for the things at one end of the bar; the new list when one was clicked.
pub(crate) fn extras(ui: &mut Ui, chosen: &[String]) -> Option<Vec<String>> {
    let mut now = chosen.to_vec();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(18.0, 8.0);
        for (key, name) in EXTRAS {
            let mut on = now.iter().any(|k| k == key);
            if ui.add(Checkbox::new(&mut on, *name)).changed() {
                now.retain(|k| k != key);
                if on {
                    now.push((*key).to_owned());
                }
            }
        }
    });
    (now != chosen).then(|| super::model::ticked(EXTRAS, &now))
}

/// The heading over a group of the bar's options, above its first one.
pub(crate) fn heading_above(key: &str) -> Option<&'static str> {
    Some(match key {
        "edge" => "PLACE AND SHAPE",
        "shows" => "PAGES",
        "text_size" => "SIZE AND TEXT",
        "background" => "COLOURS",
        "numbers" => "BEHAVIOUR",
        "start" => "ENDS",
        "temp_page" => "MORE",
        _ => return None,
    })
}
