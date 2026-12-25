//! The Animations page: how long each kind of Hyprland's animations takes, how it moves and in which style, with a curve to
//! pull into shape and a small picture that plays it.

use egui::{Align, Color32, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use lum_hypr::animations::{KINDS, Motion, Set, presets};

use crate::fonts::Weight;
use crate::system::pages::{fixed_label, hint, split_row, wide_card};
use crate::text::Text;
use crate::theme::{Tokens, Tone, alpha};
use crate::widgets::sidebar::{Row, SideBar};
use crate::widgets::{Button, Combo, Slider, Switch, tip};

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// All of a ready-made one, with its name.
    Preset(&'static str, Set),
    One(String, Motion),
    /// As the config has it again.
    Own,
}

#[derive(Debug, Default)]
pub struct Page {
    /// What Hyprland has, once it was read.
    pub now: Option<Set>,
    pub asked: bool,
    kind: usize,
    /// When the picture started to play.
    played: Option<f64>,
}

const LABEL: f32 = 96.0;
const NAMES: f32 = 208.0;

fn style_name(style: &str) -> String {
    match style.split_once(' ').unwrap_or((style, "")) {
        ("", _) => "Usual".into(),
        ("popin", part) => format!("Grow from {part}"),
        ("slide", _) => "Slide".into(),
        ("slidevert", _) => "Slide up and down".into(),
        ("slidefade", _) => "Slide a little and fade".into(),
        ("slidefadevert", _) => "The same, up and down".into(),
        ("fade", _) => "Fade".into(),
        ("gnomed", _) => "Fold open".into(),
        _ => style.to_owned(),
    }
}

impl Page {
    /// `changed`: what was set here and is kept.
    pub fn show(&mut self, ui: &mut Ui, changed: &Set, tokens: &Tokens) -> Vec<Act> {
        let mut acts = Vec::new();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let own = Button::new("As your config has it").checked(changed.is_empty());
            if ui.add(own).clicked() && !changed.is_empty() {
                acts.push(Act::Own);
                self.played = None;
            }
            for (name, about, set) in presets() {
                let on = *changed == set;
                if tip(ui.add(Button::new(name).checked(on)), about).clicked() {
                    acts.push(Act::Preset(name, set));
                    self.played = Some(ui.input(|i| i.time));
                }
            }
        });
        let Some(now) = &self.now else {
            hint(ui, "Reading what Hyprland has\u{2026}");
            return acts;
        };
        let mut shown = now.clone();
        shown.extend(changed.clone());
        if shown.is_empty() {
            hint(ui, "Hyprland did not say which animations it has.");
            return acts;
        }
        ui.add_space(4.0);
        wide_card(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 330.0), Sense::hover());
            let left = Rect::from_min_size(rect.min, vec2(NAMES, rect.height()));
            let mut names =
                ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)));
            let mut list = SideBar::begin(&mut names, egui::Id::unique("lum-sys-motion"));
            for (i, (leaf, label, _)) in KINDS.iter().enumerate() {
                let row = Row {
                    label,
                    selected: i == self.kind,
                    dot: changed.contains_key(*leaf),
                    ..Default::default()
                };
                if list.row(&mut names, &row).chosen && self.kind != i {
                    self.kind = i;
                    self.played = Some(names.input(|i| i.time));
                }
            }
            list.end(&names);
            let right = Rect::from_min_max(pos2(left.max.x + 18.0, rect.min.y), rect.max);
            let mut body =
                ui.new_child(UiBuilder::new().max_rect(right).layout(Layout::top_down(Align::Min)));
            let (leaf, _, styles) = KINDS[self.kind];
            let was = shown.get(leaf).cloned().unwrap_or_default();
            let mut m = was.clone();
            self.one(&mut body, &mut m, styles, tokens);
            let m = m.tidy();
            if m != was {
                self.played = Some(ui.input(|i| i.time));
                acts.push(Act::One(leaf.to_owned(), m));
            }
        });
        ui.add_space(6.0);
        hint(
            ui,
            "Hyprland forgets these when its config reloads. With Settings \u{2192} System Settings \u{2192} Keep my changes on, Luminescent puts them back.",
        );
        acts
    }

    fn one(&mut self, ui: &mut Ui, m: &mut Motion, styles: &[&str], tokens: &Tokens) {
        ui.spacing_mut().item_spacing.y = 8.0;
        split_row(
            ui,
            |ui| {
                fixed_label(ui, "Animated", LABEL, Tone::Secondary);
                ui.add(Switch::new(&mut m.on, "").name("Animated"));
            },
            |_| {},
        );
        ui.add_enabled_ui(m.on, |ui| {
            split_row(
                ui,
                |ui| {
                    fixed_label(ui, "Takes", LABEL, Tone::Secondary);
                    let mut ms = m.tenths * 100.0;
                    if ui
                        .add(Slider::new(&mut ms, 50.0..=1500.0).step(10.0).width(220.0).name("Takes"))
                        .changed()
                    {
                        m.tenths = ms / 100.0;
                    }
                    ui.add(
                        Text::new(format!("{:.0} ms", m.tenths * 100.0)).px(12.0).mono().tone(Tone::Muted),
                    );
                },
                |_| {},
            );
            if styles.len() > 1 {
                split_row(
                    ui,
                    |ui| {
                        fixed_label(ui, "Style", LABEL, Tone::Secondary);
                        let mut all: Vec<String> = styles.iter().map(|s| (*s).to_owned()).collect();
                        if !all.contains(&m.style) {
                            // your own config's, which stays one to choose
                            all.push(m.style.clone());
                        }
                        let names: Vec<String> = all.iter().map(|s| style_name(s)).collect();
                        let names: Vec<&str> = names.iter().map(String::as_str).collect();
                        let mut at = all.iter().position(|s| *s == m.style).unwrap_or(0);
                        let combo = Combo::new(egui::Id::unique("lum-sys-motion-style"), &mut at, &names);
                        if ui.add(combo.width(220.0)).changed() {
                            m.style.clone_from(&all[at]);
                        }
                    },
                    |_| {},
                );
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 22.0;
                curve(ui, m, tokens);
                self.picture(ui, m, tokens);
            });
        });
    }

    /// A small window that comes in, moves and goes, in the time and with the curve that are set. It plays when
    /// something changed or when it is clicked, and then stands still.
    fn picture(&mut self, ui: &mut Ui, m: &Motion, tokens: &Tokens) {
        let p = &tokens.p;
        ui.vertical(|ui| {
            let (rect, response) = ui.allocate_exact_size(vec2(200.0, 128.0), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Play it"));
            let now = ui.input(|i| i.time);
            if response.clicked() {
                self.played = Some(now);
            }
            ui.painter().rect(rect, tokens.rs(), p.bg_base, p.line(), StrokeKind::Inside);
            let long = m.tenths / 10.0;
            let since = self.played.map_or(f64::MAX, |at| now - at - 0.12);
            let far = if !m.on || since >= long { 1.0 } else { m.at((since / long).clamp(0.0, 1.0)) } as f32;
            if since < long {
                ui.ctx().request_repaint();
            }
            let room = rect.shrink(16.0);
            let size = vec2(66.0, 48.0);
            let from = room.min + vec2(size.x / 2.0, room.height() / 2.0);
            let to = pos2(room.max.x - size.x / 2.0, from.y);
            let at: Pos2 = from + (to - from) * far;
            let window = Rect::from_center_size(at, size);
            let painter = ui.painter().with_clip_rect(rect);
            let ghost = Rect::from_center_size(from, size);
            painter.rect_stroke(ghost, 6.0, Stroke::new(1.0, alpha(p.text_muted, 0.35)), StrokeKind::Inside);
            painter.rect(window, 6.0, p.bg_card, Stroke::new(1.5, p.primary), StrokeKind::Inside);
            painter.hline(
                window.x_range().shrink(8.0),
                window.min.y + 10.0,
                Stroke::new(3.0, alpha(p.primary, 0.7)),
            );
            ui.add(Text::new("Click it to play it again").px(11.5).tone(Tone::Help));
        });
    }
}

/// The curve with its two handles. Time goes right, how far it is goes up.
fn curve(ui: &mut Ui, m: &mut Motion, tokens: &Tokens) {
    let p = &tokens.p;
    let (rect, _) = ui.allocate_exact_size(vec2(190.0, 196.0), Sense::hover());
    // room above and below for one that goes past its end
    let area = Rect::from_min_max(rect.min + vec2(10.0, 40.0), rect.max - vec2(10.0, 26.0));
    let place =
        |x: f64, y: f64| pos2(area.min.x + area.width() * x as f32, area.max.y - area.height() * y as f32);
    ui.painter().rect(rect, tokens.rs(), p.bg_base, p.line(), StrokeKind::Inside);
    for y in [0.0, 1.0] {
        let y = place(0.0, y).y;
        ui.painter().hline(area.x_range(), y, Stroke::new(1.0, alpha(p.text_muted, 0.35)));
    }
    let (start, end) = (place(0.0, 0.0), place(1.0, 1.0));
    let handles = [(0, start, "First handle"), (2, end, "Second handle")];
    let fine = ui.input(|i| i.modifiers.shift);
    for (i, _, name) in handles {
        let at = place(m.curve[i], m.curve[i + 1]);
        let hit = Rect::from_center_size(at, vec2(26.0, 26.0));
        let id = ui.scope_id().with(("motion-handle", i));
        let response = ui.interact(hit, id, Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, name));
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        let mut by = if response.dragged() { response.drag_delta() } else { egui::Vec2::ZERO };
        if fine {
            by *= 0.25;
        }
        if response.has_focus() {
            let step = |key| ui.input(|i| f32::from(u8::from(i.key_pressed(key))));
            by.x += 3.0 * (step(egui::Key::ArrowRight) - step(egui::Key::ArrowLeft));
            by.y += 3.0 * (step(egui::Key::ArrowDown) - step(egui::Key::ArrowUp));
        }
        if by != egui::Vec2::ZERO {
            // what is less than a hundredth is not lost: a slow drag would never get anywhere
            let left: egui::Vec2 = ui.data(|d| d.get_temp::<egui::Vec2>(id)).unwrap_or_default() + by;
            let x = m.curve[i] + f64::from(left.x / area.width());
            let y = m.curve[i + 1] - f64::from(left.y / area.height());
            let next = Motion {
                curve: {
                    let mut c = m.curve;
                    c[i] = x;
                    c[i + 1] = y;
                    c
                },
                ..m.clone()
            }
            .tidy();
            let gone = place(next.curve[i], next.curve[i + 1]) - at;
            ui.data_mut(|d| {
                d.insert_temp(id, if (left - gone).length() < 4.0 { left - gone } else { egui::Vec2::ZERO })
            });
            m.curve = next.curve;
        }
    }
    let one = place(m.curve[0], m.curve[1]);
    let two = place(m.curve[2], m.curve[3]);
    let painter = ui.painter().with_clip_rect(rect);
    painter.line_segment([start, one], Stroke::new(1.0, p.text_muted));
    painter.line_segment([end, two], Stroke::new(1.0, p.text_muted));
    let line = egui::epaint::CubicBezierShape::from_points_stroke(
        [start, one, two, end],
        false,
        Color32::TRANSPARENT,
        Stroke::new(2.5, p.primary),
    );
    painter.add(line);
    for at in [one, two] {
        painter.circle(at, 6.0, p.bg_card, Stroke::new(2.0, p.primary));
    }
    let numbers = m.curve.map(|n| format!("{n}")).join("  ");
    let font = tokens.font(10.0, Weight::Regular, true);
    painter.text(
        pos2(rect.center().x, rect.max.y - 9.0),
        egui::Align2::CENTER_CENTER,
        numbers,
        font,
        p.text_muted,
    );
}
