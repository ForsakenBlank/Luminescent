//! Windows' own performance counters (PDH): `\GPU Engine` and `\GPU Process Memory` give every GPU's load and
//! each process's share whatever the make, `\GPU Adapter Memory` the VRAM in use, and `\PhysicalDisk(_Total)` the
//! disks' reads and writes.

use std::collections::HashMap;

use crate::sample::{GIB, Gpu};

#[cfg(windows)]
pub(crate) use query::Pdh;

/// What one adapter (by its LUID) is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Adapter {
    pub load: f64,
    pub vram_used: Option<u64>,
}

#[cfg(windows)]
#[derive(Debug, Default)]
pub(crate) struct Reading {
    pub procs: HashMap<u32, crate::sample::GpuUse>,
    pub adapters: HashMap<String, Adapter>,
    pub disk: (f64, f64),
}

/// The GPUs that are not NVIDIA's, from the counters' adapters and the display adapters Windows knows
/// (`known`: their names and VRAM). The adapters with VRAM in use are real ones; the NVIDIA one is already
/// counted.
pub(crate) fn other_gpus(
    nvidia: &[Gpu],
    adapters: &HashMap<String, Adapter>,
    known: &[(String, Option<u64>)],
) -> Vec<Gpu> {
    let others: Vec<&(String, Option<u64>)> =
        known.iter().filter(|(name, _)| !name.to_lowercase().contains("nvidia")).collect();
    let mut luids: Vec<(&String, &Adapter)> = adapters.iter().collect();
    luids.sort_by(|a, b| b.1.vram_used.unwrap_or(0).cmp(&a.1.vram_used.unwrap_or(0)).then(a.0.cmp(b.0)));
    if !nvidia.is_empty() && luids.len() > others.len() {
        luids.remove(0);
    }
    luids
        .into_iter()
        .take(others.len().max(1))
        .enumerate()
        .map(|(i, (luid, a))| {
            let (name, total) = others.get(i).map_or(("GPU".to_owned(), None), |(n, t)| (n.clone(), *t));
            let total = total.filter(|t| *t > 0);
            Gpu {
                id: format!("win:{luid}"),
                vendor: name.split_whitespace().next().unwrap_or("").to_owned(),
                driver: "windows".to_owned(),
                load: Some(a.load),
                vram_used: a.vram_used,
                vram_total: total,
                integrated: total.is_some_and(|t| t < GIB * 3 / 2) || name.contains("Intel"),
                name,
                ..Gpu::default()
            }
        })
        .collect()
}

/// A display adapter's VRAM from the registry: `HardwareInformation.qwMemorySize` is eight bytes, the older
/// `HardwareInformation.MemorySize` four (or a number).
pub(crate) fn memory_size(bytes: &[u8]) -> Option<u64> {
    match bytes.len() {
        8 => Some(u64::from_le_bytes(bytes.try_into().ok()?)),
        4 => Some(u64::from(u32::from_le_bytes(bytes.try_into().ok()?))),
        _ => None,
    }
}

#[cfg(windows)]
mod query {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::System::Performance::{
        PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
        PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
        PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    };

    use super::{Reading, parse_engine, parse_luid, parse_pid_luid};

    /// Values over 100 are not cut to 100 (a GPU engine's share can be).
    const PDH_FMT_NOCAP100: u32 = 0x8000;

    /// The counters' instances are fixed when they are added, so the query is made again now and then to see new
    /// processes.
    const REOPEN_EVERY: Duration = Duration::from_secs(60);

    const ENGINE: usize = 0;
    const PROC_MEM: usize = 1;
    const ADAPTER_MEM: usize = 2;
    const DISK_READ: usize = 3;
    const DISK_WRITE: usize = 4;

    const COUNTERS: [&str; 5] = [
        r"\GPU Engine(*)\Utilization Percentage",
        r"\GPU Process Memory(*)\Dedicated Usage",
        r"\GPU Adapter Memory(*)\Dedicated Usage",
        r"\PhysicalDisk(_Total)\Disk Read Bytes/sec",
        r"\PhysicalDisk(_Total)\Disk Write Bytes/sec",
    ];

    pub(crate) struct Pdh {
        query: PDH_HQUERY,
        counters: [PDH_HCOUNTER; 5],
        opened: Option<Instant>,
        buf: Vec<u64>,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Reads a nul-terminated UTF-16 string.
    ///
    /// # Safety
    /// `p` must be null or point at a nul-terminated string.
    unsafe fn from_wide(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut len = 0;
        // SAFETY: the caller promises a terminating nul.
        while unsafe { *p.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: `len` u16s were just read.
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
    }

    impl Pdh {
        pub fn new() -> Pdh {
            Pdh {
                query: std::ptr::null_mut(),
                counters: [std::ptr::null_mut(); 5],
                opened: None,
                buf: Vec::new(),
            }
        }

        fn close(&mut self) {
            if !self.query.is_null() {
                // SAFETY: a query this struct opened and closes once.
                unsafe { PdhCloseQuery(self.query) };
            }
            self.query = std::ptr::null_mut();
            self.counters = [std::ptr::null_mut(); 5];
            self.opened = None;
        }

        fn open(&mut self) -> Result<(), String> {
            self.close();
            let mut q: PDH_HQUERY = std::ptr::null_mut();
            // SAFETY: a null data source means live counters; q is filled in.
            let r = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut q) };
            if r != 0 {
                return Err(format!("PdhOpenQuery failed ({r:#x})"));
            }
            self.query = q;
            for (i, path) in COUNTERS.iter().enumerate() {
                let path = wide(path);
                let mut h: PDH_HCOUNTER = std::ptr::null_mut();
                // SAFETY: a valid query and a nul-terminated path; a counter the system lacks just fails.
                if unsafe { PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut h) } == 0 {
                    self.counters[i] = h;
                }
            }
            // rates need two collections: the first one only learns where the counters are
            // SAFETY: a valid query.
            unsafe { PdhCollectQueryData(q) };
            self.opened = Some(Instant::now());
            std::thread::sleep(Duration::from_millis(250));
            Ok(())
        }

        /// Every instance of one counter with its value.
        fn array(&mut self, which: usize) -> Vec<(String, f64)> {
            let h = self.counters[which];
            if h.is_null() {
                return Vec::new();
            }
            let (mut size, mut count) = (0u32, 0u32);
            let format = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100;
            // SAFETY: asking for the size with no buffer.
            let r = unsafe {
                PdhGetFormattedCounterArrayW(h, format, &mut size, &mut count, std::ptr::null_mut())
            };
            if r != PDH_MORE_DATA || size == 0 {
                return Vec::new();
            }
            self.buf.clear();
            self.buf.resize((size as usize).div_ceil(8), 0);
            let items = self.buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            // SAFETY: the buffer is at least `size` bytes and 8-byte aligned.
            if unsafe { PdhGetFormattedCounterArrayW(h, format, &mut size, &mut count, items) } != 0 {
                return Vec::new();
            }
            (0..count as usize)
                .filter_map(|i| {
                    // SAFETY: the call wrote `count` items at the start of the buffer.
                    let item = unsafe { &*items.add(i) };
                    let ok = matches!(item.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA);
                    // SAFETY: PDH_FMT_DOUBLE fills the double; the name points into the same buffer.
                    ok.then(|| unsafe { (from_wide(item.szName), item.FmtValue.Anonymous.doubleValue) })
                })
                .collect()
        }

        pub fn read(&mut self) -> Result<Reading, String> {
            if self.query.is_null() || self.opened.is_none_or(|t| t.elapsed() > REOPEN_EVERY) {
                self.open()?;
            }
            // SAFETY: a valid query.
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return Ok(Reading::default());
            }
            let mut out = Reading::default();
            // (luid, engine type) -> percent added up over the processes
            let mut engines: HashMap<(String, String), f64> = HashMap::new();
            for (name, value) in self.array(ENGINE) {
                let Some((pid, luid, kind)) = parse_engine(&name) else { continue };
                *engines.entry((luid, kind.clone())).or_default() += value;
                if matches!(kind.as_str(), "3D" | "Compute_0" | "Compute_1" | "Graphics_1" | "Cuda") {
                    let p = out.procs.entry(pid).or_default();
                    p.gpu = (p.gpu + value).min(100.0);
                }
            }
            for (name, value) in self.array(PROC_MEM) {
                if let Some((pid, _)) = parse_pid_luid(&name) {
                    out.procs.entry(pid).or_default().vram += value.max(0.0) as u64;
                }
            }
            for ((luid, _), value) in engines {
                let a = out.adapters.entry(luid).or_default();
                // the busiest engine, as Task Manager shows it
                a.load = a.load.max(value.min(100.0));
            }
            for (name, value) in self.array(ADAPTER_MEM) {
                if let Some(luid) = parse_luid(&name) {
                    out.adapters.entry(luid).or_default().vram_used = Some(value.max(0.0) as u64);
                }
            }
            let first = |v: Vec<(String, f64)>| v.first().map_or(0.0, |(_, x)| x.max(0.0));
            out.disk = (first(self.array(DISK_READ)), first(self.array(DISK_WRITE)));
            Ok(out)
        }
    }

    impl Drop for Pdh {
        fn drop(&mut self) {
            self.close();
        }
    }
}

/// `0x00000000_0x0000d1e2` from the start of `text`, lower-cased, and what follows it.
fn take_luid(text: &str) -> Option<(String, &str)> {
    let mut parts = text.splitn(3, '_');
    let (hi, lo) = (parts.next()?, parts.next()?);
    if !hi.starts_with("0x") || !lo.starts_with("0x") {
        return None;
    }
    let lo_hex: String = lo[2..].chars().take_while(char::is_ascii_hexdigit).collect();
    let rest = &text[hi.len() + 1 + 2 + lo_hex.len()..];
    Some((format!("{hi}_0x{lo_hex}").to_lowercase(), rest))
}

/// `pid_1234_luid_0x..._0x..._phys_0_eng_0_engtype_3D` → (1234, luid, "3D").
pub(crate) fn parse_engine(name: &str) -> Option<(u32, String, String)> {
    let (pid, luid) = parse_pid_luid(name)?;
    let kind = name.split_once("_engtype_")?.1;
    Some((pid, luid, kind.to_owned()))
}

/// `pid_1234_luid_0x..._0x...` at the start of an instance name.
pub(crate) fn parse_pid_luid(name: &str) -> Option<(u32, String)> {
    let rest = name.strip_prefix("pid_")?;
    let (pid, rest) = rest.split_once("_luid_")?;
    Some((pid.parse().ok()?, take_luid(rest)?.0))
}

/// `luid_0x..._0x..._phys_0` → the LUID.
pub(crate) fn parse_luid(name: &str) -> Option<String> {
    Some(take_luid(name.strip_prefix("luid_")?)?.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_names() {
        let e = "pid_1234_luid_0x00000000_0x0000D1E2_phys_0_eng_3_engtype_Compute_0";
        assert_eq!(parse_engine(e), Some((1234, "0x00000000_0x0000d1e2".into(), "Compute_0".into())));
        assert_eq!(
            parse_pid_luid("pid_7_luid_0x00000000_0x0000ABCD_phys_0"),
            Some((7, "0x00000000_0x0000abcd".into()))
        );
        assert_eq!(parse_luid("luid_0x00000000_0x0000ABCD_phys_0"), Some("0x00000000_0x0000abcd".into()));
        assert_eq!(parse_engine("_Total"), None);
    }

    #[test]
    fn other_gpus_beside_nvidia() {
        let a = |load: f64, vram: u64| Adapter { load, vram_used: Some(vram) };
        let adapters: HashMap<String, Adapter> = [
            ("l1".to_owned(), a(40.0, 6 * GIB)),
            ("l2".to_owned(), a(5.0, GIB / 4)),
            ("l3".to_owned(), a(0.0, 0)),
        ]
        .into();
        let known = vec![
            ("NVIDIA GeForce RTX 3070".to_owned(), Some(8 * GIB)),
            ("AMD Radeon(TM) Graphics".to_owned(), Some(GIB / 2)),
        ];
        let nv = vec![Gpu { vendor: "NVIDIA".into(), ..Gpu::default() }];
        let got = other_gpus(&nv, &adapters, &known);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].id.as_str(), got[0].vendor.as_str(), got[0].load), ("win:l2", "AMD", Some(5.0)));
        assert!(got[0].integrated);
        let alone = other_gpus(&[], &adapters, &[("Intel(R) UHD Graphics".to_owned(), None)]);
        assert_eq!(alone.len(), 1);
        assert_eq!(alone[0].id, "win:l1");
        assert!(alone[0].integrated, "Intel is the built-in one");
        let unknown = other_gpus(&[], &adapters, &[]);
        assert_eq!(unknown[0].name, "GPU");
        assert_eq!(memory_size(&[0, 0, 0, 0, 2, 0, 0, 0]), Some(8 * GIB));
        assert_eq!(memory_size(&[0, 0, 0, 0x40]), Some(GIB));
        assert_eq!(memory_size(&[1]), None);
    }
}
