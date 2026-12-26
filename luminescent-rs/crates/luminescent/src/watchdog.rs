//! Lets go of the desktop when the window thread hangs. The open overlay covers every screen and holds the
//! keyboard, so an app that stopped answering behind it looked like a computer that had frozen, and people
//! reached for the power button. When one pass takes longer than [`TOO_LONG`], where it hangs goes to crash.log
//! and the log, and the app ends and starts again without its overlay.
//!
//! Nothing runs while no window is drawn: the thread sleeps until the next pass wakes it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// No honest pass takes this long; the slowest first frame is well under a second.
const TOO_LONG: Duration = Duration::from_secs(5);
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// How long the hanging thread and the log get to say where it is, before the app ends anyway.
const LAST_WORDS: Duration = Duration::from_millis(1500);

static ON: AtomicBool = AtomicBool::new(false);
static STARTS_AGAIN: AtomicBool = AtomicBool::new(true);
/// When the pass under way began, in milliseconds since [`started`] plus one; 0 between passes.
static BUSY: AtomicU64 = AtomicU64::new(0);
static PASSES: AtomicU64 = AtomicU64::new(0);
static ASLEEP: AtomicBool = AtomicBool::new(false);
static WATCHER: OnceLock<std::thread::Thread> = OnceLock::new();
static CRASH_LOG: OnceLock<PathBuf> = OnceLock::new();
static HUNG: OnceLock<PathBuf> = OnceLock::new();
static SAFE_MODE: AtomicBool = AtomicBool::new(false);
static PAGE: Mutex<String> = Mutex::new(String::new());

fn started() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// `general.restart_when_stuck`.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// `--spike hang` only wants to see it end.
pub fn set_starts_again(on: bool) {
    STARTS_AGAIN.store(on, Ordering::Relaxed);
}

/// Starts watching the calling thread, which must be the one that draws the windows.
/// `hung` is where the next start finds out about it.
pub fn start(crash_log: PathBuf, hung: PathBuf, safe_mode: bool) {
    let _ = CRASH_LOG.set(crash_log);
    let _ = HUNG.set(hung);
    SAFE_MODE.store(safe_mode, Ordering::Relaxed);
    started();
    hang::listen();
    let spawned = std::thread::Builder::new().name("lum-watchdog".into()).spawn(watch);
    match spawned {
        Ok(thread) => {
            let _ = WATCHER.set(thread.thread().clone());
        }
        Err(e) => tracing::warn!("nothing watches for a hanging window: {e}"),
    }
}

/// A pass is under way until this is dropped, also when it panics.
#[derive(Debug)]
pub struct Pass;

/// `page`: what the overlay shows, for the log.
pub fn pass(page: &str) -> Pass {
    if let Ok(mut now) = PAGE.try_lock()
        && *now != page
    {
        page.clone_into(&mut now);
    }
    BUSY.store(started().elapsed().as_millis() as u64 + 1, Ordering::SeqCst);
    PASSES.fetch_add(1, Ordering::SeqCst);
    if ASLEEP.swap(false, Ordering::SeqCst)
        && let Some(watcher) = WATCHER.get()
    {
        watcher.unpark();
    }
    Pass
}

impl Drop for Pass {
    fn drop(&mut self) {
        BUSY.store(0, Ordering::SeqCst);
    }
}

fn watch() {
    let mut seen = 0;
    loop {
        let passes = PASSES.load(Ordering::SeqCst);
        let busy = BUSY.load(Ordering::SeqCst);
        if busy == 0 && passes == seen {
            // nothing is drawn: wait for the next pass instead of looking every half second for ever
            ASLEEP.store(true, Ordering::SeqCst);
            if PASSES.load(Ordering::SeqCst) == passes {
                std::thread::park();
            }
            ASLEEP.store(false, Ordering::SeqCst);
            continue;
        }
        seen = passes;
        let now = started().elapsed().as_millis() as u64 + 1;
        if busy != 0 && now.saturating_sub(busy) > TOO_LONG.as_millis() as u64 && ON.load(Ordering::Relaxed) {
            give_up();
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

fn give_up() -> ! {
    // on a thread of its own: whatever hangs may hold a lock the log needs too
    let _ = std::thread::Builder::new().name("lum-last-words".into()).spawn(|| {
        let page = PAGE.lock().map(|p| p.clone()).unwrap_or_default();
        let text = format!("the window thread hangs (page: {page}); starting again without the overlay");
        write_crash_log(&text);
        if let Some(path) = HUNG.get() {
            let _ = std::fs::write(path, serde_json::json!({ "page": page }).to_string());
        }
        tracing::error!("{text}");
    });
    hang::say_where();
    std::thread::sleep(LAST_WORDS);
    if STARTS_AGAIN.load(Ordering::Relaxed)
        && let Err(e) = lum_platform::instance::relaunch(SAFE_MODE.load(Ordering::Relaxed))
    {
        eprintln!("Luminescent could not start again: {e}");
    }
    hang::end()
}

fn write_crash_log(text: &str) {
    use std::io::Write as _;
    let Some(path) = CRASH_LOG.get() else { return };
    let file = std::fs::OpenOptions::new().create(true).append(true).open(path);
    let _ = file.and_then(|mut f| {
        writeln!(f, "{text}")?;
        f.sync_data()
    });
}

#[cfg(unix)]
mod hang {
    use std::sync::atomic::{AtomicU64, Ordering};

    static DRAWS: AtomicU64 = AtomicU64::new(0);

    extern "C" fn tell(_signal: libc::c_int) {
        // This allocates, which a signal handler should not. It only ever runs in a thread that has hung for
        // seconds, in a process that is killed right after; if it hangs as well, nothing is lost.
        let trace = std::backtrace::Backtrace::force_capture();
        super::write_crash_log(&format!("where it hangs:\n{trace}"));
    }

    pub fn listen() {
        // SAFETY: only asks for the calling thread's own handle.
        DRAWS.store(unsafe { libc::pthread_self() } as u64, Ordering::SeqCst);
        // SAFETY: a zeroed sigaction is valid; the handler is a plain extern "C" function that stays.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = tell as extern "C" fn(libc::c_int) as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigaction(libc::SIGUSR2, &action, std::ptr::null_mut());
        }
    }

    pub fn say_where() {
        let thread = DRAWS.load(Ordering::SeqCst);
        if thread != 0 {
            // SAFETY: the thread that draws lives as long as the process.
            unsafe { libc::pthread_kill(thread as libc::pthread_t, libc::SIGUSR2) };
        }
    }

    /// At once, without running anything of the app's: the desktop takes our surfaces away with the process.
    pub fn end() -> ! {
        // SAFETY: ends this process only.
        unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
        std::process::abort()
    }
}

#[cfg(not(unix))]
mod hang {
    pub fn listen() {}
    pub fn say_where() {}
    pub fn end() -> ! {
        std::process::abort()
    }
}
