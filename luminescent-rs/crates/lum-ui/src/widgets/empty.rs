//! What a place with nothing in it shows: an icon, one line that says so, one on what to do about it and the
//! buttons that do it.

use egui::{Align, Layout, Rect, Ui, UiBuilder, Vec2, pos2, vec2};

use super::Button;
use super::icons::IconShape;
use crate::fonts::Weight;
use crate::paint;
use crate::theme::{Role, Tokens};

/// Below this height the icon is left out, and below the second one the text as well.
const ROOM_FOR_ICON: f32 = 210.0;
const ROOM_FOR_TEXT: f32 = 120.0;
const DISC: f32 = 64.0;
const GAP: f32 = 8.0;

#[derive(Debug, Clone)]
#[must_use = "draw it with show(ui)"]
pub struct EmptyState {
    icon: IconShape,
    title: String,
    text: String,
    buttons: Vec<Button>,
}

impl EmptyState {
    pub fn new(icon: IconShape, title: impl Into<String>) -> EmptyState {
        EmptyState { icon, title: title.into(), text: String::new(), buttons: Vec::new() }
    }

    pub fn text(mut self, text: impl Into<String>) -> EmptyState {
        self.text = text.into();
        self
    }

    pub fn button(mut self, button: Button) -> EmptyState {
        self.buttons.push(button);
        self
    }

    /// Draws it a little above the middle of all the room `ui` has; gives back the number of the button clicked.
    pub fn show(self, ui: &mut Ui) -> Option<usize> {
        let tokens = Tokens::of(ui.ctx());
        let room = ui.max_rect();
        let width = (room.width() - 32.0).clamp(40.0, 420.0);
        let laid = |text: &str, px: f32, weight: Weight, colour| {
            let mut job =
                egui::text::LayoutJob::simple(text.to_owned(), tokens.font(px, weight, false), colour, width);
            job.halign = Align::Center;
            ui.painter().layout_job(job)
        };
        let help = tokens.tone(crate::theme::Tone::Help);
        let title = laid(&self.title, 16.0, Weight::SemiBold, tokens.p.text_primary);
        let text = (!self.text.is_empty() && room.height() >= ROOM_FOR_TEXT)
            .then(|| laid(&self.text, 13.0, Weight::Regular, help));
        let sizes: Vec<Vec2> = self.buttons.iter().map(|b| b.size(ui)).collect();
        let in_a_row = sizes.iter().map(|s| s.x).sum::<f32>() + GAP * sizes.len().saturating_sub(1) as f32;
        let stacked = in_a_row > room.width() - 16.0;
        let tall = if stacked {
            sizes.iter().map(|s| s.y).sum::<f32>() + GAP * sizes.len().saturating_sub(1) as f32
        } else {
            sizes.iter().map(|s| s.y).fold(0.0, f32::max)
        };
        let words = title.size().y + text.as_ref().map_or(0.0, |t| 6.0 + t.size().y);
        let buttons = if sizes.is_empty() { 0.0 } else { 16.0 + tall };
        let icon = if room.height() >= ROOM_FOR_ICON { DISC + 14.0 } else { 0.0 };
        let all = icon + words + buttons;
        let mut y = (room.min.y + room.height() * 0.45 - all / 2.0).max(room.min.y + 4.0).round();
        let x = room.center().x.round();
        if icon > 0.0 {
            let disc = Rect::from_center_size(pos2(x, y + DISC / 2.0), Vec2::splat(DISC));
            paint::fill(ui.painter(), disc, DISC / 2.0, &tokens, Role::PrimaryMuted, 1.0);
            self.icon.paint_line(ui.painter(), disc.shrink(18.0), tokens.p.primary_text);
            y += icon;
        }
        // painted text has no node of its own, and a screen reader (and a test) should find these words
        let said = Rect::from_center_size(pos2(x, y + words / 2.0), vec2(width, words));
        let spoken = match &text {
            Some(_) => format!("{}. {}", self.title, self.text),
            None => self.title.clone(),
        };
        ui.interact(said, ui.scope_id().with("empty-state"), egui::Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &spoken));
        let below = y + title.size().y + 6.0;
        ui.painter().galley(pos2(x, y), title, tokens.p.text_primary);
        if let Some(text) = text {
            ui.painter().galley(pos2(x, below), text, help);
        }
        y += words + 16.0;
        let mut clicked = None;
        let mut left = x - in_a_row / 2.0;
        for (i, (button, size)) in self.buttons.into_iter().zip(sizes).enumerate() {
            let at = if stacked { pos2(x - size.x / 2.0, y) } else { pos2(left, y) };
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt(("empty-state", i))
                    .max_rect(Rect::from_min_size(at.round(), size))
                    .layout(Layout::left_to_right(Align::Min)),
            );
            if child.add(button).clicked() {
                clicked = Some(i);
            }
            if stacked {
                y += size.y + GAP;
            } else {
                left += size.x + GAP;
            }
        }
        clicked
    }
}
