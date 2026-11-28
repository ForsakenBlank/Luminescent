//! What one round of measuring finds. The shapes follow `core/perfstats.py`'s dicts; a number this computer can
//! not report is `None`.

use std::sync::Arc;

pub const MIB: u64 = 1_048_576;
pub const GIB: u64 = 1_073_741_824;

#[derive(Debug, Clone, Default)]
pub struct Sample {
    /// Seconds since 1970, when it was taken.
    pub time: f64,
    /// Seconds since the sample before (0 for the first one).
    pub dt: f64,
    pub cpu: Cpu,
    pub mem: Memory,
    /// The graphics card first, the one built into the CPU after it.
    pub gpus: Vec<Gpu>,
    pub disk: Disk,
    pub net: Net,
    pub battery: Option<Battery>,
    pub sensors: Arc<Vec<Sensor>>,
    pub system: System,
    /// Only when processes were asked for.
    pub procs: Option<Vec<Proc>>,
}

impl Sample {
    /// The graphics card that matters: a real one before the one built into the CPU, the most VRAM first.
    pub fn main_gpu(&self) -> Option<&Gpu> {
        self.gpus.first()
    }

    /// The hottest temperature anywhere (sensors and GPUs).
    pub fn hottest(&self) -> Option<f64> {
        self.sensors.iter().map(|s| s.temp).chain(self.gpus.iter().filter_map(|g| g.temp)).reduce(f64::max)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Cpu {
    /// Percent of the whole CPU, the average of the cores.
    pub usage: f64,
    pub cores: Vec<f64>,
    /// MHz.
    pub freq: Option<f64>,
    pub freq_max: Option<f64>,
    /// °C.
    pub temp: Option<f64>,
    pub load_avg: Option<[f64; 3]>,
    pub logical: usize,
    pub physical: Option<usize>,
    pub name: Arc<str>,
    pub ctx_switches: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Memory {
    /// Bytes: total minus available.
    pub used: u64,
    pub total: u64,
    pub available: u64,
    pub cached: u64,
    pub percent: f64,
    pub swap_used: u64,
    pub swap_total: u64,
}

impl Memory {
    pub fn swap_percent(&self) -> f64 {
        if self.swap_total == 0 { 0.0 } else { 100.0 * self.swap_used as f64 / self.swap_total as f64 }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Gpu {
    /// `drm:0000:03:00.0`, `nv:0` or `win:0x..._0x...`.
    pub id: String,
    pub pci: String,
    pub driver: String,
    pub vendor: String,
    pub name: String,
    /// NVIDIA's own number for the card.
    pub index: Option<u32>,
    /// Percent.
    pub load: Option<f64>,
    /// Bytes.
    pub vram_used: Option<u64>,
    pub vram_total: Option<u64>,
    /// °C.
    pub temp: Option<f64>,
    /// Watts.
    pub power: Option<f64>,
    pub power_limit: Option<f64>,
    /// MHz.
    pub clock: Option<f64>,
    pub mem_clock: Option<f64>,
    /// Percent of the fan's top speed.
    pub fan: Option<f64>,
    /// The video encoder's load, in percent.
    pub encoder: Option<f64>,
    /// The GPU built into the CPU (its "VRAM" is a slice of the RAM).
    pub integrated: bool,
    /// `card1` under `/sys/class/drm` (Linux only).
    pub card: String,
}

impl Gpu {
    pub fn vram_percent(&self) -> Option<f64> {
        let total = self.vram_total.filter(|t| *t > 0)?;
        Some(100.0 * self.vram_used.unwrap_or(0) as f64 / total as f64)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Disk {
    /// Bytes a second, every drive together.
    pub read: f64,
    pub write: f64,
    pub drives: Arc<Vec<Drive>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drive {
    pub mount: String,
    pub device: String,
    pub fs: String,
    pub used: u64,
    pub total: u64,
    pub percent: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Net {
    /// Bytes a second.
    pub down: f64,
    pub up: f64,
    /// Bytes since the sampler started.
    pub recv: u64,
    pub sent: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    pub percent: f64,
    pub plugged: bool,
    pub secs_left: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    /// The chip (`k10temp`, `nvme`, `amdgpu`...).
    pub group: String,
    pub label: String,
    pub temp: f64,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct System {
    /// Seconds since the computer started.
    pub uptime: Option<f64>,
    pub procs: Option<usize>,
    pub threads: Option<u64>,
}

/// A priority the way the Processes page names it: a nice value on Linux, a priority class on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Priority {
    Idle,
    Low,
    Below,
    Normal,
    Above,
    High,
}

impl Priority {
    pub const ALL: [Priority; 6] =
        [Priority::Idle, Priority::Low, Priority::Below, Priority::Normal, Priority::Above, Priority::High];

    pub fn key(self) -> &'static str {
        match self {
            Priority::Idle => "idle",
            Priority::Low => "low",
            Priority::Below => "below",
            Priority::Normal => "normal",
            Priority::Above => "above",
            Priority::High => "high",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Priority::Idle => "Idle",
            Priority::Low => "Low",
            Priority::Below => "Below normal",
            Priority::Normal => "Normal",
            Priority::Above => "Above normal",
            Priority::High => "High",
        }
    }

    pub fn from_key(key: &str) -> Option<Priority> {
        Priority::ALL.into_iter().find(|p| p.key() == key)
    }

    /// The nice value Luminescent sets for it on Linux.
    pub fn nice(self) -> i32 {
        match self {
            Priority::Idle => 19,
            Priority::Low => 15,
            Priority::Below => 5,
            Priority::Normal => 0,
            Priority::Above => -5,
            Priority::High => -10,
        }
    }

    /// Our name for a nice value: the first one it is at or under, from the highest priority down.
    pub fn of_nice(nice: i32) -> Priority {
        [Priority::High, Priority::Above, Priority::Normal, Priority::Below, Priority::Low]
            .into_iter()
            .find(|p| nice <= p.nice())
            .unwrap_or(Priority::Idle)
    }
}

/// What does not change while a process lives: looked up once and shared by every sample.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProcMeta {
    /// What to call it: the script for interpreters (`python · bot.py`), the program otherwise.
    pub name: String,
    /// The name the system gives it.
    pub proc: String,
    pub exe: String,
    pub cmd: Vec<String>,
    pub user: String,
}

#[derive(Debug, Clone)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub meta: Arc<ProcMeta>,
    /// Percent of one core (as `top` shows it).
    pub cpu: f64,
    /// Bytes: the resident set on Linux, the private bytes on Windows.
    pub mem: u64,
    pub threads: u32,
    pub priority: Option<Priority>,
    /// The raw nice value (Linux) or base priority (Windows).
    pub nice: Option<i32>,
    pub status: &'static str,
    /// Bytes a second read and written, `None` when the system does not say.
    pub disk: Option<f64>,
    /// Percent of a GPU and bytes of VRAM, every GPU added up.
    pub gpu: f64,
    pub vram: u64,
}

impl Proc {
    pub fn name(&self) -> &str {
        &self.meta.name
    }
}

/// A process's share of the GPUs, as the GPU readers find it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GpuUse {
    pub gpu: f64,
    pub vram: u64,
}
