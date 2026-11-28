//! What the pages of Performance and System Settings share: a scrolling page with a title and a line under it
//! (Python's `_Page`), the small muted headings and hints, cards, and the buttons down the side.

use egui::{Align, Layout, Rect, Ui, UiBuilder, vec2};

use crate::theme::Tokens;

use crate::text::Text;
use crate::theme::Tone;
use crate::widgets::card;

/// A scrolling page into `rect`: the title, the line under it, then `add`.
pub fn scroll_page<R>(
    ui: &mut Ui,
    rect: Rect,
    salt: &str,
    title: &str,
    sub: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let mut outer = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .show(&mut outer, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 20, right: 20, top: 16, bottom: 20 }).show(
                ui,
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 10.0;
                    ui.add(Text::new(title).px(18.0).semibold());
                    if !sub.is_empty() {
                        hint(ui, sub);
                    }
                    add(ui)
                },
            )
        })
        .inner
        .inner
}

/// A muted, wrapping line of help.
pub fn hint(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(Text::new(text).px(12.0).tone(Tone::Muted).wrap())
}

/// The small caps heading over a group ("⚡  POWER").
pub fn heading(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(Text::new(text.to_uppercase()).px(9.5).semibold().mono().spacing(0.14).tone(Tone::Muted))
}

/// A card as wide as the page.
pub fn wide_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 6.0;
        add(ui)
    })
    .inner
}

/// A label in a column of its own width, left-aligned (the labels in front of a form's controls).
pub fn fixed_label(ui: &mut Ui, text: &str, width: f32, tone: Tone) {
    ui.allocate_ui_with_layout(vec2(width, 22.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(width);
        ui.add(Text::new(text).px(12.0).tone(tone));
    });
}

/// A row with `left` filling the room and `right` (buttons, a readout) at the right edge.
pub fn split_row(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 28.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            left(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), right);
        },
    );
}

/// A page's button down the side: the label on the left, the current page in the accent.
pub fn side_button(ui: &mut Ui, label: &str, current: bool, width: f32, tokens: &Tokens) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, label));
    let fill = if current {
        Some(tokens.p.primary_muted)
    } else if response.hovered() {
        Some(tokens.p.bg_card_hover)
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, tokens.rs(), fill);
    }
    let colour = if current { tokens.p.primary_text } else { tokens.p.text_secondary };
    let weight = if current { crate::fonts::Weight::SemiBold } else { crate::fonts::Weight::Medium };
    ui.painter().text(
        rect.left_center() + vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        tokens.font(13.0, weight, false),
        colour,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}
