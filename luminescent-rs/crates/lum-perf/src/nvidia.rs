//! NVIDIA cards through NVML (the library the driver ships), on Linux and Windows. Only when NVML can not be
//! loaded but `nvidia-smi` is there does the sampler ask that program, as the Python app always did.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::enums::device::UsedGpuMemory;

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

pub(crate) struct Nvidia {
    nvml: Option<Nvml>,
    smi: Option<PathBuf>,
    last_seen: HashMap<u32, u64>,
}

impl Nvidia {
    pub fn new() -> Nvidia {
        match Nvml::init() {
            Ok(nvml) => Nvidia { nvml: Some(nvml), smi: None, last_seen: HashMap::new() },
            Err(e) => {
                let smi = find_program("nvidia-smi");
                if smi.is_some() {
                    tracing::info!("NVML could not be loaded ({e}); asking nvidia-smi instead");
                }
                Nvidia { nvml: None, smi, last_seen: HashMap::new() }
            }
        }
    }

    pub fn uses_nvml(&self) -> bool {
        self.nvml.is_some()
    }

    pub fn gpus(&mut self) -> Vec<Gpu> {
        if let Some(nvml) = &self.nvml {
            return nvml_gpus(nvml);
        }
        let Some(smi) = &self.smi else { return Vec::new() };
        let query = format!("--query-gpu={SMI_FIELDS}");
        run(smi, &[&query, "--format=csv,noheader,nounits"], Duration::from_secs(4))
            .map(|out| parse_smi_gpus(&out))
            .unwrap_or_default()
    }

    pub fn processes(&mut self) -> HashMap<u32, GpuUse> {
        if let Some(nvml) = &self.nvml {
            return nvml_processes(nvml, &mut self.last_seen);
        }
        let Some(smi) = &self.smi else { return HashMap::new() };
        run(smi, &["pmon", "-c", "1", "-s", "um"], Duration::from_secs(5))
            .map(|o| parse_pmon(&o))
            .unwrap_or_default()
    }
}

fn nvml_gpus(nvml: &Nvml) -> Vec<Gpu> {
    let count = nvml.device_count().unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..count {
        let Ok(dev) = nvml.device_by_index(i) else { continue };
        let index = dev.index().unwrap_or(i);
        let bus = dev.pci_info().map(|p| p.bus_id.to_lowercase()).unwrap_or_default();
        let mem = dev.memory_info().ok();
        out.push(Gpu {
            id: format!("nv:{index}"),
            index: Some(index),
            pci: bus[bus.len().saturating_sub(12)..].to_owned(),
            vendor: "NVIDIA".to_owned(),
            driver: "nvidia".to_owned(),
            name: dev.name().unwrap_or_else(|_| "NVIDIA GPU".to_owned()),
            load: dev.utilization_rates().ok().map(|u| f64::from(u.gpu)),
            vram_used: mem.as_ref().map(|m| m.used),
            vram_total: mem.as_ref().map(|m| m.total),
            temp: dev.temperature(TemperatureSensor::Gpu).ok().map(f64::from),
            power: dev.power_usage().ok().map(|mw| f64::from(mw) / 1000.0),
            power_limit: dev.enforced_power_limit().ok().map(|mw| f64::from(mw) / 1000.0),
            clock: dev.clock_info(Clock::Graphics).ok().map(f64::from),
            mem_clock: dev.clock_info(Clock::Memory).ok().map(f64::from),
            fan: dev.fan_speed(0).ok().map(f64::from),
            encoder: dev.encoder_utilization().ok().map(|e| f64::from(e.utilization)),
            ..Gpu::default()
        });
    }
    out
}

fn nvml_processes(nvml: &Nvml, last_seen: &mut HashMap<u32, u64>) -> HashMap<u32, GpuUse> {
    let mut out: HashMap<u32, GpuUse> = HashMap::new();
    for i in 0..nvml.device_count().unwrap_or(0) {
        let Ok(dev) = nvml.device_by_index(i) else { continue };
        // the newest sample of each process since the last round (an error just means none)
        let mut newest: HashMap<u32, (u64, u32)> = HashMap::new();
        for s in dev.process_utilization_stats(last_seen.get(&i).copied()).unwrap_or_default() {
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
        let lists = [dev.running_graphics_processes(), dev.running_compute_processes()];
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
