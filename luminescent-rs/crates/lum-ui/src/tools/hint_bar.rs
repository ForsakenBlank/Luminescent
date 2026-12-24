//! The bar at the top of a screen tool that says what the mouse and the keys do: key caps with a few words each, on
//! a pill that can be read over any picture. One look for the colour picker, the ruler, Text Grab and Doodle.

use egui::{Context, Id, Rect, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use lum_core::settings::Settings;

use crate::fonts::Weight;
use crate::theme::Tokens;
use crate::widgets::key_cap;

/// From the top of the screen to the bar.
pub const TOP: f32 = 22.0;
const HEIGHT: f32 = 34.0;
/// The bar is gone when the mouse is this close, and whole again from [`FAR`]: what is under it may be the very thing
/// to measure.
const NEAR: f32 = 8.0;
const FAR: f32 = 70.0;

fn off_id() -> Id {
    Id::unique("lum-tool-hints-off")
}

/// Reads `ui.tool_hints` for this frame.
pub fn read(ctx: &Context, settings: &Settings) {
    let off = !settings.get_bool("ui.tool_hints", true);
    ctx.data_mut(|d| d.insert_temp(off_id(), off));
}

/// How much of the bar is left with the mouse this far away.
fn strength(distance: f32) -> f32 {
    ((distance - NEAR) / (FAR - NEAR)).clamp(0.0, 1.0)
}

/// Draws the bar with its top at `top`, in the middle of `area`. `parts`: the keys and what they do.
pub fn show(ui: &mut Ui, area: Rect, top: f32, parts: &[(&str, &str)]) {
    if ui.data(|d| d.get_temp::<bool>(off_id())).unwrap_or(false) || parts.is_empty() {
        return;
    }
    let tokens = Tokens::of(ui.ctx());
    let p = &tokens.p;
    let words = tokens.font(12.0, Weight::Regular, false);
    let caps = tokens.font(11.0, Weight::Medium, true);
    let mut texts: Vec<_> = parts
        .iter()
        .map(|(keys, does)| {
            let cap = ui.painter().layout_no_wrap((*keys).to_owned(), caps.clone(), p.text_primary);
            let does = ui.painter().layout_no_wrap((*does).to_owned(), words.clone(), p.text_secondary);
            (cap.size() + vec2(12.0, 4.0), does)
        })
        .collect();
    let (inside, between) = (7.0, 18.0);
    let one = |(cap, does): &(egui::Vec2, std::sync::Arc<egui::Galley>)| cap.x + inside + does.size().x;
    let sum = |texts: &[_]| texts.iter().map(one).sum::<f32>() + between * (texts.len() - 1) as f32;
    let mut parts = parts.to_vec();
    // on a narrow screen the last ones go, but not the way out
    while parts.len() > 2 && sum(&texts) + 52.0 > area.width() {
        parts.remove(parts.len() - 2);
        texts.remove(texts.len() - 2);
    }
    let wide = sum(&texts);
    let bar = Rect::from_min_size(
        pos2((area.center().x - wide / 2.0 - 14.0).round(), top),
        vec2(wide + 28.0, HEIGHT),
    );
    let said: Vec<String> = parts.iter().map(|(keys, does)| format!("{keys}: {does}")).collect();
    let said = said.join(", ");
    ui.interact(
        bar,
        Id::unique(("lum-tool-hint", area.min.x as i32, area.min.y as i32)),
        egui::Sense::hover(),
    )
    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, said.clone()));

    let mouse = ui.input(|i| i.pointer.hover_pos());
    let left = mouse.map_or(1.0, |at| strength(bar.distance_to_pos(at)));
    if left <= 0.0 {
        return;
    }
    let mut faded = ui.new_child(UiBuilder::new().max_rect(area));
    faded.multiply_opacity(left);
    let ui = &faded;
    ui.painter().rect(bar, HEIGHT / 2.0, p.bg_base, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let mut x = bar.min.x + 14.0;
    for ((keys, _), (cap, does)) in parts.iter().zip(texts) {
        key_cap(ui, pos2(x, bar.center().y - cap.y / 2.0), keys);
        x += cap.x + inside;
        let wide = does.size().x;
        ui.painter().galley(pos2(x, bar.center().y - does.size().y / 2.0), does, p.text_secondary);
        x += wide + between;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_makes_room_for_the_mouse() {
        assert!(strength(0.0) <= 0.0, "nothing left right over it");
        assert!(strength(39.0) > 0.4 && strength(39.0) < 0.6);
        assert!(strength(200.0) >= 1.0);
    }
}
