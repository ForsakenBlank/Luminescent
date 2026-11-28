//! This computer: what it is, for the About page and its Copy all.

use super::Desk;

/// (what, value) describing this computer, in Python's order.
pub fn about(desk: &Desk) -> Vec<(String, String)> {
    let mut info: Vec<(String, String)> = Vec::new();
    let mut put = |k: &str, v: String| info.push((k.to_owned(), v));
    let (system, kernel, desktop) = system_names(desk);
    put("System", system);
    if let Some(kernel) = kernel {
        put("Kernel", kernel);
    }
    if let Some(desktop) = desktop {
        put("Desktop", desktop);
    }
    let threads = std::thread::available_parallelism().map_or(0, usize::from);
    let cpu = processor();
    put(
        "Processor",
        if cpu.is_empty() { format!("{threads} threads") } else { format!("{cpu} ({threads} threads)") },
    );
    for g in graphics() {
        put("Graphics", g);
    }
    if let Some((used, total)) = memory() {
        put("Memory", format!("{total:.1} GiB ({used:.1} GiB in use)"));
    }
    if let Some((free, total)) = home_drive() {
        const GIB: f64 = 1073741824.0;
        put("Home drive", format!("{:.0} GiB free of {:.0} GiB", free as f64 / GIB, total as f64 / GIB));
    }
    put("Computer name", computer_name());
    let user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_else(|_| "?".into());
    put("User", user);
    put("Up for", duration(uptime()));
    put("Luminescent", format!("{} (Rust)", lum_core::paths::VERSION));
    info
}

/// "2 d 3 h 4 min", "0 h 5 min".
pub fn duration(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (d, s) = (s / 86400, s % 86400);
    let (h, m) = (s / 3600, (s % 3600) / 60);
    let days = if d > 0 { format!("{d} d ") } else { String::new() };
    format!("{days}{h} h {m} min")
}

/// The lines Copy all puts on the clipboard.
pub fn as_text(info: &[(String, String)]) -> String {
    info.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n")
}

/// `PRETTY_NAME` from os-release text.
pub fn pretty_name(os_release: &str) -> Option<String> {
    os_release.lines().find_map(|l| {
        let v = l.strip_prefix("PRETTY_NAME=")?;
        Some(v.trim().trim_matches('"').to_owned())
    })
}

#[cfg(unix)]
fn system_names(desk: &Desk) -> (String, Option<String>, Option<String>) {
    let os = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| pretty_name(&t))
        .unwrap_or_else(|| "Linux".into());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").map(|s| s.trim().to_owned()).ok();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut de = env("XDG_CURRENT_DESKTOP").or_else(|| env("DESKTOP_SESSION")).unwrap_or_else(|| "?".into());
    if let Some(v) = desk.hypr.as_ref().and_then(|h| h.query("version")) {
        let tag = v["tag"].as_str().unwrap_or_default().trim_start_matches('v');
        de = format!("Hyprland {tag}").trim().to_owned();
    }
    let session = env("XDG_SESSION_TYPE").unwrap_or_else(|| "?".into());
    (os, kernel, Some(format!("{de} ({session})")))
}

#[cfg(windows)]
fn system_names(_desk: &Desk) -> (String, Option<String>, Option<String>) {
    use crate::winset::machine_text;
    const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut name = machine_text(NT, "ProductName").unwrap_or_else(|| "Windows".into());
    let build: u32 = machine_text(NT, "CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
    // Windows 11 still says "Windows 10" in ProductName
    if build >= 22000 {
        name = name.replace("Windows 10", "Windows 11");
    }
    let shown = machine_text(NT, "DisplayVersion").unwrap_or_default();
    (format!("{name} {shown}").trim().to_owned() + &format!(" (build {build})"), None, None)
}

#[cfg(not(any(unix, windows)))]
fn system_names(_desk: &Desk) -> (String, Option<String>, Option<String>) {
    (std::env::consts::OS.to_owned(), None, None)
}

fn processor() -> String {
    #[cfg(windows)]
    return crate::winset::machine_text(
        r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        "ProcessorNameString",
    )
    .map(|s| s.trim().to_owned())
    .unwrap_or_default();
    #[cfg(not(windows))]
    std::fs::read_to_string("/proc/cpuinfo")
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.starts_with("model name").then(|| l.split_once(':').map(|(_, v)| v.trim().to_owned())).flatten()
        })
        .unwrap_or_default()
}

/// The graphics cards `lspci` lists ("Corporation" dropped, as Python did).
pub fn lspci_graphics(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| ["VGA", "3D controller", "Display controller"].iter().any(|w| l.contains(w)))
        .map(|l| {
            let rest = l.split_once(": ").map_or(l, |(_, r)| r);
            rest.replace(" Corporation", "")
        })
        .collect()
}

fn graphics() -> Vec<String> {
    #[cfg(windows)]
    return super::win::adapters();
    #[cfg(not(windows))]
    super::output("lspci", &[], std::time::Duration::from_secs(5))
        .map(|t| lspci_graphics(&t))
        .unwrap_or_default()
}

/// (used, total) in GiB.
fn memory() -> Option<(f64, f64)> {
    const GIB: f64 = 1073741824.0;
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: a plain struct with its length set, as the call wants.
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: see above.
        if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
            return None;
        }
        Some(((m.ullTotalPhys - m.ullAvailPhys) as f64 / GIB, m.ullTotalPhys as f64 / GIB))
    }
    #[cfg(not(windows))]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kib = |key: &str| -> Option<f64> {
            let line = text.lines().find(|l| l.starts_with(key))?;
            line.split_whitespace().nth(1)?.parse::<f64>().ok()
        };
        let (total, free) = (kib("MemTotal:")? * 1024.0, kib("MemAvailable:")? * 1024.0);
        Some(((total - free) / GIB, total / GIB))
    }
}

/// (free, total) bytes on the drive with the home folder.
fn home_drive() -> Option<(u64, u64)> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(home.as_bytes()).ok()?;
        // SAFETY: statvfs fills the struct; the path is a valid C string.
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        if unsafe { libc::statvfs(path.as_ptr(), &mut st) } != 0 {
            return None;
        }
        let block = st.f_frsize as u64;
        Some((st.f_bavail as u64 * block, st.f_blocks as u64 * block))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let wide: Vec<u16> = home.encode_wide().chain(std::iter::once(0)).collect();
        let (mut free, mut total) = (0u64, 0u64);
        // SAFETY: the path is NUL-terminated; the numbers are written by the call.
        let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
        (ok != 0).then_some((free, total))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = home;
        None
    }
}

fn computer_name() -> String {
    #[cfg(windows)]
    return std::env::var("COMPUTERNAME").unwrap_or_else(|_| "?".into());
    #[cfg(not(windows))]
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|s| s.trim().to_owned())
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "?".into())
}

fn uptime() -> f64 {
    // SAFETY: no arguments, returns a number.
    #[cfg(windows)]
    let secs = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } as f64 / 1000.0;
    #[cfg(not(windows))]
    let secs = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse().ok())
        .unwrap_or(0.0);
    secs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces() {
        assert_eq!(duration(90061.0), "1 d 1 h 1 min");
        assert_eq!(duration(300.0), "0 h 5 min");
        assert_eq!(pretty_name("NAME=x\nPRETTY_NAME=\"CachyOS Linux\"\n").as_deref(), Some("CachyOS Linux"));
        let pci = "00:02.0 VGA compatible controller: Intel Corporation UHD Graphics 620\n01:00.0 3D controller: NVIDIA Corporation GP108M\n00:1f.3 Audio device: Intel";
        assert_eq!(lspci_graphics(pci), ["Intel UHD Graphics 620", "NVIDIA GP108M"]);
        let info = vec![("System".to_owned(), "X".to_owned()), ("User".to_owned(), "me".to_owned())];
        assert_eq!(as_text(&info), "System: X\nUser: me");
    }

    #[test]
    fn about_lists_the_basics() {
        let info = about(&Desk::none());
        let keys: Vec<&str> = info.iter().map(|(k, _)| k.as_str()).collect();
        for k in ["System", "Processor", "Computer name", "User", "Up for", "Luminescent"] {
            assert!(keys.contains(&k), "{k} missing from {keys:?}");
        }
    }
}
