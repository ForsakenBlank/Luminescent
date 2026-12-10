//! One Luminescent per data folder: two copies would fight over hotkeys and overwrite each other's files.
//!
//! The lock is an OS file lock on `data/instance.lock`, so it goes away by itself when the process ends, even
//! after a crash, and there is never a stale lock to clean up.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

/// Held for as long as the app runs.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

/// Takes the lock, waiting up to `wait` for another copy to let go (a restart hands over within a second or
/// two). `None` means another copy is running.
pub fn acquire(path: &Path, wait: Duration) -> io::Result<Option<InstanceLock>> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(InstanceLock { _file: file })),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(100))
            }
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// Starts this program again, on its own, after this copy has let go of the lock (tray → Restart, or Restart in
/// safe mode from the palette). The new copy outlives this one.
pub fn relaunch(safe_mode: bool) -> io::Result<()> {
    relaunch_from(&std::env::current_exe()?, safe_mode)
}

/// Starts `exe` the same way: after an update, the new program in the swapped folder.
pub fn relaunch_from(exe: &Path, safe_mode: bool) -> io::Result<()> {
    let mut command = std::process::Command::new(exe);
    command.env_remove("LUMINESCENT_SAFE_MODE");
    if safe_mode {
        command.env("LUMINESCENT_SAFE_MODE", "1");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // a session of its own, so it does not go when the terminal this copy came from closes
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        command.creation_flags(DETACHED_PROCESS);
    }
    command.stdin(std::process::Stdio::null()).spawn().map(drop)
}

/// May this process make and rename folders in `dir`? The same question as Python's `os.access(dir, W_OK)`:
/// the permission bits on Linux, the read-only flag on Windows.
pub fn can_write(dir: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c_path) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else { return false };
        // SAFETY: access only reads the NUL-terminated path for the length of the call
        unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 }
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::fs::metadata(dir).is_ok_and(|m| !m.permissions().readonly())
    }
}

/// Windows: runs the update's swap script on its own, with no window, so it outlives this process (which has
/// to quit before its folder can be moved).
pub fn start_swap_script(script: &Path) -> io::Result<()> {
    let mut command = std::process::Command::new("cmd");
    command.arg("/c").arg(script).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        command.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }
    command.spawn().map(drop)
}

/// A release build on Windows has no console of its own, so `ctl`, `--smoke` and the other command lines borrow
/// the one they were started from, if any, for what they print.
pub fn attach_parent_console() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: plain call with a constant; failing (no parent console) is fine and leaves things as they were
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_holder_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instance.lock");
        let first = acquire(&path, Duration::ZERO).unwrap();
        assert!(first.is_some());
        assert!(acquire(&path, Duration::from_millis(150)).unwrap().is_none());
        drop(first);
        assert!(acquire(&path, Duration::ZERO).unwrap().is_some());
    }

    #[test]
    fn a_temp_folder_can_be_written() {
        let dir = tempfile::tempdir().unwrap();
        assert!(can_write(dir.path()));
        assert!(!can_write(&dir.path().join("missing")));
    }
}
