//! System Monitor: CPU, memory, GPU and network in a small floating panel, with a minute of history. It asks the
//! sampler for numbers only while the panel or its page is on screen.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::pyjson::{self, Style};
use lum_core::store::{self, Writer};
use lum_perf::format::used_of;
use lum_perf::{Perf, Sample, Want};
use serde_json::{Value, json};

use crate::fonts::Weight;
use crate::overlay::PageFrame;
use crate::panel::{FloatingPanel, Geometry};
use crate::system::graph::{self, BLUE, GREEN, ORANGE, PINK, PURPLE, YELLOW};
use crate::theme::{Tokens, alpha};
use crate::widgets::{Anchor, menu};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

/// Seconds kept, whatever is shown of them.
const LONGEST: usize = 900;
const SAVE_AFTER: Duration = Duration::from_millis(500);
/// Between two points of a graph, in pixels: closer ones can not be told apart.
const POINT: f32 = 2.0;

/// One thing it can show: key, heading, colour (`None`: the accent) and whether it goes from 0 to 100.
struct Row {
    key: &'static str,
    name: &'static str,
    colour: Option<Color32>,
    percent: bool,
}

const fn row(key: &'static str, name: &'static str, colour: Option<Color32>, percent: bool) -> Row {
    Row { key, name, colour, percent }
}

const ROWS: [Row; 11] = [
    row("cpu", "CPU", None, true),
    row("mem", "MEMORY", Some(GREEN), true),
    row("gpu", "GPU", Some(ORANGE), true),
    row("vram", "VRAM", Some(PINK), true),
    row("cpu_temp", "CPU TEMPERATURE", Some(YELLOW), true),
    row("gpu_temp", "GPU TEMPERATURE", Some(YELLOW), true),
    row("read", "DISK READ", Some(PURPLE), false),
    row("write", "DISK WRITE", Some(PURPLE), false),
    row("down", "DOWNLOAD", Some(BLUE), false),
    row("up", "UPLOAD", Some(PINK), false),
    row("battery", "BATTERY", Some(GREEN), true),
];
/// What it showed before the rows could be chosen.
const USUAL: [&str; 5] = ["cpu", "mem", "gpu", "down", "up"];
const STYLES: [(&str, &str); 3] = [("graphs", "Graphs"), ("bars", "Bars"), ("compact", "Only the numbers")];
const HISTORIES: [(usize, &str); 3] = [(60, "1 minute"), (300, "5 minutes"), (900, "15 minutes")];

/// `sysmon.json` besides the panel's place.
#[derive(Debug, Clone, PartialEq)]
struct Config {
    rows: Vec<String>,
    style: String,
    history: usize,
    /// A colour of its own for a row, by its key.
    colours: serde_json::Map<String, Value>,
    /// A click opens Performance.
    opens: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            rows: USUAL.map(str::to_owned).to_vec(),
            style: "graphs".to_owned(),
            history: 60,
            colours: serde_json::Map::new(),
            opens: true,
        }
    }
}

impl Config {
    fn read(saved: &Value) -> Config {
        let usual = Config::default();
        let known = |key: &str| ROWS.iter().any(|r| r.key == key);
        let rows = saved["rows"].as_array().map(|list| {
            list.iter().filter_map(Value::as_str).filter(|k| known(k)).map(str::to_owned).collect()
        });
        Config {
            rows: rows.unwrap_or(usual.rows),
            style: saved["style"].as_str().unwrap_or("graphs").to_owned(),
            history: saved["history_secs"].as_u64().map_or(60, |n| (n as usize).clamp(30, 900)),
            colours: saved["colours"].as_object().cloned().unwrap_or_default(),
            opens: saved["click_opens"].as_str().is_none_or(|p| !p.is_empty()),
        }
    }

    fn row_height(&self) -> f32 {
        match self.style.as_str() {
            "bars" => 34.0,
            "compact" => 22.0,
            _ => 52.0,
        }
    }

    fn colour(&self, row: &Row, tokens: &Tokens) -> Color32 {
        let own = self.colours.get(row.key).and_then(Value::as_str).and_then(lum_theme::Rgb::parse);
        match (own, row.colour) {
            (Some(own), _) => crate::theme::colour(own),
            (None, Some(usual)) => graph::fit(usual, tokens),
            (None, None) => tokens.p.primary,
        }
    }
}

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

/// A row's text and the value its line plots, `None` for something the computer does not have.
fn row_value(key: &str, s: &Sample) -> Option<(String, f64)> {
    let gpu = s.main_gpu();
    let degrees = |t: f64| (format!("{t:.0}°C"), t);
    match key {
        "cpu" => {
            let temp = s.cpu.temp.map_or(String::new(), |t| format!("  ·  {t:.0}°C"));
            Some((format!("{:.0} %{temp}", s.cpu.usage), s.cpu.usage))
        }
        "mem" => {
            let part = if s.mem.total > 0 { 100.0 * s.mem.used as f64 / s.mem.total as f64 } else { 0.0 };
            Some((used_of(s.mem.used, s.mem.total), part))
        }
        "gpu" => {
            let g = gpu?;
            let load = g.load?;
            let mut parts = vec![format!("{load:.0} %")];
            if let (Some(u), Some(t)) = (g.vram_used, g.vram_total.filter(|t| *t > 0)) {
                parts.push(used_of(u, t));
            }
            if let Some(t) = g.temp {
                parts.push(format!("{t:.0}°C"));
            }
            Some((parts.join("  ·  "), load))
        }
        "vram" => {
            let (used, total) = (gpu?.vram_used?, gpu?.vram_total.filter(|t| *t > 0)?);
            Some((used_of(used, total), 100.0 * used as f64 / total as f64))
        }
        "cpu_temp" => s.cpu.temp.map(degrees),
        "gpu_temp" => gpu?.temp.map(degrees),
        "read" => Some((rate(s.disk.read), s.disk.read)),
        "write" => Some((rate(s.disk.write), s.disk.write)),
        "down" => Some((rate(s.net.down), s.net.down)),
        "up" => Some((rate(s.net.up), s.net.up)),
        "battery" => {
            let b = s.battery?;
            let how = if b.plugged { "  ·  plugged in" } else { "" };
            Some((format!("{:.0} %{how}", b.percent), b.percent))
        }
        _ => None,
    }
}

/// The last `history` seconds of one value as a filled line; `top`: the value at the top (`None`: the largest shown).
fn spark(
    painter: &egui::Painter,
    rect: Rect,
    (values, taken): (&VecDeque<f32>, usize),
    history: usize,
    colour: Color32,
    top: Option<f32>,
    tokens: &Tokens,
) {
    let r = Rect::from_min_max(rect.min + vec2(0.0, 1.0), rect.max - vec2(0.0, 1.0));
    painter.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, tokens.p.border));
    let from = values.len().saturating_sub(history);
    if values.len() - from < 2 {
        return;
    }
    // many seconds in few pixels: the highest of each few
    let every = ((history as f32 * POINT / r.width().max(1.0)).ceil() as usize).max(1);
    let shown: Vec<f32> = values.range(from..).copied().collect();
    // always the same seconds together, or the line trembled with every new one
    let (whole, newest) = shown.split_at(shown.len() - (taken % every).min(shown.len()));
    let highest = |few: &[f32]| few.iter().copied().fold(f32::NAN, f32::max);
    let mut points: Vec<f32> = whole.rchunks(every).rev().map(highest).collect();
    if !newest.is_empty() {
        points.push(highest(newest));
    }
    let top = top.unwrap_or_else(|| points.iter().fold(1.0f32, |a, b| a.max(*b)));
    let step = r.width() / ((history / every).max(2) - 1) as f32;
    let x0 = r.right() - step * (points.len() - 1) as f32;
    let at = |i: usize, v: f32| pos2(x0 + i as f32 * step, r.bottom() - (v / top).min(1.0) * r.height());
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    for points in super::graph::pieces(points.iter().copied(), at) {
        spark_piece(&painter, r, points, colour);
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
    /// `sysmon.json` as it was read, for keys this version does not know.
    file: Value,
    config: Config,
    save_due: Option<Instant>,
    /// Every row's text and last quarter of an hour, in the order of [`ROWS`].
    rows: [(String, VecDeque<f32>); ROWS.len()],
    /// The computer has what the row shows.
    there: [bool; ROWS.len()],
    seq: u64,
    /// Seconds taken in since it started.
    taken: usize,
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
                .min_size(vec2(240.0, 90.0))
                .drag_needs_edit_mode(false)
                .activate_on_show(false),
            writer: Writer::new("sysmon-save"),
            file: Value::Null,
            config: Config::default(),
            save_due: None,
            rows: std::array::from_fn(|_| ("…".to_owned(), VecDeque::new())),
            // until something was read: what every computer has
            there: std::array::from_fn(|i| {
                !matches!(ROWS[i].key, "gpu" | "vram" | "cpu_temp" | "gpu_temp" | "battery")
            }),
            seq: 0,
            taken: 0,
            last_push: 0.0,
            page_pass: 0,
            wanted: false,
        }
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_open()
    }

    /// The text of each row on it now (for tests).
    pub fn texts(&self) -> Vec<String> {
        self.shown().map(|i| self.rows[i].0.clone()).collect()
    }

    /// The rows it shows, by their place in [`ROWS`].
    fn shown(&self) -> impl Iterator<Item = usize> + '_ {
        (0..ROWS.len()).filter(|i| self.there[*i] && self.config.rows.iter().any(|k| k == ROWS[*i].key))
    }

    fn path(&self) -> std::path::PathBuf {
        self.services.data_file("sysmon.json")
    }

    fn place(&mut self) {
        let saved = store::load_json(&self.path()).filter(Value::is_object).unwrap_or_else(|| json!({}));
        self.config = Config::read(&saved);
        self.file = saved.clone();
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

    fn save(&mut self) {
        self.save_due = None;
        let g = self.panel.geometry;
        let mut file = std::mem::take(&mut self.file);
        for (key, value) in [("x", g.x), ("y", g.y), ("w", g.w), ("h", g.h)] {
            file[key] = json!(value.round() as i64);
        }
        let usual = Config::default();
        let c = &self.config;
        // what was never changed stays out of the file
        for (key, value, changed) in [
            ("rows", json!(c.rows), c.rows != usual.rows),
            ("style", json!(c.style), c.style != usual.style),
            ("history_secs", json!(c.history), c.history != usual.history),
            ("click_opens", json!(if c.opens { "performance" } else { "" }), c.opens != usual.opens),
        ] {
            if changed || file.get(key).is_some() {
                file[key] = value;
            }
        }
        self.writer.save(&self.path(), pyjson::to_string(&file, Style::COMPACT));
        self.file = file;
    }

    /// Changes what it shows, and makes the panel as high as that needs.
    fn change(&mut self, change: impl FnOnce(&mut Config)) {
        let before = self.needed();
        change(&mut self.config);
        // as much more or less room as the rows take, so one that was made bigger by hand stays bigger
        self.panel.geometry.h = (self.panel.geometry.h + self.needed() - before).max(90.0);
        self.save_due = Some(Instant::now());
    }

    fn needed(&self) -> f32 {
        self.shown().count() as f32 * self.config.row_height()
    }

    /// What a right click offers, on the panel and on the page.
    fn menu(&mut self, ui: &mut Ui) {
        menu::heading(ui, "SHOW");
        for row in &ROWS {
            let mut on = self.config.rows.iter().any(|k| k == row.key);
            let name = row.name.to_lowercase();
            let mut name =
                name.replacen("cpu", "CPU", 1).replacen("gpu", "GPU", 1).replacen("vram", "VRAM", 1);
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            if menu::check_item(ui, &name, &mut on).clicked() {
                self.change(|c| {
                    if !on {
                        c.rows.push(row.key.to_owned());
                    } else {
                        c.rows.retain(|k| k != row.key);
                    }
                });
            }
        }
        menu::separator(ui);
        menu::submenu(ui, "As", |ui| {
            for (key, name) in STYLES {
                let mut on = self.config.style == key;
                if menu::check_item(ui, name, &mut on).clicked() {
                    self.change(|c| c.style = key.to_owned());
                }
            }
        });
        menu::submenu(ui, "Graphs go back", |ui| {
            for (secs, name) in HISTORIES {
                let mut on = self.config.history == secs;
                if menu::check_item(ui, name, &mut on).clicked() {
                    self.change(|c| c.history = secs);
                }
            }
        });
        let mut opens = self.config.opens;
        if menu::check_item(ui, "A click opens Performance", &mut opens).clicked() {
            self.change(|c| c.opens = !c.opens);
        }
    }

    /// Clicks on it: a left one opens Performance, a right one the menu.
    fn answer(&mut self, ui: &mut Ui, rect: Rect, salt: &str) {
        let response = ui.interact(rect, egui::Id::unique(("lum-sysmon", salt)), Sense::click());
        if response.clicked() && self.config.opens {
            self.services.send(Request::RunAction("performance:toggle".to_owned()));
        }
        if response.hovered() && self.config.opens {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response.context_menu(|ui| self.menu(ui));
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
        let missed = if since > 3.0 { (since as usize).min(LONGEST) } else { 0 };
        self.taken += missed + 1;
        for (i, row) in ROWS.iter().enumerate() {
            let value = row_value(row.key, &s);
            self.there[i] = value.is_some();
            let (text, history) = &mut self.rows[i];
            history.extend(std::iter::repeat_n(f32::NAN, missed));
            if let Some((said, v)) = value {
                *text = said;
                history.push_back(v.max(0.0) as f32);
            }
            let over = history.len().saturating_sub(LONGEST);
            history.drain(..over);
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
        let height = self.config.row_height();
        for (n, i) in self.shown().enumerate() {
            let top = pos2(inner.left(), inner.top() + n as f32 * height);
            self.draw_row(ui, Rect::from_min_size(top, vec2(inner.width(), height - 6.0)), i, tokens);
        }
    }

    /// One row: its name and value, and under them its graph or bar in what is left of `rect`.
    fn draw_row(&self, ui: &Ui, rect: Rect, i: usize, tokens: &Tokens) {
        let row = &ROWS[i];
        let (text, history) = &self.rows[i];
        let p = ui.painter();
        let colour = self.config.colour(row, tokens);
        let head = Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(rect.width(), 16.0));
        let value = p.text(
            head.right_center(),
            Align2::RIGHT_CENTER,
            text,
            tokens.font(11.0, Weight::Medium, true),
            tokens.p.text_primary,
        );
        p.with_clip_rect(p.clip_rect().intersect(head.with_max_x(value.left() - 6.0))).text(
            head.left_center(),
            Align2::LEFT_CENTER,
            row.name,
            tokens.font(10.5, Weight::SemiBold, true),
            tokens.p.text_muted,
        );
        let below = Rect::from_min_max(pos2(rect.left(), head.bottom() + 2.0), rect.max);
        match self.config.style.as_str() {
            "compact" => {}
            "bars" => {
                // a rate has no end: its bar is a part of the most there was
                let most = if row.percent { 100.0 } else { history.iter().fold(1.0f32, |a, b| a.max(*b)) };
                let now = history.back().copied().filter(|v| !v.is_nan()).unwrap_or(0.0);
                let bar = Rect::from_min_size(below.min + vec2(0.0, 1.0), vec2(below.width(), 5.0));
                p.rect_filled(bar, 2.5, tokens.p.bg_frame);
                let filled = vec2(bar.width() * (now / most).clamp(0.0, 1.0), bar.height());
                p.rect_filled(Rect::from_min_size(bar.min, filled), 2.5, colour);
            }
            _ => {
                let top = row.percent.then_some(100.0);
                spark(p, below, (history, self.taken), self.config.history, colour, top, tokens);
            }
        }
    }

    /// The overlay's page: the same rows as cards as wide as the page, with room for their graphs.
    fn draw_page(&self, ui: &mut Ui, rect: Rect, tokens: &Tokens) {
        const GAP: f32 = 14.0;
        let inner = rect.shrink2(vec2(24.0, 16.0));
        let shown: Vec<usize> = self.shown().collect();
        if shown.is_empty() {
            return;
        }
        let columns = ((inner.width() / 380.0).floor() as usize).clamp(1, 3).min(shown.len());
        let lines = shown.len().div_ceil(columns);
        let room = (inner.height() - GAP * (lines - 1) as f32) / lines as f32;
        let height = match self.config.style.as_str() {
            "compact" => 48.0,
            "bars" => 62.0,
            _ => room.clamp(84.0, 260.0),
        };
        let width = (inner.width() - GAP * (columns - 1) as f32) / columns as f32;
        for (n, i) in shown.into_iter().enumerate() {
            let at = vec2((n % columns) as f32 * (width + GAP), (n / columns) as f32 * (height + GAP));
            let card = Rect::from_min_size(inner.min + at, vec2(width, height));
            ui.painter().rect_filled(card, tokens.r(), tokens.p.bg_card);
            let line = Stroke::new(1.0, tokens.p.border);
            ui.painter().rect_stroke(card, tokens.r(), line, egui::StrokeKind::Inside);
            self.draw_row(ui, card.shrink2(vec2(16.0, 12.0)), i, tokens);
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
        if self.save_due.is_some() {
            self.save();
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
            let height = panel.geometry.h;
            let response = panel.show(cx.ctx, |ui| {
                let rect = ui.max_rect();
                self.answer(ui, rect, "panel");
                self.draw(ui, rect, &tokens);
            });
            if response.escape {
                panel.close();
            }
            if response.geometry_changed {
                self.save_due.get_or_insert(Instant::now() + SAVE_AFTER);
            }
            // the menu on it may have asked for another height
            let asked = self.panel.geometry.h;
            self.panel = panel;
            if asked != height {
                self.panel.geometry.h = asked;
                cx.ctx.request_repaint();
            }
        }
        if let Some(due) = self.save_due {
            let now = Instant::now();
            if now >= due {
                self.save();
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
        self.answer(ui, rect, "page");
        self.draw_page(ui, rect, &tokens);
        PageFrame::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lum_perf::sample::GIB;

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
        let text = |key: &str, s: &Sample| row_value(key, s).map(|(text, _)| text);
        assert_eq!(text("cpu", &s).as_deref(), Some("12 %  ·  55°C"));
        assert_eq!(text("mem", &s).as_deref(), Some("3.0 / 16.0 GB"));
        assert_eq!(text("gpu", &s), None, "no GPU, no row");
        assert_eq!(text("down", &s).as_deref(), Some("2.0 KB/s"));
        s.gpus.push(lum_perf::Gpu {
            load: Some(30.0),
            vram_used: Some(GIB),
            vram_total: Some(12 * GIB),
            temp: Some(60.0),
            ..Default::default()
        });
        assert_eq!(text("gpu", &s).as_deref(), Some("30 %  ·  1.0 / 12.0 GB  ·  60°C"));
        assert_eq!(text("gpu_temp", &s).as_deref(), Some("60°C"));
        s.gpus[0].vram_total = Some(GIB / 2);
        assert_eq!(text("gpu", &s).as_deref(), Some("30 %  ·  1024.0 / 512.0 MB  ·  60°C"));
        assert!(ROWS.iter().all(|r| r.key != "battery" || text(r.key, &s).is_none()));
    }

    #[test]
    fn the_file_says_which_rows() {
        assert_eq!(Config::read(&json!({"x": 3})), Config::default(), "a file of before");
        let own = json!({"rows": ["vram", "rocket", "cpu"], "style": "bars", "history_secs": 300,
                         "colours": {"cpu": "#FF0000"}, "click_opens": ""});
        let c = Config::read(&own);
        assert_eq!((c.rows, c.history, c.opens), (vec!["vram".to_owned(), "cpu".to_owned()], 300, false));
    }
}
