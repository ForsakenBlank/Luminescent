//! Key repeat. Wayland leaves it to the client: the compositor only says how fast (`wl_keyboard.repeat_info`).
//! There is no timer of its own: the host asks egui for a pass when the next repeat is due, and only while a key
//! is held.

use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Repeat {
    /// None when the compositor turned repeating off (a rate of 0).
    interval: Option<Duration>,
    delay: Duration,
    held: Option<Held>,
}

#[derive(Debug, Clone, Copy)]
struct Held {
    key: u32,
    next: Instant,
}

impl Default for Repeat {
    /// What most desktops use until the compositor says (25 a second after 600 ms).
    fn default() -> Repeat {
        Repeat { interval: Some(Duration::from_millis(40)), delay: Duration::from_millis(600), held: None }
    }
}

impl Repeat {
    /// `rate` keys a second after `delay` milliseconds, as `repeat_info` sends them.
    pub fn set_rate(&mut self, rate: i32, delay: i32) {
        self.interval = (rate > 0).then(|| Duration::from_secs_f64(1.0 / f64::from(rate)));
        self.delay = Duration::from_millis(delay.max(0) as u64);
        if self.interval.is_none() {
            self.held = None;
        }
    }

    /// A key that repeats went down: it repeats after the delay until it goes up or another key goes down.
    pub fn press(&mut self, key: u32, now: Instant) {
        self.held = self.interval.map(|_| Held { key, next: now + self.delay });
    }

    pub fn release(&mut self, key: u32) {
        if self.held.is_some_and(|h| h.key == key) {
            self.held = None;
        }
    }

    /// The keyboard left our surfaces.
    pub fn stop(&mut self) {
        self.held = None;
    }

    /// The key to repeat now, if one is due. A pass that comes late repeats once, not once for every interval it
    /// missed, so a busy moment never types a burst.
    pub fn due(&mut self, now: Instant) -> Option<u32> {
        let interval = self.interval?;
        let held = self.held.as_mut()?;
        if held.next > now {
            return None;
        }
        held.next += interval;
        if held.next <= now {
            held.next = now + interval;
        }
        Some(held.key)
    }

    /// When the next repeat is due, for the pass that types it.
    pub fn next(&self) -> Option<Instant> {
        self.held.map(|h| h.next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_after_the_delay_at_the_rate() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut r = Repeat::default();
        r.set_rate(10, 300);
        r.press(30, t0);
        assert_eq!(r.due(ms(299)), None);
        assert_eq!(r.next(), Some(ms(300)));
        assert_eq!(r.due(ms(300)), Some(30));
        assert_eq!(r.due(ms(350)), None);
        assert_eq!(r.due(ms(400)), Some(30));
        assert_eq!(r.next(), Some(ms(500)));
    }

    #[test]
    fn a_late_pass_types_once() {
        let t0 = Instant::now();
        let mut r = Repeat::default();
        r.set_rate(25, 100);
        r.press(30, t0);
        let late = t0 + Duration::from_secs(2);
        assert_eq!(r.due(late), Some(30));
        assert_eq!(r.due(late), None);
        assert!(r.next().is_some_and(|n| n > late));
    }

    #[test]
    fn stops_when_the_key_goes_up_or_another_goes_down() {
        let t0 = Instant::now();
        let later = t0 + Duration::from_secs(1);
        let mut r = Repeat::default();
        r.press(30, t0);
        r.release(31);
        assert_eq!(r.due(later), Some(30), "another key going up changes nothing");
        r.press(31, t0);
        assert_eq!(r.due(later), Some(31), "the newest key repeats");
        r.release(31);
        assert_eq!((r.due(later), r.next()), (None, None));
        r.press(30, t0);
        r.stop();
        assert_eq!(r.due(later), None);
    }

    #[test]
    fn a_rate_of_zero_turns_repeating_off() {
        let t0 = Instant::now();
        let mut r = Repeat::default();
        r.set_rate(0, 300);
        r.press(30, t0);
        assert_eq!((r.due(t0 + Duration::from_secs(5)), r.next()), (None, None));
    }
}
