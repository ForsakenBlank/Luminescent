//! The gaming HUD: a small always-on-top readout in a corner of the screen; clicks go through it to the game
//! underneath unless that is switched off.

use egui::{Color32, Context, Pos2, Rect, ViewportBuilder, ViewportId, pos2, vec2};
use lum_perf::Sample;
use lum_perf::format::human_rate;
use lum_perf::sample::GIB;
use serde_json::Value;

use crate::fonts::Weight;
use crate::system::graph::{pct, temp_colour};
use crate::theme::{Tokens, alpha};
use crate::widgets::Anchor;
use crate::window::{Input, Layer, LayerSpec, Screen};

const PAD: f32 = 10.0;
pub const TITLE: &str = "Luminescent HUD";

/// One line: its label, its value and the value's colour (`None`: the text colour).
pub type Line = (&'static str, String, Option<Color32>);

/// What the HUD shows for a sample, as `Hud.update_from` builds it.
pub fn lines(d: &Sample, hud: &Value, tokens: &Tokens) -> Vec<Line> {
    let g = d.main_gpu();
    let mut out: Vec<Line> = Vec::new();
    for el in hud["elements"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        match el {
            "cpu" => out.push(("CPU", format!("{:.0}%", d.cpu.usage), None)),
            "cpu_temp" => {
                if let Some(t) = d.cpu.temp {
                    out.push(("CPU°", format!("{t:.0}°C"), Some(temp_colour(Some(t), tokens))));
                }
            }
            "gpu" => {
                if let Some(g) = g {
                    out.push(("GPU", pct(g.load).replace(' ', ""), None));
                }
            }
            "gpu_temp" => {
                if let Some(t) = g.and_then(|g| g.temp) {
                    out.push(("GPU°", format!("{t:.0}°C"), Some(temp_colour(Some(t), tokens))));
                }
            }
            "vram" => {
                if let Some(g) = g
                    && let Some(total) = g.vram_total.filter(|t| *t > 0)
                {
                    let used = g.vram_used.unwrap_or(0) as f64 / GIB as f64;
                    out.push(("VRAM", format!("{used:.1}/{:.0}G", total as f64 / GIB as f64), None));
                }
            }
            "ram" => out.push(("RAM", format!("{:.1}G", d.mem.used as f64 / GIB as f64), None)),
            "power" => {
                if let Some(p) = g.and_then(|g| g.power) {
                    out.push(("PWR", format!("{p:.0}W"), None));
                }
            }
            "net" => out.push(("NET", format!("↓{}", human_rate(Some(d.net.down))), None)),
            "clock" => out.push(("TIME", jiff::ZonedDateTime::now().strftime("%H:%M").to_string(), None)),
            "battery" => {
                if let Some(b) = d.battery {
                    out.push(("BAT", format!("{:.0}%", b.percent), None));
                }
            }
            _ => {}
        }
    }
    if out.is_empty() {
        out.push(("HUD", "pick items in Options".to_owned(), None));
    }
    out
}

fn size_px(hud: &Value) -> f32 {
    hud["size"].as_f64().unwrap_or(11.0).clamp(8.0, 28.0) as f32
}

fn row_layout(hud: &Value) -> bool {
    hud["layout"] == "row"
}

/// How big the HUD is for these lines, and where the values start in a column.
fn measure(ctx: &Context, lines: &[Line], hud: &Value, tokens: &Tokens) -> (egui::Vec2, f32, f32) {
    let font = tokens.font(size_px(hud), Weight::SemiBold, true);
    let width = |text: &str| {
        ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x)
    };
    let line_h = ctx.fonts_mut(|f| f.row_height(&font));
    if row_layout(hud) {
        let w: f32 = lines.iter().map(|(a, b, _)| width(&format!("{a} {b}"))).sum::<f32>()
            + 16.0 * lines.len().saturating_sub(1) as f32
            + 2.0 * PAD;
        (vec2(w.ceil(), (line_h + 2.0 * PAD - 4.0).ceil()), 0.0, line_h)
    } else {
        let lw = lines.iter().map(|(a, _, _)| width(a)).fold(0.0, f32::max);
        let vw = lines.iter().map(|(_, b, _)| width(b)).fold(0.0, f32::max);
        let size =
            vec2((lw + vw + 14.0 + 2.0 * PAD).ceil(), (line_h * lines.len() as f32 + 2.0 * PAD - 4.0).ceil());
        (size, lw, line_h)
    }
}

/// Where the HUD goes: the corner it is set to, on the first screen.
fn place(ctx: &Context, size: egui::Vec2, hud: &Value) -> (Screen, Pos2) {
    let screen =
        crate::window::screens().into_iter().next().unwrap_or_else(|| crate::window::fallback_screen(ctx));
    let anchor = Anchor::from_key(hud["anchor"].as_str().unwrap_or("tl")).unwrap_or(Anchor::TopLeft);
    let at = anchor.place(size, 12.0, screen.rect);
    (screen, at)
}

/// The HUD's layer where it is a layer of the desktop (D83). Its point is to show over a game, and a full-screen
/// window covers the top layer, so it goes in the overlay layer.
pub const LAYER: Layer = Layer::Overlay;

/// What the HUD asks of the layer-shell host: its own small surface where its window would be, never the keys,
/// and the mouse only when it is not click-through.
pub fn layer_spec(screen: &Screen, rect: Rect, click_through: bool) -> LayerSpec {
    let input = if click_through { Input::Through } else { Input::Whole };
    LayerSpec::at(screen, rect, LAYER).input(input)
}

/// Draws the HUD window for this frame.
pub fn show(ctx: &Context, lines: &[Line], hud: &Value, tokens: &Tokens) {
    let (size, label_w, line_h) = measure(ctx, lines, hud, tokens);
    let (screen, at) = place(ctx, size, hud);
    let click_through =
        crate::window::click_through(ctx, TITLE, hud["click_through"].as_bool().unwrap_or(true));
    let title = format!("{TITLE}{}", lum_platform::desktop::marker::NO_ACTIVATE);
    let builder = ViewportBuilder::default()
        .with_title(title.clone())
        .with_app_id(lum_platform::desktop::APP_ID)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(false)
        .with_mouse_passthrough(click_through)
        .with_position(at)
        .with_inner_size(size);
    let opacity = hud["opacity"].as_f64().unwrap_or(0.78).clamp(0.0, 1.0) as f32;
    let font = tokens.font(size_px(hud), Weight::SemiBold, true);
    let (accent, text) = (tokens.p.primary_text, tokens.p.text_primary);
    let row = row_layout(hud);
    let bg = alpha(tokens.p.bg_base, opacity);
    let draw = |ui: &mut egui::Ui| {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 8.0, bg);
        let top = rect.top() + PAD - 2.0;
        if row {
            let mut x = rect.left() + PAD;
            for (a, b, c) in lines {
                let r = p.text(pos2(x, top), egui::Align2::LEFT_TOP, format!("{a} "), font.clone(), accent);
                x = r.right();
                let r = p.text(pos2(x, top), egui::Align2::LEFT_TOP, b, font.clone(), c.unwrap_or(text));
                x = r.right() + 16.0;
            }
        } else {
            for (i, (a, b, c)) in lines.iter().enumerate() {
                let y = top + i as f32 * line_h;
                p.text(pos2(rect.left() + PAD, y), egui::Align2::LEFT_TOP, *a, font.clone(), accent);
                p.text(
                    pos2(rect.left() + PAD + label_w + 14.0, y),
                    egui::Align2::LEFT_TOP,
                    b,
                    font.clone(),
                    c.unwrap_or(text),
                );
            }
        }
    };
    if ctx.embed_viewports() {
        // no windows of its own (tests, --smoke): drawn over everything where it would be
        egui::Area::new(egui::Id::unique("lum-perf-hud"))
            .fixed_pos(at)
            .order(egui::Order::Foreground)
            .interactable(!click_through)
            .show(ctx, draw);
        return;
    }
    let id = ViewportId::from_hash_of("lum-perf-hud");
    let layered =
        crate::window::layer(ctx, id, layer_spec(&screen, Rect::from_min_size(at, size), click_through));
    ctx.show_viewport_immediate(id, builder, |ui, _| draw(ui));
    if !layered {
        crate::window::shown(ctx, &title, Some(at), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_hud_as_a_layer_sits_where_its_window_would() {
        let screen = Screen::new("DP-1", Rect::from_min_size(pos2(1920.0, 0.0), vec2(2560.0, 1440.0)));
        let rect = Rect::from_min_size(pos2(1932.0, 12.0), vec2(220.0, 90.0));
        let spec = layer_spec(&screen, rect, true);
        assert_eq!(
            (spec.layer, spec.zone, spec.keyboard),
            (Layer::Overlay, -1, crate::window::Keyboard::None)
        );
        assert_eq!(
            spec.place,
            crate::window::Place::At(Rect::from_min_size(pos2(12.0, 12.0), vec2(220.0, 90.0)))
        );
        assert_eq!(spec.input, Input::Through);
        assert_eq!(layer_spec(&screen, rect, false).input, Input::Whole, "click-through off in its settings");
    }

    #[test]
    fn lines_like_python() {
        let tokens = Tokens::dark();
        let mut d = Sample::default();
        d.cpu.usage = 41.6;
        d.mem.used = 3 * GIB;
        d.gpus.push(lum_perf::Gpu {
            load: Some(88.0),
            vram_used: Some(GIB),
            vram_total: Some(8 * GIB),
            temp: Some(90.0),
            ..Default::default()
        });
        let hud = json!({"elements": ["cpu", "cpu_temp", "gpu", "gpu_temp", "vram", "ram", "battery"]});
        let got: Vec<(&str, String)> = lines(&d, &hud, &tokens).into_iter().map(|(a, b, _)| (a, b)).collect();
        assert_eq!(
            got,
            [
                ("CPU", "42%".into()),
                ("GPU", "88%".into()),
                ("GPU°", "90°C".into()),
                ("VRAM", "1.0/8G".into()),
                ("RAM", "3.0G".into())
            ]
        );
        let none = lines(&d, &json!({"elements": []}), &tokens);
        assert_eq!(none[0].1, "pick items in Options");
    }
}
