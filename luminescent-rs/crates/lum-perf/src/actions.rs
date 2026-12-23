//! What can be done to a process: its priority, which cores it may use, ending it. Changing another user's
//! process needs root on Linux; that goes through the helper (phase 11's tweaks), not through here.

use crate::sample::Priority;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ActionError {
    #[error("not allowed (it belongs to another user or the system)")]
    Denied,
    #[error("that process has ended")]
    Gone,
    #[error("{0}")]
    Other(String),
}

pub fn set_priority(pid: u32, level: Priority) -> Result<(), ActionError> {
    imp::set_priority(pid, level)
}

/// Whether a priority that was lowered can be raised to `level` again without root. A stock Linux says no, so an app
/// Game mode lowered would stay slow until it is restarted.
pub fn can_raise_to(level: Priority) -> bool {
    imp::can_raise_to(level)
}

/// Lets the process run only on these cores (numbered from 0).
pub fn set_affinity(pid: u32, cores: &[usize]) -> Result<(), ActionError> {
    if cores.is_empty() {
        return Err(ActionError::Other("pick at least one core".into()));
    }
    imp::set_affinity(pid, cores)
}

/// The cores the process may run on now.
pub fn affinity(pid: u32) -> Result<Vec<usize>, ActionError> {
    imp::affinity(pid)
}

/// Asks the process to end, or ends it at once with `force`. A process that is already gone is fine.
pub fn end_process(pid: u32, force: bool) -> Result<(), ActionError> {
    match imp::end_process(pid, force) {
        Err(ActionError::Gone) => Ok(()),
        other => other,
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{ActionError, Priority};

    fn last_error() -> ActionError {
        let e = std::io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EPERM | libc::EACCES) => ActionError::Denied,
            Some(libc::ESRCH) => ActionError::Gone,
            _ => ActionError::Other(e.to_string()),
        }
    }

    pub fn can_raise_to(level: Priority) -> bool {
        let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: the call fills the struct; geteuid only reads.
        let (r, root) = unsafe { (libc::getrlimit(libc::RLIMIT_NICE, &mut limit), libc::geteuid() == 0) };
        // the limit counts the other way round: 20 is nice 0
        root || (r == 0 && 20 - limit.rlim_cur.min(40) as i32 <= level.nice())
    }

    pub fn set_priority(pid: u32, level: Priority) -> Result<(), ActionError> {
        // SAFETY: setpriority takes plain numbers.
        let r = unsafe { libc::setpriority(libc::PRIO_PROCESS, pid, level.nice()) };
        if r == 0 { Ok(()) } else { Err(last_error()) }
    }

    pub fn set_affinity(pid: u32, cores: &[usize]) -> Result<(), ActionError> {
        // SAFETY: a zeroed cpu_set_t is the empty set; CPU_SET only writes inside it.
        let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        for &c in cores {
            // SAFETY: as above; CPU_SET ignores numbers past the set's size.
            unsafe { libc::CPU_SET(c, &mut set) };
        }
        // SAFETY: the set is valid for the size given.
        let r = unsafe {
            libc::sched_setaffinity(pid as libc::pid_t, std::mem::size_of::<libc::cpu_set_t>(), &set)
        };
        if r == 0 { Ok(()) } else { Err(last_error()) }
    }

    pub fn affinity(pid: u32) -> Result<Vec<usize>, ActionError> {
        // SAFETY: the kernel fills the zeroed set.
        let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        let r = unsafe {
            libc::sched_getaffinity(pid as libc::pid_t, std::mem::size_of::<libc::cpu_set_t>(), &mut set)
        };
        if r != 0 {
            return Err(last_error());
        }
        // SAFETY: CPU_ISSET only reads the set.
        Ok((0..libc::CPU_SETSIZE as usize).filter(|&c| unsafe { libc::CPU_ISSET(c, &set) }).collect())
    }

    pub fn end_process(pid: u32, force: bool) -> Result<(), ActionError> {
        if pid == 0 || pid > i32::MAX as u32 {
            return Err(ActionError::Gone);
        }
        let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
        // SAFETY: kill takes plain numbers; pid 0 and negative pids (groups) are refused above.
        let r = unsafe { libc::kill(pid as libc::pid_t, signal) };
        if r == 0 { Ok(()) } else { Err(last_error()) }
    }
}

#[cfg(windows)]
mod imp {
    use super::{ActionError, Priority};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, GetLastError, HANDLE,
    };
    use windows_sys::Win32::System::Threading::{
        ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, GetProcessAffinityMask,
        HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, OpenProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_TERMINATE, SetPriorityClass,
        SetProcessAffinityMask, TerminateProcess,
    };

    fn last_error() -> ActionError {
        // SAFETY: reads the thread's last error.
        match unsafe { GetLastError() } {
            ERROR_ACCESS_DENIED => ActionError::Denied,
            ERROR_INVALID_PARAMETER => ActionError::Gone,
            code => ActionError::Other(std::io::Error::from_raw_os_error(code as i32).to_string()),
        }
    }

    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle came from OpenProcess and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn open(pid: u32, access: u32) -> Result<Handle, ActionError> {
        // SAFETY: OpenProcess takes plain numbers and returns null on failure.
        let h = unsafe { OpenProcess(access, 0, pid) };
        if h.is_null() { Err(last_error()) } else { Ok(Handle(h)) }
    }

    pub fn can_raise_to(_level: Priority) -> bool {
        true
    }

    pub fn set_priority(pid: u32, level: Priority) -> Result<(), ActionError> {
        let class = match level {
            Priority::Idle | Priority::Low => IDLE_PRIORITY_CLASS,
            Priority::Below => BELOW_NORMAL_PRIORITY_CLASS,
            Priority::Normal => NORMAL_PRIORITY_CLASS,
            Priority::Above => ABOVE_NORMAL_PRIORITY_CLASS,
            Priority::High => HIGH_PRIORITY_CLASS,
        };
        let h = open(pid, PROCESS_SET_INFORMATION)?;
        // SAFETY: a process handle opened with the right to set information.
        if unsafe { SetPriorityClass(h.0, class) } != 0 { Ok(()) } else { Err(last_error()) }
    }

    pub fn set_affinity(pid: u32, cores: &[usize]) -> Result<(), ActionError> {
        let mask = cores.iter().filter(|&&c| c < usize::BITS as usize).fold(0usize, |m, &c| m | (1 << c));
        let h = open(pid, PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION)?;
        // SAFETY: as above.
        if unsafe { SetProcessAffinityMask(h.0, mask) } != 0 { Ok(()) } else { Err(last_error()) }
    }

    pub fn affinity(pid: u32) -> Result<Vec<usize>, ActionError> {
        let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let (mut mine, mut system) = (0usize, 0usize);
        // SAFETY: two plain numbers the call fills in.
        if unsafe { GetProcessAffinityMask(h.0, &mut mine, &mut system) } == 0 {
            return Err(last_error());
        }
        Ok((0..usize::BITS as usize).filter(|c| mine & (1 << c) != 0).collect())
    }

    pub fn end_process(pid: u32, _force: bool) -> Result<(), ActionError> {
        // Windows has no polite "please end": psutil's terminate() ends it at once as well
        let h = open(pid, PROCESS_TERMINATE)?;
        // SAFETY: a process handle opened with the right to end it.
        if unsafe { TerminateProcess(h.0, 1) } != 0 { Ok(()) } else { Err(last_error()) }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::{ActionError, Priority};

    fn none<T>() -> Result<T, ActionError> {
        Err(ActionError::Other("not available here".into()))
    }

    pub fn can_raise_to(_level: Priority) -> bool {
        false
    }

    pub fn set_priority(_pid: u32, _level: Priority) -> Result<(), ActionError> {
        none()
    }

    pub fn set_affinity(_pid: u32, _cores: &[usize]) -> Result<(), ActionError> {
        none()
    }

    pub fn affinity(_pid: u32) -> Result<Vec<usize>, ActionError> {
        none()
    }

    pub fn end_process(_pid: u32, _force: bool) -> Result<(), ActionError> {
        none()
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn priority_names_like_python() {
        assert_eq!(Priority::of_nice(0), Priority::Normal);
        assert_eq!(Priority::of_nice(-20), Priority::High);
        assert_eq!(Priority::of_nice(-3), Priority::Normal);
        assert_eq!(Priority::of_nice(-5), Priority::Above);
        assert_eq!(Priority::of_nice(3), Priority::Below);
        assert_eq!(Priority::of_nice(10), Priority::Low);
        assert_eq!(Priority::of_nice(19), Priority::Idle);
        assert_eq!(Priority::from_key("below").map(Priority::label), Some("Below normal"));
    }

    #[test]
    fn acts_on_a_child_process() {
        let mut child = std::process::Command::new("sleep").arg("30").spawn().expect("sleep runs");
        let pid = child.id();
        set_priority(pid, Priority::Low).expect("lowering is always allowed");
        let cores = affinity(pid).expect("reads its cores");
        assert!(!cores.is_empty());
        set_affinity(pid, &cores[..1]).expect("narrows its cores");
        assert_eq!(affinity(pid).expect("reads again"), cores[..1].to_vec());
        assert!(set_affinity(pid, &[]).is_err());
        end_process(pid, false).expect("asks it to end");
        let status = child.wait().expect("it ends");
        assert!(!status.success());
        assert_eq!(end_process(pid, true), Ok(()), "already gone is fine");
    }
}
