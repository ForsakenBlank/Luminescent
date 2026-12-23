//! The sampler on a thread of its own, running only while something wants numbers: a page or panel on screen,
//! the HUD, alerts, rules, automatic Game mode or an automation threshold. Each of those says what it wants
//! under its own name; the thread samples as often as the most eager one asks, with processes when any of them
//! wants processes, and stops (dropping its counters, NVML and the Windows counters) a while after the last one
//! goes away.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::sample::Sample;
use crate::sampler::Sampler;

/// Called after every sample for a demand that gave one (a window's repaint).
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// How long the thread waits for a new demand before it ends.
const IDLE_EXIT: Duration = Duration::from_secs(10);
/// The shortest rest between two samples, however eager the demand.
const MIN_REST: Duration = Duration::from_millis(200);
/// The first sample comes this long after the counters were first read, so its rates mean something.
const PRIME: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Want {
    pub every: Duration,
    pub procs: bool,
}

impl Want {
    /// A sample every `secs` seconds (never more often than twice a second, like Python's interval).
    pub fn every(secs: f64) -> Want {
        Want { every: Duration::from_secs_f64(secs.max(0.5)), procs: false }
    }

    pub fn with_procs(self, procs: bool) -> Want {
        Want { procs, ..self }
    }
}

struct Demand {
    want: Want,
    until: Option<Instant>,
    waker: Option<Waker>,
}

#[derive(Default)]
struct State {
    demands: HashMap<&'static str, Demand>,
    latest: Option<(Arc<Sample>, Instant)>,
    seq: u64,
    running: bool,
    kick: bool,
    quit: bool,
    uses_nvml: Option<bool>,
    idle_exit: Option<Duration>,
    /// Tests and the widget gallery: demands are kept but nothing is measured; samples come from `publish`.
    offline: bool,
}

impl State {
    fn prune(&mut self, now: Instant) {
        self.demands.retain(|_, d| d.until.is_none_or(|u| u > now));
    }

    fn combined(&self) -> Option<Want> {
        self.demands
            .values()
            .map(|d| d.want)
            .reduce(|a, b| Want { every: a.every.min(b.every), procs: a.procs || b.procs })
    }
}

struct Shared {
    state: Mutex<State>,
    cv: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A handle to the sampler service; clones share it.
#[derive(Clone)]
pub struct Perf {
    shared: Arc<Shared>,
}

impl Default for Perf {
    fn default() -> Self {
        Perf::new()
    }
}

impl std::fmt::Debug for Perf {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Perf").field("running", &self.is_running()).finish()
    }
}

impl Perf {
    pub fn new() -> Perf {
        Perf { shared: Arc::new(Shared { state: Mutex::new(State::default()), cv: Condvar::new() }) }
    }

    /// For tests: end the thread sooner when nothing wants it.
    pub fn with_idle_exit(idle: Duration) -> Perf {
        let perf = Perf::new();
        perf.shared.lock().idle_exit = Some(idle);
        perf
    }

    /// A handle that never measures: what is wanted is only remembered, and samples come from
    /// [`Perf::publish`]. For tests and the widget gallery.
    pub fn offline() -> Perf {
        let perf = Perf::new();
        perf.shared.lock().offline = true;
        perf
    }

    /// Hands out a sample as if the thread had taken it (an offline handle's only source of numbers).
    pub fn publish(&self, sample: Sample) {
        let wakers: Vec<Waker> = {
            let mut st = self.shared.lock();
            st.latest = Some((Arc::new(sample), Instant::now()));
            st.seq += 1;
            self.shared.cv.notify_all();
            st.demands.values().filter_map(|d| d.waker.clone()).collect()
        };
        for wake in wakers {
            wake();
        }
    }

    /// What is wanted now, all demands together (`None`: nothing).
    pub fn wanted(&self) -> Option<Want> {
        let mut st = self.shared.lock();
        st.prune(Instant::now());
        st.combined()
    }

    /// Says what `who` wants from now on (`None`: nothing). A waker is called after every sample.
    pub fn want(&self, who: &'static str, want: Option<Want>, waker: Option<Waker>) {
        self.set(who, want.map(|want| Demand { want, until: None, waker }));
    }

    /// Wants samples for a while: for something that polls (the automation threshold trigger asks every two
    /// seconds and lets the lease run out when it stops).
    pub fn lease(&self, who: &'static str, want: Want, length: Duration) {
        self.set(who, Some(Demand { want, until: Some(Instant::now() + length), waker: None }));
    }

    fn set(&self, who: &'static str, demand: Option<Demand>) {
        let mut st = self.shared.lock();
        st.prune(Instant::now());
        let before = st.combined();
        match demand {
            Some(d) => {
                st.demands.insert(who, d);
            }
            None => {
                st.demands.remove(who);
            }
        }
        let after = st.combined();
        if after.is_some() && after != before {
            st.kick = true;
            self.shared.cv.notify_all();
        }
        if after.is_some() && !st.running && !st.offline {
            st.running = true;
            st.kick = false;
            let shared = self.shared.clone();
            let started = std::thread::Builder::new().name("lum-perf".into()).spawn(move || run(&shared));
            if let Err(e) = started {
                st.running = false;
                tracing::error!("the performance sampler could not start: {e}");
            }
        }
    }

    /// The newest sample, if there has been one.
    pub fn latest(&self) -> Option<Arc<Sample>> {
        self.shared.lock().latest.as_ref().map(|(s, _)| s.clone())
    }

    /// Counts the samples taken, so a window knows when there is a new one.
    pub fn seq(&self) -> u64 {
        self.shared.lock().seq
    }

    /// Waits until there is a sample newer than `seq`, at most `timeout`.
    pub fn wait_newer(&self, seq: u64, timeout: Duration) -> Option<Arc<Sample>> {
        let st = self.shared.lock();
        let (st, _) = self
            .shared
            .cv
            .wait_timeout_while(st, timeout, |s| s.seq <= seq && !s.quit)
            .unwrap_or_else(|e| e.into_inner());
        (st.seq > seq).then(|| st.latest.as_ref().map(|(s, _)| s.clone())).flatten()
    }

    /// A sample taken within `max_age`, waiting up to `wait` for the next one when the newest is older. Call it
    /// from a worker thread, never the UI thread.
    pub fn fresh(&self, max_age: Duration, wait: Duration) -> Option<Arc<Sample>> {
        let seq = {
            let st = self.shared.lock();
            if let Some((s, at)) = &st.latest
                && at.elapsed() <= max_age
            {
                return Some(s.clone());
            }
            st.seq
        };
        self.wait_newer(seq, wait)
    }

    /// Whether the thread is there (it ends a while after nothing wants it).
    pub fn is_running(&self) -> bool {
        self.shared.lock().running
    }

    /// Whether NVIDIA cards are read through NVML; `None` until there was a sample.
    pub fn uses_nvml(&self) -> Option<bool> {
        self.shared.lock().uses_nvml
    }

    /// Stops the thread for good (the app is quitting).
    pub fn shutdown(&self) {
        let mut st = self.shared.lock();
        st.quit = true;
        st.demands.clear();
        self.shared.cv.notify_all();
    }
}

/// The thread: waits for a demand, samples, rests, and ends when nothing has wanted it for a while.
fn run(shared: &Shared) {
    let mut sampler: Option<Sampler> = None;
    let mut had_procs = false;
    loop {
        let want = {
            let mut st = shared.lock();
            loop {
                st.prune(Instant::now());
                if st.quit {
                    st.running = false;
                    return;
                }
                if let Some(want) = st.combined() {
                    st.kick = false;
                    break want;
                }
                // whoever kicked is gone again. With the kick left standing the wait below ends before it starts,
                // and this loop spins with the lock held: the window thread then waits for it for ever.
                st.kick = false;
                let idle = st.idle_exit.unwrap_or(IDLE_EXIT);
                let (next, timeout) = shared
                    .cv
                    .wait_timeout_while(st, idle, |s| !s.kick && !s.quit)
                    .unwrap_or_else(|e| e.into_inner());
                st = next;
                if timeout.timed_out() && st.combined().is_none() {
                    st.running = false;
                    return;
                }
            }
        };
        // rates need two looks: the first one is thrown away, or every app was at 0 % and the graphs dipped. The same
        // when apps are wanted again after a while
        if sampler.is_none() || (want.procs && !had_procs) {
            let fresh = sampler.get_or_insert_with(Sampler::new);
            if catch_unwind(AssertUnwindSafe(|| fresh.sample(want.procs, false))).is_err() {
                sampler = None;
            }
            let st = shared.lock();
            let _ = shared.cv.wait_timeout_while(st, PRIME, |s| !s.quit);
        }
        had_procs = want.procs;
        let s = sampler.get_or_insert_with(Sampler::new);
        let started = Instant::now();
        match catch_unwind(AssertUnwindSafe(|| s.sample(want.procs, true))) {
            Ok(sample) => {
                crate::reads::rest();
                let wakers: Vec<Waker> = {
                    let mut st = shared.lock();
                    st.latest = Some((Arc::new(sample), Instant::now()));
                    st.seq += 1;
                    st.uses_nvml = Some(s.uses_nvml());
                    shared.cv.notify_all();
                    st.demands.values().filter_map(|d| d.waker.clone()).collect()
                };
                for wake in wakers {
                    wake();
                }
            }
            Err(_) => {
                tracing::error!("measuring failed; starting the sampler again");
                sampler = None;
            }
        }
        // a new demand cuts the rest short, but never below the shortest: whatever asks, and however often, the
        // drivers are not asked more than a few times a second
        let st = shared.lock();
        let (st, _) =
            shared.cv.wait_timeout_while(st, MIN_REST, |s| !s.quit).unwrap_or_else(|e| e.into_inner());
        let rest = want.every.saturating_sub(started.elapsed());
        let _ = shared.cv.wait_timeout_while(st, rest, |s| !s.kick && !s.quit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn samples_only_while_wanted() {
        let perf = Perf::with_idle_exit(Duration::from_millis(300));
        assert!(!perf.is_running());
        assert!(perf.latest().is_none());
        let woken = Arc::new(AtomicUsize::new(0));
        let w = woken.clone();
        perf.want(
            "page",
            Some(Want::every(0.5)),
            Some(Arc::new(move || {
                w.fetch_add(1, Ordering::Relaxed);
            })),
        );
        assert!(perf.is_running());
        let first = perf.wait_newer(0, Duration::from_secs(10)).expect("a sample");
        assert!(first.procs.is_none());
        assert!(perf.uses_nvml().is_some());
        // asking for processes samples again straight away
        perf.want("page", Some(Want::every(0.5).with_procs(true)), None);
        let seq = perf.seq();
        let with = perf.wait_newer(seq, Duration::from_secs(10)).expect("another sample");
        assert!(with.procs.is_some());
        assert!(woken.load(Ordering::Relaxed) >= 1);
        perf.want("page", None, None);
        let deadline = Instant::now() + Duration::from_secs(10);
        while perf.is_running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!perf.is_running(), "the thread ends when nothing wants it");
    }

    /// The page said "numbers, please" and "never mind" before the thread looked, and it spun for ever with the
    /// lock held: the whole overlay hung, and the computer seemed frozen behind it.
    #[test]
    fn a_demand_that_comes_and_goes_never_locks_the_caller_out() {
        let perf = Perf::with_idle_exit(Duration::from_millis(300));
        let (done, finished) = std::sync::mpsc::channel();
        let caller = perf.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                caller.want("page", Some(Want::every(0.5)), None);
                caller.want("page", None, None);
                std::thread::sleep(Duration::from_millis(1));
            }
            let _ = done.send(());
        });
        assert!(finished.recv_timeout(Duration::from_secs(10)).is_ok(), "the caller was locked out");
        assert!(perf.seq() <= 12, "at most five samples a second: {}", perf.seq());
        perf.shutdown();
    }

    #[test]
    fn leases_run_out() {
        let perf = Perf::with_idle_exit(Duration::from_millis(200));
        perf.lease("automation", Want::every(0.5), Duration::from_millis(400));
        let s = perf.fresh(Duration::from_secs(3), Duration::from_secs(10)).expect("a fresh sample");
        assert!(s.mem.total > 0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while perf.is_running() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!perf.is_running());
        // it starts again for the next lease
        perf.lease("automation", Want::every(0.5), Duration::from_secs(5));
        assert!(perf.is_running());
        perf.shutdown();
    }

    #[test]
    fn the_most_eager_demand_wins() {
        let mut st = State::default();
        st.demands.insert("a", Demand { want: Want::every(2.0), until: None, waker: None });
        st.demands.insert("b", Demand { want: Want::every(1.0).with_procs(true), until: None, waker: None });
        assert_eq!(st.combined(), Some(Want { every: Duration::from_secs(1), procs: true }));
        let past = Instant::now();
        st.demands.insert("c", Demand { want: Want::every(0.5), until: Some(past), waker: None });
        st.prune(Instant::now() + Duration::from_millis(1));
        assert_eq!(st.combined().map(|w| w.every), Some(Duration::from_secs(1)));
        assert_eq!(Want::every(0.1).every, Duration::from_millis(500));
    }

    #[test]
    fn offline_handles_only_remember() {
        let perf = Perf::offline();
        perf.want("page", Some(Want::every(1.0).with_procs(true)), None);
        assert!(!perf.is_running());
        assert_eq!(perf.wanted(), Some(Want { every: Duration::from_secs(1), procs: true }));
        perf.publish(Sample::default());
        assert_eq!(perf.seq(), 1);
        assert!(perf.latest().is_some());
        perf.want("page", None, None);
        assert_eq!(perf.wanted(), None);
    }
}
