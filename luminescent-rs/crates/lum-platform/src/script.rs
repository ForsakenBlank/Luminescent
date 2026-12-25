//! What a script of your own prints, for the boxes on the dashboard: read off the UI thread, with an end to how long it may
//! take and how much it may print.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// More than a box can ever show.
const MOST: usize = 64 * 1024;

fn command(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd");
        // no console window
        c.args(["/c", line]).creation_flags(0x0800_0000);
        c
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let mut c = Command::new("sh");
        // a group of its own, so what the script started can be stopped with it
        c.args(["-c", line]).process_group(0);
        c
    }
}

/// Stops it and all it started, also what does not listen when it is asked to end.
fn end(child: &mut Child) {
    crate::runner::stop(child);
    #[cfg(unix)]
    {
        std::thread::sleep(Duration::from_millis(100));
        // SAFETY: a plain syscall on the group `command` made. The child was not waited for, so the number is still its.
        unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
    }
    let _ = child.wait();
}

/// What was printed so far, and whether that is all of it.
#[derive(Default)]
struct Printed {
    bytes: Vec<u8>,
    ended: bool,
}

/// Reads up to a little more than [`MOST`] on a thread.
fn read(mut from: impl Read + Send + 'static) -> Arc<Mutex<Printed>> {
    let printed = Arc::new(Mutex::new(Printed::default()));
    let to = printed.clone();
    std::thread::spawn(move || {
        let mut chunk = [0; 4096];
        loop {
            let n = from.read(&mut chunk).unwrap_or(0);
            let Ok(mut to) = to.lock() else { return };
            to.bytes.extend_from_slice(&chunk[..n]);
            if n == 0 || to.bytes.len() > MOST {
                to.ended = true;
                return;
            }
        }
    });
    printed
}

/// All of it once the script has ended. Something it left running can keep the output open: that is not waited for.
fn rest(printed: &Mutex<Printed>) -> Vec<u8> {
    let until = Instant::now() + Duration::from_millis(300);
    loop {
        let Ok(mut now) = printed.lock() else { return Vec::new() };
        if now.ended || Instant::now() >= until {
            return std::mem::take(&mut now.bytes);
        }
        drop(now);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs a line in the shell and gives back what it printed. `Err` says in a few words what went wrong.
pub fn output(line: &str, limit: Duration) -> Result<String, String> {
    let mut child = command(line)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("It could not start: {e}"))?;
    let (out, err) = (child.stdout.take().map(read), child.stderr.take().map(read));
    let (Some(out), Some(err)) = (out, err) else { return Err("Its output can not be read.".into()) };
    let until = Instant::now() + limit;
    let status = loop {
        if out.lock().is_ok_and(|p| p.bytes.len() > MOST) {
            end(&mut child);
            return Err(format!("It prints more than {} kB. Let it print less.", MOST / 1024));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= until => {
                end(&mut child);
                return Err(format!("It took longer than {} seconds and was stopped.", limit.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(format!("It could not be waited for: {e}")),
        }
    };
    let printed = rest(&out);
    if printed.len() > MOST {
        return Err(format!("It prints more than {} kB. Let it print less.", MOST / 1024));
    }
    if !status.success() {
        let said = String::from_utf8_lossy(&rest(&err)).into_owned();
        let last = said.lines().rev().map(str::trim).find(|l| !l.is_empty());
        return Err(match (last, status.code()) {
            (Some(last), _) => last.chars().take(300).collect(),
            (None, Some(code)) => format!("It ended with code {code}."),
            (None, None) => "It was stopped.".to_owned(),
        });
    }
    Ok(String::from_utf8_lossy(&printed).into_owned())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn what_it_prints_or_why_it_did_not() {
        assert_eq!(output("echo hello; echo there >&2", LONG).as_deref(), Ok("hello\n"));
        let missing = output("no-such-program-anywhere", LONG).unwrap_err();
        assert!(missing.contains("not found"), "{missing}");
        assert_eq!(output("exit 3", LONG).unwrap_err(), "It ended with code 3.");
    }

    #[test]
    fn one_that_hangs_or_floods_is_stopped() {
        let start = Instant::now();
        let hangs = output("trap '' TERM; sleep 60 & sleep 60", Duration::from_secs(1)).unwrap_err();
        assert_eq!(hangs, "It took longer than 1 seconds and was stopped.");
        let floods = output("head -c 10000000 /dev/zero; sleep 60", LONG).unwrap_err();
        assert!(floods.contains("more than 64 kB"), "{floods}");
        let left = output("sleep 60 & echo done", LONG);
        assert_eq!(left.as_deref(), Ok("done\n"), "what it leaves running keeps the output open");
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
