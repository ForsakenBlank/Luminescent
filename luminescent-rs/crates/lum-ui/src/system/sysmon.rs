//! System Monitor: CPU, memory, GPU and network in a small floating panel, with a minute of history. It asks the
//! sampler for numbers only while the panel or its page is on screen.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, Rect, Shape, Stroke, Ui, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::pyjson::{self, Style};
use lum_core::store::{self, Writer};
use lum_perf::sample::GIB;
use lum_perf::{Perf, Sample, Want};
use serde_json::{Value, json};

use crate::fonts::Weight;
use crate::overlay::PageFrame;
use crate::panel::{FloatingPanel, Geometry};
use crate::system::graph::{BLUE, GREEN, ORANGE, PINK};
use crate::theme::{Tokens, alpha};
use crate::widgets::Anchor;
use crate::{Bind, Inbox, Services, UiCx, UiModule};

const HISTORY: usize = 60;
const SAVE_GEOMETRY_AFTER: Duration = Duration::from_millis(500);

/// The rows: key, heading, colour (`None`: the accent).
const ROWS: [(&str, &str, Option<Color32>); 5] = [
    ("cpu", "CPU", None),
    ("mem", "MEMORY", Some(GREEN)),
    ("gpu", "GPU", Some(ORANGE)),
    ("down", "DOWNLOAD", Some(BLUE)),
    ("up", "UPLOAD", Some(PINK)),
];

#[derive(Debug)]
enum Cmd {
    Toggle,
}

/// `512 B/s`, `1.4 MB/s` (the panel's own rounding).
pub fn rate(bps: f64) -> String {
    let mut v = bps;
    for unit in ["B/s", "KB/s", "MB/s", "GB/s"] {
        if v < 1024.0 || unit == "GB/s" {
            return if unit == "B/s" { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") };
        }
        v /= 1024.0;
    }
    String::new()
}

/// One row's text and the value its line plots, `None` for a GPU the computer does not have.
pub fn row_values(s: &Sample) -> [(String, Option<f64>); 5] {
    let cpu = s.cpu.usage;
    let temp = s.cpu.temp.map_or(String::new(), |t| format!("  ·  {t:.0}°C"));
    let (used, total) = (s.mem.used as f64 / GIB as f64, s.mem.total as f64 / GIB as f64);
    let mem_pct = if total > 0.0 { 100.0 * used / total } else { 0.0 };
    let gpu = s.main_gpu().and_then(|g| {
        let load = g.load?;
        let mut parts = vec![format!("{load:.0} %")];
        if let (Some(u), Some(t)) = (g.vram_used, g.vram_total.filter(|t| *t > 0)) {
            let (u, t) = (u as f64 / GIB as f64, t as f64 / GIB as f64);
            parts.push(if t >= 10.0 {
                format!("{u:.1} / {t:.0} GiB")
            } else {
                format!("{u:.1} / {t:.1} GiB")
            });
        }
        if let Some(t) = g.temp {
            parts.push(format!("{t:.0}°C"));
        }
        Some((parts.join("  ·  "), load))
    });
    [
        (format!("{cpu:.0} %{temp}"), Some(cpu)),
        (format!("{used:.1} / {total:.1} GiB"), Some(mem_pct)),
        gpu.map_or((String::new(), None), |(text, load)| (text, Some(load))),
        (rate(s.net.down), Some(s.net.down)),
        (rate(s.net.up), Some(s.net.up)),
    ]
}

/// A minute of one value as a filled line; `top`: the value at the top (`None`: the largest shown).
fn spark(
    painter: &egui::Painter,
    rect: Rect,
    values: &VecDeque<f32>,
    colour: Color32,
    top: Option<f32>,
    tokens: &Tokens,
) {
    let r = Rect::from_min_max(rect.min + vec2(0.0, 1.0), rect.max - vec2(0.0, 1.0));
    painter.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, tokens.p.border));
    if values.len() < 2 {
        return;
    }
    let top = top.unwrap_or_else(|| values.iter().fold(1.0f32, |a, b| a.max(*b)));
    let step = r.width() / (HISTORY - 1) as f32;
    let x0 = r.right() - step * (values.len() - 1) as f32;
    let at = |i: usize, v: f32| pos2(x0 + i as f32 * step, r.bottom() - (v / top).min(1.0) * r.height());
    for points in super::graph::pieces(values.iter().copied(), at) {
        spark_piece(painter, r, points, colour);
    }
}

fn spark_piece(painter: &egui::Painter, r: Rect, points: Vec<egui::Pos2>, colour: Color32) {
    let fill = alpha(colour, 50.0 / 255.0);
    let mut mesh = egui::Mesh::default();
    for pair in points.windows(2) {
        let i = mesh.vertices.len() as u32;
        for p in [pair[0], pair[1], pos2(pair[1].x, r.bottom()), pos2(pair[0].x, r.bottom())] {
            mesh.colored_vertex(p, fill);
        }
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    }
    painter.add(mesh);
    painter.add(Shape::line(points, Stroke::new(1.5, colour)));
}

pub struct SysmonModule {
    services: Services,
    inbox: Inbox<Cmd>,
    perf: Perf,
    running: bool,
    panel: FloatingPanel,
    writer: Writer,
    geometry_due: Option<Instant>,
    rows: [(String, VecDeque<f32>); 5],
    shown: [bool; 5],
    seq: u64,
    last_push: f64,
    page_pass: u64,
    wanted: bool,
}

impl std::fmt::Debug for SysmonModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SysmonModule").field("running", &self.running).finish_non_exhaustive()
    }
}

impl SysmonModule {
    pub fn new(services: &Services, perf: Perf) -> SysmonModule {
        SysmonModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            perf,
            running: false,
            panel: FloatingPanel::new("sysmon", "System", Geometry { x: 0.0, y: 0.0, w: 280.0, h: 330.0 })
                .min_size(vec2(240.0, 260.0))
                .drag_needs_edit_mode(false)
                .activate_on_show(false),
            writer: Writer::new("sysmon-save"),
            geometry_due: None,
            rows: std::array::from_fn(|_| ("…".to_owned(), VecDeque::with_capacity(HISTORY))),
            shown: [true, true, false, true, true],
            seq: 0,
            last_push: 0.0,
            page_pass: 0,
            wanted: false,
        }
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_open()
    }

    /// The text of each row now (for tests).
    pub fn texts(&self) -> Vec<String> {
        self.rows.iter().map(|r| r.0.clone()).collect()
    }

    fn path(&self) -> std::path::PathBuf {
        self.services.data_file("sysmon.json")
    }

    fn place(&mut self) {
        let saved = store::load_json(&self.path()).filter(Value::is_object).unwrap_or_default();
        let num = |k: &str| saved[k].as_f64().map(|v| v as f32);
        let g = &mut self.panel.geometry;
        g.w = num("w").unwrap_or(280.0);
        g.h = num("h").unwrap_or(330.0);
        match (num("x"), num("y")) {
            (Some(x), Some(y)) => (g.x, g.y) = (x, y),
            _ => {
                let screens = crate::window::screens();
                if let Some(s) = screens.first() {
                    let at = Anchor::TopRight.place(vec2(g.w, g.h), 16.0, s.rect);
                    (g.x, g.y) = (at.x, at.y);
                }
            }
        }
    }

    fn save_geometry(&mut self) {
        self.geometry_due = None;
        let g = self.panel.geometry;
        let v = json!({"x": g.x.round() as i64, "y": g.y.round() as i64, "w": g.w.round() as i64, "h": g.h.round() as i64});
        self.writer.save(&self.path(), pyjson::to_string(&v, Style::COMPACT));
    }

    fn take_sample(&mut self) {
        let seq = self.perf.seq();
        if seq == self.seq {
            return;
        }
        self.seq = seq;
        let Some(s) = self.perf.latest() else { return };
        // the panel keeps one point a second however often Performance measures
        // (a clock that was set back makes this negative: that froze the panel until the time had caught up)
        let since = s.time - self.last_push;
        if (0.0..0.9).contains(&since) {
            return;
        }
        self.last_push = s.time;
        // it was closed for a while: what was before is that much further back
        let missed = if since > 3.0 { (since as usize).min(HISTORY) } else { 0 };
        for (_, h) in &mut self.rows {
            for _ in 0..missed {
                if h.len() == HISTORY {
                    h.pop_front();
                }
                h.push_back(f32::NAN);
            }
        }
        for (i, (text, value)) in row_values(&s).into_iter().enumerate() {
            self.shown[i] = value.is_some() || ROWS[i].0 != "gpu";
            self.rows[i].0 = text;
            if let Some(v) = value {
                let h = &mut self.rows[i].1;
                if h.len() == HISTORY {
                    h.pop_front();
                }
                h.push_back(v.max(0.0) as f32);
            }
        }
    }

    fn refresh_wants(&mut self, pass: u64) {
        let page_shown = self.page_pass > 0 && self.page_pass + 2 >= pass;
        let want = self.running && (self.panel.is_open() || page_shown);
        if want != self.wanted {
            self.wanted = want;
            let services = self.services.clone();
            let waker: Arc<dyn Fn() + Send + Sync> = Arc::new(move || services.wake());
            self.perf.want("sysmon", want.then(|| Want::every(1.0)), Some(waker));
        }
    }

    fn draw(&self, ui: &mut Ui, rect: Rect, tokens: &Tokens) {
        let inner = Rect::from_min_max(rect.min + vec2(14.0, 10.0), rect.max - vec2(14.0, 14.0));
        let mut y = inner.top();
        let p = ui.painter();
        for (i, (key, name, colour)) in ROWS.iter().enumerate() {
            if !self.shown[i] {
                continue;
            }
            let colour = colour.unwrap_or(tokens.p.primary);
            let head = Rect::from_min_size(pos2(inner.left(), y + 2.0), vec2(inner.width(), 16.0));
            p.text(
                head.left_center(),
                Align2::LEFT_CENTER,
                *name,
                tokens.font(9.5, Weight::SemiBold, true),
                tokens.p.text_muted,
            );
            p.text(
                head.right_center(),
                Align2::RIGHT_CENTER,
                &self.rows[i].0,
                tokens.font(11.0, Weight::Medium, true),
                tokens.p.text_primary,
            );
            let line =
                Rect::from_min_size(pos2(inner.left(), head.bottom() + 2.0), vec2(inner.width(), 26.0));
            let top = if matches!(*key, "down" | "up") { None } else { Some(100.0) };
            spark(p, line, &self.rows[i].1, colour, top, tokens);
            y = line.bottom() + 6.0;
        }
    }
}

impl Module for SysmonModule {
    fn key(&self) -> &'static str {
        "sysmon"
    }

    fn title(&self) -> &'static str {
        "System Monitor"
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.panel.opacity = cx.settings.get_f64("sysmon.bg_opacity").unwrap_or(0.88) as f32;
        self.place();
        self.running = true;
        if cx.shows_on_start("sysmon") {
            self.panel.open();
        }
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        if self.geometry_due.is_some() {
            self.save_geometry();
        }
        self.writer.flush();
        self.panel.close();
        self.running = false;
        self.wanted = false;
        self.perf.want("sysmon", None, None);
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.panel.opacity = cx.settings.get_f64("sysmon.bg_opacity").unwrap_or(0.88) as f32;
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![self.inbox.action("toggle", "System monitor (CPU, RAM, GPU, network)", || Cmd::Toggle)]
    }
}

impl UiModule for SysmonModule {
    fn binds(&self) -> Vec<Bind> {
        vec![Bind { setting: "hotkey", id: "toggle", label: "system monitor" }]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "toggle" {
            self.inbox.push(Cmd::Toggle);
        }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("sysmon")
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("toggle".into(), "System monitor".into())]
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        for Cmd::Toggle in self.inbox.take() {
            self.panel.toggle();
        }
        if !self.running {
            return;
        }
        self.take_sample();
        self.refresh_wants(crate::window::root_pass(cx.ctx));
        if self.panel.is_open() {
            let tokens = cx.tokens.clone();
            let mut panel = self.panel.clone();
            let response = panel.show(cx.ctx, |ui| {
                let rect = ui.max_rect();
                self.draw(ui, rect, &tokens);
            });
            if response.escape {
                panel.close();
            }
            if response.geometry_changed {
                self.geometry_due.get_or_insert(Instant::now() + SAVE_GEOMETRY_AFTER);
            }
            self.panel = panel;
        }
        if let Some(due) = self.geometry_due {
            let now = Instant::now();
            if now >= due {
                self.save_geometry();
            } else {
                cx.ctx.request_repaint_after(due - now);
            }
        }
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        if !self.running {
            return PageFrame::default();
        }
        self.page_pass = crate::window::root_pass(cx.ctx);
        self.take_sample();
        self.refresh_wants(self.page_pass);
        let tokens = cx.tokens.clone();
        let card = Rect::from_min_size(
            rect.min + vec2(24.0, 16.0),
            vec2(320.0f32.min(rect.width() - 48.0), 330.0f32.min(rect.height() - 32.0)),
        );
        ui.painter().rect_filled(card, tokens.r(), tokens.p.bg_card);
        ui.painter().rect_stroke(
            card,
            tokens.r(),
            Stroke::new(1.0, tokens.p.border),
            egui::StrokeKind::Inside,
        );
        self.draw(ui, card, &tokens);
        PageFrame::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_like_python() {
        assert_eq!(rate(512.0), "512 B/s");
        assert_eq!(rate(1536.0), "1.5 KB/s");
        assert_eq!(rate(5.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0), "5120.0 GB/s");
        let mut s = Sample::default();
        s.cpu.usage = 12.4;
        s.cpu.temp = Some(55.2);
        s.mem.used = 3 * GIB;
        s.mem.total = 16 * GIB;
        s.net.down = 2048.0;
        let rows = row_values(&s);
        assert_eq!(rows[0].0, "12 %  ·  55°C");
        assert_eq!(rows[1].0, "3.0 / 16.0 GiB");
        assert_eq!(rows[2], (String::new(), None), "no GPU, no row");
        assert_eq!(rows[3].0, "2.0 KB/s");
        s.gpus.push(lum_perf::Gpu {
            load: Some(30.0),
            vram_used: Some(GIB),
            vram_total: Some(12 * GIB),
            temp: Some(60.0),
            ..Default::default()
        });
        assert_eq!(row_values(&s)[2].0, "30 %  ·  1.0 / 12 GiB  ·  60°C");
        s.gpus[0].vram_total = Some(GIB / 2);
        assert_eq!(row_values(&s)[2].0, "30 %  ·  1.0 / 0.5 GiB  ·  60°C");
    }
}
