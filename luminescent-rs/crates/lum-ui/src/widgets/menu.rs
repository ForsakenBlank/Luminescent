//! Menu entries for context menus and pop-up menus (`QMenu` in the stylesheet): rows 7 px tall-padded with a
//! rounded hover, a tick box for on / off entries, an optional icon, a hint on the right, submenus that open on
//! hover and thin separators.
//!
//! The menu frame itself (background, border, corner) comes from the style the tokens install, so
//! `response.context_menu(|ui| ...)` already looks right. A menu is as wide as its widest entry (at least
//! [`MIN_WIDTH`]): entries used to stretch to the space egui offered while it measured the menu, which made every
//! menu about 400 px wide. egui lays menus out justified, so once the width is known every entry's hover fills
//! it.

use egui::containers::menu::{self as egui_menu, SubMenu};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::fonts::Weight;
use crate::paint;
use crate::theme::{Role, Tokens};

/// The narrowest a menu gets, so short menus do not look like tooltips.
pub const MIN_WIDTH: f32 = 180.0;
/// The widest an entry's text gets before it is cut with "…".
pub const MAX_TEXT: f32 = 320.0;

/// How an entry looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Look {
    #[default]
    Plain,
    /// Remove, Delete: red text, for what can not easily be undone.
    Danger,
}

#[derive(Default)]
struct Entry<'a> {
    text: &'a str,
    hint: &'a str,
    icon: &'a str,
    tick: Option<bool>,
    arrow: bool,
    look: Look,
}

/// Draws one entry. Gives back its response and the shape that sits behind it, so a submenu can light it up
/// while it is open.
fn entry(ui: &mut Ui, e: &Entry<'_>) -> (Response, egui::layers::ShapeIdx) {
    let tokens = Tokens::of(ui.ctx());
    let p = &tokens.p;
    // the rows have their own padding: a gap between them as well made every menu a quarter too tall
    ui.spacing_mut().item_spacing.y = 0.0;
    let enabled = ui.is_enabled();
    let colour = match (enabled, e.look) {
        (false, _) => p.text_muted,
        (true, Look::Danger) => p.danger,
        (true, Look::Plain) => p.text_primary,
    };
    let mut job = LayoutJob::single_section(
        e.text.to_owned(),
        TextFormat::simple(tokens.font(13.0, Weight::Regular, false), colour),
    );
    job.wrap = TextWrapping { max_width: MAX_TEXT, max_rows: 1, break_anywhere: true, ..Default::default() };
    let galley = ui.painter().layout_job(job);
    let hint_galley = (!e.hint.is_empty()).then(|| {
        ui.painter().layout_no_wrap(e.hint.to_owned(), tokens.font(11.0, Weight::Regular, true), p.text_muted)
    });
    let icon_galley = (!e.icon.is_empty()).then(|| {
        ui.painter().layout_no_wrap(
            e.icon.to_owned(),
            tokens.font(13.0, Weight::Regular, false),
            p.text_muted,
        )
    });
    let mut left = 12.0;
    if e.tick.is_some() || icon_galley.is_some() {
        left += 14.0 + 8.0;
    }
    let right = hint_galley.as_ref().map_or(0.0, |g| g.size().x + 24.0) + if e.arrow { 18.0 } else { 0.0 };
    let width = (left + galley.size().x + right + 24.0).max(MIN_WIDTH);
    let behind = ui.painter().add(Shape::Noop);
    // at least this wide; the justified menu layout widens it to the menu's width
    let (rect, response) =
        ui.allocate_at_least(vec2(width, galley.size().y + tokens.gap(13.0)), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, e.text));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if (response.hovered() || response.has_focus()) && enabled {
            let lit = match e.look {
                Look::Danger => Shape::rect_filled(rect, tokens.rs(), crate::theme::alpha(p.danger, 0.14)),
                Look::Plain => {
                    paint::fill_shape(ui.ctx(), rect, tokens.rs(), &tokens, Role::BgCardHover, 1.0)
                }
            };
            painter.set(behind, lit);
        }
        let lead = pos2(rect.min.x + 12.0 + 7.0, rect.center().y);
        if let Some(on) = e.tick {
            let tick_rect = Rect::from_center_size(lead, vec2(14.0, 14.0));
            if on {
                paint::fill(painter, tick_rect, tokens.p.chip(4.0), &tokens, Role::Primary, 1.0);
                let at = |x: f32, y: f32| tick_rect.min + vec2(x, y) * 14.0;
                painter.add(Shape::line(
                    vec![at(0.27, 0.52), at(0.44, 0.69), at(0.75, 0.34)],
                    Stroke::new(1.6, p.on_primary),
                ));
            } else {
                painter.rect_stroke(
                    tick_rect,
                    tokens.p.chip(4.0),
                    Stroke::new(1.0, p.text_muted),
                    StrokeKind::Inside,
                );
            }
        } else if let Some(icon) = icon_galley {
            painter.galley(lead - icon.size() / 2.0, icon, p.text_muted);
        }
        painter.galley(pos2(rect.min.x + left, rect.center().y - galley.size().y / 2.0), galley, colour);
        let mut end = rect.max.x - 12.0;
        if e.arrow {
            let (x, y) = (end - 6.0, rect.center().y);
            let arrow = vec![pos2(x, y - 3.5), pos2(x + 4.0, y), pos2(x, y + 3.5)];
            painter.add(Shape::convex_polygon(arrow, p.text_secondary, Stroke::NONE));
            end -= 18.0;
        }
        if let Some(hint) = hint_galley {
            let at = pos2(end - hint.size().x, rect.center().y - hint.size().y / 2.0);
            painter.galley(at, hint, p.text_muted);
        }
    }
    (response, behind)
}

fn clicked_closes(ui: &mut Ui, e: &Entry<'_>) -> Response {
    let (response, _) = entry(ui, e);
    if response.clicked() {
        ui.close();
    }
    response
}

/// An entry. Clicking it closes the menu.
pub fn item(ui: &mut Ui, text: &str) -> Response {
    clicked_closes(ui, &Entry { text, ..Default::default() })
}

/// An entry with a hint on the right, usually its hotkey ("Select all   Ctrl+A").
pub fn item_with_hint(ui: &mut Ui, text: &str, hint: &str) -> Response {
    clicked_closes(ui, &Entry { text, hint, ..Default::default() })
}

/// An entry with a small muted icon in front, the same size as every other icon in the menu.
pub fn item_with_icon(ui: &mut Ui, icon: &str, text: &str) -> Response {
    clicked_closes(ui, &Entry { text, icon, ..Default::default() })
}

/// Remove, Delete and the like: red text and a red hover. Put it last, after a separator.
pub fn danger(ui: &mut Ui, text: &str) -> Response {
    clicked_closes(ui, &Entry { text, look: Look::Danger, ..Default::default() })
}

/// An on / off entry. Clicking flips it and leaves the menu open, so several can be set at once.
pub fn check_item(ui: &mut Ui, text: &str, on: &mut bool) -> Response {
    let (mut response, _) = entry(ui, &Entry { text, tick: Some(*on), ..Default::default() });
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response
}

/// A colour to pick, with a dot of it before its name.
pub fn swatch_item(ui: &mut Ui, name: &str, hex: &str, on: bool) -> Response {
    let tokens = Tokens::of(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width().max(150.0), 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    if response.hovered() {
        ui.painter().rect_filled(rect, tokens.rs(), tokens.p.bg_card_hover);
    }
    let dot = pos2(rect.min.x + 18.0, rect.center().y);
    let colour = lum_theme::Rgb::parse(hex).map_or(tokens.p.primary, crate::theme::colour);
    ui.painter().circle_filled(dot, 5.5, colour);
    if on {
        ui.painter().circle_stroke(dot, 8.0, Stroke::new(1.5, tokens.p.text_primary));
    }
    let font = tokens.font(13.0, Weight::Regular, false);
    let at = pos2(rect.min.x + 34.0, rect.center().y);
    ui.painter().text(at, egui::Align2::LEFT_CENTER, name, font, tokens.p.text_primary);
    response
}

/// An entry that opens another menu beside it when the mouse rests on it (or Right / Enter is pressed), drawn
/// like the other entries with a `›` on the right. Outside a menu it opens its menu on a click instead. Gives
/// back what `content` returned, while it is open.
pub fn submenu<R>(ui: &mut Ui, text: &str, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let (response, behind) = entry(ui, &Entry { text, arrow: true, ..Default::default() });
    let shown = if egui_menu::is_in_menu(ui) {
        SubMenu::new().show(ui, &response, content)
    } else {
        egui::Popup::menu(&response).show(content)
    };
    if shown.is_some() && !response.hovered() {
        // keep the entry lit while its menu is open, as a trail back to it
        let tokens = Tokens::of(ui.ctx());
        ui.painter().set(
            behind,
            paint::fill_shape(ui.ctx(), response.rect, tokens.rs(), &tokens, Role::BgCardHover, 1.0),
        );
    }
    shown.map(|inner| inner.inner)
}

/// A thin line between groups of entries.
pub fn separator(ui: &mut Ui) {
    let tokens = Tokens::of(ui.ctx());
    ui.spacing_mut().item_spacing.y = 0.0;
    // as narrow as can be: the menu's other entries decide its width
    let (rect, _) = ui.allocate_at_least(vec2(16.0, 9.0), Sense::hover());
    ui.painter().hline(rect.x_range().shrink(8.0), rect.center().y, tokens.p.line());
}

/// A small muted heading inside a menu ("RECENT COLOURS").
pub fn heading(ui: &mut Ui, text: &str) {
    let tokens = Tokens::of(ui.ctx());
    ui.spacing_mut().item_spacing.y = 0.0;
    let galley =
        ui.painter().layout_job(crate::text::caps(text).px(10.5).tone(crate::Tone::Muted).job(&tokens));
    let (rect, _) =
        ui.allocate_at_least(vec2(galley.size().x + 24.0, galley.size().y + 10.0), Sense::hover());
    ui.painter().galley(
        pos2(rect.min.x + 12.0, rect.center().y - galley.size().y / 2.0),
        galley,
        tokens.p.text_muted,
    );
}

/// Makes the menus this context draws keep to their content: egui's own default width is 400 px.
pub fn install(style: &mut egui::Style) {
    style.spacing.menu_width = MIN_WIDTH;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu_width(entries: impl Fn(&mut Ui)) -> f32 {
        let ctx = egui::Context::default();
        crate::setup(&ctx, crate::Tokens::dark());
        let mut width = 0.0;
        for _ in 0..3 {
            let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
                let popup = egui::Area::new(egui::Id::unique("menu-test")).show(ui.ctx(), |ui| {
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| entries(ui));
                });
                width = popup.response.rect.width();
            });
        }
        width
    }

    #[test]
    fn a_menu_is_as_wide_as_its_widest_entry_not_wider() {
        let short = menu_width(|ui| {
            item(ui, "Open");
            separator(ui);
            item(ui, "Rename…");
        });
        assert!((MIN_WIDTH..MIN_WIDTH + 1.0).contains(&short), "short entries make a narrow menu: {short}");
        let long = menu_width(|ui| {
            item(ui, "Open");
            item_with_hint(ui, "Undo the tidy up of every box", "Ctrl+Shift+Z");
        });
        assert!(long > short && long < 400.0, "the widest entry sets the width: {long}");
    }

    #[test]
    fn a_long_entry_is_cut_at_the_widest_text() {
        let width = menu_width(|ui| {
            item(ui, &"A very long name for a note ".repeat(10));
        });
        assert!(width <= 12.0 + MAX_TEXT + 24.0 + 1.0, "{width}");
    }
}
