//! The list of pages down the side of Settings, Performance, System Settings and the theme editor: one kind of row, a
//! marker that slides to the chosen one, the arrow keys, and only the icons where there is little room.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, EventFilter, Id, Key, Modifiers, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

use super::icons::IconShape;
use crate::anim::{self, Ease, Kind};
use crate::fonts::Weight;
use crate::paint;
use crate::text::{Text, caps};
use crate::theme::{Role, Tokens, Tone};

/// How wide it is with only the icons.
pub const COLLAPSED: f32 = 52.0;
/// A page narrower than this has only the icons.
const NARROW: f32 = 720.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Marker {
    #[default]
    Pill,
    Bar,
    Outline,
}

/// Settings → Appearance: how the side lists look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub width: f32,
    pub collapsed: bool,
    pub marker: Marker,
}

impl Default for Look {
    fn default() -> Look {
        Look { width: 220.0, collapsed: false, marker: Marker::Pill }
    }
}

impl Look {
    /// How wide the list is on a page of this width.
    pub fn width_on(&self, page: f32) -> f32 {
        if self.collapsed || page < NARROW { COLLAPSED } else { self.width }
    }
}

/// One entry of the list.
#[derive(Debug, Clone, Default)]
pub struct Row<'a> {
    /// Its name, with a symbol in front that is drawn as its icon ("☰  Processes").
    pub label: &'a str,
    pub icon: Option<IconShape>,
    pub selected: bool,
    /// Small and grey at the right.
    pub badge: String,
    /// Something in it was changed.
    pub dot: bool,
    /// A star to pin it with, and whether it is.
    pub pinned: Option<bool>,
    /// What was searched for is marked in the name.
    pub query: &'a str,
}

/// What happened to a row.
#[derive(Debug)]
pub struct Hit {
    pub response: Response,
    /// Clicked, or the arrow keys came to it.
    pub chosen: bool,
    /// The star was clicked: pinned from now on, or not.
    pub pin: Option<bool>,
}

/// A list being drawn. Every list has an `id` of its own.
pub struct SideBar {
    id: Id,
    /// The place under the rows where the marker goes, and where the list starts.
    under: egui::layers::ShapeIdx,
    top: egui::Pos2,
    index: usize,
    /// The row the arrow keys asked for.
    wanted: Option<usize>,
    selected: Option<Rect>,
    collapsed: bool,
}

/// The label without the symbol it starts with, and that as an icon.
fn split(label: &str) -> (Option<IconShape>, &str) {
    let first = label.split(' ').next().unwrap_or_default();
    match IconShape::of_symbol(first).or((first == "ℹ").then_some(IconShape::Info)) {
        Some(icon) => (Some(icon), label[first.len()..].trim_start()),
        None => (None, label),
    }
}

impl SideBar {
    pub fn begin(ui: &mut Ui, id: Id) -> SideBar {
        ui.spacing_mut().item_spacing.y = 2.0;
        let wanted = ui.data_mut(|d| d.remove_temp::<usize>(id.with("wanted")));
        SideBar {
            id,
            under: ui.painter().add(Shape::Noop),
            top: ui.min_rect().min,
            index: 0,
            wanted,
            selected: None,
            collapsed: ui.available_width() < COLLAPSED + 20.0,
        }
    }

    pub fn heading(&mut self, ui: &mut Ui, text: &str) {
        if self.collapsed {
            // a line in place of the words
            if self.index > 0 {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
                let line = Tokens::of(ui.ctx()).p.line();
                ui.painter().hline(rect.x_range().shrink(6.0), rect.center().y, line);
            }
            return;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.add(caps(text).px(10.5).spacing(0.14).tone(Tone::Muted));
        });
        ui.add_space(4.0);
    }

    pub fn row(&mut self, ui: &mut Ui, row: &Row<'_>) -> Hit {
        let tokens = Tokens::of(ui.ctx());
        let p = &tokens.p;
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), tokens.control_h(32.0)), Sense::click());
        let index = self.index;
        self.index += 1;
        let mut chosen = response.clicked();
        if self.wanted == Some(index) {
            response.request_focus();
            ui.scroll_to_rect(rect, None);
            chosen = true;
        }
        if response.has_focus() {
            let filter = EventFilter { vertical_arrows: true, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
            let step = ui.input_mut(|i| {
                let mut on = |key| i.consume_key(Modifiers::NONE, key);
                (on(Key::ArrowDown), on(Key::ArrowUp))
            });
            let to = match step {
                (true, _) => Some(index + 1),
                (_, true) => index.checked_sub(1),
                _ => None,
            };
            if let Some(to) = to {
                ui.data_mut(|d| d.insert_temp(self.id.with("wanted"), to));
                ui.ctx().request_repaint();
            }
        }
        if row.selected {
            self.selected = Some(rect);
        }
        let hovered = ui.rect_contains_pointer(rect);
        let star_rect = Rect::from_center_size(pos2(rect.max.x - 15.0, rect.center().y), vec2(22.0, 22.0));
        let has_star = row.pinned.is_some() && !self.collapsed;
        let show_star = has_star && (hovered || row.pinned == Some(true));
        let star = has_star.then(|| {
            let sense = if show_star { Sense::click() } else { Sense::hover() };
            ui.interact(star_rect, response.id.with("star"), sense)
        });
        let (symbol, name) = split(row.label);
        let icon = row.icon.or(symbol);
        if ui.is_rect_visible(rect) {
            let radius = tokens.rs();
            let ink = |on: Color32, off: Color32| if row.selected { on } else { off };
            let lit = anim::hover(ui.ctx(), response.id, hovered && !row.selected);
            if lit > 0.0 {
                paint::fill(ui.painter(), rect, radius, &tokens, Role::BgCardHover, lit);
            }
            super::focus::inner_ring(ui, &response, rect, radius, &tokens);
            let mut left = rect.min.x + 12.0;
            if let Some(icon) = icon {
                let x = if self.collapsed { rect.center().x } else { left + 8.0 };
                let at = Rect::from_center_size(pos2(x, rect.center().y), vec2(17.0, 17.0));
                icon.paint_line(ui.painter(), at, ink(p.primary_text, p.text_secondary));
                left += 26.0;
            } else if self.collapsed {
                let first: String = name.chars().take(1).collect();
                let font = tokens.font(13.0, Weight::SemiBold, false);
                let colour = ink(p.primary_text, p.text_secondary);
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, first, font, colour);
            }
            if !self.collapsed {
                let mut right = if show_star { star_rect.min.x - 2.0 } else { rect.max.x - 12.0 };
                if !row.badge.is_empty() {
                    let font = tokens.font(10.0, Weight::Regular, true);
                    let galley = ui.painter().layout_no_wrap(row.badge.clone(), font, p.text_muted);
                    let at = pos2(right - galley.size().x, rect.center().y - galley.size().y / 2.0);
                    right = at.x - 8.0;
                    ui.painter().galley(at, galley, p.text_muted);
                }
                let tone = if row.selected { Tone::Primary } else { Tone::Secondary };
                let format = Text::new(name).medium().tone(tone).format(&tokens);
                let mut job = crate::settings::fields::marked_job(format, name, row.query, &tokens);
                job.wrap.max_width = (right - left).max(20.0);
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                let galley = ui.painter().layout_job(job);
                let at = pos2(left, rect.center().y - galley.size().y / 2.0);
                ui.painter().galley(at, galley, p.text_secondary);
            }
            if row.dot {
                ui.painter().circle_filled(pos2(rect.min.x + 5.5, rect.center().y), 2.5, p.primary);
            }
            if show_star {
                let pinned = row.pinned == Some(true);
                let shape = if pinned { IconShape::StarFull } else { IconShape::Star };
                let lit = pinned || star.as_ref().is_some_and(Response::hovered);
                let at = Rect::from_center_size(star_rect.center(), vec2(15.0, 15.0));
                shape.paint_line(ui.painter(), at, if lit { p.primary } else { p.text_muted });
            }
        }
        if hovered {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, row.selected, row.label));
        let mut pin = None;
        if let (Some(star), Some(pinned)) = (star, row.pinned) {
            let said = format!("{} {name}", if pinned { "Unpin" } else { "Pin" });
            star.widget_info(|| WidgetInfo::labeled(egui::Role::Button, show_star, &said));
            if show_star && star.clicked() {
                pin = Some(!pinned);
            }
            chosen &= !star.hovered();
        }
        let response = if self.collapsed { response.on_hover_text(name) } else { response };
        Hit { response, chosen, pin }
    }

    /// A part of the chosen page, under its row. Gives back whether it was clicked.
    pub fn part(&mut self, ui: &mut Ui, name: &str) -> bool {
        if self.collapsed {
            return false;
        }
        let tokens = Tokens::of(ui.ctx());
        let size = vec2(ui.available_width(), tokens.control_h(24.0));
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            super::focus::inner_ring(ui, &response, rect, tokens.rs(), &tokens);
            let tone = if response.hovered() { Tone::Primary } else { Tone::Muted };
            let mut job = Text::new(name).px(12.0).tone(tone).job(&tokens);
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 46.0);
            let galley = ui.painter().layout_job(job);
            let at = pos2(rect.min.x + 38.0, rect.center().y - galley.size().y / 2.0);
            ui.painter().vline(rect.min.x + 20.0, rect.y_range(), tokens.p.line());
            ui.painter().galley(at, galley, tokens.p.text_muted);
        }
        let name = format!("Go to {name}");
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
        response.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }

    /// Draws the marker behind the chosen row. It slides there from the one before.
    pub fn end(self, ui: &Ui) {
        let Some(to) = self.selected else { return };
        let tokens = Tokens::of(ui.ctx());
        // from the top of the list, so that scrolling does not look like a change
        let y =
            anim::value(ui.ctx(), self.id.with("marker"), to.min.y - self.top.y, Kind::Nav, 200.0, Ease::Out);
        let at = Rect::from_min_size(pos2(to.min.x, self.top.y + y), to.size());
        let radius = tokens.rs();
        let shape = match tokens.side.marker {
            Marker::Pill => paint::fill_shape(ui.ctx(), at, radius, &tokens, Role::PrimaryMuted, 1.0),
            Marker::Bar => {
                let bar = Rect::from_min_size(at.min + vec2(0.0, 6.0), vec2(3.0, at.height() - 12.0));
                Shape::rect_filled(bar, tokens.p.pill(1.5), tokens.p.primary)
            }
            Marker::Outline => {
                let line = Stroke::new(1.0, tokens.p.primary);
                Shape::rect_stroke(at, CornerRadius::from(radius), line, StrokeKind::Inside)
            }
        };
        ui.painter().set(self.under, shape);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_gives_its_symbol_up_for_an_icon() {
        assert_eq!(split("☰  Processes"), (Some(IconShape::List), "Processes"));
        assert_eq!(split("ℹ  This computer"), (Some(IconShape::Info), "This computer"));
        assert_eq!(split("Overlay & Interface"), (None, "Overlay & Interface"));
        let look = Look { collapsed: false, ..Look::default() };
        assert_eq!((look.width_on(1000.0), look.width_on(500.0)), (220.0, COLLAPSED));
    }
}
