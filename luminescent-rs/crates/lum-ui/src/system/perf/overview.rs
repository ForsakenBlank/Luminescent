//! The Overview page: widgets in 1 to 4 columns, each built from the newest sample and the history as a list of
//! parts (rows, graphs, bars, rings, apps), so a card knows its height before it is drawn. The widget editor is a
//! card over the page.

use egui::{Align, Color32, Layout, Rect, Sense, StrokeKind, Ui, UiBuilder, pos2, vec2};
use lum_perf::Sample;
use lum_perf::format::{bytes, duration, human_bytes, human_rate};
use serde_json::{Value, json};

use super::apps::{App, Icons, draw_icon};
use super::data::{self, COLOURS, HEIGHTS, HISTORIES, History, SORTS, STYLES};
use crate::fonts::Weight;
use crate::system::graph::{self, RED, Style, pct, short_gpu, temp_colour};
use crate::text::Text;
use crate::theme::{Tokens, Tone, alpha};
use crate::widgets::{Button, Checkbox, Combo, IconButton, SpinBox, TextInput, menu};

/// What the person did on the page.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Edit(usize),
    Move(usize, i64),
    Resize(usize, i64),
    Duplicate(usize),
    Remove(usize),
    Save(usize, Value),
    Add(&'static str, String),
    /// From one place to another.
    Put(usize, usize),
    Columns(usize),
    /// A ready-made or a saved layout: its columns and widgets.
    Layout(usize, Value),
    KeepLayout(String),
    ForgetLayout(String),
    Reset,
}

/// Performance → Options: how the cards and their graphs are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    pub fill: Fill,
    pub grid: bool,
    pub hover: bool,
}

/// What happens with the room under a card that is shorter than its neighbour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    /// Its graph gets it.
    Stretch,
    /// The next card moves up into it.
    Pack,
    AsIs,
}

impl View {
    pub fn of(data: &Value) -> View {
        View {
            fill: match data["card_fill"].as_str() {
                Some("pack") => Fill::Pack,
                Some("as_is") => Fill::AsIs,
                _ => Fill::Stretch,
            },
            grid: data["graph_grid"].as_bool().unwrap_or(true),
            hover: data["graph_hover"].as_bool().unwrap_or(true),
        }
    }
}

/// What the page draws from.
pub struct Env<'a> {
    pub sample: Option<&'a Sample>,
    pub history: &'a History,
    pub apps: &'a [App],
    pub interval: f64,
    pub tokens: &'a Tokens,
    pub view: View,
}

/// The page's own state.
#[derive(Debug, Default)]
pub struct State {
    /// The card being dragged by its header.
    drag: Option<usize>,
    /// The question for the name of a layout.
    ask: Option<crate::dialog::AskDialog>,
    pub arranging: bool,
    pub editor: Option<Editor>,
}

/// Whether any widget needs the process list.
pub fn wants_processes(data: &Value) -> bool {
    data["widgets"].as_array().into_iter().flatten().any(|w| {
        w["type"] == "apps" || (w["type"] == "vram" && data::elements(w).iter().any(|e| e == "apps"))
    })
}

#[derive(Debug, Clone)]
enum Part {
    Name(String),
    Row {
        label: String,
        value: String,
        colour: Option<Color32>,
    },
    Graph {
        series: Vec<(Vec<f32>, Color32)>,
        /// 100 for a share of something; nothing for what has no most.
        top: Option<f32>,
        height: f32,
        style: Style,
        n: usize,
        secs: f64,
        unit: Unit,
        view: View,
    },
    Meter {
        frac: f64,
        colour: Color32,
        height: f32,
    },
    Cores(Vec<f64>),
    Ring {
        value: Option<f64>,
        text: String,
        sub: String,
        rows: Vec<Part>,
    },
    Heading(String),
    AppHead(Vec<String>),
    App {
        app: Box<App>,
        vals: Vec<String>,
        frac: f64,
        icon: bool,
        compact: bool,
    },
    Drive {
        mount: String,
        text: String,
        frac: f64,
        colour: Color32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Percent,
    Degrees,
    Rate,
}

impl Unit {
    fn text(self, v: f32) -> String {
        match self {
            Unit::Percent => format!("{v:.0} %"),
            Unit::Degrees => format!("{v:.0} °C"),
            Unit::Rate => human_rate(Some(f64::from(v))),
        }
    }
}

/// What a disk or network graph reaches to at least, in bytes a second.
const RATE_LEAST: f32 = 100_000.0;

impl Part {
    fn height(&self) -> f32 {
        match self {
            Part::Name(_) | Part::Heading(_) | Part::AppHead(_) => 16.0,
            Part::Row { .. } => 18.0,
            Part::Graph { height, .. } | Part::Meter { height, .. } => *height,
            Part::Cores(_) => 34.0,
            Part::Ring { rows, .. } => {
                let inner: f32 = rows.iter().map(|r| r.height() + 4.0).sum::<f32>() - 4.0;
                inner.max(74.0)
            }
            Part::App { compact, .. } => {
                if *compact {
                    22.0
                } else {
                    26.0
                }
            }
            Part::Drive { .. } => 30.0,
        }
    }
}

/// One widget, ready to draw.
#[derive(Debug, Clone)]
struct Card {
    title: String,
    big: String,
    colour: Color32,
    parts: Vec<Part>,
}

const GAP: f32 = 5.0;
const HEADER: f32 = 24.0;

impl Card {
    /// Gives the room its neighbours need and it does not to its graphs.
    fn stretch(&mut self, to: f32) {
        let more = to - self.height();
        let graphs = self.parts.iter().filter(|p| matches!(p, Part::Graph { .. })).count();
        if more > 0.0 && graphs > 0 {
            for part in &mut self.parts {
                if let Part::Graph { height, .. } = part {
                    *height += more / graphs as f32;
                }
            }
        }
    }

    fn height(&self) -> f32 {
        let parts: f32 = self.parts.iter().map(|p| p.height() + GAP).sum();
        10.0 + HEADER + 6.0 + parts + 12.0 - if self.parts.is_empty() { 0.0 } else { GAP }
    }
}

/// Builds a card's parts the way `WidgetCard._build_*` and `_update_*` lay them out.
struct Builder<'a> {
    cfg: &'a Value,
    els: Vec<String>,
    env: &'a Env<'a>,
    colour: Color32,
    ring: Option<(Option<f64>, String, String)>,
    ring_rows: Vec<Part>,
    parts: Vec<Part>,
    title: String,
    big: String,
}

fn row(label: &str, value: impl Into<String>) -> Part {
    Part::Row { label: label.to_owned(), value: value.into(), colour: None }
}

/// Why a graphics card's widget is empty.
fn no_gpu() -> &'static str {
    let left_out = lum_perf::reads::skipped().iter().any(|name| name.to_lowercase().starts_with("nvidia"));
    why_no_gpu(lum_perf::reads::gpu(), lum_perf::nvidia_stuck(), left_out)
}

fn why_no_gpu(wanted: bool, stuck: bool, left_out: bool) -> &'static str {
    match (wanted, stuck, left_out) {
        (false, _, _) => "Off: Settings → Performance",
        (_, true, _) => "The graphics driver stopped answering. Restart Luminescent to try again.",
        (_, _, true) => "Left out after a freeze: Performance → Options",
        _ => "No GPU found",
    }
}

/// How old the newest reading is, when it is older than it should be: a reading that hangs left the old numbers
/// on screen without a word.
fn stopped_for(env: &Env<'_>, now: f64) -> Option<f64> {
    let age = now - env.sample?.time;
    (age > (env.interval * 3.0).max(4.0)).then_some(age)
}

fn temp_text(t: Option<f64>) -> String {
    t.map_or("–".to_owned(), |t| format!("{t:.0} °C"))
}

impl<'a> Builder<'a> {
    fn new(cfg: &'a Value, env: &'a Env<'a>) -> Builder<'a> {
        let kind = cfg["type"].as_str().unwrap_or("cpu");
        let (_, title, colour, _) = data::type_of(kind);
        let colour = cfg["colour"]
            .as_str()
            .and_then(graph::hex)
            .or(colour.map(|c| graph::fit(c, env.tokens)))
            .unwrap_or(env.tokens.p.primary);
        let title = cfg["title"].as_str().filter(|t| !t.is_empty()).unwrap_or(title).to_uppercase();
        Builder {
            cfg,
            els: data::elements(cfg),
            env,
            colour,
            ring: None,
            ring_rows: Vec::new(),
            parts: Vec::new(),
            title,
            big: String::new(),
        }
    }

    fn on(&self, el: &str) -> bool {
        self.els.iter().any(|e| e == el)
    }

    fn n(&self) -> usize {
        let secs = self.cfg["history"].as_i64().unwrap_or(60) as f64;
        ((secs / self.env.interval) as usize).max(10)
    }

    fn graph_height(&self) -> f32 {
        match self.cfg["height"].as_str() {
            Some("small") => 32.0,
            Some("large") => 84.0,
            _ => 50.0,
        }
    }

    fn graph(&mut self, keys: &[(&str, Color32)], top: Option<f32>) {
        let unit = match top {
            None => Unit::Rate,
            Some(_) if keys.iter().any(|(k, _)| *k == "hottest") => Unit::Degrees,
            Some(_) => Unit::Percent,
        };
        let n = self.n();
        let secs = self.cfg["history"].as_f64().unwrap_or(60.0).max(1.0);
        let series = keys.iter().map(|(k, c)| (self.env.history.series(k, secs, n), *c)).collect();
        let style = Style::from_key(self.cfg["style"].as_str().unwrap_or("area"));
        self.parts.push(Part::Graph {
            series,
            top,
            height: self.graph_height(),
            style,
            n,
            secs,
            unit,
            view: self.env.view,
        });
    }

    /// Rows go next to the ring when the widget shows one.
    fn side(&mut self, part: Part) {
        if self.on("ring") { self.ring_rows.push(part) } else { self.parts.push(part) }
    }

    fn with_ring(&mut self, value: Option<f64>, text: String, sub: &str) {
        if self.on("ring") {
            self.ring = Some((value, text, sub.to_owned()));
        }
    }

    /// Puts the ring (with its rows) first, as Python's `_ring_row` does.
    fn close_ring(&mut self) {
        if let Some((value, text, sub)) = self.ring.take() {
            let rows = std::mem::take(&mut self.ring_rows);
            self.parts.insert(0, Part::Ring { value, text, sub, rows });
        }
    }

    fn gpu(&self, d: &'a Sample) -> Option<&'a lum_perf::Gpu> {
        let src = self.cfg["source"].as_str().unwrap_or("main");
        d.gpus.iter().find(|g| g.id == src).or(d.gpus.first())
    }

    fn build(mut self) -> Card {
        if let Some(d) = self.env.sample {
            match self.cfg["type"].as_str().unwrap_or("cpu") {
                "memory" => self.memory(d),
                "gpu" => self.gpu_card(d),
                "vram" => self.vram(d),
                "apps" => self.apps(d),
                "disk" => self.disk(d),
                "network" => self.network(d),
                "temps" => self.temps(d),
                "battery" => self.battery(d),
                "system" => self.system(d),
                _ => self.cpu(d),
            }
        } else {
            self.parts.push(Part::Name("Reading…".into()));
        }
        Card { title: self.title, big: self.big, colour: self.colour, parts: self.parts }
    }

    fn cpu(&mut self, d: &Sample) {
        let c = &d.cpu;
        if self.on("usage") {
            self.big = format!("{:.0} %", c.usage);
        }
        self.with_ring(Some(c.usage), format!("{:.0}%", c.usage), "CPU");
        if self.on("name") {
            self.side(Part::Name(c.name.to_string()));
        }
        if self.on("freq") {
            self.side(row("Clock", c.freq.map_or("–".into(), |f| format!("{:.2} GHz", f / 1000.0))));
        }
        if self.on("temp") {
            let colour = Some(temp_colour(c.temp, self.env.tokens));
            self.side(Part::Row { label: "Temperature".into(), value: temp_text(c.temp), colour });
        }
        if self.on("load") {
            self.side(row("Load average", load_text(c.load_avg)));
        }
        self.close_ring();
        if self.on("graph") {
            self.graph(&[("cpu", self.colour)], Some(100.0));
        }
        if self.on("cores") {
            self.parts.push(Part::Cores(c.cores.clone()));
        }
    }

    fn memory(&mut self, d: &Sample) {
        let m = &d.mem;
        self.big = format!("{:.0} %", m.percent);
        self.with_ring(Some(m.percent), format!("{:.0}%", m.percent), "RAM");
        if self.on("usage") {
            self.side(row("In use", format!("{} / {}", bytes(m.used), bytes(m.total))));
        }
        if self.on("available") {
            self.side(row("Available", bytes(m.available)));
        }
        if self.on("cached") {
            self.side(row("Cache", bytes(m.cached)));
        }
        if self.on("swap") {
            let swap = if m.swap_total > 0 {
                format!("{} / {}", bytes(m.swap_used), bytes(m.swap_total))
            } else {
                "none".to_owned()
            };
            self.side(row("Swap", swap));
        }
        self.close_ring();
        if self.on("bar") {
            self.parts.push(Part::Meter { frac: m.percent / 100.0, colour: self.colour, height: 6.0 });
        }
        if self.on("graph") {
            self.graph(&[("mem", self.colour)], Some(100.0));
        }
    }

    fn gpu_card(&mut self, d: &'a Sample) {
        let Some(g) = self.gpu(d) else {
            self.parts.push(Part::Name(no_gpu().into()));
            return;
        };
        if self.cfg["title"].as_str().is_none_or(str::is_empty) {
            self.title = short_gpu(&g.name).to_uppercase();
        }
        if self.on("load") {
            self.big = pct(g.load);
        }
        self.with_ring(g.load, pct(g.load).replace(' ', ""), "GPU");
        if self.on("name") {
            let built_in = if g.integrated { "  ·  built-in" } else { "" };
            self.side(Part::Name(format!("{}{built_in}", g.name)));
        }
        if self.on("vram") {
            let text = match (g.vram_used, g.vram_total) {
                (used, Some(total)) if total > 0 => {
                    format!("{} / {}", human_bytes(used.map(|u| u as f64), 1), bytes(total))
                }
                (Some(used), _) if used > 0 => bytes(used),
                _ => "–".to_owned(),
            };
            self.side(row("VRAM", text));
        }
        if self.on("temp") {
            let colour = Some(temp_colour(g.temp, self.env.tokens));
            self.side(Part::Row { label: "Temperature".into(), value: temp_text(g.temp), colour });
        }
        if self.on("power") {
            let mut text = g.power.map_or("–".into(), |p| format!("{p:.0} W"));
            if let Some(limit) = g.power_limit.filter(|l| *l > 0.0) {
                text.push_str(&format!(" / {limit:.0} W"));
            }
            self.side(row("Power", text));
        }
        let mhz = |v: Option<f64>| v.filter(|v| *v > 0.0).map_or("–".into(), |v| format!("{v:.0} MHz"));
        if self.on("clock") {
            self.side(row("Core clock", mhz(g.clock)));
        }
        if self.on("mem_clock") {
            self.side(row("Memory clock", mhz(g.mem_clock)));
        }
        if self.on("fan") {
            self.side(row("Fan", pct(g.fan)));
        }
        if self.on("encoder") {
            self.side(row("Video engine", pct(g.encoder)));
        }
        self.close_ring();
        if self.on("vram_bar") {
            let frac = g.vram_percent().unwrap_or(0.0) / 100.0;
            self.parts.push(Part::Meter { frac, colour: self.colour, height: 6.0 });
        }
        if self.on("graph") {
            self.graph(&[(&format!("gpu:{}:load", g.id), self.colour)], Some(100.0));
        }
        if self.on("vram_graph") {
            self.graph(&[(&format!("gpu:{}:vram", g.id), self.colour)], Some(100.0));
        }
    }

    fn vram(&mut self, d: &'a Sample) {
        let Some(g) = self.gpu(d) else {
            self.parts.push(Part::Name(no_gpu().into()));
            return;
        };
        if self.cfg["title"].as_str().is_none_or(str::is_empty) {
            self.title = format!("VRAM · {}", short_gpu(&g.name)).to_uppercase();
        }
        let used = g.vram_used.unwrap_or(0);
        let total = g.vram_total.filter(|t| *t > 0);
        let percent = total.map(|t| 100.0 * used as f64 / t as f64);
        self.big = pct(percent);
        self.with_ring(percent, pct(percent).replace(' ', ""), "VRAM");
        if self.on("usage") {
            let text = match total {
                Some(t) => format!("{} / {}", bytes(used), bytes(t)),
                None => bytes(used),
            };
            self.side(row("In use", text));
        }
        self.side(row("Free", total.map_or("–".into(), |t| bytes(t.saturating_sub(used)))));
        self.close_ring();
        if self.on("bar") {
            let frac = total.map_or(0.0, |t| used as f64 / t as f64);
            self.parts.push(Part::Meter { frac, colour: self.colour, height: 8.0 });
        }
        if self.on("graph") {
            self.graph(&[(&format!("gpu:{}:vram", g.id), self.colour)], Some(100.0));
        }
        if self.on("apps") && d.procs.is_some() {
            self.parts.push(Part::Heading("Using the most".into()));
            let mut top: Vec<&App> = self.env.apps.iter().filter(|a| a.vram > 0).collect();
            top.sort_by_key(|a| std::cmp::Reverse(a.vram));
            let count = self.cfg["count"].as_i64().unwrap_or(5).clamp(1, 25) as usize;
            for a in top.into_iter().take(count) {
                let frac = total.map_or(0.0, |t| a.vram as f64 / t as f64);
                let app = Box::new(a.clone());
                self.parts.push(Part::App {
                    app,
                    vals: vec![bytes(a.vram)],
                    frac,
                    icon: true,
                    compact: true,
                });
            }
        }
    }

    fn apps(&mut self, d: &Sample) {
        if d.procs.is_none() {
            return;
        }
        let sort = self.cfg["sort"].as_str().unwrap_or("cpu");
        let cols: Vec<&str> =
            ["cpu", "mem", "gpu", "vram", "disk", "pid"].into_iter().filter(|k| self.on(k)).collect();
        let sort_label = SORTS.iter().find(|s| s.0 == sort).map_or("CPU", |s| s.1);
        let mut head = vec![format!("by {sort_label}")];
        head.extend(cols.iter().map(|c| match *c {
            "mem" => "RAM".to_owned(),
            "pid" => "PID".to_owned(),
            c => c.to_uppercase(),
        }));
        self.parts.push(Part::AppHead(head));
        let mut apps: Vec<&App> = self.env.apps.iter().collect();
        apps.sort_by(|a, b| b.value(sort).total_cmp(&a.value(sort)));
        self.big = format!("{} apps", apps.len());
        let total_mem = d.mem.total.max(1) as f64;
        let vram_top = d.gpus.iter().filter_map(|g| g.vram_total).max().unwrap_or(0) as f64;
        let count = self.cfg["count"].as_i64().unwrap_or(8).clamp(1, 25) as usize;
        let icon = self.on("icon");
        for a in apps.into_iter().take(count) {
            let vals = cols
                .iter()
                .map(|c| match *c {
                    "cpu" => format!("{:.1} %", a.cpu),
                    "mem" => bytes(a.mem),
                    "gpu" => format!("{:.0} %", a.gpu),
                    "vram" if a.vram > 0 => bytes(a.vram),
                    "disk" if a.disk > 0.0 => human_rate(Some(a.disk)),
                    "pid" => format!("{}{}", a.pids[0], if a.pids.len() > 1 { "+" } else { "" }),
                    _ => "–".to_owned(),
                })
                .collect();
            let frac = match sort {
                "cpu" => a.cpu / 100.0,
                "mem" => a.mem as f64 / total_mem,
                "gpu" => a.gpu / 100.0,
                "vram" if vram_top > 0.0 => a.vram as f64 / vram_top,
                _ => 0.0,
            };
            self.parts.push(Part::App { app: Box::new(a.clone()), vals, frac, icon, compact: false });
        }
    }

    fn disk(&mut self, d: &Sample) {
        let dk = &d.disk;
        self.big = human_rate(Some(dk.read + dk.write));
        if self.on("rates") {
            self.parts.push(row("Read", human_rate(Some(dk.read))));
            self.parts.push(row("Write", human_rate(Some(dk.write))));
        }
        if self.on("graph") {
            self.graph(&[("disk:read", self.colour), ("disk:write", graph::fit(RED, self.env.tokens))], None);
        }
        if self.on("drives") {
            for dr in dk.drives.iter() {
                let free = dr.total.saturating_sub(dr.used);
                let text = format!("{} free of {}", bytes(free), human_bytes(Some(dr.total as f64), 0));
                let colour = if dr.percent >= 90.0 { graph::fit(RED, self.env.tokens) } else { self.colour };
                self.parts.push(Part::Drive {
                    mount: dr.mount.clone(),
                    text,
                    frac: dr.percent / 100.0,
                    colour,
                });
            }
        }
    }

    fn network(&mut self, d: &Sample) {
        let n = &d.net;
        self.big = human_rate(Some(n.down));
        if self.on("rates") {
            self.parts.push(row("↓ Download", human_rate(Some(n.down))));
            self.parts.push(row("↑ Upload", human_rate(Some(n.up))));
        }
        if self.on("graph") {
            self.graph(
                &[("net:down", self.colour), ("net:up", graph::fit(graph::PINK, self.env.tokens))],
                None,
            );
        }
        if self.on("totals") {
            self.parts.push(row("Downloaded", bytes(n.recv)));
            self.parts.push(row("Uploaded", bytes(n.sent)));
        }
    }

    fn temp_row(&mut self, label: String, t: Option<f64>) {
        let colour = Some(temp_colour(t, self.env.tokens));
        self.parts.push(Part::Row { label, value: temp_text(t), colour });
    }

    fn temps(&mut self, d: &Sample) {
        let mut hot: Vec<f64> = Vec::new();
        if self.on("cpu") {
            self.temp_row("Processor".into(), d.cpu.temp);
            hot.extend(d.cpu.temp);
        }
        if self.on("gpu") {
            for g in &d.gpus {
                self.temp_row(short_gpu(&g.name), g.temp);
                hot.extend(g.temp);
            }
        }
        if self.on("other") {
            for s in d.sensors.iter() {
                if ["k10temp", "zenpower", "coretemp", "amdgpu", "nouveau", "i915", "xe"]
                    .contains(&s.group.as_str())
                {
                    continue;
                }
                let nice = sensor_name(&s.group);
                let text = if s.label == s.group || s.label.is_empty() || s.label == "Composite" {
                    nice.to_owned()
                } else {
                    format!("{nice} · {}", s.label)
                };
                self.temp_row(text, Some(s.temp));
            }
        }
        hot.extend(d.sensors.iter().map(|s| s.temp));
        if let Some(max) = hot.into_iter().reduce(f64::max) {
            self.big = format!("{max:.0} °C");
        }
        if self.on("graph") {
            self.graph(&[("hottest", self.colour)], Some(100.0));
        }
    }

    fn battery(&mut self, d: &Sample) {
        let Some(b) = d.battery else {
            if self.on("percent") {
                self.parts.push(row("State", "No battery"));
            }
            return;
        };
        self.big = format!("{:.0} %", b.percent);
        if self.on("percent") {
            self.parts.push(row("State", if b.plugged { "Charging" } else { "On battery" }));
        }
        if self.on("time") {
            self.parts.push(row("Time left", b.secs_left.filter(|s| *s > 0.0).map_or("–".into(), duration)));
        }
        if self.on("bar") {
            let colour = if b.percent < 20.0 { graph::fit(RED, self.env.tokens) } else { self.colour };
            self.parts.push(Part::Meter { frac: b.percent / 100.0, colour, height: 8.0 });
        }
    }

    fn system(&mut self, d: &Sample) {
        let s = &d.system;
        if self.on("uptime") {
            self.parts.push(row("Up for", s.uptime.map_or("–".into(), duration)));
        }
        if self.on("procs") {
            self.parts.push(row("Processes", s.procs.map_or("–".into(), |n| n.to_string())));
        }
        if self.on("threads") {
            self.parts.push(row("Threads", s.threads.map_or("–".into(), |n| n.to_string())));
        }
        if self.on("load") && !cfg!(windows) {
            self.parts.push(row("Load average", load_text(d.cpu.load_avg)));
        }
    }
}

fn load_text(load: Option<[f64; 3]>) -> String {
    load.map_or("–".to_owned(), |l| format!("{:.2}  {:.2}  {:.2}", l[0], l[1], l[2]))
}

/// What to call a sensor chip on the Temperatures widget.
fn sensor_name(chip: &str) -> &str {
    const NAMES: &[(&str, &str)] = &[
        ("nvme", "SSD"),
        ("spd5118", "RAM"),
        ("r8169", "Network"),
        ("iwlwifi", "Wi-Fi"),
        ("acpitz", "Board"),
        ("prom21_xhci", "USB controller"),
        ("mt7921", "Wi-Fi"),
        ("asus", "Board"),
        ("nct", "Board"),
    ];
    NAMES.iter().find(|(k, _)| chip.starts_with(k)).map_or(chip, |(_, v)| v)
}

fn draw_parts(
    ui: &mut Ui,
    mut at: egui::Pos2,
    width: f32,
    parts: &[Part],
    colour: Color32,
    tokens: &Tokens,
    icons: &mut Icons,
) {
    for part in parts {
        let rect = Rect::from_min_size(at, vec2(width, part.height()));
        draw_part(ui, rect, part, colour, tokens, icons);
        at.y += part.height() + GAP;
    }
}

fn kv(ui: &Ui, rect: Rect, label: &str, value: &str, colour: Option<Color32>, tokens: &Tokens) {
    let p = ui.painter();
    p.text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        label,
        tokens.font(12.0, Weight::Regular, false),
        tokens.p.text_secondary,
    );
    let colour = colour.unwrap_or(tokens.p.text_primary);
    p.text(
        rect.right_center(),
        egui::Align2::RIGHT_CENTER,
        value,
        tokens.font(12.0, Weight::Medium, true),
        colour,
    );
}

/// The room one value of an app takes, and the least its icon and name keep.
const COLUMN: f32 = 80.0;
const NAME_LEAST: f32 = 120.0;

fn columns_that_fit(columns: usize, width: f32) -> usize {
    let room = ((width - 8.0 - NAME_LEAST) / COLUMN).floor().max(0.0) as usize;
    // one value always stays: it is what the list is sorted by
    columns.min(room.max(1))
}

fn draw_part(ui: &mut Ui, rect: Rect, part: &Part, colour: Color32, tokens: &Tokens, icons: &mut Icons) {
    match part {
        Part::Name(text) => {
            let mut child =
                ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
            child.add(Text::new(text.clone()).px(11.0).tone(Tone::Muted).elide());
        }
        Part::Row { label, value, colour } => kv(ui, rect, label, value, *colour, tokens),
        Part::Graph { series, top, style, n, secs, unit, view, .. } => {
            let refs: Vec<(&[f32], Color32)> = series.iter().map(|(s, c)| (s.as_slice(), *c)).collect();
            let most = top.unwrap_or_else(|| graph::top_of(&refs, *n, RATE_LEAST));
            graph::graph(ui.painter(), rect, &refs, *n, Some(most), *style, view.grid, tokens);
            if top.is_none() {
                let font = tokens.font(9.0, Weight::Regular, true);
                let galley = ui.painter().layout_no_wrap(unit.text(most), font, tokens.p.text_secondary);
                let at = rect.right_top() + vec2(-galley.size().x - 3.0, 2.0);
                let behind = Rect::from_min_size(at, galley.size()).expand2(vec2(3.0, 1.0));
                ui.painter().rect_filled(behind, 3.0, alpha(tokens.p.bg_card, 0.8));
                ui.painter().galley(at, galley, tokens.p.text_secondary);
            }
            if view.hover {
                read_graph(ui, rect, &refs, *n, *secs, *unit, most, tokens);
            }
        }
        Part::Meter { frac, colour, .. } => graph::meter(ui.painter(), rect, *frac, *colour, tokens),
        Part::Cores(values) => graph::core_bars(ui.painter(), rect, values, colour, tokens),
        Part::Ring { value, text, sub, rows } => {
            let ring = Rect::from_min_size(rect.min, vec2(74.0, 74.0));
            let id = ui.scope_id().with(("ring", sub, ring.min.x as i32, ring.min.y as i32));
            let value = value.map(|v| f64::from(crate::anim::count_up(ui.ctx(), id, v as f32)));
            graph::ring(ui.painter(), ring, value, colour, text, sub, tokens);
            let inner: f32 = rows.iter().map(|r| r.height() + 4.0).sum::<f32>() - 4.0;
            let mut y = rect.top() + ((74.0 - inner) / 2.0).max(0.0);
            for r in rows {
                let at =
                    Rect::from_min_size(pos2(ring.right() + 10.0, y), vec2(rect.width() - 84.0, r.height()));
                draw_part(ui, at, r, colour, tokens, icons);
                y += r.height() + 4.0;
            }
        }
        Part::Heading(text) => {
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                text.to_uppercase(),
                tokens.font(10.5, Weight::SemiBold, true),
                tokens.p.text_muted,
            );
        }
        Part::AppHead(head) => {
            let p = ui.painter();
            let font = tokens.font(10.5, Weight::SemiBold, true);
            p.text(
                rect.left_center() + vec2(4.0, 0.0),
                egui::Align2::LEFT_CENTER,
                head[0].to_uppercase(),
                font.clone(),
                tokens.p.text_muted,
            );
            let shown = columns_that_fit(head.len() - 1, rect.width());
            let mut x = rect.right() - 4.0;
            for h in head[1..=shown].iter().rev() {
                p.text(
                    pos2(x, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    h,
                    font.clone(),
                    tokens.p.text_muted,
                );
                x -= COLUMN;
            }
        }
        Part::App { app, vals, frac, icon, compact } => {
            let p = ui.painter();
            if *frac > 0.0 {
                let bar = Rect::from_min_size(
                    rect.min + vec2(0.0, 1.0),
                    vec2(rect.width() * frac.clamp(0.0, 1.0) as f32, rect.height() - 2.0),
                );
                p.rect_filled(
                    bar,
                    crate::theme::Tokens::of(ui.ctx()).p.chip(5.0),
                    alpha(colour, 38.0 / 255.0),
                );
            }
            let mut x = rect.left() + 4.0;
            if *icon {
                let r = Rect::from_center_size(pos2(x + 9.0, rect.center().y), vec2(18.0, 18.0));
                let texture = icons.get(ui.ctx(), &app.meta, app.pid);
                draw_icon(ui.painter(), r, texture.as_ref(), app.name(), tokens);
                x += 26.0;
            }
            let count = if app.pids.len() > 1 { format!("  ({})", app.pids.len()) } else { String::new() };
            // the last ones go first when there is no room for all: the names are what tells the rows apart
            let vals = &vals[..columns_that_fit(vals.len(), rect.width())];
            let name_right = rect.right() - 4.0 - COLUMN * vals.len() as f32 - 4.0;
            let name_rect = Rect::from_min_max(pos2(x, rect.top()), pos2(name_right.max(x), rect.bottom()));
            let mut child = ui
                .new_child(UiBuilder::new().max_rect(name_rect).layout(Layout::left_to_right(Align::Center)));
            let px = if *compact { 11.5 } else { 12.0 };
            child
                .add(Text::new(format!("{}{count}", app.name())).px(px).elide())
                .on_hover_text(if app.meta.exe.is_empty() { app.name() } else { &app.meta.exe });
            let mut vx = rect.right() - 4.0;
            for v in vals.iter().rev() {
                ui.painter().text(
                    pos2(vx, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    v,
                    tokens.font(11.5, Weight::Medium, true),
                    tokens.p.text_primary,
                );
                vx -= COLUMN;
            }
        }
        Part::Drive { mount, text, frac, colour } => {
            let top = Rect::from_min_size(rect.min + vec2(0.0, 2.0), vec2(rect.width(), 16.0));
            let p = ui.painter();
            p.text(
                top.left_center(),
                egui::Align2::LEFT_CENTER,
                mount,
                tokens.font(11.5, Weight::Medium, false),
                tokens.p.text_primary,
            );
            p.text(
                top.right_center(),
                egui::Align2::RIGHT_CENTER,
                text,
                tokens.font(11.0, Weight::Regular, true),
                tokens.p.text_secondary,
            );
            let bar = Rect::from_min_size(pos2(rect.left(), top.bottom() + 5.0), vec2(rect.width(), 5.0));
            graph::meter(p, bar, *frac, *colour, tokens);
        }
    }
}

/// What a graph said where the mouse is: a line, a dot on every series and the values with how long ago that was.
#[allow(clippy::too_many_arguments)]
fn read_graph(
    ui: &Ui,
    rect: Rect,
    series: &[(&[f32], Color32)],
    n: usize,
    secs: f64,
    unit: Unit,
    top: f32,
    tokens: &Tokens,
) {
    let Some(mouse) = ui.input(|i| i.pointer.hover_pos()).filter(|_| ui.rect_contains_pointer(rect)) else {
        return;
    };
    let steps = (n.max(2) - 1) as f32;
    let back = ((rect.right() - mouse.x) / rect.width() * steps).round().clamp(0.0, steps);
    let x = rect.right() - back / steps * rect.width();
    let painter = ui.painter();
    painter.vline(x, rect.y_range(), egui::Stroke::new(1.0, tokens.p.text_muted));
    let mut words = Vec::new();
    for (values, colour) in series {
        let value = values.len().checked_sub(back as usize + 1).map(|i| values[i]).filter(|v| !v.is_nan());
        let Some(value) = value else { continue };
        let y = rect.bottom() - (value.max(0.0) / top).min(1.0) * rect.height();
        painter.circle_filled(pos2(x, y), 3.0, *colour);
        words.push(unit.text(value));
    }
    if words.is_empty() {
        return;
    }
    let ago = f64::from(back / steps) * secs;
    let when = match ago {
        ago if ago < 1.0 => "now".to_owned(),
        ago if ago < 60.0 => format!("{ago:.0} s ago"),
        ago => format!("{} ago", duration(ago)),
    };
    let text = format!("{}   {when}", words.join(" / "));
    let galley = painter.layout_no_wrap(text, tokens.font(10.0, Weight::Medium, true), tokens.p.text_primary);
    let size = galley.size() + vec2(12.0, 6.0);
    let left = if x + 8.0 + size.x > rect.right() { x - 8.0 - size.x } else { x + 8.0 };
    let label = Rect::from_min_size(pos2(left.max(rect.left()), rect.top() + 2.0), size);
    painter.rect_filled(label, tokens.p.chip(4.0), alpha(tokens.p.bg_base, 0.92));
    painter.rect_stroke(label, tokens.p.chip(4.0), tokens.p.line(), StrokeKind::Inside);
    painter.galley(label.min + vec2(6.0, 3.0), galley, tokens.p.text_primary);
}

/// The card frame, its header and its parts. Gives back what its buttons and menu asked for.
#[allow(clippy::too_many_arguments)]
fn draw_card(
    ui: &mut Ui,
    rect: Rect,
    index: usize,
    card: &Card,
    arranging: bool,
    drag: &mut Option<usize>,
    tokens: &Tokens,
    icons: &mut Icons,
) -> Option<Act> {
    let id = ui.scope_id().with(("perf-card", index));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, &card.title));
    ui.painter().rect_filled(rect, tokens.r(), tokens.p.bg_card);
    ui.painter().rect_stroke(rect, tokens.r(), tokens.p.line(), StrokeKind::Inside);
    let inner = Rect::from_min_max(rect.min + vec2(14.0, 10.0), rect.max - vec2(10.0, 12.0));
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), HEADER));
    let mut act = None;
    let grip = ui.interact(head, id.with("grip"), Sense::click_and_drag());
    if grip.drag_started() {
        *drag = Some(index);
    }
    if grip.hovered() || *drag == Some(index) {
        let held = *drag == Some(index);
        ui.ctx().set_cursor_icon(if held { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
    let dot = pos2(head.left() + 4.0, head.center().y);
    ui.painter().circle_filled(dot, 4.0, card.colour);
    let mut right =
        ui.new_child(UiBuilder::new().max_rect(head).layout(Layout::right_to_left(Align::Center)));
    right.spacing_mut().item_spacing.x = 6.0;
    let more = right.add(IconButton::new("⋯").size(24.0).font_px(13.0).ghost().tooltip("Edit this widget"));
    egui::Popup::menu(&more).show(|ui| act = card_menu(ui, index));
    if arranging {
        for (glyph, tip, a) in [
            ("✕", "Remove", Act::Remove(index)),
            ("▶", "Move later", Act::Move(index, 1)),
            ("◀", "Move earlier", Act::Move(index, -1)),
        ] {
            if right.add(IconButton::new(glyph).size(22.0).font_px(10.0).ghost().tooltip(tip)).clicked() {
                act = Some(a);
            }
        }
    }
    if !card.big.is_empty() {
        right.add(Text::new(card.big.clone()).px(15.0).semibold().mono());
    }
    // the title fills what the right-hand side leaves, cut short with … when it does not fit
    let used = right.min_rect();
    let title_rect =
        Rect::from_min_max(pos2(dot.x + 10.0, head.top()), pos2(used.left() - 6.0, head.bottom()));
    if title_rect.width() > 8.0 {
        let mut left =
            ui.new_child(UiBuilder::new().max_rect(title_rect).layout(Layout::left_to_right(Align::Center)));
        left.add(
            Text::new(card.title.clone()).px(10.5).semibold().mono().spacing(0.12).tone(Tone::Muted).elide(),
        );
    }
    draw_parts(
        ui,
        pos2(inner.left(), head.bottom() + 6.0),
        inner.width(),
        &card.parts,
        card.colour,
        tokens,
        icons,
    );
    if response.double_clicked() || grip.double_clicked() {
        act = Some(Act::Edit(index));
    }
    response.union(grip).context_menu(|ui| {
        if let Some(a) = card_menu(ui, index) {
            act = Some(a);
        }
    });
    act
}

fn card_menu(ui: &mut Ui, index: usize) -> Option<Act> {
    let mut act = None;
    let mut entry = |ui: &mut Ui, text: &str, a: Act| {
        if menu::item(ui, text).clicked() {
            act = Some(a);
        }
    };
    entry(ui, "Edit…", Act::Edit(index));
    menu::separator(ui);
    entry(ui, "Move earlier", Act::Move(index, -1));
    entry(ui, "Move later", Act::Move(index, 1));
    entry(ui, "Wider", Act::Resize(index, 1));
    entry(ui, "Narrower", Act::Resize(index, -1));
    entry(ui, "Duplicate", Act::Duplicate(index));
    menu::separator(ui);
    if menu::danger(ui, "Remove").clicked() {
        act = Some(Act::Remove(index));
    }
    act
}

fn add_menu(ui: &mut Ui, gpus: &[lum_perf::Gpu]) -> Option<Act> {
    let mut act = None;
    for (kind, title, _, _) in data::TYPES {
        let gpu_kind = matches!(*kind, "gpu" | "vram");
        if gpu_kind && gpus.len() > 1 {
            crate::widgets::menu::submenu(ui, title, |ui| {
                if menu::item(ui, "The main graphics card").clicked() {
                    act = Some(Act::Add(kind, "main".into()));
                }
                for g in gpus {
                    let built_in = if g.integrated { "  (built-in)" } else { "" };
                    if menu::item(ui, &format!("{}{built_in}", short_gpu(&g.name))).clicked() {
                        act = Some(Act::Add(kind, g.id.clone()));
                    }
                }
            });
        } else if menu::item(ui, title).clicked() {
            act = Some(Act::Add(kind, if gpu_kind { "main".into() } else { String::new() }));
        }
    }
    act
}

/// Where a card goes: its first column, how many it takes, and from where to where.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    column: usize,
    span: usize,
    top: f32,
    height: f32,
}

/// The cards row by row, as QGridLayout did, or each as far up as it can go. Gives back the height of it all too.
fn place_cards(spans: &[usize], heights: &[f32], cols: usize, gap: f32, fill: Fill) -> (Vec<Place>, f32) {
    let mut places: Vec<Place> = Vec::new();
    if fill == Fill::Pack {
        let mut tops = vec![0.0f32; cols];
        for (span, height) in spans.iter().zip(heights) {
            let top_at = |c: usize| tops[c..c + span].iter().copied().fold(0.0, f32::max);
            let column = (0..=cols - span).min_by(|a, b| top_at(*a).total_cmp(&top_at(*b))).unwrap_or(0);
            let top = top_at(column);
            places.push(Place { column, span: *span, top, height: *height });
            tops[column..column + span].fill(top + height + gap);
        }
        return (places, tops.into_iter().fold(0.0, f32::max) - gap);
    }
    let (mut top, mut column, mut from) = (0.0, 0, 0);
    let mut end_row = |places: &mut Vec<Place>, from: usize| {
        let tallest = heights[from..places.len()].iter().copied().fold(0.0, f32::max);
        for place in &mut places[from..] {
            place.top = top;
            if fill == Fill::Stretch {
                place.height = tallest;
            }
        }
        top += tallest + gap;
    };
    for (span, height) in spans.iter().zip(heights) {
        if column + span > cols {
            end_row(&mut places, from);
            (from, column) = (places.len(), 0);
        }
        places.push(Place { column, span: *span, top: 0.0, height: *height });
        column += span;
    }
    if from < places.len() {
        end_row(&mut places, from);
    }
    (places, (top - gap).max(0.0))
}

/// The right edge of a card, dragged to make it a column wider or narrower.
fn width_grip(ui: &mut Ui, rect: Rect, index: usize, column: f32) -> Option<i64> {
    let strip = Rect::from_min_max(pos2(rect.right() - 6.0, rect.top()), rect.max);
    let id = ui.scope_id().with(("perf-card-width", index));
    let response = ui.interact(strip, id, Sense::drag());
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    let mouse = response.interact_pointer_pos().filter(|_| response.dragged())?;
    let past = mouse.x - rect.right();
    if past > column * 0.5 {
        Some(1)
    } else if past < -column * 0.5 && rect.width() > column {
        Some(-1)
    } else {
        None
    }
}

/// Draws the page into `rect`. Gives back what changed.
pub fn page(
    ui: &mut Ui,
    rect: Rect,
    data: &Value,
    env: &Env<'_>,
    state: &mut State,
    icons: &mut Icons,
) -> Vec<Act> {
    let tokens = env.tokens;
    let mut acts = Vec::new();
    let inner = Rect::from_min_max(rect.min + vec2(24.0, 16.0), rect.max - vec2(24.0, 0.0));
    let bar_rect = Rect::from_min_size(inner.min, vec2(inner.width(), 32.0));
    let mut bar =
        ui.new_child(UiBuilder::new().max_rect(bar_rect).layout(Layout::left_to_right(Align::Center)));
    bar.spacing_mut().item_spacing.x = 6.0;
    bar.add(crate::widgets::page_title("Overview"));
    let now =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    if let Some(age) = stopped_for(env, now) {
        bar.add(Text::new(format!("Readings stopped {age:.0} s ago")).px(11.0).tone(Tone::Danger));
        bar.ctx().request_repaint_after_secs(1.0);
    } else if env.sample.is_some() {
        // nothing draws this page again when no reading comes
        bar.ctx().request_repaint_after_secs((env.interval * 3.0).max(4.0) as f32 + 0.5);
    }
    bar.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let layout = ui.add(Button::new("Layout").menu());
        egui::Popup::menu(&layout).show(|ui| {
            let cols = data::columns(data);
            for n in 1..=4usize {
                let mut on = n == cols;
                let label = if n > 1 { format!("{n} columns") } else { "1 column".to_owned() };
                if menu::check_item(ui, &label, &mut on).clicked() {
                    acts.push(Act::Columns(n));
                    ui.close();
                }
            }
            menu::separator(ui);
            for (name, columns, widgets) in data::layouts() {
                if menu::item(ui, name).clicked() {
                    acts.push(Act::Layout(columns as usize, widgets));
                }
            }
            let kept = data["layouts"].as_object();
            if let Some(kept) = kept.filter(|k| !k.is_empty()) {
                menu::separator(ui);
                menu::heading(ui, "YOURS");
                for (name, layout) in kept {
                    if menu::item(ui, name).clicked() {
                        let columns = layout["columns"].as_u64().unwrap_or(3) as usize;
                        acts.push(Act::Layout(columns, layout["widgets"].clone()));
                    }
                }
                menu::submenu(ui, "Forget one", |ui| {
                    for name in kept.keys() {
                        if menu::danger(ui, name).clicked() {
                            acts.push(Act::ForgetLayout(name.clone()));
                        }
                    }
                });
            }
            menu::separator(ui);
            if menu::item(ui, "Keep this layout as…").clicked() {
                let id = egui::Id::unique("perf-keep-layout");
                let ask = crate::dialog::AskDialog::ask_text(id, "Keep this layout", "Name:", "My layout");
                state.ask = Some(ask);
            }
            if menu::item(ui, "Back to the standard widgets").clicked() {
                acts.push(Act::Reset);
            }
        });
        let arrange = ui
            .add(Button::new("Arrange").checked(state.arranging))
            .on_hover_text("Show ◀ ▶ ✕ on every widget to move and remove them");
        if arrange.clicked() {
            state.arranging = !state.arranging;
        }
        let add = ui.add(Button::primary("+ Add widget"));
        let gpus = env.sample.map_or(&[][..], |s| s.gpus.as_slice());
        egui::Popup::menu(&add).show(|ui| {
            if let Some(a) = add_menu(ui, gpus) {
                acts.push(a);
            }
        });
    });
    let body = Rect::from_min_max(pos2(inner.left(), bar_rect.bottom() + 8.0), rect.max);
    let widgets: Vec<&Value> = data["widgets"].as_array().into_iter().flatten().collect();
    let mut cards: Vec<Card> = widgets.iter().map(|cfg| Builder::new(cfg, env).build()).collect();
    if let Some(ask) = &mut state.ask {
        match ask.show(ui.ctx()) {
            crate::dialog::Outcome::Open => {}
            crate::dialog::Outcome::Cancelled => state.ask = None,
            crate::dialog::Outcome::Accepted(_) => {
                let name = ask.text().trim().to_owned();
                state.ask = None;
                if !name.is_empty() {
                    acts.push(Act::KeepLayout(name));
                }
            }
        }
    }
    let cols = data::columns(data);
    let gap = 10.0;
    let width = inner.width();
    let col_w = (width - gap * (cols - 1) as f32) / cols as f32;
    let spans: Vec<usize> =
        widgets.iter().map(|w| (w["span"].as_i64().unwrap_or(1).max(1) as usize).min(cols)).collect();
    let heights: Vec<f32> = cards.iter().map(Card::height).collect();
    let (places, total) = place_cards(&spans, &heights, cols, gap, env.view.fill);
    for (card, place) in cards.iter_mut().zip(&places) {
        card.stretch(place.height);
    }
    let mut scroll_ui = ui.new_child(UiBuilder::new().max_rect(body));
    egui::ScrollArea::vertical().id_salt("perf-overview").auto_shrink([false, false]).show(
        &mut scroll_ui,
        |ui| {
            let (area, _) = ui.allocate_exact_size(vec2(width, total + 16.0), Sense::hover());
            let rects: Vec<Rect> = places
                .iter()
                .map(|place| {
                    let x = area.left() + place.column as f32 * (col_w + gap);
                    let w = col_w * place.span as f32 + gap * (place.span - 1) as f32;
                    Rect::from_min_size(pos2(x, area.top() + place.top), vec2(w, place.height))
                })
                .collect();
            for (i, (card, rect)) in cards.iter().zip(&rects).enumerate() {
                if ui.is_rect_visible(*rect)
                    && let Some(a) =
                        draw_card(ui, *rect, i, card, state.arranging, &mut state.drag, tokens, icons)
                {
                    acts.push(a);
                }
                if state.arranging
                    && let Some(by) = width_grip(ui, *rect, i, col_w + gap)
                {
                    acts.push(Act::Resize(i, by));
                }
            }
            let Some(from) = state.drag else { return };
            let mouse = ui.input(|i| i.pointer.latest_pos());
            let to = mouse.and_then(|m| rects.iter().position(|r| r.expand(gap / 2.0).contains(m)));
            let accent = tokens.p.primary;
            if let Some(rect) = rects.get(from) {
                ui.painter().rect_filled(*rect, tokens.r(), alpha(tokens.p.bg_base, 0.5));
            }
            if let Some(to) = to.filter(|to| *to != from) {
                let line = egui::Stroke::new(2.0, accent);
                ui.painter().rect_stroke(rects[to], tokens.r(), line, StrokeKind::Inside);
            }
            if !ui.input(|i| i.pointer.any_down()) {
                state.drag = None;
                if let Some(to) = to.filter(|to| *to != from) {
                    acts.push(Act::Put(from, to));
                }
            }
        },
    );
    if let Some(editor) = state.editor.as_mut() {
        let gpus = env.sample.map_or(&[][..], |s| s.gpus.as_slice());
        match editor.show(ui, rect, gpus, tokens) {
            Some(Some(a)) => {
                acts.push(a);
                state.editor = None;
            }
            Some(None) => state.editor = None,
            None => {}
        }
    }
    for a in &acts {
        if let Act::Edit(i) = a
            && let Some(cfg) = widgets.get(*i)
        {
            state.editor = Some(Editor::new(*i, cfg, env.sample.map_or(&[][..], |s| s.gpus.as_slice())));
        }
    }
    acts
}

/// Everything about one widget: its title, what it shows, which GPU or how many apps, graph, colour, width.
#[derive(Debug, Clone)]
pub struct Editor {
    index: usize,
    cfg: Value,
    title: String,
    sources: Vec<(String, String)>,
    source: usize,
    sort: usize,
    count: f64,
    checks: Vec<bool>,
    style: usize,
    history: usize,
    height: usize,
    span: usize,
    colour: usize,
}

fn position<T: PartialEq>(list: impl IntoIterator<Item = T>, want: T) -> usize {
    list.into_iter().position(|v| v == want).unwrap_or(0)
}

impl Editor {
    pub fn new(index: usize, cfg: &Value, gpus: &[lum_perf::Gpu]) -> Editor {
        let kind = cfg["type"].as_str().unwrap_or("cpu");
        let els = data::elements(cfg);
        let mut sources = vec![("main".to_owned(), "The main graphics card".to_owned())];
        for g in gpus {
            let built_in = if g.integrated { "  (built-in)" } else { "" };
            sources.push((g.id.clone(), format!("{}{built_in}", g.name)));
        }
        let source = position(sources.iter().map(|s| s.0.as_str()), cfg["source"].as_str().unwrap_or("main"));
        Editor {
            index,
            title: cfg["title"].as_str().unwrap_or("").to_owned(),
            source,
            sources,
            sort: position(SORTS.iter().map(|s| s.0), cfg["sort"].as_str().unwrap_or("cpu")),
            count: cfg["count"].as_f64().unwrap_or(if kind == "apps" { 8.0 } else { 5.0 }),
            checks: data::type_of(kind).3.iter().map(|e| els.iter().any(|x| x == e.0)).collect(),
            style: position(STYLES.iter().map(|s| s.0), cfg["style"].as_str().unwrap_or("area")),
            history: position(HISTORIES.iter().map(|h| h.0), cfg["history"].as_i64().unwrap_or(60)),
            height: position(HEIGHTS.iter().map(|h| h.0), cfg["height"].as_str().unwrap_or("medium")),
            span: (cfg["span"].as_i64().unwrap_or(1).clamp(1, 4) - 1) as usize,
            colour: position(COLOURS.iter().map(|c| c.0), cfg["colour"].as_str().unwrap_or("")),
            cfg: cfg.clone(),
        }
    }

    fn kind(&self) -> &str {
        self.cfg["type"].as_str().unwrap_or("cpu")
    }

    /// The widget as the editor has it now.
    pub fn result(&self) -> Value {
        let mut c = self.cfg.clone();
        let Some(obj) = c.as_object_mut() else { return c };
        let title = self.title.trim();
        if title.is_empty() {
            obj.remove("title");
        } else {
            obj.insert("title".into(), json!(title));
        }
        let kind = self.kind().to_owned();
        let els: Vec<&str> = data::type_of(&kind)
            .3
            .iter()
            .zip(&self.checks)
            .filter(|(_, on)| **on)
            .map(|(e, _)| e.0)
            .collect();
        obj.insert("elements".into(), json!(els));
        if matches!(kind.as_str(), "gpu" | "vram") {
            obj.insert("source".into(), json!(self.sources[self.source].0));
        }
        if kind == "apps" {
            obj.insert("sort".into(), json!(SORTS[self.sort].0));
        }
        if matches!(kind.as_str(), "apps" | "vram") {
            obj.insert("count".into(), json!(self.count.round() as i64));
        }
        obj.insert("style".into(), json!(STYLES[self.style].0));
        obj.insert("history".into(), json!(HISTORIES[self.history].0));
        obj.insert("height".into(), json!(HEIGHTS[self.height].0));
        obj.insert("span".into(), json!(self.span + 1));
        obj.insert("colour".into(), json!(COLOURS[self.colour].0));
        c
    }

    /// `Some(Some(save))` when saved, `Some(None)` when cancelled, `None` while open.
    fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        _gpus: &[lum_perf::Gpu],
        tokens: &Tokens,
    ) -> Option<Option<Act>> {
        let kind = self.kind().to_owned();
        let (_, title, _, elements) = data::type_of(&kind);
        crate::widgets::dim::scrim(ui.painter(), rect, tokens, 0.55);
        let blocker = ui.interact(rect, ui.scope_id().with("perf-editor-scrim"), Sense::click());
        let width = 480.0f32.min(rect.width() - 32.0);
        let card = Rect::from_center_size(rect.center(), vec2(width, (rect.height() - 40.0).min(520.0)));
        ui.painter().rect_filled(card, tokens.r(), tokens.p.bg_base);
        ui.painter().rect_stroke(card, tokens.r(), tokens.p.line(), StrokeKind::Inside);
        let mut out = None;
        let mut body =
            ui.new_child(UiBuilder::new().max_rect(card.shrink(18.0)).layout(Layout::top_down(Align::Min)));
        body.spacing_mut().item_spacing.y = 6.0;
        body.add(Text::new(format!("Edit {title}")).px(15.0).semibold());
        body.add(Text::new("Title").px(12.0).medium());
        body.add(TextInput::new(&mut self.title).hint(title).width(width - 36.0));
        if matches!(kind.as_str(), "gpu" | "vram") {
            body.add(Text::new("Graphics card").px(12.0).medium());
            let names: Vec<&str> = self.sources.iter().map(|s| s.1.as_str()).collect();
            body.add(
                Combo::new(body.scope_id().with("perf-ed-source"), &mut self.source, &names)
                    .width(width - 36.0),
            );
        }
        if matches!(kind.as_str(), "apps" | "vram") {
            body.horizontal(|ui| {
                if kind == "apps" {
                    ui.add(Text::new("Sort by").px(12.0));
                    let sorts: Vec<&str> = SORTS.iter().map(|s| s.1).collect();
                    ui.add(
                        Combo::new(ui.scope_id().with("perf-ed-sort"), &mut self.sort, &sorts).width(120.0),
                    );
                }
                ui.add(Text::new("How many").px(12.0));
                ui.add(SpinBox::new(&mut self.count, 1.0..=25.0).width(70.0));
            });
        }
        body.add(Text::new("Shows").px(12.0).medium());
        egui::Grid::new("perf-ed-shows").num_columns(2).spacing(vec2(16.0, 4.0)).show(&mut body, |ui| {
            for (i, (el, on)) in elements.iter().zip(self.checks.iter_mut()).enumerate() {
                ui.add(Checkbox::new(on, el.1));
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        let pick = |ui: &mut Ui, label: &str, id: &str, at: &mut usize, options: Vec<String>| {
            ui.add(Text::new(label).px(12.0));
            ui.add(Combo::new(ui.scope_id().with(id), at, &options).width(140.0));
        };
        egui::Grid::new("perf-ed-form").num_columns(4).spacing(vec2(10.0, 8.0)).show(&mut body, |ui| {
            pick(
                ui,
                "Graph",
                "perf-ed-style",
                &mut self.style,
                STYLES.iter().map(|s| s.1.to_owned()).collect(),
            );
            pick(
                ui,
                "History",
                "perf-ed-history",
                &mut self.history,
                HISTORIES.iter().map(|h| h.1.to_owned()).collect(),
            );
            ui.end_row();
            pick(
                ui,
                "Graph size",
                "perf-ed-height",
                &mut self.height,
                HEIGHTS.iter().map(|h| h.1.to_owned()).collect(),
            );
            pick(
                ui,
                "Width",
                "perf-ed-span",
                &mut self.span,
                (1..=4).map(|n| if n > 1 { format!("{n} columns") } else { "1 column".into() }).collect(),
            );
            ui.end_row();
            let colours = COLOURS
                .iter()
                .map(|(v, t)| if v.is_empty() { format!("{t} (standard)") } else { (*t).to_owned() })
                .collect();
            pick(ui, "Colour", "perf-ed-colour", &mut self.colour, colours);
            ui.end_row();
        });
        body.add_space(6.0);
        body.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if ui.add(Button::primary("Save")).clicked() {
                out = Some(Some(Act::Save(self.index, self.result())));
            }
            if ui.add(Button::new("Cancel")).clicked() {
                out = Some(None);
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            out = Some(None);
        } else if crate::dialog::enter_saves(ui.ctx()) {
            out = Some(Some(Act::Save(self.index, self.result())));
        }
        let _ = blocker;
        out
    }
}

/// Applies a page change to `performance.json`'s data. Gives back whether anything changed.
pub fn apply(data: &mut Value, act: &Act) -> bool {
    let cols = data::columns(data) as i64;
    let new_id = data::new_widget_id(data);
    match act {
        Act::Layout(columns, widgets) => {
            data["columns"] = json!(columns);
            data["widgets"] = data::numbered(widgets.clone());
            return true;
        }
        Act::KeepLayout(name) => {
            if !data["layouts"].is_object() {
                data["layouts"] = json!({});
            }
            data["layouts"][name] = json!({"columns": cols, "widgets": data["widgets"]});
            return true;
        }
        Act::ForgetLayout(name) => {
            return data["layouts"].as_object_mut().is_some_and(|l| l.remove(name).is_some());
        }
        _ => {}
    }
    let Some(list) = data["widgets"].as_array_mut() else { return false };
    let len = list.len();
    match act {
        Act::Move(i, by) if *i < len => {
            let j = (*i as i64 + by).clamp(0, len as i64 - 1) as usize;
            let w = list.remove(*i);
            list.insert(j, w);
        }
        Act::Put(from, to) if *from < len && *to < len => {
            let w = list.remove(*from);
            list.insert(*to, w);
        }
        Act::Remove(i) if *i < len => {
            list.remove(*i);
        }
        Act::Resize(i, by) if *i < len => {
            let span = list[*i]["span"].as_i64().unwrap_or(1);
            list[*i]["span"] = json!((span + by).clamp(1, cols));
        }
        Act::Duplicate(i) if *i < len => {
            let mut copy = list[*i].clone();
            copy["id"] = json!(new_id);
            list.insert(i + 1, copy);
        }
        Act::Save(i, cfg) if *i < len => list[*i] = cfg.clone(),
        Act::Add(kind, source) => {
            let mut cfg = json!({"id": new_id, "type": kind, "span": if *kind == "apps" { 2 } else { 1 }});
            if !source.is_empty() {
                cfg["source"] = json!(source);
            }
            if *kind == "apps" {
                cfg["sort"] = json!("cpu");
                cfg["count"] = json!(8);
            }
            list.push(cfg);
        }
        Act::Columns(n) => data["columns"] = json!(n),
        Act::Reset => {
            data["widgets"] = data::numbered(data::default_widgets());
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keep_their_room() {
        assert_eq!(columns_that_fit(4, 180.0), 1);
        assert_eq!(columns_that_fit(4, 300.0), 2);
        assert_eq!(columns_that_fit(4, 600.0), 4);
        assert_eq!(columns_that_fit(0, 600.0), 0);
    }

    #[test]
    fn cards_of_a_row_are_as_tall_as_the_tallest_or_packed() {
        let (spans, heights) = ([1, 1, 2, 1], [100.0, 60.0, 50.0, 30.0]);
        let (rows, total) = place_cards(&spans, &heights, 3, 10.0, Fill::Stretch);
        assert_eq!(
            rows.iter().map(|p| (p.column, p.top, p.height)).collect::<Vec<_>>(),
            [(0, 0.0, 100.0), (1, 0.0, 100.0), (0, 110.0, 50.0), (2, 110.0, 50.0)]
        );
        assert_eq!(total, 160.0);
        let (packed, total) = place_cards(&spans, &heights, 3, 10.0, Fill::Pack);
        assert_eq!((packed[2].column, packed[2].top), (1, 70.0), "under the shorter one");
        assert_eq!(total, 140.0);
        let (as_is, _) = place_cards(&spans, &heights, 3, 10.0, Fill::AsIs);
        assert_eq!(as_is[1].height, 60.0);
    }

    #[test]
    fn layouts_are_kept_and_put_back() {
        let mut d = data::defaults();
        assert!(apply(&mut d, &Act::KeepLayout("Mine".into())));
        let (_, columns, widgets) = data::layouts()[0].clone();
        assert!(apply(&mut d, &Act::Layout(columns as usize, widgets)));
        assert_eq!(
            (d["widgets"][0]["type"].as_str(), d["widgets"][0]["id"].as_str()),
            (Some("gpu"), Some("w0"))
        );
        assert!(apply(&mut d, &Act::Put(0, 2)));
        assert_eq!(d["widgets"][2]["type"], "gpu");
        let mine = d["layouts"]["Mine"].clone();
        assert!(apply(&mut d, &Act::Layout(3, mine["widgets"].clone())));
        assert_eq!(d["widgets"].as_array().map(Vec::len), Some(8));
        assert!(apply(&mut d, &Act::ForgetLayout("Mine".into())) && d["layouts"] == json!({}));
    }

    #[test]
    fn a_missing_graphics_card_says_why() {
        assert_eq!(why_no_gpu(true, false, false), "No GPU found");
        assert!(why_no_gpu(true, true, false).contains("stopped answering"));
        assert!(why_no_gpu(true, false, true).contains("Options"));
        assert!(why_no_gpu(false, true, true).contains("Settings"));
    }

    #[test]
    fn changing_the_widgets() {
        let mut d = data::defaults();
        assert!(wants_processes(&d), "the standard widgets have Top apps");
        assert!(apply(&mut d, &Act::Move(0, 1)));
        assert_eq!(d["widgets"][1]["type"], "cpu");
        assert!(apply(&mut d, &Act::Resize(1, 5)));
        assert_eq!(d["widgets"][1]["span"], 3, "no wider than the columns");
        assert!(apply(&mut d, &Act::Duplicate(1)));
        assert_eq!(d["widgets"][2]["type"], "cpu");
        assert_eq!(d["widgets"][2]["span"], 3);
        assert!(apply(&mut d, &Act::Add("battery", String::new())));
        assert_eq!(d["widgets"].as_array().map(Vec::len), Some(10));
        assert!(apply(&mut d, &Act::Remove(0)));
        assert!(apply(&mut d, &Act::Columns(2)));
        assert_eq!(d["columns"], 2);
        assert!(!apply(&mut d, &Act::Remove(99)));
        assert!(apply(&mut d, &Act::Reset));
        assert_eq!(d["widgets"][0], json!({"type": "cpu", "span": 1, "id": "w0"}));
        d["widgets"] = json!([{"type": "cpu", "id": "w0"}]);
        assert!(!wants_processes(&d));
    }

    #[test]
    fn the_editor_writes_what_python_writes() {
        let cfg = json!({"id": "w3", "type": "vram", "source": "main", "span": 1, "extra": 5});
        let mut e = Editor::new(0, &cfg, &[]);
        e.title = "  My VRAM ".into();
        e.checks = vec![true, false, false, false, true];
        e.count = 7.0;
        e.span = 1;
        e.colour = 2;
        let out = e.result();
        assert_eq!(out["title"], "My VRAM");
        assert_eq!(out["elements"], json!(["usage", "apps"]));
        assert_eq!(out["count"], 7);
        assert_eq!(out["span"], 2);
        assert_eq!(out["colour"], "#E0894E");
        assert_eq!(out["history"], 60);
        assert_eq!(out["extra"], 5, "unknown keys stay");
        assert!(out.get("sort").is_none(), "only Top apps sorts");
    }
}
