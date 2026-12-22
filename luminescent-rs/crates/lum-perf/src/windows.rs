//! Windows: every process in one `NtQuerySystemInformation` call (the way Task Manager and psutil read them),
//! the cores from the same call's processor table, memory, disks, network and battery from their own small calls,
//! and the GPUs and disk rates from the PDH counters. Names, paths, command lines and users are looked up once
//! per process.

use std::collections::HashMap;
use std::sync::Arc;

use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessInformation, SystemProcessorPerformanceInformation,
};
use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree, UNICODE_STRING};
use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows_sys::Win32::Security::{
    GetTokenInformation, LookupAccountSidW, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
};
use windows_sys::Win32::System::Power::{
    CallNtPowerInformation, GetSystemPowerStatus, PROCESSOR_POWER_INFORMATION, ProcessorInformation,
    SYSTEM_POWER_STATUS,
};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformation, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

use crate::names::display_name;
use crate::pdh::{Adapter, Pdh, memory_size, other_gpus};
use crate::sample::{Battery, Cpu, Drive, Gpu, GpuUse, Memory, Priority, Proc, ProcMeta, Sensor};

/// STATUS_INFO_LENGTH_MISMATCH: the buffer was too small.
const INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const LOOPBACK: u32 = 24;
/// MIB_IF_ROW2's FilterInterface bit: filter drivers repeat their interface's traffic.
const FILTER_INTERFACE: u8 = 0b10;

/// SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION; the kernel time includes the idle time.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorTimes {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupts: u32,
}

/// The whole SYSTEM_PROCESS_INFORMATION (the SDK only declares part of it).
#[repr(C)]
struct SysProcess {
    next: u32,
    threads: u32,
    private_working_set: i64,
    hard_faults: u32,
    threads_high: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UNICODE_STRING,
    base_priority: i32,
    pid: usize,
    parent_pid: usize,
    handles: u32,
    session: u32,
    key: usize,
    peak_virtual: usize,
    virtual_size: usize,
    page_faults: u32,
    peak_working_set: usize,
    working_set: usize,
    peak_paged_pool: usize,
    paged_pool: usize,
    peak_non_paged_pool: usize,
    non_paged_pool: usize,
    pagefile: usize,
    peak_pagefile: usize,
    private_pages: usize,
    read_ops: i64,
    write_ops: i64,
    other_ops: i64,
    read_bytes: i64,
    write_bytes: i64,
    other_bytes: i64,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn until_nul(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// The text of a UNICODE_STRING.
///
/// # Safety
/// The buffer must hold `Length` bytes (or be null).
unsafe fn unicode(s: &UNICODE_STRING) -> String {
    if s.Buffer.is_null() || s.Length == 0 {
        return String::new();
    }
    // SAFETY: the caller promises `Length` bytes at `Buffer`.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(s.Buffer, usize::from(s.Length) / 2) })
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this module and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn open_process(pid: u32) -> Option<Handle> {
    // SAFETY: plain numbers in; null when it can not be opened.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!h.is_null()).then_some(Handle(h))
}

fn exe_path(h: &Handle) -> String {
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: a buffer of `len` u16s that the call fills and shortens `len` to.
    if unsafe { QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut len) } == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn command_line(h: &Handle) -> Vec<String> {
    let mut len = 0u32;
    // SAFETY: asking for the size with an empty buffer.
    let r = unsafe {
        NtQueryInformationProcess(h.0, ProcessCommandLineInformation, std::ptr::null_mut(), 0, &mut len)
    };
    if r != INFO_LENGTH_MISMATCH && r != 0 || len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: an 8-byte aligned buffer of at least `len` bytes; it receives a UNICODE_STRING and its text.
    if unsafe {
        NtQueryInformationProcess(h.0, ProcessCommandLineInformation, buf.as_mut_ptr().cast(), len, &mut len)
    } != 0
    {
        return Vec::new();
    }
    // SAFETY: the call put a UNICODE_STRING at the start whose text is inside the same buffer.
    let line = unsafe { unicode(&*buf.as_ptr().cast::<UNICODE_STRING>()) };
    split_command_line(&line)
}

fn split_command_line(line: &str) -> Vec<String> {
    if line.trim().is_empty() {
        return Vec::new();
    }
    let w = wide(line);
    let mut n = 0i32;
    // SAFETY: a nul-terminated string; the result is freed with LocalFree below.
    let argv = unsafe { CommandLineToArgvW(w.as_ptr(), &mut n) };
    if argv.is_null() {
        return vec![line.to_owned()];
    }
    let out = (0..n.max(0) as usize)
        .map(|i| {
            // SAFETY: CommandLineToArgvW returned `n` nul-terminated strings.
            let p = unsafe { *argv.add(i) };
            let mut len = 0;
            // SAFETY: as above.
            while unsafe { *p.add(len) } != 0 {
                len += 1;
            }
            // SAFETY: `len` u16s were just read.
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len) })
        })
        .collect();
    // SAFETY: the array came from CommandLineToArgvW, which asks for LocalFree.
    unsafe { LocalFree(argv.cast()) };
    out
}

/// The SID of the process's user, as bytes, for looking the name up once per user.
fn user_sid(h: &Handle) -> Option<Vec<u8>> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: the token handle is filled in and closed by `Handle`.
    if unsafe { OpenProcessToken(h.0, TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let token = Handle(token);
    let mut buf = vec![0u64; 64];
    let mut len = 0u32;
    // SAFETY: a 512-byte aligned buffer, plenty for TOKEN_USER and its SID.
    if unsafe { GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), 512, &mut len) } == 0 {
        return None;
    }
    // SAFETY: the call wrote a TOKEN_USER at the start; its SID points inside the buffer.
    let sid = unsafe { (*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    // a SID is 8 bytes plus 4 for each sub-authority (the byte at offset 1 counts them)
    // SAFETY: the SID is valid while the buffer lives.
    let count = usize::from(unsafe { *sid.cast::<u8>().add(1) });
    // SAFETY: as above.
    Some(unsafe { std::slice::from_raw_parts(sid.cast::<u8>(), 8 + 4 * count) }.to_vec())
}

fn account_name(sid: &[u8]) -> String {
    let mut sid = sid.to_vec();
    let (mut name, mut domain) = (vec![0u16; 256], vec![0u16; 256]);
    let (mut n, mut d) = (256u32, 256u32);
    let mut kind: SID_NAME_USE = 0;
    // SAFETY: a valid SID and two buffers of the sizes given.
    let ok = unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            sid.as_mut_ptr().cast(),
            name.as_mut_ptr(),
            &mut n,
            domain.as_mut_ptr(),
            &mut d,
            &mut kind,
        )
    };
    if ok == 0 {
        return String::new();
    }
    let (name, domain) = (until_nul(&name), until_nul(&domain));
    if domain.is_empty() { name } else { format!("{domain}\\{name}") }
}

/// Our name for a process's base priority (4 idle, 6 below normal, 8 normal, 10 above, 13 high, 24 realtime).
fn priority_of_base(base: i32) -> Priority {
    match base {
        ..=4 => Priority::Idle,
        5..=6 => Priority::Below,
        7..=8 => Priority::Normal,
        9..=10 => Priority::Above,
        _ => Priority::High,
    }
}

struct ProcState {
    created: i64,
    meta: Arc<ProcMeta>,
    ticks: i64,
    io: u64,
    at: f64,
    seen: u64,
}

pub(crate) struct Windows {
    buf: Vec<u64>,
    cores: Vec<(u64, u64)>,
    physical: Option<usize>,
    procs: HashMap<u32, ProcState>,
    users: HashMap<Vec<u8>, String>,
    round: u64,
    pdh: Option<Pdh>,
    disk: (f64, f64),
    adapters: Option<Vec<(String, Option<u64>)>>,
}

impl Windows {
    pub fn new() -> Windows {
        let mut os = Windows {
            buf: Vec::new(),
            cores: Vec::new(),
            physical: physical_cores(),
            procs: HashMap::new(),
            users: HashMap::new(),
            round: 0,
            pdh: Some(Pdh::new()),
            disk: (0.0, 0.0),
            adapters: None,
        };
        os.cores = core_times();
        os
    }

    pub fn cpu(&mut self, name: &Arc<str>) -> Cpu {
        let now = core_times();
        let cores: Vec<f64> = now
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let Some(old) = self.cores.get(i) else { return 0.0 };
                let total = t.1.saturating_sub(old.1);
                let idle = t.0.saturating_sub(old.0).min(total);
                if total == 0 { 0.0 } else { 100.0 * (total - idle) as f64 / total as f64 }
            })
            .collect();
        self.cores = now;
        let usage = if cores.is_empty() { 0.0 } else { cores.iter().sum::<f64>() / cores.len() as f64 };
        let (freq, freq_max) = frequency(cores.len());
        Cpu {
            usage,
            logical: cores.len().max(1),
            cores,
            freq,
            freq_max,
            temp: None,
            load_avg: None,
            physical: self.physical,
            name: name.clone(),
            ctx_switches: None,
        }
    }

    pub fn memory(&mut self) -> Memory {
        // SAFETY: a zeroed struct with its size set, as the call wants.
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: as above.
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return Memory::default();
        }
        let used = m.ullTotalPhys.saturating_sub(m.ullAvailPhys);
        // the page file total includes the RAM; what is left over is the swap
        let swap_total = m.ullTotalPageFile.saturating_sub(m.ullTotalPhys);
        let committed = m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile);
        Memory {
            used,
            total: m.ullTotalPhys,
            available: m.ullAvailPhys,
            cached: 0,
            percent: if m.ullTotalPhys > 0 {
                (1000.0 * used as f64 / m.ullTotalPhys as f64).round() / 10.0
            } else {
                0.0
            },
            swap_used: committed.saturating_sub(used).min(swap_total),
            swap_total,
        }
    }

    /// Reads the counters: each process's GPU, every adapter, and the disks' rates for `disk_rates`.
    pub fn gpu_counters(&mut self) -> (HashMap<u32, GpuUse>, HashMap<String, Adapter>) {
        let Some(pdh) = self.pdh.as_mut() else { return (HashMap::new(), HashMap::new()) };
        match pdh.read() {
            Ok(r) => {
                self.disk = r.disk;
                (r.procs, r.adapters)
            }
            Err(e) => {
                tracing::warn!("Windows GPU counters could not be read: {e}");
                self.pdh = None;
                (HashMap::new(), HashMap::new())
            }
        }
    }

    pub fn other_gpus(&mut self, nvidia: &[Gpu], adapters: &HashMap<String, Adapter>) -> Vec<Gpu> {
        let known = self.adapters.get_or_insert_with(display_adapters);
        other_gpus(nvidia, adapters, known)
    }

    pub fn disk_rates(&mut self, _dt: f64) -> (f64, f64) {
        self.disk
    }

    pub fn drives(&mut self) -> Vec<Drive> {
        let mut buf = vec![0u16; 512];
        // SAFETY: a buffer of the length given.
        let n = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
        if n == 0 || n > buf.len() {
            return Vec::new();
        }
        buf[..n]
            .split(|c| *c == 0)
            .filter(|r| !r.is_empty())
            .filter_map(|root| {
                let mut root = root.to_vec();
                root.push(0);
                // SAFETY: a nul-terminated root path.
                let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
                if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
                    return None;
                }
                let mut fs = vec![0u16; 64];
                // SAFETY: the root path and a buffer of the size given; it fails for a drive without media.
                let ok = unsafe {
                    GetVolumeInformationW(
                        root.as_ptr(),
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        fs.as_mut_ptr(),
                        fs.len() as u32,
                    )
                };
                if ok == 0 {
                    return None;
                }
                let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
                // SAFETY: three numbers the call fills in.
                if unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) } == 0
                    || total == 0
                {
                    return None;
                }
                let mount = until_nul(&root);
                let used = total.saturating_sub(free);
                Some(Drive {
                    device: mount.clone(),
                    mount,
                    fs: until_nul(&fs),
                    used,
                    total,
                    percent: (1000.0 * used as f64 / total as f64).round() / 10.0,
                })
            })
            .collect()
    }

    pub fn net_bytes(&mut self) -> Option<(u64, u64)> {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        // SAFETY: the call allocates the table; FreeMibTable frees it below.
        if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
            return None;
        }
        let (mut rx, mut tx) = (0u64, 0u64);
        // SAFETY: the table holds NumEntries rows right after the count.
        unsafe {
            let n = (*table).NumEntries as usize;
            let rows = std::ptr::addr_of!((*table).Table)
                .cast::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2>();
            for i in 0..n {
                let row = &*rows.add(i);
                if row.Type == LOOPBACK || row.InterfaceAndOperStatusFlags._bitfield & FILTER_INTERFACE != 0 {
                    continue;
                }
                rx += row.InOctets;
                tx += row.OutOctets;
            }
            FreeMibTable(table.cast());
        }
        Some((rx, tx))
    }

    pub fn battery(&mut self) -> Option<Battery> {
        // SAFETY: the call fills the zeroed struct.
        let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { GetSystemPowerStatus(&mut s) } == 0
            || s.BatteryLifePercent == 255
            || s.BatteryFlag & 128 != 0
        {
            return None;
        }
        let plugged = s.ACLineStatus == 1;
        Some(Battery {
            percent: f64::from(s.BatteryLifePercent),
            plugged,
            secs_left: (!plugged && s.BatteryLifeTime != u32::MAX).then(|| f64::from(s.BatteryLifeTime)),
        })
    }

    pub fn sensors(&mut self, _gpu: bool) -> Vec<Sensor> {
        // Windows has no temperatures without extra drivers
        Vec::new()
    }

    pub fn uptime(&mut self) -> Option<f64> {
        // SAFETY: no arguments.
        Some(unsafe { GetTickCount64() } as f64 / 1000.0)
    }

    /// Fills `self.buf` with the process table; false when it could not be read.
    fn read_table(&mut self) -> bool {
        if self.buf.is_empty() {
            self.buf = vec![0u64; 64 * 1024];
        }
        for _ in 0..5 {
            let bytes = (self.buf.len() * 8) as u32;
            let mut needed = 0u32;
            // SAFETY: an 8-byte aligned buffer of `bytes` bytes.
            let r = unsafe {
                NtQuerySystemInformation(
                    SystemProcessInformation,
                    self.buf.as_mut_ptr().cast(),
                    bytes,
                    &mut needed,
                )
            };
            if r == 0 {
                return true;
            }
            if r != INFO_LENGTH_MISMATCH {
                return false;
            }
            // processes start between the two calls: leave room
            self.buf = vec![0u64; (needed as usize + 64 * 1024).div_ceil(8)];
        }
        false
    }

    /// Calls `f` with every entry of the table just read.
    fn each(&self, mut f: impl FnMut(&SysProcess)) {
        let base = self.buf.as_ptr().cast::<u8>();
        let end = self.buf.len() * 8;
        let mut offset = 0usize;
        loop {
            if offset + std::mem::size_of::<SysProcess>() > end {
                return;
            }
            // SAFETY: the kernel wrote a chain of entries; each `next` stays inside the buffer and entries are
            // 8-byte aligned.
            let p = unsafe { &*base.add(offset).cast::<SysProcess>() };
            f(p);
            if p.next == 0 {
                return;
            }
            offset += p.next as usize;
        }
    }

    pub fn process_count(&mut self) -> Option<usize> {
        if !self.read_table() {
            return None;
        }
        let mut n = 0;
        self.each(|_| n += 1);
        Some(n)
    }

    fn meta(&mut self, pid: u32, image: String) -> ProcMeta {
        let (exe, cmd, sid) = match open_process(pid) {
            Some(h) => (exe_path(&h), command_line(&h), user_sid(&h)),
            None => (String::new(), Vec::new(), None),
        };
        let user = match sid {
            Some(sid) => self.users.entry(sid.clone()).or_insert_with(|| account_name(&sid)).clone(),
            None => String::new(),
        };
        ProcMeta { name: display_name(&image, &exe, &cmd), proc: image, exe, cmd, user }
    }

    pub fn processes(&mut self, now: f64, gpu: &HashMap<u32, GpuUse>) -> Vec<Proc> {
        if !self.read_table() {
            return Vec::new();
        }
        self.round += 1;
        let round = self.round;
        struct Row {
            pid: u32,
            ppid: u32,
            created: i64,
            ticks: i64,
            io: u64,
            mem: u64,
            threads: u32,
            base: i32,
            image: String,
        }
        let mut rows = Vec::with_capacity(512);
        self.each(|p| {
            // the System Idle Process is not a program
            if p.pid == 0 {
                return;
            }
            rows.push(Row {
                pid: p.pid as u32,
                ppid: p.parent_pid as u32,
                created: p.create_time,
                ticks: p.kernel_time + p.user_time,
                io: (p.read_bytes + p.write_bytes).max(0) as u64,
                mem: if p.private_pages > 0 { p.private_pages as u64 } else { p.working_set as u64 },
                threads: p.threads,
                base: p.base_priority,
                // SAFETY: the image name points into the table buffer, which outlives this call.
                image: unsafe { unicode(&p.image_name) },
            });
        });
        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let known = self.procs.get(&r.pid).filter(|s| s.created == r.created).map(|s| s.meta.clone());
            let meta = match known {
                Some(m) => m,
                None => {
                    let image =
                        if r.pid == 4 && r.image.is_empty() { "System".to_owned() } else { r.image.clone() };
                    let meta = Arc::new(self.meta(r.pid, image));
                    let state = ProcState {
                        created: r.created,
                        meta: meta.clone(),
                        ticks: r.ticks,
                        io: r.io,
                        at: now,
                        seen: round,
                    };
                    self.procs.insert(r.pid, state);
                    meta
                }
            };
            let Some(s) = self.procs.get_mut(&r.pid) else { continue };
            let span = now - s.at;
            // the times count in 100 ns steps
            let cpu = if span > 0.0 && r.ticks >= s.ticks {
                100.0 * (r.ticks - s.ticks) as f64 / 1e7 / span
            } else {
                0.0
            };
            let disk = (span > 0.0).then(|| r.io.saturating_sub(s.io) as f64 / span);
            s.ticks = r.ticks;
            s.io = r.io;
            s.at = now;
            s.seen = round;
            let g = gpu.get(&r.pid).copied().unwrap_or_default();
            out.push(Proc {
                pid: r.pid,
                ppid: r.ppid,
                meta,
                cpu,
                mem: r.mem,
                threads: r.threads,
                priority: Some(priority_of_base(r.base)),
                nice: Some(r.base),
                status: "running",
                disk,
                gpu: g.gpu,
                vram: g.vram,
            });
        }
        self.procs.retain(|_, s| s.seen == round);
        out
    }
}

/// Every core's (idle, total) time in 100 ns steps.
fn core_times() -> Vec<(u64, u64)> {
    let mut buf = vec![ProcessorTimes::default(); 256];
    let mut len = 0u32;
    let bytes = (buf.len() * std::mem::size_of::<ProcessorTimes>()) as u32;
    // SAFETY: a buffer of `bytes` bytes for the processor table.
    let r = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            buf.as_mut_ptr().cast(),
            bytes,
            &mut len,
        )
    };
    if r != 0 {
        return Vec::new();
    }
    buf.truncate(len as usize / std::mem::size_of::<ProcessorTimes>());
    buf.iter().map(|t| (t.idle.max(0) as u64, (t.kernel + t.user).max(0) as u64)).collect()
}

/// The first core's clock and top clock in MHz.
fn frequency(cores: usize) -> (Option<f64>, Option<f64>) {
    let n = cores.max(1);
    let mut info = vec![
        PROCESSOR_POWER_INFORMATION {
            Number: 0,
            MaxMhz: 0,
            CurrentMhz: 0,
            MhzLimit: 0,
            MaxIdleState: 0,
            CurrentIdleState: 0
        };
        n
    ];
    let bytes = (n * std::mem::size_of::<PROCESSOR_POWER_INFORMATION>()) as u32;
    // SAFETY: an array of one entry per core, as the call wants.
    let r = unsafe {
        CallNtPowerInformation(ProcessorInformation, std::ptr::null(), 0, info.as_mut_ptr().cast(), bytes)
    };
    if r != 0 {
        return (None, None);
    }
    let first = info[0];
    (
        (first.CurrentMhz > 0).then(|| f64::from(first.CurrentMhz)),
        (first.MaxMhz > 0).then(|| f64::from(first.MaxMhz)),
    )
}

fn physical_cores() -> Option<usize> {
    let mut len = 0u32;
    // SAFETY: asking for the size with no buffer.
    unsafe { GetLogicalProcessorInformation(std::ptr::null_mut(), &mut len) };
    let size = std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
    if len == 0 {
        return None;
    }
    // SAFETY: a zeroed table entry is valid (plain numbers and a union of numbers).
    let mut buf: Vec<SYSTEM_LOGICAL_PROCESSOR_INFORMATION> =
        vec![unsafe { std::mem::zeroed() }; len as usize / size + 1];
    // SAFETY: a buffer of at least `len` bytes.
    if unsafe { GetLogicalProcessorInformation(buf.as_mut_ptr(), &mut len) } == 0 {
        return None;
    }
    let n = buf[..len as usize / size].iter().filter(|e| e.Relationship == RelationProcessorCore).count();
    (n > 0).then_some(n)
}

const DISPLAY_CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

/// The display adapters Windows knows, with their VRAM (the registry; no admin needed).
fn display_adapters() -> Vec<(String, Option<u64>)> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let Ok(root) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(DISPLAY_CLASS) else { return Vec::new() };
    root.enum_keys()
        .flatten()
        .filter(|k| k.bytes().all(|b| b.is_ascii_digit()))
        .filter_map(|k| {
            let key = root.open_subkey(&k).ok()?;
            let name: String = key.get_value("DriverDesc").ok()?;
            if name.contains("Basic") || name.contains("Virtual") {
                return None;
            }
            let total = ["HardwareInformation.qwMemorySize", "HardwareInformation.MemorySize"]
                .iter()
                .find_map(|v| memory_size(&key.get_raw_value(v).ok()?.bytes));
            Some((name, total))
        })
        .collect()
}

pub(crate) fn cpu_name() -> String {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .and_then(|k| k.get_value::<String, _>("ProcessorNameString"))
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}
