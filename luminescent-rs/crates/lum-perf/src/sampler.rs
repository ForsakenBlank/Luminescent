//! One round of measuring everything, the way `perfstats.Sampler.sample()` does it. A `Sampler` keeps the last
//! counters so rates come out right; it is slow-ish (it reads `/proc` for every process), so it runs on the
//! service's own thread.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::nvidia;
use crate::reads;
use crate::sample::{Cpu, Disk, Drive, Gpu, GpuUse, Net, Sample, Sensor, System};

#[cfg(target_os = "linux")]
use crate::linux::Linux as Os;
#[cfg(not(any(target_os = "linux", windows)))]
use crate::other::Other as Os;
#[cfg(windows)]
use crate::windows::Windows as Os;

/// How often the slow-changing readings are taken again, in seconds.
const SENSORS_EVERY: f64 = 3.0;
const DRIVES_EVERY: f64 = 30.0;
#[cfg(target_os = "linux")]
const CARDS_EVERY: f64 = 60.0;

/// The network counters when Luminescent first looked. A sampler comes and goes with what is on screen, and "since
/// Luminescent started" began again with each one.
static NET_START: std::sync::OnceLock<(u64, u64)> = std::sync::OnceLock::new();

pub struct Sampler {
    os: Os,
    clock: Instant,
    last: Option<f64>,
    net: Option<(u64, u64)>,
    drives: Arc<Vec<Drive>>,
    drives_at: Option<f64>,
    sensors: Arc<Vec<Sensor>>,
    sensors_at: Option<f64>,
    cpu_name: Arc<str>,
    #[cfg(target_os = "linux")]
    cards: Vec<crate::drm::Card>,
    #[cfg(target_os = "linux")]
    cards_at: Option<f64>,
    #[cfg(target_os = "linux")]
    drm: crate::drm::Clients,
}

impl Default for Sampler {
    fn default() -> Self {
        Sampler::new()
    }
}

impl Sampler {
    pub fn new() -> Sampler {
        Sampler {
            os: Os::new(),
            clock: Instant::now(),
            last: None,
            net: None,
            drives: Arc::default(),
            drives_at: None,
            sensors: Arc::default(),
            sensors_at: None,
            cpu_name: Arc::from(cpu_name().as_str()),
            #[cfg(target_os = "linux")]
            cards: Vec::new(),
            #[cfg(target_os = "linux")]
            cards_at: None,
            #[cfg(target_os = "linux")]
            drm: crate::drm::Clients::default(),
        }
    }

    /// Whether NVIDIA cards are read through NVML (no `nvidia-smi` is ever started then).
    pub fn uses_nvml(&self) -> bool {
        nvidia::uses_nvml()
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// Everything at once. Processes only when `procs`; the graphics cards only when `gpu`, and then only what
    /// Settings lets [`reads`] read of them.
    pub fn sample(&mut self, procs: bool, gpu: bool) -> Sample {
        let gpu = gpu && reads::gpu();
        let now = self.now();
        let dt = self.last.map_or(0.0, |t| now - t);
        self.last = Some(now);
        let (gpus, gpu_procs) =
            if gpu { self.gpus(now, procs && reads::gpu_apps()) } else { Default::default() };
        if self.sensors_at.is_none_or(|at| now - at >= SENSORS_EVERY) || self.sensors.is_empty() {
            self.sensors_at = Some(now);
            self.sensors = Arc::new(self.os.sensors(gpu));
        }
        let mut cpu = reads::read("processor", || self.os.cpu(&self.cpu_name)).unwrap_or_else(|| Cpu {
            logical: std::thread::available_parallelism().map_or(1, usize::from),
            name: self.cpu_name.clone(),
            ..Cpu::default()
        });
        cpu.temp = cpu_temp(&self.sensors);
        let mem = self.os.memory();
        let disk = self.disk(now, dt);
        let net = self.network(dt);
        let mut system = System { uptime: self.os.uptime(), procs: None, threads: None };
        let procs = procs
            .then(|| reads::read("running apps", || self.os.processes(now, &gpu_procs)).unwrap_or_default());
        match &procs {
            Some(list) => {
                system.procs = Some(list.len());
                system.threads = Some(list.iter().map(|p| u64::from(p.threads)).sum());
            }
            None => system.procs = self.os.process_count(),
        }
        Sample {
            time: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0),
            dt,
            cpu,
            mem,
            gpus,
            disk,
            net,
            battery: reads::read("battery", || self.os.battery()).flatten(),
            sensors: self.sensors.clone(),
            system,
            procs,
        }
    }

    fn disk(&mut self, now: f64, dt: f64) -> Disk {
        let (read, write) = self.os.disk_rates(dt);
        if self.drives_at.is_none_or(|at| now - at > DRIVES_EVERY) || self.drives.is_empty() {
            self.drives_at = Some(now);
            self.drives = Arc::new(reads::read("drives", || self.os.drives()).unwrap_or_default());
        }
        Disk { read, write, drives: self.drives.clone() }
    }

    fn network(&mut self, dt: f64) -> Net {
        let Some(now) = self.os.net_bytes() else { return Net::default() };
        let start = *NET_START.get_or_init(|| now);
        let (down, up) = match self.net {
            Some(old) if dt > 0.0 => {
                (now.0.saturating_sub(old.0) as f64 / dt, now.1.saturating_sub(old.1) as f64 / dt)
            }
            _ => (0.0, 0.0),
        };
        self.net = Some(now);
        Net { down, up, recv: now.0.saturating_sub(start.0), sent: now.1.saturating_sub(start.1) }
    }

    #[cfg(target_os = "linux")]
    fn gpus(&mut self, now: f64, proc_gpu: bool) -> (Vec<Gpu>, HashMap<u32, GpuUse>) {
        if self.cards_at.is_none_or(|at| now - at >= CARDS_EVERY) {
            self.cards_at = Some(now);
            self.cards = reads::read("graphics card list", crate::drm::cards).unwrap_or_default();
        }
        let mut gpus: Vec<Gpu> = self
            .cards
            .iter()
            .filter_map(|c| reads::read(&format!("{} graphics card", c.driver), || crate::drm::read_card(c)))
            .collect();
        gpus.extend(nvidia::gpus());
        let mut gpu_procs = HashMap::new();
        if proc_gpu && gpus.iter().any(|g| g.vendor == "NVIDIA") {
            gpu_procs = nvidia::processes();
        }
        let open_driver = |g: &Gpu| g.driver != "nvidia";
        if gpus.iter().any(open_driver)
            && (proc_gpu || gpus.iter().any(|g| open_driver(g) && g.load.is_none()))
        {
            let pids = self.os.pids();
            let (drm, cards) =
                reads::read("graphics use of each app", || self.drm.read(&pids, now)).unwrap_or_default();
            for (pid, v) in drm {
                let p = gpu_procs.entry(pid).or_default();
                p.gpu = (p.gpu + v.gpu).min(100.0);
                p.vram += v.vram;
            }
            // Intel has no load file: the fdinfo total stands in
            for g in &mut gpus {
                if g.load.is_none()
                    && let Some(load) = cards.get(&g.pci)
                {
                    g.load = Some(*load);
                }
            }
        }
        sort_gpus(&mut gpus);
        (gpus, gpu_procs)
    }

    #[cfg(windows)]
    fn gpus(&mut self, _now: f64, proc_gpu: bool) -> (Vec<Gpu>, HashMap<u32, GpuUse>) {
        let (mut gpu_procs, adapters) =
            reads::read("Windows graphics counters", || self.os.gpu_counters()).unwrap_or_default();
        let mut gpus = nvidia::gpus();
        if !adapters.is_empty() {
            let others = self.os.other_gpus(&gpus, &adapters);
            gpus.extend(others);
        }
        if proc_gpu && gpus.iter().any(|g| g.vendor == "NVIDIA") {
            // the counters already have every GPU's load; NVIDIA's VRAM is the real one
            for (pid, v) in nvidia::processes() {
                let p = gpu_procs.entry(pid).or_default();
                p.vram = p.vram.max(v.vram);
            }
        }
        sort_gpus(&mut gpus);
        (gpus, gpu_procs)
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn gpus(&mut self, _now: f64, proc_gpu: bool) -> (Vec<Gpu>, HashMap<u32, GpuUse>) {
        let mut gpus = nvidia::gpus();
        let procs = if proc_gpu { nvidia::processes() } else { HashMap::new() };
        sort_gpus(&mut gpus);
        (gpus, procs)
    }
}

/// The graphics card first, the built-in one after it, the most VRAM first.
fn sort_gpus(gpus: &mut [Gpu]) {
    gpus.sort_by_key(|g| (g.integrated, std::cmp::Reverse(g.vram_total.unwrap_or(0))));
}

/// The CPU's temperature from the sensors: the package or die reading of the first CPU chip found.
pub fn cpu_temp(sensors: &[Sensor]) -> Option<f64> {
    for chip in ["k10temp", "zenpower", "coretemp", "cpu_thermal", "acpitz"] {
        let named: Vec<f64> = sensors
            .iter()
            .filter(|s| {
                s.group == chip && {
                    let l = s.label.to_lowercase();
                    matches!(l.as_str(), "tctl" | "tdie" | "package id 0" | "cpu" | "") || l == chip
                }
            })
            .map(|s| s.temp)
            .collect();
        let temps = if named.is_empty() {
            sensors.iter().filter(|s| s.group == chip).map(|s| s.temp).collect()
        } else {
            named
        };
        if let Some(max) = temps.into_iter().reduce(f64::max) {
            return Some(max);
        }
    }
    None
}

fn cpu_name() -> String {
    #[cfg(target_os = "linux")]
    return crate::linux::cpu_name();
    #[cfg(windows)]
    return crate::windows::cpu_name();
    #[cfg(not(any(target_os = "linux", windows)))]
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::GIB;

    fn sensor(group: &str, label: &str, temp: f64) -> Sensor {
        Sensor { group: group.into(), label: label.into(), temp }
    }

    #[test]
    fn cpu_temperature_like_python() {
        let s = vec![
            sensor("nvme", "Composite", 45.0),
            sensor("k10temp", "Tccd1", 70.0),
            sensor("k10temp", "Tctl", 61.0),
        ];
        assert_eq!(cpu_temp(&s), Some(61.0), "Tctl before the chiplets");
        let s = vec![sensor("coretemp", "Core 0", 50.0), sensor("coretemp", "Core 1", 52.0)];
        assert_eq!(cpu_temp(&s), Some(52.0), "no package reading: the hottest core");
        let s = vec![sensor("acpitz", "acpitz", 40.0)];
        assert_eq!(cpu_temp(&s), Some(40.0));
        assert_eq!(cpu_temp(&[sensor("nvme", "Composite", 45.0)]), None);
    }

    #[test]
    fn graphics_card_first() {
        let card = |id: &str, integrated: bool, vram: u64| Gpu {
            id: id.into(),
            integrated,
            vram_total: Some(vram),
            ..Gpu::default()
        };
        let mut g =
            vec![card("apu", true, GIB / 2), card("small", false, 4 * GIB), card("big", false, 16 * GIB)];
        sort_gpus(&mut g);
        let ids: Vec<&str> = g.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["big", "small", "apu"]);
    }

    #[test]
    fn samples_this_computer() {
        let mut s = Sampler::new();
        let first = s.sample(true, true);
        assert_eq!(first.dt, 0.0);
        assert!(first.mem.total > 0);
        let procs = first.procs.as_ref().expect("asked for processes");
        assert!(procs.iter().any(|p| p.pid == std::process::id()));
        assert_eq!(first.system.procs, Some(procs.len()));
        std::thread::sleep(std::time::Duration::from_millis(50));
        let second = s.sample(false, false);
        assert!(second.dt > 0.0);
        assert!(second.procs.is_none());
        assert!(second.system.procs.is_some_and(|n| n > 0));
        assert!(!s.uses_nvml() || !second.gpus.is_empty());
    }
}
