//! Starting, stopping and finding the small programs the desktop writers use.

use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A running program of this user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub args: Vec<String>,
}

/// Starts a program that keeps running (a wallpaper, a shell) in a group of its own, so it outlives us and a
/// stop can reach what it started.
pub fn spawn_quiet(program: &Path, args: &[String]) -> io::Result<Child> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut cmd);
    cmd.spawn()
}

#[cfg(unix)]
fn detach(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

#[cfg(windows)]
fn detach(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
}

/// Asks the program to end and waits for it on a small thread, so it does not linger.
pub fn stop_child(mut child: Child) {
    if matches!(child.try_wait(), Ok(None)) {
        terminate(child.id());
    }
    lum_platform::runner::reap(child);
}

#[cfg(unix)]
pub fn terminate(pid: u32) -> bool {
    // SAFETY: a plain signal to a process id; at worst the process is already gone.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) == 0 }
}

#[cfg(windows)]
pub fn terminate(pid: u32) -> bool {
    Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Runs a program to its end for at most `limit`. `Err` carries what it said when it failed.
pub fn run(program: &Path, args: &[String], limit: Duration) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
    let end = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let out = child.wait_with_output().map_err(|e| e.to_string())?;
                let said = [out.stderr, out.stdout]
                    .into_iter()
                    .map(|b| String::from_utf8_lossy(&b).trim().to_owned())
                    .find(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("exit code {}", status.code().unwrap_or(-1)));
                return Err(tail(&said, 300));
            }
            Ok(None) if Instant::now() >= end => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} took too long", program.display()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Runs a program to its end for at most `limit` and gives back what it printed.
pub fn output(program: &Path, args: &[String], limit: Duration) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", program.display()))?;
    let end = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let out = child.wait_with_output().map_err(|e| e.to_string())?;
                return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
            }
            Ok(None) if Instant::now() >= end => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} took too long", program.display()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Sends `signal` to every program of this user called `name` (Linux). Gives back how many were told.
#[cfg(unix)]
pub fn signal_named(name: &str, signal: i32) -> usize {
    my_processes()
        .iter()
        .filter(|p| p.args.first().is_some_and(|a| Path::new(a).file_name().is_some_and(|n| n == name)))
        // SAFETY: a plain signal to a process id; at worst the process is already gone.
        .filter(|p| unsafe { libc::kill(p.pid as libc::pid_t, signal) == 0 })
        .count()
}

fn tail(text: &str, n: usize) -> String {
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(n)).collect()
}

/// Every process of this user with its command line (Linux; empty elsewhere).
pub fn my_processes() -> Vec<Proc> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: getuid has no failure case.
        let me = unsafe { libc::getuid() };
        let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
        dir.filter_map(Result::ok)
            .filter_map(|e| {
                let pid: u32 = e.file_name().to_str()?.parse().ok()?;
                if e.metadata().ok()?.uid() != me {
                    return None;
                }
                let raw = std::fs::read(e.path().join("cmdline")).ok()?;
                let args = raw.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
                Some(Proc { pid, args })
            })
            .collect()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}
