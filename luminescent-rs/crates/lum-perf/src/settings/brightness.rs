//! Screen brightness: laptop screens through the backlight (logind's SetBrightness on Linux, WMI on Windows)
//! and monitors over DDC/CI. Monitors answer slowly (DDC/CI asks the monitor itself), so call these on a
//! worker thread.
//!
//! DDC/CI is two small packets over the monitor's I2C bus: "what is VCP feature 0x10 (brightness)" and "set
//! it to n". Linux talks to `/dev/i2c-N` (the bus each connector lists in /sys/class/drm), Windows goes
//! through dxva2 as Python did. The `ddc-hi` crate does the same but needs libudev to build.

/// One screen whose brightness can be changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    /// `backlight:intel_backlight`, `ddc:/dev/i2c-5`, `wmi`, `ddc:\\.\DISPLAY1:0`.
    pub id: String,
    pub label: String,
    /// The connector (`DP-1`, `\\.\DISPLAY1`) or "".
    pub monitor: String,
    /// 0 to 100, `None` when the monitor did not say.
    pub value: Option<u8>,
}

/// Every screen whose brightness can be changed.
pub fn list() -> Vec<Screen> {
    imp::list()
}

pub fn set(id: &str, percent: u8) -> Result<(), String> {
    imp::set(id, percent.min(100))
}

/// The address a monitor answers DDC/CI on, and the host's address as the checksum starts from it.
pub const DDC_ADDR: u16 = 0x37;
const HOST: u8 = 0x51;

fn checksum(start: u8, bytes: &[u8]) -> u8 {
    bytes.iter().fold(start, |c, b| c ^ b)
}

/// "Get VCP feature `code`".
pub fn get_vcp_packet(code: u8) -> Vec<u8> {
    let mut p = vec![HOST, 0x82, 0x01, code];
    p.push(checksum((DDC_ADDR as u8) << 1, &p));
    p
}

/// "Set VCP feature `code` to `value`".
pub fn set_vcp_packet(code: u8, value: u16) -> Vec<u8> {
    let [hi, lo] = value.to_be_bytes();
    let mut p = vec![HOST, 0x84, 0x03, code, hi, lo];
    p.push(checksum((DDC_ADDR as u8) << 1, &p));
    p
}

/// (current, maximum) from a monitor's reply to [`get_vcp_packet`], `None` when it is not a good answer.
pub fn parse_vcp_reply(code: u8, reply: &[u8]) -> Option<(u16, u16)> {
    // source address, length | 0x80, 0x02 (VCP reply), result, code, type, max hi, max lo, cur hi, cur lo, check
    if reply.len() < 11 || reply[2] != 0x02 || reply[3] != 0x00 || reply[4] != code {
        return None;
    }
    // the reply's checksum starts from the "virtual host address" 0x50
    if checksum(0x50, &reply[..10]) != reply[10] {
        return None;
    }
    let max = u16::from_be_bytes([reply[6], reply[7]]);
    let cur = u16::from_be_bytes([reply[8], reply[9]]);
    Some((cur, max))
}

pub fn percent(cur: u32, max: u32) -> u8 {
    ((100.0 * f64::from(cur) / f64::from(max.max(1))).round() as u32).min(100) as u8
}

/// The monitor's name in its EDID (the 0xFC descriptor), "" when it has none.
pub fn edid_name(edid: &[u8]) -> String {
    if edid.len() < 128 {
        return String::new();
    }
    for at in [54, 72, 90, 108] {
        let d = &edid[at..at + 18];
        if d[0] == 0 && d[1] == 0 && d[3] == 0xFC {
            let text: String = d[5..18].iter().take_while(|&&b| b != 0x0A).map(|&b| b as char).collect();
            return text.trim().to_owned();
        }
    }
    String::new()
}

#[cfg(target_os = "linux")]
mod imp {
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::fd::AsRawFd;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::*;

    const I2C_SLAVE: libc::c_ulong = 0x0703;
    /// Where a monitor keeps the description of itself.
    const EDID_ADDR: u16 = 0x50;
    const BACKLIGHT: &str = "/sys/class/backlight";
    const DRM: &str = "/sys/class/drm";

    fn read_num(path: &Path) -> Option<u32> {
        std::fs::read_to_string(path).ok()?.trim().parse().ok()
    }

    fn backlights() -> Vec<Screen> {
        let mut out: Vec<Screen> = std::fs::read_dir(BACKLIGHT)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let dir = e.path();
                let name = dir.file_name()?.to_str()?.to_owned();
                let now = read_num(&dir.join("brightness"))?;
                let max = read_num(&dir.join("max_brightness"))?;
                Some(Screen {
                    id: format!("backlight:{name}"),
                    label: "Built-in screen".into(),
                    monitor: "eDP".into(),
                    value: Some(percent(now, max)),
                })
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// (connector, its I2C bus, its EDID) for every connected screen that is not built in.
    fn monitors() -> Vec<(String, PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(DRM).into_iter().flatten().flatten() {
            let dir = entry.path();
            let Some(name) = dir.file_name().and_then(|n| n.to_str()).map(str::to_owned) else { continue };
            // card1-DP-1: a connector; card1 alone is the card
            let Some((_, connector)) = name.split_once('-') else { continue };
            if connector.starts_with("eDP") || connector.starts_with("LVDS") {
                continue;
            }
            if std::fs::read_to_string(dir.join("status")).map(|s| s.trim() != "connected").unwrap_or(true) {
                continue;
            }
            let edid = std::fs::read(dir.join("edid")).unwrap_or_default();
            let Some(bus) = i2c_bus(&dir).or_else(|| bus_of_edid(&edid)) else { continue };
            out.push((connector.to_owned(), bus, edid));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// The connector's DDC bus: an `i2c-N` folder inside it, or the `ddc` link.
    fn i2c_bus(dir: &Path) -> Option<PathBuf> {
        let named = std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
            let n = e.file_name().to_str()?.to_owned();
            n.starts_with("i2c-").then_some(n)
        });
        let name = named.or_else(|| {
            let target = std::fs::read_link(dir.join("ddc")).ok()?;
            Some(target.file_name()?.to_str()?.to_owned())
        })?;
        let dev = PathBuf::from("/dev").join(name);
        dev.exists().then_some(dev)
    }

    /// NVIDIA's own driver links no bus to a connector: the one whose monitor describes itself with the same words.
    fn bus_of_edid(edid: &[u8]) -> Option<PathBuf> {
        let edid = edid.get(..128)?;
        let mut buses: Vec<PathBuf> = std::fs::read_dir("/sys/bus/i2c/devices")
            .ok()?
            .flatten()
            .filter(|e| {
                // other buses have memory, sensors and lights on them, which are none of our business
                std::fs::read_to_string(e.path().join("name"))
                    .is_ok_and(|n| n.starts_with("NVIDIA i2c adapter"))
            })
            .map(|e| Path::new("/dev").join(e.file_name()))
            .collect();
        buses.sort();
        buses.into_iter().find(|bus| read_edid(bus).is_some_and(|e| e == edid))
    }

    fn read_edid(dev: &Path) -> Option<[u8; 128]> {
        let mut bus = open_at(dev, EDID_ADDR).ok()?;
        bus.write_all(&[0]).ok()?;
        let mut edid = [0u8; 128];
        bus.read_exact(&mut edid).ok()?;
        Some(edid)
    }

    fn open_bus(dev: &Path) -> Result<File, String> {
        open_at(dev, DDC_ADDR)
    }

    fn open_at(dev: &Path, address: u16) -> Result<File, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(dev)
            .map_err(|e| format!("{}: {e}", dev.display()))?;
        // SAFETY: I2C_SLAVE takes the address as a plain integer argument.
        let r = unsafe { libc::ioctl(file.as_raw_fd(), I2C_SLAVE, libc::c_ulong::from(address)) };
        if r < 0 {
            return Err(format!("{}: {}", dev.display(), std::io::Error::last_os_error()));
        }
        Ok(file)
    }

    fn read_brightness(dev: &Path) -> Option<(u16, u16)> {
        let mut bus = open_bus(dev).ok()?;
        // monitors are slow and sometimes miss the first question
        for _ in 0..3 {
            bus.write_all(&get_vcp_packet(0x10)).ok()?;
            std::thread::sleep(Duration::from_millis(50));
            let mut reply = [0u8; 11];
            if bus.read_exact(&mut reply).is_ok()
                && let Some(v) = parse_vcp_reply(0x10, &reply)
            {
                return Some(v);
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        None
    }

    pub fn list() -> Vec<Screen> {
        let mut out = backlights();
        for (n, (connector, bus, edid)) in monitors().into_iter().enumerate() {
            let Some((cur, max)) = read_brightness(&bus) else { continue };
            let name = edid_name(&edid);
            out.push(Screen {
                id: format!("ddc:{}", bus.display()),
                label: if name.is_empty() { format!("Monitor {}", n + 1) } else { name },
                monitor: connector,
                value: Some(percent(u32::from(cur), u32::from(max))),
            });
        }
        out
    }

    pub fn set(id: &str, percent: u8) -> Result<(), String> {
        if let Some(name) = id.strip_prefix("backlight:") {
            return set_backlight(name, percent);
        }
        if let Some(dev) = id.strip_prefix("ddc:") {
            let dev = Path::new(dev);
            let (_, max) = read_brightness(dev).ok_or("the monitor did not answer")?;
            let raw = (f64::from(max) * f64::from(percent) / 100.0).round() as u16;
            let mut bus = open_bus(dev)?;
            bus.write_all(&set_vcp_packet(0x10, raw)).map_err(|e| format!("the monitor refused it ({e})"))?;
            // monitors want a breather after a set before the next command
            std::thread::sleep(Duration::from_millis(50));
            return Ok(());
        }
        Err("unknown screen".into())
    }

    /// Through logind, which lets the person at the computer change it without root.
    fn set_backlight(name: &str, percent: u8) -> Result<(), String> {
        if name.contains('/') || name.starts_with('.') {
            return Err("unknown screen".into());
        }
        let max =
            read_num(&Path::new(BACKLIGHT).join(name).join("max_brightness")).ok_or("unknown screen")?;
        // never all the way to black: 1 % of the range at least, as brightnessctl's 0 % still shows something
        let raw = ((f64::from(max) * f64::from(percent) / 100.0).round() as u32).max(u32::from(percent > 0));
        let runtime =
            tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        runtime.block_on(async {
            let bus = zbus::Connection::system().await.map_err(|e| e.to_string())?;
            let session = zbus::Proxy::new(
                &bus,
                "org.freedesktop.login1",
                "/org/freedesktop/login1/session/auto",
                "org.freedesktop.login1.Session",
            )
            .await
            .map_err(|e| e.to_string())?;
            session
                .call_method("SetBrightness", &("backlight", name, raw))
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
    }
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;

    use windows_sys::Win32::Devices::Display::{
        DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
        GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR, SetMonitorBrightness,
    };
    use windows_sys::Win32::Foundation::{LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };

    use super::*;

    fn wide(s: &[u16]) -> String {
        String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
    }

    unsafe extern "system" fn each(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        // SAFETY: `data` is the Vec handed to EnumDisplayMonitors below, alive for the whole call.
        let list = unsafe { &mut *(data as *mut Vec<HMONITOR>) };
        list.push(hmon);
        1
    }

    /// Calls `f(device, index, handle, description)` for every DDC/CI-capable monitor and keeps what it gives.
    fn physical<T>(mut f: impl FnMut(&str, usize, isize, &str) -> Option<T>) -> Vec<T> {
        let mut handles: Vec<HMONITOR> = Vec::new();
        // SAFETY: the callback only pushes into `handles`, which outlives the call.
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(each),
                (&raw mut handles) as LPARAM,
            )
        };
        let mut out = Vec::new();
        for hmon in handles {
            // SAFETY: plain structs filled by the calls; sizes are set as the API wants.
            unsafe {
                let mut info: MONITORINFOEXW = std::mem::zeroed();
                info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
                GetMonitorInfoW(hmon, (&raw mut info).cast());
                let device = wide(&info.szDevice);
                let mut n = 0u32;
                if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut n) == 0 || n == 0 {
                    continue;
                }
                let mut arr: Vec<PHYSICAL_MONITOR> = vec![std::mem::zeroed(); n as usize];
                if GetPhysicalMonitorsFromHMONITOR(hmon, n, arr.as_mut_ptr()) == 0 {
                    continue;
                }
                for (i, m) in arr.iter().enumerate() {
                    // the struct is packed: copy the fields out rather than borrow them
                    let (handle, desc) = (m.hPhysicalMonitor, m.szPhysicalMonitorDescription);
                    if let Some(v) = f(&device, i, handle as isize, &wide(&desc)) {
                        out.push(v);
                    }
                }
                DestroyPhysicalMonitors(n, arr.as_ptr());
            }
        }
        out
    }

    fn levels(handle: isize) -> Option<(u32, u32, u32)> {
        let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
        // SAFETY: the handle comes from GetPhysicalMonitorsFromHMONITOR and is still open.
        let ok = unsafe { GetMonitorBrightness(handle as _, &mut lo, &mut cur, &mut hi) };
        (ok != 0).then_some((lo, cur, hi))
    }

    fn powershell(script: &str) -> Option<String> {
        crate::settings::output("powershell", &["-NoProfile", "-Command", script], Duration::from_secs(15))
    }

    pub fn list() -> Vec<Screen> {
        let mut out = physical(|device, i, handle, desc| {
            let (lo, cur, hi) = levels(handle)?;
            Some(Screen {
                id: format!("ddc:{device}:{i}"),
                label: if desc.is_empty() { device.to_owned() } else { desc.to_owned() },
                monitor: device.to_owned(),
                value: Some(percent(cur.saturating_sub(lo), hi.saturating_sub(lo))),
            })
        });
        let laptop = powershell(
            "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness).CurrentBrightness",
        );
        if let Some(value) = laptop.and_then(|t| t.lines().next()?.trim().parse::<u8>().ok()) {
            out.insert(
                0,
                Screen {
                    id: "wmi".into(),
                    label: "Built-in screen".into(),
                    monitor: String::new(),
                    value: Some(value),
                },
            );
        }
        out
    }

    pub fn set(id: &str, percent: u8) -> Result<(), String> {
        if id == "wmi" {
            let script = format!(
                "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods) | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=1; Brightness={percent}}}"
            );
            return crate::settings::run_err(
                "powershell",
                &["-NoProfile", "-Command", &script],
                Duration::from_secs(15),
            );
        }
        let Some(rest) = id.strip_prefix("ddc:") else { return Err("unknown screen".into()) };
        let (device, index) = rest.rsplit_once(':').ok_or("unknown screen")?;
        let results = physical(|d, i, handle, _| {
            if d != device || i.to_string() != index {
                return None;
            }
            let (lo, _, hi) = levels(handle).unwrap_or((0, 0, 100));
            let raw =
                lo + (f64::from(hi.saturating_sub(lo).max(1)) * f64::from(percent) / 100.0).round() as u32;
            // SAFETY: the handle is open for the length of this callback.
            let ok = unsafe { SetMonitorBrightness(handle as _, raw) };
            Some(if ok != 0 { Ok(()) } else { Err("the monitor refused it".to_owned()) })
        });
        results.into_iter().next().unwrap_or_else(|| Err("that monitor is gone".into()))
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::Screen;

    pub fn list() -> Vec<Screen> {
        Vec::new()
    }

    pub fn set(_id: &str, _percent: u8) -> Result<(), String> {
        Err("not on this system".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ddc_packets() {
        // the checksums ddcutil sends for "get brightness" and "set brightness to 50"
        assert_eq!(get_vcp_packet(0x10), [0x51, 0x82, 0x01, 0x10, 0xAC]);
        assert_eq!(set_vcp_packet(0x10, 50), [0x51, 0x84, 0x03, 0x10, 0x00, 0x32, 0x9A]);
    }

    #[test]
    fn ddc_reply() {
        let mut reply = vec![0x6E, 0x88, 0x02, 0x00, 0x10, 0x00, 0x00, 0x64, 0x00, 0x2D];
        reply.push(reply.iter().fold(0x50, |c, b| c ^ b));
        assert_eq!(parse_vcp_reply(0x10, &reply), Some((45, 100)));
        reply[10] ^= 1;
        assert_eq!(parse_vcp_reply(0x10, &reply), None);
        assert_eq!(percent(45, 100), 45);
        assert_eq!(percent(1, 0), 100);
    }

    #[test]
    fn edid_monitor_name() {
        let mut edid = vec![0u8; 128];
        edid[72..77].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
        edid[77..90].copy_from_slice(b"DELL U2720Q\n ");
        assert_eq!(edid_name(&edid), "DELL U2720Q");
        assert_eq!(edid_name(&[0u8; 10]), "");
    }

    /// Reads the monitors of this desk: `cargo test -p lum-perf -- --ignored --nocapture the_monitors`.
    #[test]
    #[ignore = "asks real monitors"]
    fn the_monitors_of_this_desk() {
        for s in list() {
            println!("{} {} {} {:?}", s.monitor, s.label, s.id, s.value);
        }
    }
}
