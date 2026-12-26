//! Hearing Guard's own logic (`HearingModule` in `modules/hearing.py`), with no thread, clock or sound server
//! of its own: every tick gets the monotonic time, the local date and minute, a reading and the output, and
//! says what to tell the person. The service thread drives it; the tests drive it with Python's scenarios.
//!
//! How the estimate works: estimated dB(A) = the A-weighted signal in dBFS + the master volume in dB + the
//! calibration (what the device makes at 100 % with a full-scale tone, stored per device) + the headset's own
//! volume. The guard keeps a one-second window of the signal alone, so the display follows the volume knob at
//! once and the limiter never counts the same excess twice.

use std::collections::{BTreeSet, VecDeque};

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::dsp::{AUDIBLE_DB, energy_db, fmt_duration, safe_seconds};
use crate::output::{Device, Output, Reading};

const WINDOW_S: f64 = 1.0;
/// The limiter waits for this much data before acting.
const MIN_WINDOW_S: f64 = 0.6;
/// After a cut: wait this long before turning back up...
const RELEASE_HOLD_S: f64 = 1.0;
/// ...then rise this fast...
const RELEASE_DB_PER_S: f64 = 5.0;
/// ...as far as keeps the level this much under the limit.
const RELEASE_HEADROOM_DB: f64 = 2.0;
/// Dips are routine: say so at most this often.
const DIP_NOTIFY_S: f64 = 600.0;
pub const SAVE_S: f64 = 60.0;
/// Days kept in hearing.json.
const KEEP_DAYS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Dip the volume while it is over the limit.
    #[default]
    Limit,
    /// Only warn.
    Monitor,
    /// Only record the levels: no warnings, nothing turned down.
    Record,
    /// Nothing is recorded either: for an output of its own (speakers in another room).
    Off,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Limit => "limit",
            Mode::Monitor => "monitor",
            Mode::Record => "log",
            Mode::Off => "off",
        }
    }

    pub fn from_key(key: &str) -> Mode {
        match key {
            "monitor" => Mode::Monitor,
            "log" => Mode::Record,
            "off" => Mode::Off,
            _ => Mode::Limit,
        }
    }
}

/// The `hearing.*` settings the guard reads.
#[derive(Debug, Clone, PartialEq)]
pub struct GuardSettings {
    pub mode: Mode,
    pub limit_db: f64,
    pub restore_volume: bool,
    pub max_volume: f64,
    pub calibration: f64,
    pub warn_dose: bool,
    /// The headset's own volume is a straight percentage of loudness (otherwise like the PC's volume).
    pub headset_linear: bool,
    pub meter_includes_volume: bool,
    /// What happens on outputs that are speakers; `None` is the same as on headphones.
    pub speakers_mode: Option<Mode>,
    /// Seconds before a warning is said again while it stays loud.
    pub warn_every: f64,
}

/// What was chosen for one output, over the settings for all of them. Kept with its calibration in hearing.json.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Own {
    /// `None`: what the system says it is.
    pub speakers: Option<bool>,
    pub mode: Option<Mode>,
    pub limit_db: Option<f64>,
    pub max_volume: Option<f64>,
}

impl Default for GuardSettings {
    fn default() -> GuardSettings {
        GuardSettings {
            mode: Mode::Limit,
            limit_db: 85.0,
            restore_volume: true,
            max_volume: 100.0,
            calibration: 105.0,
            warn_dose: true,
            headset_linear: false,
            meter_includes_volume: false,
            speakers_mode: Some(Mode::Record),
            warn_every: 300.0,
        }
    }
}

impl GuardSettings {
    /// From the settings section, a key at a time (`mode`, `limit_db`...); missing keys keep their defaults.
    pub fn from_section(get: impl Fn(&str) -> Option<Value>) -> GuardSettings {
        let d = GuardSettings::default();
        let num = |k: &str, def: f64| get(k).and_then(|v| v.as_f64()).unwrap_or(def);
        let flag = |k: &str, def: bool| get(k).and_then(|v| v.as_bool()).unwrap_or(def);
        GuardSettings {
            mode: get("mode").and_then(|v| v.as_str().map(Mode::from_key)).unwrap_or(d.mode),
            limit_db: num("limit_db", d.limit_db),
            restore_volume: flag("restore_volume", d.restore_volume),
            max_volume: num("max_volume", d.max_volume),
            calibration: num("calibration", d.calibration),
            warn_dose: flag("warn_dose", d.warn_dose),
            headset_linear: get("headset_scale")
                .and_then(|v| v.as_str().map(|s| s == "linear"))
                .unwrap_or(false),
            meter_includes_volume: flag("meter_includes_volume", d.meter_includes_volume),
            speakers_mode: match get("speakers_mode").as_ref().and_then(Value::as_str) {
                Some("follow") => None,
                Some(key) => Some(Mode::from_key(key)),
                None => d.speakers_mode,
            },
            warn_every: num("warn_every_minutes", 5.0).max(0.1) * 60.0,
        }
    }
}

/// What a tick wants told: a notification, a card that always shows, an automation event.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Notify(String),
    Toast(String),
    Event { name: &'static str, text: String },
}

/// The date and minute of the day where the person is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalTime {
    /// `2026-11-23`
    pub date: String,
    pub minute: u32,
}

#[derive(Debug, Clone, Copy)]
struct Slice {
    at: f64,
    secs: f64,
    /// The signal's energy before the volume, times the seconds.
    energy: f64,
    audible: f64,
}

#[derive(Debug)]
pub struct Guard {
    pub settings: GuardSettings,
    /// The settings as they are for the output that plays now.
    pub active: GuardSettings,
    /// No warnings before this.
    quiet_until: f64,
    /// dB(A) over the last second at the current volume.
    pub display_level: Option<f64>,
    pub reading: Option<Reading>,
    pub dose: f64,
    pub listen_seconds: f64,
    pub day: String,
    /// Minute of the day: [sum of 10^(dB/10) * s, s].
    pub minutes: IndexMap<u32, [f64; 2]>,
    /// The whole of hearing.json as read, so fields we do not know survive.
    data: Map<String, Value>,
    window: VecDeque<Slice>,
    window_key: Option<(String, bool)>,
    dirty: bool,
    last_save: f64,
    last_warn: f64,
    over_since: Option<f64>,
    /// The volume (dB) you had before the limiter cut in.
    pub restore_to: Option<f64>,
    restore_dev: String,
    last_cut: f64,
    /// The last volume seen or set by us; anything else means you changed it.
    expected_vol: Option<f64>,
    warned_levels: BTreeSet<u32>,
    /// [device id, energy * s, s] while calibrating.
    cal: Option<(String, f64, f64)>,
}

impl Guard {
    pub fn new(settings: GuardSettings, today: &str) -> Guard {
        Guard {
            active: settings.clone(),
            settings,
            quiet_until: -1e9,
            display_level: None,
            reading: None,
            dose: 0.0,
            listen_seconds: 0.0,
            day: today.to_owned(),
            minutes: IndexMap::new(),
            data: Map::new(),
            window: VecDeque::with_capacity(16),
            window_key: None,
            dirty: false,
            last_save: 0.0,
            last_warn: -1e9,
            over_since: None,
            restore_to: None,
            restore_dev: String::new(),
            last_cut: -1e9,
            expected_vol: None,
            warned_levels: BTreeSet::new(),
            cal: None,
        }
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    /// Something that must stay put while the guard can not run any more (the app quits, the module stops):
    /// whether a dip is still in force.
    pub fn dipping(&self) -> bool {
        self.restore_to.is_some()
    }

    /// One tick: `reading` is `None` when there is no output device or it could not be read.
    pub fn tick(
        &mut self,
        now: f64,
        local: &LocalTime,
        reading: Option<Reading>,
        out: &mut dyn Output,
    ) -> Vec<Notice> {
        let mut notices = Vec::new();
        self.roll_day(local);
        self.reading = reading;
        let device = out.device().cloned();
        let (Some(mut rd), Some(device)) = (reading, device) else {
            self.window.clear();
            self.display_level = None;
            self.over_since = None;
            return notices;
        };
        self.active = self.settings_for(&device);
        let on_speakers = self.on_speakers(&device);
        let includes_volume = self.settings.meter_includes_volume && !device.hw_volume;
        let key = (device.id.clone(), includes_volume);
        if self.window_key.as_ref() != Some(&key) {
            // samples measured another way: start over
            self.window_key = Some(key);
            self.window.clear();
        }
        let cal = self.calibration_for(&device.id).0 + self.headset_db(&device.id);
        // the signal before the master volume; the volume is added on top when a level is needed
        let pre = rd.level.map(|l| l - if includes_volume { rd.volume_db } else { 0.0 });
        let est = pre.map(|p| p + rd.volume_db + cal);

        if let Some(c) = self.cal.as_mut() {
            if c.0 != device.id {
                // device changed mid-calibration: start over
                *c = (device.id.clone(), 0.0, 0.0);
            }
            if let Some(p) = pre {
                c.1 += 10f64.powf((p + rd.volume_db) / 10.0) * rd.secs;
            }
            c.2 += rd.secs;
        }

        // what speakers play is not what arrives at the ear, so by default it only shows in the levels
        let counts = !on_speakers || !matches!(self.active.mode, Mode::Record | Mode::Off);
        let recorded = self.active.mode != Mode::Off;
        if let Some(est) = est.filter(|e| *e >= AUDIBLE_DB && recorded) {
            if counts {
                self.dose += rd.secs / safe_seconds(est);
            }
            self.listen_seconds += rd.secs;
            let bucket = self.minutes.entry(local.minute).or_insert([0.0, 0.0]);
            bucket[0] += 10f64.powf(est / 10.0) * rd.secs;
            bucket[1] += rd.secs;
            self.dirty = true;
        }

        self.window.push_back(Slice {
            at: now,
            secs: rd.secs,
            energy: pre.map_or(0.0, |p| 10f64.powf(p / 10.0) * rd.secs),
            audible: if pre.is_some() { rd.secs } else { 0.0 },
        });
        while self.window.front().is_some_and(|s| s.at <= now - WINDOW_S) {
            self.window.pop_front();
        }
        let energy: f64 = self.window.iter().map(|s| s.energy).sum();
        let sig = energy_db(energy, self.window.iter().map(|s| s.secs).sum());
        // the same over just the audible part: a song ending in silence is not a quiet passage
        let heard = energy_db(energy, self.window.iter().map(|s| s.audible).sum());
        self.display_level = sig.map(|s| s + rd.volume_db + cal);
        let heard = heard.map(|h| h + rd.volume_db + cal);
        self.enforce(now, &device.id, &mut rd, heard, out, &mut notices);
        self.reading = Some(rd);
        if !self.quiet(now) {
            self.dose_warnings(&mut notices);
        }
        notices
    }

    fn enforce(
        &mut self,
        now: f64,
        device: &str,
        rd: &mut Reading,
        heard: Option<f64>,
        out: &mut dyn Output,
        notices: &mut Vec<Notice>,
    ) {
        if let Err(e) = self.try_enforce(now, device, rd, heard, out, notices) {
            tracing::warn!("could not adjust volume: {e}");
        }
    }

    fn try_enforce(
        &mut self,
        now: f64,
        device: &str,
        rd: &mut Reading,
        heard: Option<f64>,
        out: &mut dyn Output,
        notices: &mut Vec<Notice>,
    ) -> Result<(), String> {
        let s = self.active.clone();
        let limit = s.limit_db;
        let level = self.display_level;
        let limiting = s.mode == Mode::Limit;
        // a volume change we did not make means you took over: your new volume is the one to come back to
        if self.restore_to.is_some()
            && (!limiting
                || !s.restore_volume
                || self.restore_dev != device
                || self.expected_vol.is_none_or(|v| (rd.volume_db - v).abs() > 0.25))
        {
            self.restore_to = None;
            // you set a volume yourself: the apps go back to theirs
            out.reset_dip(now)?;
            rd.volume_db = out.volume_db();
        }
        self.expected_vol = Some(rd.volume_db);
        if matches!(s.mode, Mode::Record | Mode::Off) {
            // recording only: never warn, cap or turn anything down
            self.over_since = None;
            return Ok(());
        }
        if rd.volume_pct > s.max_volume + 0.5 {
            out.set_volume_percent(s.max_volume)?;
            self.restore_to = None;
            self.expected_vol = None;
            tracing::info!("volume capped to {:.0}%", s.max_volume);
            // `level` was measured at the old volume
            return Ok(());
        }
        let Some(level) = level.filter(|l| l - limit > 0.5) else {
            self.over_since = None;
            return self.release(now, rd, heard, limit, out);
        };
        let over_since = *self.over_since.get_or_insert(now);
        if limiting {
            if self.window.iter().map(|w| w.secs).sum::<f64>() < MIN_WINDOW_S {
                return Ok(());
            }
            let target = rd.volume_db - (level - limit) - 0.5;
            let dipping = s.restore_volume;
            if self.restore_to.is_none() && dipping {
                self.restore_to = Some(rd.volume_db);
                self.restore_dev = device.to_owned();
            }
            self.expected_vol = Some(out.set_volume_db(target, dipping, now)?);
            self.last_cut = now;
            tracing::debug!("limited: {level:.1} dB -> volume {target:.1} dB");
            self.over_since = None;
            if now - self.last_warn > if dipping { DIP_NOTIFY_S } else { s.warn_every } && !self.quiet(now) {
                self.last_warn = now;
                notices.push(Notice::Notify(if dipping {
                    format!(
                        "Dipping the volume while it is over {limit:.0} dB. It comes back up after the loud part."
                    )
                } else {
                    format!("Volume turned down to stay under {limit:.0} dB.")
                }));
            }
        } else if now - over_since >= 3.0 && now - self.last_warn > s.warn_every && !self.quiet(now) {
            self.last_warn = now;
            notices.push(Notice::Event { name: "hearing.over_limit", text: format!("{level:.0}") });
            notices.push(Notice::Notify(format!(
                "About {level:.0} dB, above your {limit:.0} dB limit. Safe for {} per day at this level.",
                fmt_duration(safe_seconds(level))
            )));
        }
        Ok(())
    }

    /// After a dip, turn back up towards your volume as soon as the loud part is over. `heard` is the level of
    /// the audible part of the last second at the current volume; the window holds the signal before the
    /// volume, so it follows each step at once and the rise stops where the music would come within
    /// RELEASE_HEADROOM_DB of the limit (the gap to the +0.5 dB cut is the hysteresis).
    fn release(
        &mut self,
        now: f64,
        rd: &Reading,
        heard: Option<f64>,
        limit: f64,
        out: &mut dyn Output,
    ) -> Result<(), String> {
        let Some(restore_to) = self.restore_to else { return Ok(()) };
        if now - self.last_cut < RELEASE_HOLD_S {
            return Ok(());
        }
        // silence says nothing about how loud the next part is
        let Some(heard) = heard else { return Ok(()) };
        let step = (RELEASE_DB_PER_S * rd.secs)
            .min(restore_to - rd.volume_db)
            .min(limit - RELEASE_HEADROOM_DB - heard);
        if step > 0.05 {
            self.expected_vol = Some(out.set_volume_db(rd.volume_db + step, true, now)?);
        }
        if self.expected_vol.is_some_and(|v| v >= restore_to - 0.05) {
            tracing::debug!("dip over: volume back to {restore_to:.1} dB");
            self.restore_to = None;
        }
        Ok(())
    }

    fn dose_warnings(&mut self, notices: &mut Vec<Notice>) {
        if !self.active.warn_dose || matches!(self.active.mode, Mode::Record | Mode::Off) {
            return;
        }
        for level in [50, 80, 100] {
            if self.dose * 100.0 >= f64::from(level) && self.warned_levels.insert(level) {
                notices.push(Notice::Toast(if level == 100 {
                    "You have used all of today's safe listening allowance. Give your ears a rest.".into()
                } else {
                    format!("You have used {level} % of today's safe listening allowance.")
                }));
            }
        }
    }

    fn quiet(&self, now: f64) -> bool {
        now < self.quiet_until
    }

    /// No warnings for this many seconds; 0 warns again. The limiter goes on.
    pub fn snooze(&mut self, now: f64, secs: f64) {
        self.quiet_until = now + secs;
    }

    /// Seconds until it warns again, while it is told not to.
    pub fn snoozed_for(&self, now: f64) -> Option<f64> {
        self.quiet(now).then_some(self.quiet_until - now)
    }

    /// The settings changed: dips only exist while they come back up by themselves.
    pub fn apply_settings(&mut self, settings: GuardSettings, now: f64, out: Option<&mut dyn Output>) {
        self.settings = settings;
        let device = out.as_ref().and_then(|o| o.device().cloned());
        self.active = device.map_or_else(|| self.settings.clone(), |d| self.settings_for(&d));
        if let Some(out) = out
            && (self.active.mode != Mode::Limit || !self.active.restore_volume)
        {
            if let Err(e) = out.reset_dip(now) {
                tracing::warn!("could not restore the app volumes: {e}");
            }
            self.restore_to = None;
        }
    }

    /// The guard goes away: don't leave a dip behind, unless you have moved the volume since.
    pub fn stop(&mut self, now: f64, out: Option<&mut dyn Output>) {
        if let (Some(restore_to), Some(expected), Some(out)) = (self.restore_to, self.expected_vol, out)
            && out.device().is_some_and(|d| d.id == self.restore_dev)
        {
            let result = out.refresh(now).and_then(|()| {
                if (out.volume_db() - expected).abs() <= 0.25 {
                    out.set_volume_db(restore_to, true, now).map(|_| ())
                } else {
                    Ok(())
                }
            });
            if let Err(e) = result {
                tracing::warn!("could not put the volume back: {e}");
            }
        }
        self.window.clear();
        self.display_level = None;
        self.reading = None;
        self.restore_to = None;
    }

    fn roll_day(&mut self, local: &LocalTime) {
        if local.date != self.day {
            self.flush_day();
            self.day = local.date.clone();
            self.dose = 0.0;
            self.listen_seconds = 0.0;
            self.minutes.clear();
            self.warned_levels.clear();
            // Python saved the finished day on the spot
            self.dirty = true;
            self.last_save = f64::NEG_INFINITY;
        }
    }

    /// Takes hearing.json as read (`None`: missing or unreadable) and today's entry from it.
    pub fn load(&mut self, file: Option<Value>, today: &str) {
        self.data = match file {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        };
        self.day = today.to_owned();
        if !self.data.get("days").is_some_and(Value::is_object) {
            self.data.insert("days".into(), json!({}));
        }
        if !self.data.get("calibrations").is_some_and(Value::is_object) {
            self.data.insert("calibrations".into(), json!({}));
        }
        let days = self.days_mut();
        // Days recorded while the PC clock had jumped ahead would otherwise never age out (they always sort
        // newest), and once that date really comes their phantom dose would be added to the real day.
        let future: Vec<String> = days.keys().filter(|k| k.as_str() > today).cloned().collect();
        for k in &future {
            days.shift_remove(k);
        }
        if !future.is_empty() {
            tracing::info!(
                "dropped {} day(s) dated in the future (the clock was ahead): {}",
                future.len(),
                future.join(", ")
            );
        }
        self.dose = 0.0;
        self.listen_seconds = 0.0;
        self.minutes.clear();
        let entry = self.data["days"].get(today).cloned().unwrap_or(Value::Null);
        if self.load_day(&entry).is_none() {
            tracing::error!("today's entry in hearing.json is damaged; starting the day fresh");
            self.minutes.clear();
        }
        self.warned_levels =
            [50, 80, 100].into_iter().filter(|lv| self.dose * 100.0 >= f64::from(*lv)).collect();
        self.dirty = false;
    }

    /// Python's try block: the minutes, then the dose, then the time listened; `None` where it gave up.
    fn load_day(&mut self, entry: &Value) -> Option<()> {
        if !entry.is_object() && !entry.is_null() {
            return None;
        }
        if let Some(minutes) = entry.get("minutes") {
            for (k, v) in minutes.as_object()? {
                // files before the seconds were stored hold only the level
                let (db, secs) = match v {
                    Value::Array(pair) if pair.len() == 2 => (py_float(&pair[0])?, py_float(&pair[1])?),
                    other => (py_float(other)?, 60.0),
                };
                let minute: u32 = k.trim().parse().ok()?;
                self.minutes.insert(minute, [10f64.powf(db / 10.0) * secs, secs]);
            }
        }
        self.dose = entry.get("dose").map_or(Some(0.0), py_float)?;
        // fold from 0.0: an empty float sum in Rust is -0.0, and that would be saved as "-0.0"
        let summed = self.minutes.values().fold(0.0, |acc, m| acc + m[1]);
        self.listen_seconds = entry.get("listen").map_or(Some(summed), py_float)?;
        Some(())
    }

    fn days_mut(&mut self) -> &mut Map<String, Value> {
        self.data.entry("days").or_insert_with(|| json!({})).as_object_mut().expect("days was made an object")
    }

    /// Writes today into the data (called before saving and when the day rolls over).
    fn flush_day(&mut self) {
        let minutes: Map<String, Value> = self
            .minutes
            .iter()
            .filter(|(_, [e, s])| *e > 0.0 && *s > 0.0)
            .filter_map(|(m, [e, s])| {
                Some((m.to_string(), json!([round_to(energy_db(*e, *s)?, 1), round_to(*s, 1)])))
            })
            .collect();
        let entry = json!({
            "dose": round_to(self.dose, 6),
            "listen": round_to(self.listen_seconds, 1),
            "minutes": minutes,
        });
        let day = self.day.clone();
        let days = self.days_mut();
        days.insert(day, entry);
        let mut keys: Vec<String> = days.keys().cloned().collect();
        keys.sort();
        if keys.len() > KEEP_DAYS {
            for k in &keys[..keys.len() - KEEP_DAYS] {
                days.shift_remove(k);
            }
        }
    }

    /// hearing.json as it should be written now.
    pub fn save_value(&mut self, now: f64) -> Value {
        self.last_save = now;
        self.dirty = false;
        self.flush_day();
        Value::Object(self.data.clone())
    }

    /// Whether the minute-by-minute record is due to be written (once a minute while something changes).
    pub fn save_due(&self, now: f64) -> bool {
        self.dirty && now - self.last_save > SAVE_S
    }

    /// When the record is next due, if anything changed.
    pub fn next_save(&self) -> f64 {
        self.last_save + SAVE_S
    }

    /// The guard starts ticking: the first save waits a minute, as Python's did.
    pub fn started(&mut self, now: f64) {
        self.last_save = now;
    }

    pub fn reset_today(&mut self) {
        self.dose = 0.0;
        self.listen_seconds = 0.0;
        self.minutes.clear();
        self.warned_levels.clear();
        self.dirty = true;
    }

    pub fn today_average(&self) -> Option<f64> {
        energy_db(self.minutes.values().map(|m| m[0]).sum(), self.minutes.values().map(|m| m[1]).sum())
    }

    /// Each minute's level today.
    pub fn today_minutes(&self) -> Vec<(u32, f64)> {
        self.minutes.iter().filter_map(|(m, [e, s])| Some((*m, energy_db(*e, *s)?))).collect()
    }

    /// (day, average dB(A) while something played, dose) for the last days, oldest first. `dates` are
    /// those days as `YYYY-MM-DD`, today last.
    pub fn week(&self, dates: &[String]) -> Vec<(String, Option<f64>, f64)> {
        let days = self.data.get("days").and_then(Value::as_object);
        dates
            .iter()
            .enumerate()
            .map(|(i, d)| {
                if i + 1 == dates.len() {
                    return (d.clone(), self.today_average(), self.dose);
                }
                let entry = days.and_then(|m| m.get(d));
                let (avg, dose) = entry.map_or((None, 0.0), past_day);
                (d.clone(), avg, dose)
            })
            .collect()
    }

    fn calibration_entry(&self, device: &str) -> Option<&Map<String, Value>> {
        let all = self.data.get("calibrations")?;
        let entry = |id: &str| all.get(id)?.as_object();
        entry(device).or_else(|| entry(Device::before_ports(device)?))
    }

    /// The output's own entry to change, made from what was saved for its sink when it has none yet.
    fn entry_mut(&mut self, device: &str, name: &str) -> &mut Map<String, Value> {
        let start = self.calibration_entry(device).cloned().unwrap_or_default();
        let entry = self.calibrations_mut().entry(device).or_insert(Value::Null);
        if !entry.is_object() {
            *entry = Value::Object(start);
        }
        let entry = entry.as_object_mut().expect("just made an object");
        entry.insert("name".into(), json!(name));
        entry
    }

    /// What was chosen for this output alone.
    pub fn own(&self, device: &str) -> Own {
        let Some(entry) = self.calibration_entry(device) else { return Own::default() };
        let text = |k: &str| entry.get(k).and_then(Value::as_str);
        Own {
            speakers: text("type").map(|t| t == "speakers"),
            mode: text("mode").filter(|m| *m != "follow").map(Mode::from_key),
            limit_db: entry.get("limit").and_then(number),
            max_volume: entry.get("max_volume").and_then(number),
        }
    }

    pub fn set_own(&mut self, device: &str, name: &str, own: &Own) {
        let entry = self.entry_mut(device, name);
        let mut put = |key: &str, value: Option<Value>| match value {
            Some(v) => {
                entry.insert(key.to_owned(), v);
            }
            None => {
                entry.shift_remove(key);
            }
        };
        put("type", own.speakers.map(|s| json!(if s { "speakers" } else { "headphones" })));
        put("mode", own.mode.map(|m| json!(m.key())));
        put("limit", own.limit_db.map(|v| json!(v)));
        put("max_volume", own.max_volume.map(|v| json!(v)));
        self.dirty = true;
    }

    pub fn on_speakers(&self, device: &Device) -> bool {
        self.own(&device.id).speakers.unwrap_or(device.speakers)
    }

    /// The settings with what was chosen for this output, and for speakers, over them.
    pub fn settings_for(&self, device: &Device) -> GuardSettings {
        let mut s = self.settings.clone();
        let own = self.own(&device.id);
        let speakers = own.speakers.unwrap_or(device.speakers);
        s.mode = own.mode.or(s.speakers_mode.filter(|_| speakers)).unwrap_or(s.mode);
        s.limit_db = own.limit_db.unwrap_or(s.limit_db);
        s.max_volume = own.max_volume.unwrap_or(s.max_volume);
        s
    }

    /// Every day there is, oldest first, as a table for a spreadsheet.
    pub fn csv(&mut self) -> String {
        self.flush_day();
        let mut out = String::from("date,average_dba,dose_percent,listened_minutes\n");
        let days = self.data.get("days").and_then(Value::as_object);
        let mut rows: Vec<(&String, &Value)> = days.into_iter().flatten().collect();
        rows.sort_by_key(|(day, _)| day.as_str());
        for (day, entry) in rows {
            let (avg, dose) = past_day(entry);
            let avg = avg.map(|a| format!("{a:.1}")).unwrap_or_default();
            let minutes = entry.get("listen").and_then(py_float).unwrap_or(0.0) / 60.0;
            out += &format!("{day},{avg},{:.1},{minutes:.1}\n", dose * 100.0);
        }
        out
    }

    /// (calibration dB, true when it was measured for this device rather than the default).
    pub fn calibration_for(&self, device: &str) -> (f64, bool) {
        match self.calibration_entry(device).and_then(|c| number(c.get("db")?)) {
            Some(db) => (db, true),
            None => (self.settings.calibration, false),
        }
    }

    /// What the headphones' own volume shows (`None`: not set, taken as 100 %).
    pub fn headset_pct(&self, device: &str) -> Option<f64> {
        self.calibration_entry(device).and_then(|c| number(c.get("headset")?)).filter(|v| *v > 0.0)
    }

    /// How much louder (+) or quieter (-) than at 100 % the headphones' own volume makes things.
    pub fn headset_db(&self, device: &str) -> f64 {
        let Some(pct) = self.headset_pct(device) else { return 0.0 };
        let scale = if self.settings.headset_linear { 20.0 } else { 60.0 };
        scale * (pct.max(1.0) / 100.0).log10()
    }

    fn calibrations_mut(&mut self) -> &mut Map<String, Value> {
        self.data
            .entry("calibrations")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .expect("calibrations was made an object")
    }

    pub fn set_headset(&mut self, device: &str, name: &str, pct: Option<f64>) {
        let entry = self.entry_mut(device, name);
        match pct.filter(|p| *p > 0.0) {
            Some(p) => {
                entry.insert("headset".into(), json!(p));
            }
            None => {
                entry.shift_remove("headset");
            }
        }
        // the last second was heard at the old headset volume
        self.window.clear();
        self.dirty = true;
    }

    /// Stores a measured calibration (`None`: back to the default) and gives back the line to tell.
    pub fn set_calibration(&mut self, device: &str, name: &str, value: Option<f64>, today: &str) -> String {
        match value {
            None => {
                let entry = self.entry_mut(device, name);
                entry.shift_remove("db");
                entry.shift_remove("date");
                let nothing_left = entry.len() == 1;
                // what the sink had before its jacks were told apart must not come back in its place
                let covers =
                    Device::before_ports(device).is_some_and(|d| self.calibration_entry(d).is_some());
                if nothing_left && !covers {
                    self.calibrations_mut().shift_remove(device);
                }
                self.dirty = true;
                format!("{name} uses the default calibration again.")
            }
            Some(v) => {
                // measured with the headset at its current volume: stored as if it were at 100 %
                let value = round_to(v - self.headset_db(device), 1);
                let entry = self.entry_mut(device, name);
                entry.insert("db".into(), json!(value));
                entry.insert("date".into(), json!(today));
                self.dirty = true;
                format!("{name}: {value:.1} dB at 100 % volume with a full-scale tone.")
            }
        }
    }

    pub fn start_calibration_measure(&mut self, device: Option<&str>) {
        self.cal = Some((device.unwrap_or_default().to_owned(), 0.0, 0.0));
    }

    pub fn stop_calibration_measure(&mut self) {
        self.cal = None;
    }

    /// (average signal + volume in dB since the measurement started, seconds measured).
    pub fn calibration_measure(&self) -> (Option<f64>, f64) {
        match &self.cal {
            Some((_, e, s)) => (energy_db(*e, *s), *s),
            None => (None, 0.0),
        }
    }
}

/// An older day's (average, dose) from its saved entry; damaged entries count as nothing heard.
fn past_day(entry: &Value) -> (Option<f64>, f64) {
    let read = || -> Option<(Option<f64>, f64)> {
        let (mut energy, mut secs) = (0.0, 0.0);
        if let Some(m) = entry.get("minutes").filter(|m| !m.is_null()) {
            for v in m.as_object()?.values() {
                let (db, s) = match v {
                    Value::Array(pair) if pair.len() == 2 => (py_float(&pair[0])?, py_float(&pair[1])?),
                    other => (py_float(other)?, 60.0),
                };
                energy += 10f64.powf(db / 10.0) * s;
                secs += s;
            }
        }
        let dose = entry.get("dose").map_or(Some(0.0), py_float)?;
        Some((energy_db(energy, secs), dose))
    };
    read().unwrap_or((None, 0.0))
}

fn number(v: &Value) -> Option<f64> {
    if v.is_boolean() { None } else { v.as_f64() }
}

/// Python's `float(x)` for what JSON can hold: numbers, and text that reads as one.
fn py_float(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Python's `round(x, n)` (the exact binary value, halves to even).
pub fn round_to(x: f64, places: usize) -> f64 {
    format!("{x:.places$}").parse().unwrap_or(x)
}

/// The TODAY chart: today's level from the first sound of the day to now, as bars of 5 to 30 minutes.
#[derive(Debug, Clone, PartialEq)]
pub struct TodayBars {
    /// First and last minute shown (the last is now, exclusive).
    pub span: (u32, u32),
    pub bucket: u32,
    /// (first minute, energy-average level, seconds listened) per bar.
    pub bars: Vec<(u32, Option<f64>, f64)>,
}

pub fn today_bars(minutes: &IndexMap<u32, [f64; 2]>, now_minute: u32) -> TodayBars {
    let end = now_minute + 1;
    let audible =
        |[e, s]: &[f64; 2]| *s > 0.0 && *e > 0.0 && energy_db(*e, *s).is_some_and(|d| d >= AUDIBLE_DB);
    let first =
        minutes.iter().filter(|(_, v)| audible(v)).map(|(m, _)| *m as i64).min().unwrap_or(end as i64 - 30);
    let length = end as i64 - first;
    let bucket: u32 = if length <= 120 {
        5
    } else if length <= 360 {
        10
    } else if length <= 720 {
        15
    } else {
        30
    };
    let start = (first.min(end as i64 - i64::from(bucket)).div_euclid(i64::from(bucket)) * i64::from(bucket))
        .max(0) as u32;
    let stop = end.max(start + bucket);
    let mut bars = Vec::new();
    let mut b0 = start;
    while b0 < stop {
        let (mut e, mut s) = (0.0, 0.0);
        for m in b0..b0 + bucket {
            if let Some(v) = minutes.get(&m).filter(|v| audible(v)) {
                e += v[0];
                s += v[1];
            }
        }
        // energy average, like a sound level meter's Leq
        bars.push((b0, energy_db(e, s), s));
        b0 += bucket;
    }
    TodayBars { span: (start, stop), bucket, bars }
}
