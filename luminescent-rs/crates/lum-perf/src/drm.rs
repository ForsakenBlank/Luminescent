//! Linux GPUs that are not NVIDIA's: what `/sys/class/drm` and hwmon report for each card, and each process's
//! share from the DRM fdinfo the kernel keeps for every open GPU file. That works for amdgpu, i915, xe and most
//! other open drivers.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::linux::{read_num, read_string};
use crate::sample::{GIB, Gpu, GpuUse, MIB};

pub(crate) fn vendor_name(id: &str) -> Option<&'static str> {
    match id {
        "0x1002" => Some("AMD"),
        "0x10de" => Some("NVIDIA"),
        "0x8086" => Some("Intel"),
        _ => None,
    }
}

/// `Raphael [Radeon 610M]` for 0x1002 0x164e, from the system's pci.ids.
pub(crate) fn pci_name(vendor: &str, device: &str) -> String {
    let vendor = vendor.to_lowercase().replace("0x", "");
    let device = device.to_lowercase().replace("0x", "");
    for path in ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids"] {
        if let Ok(bytes) = std::fs::read(path) {
            return find_pci_name(&String::from_utf8_lossy(&bytes), &vendor, &device);
        }
    }
    String::new()
}

pub(crate) fn find_pci_name(ids: &str, vendor: &str, device: &str) -> String {
    let mut in_vendor = false;
    for line in ids.lines() {
        if !line.starts_with('\t') && !line.starts_with('#') {
            in_vendor = line.get(..4).is_some_and(|v| v.eq_ignore_ascii_case(vendor));
        } else if in_vendor
            && line.starts_with('\t')
            && !line.starts_with("\t\t")
            && line.get(1..5).is_some_and(|d| d.eq_ignore_ascii_case(device))
        {
            return line.get(5..).unwrap_or("").trim().to_owned();
        }
    }
    String::new()
}

/// What does not change about a card, read once.
#[derive(Debug, Clone)]
pub(crate) struct Card {
    pub card: String,
    pub dir: PathBuf,
    pub pci: String,
    pub driver: String,
    pub vendor: String,
    pub name: String,
    pub hwmon: Option<PathBuf>,
}

fn basename_of_link(path: &Path) -> String {
    std::fs::canonicalize(path)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

/// Every card in `/sys/class/drm` that is not driven by nvidia (NVML does those).
pub(crate) fn cards() -> Vec<Card> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().is_some_and(|n| {
                let n = n.to_string_lossy();
                n.strip_prefix("card").is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
            })
        })
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for card in dirs {
        let dev = card.join("device");
        let driver = basename_of_link(&dev.join("driver"));
        if driver.is_empty() || driver == "nvidia" {
            continue;
        }
        let vendor_id = read_string(&dev.join("vendor").to_string_lossy());
        let device_id = read_string(&dev.join("device").to_string_lossy());
        let vendor = vendor_name(&vendor_id).map(str::to_owned).unwrap_or_else(|| driver.clone());
        let name = match pci_name(&vendor_id, &device_id) {
            n if n.is_empty() => format!("{vendor} GPU"),
            n => n,
        };
        let mut hwmons: Vec<PathBuf> =
            std::fs::read_dir(dev.join("hwmon")).into_iter().flatten().flatten().map(|e| e.path()).collect();
        hwmons.sort();
        out.push(Card {
            card: card.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            pci: basename_of_link(&dev),
            driver,
            vendor,
            name,
            hwmon: hwmons.into_iter().next(),
            dir: card,
        });
    }
    out
}

fn num(path: &Path) -> Option<i64> {
    read_num(&path.to_string_lossy())
}

/// The card as it is now.
pub(crate) fn read_card(c: &Card) -> Gpu {
    let dev = c.dir.join("device");
    let mut g = Gpu {
        id: format!("drm:{}", c.pci),
        pci: c.pci.clone(),
        driver: c.driver.clone(),
        vendor: c.vendor.clone(),
        name: c.name.clone(),
        card: c.card.clone(),
        ..Gpu::default()
    };
    g.load = num(&dev.join("gpu_busy_percent")).map(|v| v as f64);
    if let (Some(used), Some(total)) =
        (num(&dev.join("mem_info_vram_used")), num(&dev.join("mem_info_vram_total")))
        && total > 0
    {
        g.vram_used = Some(used.max(0) as u64);
        g.vram_total = Some(total as u64);
    }
    g.encoder = num(&dev.join("vcn_busy_percent")).map(|v| v as f64);
    if let Some(hw) = &c.hwmon {
        g.temp = num(&hw.join("temp1_input")).map(|t| t as f64 / 1000.0);
        g.power =
            ["power1_average", "power1_input"].iter().find_map(|f| num(&hw.join(f))).map(|p| p as f64 / 1e6);
        g.power_limit = num(&hw.join("power1_cap")).filter(|c| *c > 0).map(|c| c as f64 / 1e6);
        g.clock = num(&hw.join("freq1_input")).map(|f| f as f64 / 1e6);
        g.mem_clock = num(&hw.join("freq2_input")).map(|f| f as f64 / 1e6);
        if let (Some(rpm), Some(max)) = (num(&hw.join("fan1_input")), num(&hw.join("fan1_max")))
            && max > 0
        {
            g.fan = Some(100.0 * rpm as f64 / max as f64);
        }
    }
    if g.clock.is_none() {
        // Intel
        g.clock = ["gt_act_freq_mhz", "gt_cur_freq_mhz", "gt/gt0/rps_act_freq_mhz"]
            .iter()
            .find_map(|f| num(&c.dir.join(f)))
            .map(|f| f as f64);
    }
    g.integrated = is_integrated(&g.driver, g.vram_total);
    g
}

/// An APU's "VRAM" is a small slice of the RAM: it is the built-in GPU, not the graphics card.
pub(crate) fn is_integrated(driver: &str, vram_total: Option<u64>) -> bool {
    let total = vram_total.unwrap_or(0);
    (matches!(driver, "i915" | "xe") && total <= 2 * GIB) || vram_total.is_some_and(|t| t < GIB * 3 / 2)
}

/// The keys of one fdinfo file that matter: the client, its engine time in nanoseconds and its VRAM.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Client {
    pub pdev: String,
    pub id: String,
    pub ns: u64,
    pub vram: u64,
}

pub(crate) fn parse_fdinfo(text: &str) -> Option<Client> {
    let mut kv: HashMap<&str, &str> = HashMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':') {
            kv.insert(k.trim(), v.trim());
        }
    }
    let id = kv.get("drm-client-id")?;
    let ns = ["drm-engine-gfx", "drm-engine-render", "drm-engine-rcs"]
        .iter()
        .filter_map(|k| kv.get(k)?.split_ascii_whitespace().next()?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    let vram = ["drm-memory-vram", "drm-resident-vram0", "drm-total-vram0"]
        .iter()
        .find_map(|k| kv.get(k))
        .and_then(|v| {
            let mut parts = v.split_ascii_whitespace();
            let n: u64 = parts.next()?.parse().ok()?;
            let mult = match parts.next() {
                Some("KiB") => 1024,
                Some("MiB") => MIB,
                Some("GiB") => GIB,
                _ => 1,
            };
            Some(n * mult)
        })
        .unwrap_or(0);
    Some(Client {
        pdev: kv.get("drm-pdev").copied().unwrap_or("").to_owned(),
        id: (*id).to_owned(),
        ns,
        vram,
    })
}

/// Turns the engine nanoseconds of every open GPU file into a load per process.
#[derive(Default)]
pub(crate) struct Clients {
    prev: HashMap<(String, String), (u64, f64)>,
    /// pid -> (checked at, its file descriptors on /dev/dri)
    fds: HashMap<u32, (f64, Vec<u32>)>,
}

impl Clients {
    fn drm_fds(&mut self, pid: u32, now: f64) -> Vec<u32> {
        if let Some((at, fds)) = self.fds.get(&pid)
            && now - at < 10.0
        {
            return fds.clone();
        }
        let dir = format!("/proc/{pid}/fd");
        let found: Vec<u32> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| std::fs::read_link(e.path()).is_ok_and(|t| t.starts_with("/dev/dri/")))
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect();
        self.fds.insert(pid, (now, found.clone()));
        found
    }

    /// Each process's GPU and VRAM, and every card's total load by PCI address, for the processes given.
    pub fn read(&mut self, pids: &[u32], now: f64) -> (HashMap<u32, GpuUse>, HashMap<String, f64>) {
        let mut seen = HashSet::new();
        let mut procs: HashMap<u32, GpuUse> = HashMap::new();
        let mut per_card: HashMap<String, f64> = HashMap::new();
        for &pid in pids {
            for fd in self.drm_fds(pid, now) {
                let text = read_string(&format!("/proc/{pid}/fdinfo/{fd}"));
                let Some(client) = parse_fdinfo(&text) else { continue };
                let key = (client.pdev.clone(), client.id.clone());
                if !seen.insert(key.clone()) {
                    continue;
                }
                let load = match self.prev.get(&key) {
                    Some(&(ns, at)) if now > at && client.ns >= ns => {
                        (100.0 * (client.ns - ns) as f64 / ((now - at) * 1e9)).min(100.0)
                    }
                    _ => 0.0,
                };
                self.prev.insert(key, (client.ns, now));
                let p = procs.entry(pid).or_default();
                p.gpu = (p.gpu + load).min(100.0);
                p.vram += client.vram;
                *per_card.entry(client.pdev).or_default() += load;
            }
        }
        self.prev.retain(|k, _| seen.contains(k));
        let alive: HashSet<u32> = pids.iter().copied().collect();
        self.fds.retain(|pid, _| alive.contains(pid));
        (procs, per_card.into_iter().map(|(k, v)| (k, v.min(100.0))).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pci_names_from_the_ids_file() {
        let ids = "# comment\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t164e  Raphael [Radeon 610M]\n\
                   \t\t1002 164e  sub\n10de  NVIDIA Corporation\n\t2684  AD102 [GeForce RTX 4090]\n";
        assert_eq!(find_pci_name(ids, "1002", "164e"), "Raphael [Radeon 610M]");
        assert_eq!(find_pci_name(ids, "10de", "2684"), "AD102 [GeForce RTX 4090]");
        assert_eq!(find_pci_name(ids, "10de", "164e"), "");
    }

    #[test]
    fn fdinfo_amd_and_intel() {
        let amd = "pos: 0\ndrm-driver: amdgpu\ndrm-pdev: 0000:03:00.0\ndrm-client-id: 42\n\
                   drm-engine-gfx: 1500000 ns\ndrm-engine-compute: 99999999 ns\ndrm-memory-vram: 2048 KiB\n";
        assert_eq!(
            parse_fdinfo(amd),
            Some(Client { pdev: "0000:03:00.0".into(), id: "42".into(), ns: 1_500_000, vram: 2 * MIB })
        );
        let intel = "drm-driver: i915\ndrm-pdev: 0000:00:02.0\ndrm-client-id: 7\ndrm-engine-render: 300 ns\n";
        assert_eq!(parse_fdinfo(intel).map(|c| (c.ns, c.vram)), Some((300, 0)));
        assert_eq!(parse_fdinfo("pos: 0\nflags: 2\n"), None);
    }

    #[test]
    fn integrated_cards() {
        assert!(is_integrated("amdgpu", Some(512 * MIB)));
        assert!(!is_integrated("amdgpu", Some(16 * GIB)));
        assert!(is_integrated("i915", None));
        assert!(!is_integrated("amdgpu", None));
        assert!(!is_integrated("xe", Some(8 * GIB)));
    }
}
