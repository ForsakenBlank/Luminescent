//! What Boost, Game mode, Alerts & rules and Startup apps share: a scrolling page with a title and a line under
//! it (Python's `_Page`), the small muted headings and hints, and cards.

use egui::{Align, Layout, Rect, Ui, UiBuilder, vec2};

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
