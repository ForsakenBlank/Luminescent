//! `performance.json` as `modules/performance.py` keeps it: a dict merged over the defaults, so unknown keys
//! survive, and the widget table from `ui/performance_ui.py`.

use std::collections::{HashMap, VecDeque};
use std::path::Path;

use egui::Color32;
use lum_perf::Sample;
use serde_json::{Value, json};

use crate::system::graph;

/// Samples kept per number (15 minutes at one a second).
pub const HISTORY: usize = 900;

/// A widget's elements: (key, label, on by default).
pub type Elements = &'static [(&'static str, &'static str, bool)];

/// The widget types: key, title, colour (`None`: the accent) and what each can show.
pub const TYPES: &[(&str, &str, Option<Color32>, Elements)] = &[
    (
        "cpu",
        "Processor",
        None,
        &[
            ("usage", "Usage %", true),
            ("graph", "Graph", true),
            ("ring", "Ring gauge", false),
            ("cores", "Every core", true),
            ("freq", "Clock speed", true),
            ("temp", "Temperature", true),
            ("load", "Load average", false),
            ("name", "Processor name", false),
        ],
    ),
    (
        "memory",
        "Memory",
        Some(graph::GREEN),
        &[
            ("usage", "Used / total", true),
            ("bar", "Bar", true),
            ("graph", "Graph", true),
            ("ring", "Ring gauge", false),
            ("available", "Available", false),
            ("cached", "Cache", false),
            ("swap", "Swap", true),
        ],
    ),
    (
        "gpu",
        "GPU",
        Some(graph::ORANGE),
        &[
            ("load", "Load %", true),
            ("graph", "Load graph", true),
            ("ring", "Ring gauge", false),
            ("vram", "VRAM used / total", true),
            ("vram_bar", "VRAM bar", true),
            ("vram_graph", "VRAM graph", false),
            ("temp", "Temperature", true),
            ("power", "Power draw", true),
            ("clock", "Core clock", true),
            ("mem_clock", "Memory clock", false),
            ("fan", "Fan", true),
            ("encoder", "Video engine", false),
            ("name", "Card name", true),
        ],
    ),
    (
        "vram",
        "VRAM",
        Some(graph::PINK),
        &[
            ("usage", "Used / total", true),
            ("bar", "Bar", true),
            ("graph", "Graph", true),
            ("ring", "Ring gauge", false),
            ("apps", "Apps using the most", true),
        ],
    ),
    (
        "apps",
        "Top apps",
        None,
        &[
            ("icon", "Icons", true),
            ("cpu", "CPU", true),
            ("mem", "Memory", true),
            ("gpu", "GPU", true),
            ("vram", "VRAM", true),
            ("disk", "Disk", false),
            ("pid", "PID", false),
        ],
    ),
    (
        "disk",
        "Disks",
        Some(graph::YELLOW),
        &[("rates", "Read / write", true), ("graph", "Graph", true), ("drives", "Space on each drive", true)],
    ),
    (
        "network",
        "Network",
        Some(graph::BLUE),
        &[
            ("rates", "Download / upload", true),
            ("graph", "Graph", true),
            ("totals", "Since Luminescent started", true),
        ],
    ),
    (
        "temps",
        "Temperatures",
        Some(graph::RED),
        &[
            ("cpu", "Processor", true),
            ("gpu", "GPUs", true),
            ("other", "Every other sensor", true),
            ("graph", "Graph of the hottest", false),
        ],
    ),
    (
        "battery",
        "Battery",
        Some(graph::GREEN),
        &[("percent", "Charge", true), ("bar", "Bar", true), ("time", "Time left", true)],
    ),
    (
        "system",
        "System",
        Some(graph::PURPLE),
        &[
            ("uptime", "Up for", true),
            ("procs", "Processes", true),
            ("threads", "Threads", true),
            ("load", "Load average", true),
        ],
    ),
];

pub const COLOURS: &[(&str, &str)] = &[
    ("", "Accent"),
    ("#3DBE96", "Green"),
    ("#E0894E", "Orange"),
    ("#5B9BE6", "Blue"),
    ("#D6409F", "Pink"),
    ("#E5C14B", "Yellow"),
    ("#9B6CF6", "Purple"),
    ("#E05555", "Red"),
    ("#4FC3D9", "Cyan"),
];
pub const HISTORIES: &[(i64, &str)] = &[
    (30, "30 seconds"),
    (60, "1 minute"),
    (120, "2 minutes"),
    (300, "5 minutes"),
    (600, "10 minutes"),
    (900, "15 minutes"),
];
pub const STYLES: &[(&str, &str)] = &[("area", "Filled"), ("line", "Line"), ("bars", "Bars")];
pub const HEIGHTS: &[(&str, &str)] = &[("small", "Small"), ("medium", "Medium"), ("large", "Large")];
pub const SORTS: &[(&str, &str)] =
    &[("cpu", "CPU"), ("mem", "Memory"), ("gpu", "GPU"), ("vram", "VRAM"), ("disk", "Disk")];
pub const HUD_ITEMS: &[(&str, &str)] = &[
    ("cpu", "CPU %"),
    ("cpu_temp", "CPU temperature"),
    ("gpu", "GPU %"),
    ("gpu_temp", "GPU temperature"),
    ("vram", "VRAM"),
    ("ram", "RAM"),
    ("power", "GPU power"),
    ("net", "Network"),
    ("clock", "Clock"),
    ("battery", "Battery"),
];
pub const INTERVALS: &[(f64, &str)] =
    &[(0.5, "Twice a second"), (1.0, "Every second"), (2.0, "Every 2 seconds"), (5.0, "Every 5 seconds")];
pub const CPU_MODES: &[(&str, &str)] = &[
    ("total", "Of the whole CPU (like Task Manager)"),
    ("core", "Of one core (like top; can go over 100 %)"),
];

pub fn type_of(kind: &str) -> (&'static str, &'static str, Option<Color32>, Elements) {
    TYPES.iter().copied().find(|t| t.0 == kind).unwrap_or(TYPES[0])
}

pub fn default_widgets() -> Value {
    json!([
        {"type": "cpu", "span": 1}, {"type": "gpu", "span": 1, "source": "main"}, {"type": "memory", "span": 1},
        {"type": "apps", "span": 2, "sort": "cpu", "count": 8}, {"type": "vram", "span": 1, "source": "main"},
        {"type": "network", "span": 1}, {"type": "disk", "span": 1}, {"type": "temps", "span": 1},
    ])
}

pub fn defaults() -> Value {
    json!({
        "widgets": default_widgets(),
        "columns": 3,
        "interval": 1.0,
        "cpu_mode": "total",
        "group_apps": true,
        "proc_columns": ["pid", "cpu", "mem", "gpu", "vram", "disk"],
        "alerts": {
            "on": false,
            "cpu": {"on": true, "over": 90, "for": 30},
            "mem": {"on": true, "over": 90, "for": 20},
            "vram": {"on": true, "over": 95, "for": 20},
            "cpu_temp": {"on": true, "over": 90, "for": 10},
            "gpu_temp": {"on": true, "over": 85, "for": 10},
            "app_cpu": {"on": false, "over": 60, "for": 60},
            "disk_full": {"on": true, "over": 95},
            "battery": {"on": true, "under": 15},
        },
        "rules": [],
        "game": {"power": true, "effects": true, "dnd": true, "hud": true, "lower": [], "close": [], "auto": [],
                 "free_memory": false},
        "hud": {"elements": ["cpu", "cpu_temp", "gpu", "gpu_temp", "vram", "ram"], "anchor": "tl", "opacity": 0.78,
                "click_through": true, "size": 11, "layout": "column"},
        "game_saved": null,
    })
}

/// Python's `_merge`: dicts merge key by key, anything else replaces.
pub fn merge(base: &mut Value, saved: &Value) {
    let (Some(base), Some(saved)) = (base.as_object_mut(), saved.as_object()) else { return };
    for (k, v) in saved {
        match base.get_mut(k) {
            Some(b) if b.is_object() && v.is_object() => merge(b, v),
            _ => {
                base.insert(k.clone(), v.clone());
            }
        }
    }
}

/// The file merged over the defaults; widgets without an id get one.
pub fn load(path: &Path) -> Value {
    let mut data = defaults();
    if let Some(saved) = lum_core::store::load_json(path).filter(Value::is_object) {
        merge(&mut data, &saved);
    }
    if !data["widgets"].is_array() {
        data["widgets"] = default_widgets();
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() % 100_000);
    if let Some(list) = data["widgets"].as_array_mut() {
        for (i, w) in list.iter_mut().enumerate() {
            if let Some(obj) = w.as_object_mut() {
                obj.entry("id").or_insert_with(|| json!(format!("w{i}_{stamp}")));
            }
        }
    }
    data
}

/// A fresh widget id: `w<n>` with the first n not taken.
pub fn new_widget_id(data: &Value) -> String {
    let ids: Vec<&str> =
        data["widgets"].as_array().into_iter().flatten().filter_map(|w| w["id"].as_str()).collect();
    let mut n = ids.len();
    while ids.contains(&format!("w{n}").as_str()) {
        n += 1;
    }
    format!("w{n}")
}

pub fn columns(data: &Value) -> usize {
    data["columns"].as_i64().unwrap_or(3).clamp(1, 4) as usize
}

pub fn interval(data: &Value) -> f64 {
    data["interval"].as_f64().filter(|v| *v > 0.0).unwrap_or(1.0).max(0.5)
}

pub fn str_list(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
}

/// What a widget shows: its saved elements, or its type's defaults.
pub fn elements(cfg: &Value) -> Vec<String> {
    match cfg["elements"].as_array() {
        Some(_) => str_list(&cfg["elements"]),
        None => {
            let kind = cfg["type"].as_str().unwrap_or("cpu");
            type_of(kind).3.iter().filter(|e| e.2).map(|e| e.0.to_owned()).collect()
        }
    }
}

/// The last `n` values of every number Performance draws, kept for the graphs.
#[derive(Debug, Default)]
pub struct History {
    series: HashMap<String, VecDeque<f32>>,
}

impl History {
    fn push(&mut self, key: &str, value: Option<f64>) {
        let Some(v) = value else { return };
        let h = self.series.entry(key.to_owned()).or_insert_with(|| VecDeque::with_capacity(HISTORY));
        if h.len() == HISTORY {
            h.pop_front();
        }
        h.push_back(v as f32);
        // the graphs want one slice
        h.make_contiguous();
    }

    pub fn record(&mut self, d: &Sample) {
        self.push("cpu", Some(d.cpu.usage));
        for (i, c) in d.cpu.cores.iter().enumerate() {
            self.push(&format!("core:{i}"), Some(*c));
        }
        self.push("cpu_temp", d.cpu.temp);
        self.push("mem", Some(d.mem.percent));
        self.push("swap", Some(d.mem.swap_percent()));
        for g in &d.gpus {
            self.push(&format!("gpu:{}:load", g.id), g.load);
            if g.vram_total.is_some_and(|t| t > 0) {
                self.push(&format!("gpu:{}:vram", g.id), g.vram_percent());
            }
            self.push(&format!("gpu:{}:temp", g.id), g.temp);
        }
        self.push("disk:read", Some(d.disk.read));
        self.push("disk:write", Some(d.disk.write));
        self.push("net:down", Some(d.net.down));
        self.push("net:up", Some(d.net.up));
        self.push("hottest", d.hottest());
    }

    /// The newest `n` values of a number (fewer when it is younger).
    pub fn series(&self, key: &str, n: usize) -> &[f32] {
        match self.series.get(key) {
            Some(h) => {
                let all = h.as_slices().0;
                &all[all.len().saturating_sub(n)..]
            }
            None => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_like_python() {
        let mut d = defaults();
        merge(&mut d, &json!({"columns": 2, "alerts": {"on": true, "cpu": {"over": 80}}, "mystery": [1]}));
        assert_eq!(d["columns"], 2);
        assert_eq!(d["alerts"]["on"], true);
        assert_eq!(d["alerts"]["cpu"], json!({"on": true, "over": 80, "for": 30}));
        assert_eq!(d["mystery"], json!([1]), "unknown keys survive");
        assert_eq!(d["widgets"].as_array().map(Vec::len), Some(8));
    }

    #[test]
    fn widget_ids_and_elements() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("performance.json");
        std::fs::write(&path, r#"{"widgets": [{"type": "cpu"}, {"type": "gpu", "id": "w1"}]}"#)
            .expect("written");
        let d = load(&path);
        assert!(d["widgets"][0]["id"].as_str().is_some_and(|id| id.starts_with("w0_")));
        assert_eq!(new_widget_id(&d), "w2");
        assert_eq!(elements(&json!({"type": "battery"})), ["percent", "bar", "time"]);
        assert_eq!(elements(&json!({"type": "battery", "elements": ["time"]})), ["time"]);
        assert_eq!(columns(&json!({"columns": 9})), 4);
        assert_eq!(interval(&json!({"interval": 0.1})), 0.5);
    }

    #[test]
    fn history_keeps_fifteen_minutes() {
        let mut h = History::default();
        for i in 0..1000 {
            h.push("cpu", Some(f64::from(i)));
        }
        assert_eq!(h.series("cpu", 2000).len(), HISTORY);
        assert_eq!(h.series("cpu", 3), &[997.0, 998.0, 999.0]);
        assert!(h.series("nothing", 5).is_empty());
        h.push("cpu", None);
        assert_eq!(h.series("cpu", 1), &[999.0]);
    }
}
