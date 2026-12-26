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

/// One reading: its label, its value and the value's colour (`None`: the text colour).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub key: &'static str,
    pub label: &'static str,
    pub value: String,
    pub colour: Option<Color32>,
    /// The last minute of it in percent, where small graphs are wanted.
    pub graph: Vec<f32>,
}

fn line(key: &'static str, label: &'static str, value: String, colour: Option<Color32>) -> Line {
    Line { key, label, value, colour, graph: Vec::new() }
}

/// What it says before the first sample.
pub fn waiting() -> Vec<Line> {
    vec![line("cpu", "CPU", "…".to_owned(), None)]
}

/// The readings that can have a small graph, with the name of their history.
pub fn series_of(key: &str, d: &Sample) -> Option<String> {
    let gpu = |what: &str| d.main_gpu().map(|g| format!("gpu:{}:{what}", g.id));
    match key {
        "cpu" => Some("cpu".to_owned()),
        "ram" => Some("mem".to_owned()),
        "gpu" => gpu("load"),
        "vram" => gpu("vram"),
        _ => None,
    }
}

/// What the HUD shows for a sample, as `Hud.update_from` builds it.
pub fn lines(d: &Sample, hud: &Value, tokens: &Tokens) -> Vec<Line> {
    let g = d.main_gpu();
    let mut out: Vec<Line> = Vec::new();
    for el in hud["elements"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        match el {
            "cpu" => out.push(line("cpu", "CPU", format!("{:.0}%", d.cpu.usage), None)),
            "cpu_temp" => {
                if let Some(t) = d.cpu.temp {
                    let colour = temp_colour(Some(t), tokens);
                    out.push(line("cpu_temp", "CPU°", format!("{t:.0}°C"), Some(colour)));
                }
            }
            "gpu" => {
                if let Some(g) = g {
                    out.push(line("gpu", "GPU", pct(g.load).replace(' ', ""), None));
                }
            }
            "gpu_temp" => {
                if let Some(t) = g.and_then(|g| g.temp) {
                    let colour = temp_colour(Some(t), tokens);
                    out.push(line("gpu_temp", "GPU°", format!("{t:.0}°C"), Some(colour)));
                }
            }
            "vram" => {
                if let Some(g) = g
                    && let Some(total) = g.vram_total.filter(|t| *t > 0)
                {
                    let used = g.vram_used.unwrap_or(0) as f64 / GIB as f64;
                    let text = format!("{used:.1}/{:.0}G", total as f64 / GIB as f64);
                    out.push(line("vram", "VRAM", text, None));
                }
            }
            "ram" => {
                out.push(line("ram", "RAM", format!("{:.1}G", d.mem.used as f64 / GIB as f64), None));
            }
            "power" => {
                if let Some(p) = g.and_then(|g| g.power) {
                    out.push(line("power", "PWR", format!("{p:.0}W"), None));
                }
            }
            "net" => out.push(line("net", "NET", format!("↓{}", human_rate(Some(d.net.down))), None)),
            "clock" => {
                let now = jiff::ZonedDateTime::now().strftime("%H:%M").to_string();
                out.push(line("clock", "TIME", now, None));
            }
            "battery" => {
                if let Some(b) = d.battery {
                    out.push(line("battery", "BAT", format!("{:.0}%", b.percent), None));
                }
            }
            _ => {}
        }
    }
    if out.is_empty() {
        out.push(line("", "HUD", "pick items in Options".to_owned(), None));
    }
    out
}

/// The widest a value gets. The HUD is measured with these: with the digits of the moment its window changed size every
/// second, and one on the right or in the middle jumped about.
fn widest(line: &Line) -> String {
    match line.key {
        "cpu" | "gpu" | "battery" => "100%".to_owned(),
        "cpu_temp" | "gpu_temp" => "100°C".to_owned(),
        "vram" => match line.value.split_once('/') {
            Some((_, total)) => format!("{}.0/{total}", total.trim_end_matches('G')),
            None => line.value.clone(),
        },
        "ram" => "999.9G".to_owned(),
        "power" => "999W".to_owned(),
        "net" => format!("↓{}", human_rate(Some(888.8 * 1024.0 * 1024.0))),
        "clock" => "00:00".to_owned(),
        _ => line.value.clone(),
    }
}

fn number(hud: &Value, key: &str, usual: f64, lo: f64, hi: f64) -> f32 {
    hud[key].as_f64().unwrap_or(usual).clamp(lo, hi) as f32
}

fn size_px(hud: &Value) -> f32 {
    number(hud, "size", 11.0, 8.0, 28.0)
}

fn row_layout(hud: &Value) -> bool {
    hud["layout"] == "row"
}

/// How big everything on it is.
struct Laid {
    size: egui::Vec2,
    line_h: f32,
    /// The widest label, in a column.
    label_w: f32,
    /// The width of each reading (label and value), in a row.
    parts: Vec<f32>,
    /// The width of a small graph, 0 without them.
    graph: f32,
}

const APART: f32 = 16.0;
const GRAPH_GAP: f32 = 8.0;

fn measure(ctx: &Context, lines: &[Line], hud: &Value, tokens: &Tokens) -> Laid {
    let font = tokens.font(size_px(hud), Weight::SemiBold, true);
    let width = |text: &str| {
        ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x)
    };
    let value_w = |l: &Line| width(&l.value).max(width(&widest(l)));
    let line_h = ctx.fonts_mut(|f| f.row_height(&font));
    let graph = if hud["graphs"].as_bool().unwrap_or(false) { (line_h * 3.2).round() } else { 0.0 };
    let with_graph = |l: &Line| if graph > 0.0 && !l.graph.is_empty() { graph + GRAPH_GAP } else { 0.0 };
    let label_w = lines.iter().map(|l| width(l.label)).fold(0.0, f32::max);
    let parts: Vec<f32> =
        lines.iter().map(|l| width(&format!("{} ", l.label)) + value_w(l) + with_graph(l)).collect();
    let size = if row_layout(hud) {
        let w = parts.iter().sum::<f32>() + APART * lines.len().saturating_sub(1) as f32 + 2.0 * PAD;
        vec2(w.ceil(), (line_h + 2.0 * PAD - 4.0).ceil())
    } else {
        let value = lines.iter().map(value_w).fold(0.0, f32::max);
        let graphs = lines.iter().map(with_graph).fold(0.0, f32::max);
        vec2(
            (label_w + value + 14.0 + graphs + 2.0 * PAD).ceil(),
            (line_h * lines.len() as f32 + 2.0 * PAD - 4.0).ceil(),
        )
    };
    Laid { size, line_h, label_w, parts, graph }
}

/// The screen it goes on: the one it is set to (`hud.screen`), or the one the mouse was on when it was switched on.
fn screen_for(ctx: &Context, hud: &Value, mouse_on: Option<&str>) -> Screen {
    let screens = crate::window::screens();
    let wanted = hud["screen"].as_str().filter(|s| !s.is_empty() && *s != "cursor").or(mouse_on);
    let found = screens.iter().find(|s| Some(s.name.as_str()) == wanted).or(screens.first());
    found.cloned().unwrap_or_else(|| crate::window::fallback_screen(ctx))
}

/// Its corner, this far from the edges (`hud.x`, `hud.y`).
fn place(size: egui::Vec2, hud: &Value, screen: &Screen) -> Pos2 {
    let anchor = Anchor::from_key(hud["anchor"].as_str().unwrap_or("tl")).unwrap_or(Anchor::TopLeft);
    let away = vec2(number(hud, "x", 12.0, 0.0, 600.0), number(hud, "y", 12.0, 0.0, 600.0));
    anchor.place(size, 0.0, screen.rect.shrink2(away))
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

/// Draws the HUD window for this frame. `mouse_on`: the screen the mouse was on when it was switched on.
pub fn show(ctx: &Context, lines: &[Line], hud: &Value, tokens: &Tokens, mouse_on: Option<&str>) {
    let laid = measure(ctx, lines, hud, tokens);
    let size = laid.size;
    let screen = screen_for(ctx, hud, mouse_on);
    let at = place(size, hud, &screen);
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
    let draw = |ui: &mut egui::Ui| paint(ui, lines, hud, &laid, tokens);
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

fn paint(ui: &mut egui::Ui, lines: &[Line], hud: &Value, laid: &Laid, tokens: &Tokens) {
    let font = tokens.font(size_px(hud), Weight::SemiBold, true);
    let own = hud["accent"].as_str().and_then(lum_theme::Rgb::parse).map(crate::theme::colour);
    let (accent, text) = (own.unwrap_or(tokens.p.primary_text), tokens.p.text_primary);
    let (rect, _) = ui.allocate_exact_size(laid.size, egui::Sense::hover());
    let p = ui.painter();
    let radius = number(hud, "radius", 8.0, 0.0, 30.0);
    p.rect_filled(rect, radius, alpha(tokens.p.bg_base, number(hud, "opacity", 0.78, 0.0, 1.0)));
    if hud["border"].as_bool().unwrap_or(false) {
        p.rect_stroke(rect, radius, egui::Stroke::new(1.0, accent), egui::StrokeKind::Inside);
    }
    let top = rect.top() + PAD - 2.0;
    let write = |x: f32, y: f32, words: &str, colour: Color32| {
        p.text(pos2(x, y), egui::Align2::LEFT_TOP, words, font.clone(), colour).right()
    };
    let small_graph = |right: f32, y: f32, l: &Line| {
        if laid.graph > 0.0 && l.graph.len() > 1 {
            let area =
                Rect::from_min_max(pos2(right - laid.graph, y + 2.0), pos2(right, y + laid.line_h - 2.0));
            sparkline(p, area, &l.graph, l.colour.unwrap_or(accent));
        }
    };
    if row_layout(hud) {
        let mut x = rect.left() + PAD;
        for (l, w) in lines.iter().zip(&laid.parts) {
            let after = write(x, top, &format!("{} ", l.label), accent);
            write(after, top, &l.value, l.colour.unwrap_or(text));
            small_graph(x + w, top, l);
            x += w + APART;
        }
    } else {
        for (i, l) in lines.iter().enumerate() {
            let y = top + i as f32 * laid.line_h;
            write(rect.left() + PAD, y, l.label, accent);
            write(rect.left() + PAD + laid.label_w + 14.0, y, &l.value, l.colour.unwrap_or(text));
            small_graph(rect.right() - PAD, y, l);
        }
    }
}

/// A line of percentages, broken where nothing was measured.
fn sparkline(p: &egui::Painter, area: Rect, values: &[f32], colour: Color32) {
    let step = area.width() / GRAPH_POINTS.saturating_sub(1).max(1) as f32;
    let first = area.right() - step * values.len().saturating_sub(1) as f32;
    let at = |i: usize, v: f32| {
        pos2(first + i as f32 * step, area.bottom() - (v / 100.0).clamp(0.0, 1.0) * area.height())
    };
    for points in crate::system::graph::pieces(values.iter().copied(), at) {
        p.add(egui::Shape::line(points, egui::Stroke::new(1.2, colour)));
    }
}

/// How many steps a small graph has, a minute wide.
pub const GRAPH_POINTS: usize = 30;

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
        let got: Vec<(&str, String)> =
            lines(&d, &hud, &tokens).into_iter().map(|l| (l.label, l.value)).collect();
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
        assert_eq!(none[0].value, "pick items in Options");
    }

    #[test]
    fn it_keeps_its_size_while_the_numbers_change() {
        let ctx = Context::default();
        crate::fonts::install(&ctx);
        let tokens = Tokens::dark();
        let size = |cpu: f64, layout: &str| {
            let mut out = egui::Vec2::ZERO;
            crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
                let mut d = Sample::default();
                d.cpu.usage = cpu;
                d.cpu.temp = Some(cpu);
                d.net.down = cpu * 100_000.0;
                let hud = json!({"elements": ["cpu", "cpu_temp", "ram", "net"], "layout": layout});
                out = measure(ui.ctx(), &lines(&d, &hud, &tokens), &hud, &tokens).size;
            });
            out
        };
        for layout in ["row", "column"] {
            assert_eq!(size(3.0, layout), size(100.0, layout), "{layout}");
        }
    }

    #[test]
    fn it_goes_where_it_is_set_to_with_its_own_margins() {
        let screen = Screen::new("HDMI-A-2", Rect::from_min_size(pos2(1920.0, 0.0), vec2(1920.0, 1080.0)));
        let size = vec2(100.0, 50.0);
        let at = |hud: Value| place(size, &hud, &screen);
        assert_eq!(at(json!({})), pos2(1932.0, 12.0));
        assert_eq!(at(json!({"anchor": "tr", "x": 40, "y": 0})), pos2(3840.0 - 140.0, 0.0));
        assert_eq!(at(json!({"anchor": "bc", "y": 20})), pos2(1920.0 + 910.0, 1010.0));
    }
}
