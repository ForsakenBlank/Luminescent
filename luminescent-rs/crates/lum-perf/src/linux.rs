//! Linux: everything straight from `/proc` and `/sys`, the files psutil reads, with the buffers kept between
//! samples so a round over 400 processes does not allocate much.

use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::sync::Arc;

use crate::names::display_name;
use crate::reads;
use crate::sample::{Battery, Cpu, Drive, GpuUse, Memory, Priority, Proc, ProcMeta, Sensor};

/// Reads a whole file into `buf`; false when it could not be read.
pub(crate) fn read_into(path: &str, buf: &mut Vec<u8>) -> bool {
    buf.clear();
    File::open(path).and_then(|mut f| f.read_to_end(buf)).is_ok()
}

pub(crate) fn read_string(path: &str) -> String {
    std::fs::read(path).map(|b| String::from_utf8_lossy(&b).trim().to_owned()).unwrap_or_default()
}

pub(crate) fn read_num(path: &str) -> Option<i64> {
    read_string(path).parse().ok()
}

fn str_of(buf: &[u8]) -> &str {
    std::str::from_utf8(buf).unwrap_or("")
}

/// `idle + iowait` and the total of one `cpu` line of `/proc/stat`. The guest times are already inside user and
/// nice, so they are left out of the total as psutil does.
pub(crate) fn parse_cpu_line(line: &str) -> Option<(u64, u64)> {
    let mut parts = line.split_ascii_whitespace();
    parts.next()?;
    let vals: Vec<u64> = parts.take(8).map_while(|p| p.parse().ok()).collect();
    if vals.len() < 4 {
        return None;
    }
    let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
    Some((idle, vals.iter().sum()))
}

fn busy_percent(old: (u64, u64), new: (u64, u64)) -> f64 {
    let d_total = new.1.saturating_sub(old.1);
    if d_total == 0 {
        return 0.0;
    }
    let d_idle = new.0.saturating_sub(old.0).min(d_total);
    100.0 * (d_total - d_idle) as f64 / d_total as f64
}

/// psutil's `percent`: one decimal.
fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// The fields of `/proc/meminfo` that matter, in bytes.
pub(crate) fn parse_meminfo(text: &str) -> Memory {
    let mut kb: HashMap<&str, u64> = HashMap::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(':')
            && let Some(n) = v.split_ascii_whitespace().next().and_then(|n| n.parse().ok())
        {
            kb.insert(k, n);
        }
    }
    let get = |k: &str| kb.get(k).copied().unwrap_or(0) * 1024;
    let total = get("MemTotal");
    let available = if kb.contains_key("MemAvailable") {
        get("MemAvailable")
    } else {
        get("MemFree") + get("Buffers") + get("Cached")
    };
    let used = total.saturating_sub(available);
    let swap_total = get("SwapTotal");
    Memory {
        used,
        total,
        available,
        cached: get("Cached") + get("SReclaimable") + get("Buffers"),
        percent: if total > 0 { round1(100.0 * used as f64 / total as f64) } else { 0.0 },
        swap_used: swap_total.saturating_sub(get("SwapFree")),
        swap_total,
    }
}

/// A process last looked at longer ago than this (seconds) starts afresh.
const STALE: f64 = 10.0;

/// The interfaces with hardware behind them. What goes through a VPN, a bridge or a container goes through one of
/// these as well, and was counted twice.
pub(crate) fn physical_interfaces() -> HashSet<String> {
    let entries = std::fs::read_dir("/sys/class/net").into_iter().flatten().flatten();
    entries
        .filter(|e| e.path().join("device").exists())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .collect()
}

/// Bytes received and sent (`/proc/net/dev`) on the interfaces in `count`, or on all but loopback when it is empty.
pub(crate) fn parse_net_dev(text: &str, count: &HashSet<String>) -> (u64, u64) {
    let (mut rx, mut tx) = (0, 0);
    for line in text.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else { continue };
        let parts: Vec<&str> = rest.split_ascii_whitespace().collect();
        let name = name.trim();
        if name == "lo" || parts.len() < 9 || !(count.is_empty() || count.contains(name)) {
            continue;
        }
        rx += parts[0].parse::<u64>().unwrap_or(0);
        tx += parts[8].parse::<u64>().unwrap_or(0);
    }
    (rx, tx)
}

/// Sectors read and written by the whole disks in `/proc/diskstats` (partitions would count twice).
pub(crate) fn parse_diskstats(text: &str, disks: &HashSet<String>) -> (u64, u64) {
    let (mut read, mut written) = (0, 0);
    for line in text.lines() {
        let parts: Vec<&str> = line.split_ascii_whitespace().collect();
        if parts.len() < 10 || !disks.contains(parts[2]) {
            continue;
        }
        read += parts[5].parse::<u64>().unwrap_or(0);
        written += parts[9].parse::<u64>().unwrap_or(0);
    }
    // diskstats counts in 512-byte sectors whatever the disk's own sector size
    (read * 512, written * 512)
}

/// `/proc/mounts` writes spaces and tabs in paths as octal escapes (`\040`).
fn unescape_mount(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && let Ok(v) = u8::from_str_radix(str_of(&bytes[i + 1..i + 4]), 8)
        {
            out.push(v);
            i += 4;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The mounts worth showing: real file systems, not snaps, boot or system folders, each device once.
pub(crate) fn parse_mounts(text: &str, real_fs: &HashSet<String>) -> Vec<(String, String, String)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_ascii_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let (device, mount, fs) = (unescape_mount(parts[0]), unescape_mount(parts[1]), parts[2]);
        let skip_fs = matches!(fs, "squashfs" | "tmpfs" | "devtmpfs" | "overlay" | "");
        let skip_mount =
            ["/snap", "/boot", "/var/lib", "/run", "/proc", "/sys"].iter().any(|p| mount.starts_with(p));
        if device.is_empty() || device == "none" || !real_fs.contains(fs) || skip_fs || skip_mount {
            continue;
        }
        if seen.insert(device.clone()) {
            out.push((device, mount, fs.to_owned()));
        }
    }
    out
}

/// The file systems that live on a device (`/proc/filesystems` lines without `nodev`), and zfs.
fn real_filesystems() -> HashSet<String> {
    let text = read_string("/proc/filesystems");
    let mut out: HashSet<String> = text
        .lines()
        .filter(|l| !l.starts_with("nodev"))
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect();
    if text.lines().any(|l| l.split_ascii_whitespace().nth(1) == Some("zfs")) {
        out.insert("zfs".to_owned());
    }
    out
}

fn disk_usage(mount: &str) -> Option<(u64, u64, f64)> {
    let path = CString::new(mount).ok()?;
    // SAFETY: statvfs only fills the zeroed struct and reads the nul-terminated path.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: as above, both pointers are valid for the call.
    if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let frsize = st.f_frsize as u64;
    let total = st.f_blocks as u64 * frsize;
    let used = (st.f_blocks as u64).saturating_sub(st.f_bfree as u64) * frsize;
    let avail = st.f_bavail as u64 * frsize;
    let percent = if used + avail > 0 { round1(100.0 * used as f64 / (used + avail) as f64) } else { 0.0 };
    Some((used, total, percent))
}

/// The status letter of `/proc/<pid>/stat` the way psutil names it.
fn status_name(c: u8) -> &'static str {
    match c {
        b'R' => "running",
        b'S' => "sleeping",
        b'D' => "disk-sleep",
        b'T' => "stopped",
        b't' => "tracing-stop",
        b'Z' => "zombie",
        b'X' | b'x' => "dead",
        b'K' => "wake-kill",
        b'W' => "waking",
        b'P' => "parked",
        b'I' => "idle",
        _ => "?",
    }
}

/// The parts of `/proc/<pid>/stat` the sampler uses.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stat {
    pub comm: String,
    pub state: u8,
    pub ppid: u32,
    pub ticks: u64,
    pub nice: i32,
    pub threads: u32,
    pub start: u64,
    pub rss_pages: u64,
}

/// The name sits in brackets and may hold spaces or brackets itself, so the fields start after the last `)`.
pub(crate) fn parse_stat(buf: &[u8]) -> Option<Stat> {
    let open = buf.iter().position(|b| *b == b'(')?;
    let close = buf.iter().rposition(|b| *b == b')')?;
    let comm = String::from_utf8_lossy(buf.get(open + 1..close)?).into_owned();
    let rest = str_of(buf.get(close + 1..)?);
    let f: Vec<&str> = rest.split_ascii_whitespace().take(22).collect();
    if f.len() < 22 {
        return None;
    }
    let num = |i: usize| f[i].parse::<u64>().ok();
    Some(Stat {
        comm,
        state: f[0].bytes().next().unwrap_or(b'?'),
        ppid: f[1].parse().ok()?,
        ticks: num(11)? + num(12)?,
        nice: f[16].parse().unwrap_or(0),
        threads: f[17].parse().unwrap_or(0),
        start: num(19)?,
        rss_pages: num(21).unwrap_or(0),
    })
}

/// `/proc/<pid>/cmdline`: arguments end in nul bytes; a program that rewrote its title may use spaces instead.
pub(crate) fn parse_cmdline(buf: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(buf);
    let text = text.as_ref();
    let (body, sep) = match text.strip_suffix('\0') {
        Some(body) => (body, '\0'),
        None if text.contains('\0') => (text, '\0'),
        None => (text, ' '),
    };
    if body.is_empty() {
        return Vec::new();
    }
    body.split(sep).map(str::to_owned).collect()
}

/// `read_bytes` and `write_bytes` from `/proc/<pid>/io`, added up.
fn parse_io(text: &str) -> Option<u64> {
    let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.trim().parse::<u64>().ok());
    Some(field("read_bytes:")? + field("write_bytes:")?)
}

fn parse_users(text: &str) -> HashMap<u32, String> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split(':');
            let name = f.next()?;
            let uid = f.nth(1)?.parse().ok()?;
            Some((uid, name.to_owned()))
        })
        .collect()
}

struct ProcState {
    start: u64,
    meta: Arc<ProcMeta>,
    ticks: u64,
    at: f64,
    io: Option<(u64, f64)>,
    /// `/proc/<pid>/io` of another user's process can not be read; it is not tried again.
    io_denied: bool,
    seen: u64,
}

pub(crate) struct Linux {
    buf: Vec<u8>,
    path: String,
    clk_tck: f64,
    page: u64,
    cores: Vec<(u64, u64)>,
    physical: Option<usize>,
    freq_dirs: Vec<String>,
    disk: Option<(u64, u64)>,
    whole_disks: HashSet<String>,
    real_fs: HashSet<String>,
    sensor_files: Vec<(String, String, String)>,
    procs: HashMap<u32, ProcState>,
    round: u64,
    users: HashMap<u32, String>,
    users_read: bool,
}

impl Linux {
    pub fn new() -> Linux {
        // SAFETY: sysconf only reads a system constant.
        let clk_tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        // SAFETY: as above.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let mut freq_dirs: Vec<String> = std::fs::read_dir("/sys/devices/system/cpu/cpufreq")
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().to_string_lossy().into_owned())
            .filter(|p| p.rsplit('/').next().is_some_and(|n| n.starts_with("policy")))
            .collect();
        freq_dirs.sort();
        let mut os = Linux {
            buf: Vec::with_capacity(4096),
            path: String::with_capacity(64),
            clk_tck: if clk_tck > 0 { clk_tck as f64 } else { 100.0 },
            page: if page > 0 { page as u64 } else { 4096 },
            cores: Vec::new(),
            physical: physical_cores(),
            freq_dirs,
            disk: None,
            whole_disks: whole_disks(),
            real_fs: real_filesystems(),
            sensor_files: reads::read("temperature sensor list", sensor_files).unwrap_or_default(),
            procs: HashMap::new(),
            round: 0,
            users: HashMap::new(),
            users_read: false,
        };
        os.cores = os.core_times().0;
        os
    }

    /// Every core's (idle, total) and the context switches, from one read of `/proc/stat`.
    fn core_times(&mut self) -> (Vec<(u64, u64)>, Option<u64>) {
        if !read_into("/proc/stat", &mut self.buf) {
            return (Vec::new(), None);
        }
        let text = str_of(&self.buf);
        let cores = text
            .lines()
            .filter(|l| l.starts_with("cpu") && l.as_bytes().get(3).is_some_and(u8::is_ascii_digit))
            .filter_map(parse_cpu_line)
            .collect();
        let ctxt = text.lines().find_map(|l| l.strip_prefix("ctxt ")?.trim().parse().ok());
        (cores, ctxt)
    }

    pub fn cpu(&mut self, name: &Arc<str>) -> Cpu {
        let (now, ctxt) = self.core_times();
        let cores: Vec<f64> = now
            .iter()
            .enumerate()
            .map(|(i, t)| self.cores.get(i).map_or(0.0, |old| busy_percent(*old, *t)))
            .collect();
        self.cores = now;
        let usage = if cores.is_empty() { 0.0 } else { cores.iter().sum::<f64>() / cores.len() as f64 };
        let (freq, freq_max) = self.freq();
        let load = read_string("/proc/loadavg");
        let load: Vec<f64> = load.split_ascii_whitespace().take(3).filter_map(|v| v.parse().ok()).collect();
        Cpu {
            usage,
            logical: cores.len().max(1),
            cores,
            freq,
            freq_max,
            temp: None,
            load_avg: (load.len() == 3).then(|| [load[0], load[1], load[2]]),
            physical: self.physical,
            name: name.clone(),
            ctx_switches: ctxt,
        }
    }

    /// The average clock and top clock of every frequency policy, in MHz.
    fn freq(&mut self) -> (Option<f64>, Option<f64>) {
        let (mut cur, mut max, mut n_cur, mut n_max) = (0.0, 0.0, 0, 0);
        for dir in &self.freq_dirs {
            self.path.clear();
            let _ = write!(self.path, "{dir}/scaling_cur_freq");
            if read_into(&self.path, &mut self.buf)
                && let Ok(v) = str_of(&self.buf).trim().parse::<f64>()
            {
                cur += v / 1000.0;
                n_cur += 1;
            }
            self.path.clear();
            let _ = write!(self.path, "{dir}/cpuinfo_max_freq");
            if read_into(&self.path, &mut self.buf)
                && let Ok(v) = str_of(&self.buf).trim().parse::<f64>()
            {
                max += v / 1000.0;
                n_max += 1;
            }
        }
        ((n_cur > 0).then(|| cur / n_cur as f64), (n_max > 0 && max > 0.0).then(|| max / n_max as f64))
    }

    pub fn memory(&mut self) -> Memory {
        if !read_into("/proc/meminfo", &mut self.buf) {
            return Memory::default();
        }
        parse_meminfo(str_of(&self.buf))
    }

    pub fn disk_rates(&mut self, dt: f64) -> (f64, f64) {
        if !read_into("/proc/diskstats", &mut self.buf) {
            return (0.0, 0.0);
        }
        let now = parse_diskstats(str_of(&self.buf), &self.whole_disks);
        let rates = match self.disk {
            Some(old) if dt > 0.0 => {
                (now.0.saturating_sub(old.0) as f64 / dt, now.1.saturating_sub(old.1) as f64 / dt)
            }
            _ => (0.0, 0.0),
        };
        self.disk = Some(now);
        rates
    }

    pub fn drives(&mut self) -> Vec<Drive> {
        // a disk plugged in since the start shows up with its drives
        self.whole_disks = whole_disks();
        let mounts = parse_mounts(&read_string("/proc/self/mounts"), &self.real_fs);
        mounts
            .into_iter()
            .filter_map(|(device, mount, fs)| {
                let (used, total, percent) = disk_usage(&mount)?;
                Some(Drive { mount, device, fs, used, total, percent })
            })
            .collect()
    }

    pub fn net_bytes(&mut self) -> Option<(u64, u64)> {
        read_into("/proc/net/dev", &mut self.buf)
            .then(|| parse_net_dev(str_of(&self.buf), &physical_interfaces()))
    }

    pub fn battery(&mut self) -> Option<Battery> {
        battery()
    }

    /// Every temperature sensor, `(chip, label, °C)` as psutil groups them. Those on a graphics card ask its
    /// driver, so they are only read with `gpu`.
    pub fn sensors(&mut self, gpu: bool) -> Vec<Sensor> {
        let mut raw: Vec<(String, String, f64)> = Vec::new();
        for files in self.sensor_files.chunk_by(|a, b| a.0 == b.0) {
            let chip = &files[0].0;
            if !gpu && is_gpu_chip(chip) {
                continue;
            }
            reads::read(&format!("temperature sensor {chip}"), || {
                for (_, label, input) in files {
                    if let Some(v) = read_num(input) {
                        raw.push((chip.clone(), label.clone(), v as f64 / 1000.0));
                    }
                }
            });
        }
        if raw.is_empty() {
            raw = reads::read("thermal zones", thermal_zones).unwrap_or_default();
        }
        label_sensors(raw)
    }

    pub fn uptime(&mut self) -> Option<f64> {
        read_string("/proc/uptime").split_ascii_whitespace().next()?.parse().ok()
    }

    pub fn process_count(&self) -> Option<usize> {
        Some(self.pids().len())
    }

    /// Every process id in `/proc`.
    pub fn pids(&self) -> Vec<u32> {
        std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.parse().ok())
            .collect()
    }

    fn user_name(&mut self, uid: u32) -> String {
        if !self.users.contains_key(&uid) && !self.users_read {
            self.users = parse_users(&read_string("/etc/passwd"));
            self.users_read = true;
        }
        self.users.get(&uid).cloned().unwrap_or_else(|| uid.to_string())
    }

    fn meta(&mut self, pid: u32, comm: &str) -> ProcMeta {
        self.path.clear();
        let _ = write!(self.path, "/proc/{pid}/cmdline");
        let cmd = if read_into(&self.path, &mut self.buf) { parse_cmdline(&self.buf) } else { Vec::new() };
        let mut name = comm.to_owned();
        // the kernel cuts names at 15 letters; psutil takes the program's own name when it starts the same
        if name.len() >= 15
            && let Some(first) = cmd.first()
        {
            let full = first.rsplit('/').next().unwrap_or(first);
            if full.starts_with(&name) {
                name = full.to_owned();
            }
        }
        self.path.clear();
        let _ = write!(self.path, "/proc/{pid}/exe");
        let mut exe =
            std::fs::read_link(&self.path).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(gone) = exe.strip_suffix(" (deleted)")
            && !std::path::Path::new(&exe).exists()
        {
            exe = gone.to_owned();
        }
        self.path.clear();
        let _ = write!(self.path, "/proc/{pid}/status");
        let uid = if read_into(&self.path, &mut self.buf) {
            str_of(&self.buf)
                .lines()
                .find_map(|l| l.strip_prefix("Uid:")?.split_ascii_whitespace().next()?.parse::<u32>().ok())
        } else {
            None
        };
        let user = uid.map(|u| self.user_name(u)).unwrap_or_default();
        ProcMeta { name: display_name(&name, &exe, &cmd), proc: name, exe, cmd, user }
    }

    pub fn processes(&mut self, now: f64, gpu: &HashMap<u32, GpuUse>) -> Vec<Proc> {
        self.round += 1;
        let round = self.round;
        let pids = self.pids();
        let mut out = Vec::with_capacity(pids.len());
        for pid in pids {
            self.path.clear();
            let _ = write!(self.path, "/proc/{pid}/stat");
            if !read_into(&self.path, &mut self.buf) {
                continue;
            }
            let Some(stat) = parse_stat(&self.buf) else { continue };
            // kernel threads (kworker, rcu...) are not apps
            if pid == 2 || stat.ppid == 2 {
                continue;
            }
            let known = self.procs.get(&pid).filter(|s| s.start == stat.start).map(|s| s.meta.clone());
            let meta = match known {
                Some(meta) => meta,
                None => {
                    let meta = Arc::new(self.meta(pid, &stat.comm));
                    self.procs.insert(
                        pid,
                        ProcState {
                            start: stat.start,
                            meta: meta.clone(),
                            ticks: stat.ticks,
                            at: now,
                            io: None,
                            io_denied: false,
                            seen: round,
                        },
                    );
                    meta
                }
            };
            let io_denied = self.procs.get(&pid).is_some_and(|s| s.io_denied);
            let io_now = if io_denied {
                None
            } else {
                self.path.clear();
                let _ = write!(self.path, "/proc/{pid}/io");
                if read_into(&self.path, &mut self.buf) { parse_io(str_of(&self.buf)) } else { None }
            };
            let Some(state) = self.procs.get_mut(&pid) else { continue };
            // counted from long ago, it would be the average of all that time shown as now
            if now - state.at > STALE {
                (state.at, state.ticks, state.io) = (now, stat.ticks, None);
            }
            let cpu = if now > state.at && stat.ticks >= state.ticks {
                100.0 * (stat.ticks - state.ticks) as f64 / self.clk_tck / (now - state.at)
            } else {
                0.0
            };
            let disk = match (io_now, state.io) {
                (Some(total), Some((old, at))) if now > at => {
                    Some(total.saturating_sub(old) as f64 / (now - at))
                }
                _ => None,
            };
            if io_now.is_none() && !io_denied {
                state.io_denied = true;
            }
            state.io = io_now.map(|t| (t, now));
            state.ticks = stat.ticks;
            state.at = now;
            state.seen = round;
            let g = gpu.get(&pid).copied().unwrap_or_default();
            out.push(Proc {
                pid,
                ppid: stat.ppid,
                meta,
                cpu,
                mem: stat.rss_pages * self.page,
                threads: stat.threads,
                priority: Some(Priority::of_nice(stat.nice)),
                nice: Some(stat.nice),
                status: status_name(stat.state),
                disk,
                gpu: g.gpu,
                vram: g.vram,
            });
        }
        self.procs.retain(|_, s| s.seen == round);
        out
    }
}

/// The number of distinct cores (threads of one core share a sibling list).
fn physical_cores() -> Option<usize> {
    let mut lists = HashSet::new();
    for entry in std::fs::read_dir("/sys/devices/system/cpu").ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.strip_prefix("cpu").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let topo = entry.path().join("topology");
        let list = ["core_cpus_list", "thread_siblings_list"]
            .iter()
            .map(|f| read_string(&topo.join(f).to_string_lossy()))
            .find(|s| !s.is_empty());
        if let Some(list) = list {
            lists.insert(list);
        }
    }
    (!lists.is_empty()).then_some(lists.len())
}

fn whole_disks() -> HashSet<String> {
    std::fs::read_dir("/sys/block")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

fn is_gpu_chip(chip: &str) -> bool {
    matches!(chip, "amdgpu" | "radeon" | "nouveau" | "i915" | "xe") || chip.starts_with("nvidia")
}

/// Every hwmon temperature input as `(chip, label, path)`, sorted by path like psutil's glob.
fn sensor_files() -> Vec<(String, String, String)> {
    let mut bases: Vec<String> = Vec::new();
    for hw in std::fs::read_dir("/sys/class/hwmon").into_iter().flatten().flatten() {
        let dir = hw.path();
        for sub in [dir.clone(), dir.join("device")] {
            for f in std::fs::read_dir(&sub).into_iter().flatten().flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                if name.starts_with("temp")
                    && let Some(base) = name.strip_suffix("_input")
                {
                    bases.push(sub.join(base).to_string_lossy().into_owned());
                }
            }
        }
    }
    bases.sort();
    bases.dedup();
    bases
        .into_iter()
        .map(|base| {
            let dir = base.rsplit_once('/').map_or("", |(d, _)| d);
            let chip = read_string(&format!("{dir}/name"));
            let label = read_string(&format!("{base}_label"));
            (chip, label, format!("{base}_input"))
        })
        .collect()
}

fn thermal_zones() -> Vec<(String, String, f64)> {
    let mut zones: Vec<_> = std::fs::read_dir("/sys/class/thermal")
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("thermal_zone")))
        .collect();
    zones.sort();
    zones
        .into_iter()
        .filter_map(|z| {
            let t = read_num(&z.join("temp").to_string_lossy())?;
            Some((read_string(&z.join("type").to_string_lossy()), String::new(), t as f64 / 1000.0))
        })
        .collect()
}

/// Sensors as Python lists them: readings outside 0 to 150 °C are noise, and an unlabelled one takes its chip's
/// name (with a number when the chip has more than one).
pub(crate) fn label_sensors(raw: Vec<(String, String, f64)>) -> Vec<Sensor> {
    let mut per_chip: HashMap<&str, usize> = HashMap::new();
    for (chip, _, _) in &raw {
        *per_chip.entry(chip.as_str()).or_default() += 1;
    }
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (chip, label, temp) in &raw {
        let i = index.entry(chip.clone()).or_default();
        *i += 1;
        if !(*temp > 0.0 && *temp < 150.0) {
            continue;
        }
        let label = if !label.is_empty() {
            label.clone()
        } else if per_chip[chip.as_str()] == 1 {
            chip.clone()
        } else {
            format!("{chip} {i}")
        };
        out.push(Sensor { group: chip.clone(), label, temp: *temp });
    }
    out
}

pub(crate) fn battery() -> Option<Battery> {
    let root = "/sys/class/power_supply";
    let mut names: Vec<String> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let bat = names.iter().find(|n| n.starts_with("BAT") || n.to_lowercase().contains("battery"))?;
    let path = |f: &str| format!("{root}/{bat}/{f}");
    let first = |files: &[&str]| files.iter().find_map(|f| read_num(&path(f)));
    let energy_now = first(&["energy_now", "charge_now"]);
    let power_now = first(&["power_now", "current_now"]);
    let energy_full = first(&["energy_full", "charge_full"]);
    let percent = match (energy_now, energy_full) {
        (Some(now), Some(full)) if full > 0 => 100.0 * now as f64 / full as f64,
        _ => read_num(&path("capacity"))? as f64,
    };
    let status = read_string(&path("status")).to_lowercase();
    let mains = names
        .iter()
        .filter(|n| read_string(&format!("{root}/{n}/type")) == "Mains")
        .find_map(|n| read_num(&format!("{root}/{n}/online")));
    let plugged = match mains {
        Some(online) => online == 1,
        None => matches!(status.as_str(), "charging" | "full" | "not charging"),
    };
    let secs_left = if plugged {
        None
    } else if let (Some(now), Some(power)) = (energy_now, power_now.filter(|p| *p > 0)) {
        Some(now as f64 / power as f64 * 3600.0)
    } else {
        read_num(&path("time_to_empty_now")).map(|m| m as f64 * 60.0)
    };
    Some(Battery { percent: percent.min(100.0), plugged, secs_left })
}

pub(crate) fn cpu_name() -> String {
    read_string("/proc/cpuinfo")
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == "model name").then(|| v.trim().to_owned())
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_lines_with_odd_names() {
        let line = b"1234 (tmux: server (x)) S 1 1234 1234 0 -1 4194560 100 0 0 0 250 50 0 0 20 5 3 0 98765 1000000 2500 18446744073709551615";
        let s = parse_stat(line).expect("parses");
        assert_eq!(s.comm, "tmux: server (x)");
        assert_eq!(
            (s.state, s.ppid, s.ticks, s.nice, s.threads, s.start, s.rss_pages),
            (b'S', 1, 300, 5, 3, 98765, 2500)
        );
        assert_eq!(parse_stat(b"1 (init) S 0"), None);
    }

    #[test]
    fn cpu_lines_leave_guest_out() {
        // user nice system idle iowait irq softirq steal guest guest_nice
        assert_eq!(parse_cpu_line("cpu0 10 0 5 80 5 0 0 0 7 7"), Some((85, 100)));
        assert_eq!(busy_percent((85, 100), (170, 200)), 15.0);
        assert_eq!(busy_percent((85, 100), (85, 100)), 0.0);
        assert_eq!(parse_cpu_line("cpu0 1 2"), None);
    }

    #[test]
    fn meminfo_like_psutil() {
        let text = "MemTotal: 16000000 kB\nMemFree: 1000 kB\nMemAvailable: 4000000 kB\nBuffers: 100 kB\n\
                    Cached: 2000 kB\nSReclaimable: 300 kB\nSwapTotal: 1000 kB\nSwapFree: 250 kB\n";
        let m = parse_meminfo(text);
        assert_eq!(m.total, 16_000_000 * 1024);
        assert_eq!(m.used, 12_000_000 * 1024);
        assert_eq!(m.percent, 75.0);
        assert_eq!(m.cached, 2400 * 1024);
        assert_eq!((m.swap_used, m.swap_total), (750 * 1024, 1000 * 1024));
        assert_eq!(m.swap_percent(), 75.0);
    }

    #[test]
    fn network_skips_loopback() {
        let text = "Inter-|   Receive\n face |bytes\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  eth0: 100 1 0 0 0 0 0 0 40 1 0 0 0 0 0 0\n wlan0: 5 1 0 0 0 0 0 0 6 1 0 0 0 0 0 0\n";
        assert_eq!(parse_net_dev(text, &HashSet::new()), (105, 46));
        // what goes through a VPN goes through the cable too
        let vpn = "a\nb\n  eth0: 100 0 0 0 0 0 0 0 40 0\n   wg0: 90 0 0 0 0 0 0 0 30 0\n";
        assert_eq!(parse_net_dev(vpn, &HashSet::from(["eth0".to_owned()])), (100, 40));
    }

    #[test]
    fn diskstats_only_whole_disks() {
        let disks: HashSet<String> = ["nvme0n1".to_owned()].into();
        let text = " 259 0 nvme0n1 10 0 200 0 5 0 100 0 0 0 0\n 259 1 nvme0n1p1 10 0 200 0 5 0 100 0 0 0 0\n";
        assert_eq!(parse_diskstats(text, &disks), (200 * 512, 100 * 512));
    }

    #[test]
    fn mounts_filtered_like_python() {
        let real: HashSet<String> =
            ["ext4", "btrfs", "vfat", "squashfs"].iter().map(|s| (*s).to_owned()).collect();
        let text = "/dev/nvme0n1p2 / ext4 rw 0 0\n/dev/nvme0n1p1 /boot vfat rw 0 0\nproc /proc proc rw 0 0\n\
                    /dev/loop0 /snap/core squashfs ro 0 0\n/dev/sda1 /media/My\\040Disk btrfs rw 0 0\n\
                    /dev/nvme0n1p2 /home ext4 rw 0 0\ntmpfs /tmp tmpfs rw 0 0\n";
        let got = parse_mounts(text, &real);
        assert_eq!(
            got,
            vec![
                ("/dev/nvme0n1p2".to_owned(), "/".to_owned(), "ext4".to_owned()),
                ("/dev/sda1".to_owned(), "/media/My Disk".to_owned(), "btrfs".to_owned()),
            ]
        );
    }

    #[test]
    fn cmdlines() {
        assert_eq!(parse_cmdline(b"python3\0bot.py\0"), vec!["python3", "bot.py"]);
        assert_eq!(parse_cmdline(b"chrome --type=renderer"), vec!["chrome", "--type=renderer"]);
        assert!(parse_cmdline(b"").is_empty());
    }

    #[test]
    fn sensors_named_like_python() {
        let raw = vec![
            ("k10temp".to_owned(), "Tctl".to_owned(), 55.0),
            ("nvme".to_owned(), String::new(), 40.0),
            ("acpitz".to_owned(), String::new(), 30.0),
            ("acpitz".to_owned(), String::new(), 31.0),
            ("acpitz".to_owned(), String::new(), 0.0),
        ];
        let s = label_sensors(raw);
        let labels: Vec<&str> = s.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["Tctl", "nvme", "acpitz 1", "acpitz 2"]);
    }

    #[test]
    fn users_and_io() {
        let users = parse_users("root:x:0:0:root:/root:/bin/bash\nann:x:1000:1000::/home/ann:/bin/fish\n");
        assert_eq!(users.get(&1000).map(String::as_str), Some("ann"));
        assert_eq!(parse_io("rchar: 5\nread_bytes: 4096\nwrite_bytes: 1024\n"), Some(5120));
        assert_eq!(unescape_mount("/a\\040b\\011c"), "/a b\tc");
    }

    #[test]
    fn reads_this_computer() {
        let mut os = Linux::new();
        let name: Arc<str> = Arc::from("x");
        let cpu = os.cpu(&name);
        assert!(cpu.logical >= 1);
        assert!(os.memory().total > 0);
        let procs = os.processes(1.0, &HashMap::new());
        let me = std::process::id();
        let own = procs.iter().find(|p| p.pid == me).expect("finds itself");
        assert!(own.mem > 0 && own.threads >= 1);
        assert!(!own.meta.exe.is_empty());
    }
}
