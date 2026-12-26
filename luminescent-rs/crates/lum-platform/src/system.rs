//! Small system readings: how long since the last key press or mouse move, and which programs are running.

use std::collections::BTreeSet;
use std::time::Instant;

/// Seconds since the user last did anything. Windows knows, and so do most Wayland desktops (`idle.rs`). Where one does
/// not say, the mouse standing still is the best guess (from Hyprland, which knows where it is).
pub struct IdleClock {
    /// A playing video counts as being here.
    pub respect_inhibitors: bool,
    /// Where the pointer last was, and since when (Wayland's guess; Windows asks the system).
    #[cfg_attr(windows, allow(dead_code))]
    last: Option<((i32, i32), Instant)>,
}

impl Default for IdleClock {
    fn default() -> IdleClock {
        IdleClock::new()
    }
}

impl IdleClock {
    pub fn new() -> IdleClock {
        IdleClock { respect_inhibitors: true, last: None }
    }

    /// Asks the system (a socket call on Hyprland), so call it off the UI thread.
    pub fn seconds(&mut self) -> f64 {
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::SystemInformation::GetTickCount;
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
            let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
            // SAFETY: the struct is sized as the call wants and lives for it.
            if unsafe { GetLastInputInfo(&mut info) } != 0 {
                // SAFETY: no preconditions.
                let now = unsafe { GetTickCount() };
                return f64::from(now.wrapping_sub(info.dwTime)) / 1000.0;
            }
            0.0
        }
        #[cfg(not(windows))]
        {
            #[cfg(target_os = "linux")]
            if let Some(secs) = crate::idle::seconds(self.respect_inhibitors) {
                return secs;
            }
            let pos = cursor();
            let now = Instant::now();
            match (&self.last, pos) {
                (Some((was, since)), Some(p)) if *was == p => {
                    return now.duration_since(*since).as_secs_f64();
                }
                (_, Some(p)) => self.last = Some((p, now)),
                _ => {}
            }
            self.last.map_or(0.0, |(_, since)| now.duration_since(since).as_secs_f64())
        }
    }
}

#[cfg(target_os = "linux")]
fn cursor() -> Option<(i32, i32)> {
    lum_hypr::Hypr::from_env()?.cursor_pos()
}

#[cfg(not(any(target_os = "linux", windows)))]
fn cursor() -> Option<(i32, i32)> {
    None
}

/// The lowercase names of every running program, with and without `.exe` on Windows, for "is it running?"
pub fn process_names() -> BTreeSet<String> {
    imp::process_names()
}

/// The processes that go by this name.
#[cfg(target_os = "linux")]
pub(crate) fn pids_of(name: &str) -> Vec<i32> {
    imp::pids_of(name)
}

/// Whether this program runs with administrator rights (root on Linux, an elevated token on Windows). The vault
/// refuses to open then: files it decrypted would belong to the administrator.
pub fn elevated() -> bool {
    imp::elevated()
}

#[cfg(target_os = "linux")]
mod imp {
    use std::collections::BTreeSet;

    pub fn elevated() -> bool {
        // SAFETY: geteuid has no preconditions and can not fail.
        unsafe { libc::geteuid() == 0 }
    }

    pub fn process_names() -> BTreeSet<String> {
        processes().flat_map(|(_, names)| names).collect()
    }

    /// Every process with its names in lowercase: the one it goes by (15 letters at most) and its program file's.
    fn processes() -> impl Iterator<Item = (i32, Vec<String>)> {
        std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|entry| {
            let pid = entry.file_name().to_string_lossy().parse().ok()?;
            let path = entry.path();
            let comm = std::fs::read_to_string(path.join("comm")).ok().map(|c| c.trim().to_lowercase());
            let exe = std::fs::read_link(path.join("exe")).ok();
            let exe = exe.and_then(|e| Some(e.file_name()?.to_string_lossy().to_lowercase()));
            Some((pid, comm.into_iter().chain(exe).collect()))
        })
    }

    pub fn pids_of(name: &str) -> Vec<i32> {
        let name = name.trim().to_lowercase();
        // this one and the ones the system starts everything with stay out of it
        let own = std::process::id() as i32;
        let is_it = |(pid, names): &(i32, Vec<String>)| {
            *pid > 1 && *pid != own && !name.is_empty() && (names.contains(&name) || is_script(*pid, &name))
        };
        processes().filter(is_it).map(|(pid, _)| pid).collect()
    }

    /// A program that is a script runs as its interpreter; a name over 15 letters is only whole on its command line.
    fn is_script(pid: i32, name: &str) -> bool {
        if name.len() <= 15 {
            return false;
        }
        let Ok(line) = std::fs::read(format!("/proc/{pid}/cmdline")) else { return false };
        line.split(|b| *b == 0).take(2).any(|word| {
            let word = String::from_utf8_lossy(word).to_lowercase();
            word.rsplit('/').next() == Some(name)
        })
    }
}

#[cfg(windows)]
mod imp {
    use std::collections::BTreeSet;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };

    pub fn elevated() -> bool {
        // SAFETY: no arguments; it only looks at this process's token.
        unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
    }

    pub fn process_names() -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        // SAFETY: a snapshot handle we close below; the entry struct is sized as the calls want.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return names;
            }
            let mut entry = std::mem::zeroed::<PROCESSENTRY32W>();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut entry) != 0;
            while ok {
                let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
                if !name.is_empty() {
                    if let Some(bare) = name.strip_suffix(".exe") {
                        names.insert(bare.to_owned());
                    }
                    names.insert(name);
                }
                ok = Process32NextW(snap, &mut entry) != 0;
            }
            CloseHandle(snap);
        }
        names
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    pub fn elevated() -> bool {
        false
    }

    pub fn process_names() -> std::collections::BTreeSet<String> {
        Default::default()
    }
}

/// This computer's name on the network, as `socket.gethostname()`; empty when it can not be told.
pub fn hostname() -> String {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(not(windows))]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .unwrap_or_default();
    name.trim().to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "linux")]
    fn this_test_is_a_running_program() {
        let names = super::process_names();
        let me = std::env::current_exe().expect("exe");
        let me = me.file_name().expect("name").to_string_lossy().to_lowercase();
        assert!(names.contains(&me), "{me} in {} names", names.len());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_long_name_is_closed_and_a_pattern_closes_nothing() {
        let dir = tempfile::tempdir().expect("temp");
        let program = dir.path().join("lum-test-sleeper-with-a-long-name");
        std::fs::write(&program, "read line\n").expect("written");
        let mut child = std::process::Command::new("sh")
            .arg(&program)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .expect("started");
        // a moment until it is there under its name
        let name = "Lum-Test-Sleeper-With-A-Long-Name";
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while super::pids_of(name).is_empty() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!crate::control::close_program("lum-test-sleeper.*", false));
        assert!(!crate::control::close_program("lum-test-sleep", false));
        assert!(crate::control::close_program(name, false));
        assert!(!child.wait().expect("ended").success());
        assert!(!crate::control::close_program(name, false));
    }
}
