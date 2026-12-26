//! NVIDIA cards through NVML (the library the driver ships), on Linux and Windows. Only when NVML can not be
//! loaded but `nvidia-smi` is there is that program asked, as the Python app always did. It uses the same
//! library, so it is no safer.
//!
//! One thread talks to the driver, one call at a time, each through [`reads::read`]: a driver
//! that is asked from several threads at once can lock up. Whoever wants something hands that thread a job and
//! waits, but not for ever: a driver that hangs then costs the graphics card's numbers and nothing else.

use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::enums::device::UsedGpuMemory;

use crate::reads;
use crate::sample::{Gpu, GpuUse, MIB};

/// A program on the PATH.
pub(crate) fn find_program(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() };
    std::env::split_paths(&std::env::var_os("PATH")?).map(|dir| dir.join(&exe)).find(|p| p.is_file())
}

/// Runs a program and returns what it printed, or `None` when it failed or took longer than `limit`.
pub(crate) fn run(program: &PathBuf, args: &[&str], limit: Duration) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up every second
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = String::new();
                if let Some(mut pipe) = child.stdout.take() {
                    use std::io::Read;
                    let _ = pipe.read_to_string(&mut out);
                }
                return status.success().then_some(out);
            }
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn smi_num(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() || text.starts_with('[') || text == "N/A" || text == "-" {
        return None;
    }
    text.parse().ok()
}

const SMI_FIELDS: &str = "index,name,pci.bus_id,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,\
                          power.limit,clocks.gr,clocks.mem,fan.speed,utilization.encoder";

/// The cards in `nvidia-smi --query-gpu` output.
pub(crate) fn parse_smi_gpus(text: &str) -> Vec<Gpu> {
    let width = SMI_FIELDS.split(',').count();
    text.trim()
        .lines()
        .filter_map(|line| {
            let v: Vec<&str> = line.split(',').map(str::trim).collect();
            if v.len() < width {
                return None;
            }
            let index: u32 = v[0].parse().ok()?;
            let bus = v[2].to_lowercase();
            Some(Gpu {
                id: format!("nv:{index}"),
                index: Some(index),
                pci: bus[bus.len().saturating_sub(12)..].to_owned(),
                vendor: "NVIDIA".to_owned(),
                driver: "nvidia".to_owned(),
                name: v[1].to_owned(),
                load: smi_num(v[3]),
                vram_used: smi_num(v[4]).map(|m| (m * MIB as f64) as u64),
                vram_total: smi_num(v[5]).map(|m| (m * MIB as f64) as u64),
                temp: smi_num(v[6]),
                power: smi_num(v[7]),
                power_limit: smi_num(v[8]),
                clock: smi_num(v[9]),
                mem_clock: smi_num(v[10]),
                fan: smi_num(v[11]),
                encoder: smi_num(v[12]),
                ..Gpu::default()
            })
        })
        .collect()
}

/// Each process's GPU (sm %) and VRAM from `nvidia-smi pmon -s um`, every GPU added up.
pub(crate) fn parse_pmon(text: &str) -> HashMap<u32, GpuUse> {
    let mut cols: Vec<&str> = Vec::new();
    let mut out: HashMap<u32, GpuUse> = HashMap::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix('#') {
            if head.contains("pid") && cols.is_empty() {
                cols = head.split_ascii_whitespace().collect();
            }
            continue;
        }
        let parts: Vec<&str> = line.split_ascii_whitespace().collect();
        if cols.is_empty() || parts.len() + 1 < cols.len() {
            continue;
        }
        let field = |name: &str| cols.iter().position(|c| *c == name).and_then(|i| parts.get(i).copied());
        let Some(pid) = field("pid").and_then(|p| p.parse::<u32>().ok()) else { continue };
        let sm = field("sm").and_then(smi_num).unwrap_or(0.0);
        let fb = field("fb").and_then(smi_num).unwrap_or(0.0);
        let p = out.entry(pid).or_default();
        p.gpu += sm;
        p.vram += (fb * MIB as f64) as u64;
    }
    out
}

type Job = Box<dyn FnOnce(&mut Driver) + Send>;

static DRIVER: Mutex<Option<Sender<Job>>> = Mutex::new(None);
/// The driver did not answer in time once; it is not asked again until the app restarts.
static STUCK: AtomicBool = AtomicBool::new(false);
static USES_NVML: AtomicBool = AtomicBool::new(false);

/// Loading a driver that was asleep takes a second or two.
const ANSWER: Duration = Duration::from_secs(10);
/// The thread lets go of the driver when nobody asked for this long, so the card can sleep.
const IDLE: Duration = Duration::from_secs(10);
/// Clocks, fan, video engine and power limit do not need to be asked for every round, nor do the apps.
const SLOW: Duration = Duration::from_secs(5);
const APPS: Duration = Duration::from_secs(3);

/// The driver stopped answering, and is left alone until the next start.
pub fn stuck() -> bool {
    STUCK.load(Ordering::Relaxed)
}

fn driver_lock() -> MutexGuard<'static, Option<Sender<Job>>> {
    DRIVER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs `job` on the driver's thread and waits for its answer. Never call it from the UI thread.
fn ask<T: Send + 'static>(job: impl FnOnce(&mut Driver) -> T + Send + 'static) -> Option<T> {
    if STUCK.load(Ordering::Relaxed) {
        return None;
    }
    let (answer, answered) = mpsc::channel();
    let job: Job = Box::new(move |driver| {
        let _ = answer.send(job(driver));
    });
    {
        let mut driver = driver_lock();
        // a thread that ended hands the job back
        let left = match driver.as_ref() {
            Some(to) => to.send(job).err().map(|e| e.0),
            None => Some(job),
        };
        if let Some(job) = left {
            let (to, jobs) = mpsc::channel::<Job>();
            let _ = to.send(job);
            let started = std::thread::Builder::new().name("lum-nvidia".into()).spawn(move || serve(&jobs));
            if let Err(e) = started {
                tracing::error!("the graphics card thread could not start: {e}");
                return None;
            }
            *driver = Some(to);
        }
    }
    match answered.recv_timeout(ANSWER) {
        Ok(v) => Some(v),
        Err(RecvTimeoutError::Timeout) => {
            STUCK.store(true, Ordering::Relaxed);
            tracing::error!("the NVIDIA driver did not answer; it is left alone until the next start");
            None
        }
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

fn serve(jobs: &Receiver<Job>) {
    let mut driver = Driver::default();
    loop {
        match jobs.recv_timeout(IDLE) {
            Ok(job) => job(&mut driver),
            Err(RecvTimeoutError::Disconnected) => return driver.stop(),
            Err(RecvTimeoutError::Timeout) => {
                let mut to = driver_lock();
                if let Ok(job) = jobs.try_recv() {
                    // it came in just as the wait ran out
                    drop(to);
                    job(&mut driver);
                    continue;
                }
                // still locked, so a new thread can not load the driver while this one lets go of it
                driver.stop();
                *to = None;
                return;
            }
        }
    }
}

/// Whether the cards were read through NVML (no `nvidia-smi` is ever started then).
pub(crate) fn uses_nvml() -> bool {
    USES_NVML.load(Ordering::Relaxed)
}

pub(crate) fn gpus() -> Vec<Gpu> {
    ask(Driver::gpus).unwrap_or_default()
}

/// Each process's share of the cards.
pub(crate) fn processes() -> HashMap<u32, GpuUse> {
    ask(Driver::processes).unwrap_or_default()
}

/// What the first card's power can be set to, and how it is set now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Power {
    /// Watts.
    pub min: i64,
    pub max: i64,
    pub now: Option<i64>,
    pub persistence: Option<bool>,
}

pub(crate) fn power() -> Option<Power> {
    ask(Driver::power)?
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn set_power_limit(watts: u32) -> Result<(), String> {
    ask(move |d| d.set_power_limit(watts)).unwrap_or_else(|| Err("the NVIDIA driver did not answer".into()))
}

#[derive(Default)]
struct Driver {
    started: bool,
    nvml: Option<Nvml>,
    smi: Option<PathBuf>,
    /// The cards with what does not change about them, and the last slow readings.
    cards: Option<Vec<Gpu>>,
    slow_at: Option<Instant>,
    apps: HashMap<u32, GpuUse>,
    apps_at: Option<Instant>,
    last_seen: HashMap<u32, u64>,
}

impl Driver {
    fn start(&mut self) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        // skipped is not the same as missing: nvidia-smi would only walk into the same call
        let Some(loaded) = reads::read("NVIDIA driver start", Nvml::init) else { return };
        match loaded {
            Ok(nvml) => {
                self.nvml = Some(nvml);
                USES_NVML.store(true, Ordering::Relaxed);
            }
            Err(e) => {
                self.smi = find_program("nvidia-smi");
                if self.smi.is_some() {
                    tracing::info!("NVML could not be loaded ({e}); asking nvidia-smi instead");
                }
            }
        }
    }

    /// Dropping NVML shuts it down, which is a driver call too. When that one is skipped it is never dropped.
    fn stop(&mut self) {
        if let Some(nvml) = self.nvml.take() {
            let nvml = ManuallyDrop::new(nvml);
            reads::read("NVIDIA driver stop", move || drop(ManuallyDrop::into_inner(nvml)));
        }
    }

    fn gpus(&mut self) -> Vec<Gpu> {
        self.start();
        if let Some(nvml) = &self.nvml {
            let slow = self.slow_at.is_none_or(|at| at.elapsed() >= SLOW);
            if slow {
                self.slow_at = Some(Instant::now());
            }
            let cards = self.cards.get_or_insert_with(|| {
                reads::read("NVIDIA card list", || nvml_cards(nvml)).unwrap_or_default()
            });
            for card in cards.iter_mut() {
                measure(nvml, card, slow);
            }
            return cards.clone();
        }
        let Some(smi) = &self.smi else { return Vec::new() };
        let query = format!("--query-gpu={SMI_FIELDS}");
        let limit = Duration::from_secs(4);
        reads::read("nvidia-smi cards", || run(smi, &[&query, "--format=csv,noheader,nounits"], limit))
            .flatten()
            .map(|out| parse_smi_gpus(&out))
            .unwrap_or_default()
    }

    fn processes(&mut self) -> HashMap<u32, GpuUse> {
        if self.apps_at.is_some_and(|at| at.elapsed() < APPS) {
            return self.apps.clone();
        }
        self.start();
        self.apps_at = Some(Instant::now());
        self.apps = if let Some(nvml) = &self.nvml {
            let count = self.cards.as_ref().map_or(0, Vec::len);
            nvml_processes(nvml, count, &mut self.last_seen)
        } else if let Some(smi) = &self.smi {
            let limit = Duration::from_secs(5);
            reads::read("nvidia-smi apps", || run(smi, &["pmon", "-c", "1", "-s", "um"], limit))
                .flatten()
                .map(|o| parse_pmon(&o))
                .unwrap_or_default()
        } else {
            HashMap::new()
        };
        self.apps.clone()
    }

    fn power(&mut self) -> Option<Power> {
        self.start();
        if let Some(nvml) = &self.nvml {
            return reads::read("NVIDIA power settings", || nvml_power(nvml)).flatten();
        }
        let smi = self.smi.as_ref()?;
        let args = [
            "--query-gpu=power.min_limit,power.max_limit,power.limit,persistence_mode",
            "--format=csv,noheader,nounits",
            "-i",
            "0",
        ];
        let out = reads::read("nvidia-smi power settings", || run(smi, &args, Duration::from_secs(5)))??;
        let parts: Vec<&str> = out.split(',').map(str::trim).collect();
        let num = |i: usize| parts.get(i).and_then(|p| p.parse::<f64>().ok()).map(|f| f as i64);
        let persistence = parts.get(3).map(|p| *p == "Enabled");
        Some(Power { min: num(0)?, max: num(1)?, now: num(2), persistence })
    }

    #[cfg(not(target_os = "linux"))]
    fn set_power_limit(&mut self, watts: u32) -> Result<(), String> {
        self.start();
        let nvml = self.nvml.as_ref().ok_or("NVML could not be loaded")?;
        reads::read("NVIDIA power limit change", || {
            let mut dev = nvml.device_by_index(0).map_err(|e| e.to_string())?;
            dev.set_power_management_limit(watts * 1000).map_err(|e| e.to_string())
        })
        .unwrap_or_else(|| Err("skipped, because a run ended in it".into()))
    }
}

/// Every card, with what does not change about it.
fn nvml_cards(nvml: &Nvml) -> Vec<Gpu> {
    (0..nvml.device_count().unwrap_or(0))
        .filter_map(|i| {
            let dev = nvml.device_by_index(i).ok()?;
            let bus = dev.pci_info().map(|p| p.bus_id.to_lowercase()).unwrap_or_default();
            Some(Gpu {
                id: format!("nv:{i}"),
                index: Some(i),
                pci: bus[bus.len().saturating_sub(12)..].to_owned(),
                vendor: "NVIDIA".to_owned(),
                driver: "nvidia".to_owned(),
                name: dev.name().unwrap_or_else(|_| "NVIDIA GPU".to_owned()),
                ..Gpu::default()
            })
        })
        .collect()
}

/// Reads one card into `card`. Each call has a name of its own, so a freeze points at the one that did it.
fn measure(nvml: &Nvml, card: &mut Gpu, slow: bool) {
    let Some(index) = card.index else { return };
    let Some(Ok(dev)) = reads::read("NVIDIA card handle", || nvml.device_by_index(index)) else { return };
    let load = reads::read("NVIDIA load", || dev.utilization_rates().ok()).flatten();
    card.load = load.map(|u| f64::from(u.gpu));
    let mem = reads::read("NVIDIA memory", || dev.memory_info().ok()).flatten();
    card.vram_used = mem.as_ref().map(|m| m.used);
    card.vram_total = mem.as_ref().map(|m| m.total);
    let temp = reads::read("NVIDIA temperature", || dev.temperature(TemperatureSensor::Gpu).ok()).flatten();
    card.temp = temp.map(f64::from);
    let power = reads::read("NVIDIA power draw", || dev.power_usage().ok()).flatten();
    card.power = power.map(|mw| f64::from(mw) / 1000.0);
    if !slow {
        return;
    }
    let limit = reads::read("NVIDIA power limit", || dev.enforced_power_limit().ok()).flatten();
    card.power_limit = limit.map(|mw| f64::from(mw) / 1000.0);
    let clock = reads::read("NVIDIA core clock", || dev.clock_info(Clock::Graphics).ok()).flatten();
    card.clock = clock.map(f64::from);
    let clock = reads::read("NVIDIA memory clock", || dev.clock_info(Clock::Memory).ok()).flatten();
    card.mem_clock = clock.map(f64::from);
    let fan = reads::read("NVIDIA fan", || dev.fan_speed(0).ok()).flatten();
    card.fan = fan.map(f64::from);
    let encoder = reads::read("NVIDIA video engine", || dev.encoder_utilization().ok()).flatten();
    card.encoder = encoder.map(|e| f64::from(e.utilization));
}

/// The limits and the state of the first card.
fn nvml_power(nvml: &Nvml) -> Option<Power> {
    let dev = nvml.device_by_index(0).ok()?;
    let limits = dev.power_management_limit_constraints().ok()?;
    // NVML only has persistence mode on Linux
    #[cfg(windows)]
    let persistence = None;
    #[cfg(not(windows))]
    let persistence = dev.is_in_persistent_mode().ok();
    Some(Power {
        min: i64::from(limits.min_limit / 1000),
        max: i64::from(limits.max_limit / 1000),
        now: dev.power_management_limit().ok().map(|mw| i64::from(mw / 1000)),
        persistence,
    })
}

fn nvml_processes(nvml: &Nvml, cards: usize, last_seen: &mut HashMap<u32, u64>) -> HashMap<u32, GpuUse> {
    let mut out: HashMap<u32, GpuUse> = HashMap::new();
    for i in 0..cards as u32 {
        let Some(Ok(dev)) = reads::read("NVIDIA card handle", || nvml.device_by_index(i)) else { continue };
        // the newest sample of each process since the last round (an error just means none)
        let mut newest: HashMap<u32, (u64, u32)> = HashMap::new();
        let since = last_seen.get(&i).copied();
        let stats = reads::read("NVIDIA load of each app", || dev.process_utilization_stats(since).ok());
        for s in stats.flatten().unwrap_or_default() {
            let e = newest.entry(s.pid).or_insert((s.timestamp, s.sm_util));
            if s.timestamp >= e.0 {
                *e = (s.timestamp, s.sm_util);
            }
        }
        if let Some(max) = newest.values().map(|(t, _)| *t).max() {
            last_seen.insert(i, max);
        }
        for (pid, (_, sm)) in newest {
            out.entry(pid).or_default().gpu += f64::from(sm);
        }
        let mut vram: HashMap<u32, u64> = HashMap::new();
        let lists = [
            reads::read("NVIDIA graphics apps", || dev.running_graphics_processes().ok()).flatten(),
            reads::read("NVIDIA compute apps", || dev.running_compute_processes().ok()).flatten(),
        ];
        for p in lists.into_iter().flatten().flatten() {
            if let UsedGpuMemory::Used(bytes) = p.used_gpu_memory {
                let e = vram.entry(p.pid).or_default();
                *e = (*e).max(bytes);
            }
        }
        for (pid, bytes) in vram {
            out.entry(pid).or_default().vram += bytes;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smi_query_output() {
        let out = "0, NVIDIA GeForce RTX 4070, 00000000:01:00.0, 37, 2048, 12282, 51, 45.20, 200.00, 2505, 10501, 30, 0\n\
                   1, Old card, 00000000:02:00.0, [N/A], 10, 4096, N/A, [Not Supported], N/A, 300, 400, -, 0\n\
                   broken line\n";
        let g = parse_smi_gpus(out);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].id, "nv:0");
        assert_eq!(g[0].pci, "0000:01:00.0");
        assert_eq!(g[0].load, Some(37.0));
        assert_eq!(g[0].vram_total, Some(12282 * MIB));
        assert_eq!(g[0].power, Some(45.2));
        assert_eq!((g[1].load, g[1].temp, g[1].fan), (None, None, None));
    }

    #[test]
    fn pmon_output() {
        let out = "# gpu         pid   type     sm    mem    enc    dec     fb   command\n\
                   # Idx           #    C/G      %      %      %      %     MB   name\n\
                   0        1234     G     12      3      -      -    256   Xorg\n\
                   0        5678     C      -      -      -      -    100   python\n\
                   1        1234     G      8      1      -      -     64   Xorg\n\
                   0           -     -      -      -      -      -      -   -\n";
        let p = parse_pmon(out);
        assert_eq!(p[&1234], GpuUse { gpu: 20.0, vram: 320 * MIB });
        assert_eq!(p[&5678], GpuUse { gpu: 0.0, vram: 100 * MIB });
        assert_eq!(p.len(), 2);
    }
}
