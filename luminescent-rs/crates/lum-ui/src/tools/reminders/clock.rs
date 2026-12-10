//! Waits for the next reminder on a thread of its own. Every pass of the UI thread paints, so waking it once a
//! minute just to look at the clock painted while nothing was on screen (Python's Qt timer ticked every 10 s
//! without drawing anything). This thread looks at the wall clock instead and wakes the UI only when something
//! is due. It still looks at least once a minute, because the monotonic clock stops while the computer sleeps
//! and the wall clock can be changed by hand.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use jiff::civil::DateTime;

use super::{LONGEST_NAP, now};

#[derive(Debug)]
pub struct ClockWatch {
    wake_at: Sender<Option<DateTime>>,
    due: Arc<AtomicBool>,
}

impl ClockWatch {
    pub fn start(ctx: egui::Context) -> std::io::Result<ClockWatch> {
        let (wake_at, asks) = channel();
        let due = Arc::new(AtomicBool::new(false));
        let flag = due.clone();
        std::thread::Builder::new()
            .name("reminders-clock".into())
            .spawn(move || watch(&asks, &flag, || ctx.request_repaint()))?;
        Ok(ClockWatch { wake_at, due })
    }

    /// Wake the UI at this local time, or never (`None`). Replaces the time asked for before.
    pub fn wake_at(&self, at: Option<DateTime>) {
        let _ = self.wake_at.send(at);
    }

    /// The time asked for has come since the last call.
    pub fn take_due(&self) -> bool {
        self.due.swap(false, Ordering::Relaxed)
    }
}

/// Runs until the `ClockWatch` is dropped.
fn watch(asks: &Receiver<Option<DateTime>>, due: &AtomicBool, wake: impl Fn()) {
    let mut target: Option<DateTime> = None;
    loop {
        let asked = match target {
            None => asks.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => {
                let left = now().duration_until(at);
                if left.is_negative() || left.is_zero() {
                    target = None;
                    due.store(true, Ordering::Relaxed);
                    wake();
                    continue;
                }
                let left = Duration::try_from(left).unwrap_or(LONGEST_NAP);
                asks.recv_timeout(left.min(LONGEST_NAP))
            }
        };
        match asked {
            Ok(at) => target = at,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::ToSpan;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    fn running() -> (Sender<Option<DateTime>>, Arc<AtomicBool>, Arc<AtomicUsize>) {
        let (tx, rx) = channel();
        let due = Arc::new(AtomicBool::new(false));
        let woken = Arc::new(AtomicUsize::new(0));
        let (flag, count) = (due.clone(), woken.clone());
        std::thread::spawn(move || watch(&rx, &flag, || _ = count.fetch_add(1, Ordering::Relaxed)));
        (tx, due, woken)
    }

    fn wait_for(woken: &AtomicUsize, count: usize) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if woken.load(Ordering::Relaxed) >= count {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn wakes_once_when_the_time_comes() {
        let (tx, due, woken) = running();
        tx.send(Some(now().checked_add(300.milliseconds()).unwrap())).unwrap();
        assert!(wait_for(&woken, 1));
        assert!(due.load(Ordering::Relaxed));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(woken.load(Ordering::Relaxed), 1, "one wake per time asked for");
    }

    #[test]
    fn a_time_already_gone_wakes_at_once() {
        let (tx, _, woken) = running();
        tx.send(Some(now().checked_sub(5.minutes()).unwrap())).unwrap();
        assert!(wait_for(&woken, 1));
    }

    #[test]
    fn a_new_time_replaces_the_old_one_and_none_stays_quiet() {
        let (tx, due, woken) = running();
        tx.send(Some(now().checked_add(200.milliseconds()).unwrap())).unwrap();
        tx.send(None).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(woken.load(Ordering::Relaxed), 0);
        assert!(!due.load(Ordering::Relaxed));
        tx.send(Some(now().checked_add(1.hours()).unwrap())).unwrap();
        tx.send(Some(now().checked_add(100.milliseconds()).unwrap())).unwrap();
        assert!(wait_for(&woken, 1));
    }

    #[test]
    fn stops_when_the_watch_goes() {
        let (tx, rx) = channel::<Option<DateTime>>();
        let done = std::thread::spawn(move || watch(&rx, &AtomicBool::new(false), || {}));
        tx.send(Some(now().checked_add(1.hours()).unwrap())).unwrap();
        drop(tx);
        let until = Instant::now() + Duration::from_secs(5);
        while !done.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(done.is_finished());
    }
}
