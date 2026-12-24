//! The top of a page: its name, what can be done with it on the same row, and a sentence about it underneath. The same
//! place and size on every page, so changing pages does not feel like changing apps.

use egui::{Align, Layout, Rect, Ui, vec2};

use crate::text::{Text, hint};
use crate::theme::scale;

/// Room at the sides of a page, and above its name.
pub const SIDE: f32 = 24.0;
pub const TOP: f32 = 16.0;
/// The row with the name and the buttons.
pub const ROW: f32 = 32.0;

/// The part of `rect` a page draws in. A small box on the dashboard has less to give away.
pub fn page_area(rect: Rect) -> Rect {
    let side = if rect.width() < 620.0 { 12.0 } else { SIDE };
    Rect::from_min_max(rect.min + vec2(side, TOP), rect.max - vec2(side, 18.0))
}

pub fn page_title(name: &str) -> Text {
    Text::new(name).px(scale::TITLE).semibold()
}

/// The name on the left, `actions` from the right edge inwards, and `sub` below.
pub fn page_header<R>(ui: &mut Ui, name: &str, sub: &str, actions: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(ui.available_width(), ROW);
    let out = ui
        .allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(ROW);
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.add(page_title(name));
            ui.with_layout(Layout::right_to_left(Align::Center), actions).inner
        })
        .inner;
    if !sub.is_empty() {
        ui.add(hint(sub).px(scale::SUBTITLE).wrap());
    }
    out
}
