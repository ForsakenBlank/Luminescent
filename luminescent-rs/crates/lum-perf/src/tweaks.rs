//! The settings that change how fast the computer runs, for the Boost page and Game mode (`core/perftweaks.py`).
//!
//! Linux: power modes (power-profiles-daemon), the CPU governor, energy preference, boost and top clock,
//! swappiness, the file cache and transparent huge pages from /sys and /proc, NVIDIA's power limit and
//! persistence mode, AMD's performance level and Hyprland's effects. Writing to /sys needs root: those go
//! through the helper (see [`crate::root`]), which asks for your password in the desktop's own dialog.
//! Windows: power plans and the processor's top and bottom speed (powercfg), Game Mode, transparency,
//! animations, background apps and Game Bar recording. Nothing there needs administrator rights.
//!
//! Reading and setting can be slow (powercfg, D-Bus, a password dialog): call these on a worker thread.

use crate::reads;
#[cfg(target_os = "linux")]
use crate::root::Write;

/// The groups on the Boost page, in order: key, title and icon.
pub const GROUPS: &[(&str, &str, &str)] = &[
    ("power", "Power", "⚡"),
    ("cpu", "Processor", "▦"),
    ("memory", "Memory", "▤"),
    ("gpu", "Graphics card", "◆"),
    ("effects", "Desktop effects", "✦"),
];

/// Hyprland's effects that Game mode switches off: option and label.
pub const HYPR_EFFECTS: &[(&str, &str)] = &[
    ("animations:enabled", "Animations"),
    ("decoration:blur:enabled", "Blur"),
    ("decoration:shadow:enabled", "Shadows"),
];

#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

impl Val {
    pub fn as_bool(&self) -> bool {
        match self {
            Val::Bool(b) => *b,
            Val::Int(n) => *n != 0,
            Val::Float(f) => *f != 0.0,
            Val::Text(t) => !t.is_empty(),
        }
    }

    pub fn as_int(&self) -> i64 {
        match self {
            Val::Bool(b) => i64::from(*b),
            Val::Int(n) => *n,
            Val::Float(f) => f.round() as i64,
            Val::Text(t) => t.trim().parse().unwrap_or(0),
        }
    }

    pub fn as_float(&self) -> f64 {
        match self {
            Val::Float(f) => *f,
            Val::Text(t) => t.trim().parse().unwrap_or(0.0),
            other => other.as_int() as f64,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Val::Bool(b) => b.to_string(),
            Val::Int(n) => n.to_string(),
            Val::Float(f) => short_float(*f),
            Val::Text(t) => t.clone(),
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Val::Bool(b) => (*b).into(),
            Val::Int(n) => (*n).into(),
            Val::Float(f) => (*f).into(),
            Val::Text(t) => t.as_str().into(),
        }
    }

    pub fn from_json(v: &serde_json::Value) -> Option<Val> {
        match v {
            serde_json::Value::Bool(b) => Some(Val::Bool(*b)),
            serde_json::Value::Number(n) => n.as_i64().map(Val::Int).or_else(|| n.as_f64().map(Val::Float)),
            serde_json::Value::String(s) => Some(Val::Text(s.clone())),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Bool,
    Int { min: i64, max: i64, step: i64, suffix: &'static str },
    Float { min: f64, max: f64, step: f64, suffix: &'static str },
    Choice(Vec<(Val, String)>),
    Text,
}

/// A float as Python's `f"{x:.2f}".rstrip("0").rstrip(".")` shows it: 0.5, 1, -0.25.
pub fn short_float(f: f64) -> String {
    let text = format!("{f:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

/// One setting with what it is now (`None` when it could not be read).
#[derive(Debug, Clone, PartialEq)]
pub struct Tweak {
    pub group: &'static str,
    pub key: String,
    pub label: String,
    pub kind: Kind,
    pub help: String,
    pub value: Option<Val>,
    /// Hyprland forgets it when its config reloads, so System Settings puts it back (Keep my changes).
    pub keep: bool,
}

impl Tweak {
    pub(crate) fn new(
        group: &'static str,
        key: impl Into<String>,
        label: impl Into<String>,
        kind: Kind,
    ) -> Tweak {
        Tweak {
            group,
            key: key.into(),
            label: label.into(),
            kind,
            help: String::new(),
            value: None,
            keep: false,
        }
    }

    pub(crate) fn help(mut self, text: &str) -> Tweak {
        self.help = text.to_owned();
        self
    }

    pub(crate) fn value(mut self, value: Option<Val>) -> Tweak {
        self.value = value;
        self
    }

    #[cfg(unix)]
    pub(crate) fn keep(mut self) -> Tweak {
        self.keep = true;
        self
    }
}

#[cfg(target_os = "linux")]
fn choices(list: &[(&str, &str)]) -> Vec<(Val, String)> {
    list.iter().map(|(v, t)| (Val::Text((*v).to_owned()), (*t).to_owned())).collect()
}

/// Every speed setting this computer has, with its value now. The graphics card's are left out unless Settings
/// lets it be read.
pub fn read_all() -> Vec<Tweak> {
    let mut out = power_tweaks();
    #[cfg(target_os = "linux")]
    {
        let sys = linux::Sys::real();
        out.extend(reads::read("processor settings", || linux::cpu(&sys)).unwrap_or_default());
        out.extend(linux::memory(&sys));
    }
    #[cfg(windows)]
    out.extend(win::options());
    if reads::gpu() {
        out.extend(gpu::options());
    }
    #[cfg(target_os = "linux")]
    {
        if reads::gpu() {
            let amd = reads::read("AMD performance level", || gpu::amd(&linux::Sys::real()));
            out.extend(amd.unwrap_or_default());
        }
        out.extend(hypr_effects());
    }
    out
}

/// What one setting is now.
pub fn read(key: &str) -> Option<Val> {
    if let Some(path) = key.strip_prefix("hypr:") {
        return hypr_read(path);
    }
    #[cfg(windows)]
    if key.starts_with("win:") {
        return win::read(key);
    }
    read_all().into_iter().find(|t| t.key == key).and_then(|t| t.value)
}

/// Changes one setting. `Err` says what went wrong in a few words.
pub fn set(key: &str, value: &Val) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return set_with(&linux::Sys::real(), key, value, &mut |w: &[Write]| crate::root::run(w));
    #[cfg(not(target_os = "linux"))]
    set_with(key, value)
}

#[cfg(target_os = "linux")]
pub(crate) fn set_with(
    sys: &linux::Sys,
    key: &str,
    value: &Val,
    root: &mut dyn FnMut(&[Write]) -> Result<(), String>,
) -> Result<(), String> {
    if let Some(r) = set_common(key, value) {
        return r;
    }
    let writes = linux::writes(sys, key, value)?;
    if writes.is_empty() {
        return Err("this computer does not have that setting".into());
    }
    root(&writes)
}

/// What a profile sets, by the key of each setting.
pub type Values = serde_json::Map<String, serde_json::Value>;

/// Whether two values are the same setting: a slider's 60 and 60.0 are.
fn same(a: &Val, b: &Val) -> bool {
    a == b
        || matches!((a, b), (Val::Int(_) | Val::Float(_), Val::Int(_) | Val::Float(_)) if a.as_float() == b.as_float())
}

/// A ready-made profile for what this computer has: `quiet`, `balanced` or `gaming`.
pub fn preset(which: &str, tweaks: &[Tweak]) -> Values {
    let list: &[(&str, &[&str])] = match which {
        "quiet" => &[
            ("power:profile", &["power-saver"]),
            ("linux:governor", &["powersave", "schedutil"]),
            ("linux:epp", &["power", "balance_power"]),
            ("linux:boost", &["false"]),
        ],
        "gaming" => &[
            ("power:profile", &["performance"]),
            ("linux:governor", &["performance"]),
            ("linux:epp", &["performance"]),
            ("linux:boost", &["true"]),
            ("hypr:animations:enabled", &["false"]),
            ("hypr:decoration:blur:enabled", &["false"]),
            ("hypr:decoration:shadow:enabled", &["false"]),
            ("hypr:render:direct_scanout", &["2"]),
        ],
        _ => &[
            ("power:profile", &["balanced"]),
            ("linux:governor", &["powersave", "schedutil"]),
            ("linux:epp", &["balance_performance"]),
            ("linux:boost", &["true"]),
        ],
    };
    let mut out = Values::new();
    for (key, wanted) in list {
        let Some(t) = tweaks.iter().find(|t| t.key == *key) else { continue };
        let value = match &t.kind {
            // the first that this processor offers
            Kind::Choice(choices) => wanted
                .iter()
                .find_map(|w| choices.iter().find(|(v, _)| v.text() == *w))
                .map(|(v, _)| v.clone()),
            Kind::Bool => Some(Val::Bool(wanted[0] == "true")),
            _ => None,
        };
        if let Some(value) = value {
            out.insert((*key).to_owned(), value.to_json());
        }
    }
    out
}

/// The parts of `values` that are not so already, in the order they have to be set: the power mode sets the governor and
/// the energy preference, and that is refused while the governor is Performance.
pub fn differing(values: &Values, now: &[Tweak]) -> Vec<(String, Val)> {
    let mut out: Vec<(String, Val)> = values
        .iter()
        .filter_map(|(key, v)| {
            let want = Val::from_json(v)?;
            let t = now.iter().find(|t| t.key == *key)?;
            let there = t.value.as_ref().is_some_and(|v| same(v, &want));
            // the power mode may change it on the way
            let follows = matches!(key.as_str(), "linux:governor" | "linux:epp");
            let mode_differs = follows
                && values.get("power:profile").and_then(Val::from_json).is_some_and(|p| {
                    now.iter().find(|t| t.key == "power:profile").is_some_and(|t| t.value != Some(p))
                });
            (!there || mode_differs).then(|| (key.clone(), want))
        })
        .collect();
    let place = |key: &str| match key {
        "power:profile" => 0,
        "linux:governor" => 1,
        "linux:epp" => 2,
        _ => 3,
    };
    out.sort_by_key(|(key, _)| place(key));
    out
}

/// Whether setting these asks for the password.
pub fn needs_root(list: &[(String, Val)]) -> bool {
    let without = |key: &str| key == "power:profile" || key.starts_with("hypr:") || key.starts_with("win:");
    list.iter().any(|(key, _)| !without(key))
}

/// Sets all of them, everything that needs root with one password. What did not work, each with why.
pub fn set_many(list: &[(String, Val)]) -> Vec<String> {
    #[cfg(target_os = "linux")]
    return many_with(&linux::Sys::real(), list, &mut |w: &[Write]| crate::root::run(w), &mut set_common);
    #[cfg(not(target_os = "linux"))]
    list.iter().filter_map(|(key, v)| set(key, v).err().map(|e| format!("{key}: {e}"))).collect()
}

/// `None`: that setting needs root.
#[cfg(target_os = "linux")]
type Done = Option<Result<(), String>>;

#[cfg(target_os = "linux")]
fn many_with(
    sys: &linux::Sys,
    list: &[(String, Val)],
    root: &mut dyn FnMut(&[Write]) -> Result<(), String>,
    common: &mut dyn FnMut(&str, &Val) -> Done,
) -> Vec<String> {
    let mut failed = Vec::new();
    let mut writes = Vec::new();
    for (key, value) in list {
        match key.as_str() {
            "nv:power_limit" => match u32::try_from(value.as_int()) {
                Ok(watts) => writes.push(Write::NvidiaPowerLimit(watts)),
                Err(_) => failed.push(format!("{key}: that is not a power limit")),
            },
            "nv:persistence" => writes.push(Write::NvidiaPersistence(value.as_bool())),
            _ => match common(key, value) {
                Some(Ok(())) => {}
                Some(Err(e)) => failed.push(e),
                None => match linux::writes(sys, key, value) {
                    Ok(mut w) => writes.append(&mut w),
                    Err(e) => failed.push(e),
                },
            },
        }
    }
    if !writes.is_empty()
        && let Err(e) = root(&writes)
    {
        failed.push(e);
    }
    failed
}

#[cfg(not(target_os = "linux"))]
fn set_with(key: &str, value: &Val) -> Result<(), String> {
    if let Some(r) = set_common(key, value) {
        return r;
    }
    #[cfg(windows)]
    if key.starts_with("win:") {
        return win::set(key, value);
    }
    Err(format!("{key} is not a setting here"))
}

/// The settings that work the same way everywhere: the power mode, NVIDIA, Hyprland.
fn set_common(key: &str, value: &Val) -> Option<Result<(), String>> {
    match key {
        "power:profile" => Some(crate::power::set_active(&value.text())),
        "nv:power_limit" => Some(gpu::set_power_limit(value.as_int())),
        "nv:persistence" => Some(gpu::set_persistence(value.as_bool())),
        _ => key.strip_prefix("hypr:").map(|path| hypr_set(path, value)),
    }
}

fn power_tweaks() -> Vec<Tweak> {
    let profiles = crate::power::profiles();
    if profiles.is_empty() {
        return Vec::new();
    }
    let label = if cfg!(windows) { "Power plan" } else { "Power mode" };
    let list = profiles.into_iter().map(|(id, name)| (Val::Text(id), name)).collect();
    vec![
        Tweak::new("power", "power:profile", label, Kind::Choice(list))
            .help("Performance runs everything at full speed; Power saver is cooler, quieter and lasts longer on battery.")
            .value(crate::power::active().map(Val::Text)),
    ]
}

/// Asks Hyprland for an option; `None` without Hyprland.
pub fn hypr_read(path: &str) -> Option<Val> {
    #[cfg(unix)]
    {
        let v = lum_hypr::Hypr::from_env()?.option(path)?;
        Val::from_json(&v)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

pub fn hypr_set(path: &str, value: &Val) -> Result<(), String> {
    #[cfg(unix)]
    {
        let hypr = lum_hypr::Hypr::from_env().ok_or_else(|| "Hyprland is not running".to_owned())?;
        hypr.set_option(path, &value.to_json())
    }
    #[cfg(not(unix))]
    {
        let _ = (path, value);
        Err("only on Hyprland".into())
    }
}

#[cfg(target_os = "linux")]
fn hypr_effects() -> Vec<Tweak> {
    let Some(hypr) = lum_hypr::Hypr::from_env() else { return Vec::new() };
    let read = |path: &str| hypr.option(path).as_ref().and_then(Val::from_json);
    let mut out: Vec<Tweak> = HYPR_EFFECTS
        .iter()
        .map(|(path, label)| {
            let help =
                if *path == "animations:enabled" { "Off saves a little GPU time in games." } else { "" };
            Tweak::new("effects", format!("hypr:{path}"), *label, Kind::Bool)
                .help(help)
                .value(read(path).map(|v| Val::Bool(v.as_bool())))
        })
        .collect();
    out.push(
        Tweak::new(
            "effects",
            "hypr:decoration:blur:passes",
            "Blur passes",
            Kind::Int { min: 1, max: 6, step: 1, suffix: "" },
        )
        .help("Each pass costs GPU time; 1 or 2 looks nearly the same.")
        .value(read("decoration:blur:passes")),
    );
    let scanout = vec![
        (Val::Int(0), "Off".to_owned()),
        (Val::Int(1), "On".to_owned()),
        (Val::Int(2), "Only for games".to_owned()),
    ];
    out.push(
        Tweak::new(
            "effects",
            "hypr:render:direct_scanout",
            "Direct scanout for full-screen games",
            Kind::Choice(scanout),
        )
        .help("A full-screen game is shown without Hyprland drawing over it: lower latency.")
        .value(read("render:direct_scanout").map(|v| Val::Int(v.as_int()))),
    );
    out.push(
        Tweak::new("effects", "hypr:misc:vfr", "Lower the refresh rate when nothing moves", Kind::Bool)
            .value(read("misc:vfr").map(|v| Val::Bool(v.as_bool()))),
    );
    out
}

#[cfg(target_os = "linux")]
pub(crate) mod linux {
    use std::path::PathBuf;

    use super::{Kind, Tweak, Val, Write, choices};

    const CPU: &str = "/sys/devices/system/cpu";
    const THP: &str = "/sys/kernel/mm/transparent_hugepage/enabled";
    const NO_TURBO: &str = "/sys/devices/system/cpu/intel_pstate/no_turbo";

    /// Where /sys and /proc are read from: `/` normally, a made-up tree in tests. Writes always name the real
    /// paths, because they go to the helper.
    #[derive(Debug, Clone)]
    pub struct Sys {
        root: PathBuf,
    }

    impl Sys {
        pub fn real() -> Sys {
            Sys { root: PathBuf::from("/") }
        }

        #[cfg(test)]
        pub fn at(root: impl Into<PathBuf>) -> Sys {
            Sys { root: root.into() }
        }

        fn file(&self, path: &str) -> PathBuf {
            self.root.join(path.trim_start_matches('/'))
        }

        pub fn read(&self, path: &str) -> String {
            std::fs::read_to_string(self.file(path)).map(|s| s.trim().to_owned()).unwrap_or_default()
        }

        pub fn exists(&self, path: &str) -> bool {
            self.file(path).exists()
        }

        /// `name` in every CPU's cpufreq folder, in CPU order.
        pub fn cpu_files(&self, name: &str) -> Vec<String> {
            let mut found: Vec<(u32, String)> = std::fs::read_dir(self.file(CPU))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let dir = e.file_name().to_string_lossy().into_owned();
                    let n: u32 = dir.strip_prefix("cpu")?.parse().ok()?;
                    let path = format!("{CPU}/{dir}/cpufreq/{name}");
                    self.exists(&path).then_some((n, path))
                })
                .collect();
            found.sort();
            found.into_iter().map(|(_, p)| p).collect()
        }

        /// The cards with AMD's performance level file, in order.
        pub fn amd_cards(&self) -> Vec<String> {
            let mut found: Vec<(u32, String)> = std::fs::read_dir(self.file("/sys/class/drm"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let n: u32 = name.strip_prefix("card")?.parse().ok()?;
                    self.exists(&amd_file(&name)).then_some((n, name))
                })
                .collect();
            found.sort();
            found.into_iter().map(|(_, c)| c).collect()
        }

        fn boost_files(&self) -> Vec<String> {
            let global = format!("{CPU}/cpufreq/boost");
            if self.exists(&global) { vec![global] } else { self.cpu_files("boost") }
        }
    }

    pub fn amd_file(card: &str) -> String {
        format!("/sys/class/drm/{card}/device/power_dpm_force_performance_level")
    }

    fn not_empty(text: String) -> Option<Val> {
        (!text.is_empty()).then_some(Val::Text(text))
    }

    pub fn cpu(sys: &Sys) -> Vec<Tweak> {
        let mut out = Vec::new();
        let govs = sys.read(&format!("{CPU}/cpu0/cpufreq/scaling_available_governors"));
        if !govs.is_empty() {
            let names = [
                ("performance", "Performance (always fast)"),
                ("powersave", "Power save (as fast as needed)"),
                ("schedutil", "Schedutil (follows the load)"),
                ("ondemand", "On demand"),
                ("conservative", "Conservative"),
                ("userspace", "Userspace"),
            ];
            let list = govs
                .split_whitespace()
                .map(|g| {
                    let label = names.iter().find(|(k, _)| *k == g).map_or(g, |(_, t)| t);
                    (Val::Text(g.to_owned()), label.to_owned())
                })
                .collect();
            out.push(
                Tweak::new("cpu", "linux:governor", "CPU governor", Kind::Choice(list))
                    .help("How the processor picks its speed. Performance keeps every core at full clock; on AMD and Intel's own drivers Power save still speeds up when something needs it.")
                    .value(not_empty(sys.read(&format!("{CPU}/cpu0/cpufreq/scaling_governor")))),
            );
        }
        let epps: Vec<String> = sys
            .read(&format!("{CPU}/cpu0/cpufreq/energy_performance_available_preferences"))
            .split_whitespace()
            .filter(|e| !matches!(*e, "default" | "custom" | "dynamic"))
            .map(str::to_owned)
            .collect();
        if !epps.is_empty() {
            let nice = [
                ("performance", "Performance"),
                ("balance_performance", "Balanced, leaning to speed"),
                ("balance_power", "Balanced, leaning to saving power"),
                ("power", "Save power"),
            ];
            let list = epps
                .iter()
                .map(|e| {
                    let label = nice.iter().find(|(k, _)| k == e).map_or(e.as_str(), |(_, t)| t);
                    (Val::Text(e.clone()), label.to_owned())
                })
                .collect();
            out.push(
                Tweak::new("cpu", "linux:epp", "Energy preference", Kind::Choice(list))
                    .help("A hint to the processor. It can't be changed while the governor is Performance.")
                    .value(not_empty(sys.read(&format!("{CPU}/cpu0/cpufreq/energy_performance_preference")))),
            );
        }
        let boost = sys.boost_files();
        if let Some(first) = boost.first() {
            let now = sys.read(first);
            out.push(
                Tweak::new("cpu", "linux:boost", "Boost clocks (Turbo / Precision Boost)", Kind::Bool)
                    .help("Off makes the processor cooler and quieter but slower.")
                    .value((!now.is_empty()).then(|| Val::Bool(now == "1"))),
            );
        } else if sys.exists(NO_TURBO) {
            let now = sys.read(NO_TURBO);
            out.push(
                Tweak::new("cpu", "linux:boost", "Turbo Boost", Kind::Bool)
                    .value((!now.is_empty()).then(|| Val::Bool(now == "0"))),
            );
        }
        let lo: Option<i64> = sys.read(&format!("{CPU}/cpu0/cpufreq/cpuinfo_min_freq")).parse().ok();
        let hi: Option<i64> = sys.read(&format!("{CPU}/cpu0/cpufreq/cpuinfo_max_freq")).parse().ok();
        if let (Some(lo), Some(hi)) = (lo, hi) {
            let now: i64 =
                sys.read(&format!("{CPU}/cpu0/cpufreq/scaling_max_freq")).parse().unwrap_or(0) / 1000;
            out.push(
                Tweak::new(
                    "cpu",
                    "linux:max_freq",
                    "Top speed",
                    Kind::Int { min: lo / 1000, max: hi / 1000, step: 100, suffix: " MHz" },
                )
                .help("Cap the clock to keep a laptop cool. All the way up is the normal speed.")
                .value((now > 0).then_some(Val::Int(now))),
            );
        }
        out
    }

    /// Sysctl settings as (key, label, name, lowest, highest, help).
    const SYSCTLS: &[(&str, &str, &str, i64, i64, &str)] = &[
        (
            "linux:swappiness",
            "Swappiness",
            "vm.swappiness",
            0,
            200,
            "How readily memory is moved to swap. Lower keeps programs in RAM (snappier with plenty of RAM); 60 is the usual default, zram setups often use 100 or more.",
        ),
        (
            "linux:cache_pressure",
            "File cache pressure",
            "vm.vfs_cache_pressure",
            1,
            500,
            "Lower keeps the list of files in memory longer (faster file browsing). 100 is the default.",
        ),
    ];

    fn sysctl_path(name: &str) -> String {
        format!("/proc/sys/{}", name.replace('.', "/"))
    }

    /// The word in brackets in a file like `always [madvise] never`.
    pub fn bracketed(text: &str) -> Option<String> {
        let start = text.find('[')? + 1;
        let end = text[start..].find(']')? + start;
        let word = &text[start..end];
        (!word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .then(|| word.to_owned())
    }

    pub fn memory(sys: &Sys) -> Vec<Tweak> {
        let mut out = Vec::new();
        for (key, label, name, lo, hi, help) in SYSCTLS {
            let path = sysctl_path(name);
            if !sys.exists(&path) {
                continue;
            }
            out.push(
                Tweak::new("memory", *key, *label, Kind::Int { min: *lo, max: *hi, step: 1, suffix: "" })
                    .help(help)
                    .value(Some(Val::Int(sys.read(&path).parse().unwrap_or(0)))),
            );
        }
        if sys.exists(THP) {
            let list = choices(&[
                ("always", "Always (some games and databases run faster)"),
                ("madvise", "When a program asks (the usual default)"),
                ("never", "Never"),
            ]);
            out.push(
                Tweak::new("memory", "linux:thp", "Transparent huge pages", Kind::Choice(list))
                    .value(bracketed(&sys.read(THP)).map(Val::Text)),
            );
        }
        out
    }

    fn all(paths: Vec<String>, value: impl ToString) -> Vec<Write> {
        let value = value.to_string();
        paths.into_iter().map(|path| Write::Sysfs { path, value: value.clone() }).collect()
    }

    /// The root writes that make `key` `value`; empty when this computer does not have the setting.
    pub fn writes(sys: &Sys, key: &str, value: &Val) -> Result<Vec<Write>, String> {
        Ok(match key {
            "linux:governor" => all(sys.cpu_files("scaling_governor"), value.text()),
            "linux:epp" => all(sys.cpu_files("energy_performance_preference"), value.text()),
            "linux:boost" => {
                let files = sys.boost_files();
                if !files.is_empty() {
                    all(files, i32::from(value.as_bool()))
                } else if sys.exists(NO_TURBO) {
                    all(vec![NO_TURBO.to_owned()], i32::from(!value.as_bool()))
                } else {
                    Vec::new()
                }
            }
            "linux:max_freq" => {
                let lo: i64 = sys.read(&format!("{CPU}/cpu0/cpufreq/cpuinfo_min_freq")).parse().unwrap_or(0);
                let hi: i64 = sys.read(&format!("{CPU}/cpu0/cpufreq/cpuinfo_max_freq")).parse().unwrap_or(0);
                if hi <= 0 {
                    return Ok(Vec::new());
                }
                all(sys.cpu_files("scaling_max_freq"), (value.as_int() * 1000).clamp(lo.min(hi), hi))
            }
            "linux:thp" if sys.exists(THP) => all(vec![THP.to_owned()], value.text()),
            "linux:thp" => Vec::new(),
            _ => {
                if let Some((_, _, name, _, _, _)) = SYSCTLS.iter().find(|s| s.0 == key) {
                    return Ok(vec![Write::Sysctl { name: (*name).to_owned(), value: value.as_int() }]);
                }
                if let Some(card) = key.strip_prefix("amd:").and_then(|k| k.strip_suffix(":level")) {
                    let file = amd_file(card);
                    return Ok(if sys.exists(&file) { all(vec![file], value.text()) } else { Vec::new() });
                }
                return Err(format!("{key} is not a setting here"));
            }
        })
    }
}

mod gpu {
    use super::{Kind, Tweak, Val};

    pub fn options() -> Vec<Tweak> {
        let Some(power) = crate::nvidia::power() else { return Vec::new() };
        let crate::nvidia::Power { min: lo, max: hi, now, persistence } = power;
        let mut out = Vec::new();
        if hi > lo && lo > 0 {
            let mut help = "Lower runs the card cooler and quieter for a few % less speed; it goes back to the card's own limit after a restart.".to_owned();
            if cfg!(windows) {
                help.push_str(" Needs Luminescent to run as administrator.");
            }
            out.push(
                Tweak::new(
                    "gpu",
                    "nv:power_limit",
                    "NVIDIA power limit",
                    Kind::Int { min: lo, max: hi, step: 1, suffix: " W" },
                )
                .help(&help)
                .value(now.map(Val::Int)),
            );
        }
        if cfg!(not(windows)) {
            out.push(
                Tweak::new(
                    "gpu",
                    "nv:persistence",
                    "Keep the NVIDIA driver loaded (persistence mode)",
                    Kind::Bool,
                )
                .help("Games and CUDA apps start a little faster; the card idles a few watts higher.")
                .value(persistence.map(Val::Bool)),
            );
        }
        out
    }

    #[cfg(target_os = "linux")]
    pub fn amd(sys: &super::linux::Sys) -> Vec<Tweak> {
        sys.amd_cards()
            .into_iter()
            .map(|card| {
                let list = super::choices(&[
                    ("auto", "Automatic"),
                    ("low", "Lowest clocks (cool, quiet)"),
                    ("high", "Highest clocks (fastest)"),
                ]);
                let now = sys.read(&super::linux::amd_file(&card));
                Tweak::new(
                    "gpu",
                    format!("amd:{card}:level"),
                    format!("AMD performance level ({card})"),
                    Kind::Choice(list),
                )
                .help("Goes back to Automatic after a restart.")
                .value((!now.is_empty()).then_some(Val::Text(now)))
            })
            .collect()
    }

    pub fn set_power_limit(watts: i64) -> Result<(), String> {
        let watts = u32::try_from(watts).map_err(|_| "that is not a power limit".to_owned())?;
        #[cfg(target_os = "linux")]
        return crate::root::run(&[crate::root::Write::NvidiaPowerLimit(watts)]);
        #[cfg(not(target_os = "linux"))]
        crate::nvidia::set_power_limit(watts)
    }

    pub fn set_persistence(on: bool) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        return crate::root::run(&[crate::root::Write::NvidiaPersistence(on)]);
        #[cfg(not(target_os = "linux"))]
        {
            let _ = on;
            Err("only on Linux".into())
        }
    }
}

#[cfg(windows)]
mod win;

/// Windows: adds the hidden Ultimate Performance power plan (it then shows in the list).
pub fn add_ultimate_plan() -> Result<(), String> {
    #[cfg(windows)]
    return win::add_ultimate_plan();
    #[cfg(not(windows))]
    Err("only on Windows".into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::linux::{self, Sys};
    use super::*;

    fn put(root: &std::path::Path, path: &str, text: &str) {
        let file = root.join(path.trim_start_matches('/'));
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("folders");
        std::fs::write(file, text).expect("writes");
    }

    fn fake() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = dir.path();
        for cpu in [0, 1, 10] {
            let base = format!("/sys/devices/system/cpu/cpu{cpu}/cpufreq");
            put(root, &format!("{base}/scaling_governor"), "powersave\n");
            put(root, &format!("{base}/scaling_available_governors"), "performance powersave\n");
            put(root, &format!("{base}/energy_performance_preference"), "balance_performance\n");
            put(
                root,
                &format!("{base}/energy_performance_available_preferences"),
                "default performance balance_performance balance_power power\n",
            );
            put(root, &format!("{base}/cpuinfo_min_freq"), "400000\n");
            put(root, &format!("{base}/cpuinfo_max_freq"), "5200000\n");
            put(root, &format!("{base}/scaling_max_freq"), "4800000\n");
        }
        put(root, "/sys/devices/system/cpu/cpufreq/boost", "1\n");
        put(root, "/proc/sys/vm/swappiness", "60\n");
        put(root, "/proc/sys/vm/vfs_cache_pressure", "100\n");
        put(root, "/sys/kernel/mm/transparent_hugepage/enabled", "always [madvise] never\n");
        put(root, "/sys/class/drm/card1/device/power_dpm_force_performance_level", "auto\n");
        dir
    }

    #[test]
    fn reads_the_settings_as_python_shows_them() {
        let dir = fake();
        let sys = Sys::at(dir.path());
        let mut all = linux::cpu(&sys);
        all.extend(linux::memory(&sys));
        all.extend(gpu::amd(&sys));
        let get = |key: &str| all.iter().find(|t| t.key == key).unwrap_or_else(|| panic!("{key} is there"));
        assert_eq!(get("linux:governor").value, Some(Val::Text("powersave".into())));
        let Kind::Choice(list) = &get("linux:governor").kind else { panic!("a choice") };
        assert_eq!(list[0].1, "Performance (always fast)");
        let Kind::Choice(epp) = &get("linux:epp").kind else { panic!("a choice") };
        assert_eq!(epp.len(), 4, "default is left out");
        assert_eq!(get("linux:boost").label, "Boost clocks (Turbo / Precision Boost)");
        assert_eq!(get("linux:boost").value, Some(Val::Bool(true)));
        assert_eq!(get("linux:max_freq").value, Some(Val::Int(4800)));
        assert_eq!(get("linux:max_freq").kind, Kind::Int { min: 400, max: 5200, step: 100, suffix: " MHz" });
        assert_eq!(get("linux:swappiness").value, Some(Val::Int(60)));
        assert_eq!(get("linux:thp").value, Some(Val::Text("madvise".into())));
        assert_eq!(get("amd:card1:level").label, "AMD performance level (card1)");
        let order: Vec<&str> = all.iter().map(|t| t.group).collect();
        assert_eq!(order, ["cpu", "cpu", "cpu", "cpu", "memory", "memory", "memory", "gpu"]);
    }

    #[test]
    fn changes_go_to_the_helper_with_real_paths() {
        let dir = fake();
        let sys = Sys::at(dir.path());
        let mut asked = Vec::new();
        let mut root = |w: &[Write]| {
            asked.push(w.to_vec());
            Ok(())
        };
        set_with(&sys, "linux:governor", &Val::Text("performance".into()), &mut root).expect("works");
        set_with(&sys, "linux:max_freq", &Val::Int(9000), &mut root).expect("works");
        set_with(&sys, "linux:boost", &Val::Bool(false), &mut root).expect("works");
        set_with(&sys, "linux:swappiness", &Val::Int(10), &mut root).expect("works");
        set_with(&sys, "amd:card1:level", &Val::Text("high".into()), &mut root).expect("works");
        assert!(set_with(&sys, "amd:card7:level", &Val::Text("high".into()), &mut root).is_err());
        assert_eq!(asked.len(), 5);
        let governors: Vec<&str> = asked[0]
            .iter()
            .map(|w| match w {
                Write::Sysfs { path, .. } => path.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            governors,
            [
                "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor",
                "/sys/devices/system/cpu/cpu1/cpufreq/scaling_governor",
                "/sys/devices/system/cpu/cpu10/cpufreq/scaling_governor",
            ]
        );
        assert!(
            matches!(&asked[1][0], Write::Sysfs { value, .. } if value == "5200000"),
            "the top speed is kept inside what the processor can do"
        );
        assert!(
            matches!(&asked[2][0], Write::Sysfs { path, value } if path.ends_with("cpufreq/boost") && value == "0")
        );
        assert_eq!(asked[3], [Write::Sysctl { name: "vm.swappiness".into(), value: 10 }]);
        for writes in &asked {
            for w in writes {
                w.check().expect("everything the Boost page asks for is on the helper's list");
            }
        }
    }

    #[test]
    fn intel_turbo_is_the_other_way_round() {
        let dir = tempfile::tempdir().expect("temp dir");
        put(dir.path(), "/sys/devices/system/cpu/intel_pstate/no_turbo", "1\n");
        let sys = Sys::at(dir.path());
        let cpu = linux::cpu(&sys);
        assert_eq!(cpu[0].label, "Turbo Boost");
        assert_eq!(cpu[0].value, Some(Val::Bool(false)));
        let writes = linux::writes(&sys, "linux:boost", &Val::Bool(true)).expect("known");
        assert!(matches!(&writes[0], Write::Sysfs { value, .. } if value == "0"));
        assert!(linux::writes(&sys, "linux:governor", &Val::Text("x".into())).expect("known").is_empty());
    }

    #[test]
    fn brackets() {
        assert_eq!(linux::bracketed("always [madvise] never").as_deref(), Some("madvise"));
        assert_eq!(linux::bracketed("[never]").as_deref(), Some("never"));
        assert_eq!(linux::bracketed("always madvise"), None);
    }

    #[test]
    fn a_profile_changes_only_what_differs_with_one_password() {
        let dir = fake();
        let sys = Sys::at(dir.path());
        let mut now = linux::cpu(&sys);
        now.extend(linux::memory(&sys));
        let modes = ["power-saver", "balanced", "performance"].map(|m| (Val::Text(m.into()), m.to_owned()));
        let power = Tweak::new("power", "power:profile", "Power mode", Kind::Choice(modes.to_vec()));
        now.push(power.value(Some(Val::Text("balanced".into()))));
        let quiet = preset("quiet", &now);
        assert_eq!(quiet["linux:governor"], "powersave");
        assert!(!quiet.contains_key("hypr:animations:enabled"));
        let list = differing(&quiet, &now);
        let keys: Vec<&str> = list.iter().map(|(k, _)| k.as_str()).collect();
        // the governor is the same already, but the power mode may change it
        assert_eq!(keys, ["power:profile", "linux:governor", "linux:epp", "linux:boost"]);
        assert!(needs_root(&list));
        let (mut asked, mut set) = (0, Vec::new());
        let failed = many_with(
            &sys,
            &list,
            &mut |w| {
                asked += 1;
                assert_eq!(w.len(), 3 + 3 + 1);
                Ok(())
            },
            &mut |key, _| {
                key.starts_with("power:").then(|| {
                    set.push(key.to_owned());
                    Ok(())
                })
            },
        );
        assert_eq!((failed.len(), asked, set.len()), (0, 1, 1));
        assert!(differing(&preset("balanced", &now), &now).is_empty(), "it is balanced already");
    }
}
