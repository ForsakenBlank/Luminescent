//! Hearing Guard's own thread. It owns the sound server connection and the [`Guard`], ticks five times a second
//! while something plays and sleeps outright while nothing does (on Linux until the sound server reports a
//! change), and leaves what the UI shows in a [`Snapshot`].
//!
//! The samples themselves are read in [`crate::pulse::Conn::drain`] (or the WASAPI loop), which neither
//! allocates nor locks; the tick around it runs five times a second and may do both.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use indexmap::IndexMap;
use lum_core::pyjson::Style;
use serde_json::{Value, json};

use crate::guard::{Guard, GuardSettings, LocalTime, Notice, Own};
use crate::output::{Device, NoOutput, Output, Reading, SavedDip};
use crate::wake::{Wake, Waker};

pub const TICK_S: f64 = 0.2;
/// How often the APPS view's list and levels are read.
const APPS_S: f64 = 1.0;
/// How often the TODAY and WEEK charts are worked out again while they show.
const HISTORY_S: f64 = 5.0;
/// How often an app from before a crash is looked for, and for how long (seconds).
const LEFTOVER_S: f64 = 1.0;
const LEFTOVER_FOR: i64 = 24 * 60 * 60;

/// The sound system as Hearing Guard uses it: PipeWire / PulseAudio, WASAPI, or nothing.
pub trait Monitor: Send {
    /// Follows the default output and measures what it played since the last call; `None` when there is no
    /// output or it could not be read.
    fn poll(&mut self, now: f64, dt: f64) -> Option<Reading>;
    fn output(&mut self) -> Option<&mut dyn Output>;
    /// Why there is no output, for the panel.
    fn error(&self) -> &str;
    /// Something is playing or being recorded, so the guard has to tick.
    fn busy(&self) -> bool;
    /// When the monitor wants a tick even while quiet (to try the sound server again).
    fn retry_at(&self) -> Option<f64>;
    /// Sleeps until the sound server reports a change, `wake` is woken or `timeout` passes.
    fn wait(&mut self, timeout: Option<Duration>, wake: &Wake);
    /// Every program playing on the default output, loudest first.
    fn apps(&mut self) -> Result<Vec<App>, String>;
    /// The APPS view closed: stop following each program's level.
    fn end_apps(&mut self) {}
    fn set_app_volume(&mut self, key: &str, value: f64) -> Result<(), String>;
    /// Lets go of the sound server (the dip is put back first).
    fn close(&mut self, now: f64);
}

/// One program on the APPS view.
#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub key: String,
    pub name: String,
    /// Its own volume, 1.0 = 100 %.
    pub volume: f64,
    /// The loudest sample since the last look (it already carries the program's own volume).
    pub peak: f64,
    pub paused: bool,
}

/// The TODAY and WEEK charts' data.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History {
    pub minutes: IndexMap<u32, [f64; 2]>,
    pub now_minute: u32,
    pub average: Option<f64>,
    pub peak: Option<f64>,
    /// (day, average, dose), oldest first, today last.
    pub week: Vec<(String, Option<f64>, f64)>,
    /// The last thirty days, the same way.
    pub month: Vec<(String, Option<f64>, f64)>,
}

/// What the UI shows, as of the last tick.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub display_level: Option<f64>,
    pub reading: Option<Reading>,
    pub dose: f64,
    pub listen_seconds: f64,
    pub device: Option<Device>,
    pub error: String,
    /// (calibration dB, measured for this device).
    pub calibration: (f64, bool),
    pub headset_pct: Option<f64>,
    pub headset_db: f64,
    pub dipping: bool,
    /// While the calibration dialog shows: (average signal + volume since Restart, seconds).
    pub calibration_measure: (Option<f64>, f64),
    pub history: History,
    pub apps: Option<Result<Vec<App>, String>>,
    /// The settings as they are for the output that plays now, what was chosen for it, and whether it is speakers.
    pub active: GuardSettings,
    pub own: Own,
    pub speakers: bool,
    /// Seconds until it warns again, while it was told not to.
    pub snoozed: Option<f64>,
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Settings(GuardSettings),
    /// A Hearing Guard view is on screen: wake the UI after every tick.
    Watch(bool),
    /// The APPS view shows.
    Apps(bool),
    /// The TODAY / WEEK charts show (they are worked out every few seconds then).
    History(bool),
    AppVolume(String, f64),
    Headset(Option<f64>),
    /// A measured calibration, or `None` for the default.
    Calibrate(Option<f64>),
    /// Start (or restart) or end the calibration dialog's measurement.
    CalibrationMeasure(bool),
    ResetToday,
    /// What is chosen for the output that plays now.
    Own(Own),
    /// No warnings for this many seconds (0: warn again).
    Snooze(f64),
    /// Writes every day as a table.
    Export(PathBuf),
}

/// Where the UI hears from the thread.
pub struct Hooks {
    /// The snapshot changed and a view is watching.
    pub changed: Box<dyn Fn() + Send>,
    pub notice: Box<dyn Fn(Notice) + Send>,
}

pub struct Hearing {
    tx: Option<Sender<Command>>,
    waker: Waker,
    snapshot: Arc<Mutex<Snapshot>>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Hearing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hearing").finish_non_exhaustive()
    }
}

/// Where the thread keeps its files.
#[derive(Debug, Clone)]
pub struct Files {
    /// hearing.json
    pub data: PathBuf,
    /// hearing_dips.json: the app streams a dip turned down, while it lasts (D86).
    pub dips: PathBuf,
}

impl Hearing {
    pub fn start(
        files: Files,
        settings: GuardSettings,
        monitor: Box<dyn Monitor>,
        hooks: Hooks,
    ) -> std::io::Result<Hearing> {
        let (wake, waker) = Wake::pair()?;
        let (tx, rx) = crossbeam_channel::unbounded();
        let snapshot = Arc::new(Mutex::new(Snapshot { running: true, ..Snapshot::default() }));
        let shared = snapshot.clone();
        let thread = std::thread::Builder::new().name("hearing".into()).spawn(move || {
            Worker::new(files, settings, monitor, hooks, rx, wake, shared).run();
        })?;
        Ok(Hearing { tx: Some(tx), waker, snapshot, thread: Some(thread) })
    }

    pub fn send(&self, command: Command) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(command);
            self.waker.wake();
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Reads the snapshot without copying it.
    pub fn with<R>(&self, f: impl FnOnce(&Snapshot) -> R) -> Option<R> {
        self.snapshot.lock().ok().map(|s| f(&s))
    }

    /// Puts the volume back, saves and ends the thread.
    pub fn stop(&mut self) {
        // dropping the sender is the thread's signal to stop
        self.tx = None;
        self.waker.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Hearing {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Worker {
    files: Files,
    guard: Guard,
    monitor: Box<dyn Monitor>,
    hooks: Hooks,
    rx: Receiver<Command>,
    wake: Wake,
    shared: Arc<Mutex<Snapshot>>,
    epoch: Instant,
    last_tick: f64,
    watching: Arc<AtomicBool>,
    apps: bool,
    next_apps: f64,
    apps_list: Option<Result<Vec<App>, String>>,
    history: bool,
    next_history: f64,
    history_data: History,
    /// Dips found in hearing_dips.json at start and when they were written, each put back once its app plays.
    leftover: Vec<(SavedDip, i64)>,
    next_leftover: f64,
    /// What hearing_dips.json holds now.
    written_dips: Vec<(SavedDip, i64)>,
    calibrating: bool,
}

impl Worker {
    fn new(
        files: Files,
        settings: GuardSettings,
        monitor: Box<dyn Monitor>,
        hooks: Hooks,
        rx: Receiver<Command>,
        wake: Wake,
        shared: Arc<Mutex<Snapshot>>,
    ) -> Worker {
        let today = local_time().date;
        let mut guard = Guard::new(settings, &today);
        guard.load(lum_core::store::load_json(&files.data), &today);
        let leftover = read_dips(&files.dips, unix_now());
        Worker {
            written_dips: leftover.clone(),
            leftover,
            next_leftover: 0.0,
            files,
            guard,
            monitor,
            hooks,
            rx,
            wake,
            shared,
            epoch: Instant::now(),
            last_tick: 0.0,
            watching: Arc::default(),
            apps: false,
            next_apps: 0.0,
            apps_list: None,
            history: false,
            next_history: 0.0,
            history_data: History::default(),
            calibrating: false,
        }
    }

    fn now(&self) -> f64 {
        // starts at 1000 s so "long ago" defaults (-1e9) stay long ago
        1000.0 + self.epoch.elapsed().as_secs_f64()
    }

    fn run(mut self) {
        self.last_tick = self.now();
        self.guard.started(self.last_tick);
        loop {
            loop {
                match self.rx.try_recv() {
                    Ok(cmd) => self.handle(cmd),
                    Err(crossbeam_channel::TryRecvError::Empty) => break,
                    Err(crossbeam_channel::TryRecvError::Disconnected) => {
                        self.finish();
                        return;
                    }
                }
            }
            self.tick();
            let now = self.now();
            let active = self.monitor.busy()
                || self.guard.dipping()
                || self.guard.display_level.is_some()
                || self.calibrating
                || self.apps;
            if active {
                let left = (self.last_tick + TICK_S - now).max(0.0);
                self.sleep(Some(left));
            } else {
                // nothing playing: sleep until the sound server says otherwise, a command comes, the minute's
                // record is due on disk or the server is to be tried again
                let mut until = self.monitor.retry_at();
                if self.guard.dirty() {
                    let save = self.guard.next_save();
                    until = Some(until.map_or(save, |u| u.min(save)));
                }
                let timeout = until.map(|u| Duration::from_secs_f64((u - now).clamp(0.0, 3600.0)));
                self.monitor.wait(timeout, &self.wake);
            }
        }
    }

    fn sleep(&mut self, secs: Option<f64>) {
        let timeout = secs.map(Duration::from_secs_f64);
        #[cfg(unix)]
        self.wake.sleep(timeout, None);
        #[cfg(not(unix))]
        self.wake.sleep(timeout);
    }

    fn handle(&mut self, cmd: Command) {
        let now = self.now();
        match cmd {
            Command::Settings(s) => {
                let out = self.monitor.output();
                self.guard.apply_settings(s, now, out);
            }
            Command::Watch(on) => self.watching.store(on, Ordering::Relaxed),
            Command::Apps(on) => {
                self.apps = on;
                self.next_apps = now;
                if !on {
                    self.monitor.end_apps();
                    self.apps_list = None;
                }
            }
            Command::History(on) => {
                self.history = on;
                self.next_history = now;
            }
            Command::AppVolume(key, value) => {
                if let Err(e) = self.monitor.set_app_volume(&key, value.clamp(0.0, 1.0)) {
                    tracing::warn!("could not set the app volume: {e}");
                }
                self.next_apps = now;
            }
            Command::Headset(pct) => {
                if let Some(d) = self.device() {
                    self.guard.set_headset(&d.id, &d.name, pct);
                    self.save(now);
                }
            }
            Command::Calibrate(value) => {
                if let Some(d) = self.device() {
                    let msg = self.guard.set_calibration(&d.id, &d.name, value, &local_time().date);
                    self.save(now);
                    (self.hooks.notice)(Notice::Notify(msg));
                }
            }
            Command::CalibrationMeasure(on) => {
                self.calibrating = on;
                if on {
                    let id = self.device().map(|d| d.id);
                    self.guard.start_calibration_measure(id.as_deref());
                } else {
                    self.guard.stop_calibration_measure();
                }
            }
            Command::Own(own) => {
                if let Some(d) = self.device() {
                    self.guard.set_own(&d.id, &d.name, &own);
                    let settings = self.guard.settings.clone();
                    self.guard.apply_settings(settings, now, self.monitor.output());
                    self.save(now);
                }
            }
            Command::Snooze(secs) => self.guard.snooze(now, secs),
            Command::Export(path) => {
                let text = self.guard.csv();
                (self.hooks.notice)(Notice::Notify(match lum_core::store::save_text(&path, &text) {
                    Ok(()) => format!("Saved {}", path.display()),
                    Err(e) => format!("Could not save it: {e}"),
                }));
            }
            Command::ResetToday => {
                self.guard.reset_today();
                self.save(now);
                self.next_history = now;
            }
        }
    }

    fn device(&mut self) -> Option<Device> {
        self.monitor.output().and_then(|o| o.device().cloned())
    }

    fn tick(&mut self) {
        let now = self.now();
        let dt = (now - self.last_tick).clamp(0.0, 1.0);
        self.last_tick = now;
        let local = local_time();
        let reading = self.monitor.poll(now, dt);
        if !self.leftover.is_empty() && now >= self.next_leftover {
            self.next_leftover = now + LEFTOVER_S;
            self.put_back_leftover();
        }
        let notices = match self.monitor.output() {
            Some(out) => self.guard.tick(now, &local, reading, out),
            None => self.guard.tick(now, &local, reading, &mut NoOutput),
        };
        if self.guard.save_due(now) {
            self.save(now);
        }
        self.write_dips();
        if self.apps && now >= self.next_apps {
            self.next_apps = now + APPS_S;
            self.apps_list = Some(self.monitor.apps());
        }
        if self.history && now >= self.next_history {
            self.next_history = now + HISTORY_S;
            self.history_data = self.history_now(&local);
        }
        self.publish();
        for n in notices {
            (self.hooks.notice)(n);
        }
        if self.watching.load(Ordering::Relaxed) {
            (self.hooks.changed)();
        }
    }

    /// The apps a dip had turned down when the last run crashed. One that does not play now waits until it does.
    fn put_back_leftover(&mut self) {
        let Some(out) = self.monitor.output() else { return };
        let saved: Vec<SavedDip> = self.leftover.iter().map(|(dip, _)| dip.clone()).collect();
        match out.restore_streams(&saved) {
            Ok(there) => {
                let mut there = there.into_iter();
                self.leftover.retain(|(dip, _)| {
                    let back = there.next().unwrap_or(false);
                    if back {
                        tracing::info!("put back the volume of {} from before the restart", dip.app);
                    }
                    !back
                });
            }
            Err(e) => tracing::warn!("could not put back the app volumes from before the restart: {e}"),
        }
        let now = unix_now();
        self.leftover.retain(|(_, since)| now - since < LEFTOVER_FOR);
    }

    fn history_now(&self, local: &LocalTime) -> History {
        let peak = self.guard.today_minutes().into_iter().map(|(_, db)| db).reduce(f64::max);
        History {
            minutes: self.guard.minutes.clone(),
            now_minute: local.minute,
            average: self.guard.today_average(),
            peak,
            week: self.guard.week(&last_days(&local.date, 7)),
            month: self.guard.week(&last_days(&local.date, 30)),
        }
    }

    fn publish(&mut self) {
        let device = self.device();
        let (calibration, headset_pct, headset_db) = match &device {
            Some(d) => (
                self.guard.calibration_for(&d.id),
                self.guard.headset_pct(&d.id),
                self.guard.headset_db(&d.id),
            ),
            None => ((self.guard.settings.calibration, false), None, 0.0),
        };
        let error = self.monitor.error().to_owned();
        let own = device.as_ref().map(|d| self.guard.own(&d.id)).unwrap_or_default();
        let speakers = device.as_ref().is_some_and(|d| self.guard.on_speakers(d));
        let snoozed = self.guard.snoozed_for(self.now());
        if let Ok(mut s) = self.shared.lock() {
            s.display_level = self.guard.display_level;
            s.reading = self.guard.reading;
            s.dose = self.guard.dose;
            s.listen_seconds = self.guard.listen_seconds;
            s.device = device;
            s.error = error;
            s.calibration = calibration;
            s.headset_pct = headset_pct;
            s.headset_db = headset_db;
            s.active.clone_from(&self.guard.active);
            (s.own, s.speakers, s.snoozed) = (own, speakers, snoozed);
            s.dipping = self.guard.dipping();
            s.calibration_measure = self.guard.calibration_measure();
            if self.history {
                s.history.clone_from(&self.history_data);
            }
            s.apps.clone_from(&self.apps_list);
            s.running = true;
        }
    }

    fn save(&mut self, now: f64) {
        let value = self.guard.save_value(now);
        if let Err(e) = lum_core::store::save_json(&self.files.data, &value, Style::COMPACT) {
            tracing::error!("could not save hearing.json: {e}");
        }
    }

    /// Keeps hearing_dips.json in step with the streams a dip has turned down, so a crash never leaves them
    /// there: the next start puts them back.
    fn write_dips(&mut self) {
        let dipped = match self.monitor.output() {
            Some(out) => out.dipped_streams(),
            None => return,
        };
        let same = |(old, _): &&(SavedDip, i64), dip: &SavedDip| old == dip;
        let mut now: Vec<(SavedDip, i64)> = dipped
            .into_iter()
            .map(|dip| {
                // the time it was first written: a dip that goes on is not a reason to write again
                let since =
                    self.written_dips.iter().find(|old| same(old, &dip)).map_or_else(unix_now, |o| o.1);
                (dip, since)
            })
            .collect();
        now.extend(self.leftover.iter().cloned());
        if now == self.written_dips {
            return;
        }
        let result = if now.is_empty() {
            match std::fs::remove_file(&self.files.dips) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            }
        } else {
            let dips: Vec<Value> = now
                .iter()
                .map(|(d, since)| json!({"key": d.key, "app": d.app, "volumes": d.base, "since": since}))
                .collect();
            lum_core::store::save_json(&self.files.dips, &json!({ "dips": dips }), Style::COMPACT)
                .map_err(|e| e.to_string())
        };
        match result {
            Ok(()) => self.written_dips = now,
            Err(e) => tracing::warn!("could not write hearing_dips.json: {e}"),
        }
    }

    fn finish(&mut self) {
        let now = self.now();
        let out = self.monitor.output();
        self.guard.stop(now, out);
        // never leave the apps turned down; whatever could not be put back stays in hearing_dips.json for the
        // next start
        if let Some(out) = self.monitor.output()
            && let Err(e) = out.reset_dip(now)
        {
            tracing::warn!("could not restore the app volumes: {e}");
        }
        self.write_dips();
        self.monitor.close(now);
        if self.guard.dirty() {
            self.save(now);
        }
        if let Ok(mut s) = self.shared.lock() {
            *s = Snapshot::default();
        }
    }
}

/// The dips written down that are not too old. The file of 2.0.5 and before had only the streams' numbers, which say
/// nothing about whose they are, so its entries are left out.
fn read_dips(path: &std::path::Path, now: i64) -> Vec<(SavedDip, i64)> {
    let Some(file) = lum_core::store::load_json(path) else { return Vec::new() };
    let one = |v: &Value| {
        let base: Vec<f64> = v["volumes"].as_array()?.iter().filter_map(Value::as_f64).collect();
        let since = v["since"].as_i64()?;
        let dip = SavedDip { key: v["key"].as_str()?.into(), app: v["app"].as_str()?.into(), base };
        (!dip.base.is_empty() && now - since < LEFTOVER_FOR).then_some((dip, since))
    };
    file["dips"].as_array().into_iter().flatten().filter_map(one).collect()
}

fn unix_now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// The date and minute where the person is.
pub fn local_time() -> LocalTime {
    use lum_core::clock::Clock;
    let now = lum_core::clock::SystemClock.now();
    LocalTime {
        date: now.date().to_string(),
        minute: u32::from(now.hour().unsigned_abs()) * 60 + u32::from(now.minute().unsigned_abs()),
    }
}

/// The `n` days up to `today` (`YYYY-MM-DD`), oldest first.
pub fn last_days(today: &str, n: i64) -> Vec<String> {
    let Ok(day) = today.parse::<jiff::civil::Date>() else { return vec![today.to_owned()] };
    (0..n)
        .rev()
        .filter_map(|back| day.checked_sub(jiff::Span::new().days(back)).ok())
        .map(|d| d.to_string())
        .collect()
}

/// A monitor for systems without one: there is never an output.
#[derive(Debug, Default)]
pub struct NoMonitor;

impl Monitor for NoMonitor {
    fn poll(&mut self, _now: f64, _dt: f64) -> Option<Reading> {
        None
    }

    fn output(&mut self) -> Option<&mut dyn Output> {
        None
    }

    fn error(&self) -> &str {
        "Hearing Guard is not available on this system"
    }

    fn busy(&self) -> bool {
        false
    }

    fn retry_at(&self) -> Option<f64> {
        None
    }

    fn wait(&mut self, timeout: Option<Duration>, wake: &Wake) {
        #[cfg(unix)]
        wake.sleep(timeout, None);
        #[cfg(not(unix))]
        wake.sleep(timeout);
    }

    fn apps(&mut self) -> Result<Vec<App>, String> {
        Ok(Vec::new())
    }

    fn set_app_volume(&mut self, _key: &str, _value: f64) -> Result<(), String> {
        Ok(())
    }

    fn close(&mut self, _now: f64) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_dips_are_forgotten() {
        let dir = tempfile::tempdir().expect("a folder");
        let file = dir.path().join("hearing_dips.json");
        let dip = |app: &str, since: i64| json!({"key": "1", "app": app, "volumes": [0.8], "since": since});
        let all = json!({"dips": [dip("new", 1_000_000), dip("old", 1_000_000 - LEFTOVER_FOR)]});
        std::fs::write(&file, all.to_string()).expect("written");
        let read = read_dips(&file, 1_000_001);
        assert_eq!(read.iter().map(|(d, _)| d.app.as_str()).collect::<Vec<_>>(), ["new"]);
        std::fs::write(&file, r#"{"streams": {"12": [1.0]}}"#).expect("written");
        assert!(read_dips(&file, 0).is_empty());
    }

    #[test]
    fn a_week_ends_today() {
        let w = last_days("2026-03-02", 7);
        assert_eq!(w.first().map(String::as_str), Some("2026-02-24"));
        assert_eq!(w.last().map(String::as_str), Some("2026-03-02"));
        assert_eq!(w.len(), 7);
    }
}
