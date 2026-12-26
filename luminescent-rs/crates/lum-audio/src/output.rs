//! The default output device as Hearing Guard sees it, whatever the system: its master volume, the dip it puts
//! on the app streams, and a reading of what is playing. `pulse_output` and `wasapi` fill it in; the tests fill
//! it with a pretend sound server.

use std::collections::{HashMap, VecDeque};

/// One tick's measurement (Python's `Reading`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// The A-weighted level over `secs` in dBFS, before our dip; `None` is silence.
    pub level: Option<f64>,
    /// How much time this reading covers.
    pub secs: f64,
    pub source: Source,
    /// The effective volume: master plus the dip on the app streams.
    pub volume_db: f64,
    /// The master volume.
    pub volume_pct: f64,
    pub muted: bool,
    pub dip_db: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    #[default]
    Silence,
    Loopback,
    /// Windows' peak meter while the loopback starts up or an exclusive-mode app bypasses it.
    Peak,
}

/// Which output this is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// The volume is applied in the hardware, after anything software can record, so the recording is
    /// certainly before the volume (Windows tells; PipeWire's monitor is before the volume too).
    pub hw_volume: bool,
    /// The system says these are speakers and not something at your ear.
    pub speakers: bool,
}

impl Device {
    /// What this output was called before its jack was part of the id, for what was saved under that.
    pub fn before_ports(id: &str) -> Option<&str> {
        id.split_once(PORT).map(|(sink, _)| sink)
    }
}

/// Between the sink and its port in an id.
pub const PORT: char = '#';

/// What the guard needs to change on the output. Every call may wait on the sound server.
pub trait Output {
    fn device(&self) -> Option<&Device>;
    fn master_db(&self) -> f64;
    fn dip_db(&self) -> f64;

    fn volume_db(&self) -> f64 {
        self.master_db() + self.dip_db()
    }

    /// The master volume as a fraction (1.0 = 100 %).
    fn volume_linear(&self) -> f64;

    /// Sets the effective volume and gives back what it is now: by dipping the app streams (never above
    /// master + 0) or, with `dip` false, by moving the master volume.
    fn set_volume_db(&mut self, db: f64, dip: bool, now: f64) -> Result<f64, String>;

    /// The app streams back to the volumes you gave them.
    fn reset_dip(&mut self, now: f64) -> Result<(), String>;

    /// The hard cap: moves the master volume (only ever down).
    fn set_volume_percent(&mut self, pct: f64) -> Result<(), String>;

    /// Reads the volumes again (and gives the dip to streams that started since).
    fn refresh(&mut self, now: f64) -> Result<(), String>;

    /// The app streams we have turned down and the volume each goes back to, written down in case the app
    /// stops before it can put them back (D86).
    fn dipped_streams(&self) -> Vec<SavedDip> {
        Vec::new()
    }

    /// After a crash: gives streams that are still below the volume they had it back. The answer says for each of
    /// `saved` whether its app was there; the others may play again later.
    fn restore_streams(&mut self, saved: &[SavedDip]) -> Result<Vec<bool>, String> {
        Ok(vec![false; saved.len()])
    }
}

/// A stream a dip turned down, as `hearing_dips.json` keeps it.
#[derive(Debug, Clone, PartialEq)]
pub struct SavedDip {
    pub key: String,
    pub app: String,
    pub base: Vec<f64>,
}

impl SavedDip {
    /// Streams are numbered from the start again when the sound server restarts, so the app has to be the same. Only
    /// a stream whose app is not known goes by its number, and only to one that is not known either.
    pub fn is_for(&self, stream: &StreamVolume) -> bool {
        self.app == stream.app && (!self.app.is_empty() || self.key == stream.key)
    }

    /// The volume it had, for a stream of `channels`.
    fn volumes(&self, channels: usize) -> Vec<f64> {
        if self.base.len() == channels {
            return self.base.clone();
        }
        vec![self.base.iter().sum::<f64>() / self.base.len().max(1) as f64; channels]
    }
}

/// The app in a Windows session's id, `{device}|\Device\...\app.exe%b{...}|1%b1234`: the same after a restart.
pub fn session_app(id: &str) -> String {
    let program = id.split('|').nth(1).unwrap_or_default();
    program.split("%b").next().unwrap_or_default().to_owned()
}

/// No output device: the guard still ticks, to let the display and the window go.
#[derive(Debug, Default)]
pub struct NoOutput;

impl Output for NoOutput {
    fn device(&self) -> Option<&Device> {
        None
    }

    fn master_db(&self) -> f64 {
        0.0
    }

    fn dip_db(&self) -> f64 {
        0.0
    }

    fn volume_linear(&self) -> f64 {
        0.0
    }

    fn set_volume_db(&mut self, _db: f64, _dip: bool, _now: f64) -> Result<f64, String> {
        Err("no output device".into())
    }

    fn reset_dip(&mut self, _now: f64) -> Result<(), String> {
        Ok(())
    }

    fn set_volume_percent(&mut self, _pct: f64) -> Result<(), String> {
        Err("no output device".into())
    }

    fn refresh(&mut self, _now: f64) -> Result<(), String> {
        Ok(())
    }
}

/// Whether a stream we turned down is still below the volume it should go back to (anything else means you
/// have set it yourself since, and it is left alone).
pub fn still_dipped(current: &[f64], base: &[f64]) -> bool {
    current.iter().zip(base).any(|(c, b)| *c < b - 0.003)
}

/// One app stream's volume: a value per channel on PipeWire, one on Windows.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamVolume {
    pub key: String,
    pub values: Vec<f64>,
    /// The app it belongs to, empty when the system does not say.
    pub app: String,
}

/// A stream we turned down: from what, and to what.
#[derive(Debug, Clone, PartialEq)]
struct Dipped {
    base: Vec<f64>,
    applied: Vec<f64>,
    app: String,
}

/// The app-stream side of a dip, the same on both systems (Python's `Endpoint._apply_dip`): which streams we
/// turned down from what, so a dip only ever brings an app back to the volume you gave it, and a volume you
/// change during a dip is kept, relative to the dip.
#[derive(Debug, Clone)]
pub struct Dipper {
    /// dB to a volume factor: 60 for PipeWire's cubic scale (-60 dB = 0.1), 20 for Windows' linear gains.
    scale: f64,
    /// PipeWire stores volumes in steps of 1/65536.
    steps: bool,
    streams: HashMap<String, Dipped>,
    /// Apps whose stream ended while it was turned down. The sound server remembers an app's last volume and gives
    /// its next stream (the next track, the output after this one) the lowered one.
    ended: HashMap<String, Dipped>,
    /// (time, dip) for matching recorded audio to the dip it was played at.
    dips: VecDeque<(f64, f64)>,
    pub dip_db: f64,
}

impl Dipped {
    fn is_at(&self, values: &[f64]) -> bool {
        // the server may give the new stream another number of channels
        let level = self.applied.first().copied().unwrap_or(0.0);
        values.iter().all(|v| (v - level).abs() < 0.003) || values == self.applied
    }
}

impl Dipper {
    pub fn cubic() -> Dipper {
        Dipper::new(60.0, true)
    }

    pub fn linear() -> Dipper {
        Dipper::new(20.0, false)
    }

    fn new(scale: f64, steps: bool) -> Dipper {
        Dipper {
            scale,
            steps,
            streams: HashMap::new(),
            ended: HashMap::new(),
            dips: VecDeque::from([(0.0, 0.0)]),
            dip_db: 0.0,
        }
    }

    /// The dip that was in force at monotonic time `t`.
    pub fn dip_at(&self, t: f64) -> f64 {
        self.dips.iter().rev().find(|(when, _)| *when <= t).or(self.dips.front()).map_or(0.0, |d| d.1)
    }

    pub fn holds_streams(&self) -> bool {
        !self.streams.is_empty()
    }

    pub fn holds(&self, key: &str) -> bool {
        self.streams.contains_key(key)
    }

    /// Whether one we turned down is not among `streams`.
    fn misses(&self, streams: &[StreamVolume]) -> bool {
        self.streams.keys().any(|key| !streams.iter().any(|s| s.key == *key))
    }

    /// Forgets a stream and gives back the volume it had.
    fn let_go(&mut self, key: &str) -> Option<Vec<f64>> {
        self.streams.remove(key).map(|d| d.base)
    }

    /// Something may still have to be put back when its app plays again.
    pub fn waits_for_apps(&self) -> bool {
        !self.ended.is_empty()
    }

    /// Works out the dip on every stream now playing on the output; gives back the volumes to set.
    pub fn apply(&mut self, dip: f64, now: f64, streams: &[StreamVolume]) -> Vec<StreamVolume> {
        // first, since the app may have its next stream already
        let gone: Vec<String> =
            self.streams.keys().filter(|key| !streams.iter().any(|s| s.key == **key)).cloned().collect();
        for key in gone {
            if let Some(dipped) = self.streams.remove(&key).filter(|d| !d.app.is_empty()) {
                self.ended.insert(dipped.app.clone(), dipped);
            }
        }
        let factor = 10f64.powf(dip / self.scale);
        let mut out = Vec::new();
        for s in streams {
            let base = match self.streams.get(&s.key) {
                None => match self.ended.remove(&s.app) {
                    // a new stream of an app we turned down, at the volume we left it with
                    Some(old) if old.is_at(&s.values) => old.base,
                    // a stream we have not touched: its volume is yours
                    _ => s.values.clone(),
                },
                Some(Dipped { base, applied, .. }) => {
                    if s.values.iter().zip(applied).any(|(c, a)| (c - a).abs() > 0.003) {
                        // you moved this app's volume during a dip: keep that, relative to the dip
                        let old = self.dip_at(now);
                        let old_factor = if old < 0.0 { 10f64.powf(old / self.scale) } else { 1.0 };
                        s.values.iter().map(|c| (c / old_factor).min(1.0)).collect()
                    } else {
                        base.clone()
                    }
                }
            };
            let target: Vec<f64> = if dip >= 0.0 {
                base.clone()
            } else if self.steps {
                base.iter().map(|b| (b * factor * 65536.0).round() / 65536.0).collect()
            } else {
                base.iter().map(|b| b * factor).collect()
            };
            if s.values.iter().zip(&target).any(|(c, t)| (c - t).abs() > 1e-4) {
                out.push(StreamVolume { key: s.key.clone(), values: target.clone(), app: s.app.clone() });
            }
            if dip >= 0.0 {
                self.streams.remove(&s.key);
            } else {
                self.streams.insert(s.key.clone(), Dipped { base, applied: target, app: s.app.clone() });
            }
        }
        out
    }

    /// Notes the new dip after it was applied.
    pub fn record(&mut self, dip: f64, now: f64) {
        self.dip_db = if dip < -0.01 { dip } else { 0.0 };
        if self.dips.len() == 64 {
            self.dips.pop_front();
        }
        self.dips.push_back((now, self.dip_db));
    }

    /// What the streams we turned down should go back to (written down in case the app stops before it
    /// could put them back).
    pub fn bases(&self) -> Vec<SavedDip> {
        let one = |(key, d): (&String, &Dipped)| SavedDip {
            key: key.clone(),
            app: d.app.clone(),
            base: d.base.clone(),
        };
        let mut out: Vec<_> = self.streams.iter().map(one).collect();
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }
}

/// The output on a server that speaks in channel volumes on the cubic scale (PipeWire / PulseAudio). The
/// server itself is behind [`Server`], so the tests run Python's scenarios against a pretend one.
#[derive(Debug)]
pub struct CubicOutput<S> {
    pub server: S,
    pub device: Device,
    pub sink: SinkState,
    pub dipper: Dipper,
}

/// The output's state as last read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SinkState {
    pub index: u32,
    pub volumes: Vec<f64>,
    pub muted: bool,
    pub running: bool,
}

pub trait Server {
    fn sink(&mut self, index: u32) -> Result<SinkState, String>;
    /// The app streams on output `sink`, keyed by their index.
    fn streams(&mut self, sink: u32) -> Result<Vec<StreamVolume>, String>;
    /// The app streams on every output: when another one becomes the default, the server has moved them there
    /// before we hear of it.
    fn all_streams(&mut self) -> Result<Vec<StreamVolume>, String>;
    fn set_stream(&mut self, key: &str, values: &[f64]) -> Result<(), String>;
    fn set_sink(&mut self, index: u32, value: f64, channels: usize) -> Result<(), String>;
}

const MIN_DB: f64 = -90.0;
const MAX_DB: f64 = 0.0;

impl<S: Server> CubicOutput<S> {
    pub fn new(server: S, device: Device, sink: SinkState) -> CubicOutput<S> {
        CubicOutput { server, device, sink, dipper: Dipper::cubic() }
    }

    fn apply_dip(&mut self, dip: f64, now: f64) -> Result<(), String> {
        let streams = self.server.streams(self.sink.index)?;
        if self.dipper.misses(&streams) {
            // one that was moved to another output is not ours to turn down any more; the others have ended
            for s in self.server.all_streams()? {
                if !streams.iter().any(|here| here.key == s.key)
                    && let Some(base) = self.dipper.let_go(&s.key)
                {
                    self.server.set_stream(&s.key, &base)?;
                }
            }
        }
        for s in self.dipper.apply(dip, now, &streams) {
            self.server.set_stream(&s.key, &s.values)?;
        }
        Ok(())
    }

    pub fn running(&self) -> bool {
        self.sink.running
    }

    pub fn muted(&self) -> bool {
        self.sink.muted
    }
}

impl<S: Server> Output for CubicOutput<S> {
    fn device(&self) -> Option<&Device> {
        Some(&self.device)
    }

    fn volume_linear(&self) -> f64 {
        let v = &self.sink.volumes;
        if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 }
    }

    fn master_db(&self) -> f64 {
        let v = self.volume_linear();
        // PulseAudio's cubic scale
        if v > 0.0 { MIN_DB.max(60.0 * v.log10()) } else { MIN_DB }
    }

    fn dip_db(&self) -> f64 {
        self.dipper.dip_db
    }

    fn set_volume_db(&mut self, db: f64, dip: bool, now: f64) -> Result<f64, String> {
        // never above 0 dB, or above where the master already is when it is turned past 100 %
        let db = MIN_DB.max(db.min(MAX_DB.max(self.master_db())));
        if dip {
            let new = (db - self.master_db()).clamp(-60.0, 0.0);
            if (new - self.dipper.dip_db).abs() > 0.01 {
                self.apply_dip(new, now)?;
                self.dipper.record(new, now);
            }
            return Ok(self.volume_db());
        }
        let value = if db > MIN_DB { 10f64.powf(db / 60.0) } else { 0.0 };
        self.server.set_sink(
            self.sink.index,
            (value * 65536.0).round() / 65536.0,
            self.sink.volumes.len(),
        )?;
        self.sink = self.server.sink(self.sink.index)?;
        Ok(self.volume_db())
    }

    fn reset_dip(&mut self, now: f64) -> Result<(), String> {
        if self.dipper.dip_db < 0.0 || self.dipper.holds_streams() {
            let mut streams = self.server.all_streams()?;
            streams.retain(|s| self.dipper.holds(&s.key));
            for s in self.dipper.apply(0.0, now, &streams) {
                self.server.set_stream(&s.key, &s.values)?;
            }
            self.dipper.record(0.0, now);
        }
        Ok(())
    }

    fn set_volume_percent(&mut self, pct: f64) -> Result<(), String> {
        let value = (pct / 100.0).clamp(0.0, 1.5);
        self.server.set_sink(
            self.sink.index,
            (value * 65536.0).round() / 65536.0,
            self.sink.volumes.len(),
        )?;
        self.sink = self.server.sink(self.sink.index)?;
        Ok(())
    }

    fn refresh(&mut self, now: f64) -> Result<(), String> {
        self.sink = self.server.sink(self.sink.index)?;
        if self.dipper.dip_db < 0.0 || self.dipper.waits_for_apps() {
            // streams that started since the last tick get the dip too
            self.apply_dip(self.dipper.dip_db, now)?;
        }
        Ok(())
    }

    fn dipped_streams(&self) -> Vec<SavedDip> {
        self.dipper.bases()
    }

    fn restore_streams(&mut self, saved: &[SavedDip]) -> Result<Vec<bool>, String> {
        let mut there = vec![false; saved.len()];
        for s in self.server.all_streams()? {
            let Some(at) = saved.iter().position(|dip| dip.is_for(&s)) else { continue };
            let base = saved[at].volumes(s.values.len());
            // one this run has turned down already took the volume it found for the app's own
            if still_dipped(&s.values, &base) && !self.dipper.holds(&s.key) {
                self.server.set_stream(&s.key, &base)?;
            }
            for (there, dip) in there.iter_mut().zip(saved) {
                *there |= dip.is_for(&s);
            }
        }
        Ok(there)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sound server with its streams as (key, output, app, volume).
    #[derive(Debug, Default)]
    struct Desk(Vec<(&'static str, u32, &'static str, f64)>);

    impl Server for Desk {
        fn sink(&mut self, index: u32) -> Result<SinkState, String> {
            Ok(SinkState { index, volumes: vec![1.0], muted: false, running: true })
        }

        fn streams(&mut self, sink: u32) -> Result<Vec<StreamVolume>, String> {
            let here: Vec<&str> = self.0.iter().filter(|s| s.1 == sink).map(|s| s.0).collect();
            Ok(self.all_streams()?.into_iter().filter(|s| here.contains(&s.key.as_str())).collect())
        }

        fn all_streams(&mut self) -> Result<Vec<StreamVolume>, String> {
            let one = |s: &(&str, u32, &str, f64)| StreamVolume {
                key: s.0.into(),
                values: vec![s.3],
                app: s.2.into(),
            };
            Ok(self.0.iter().map(one).collect())
        }

        fn set_stream(&mut self, key: &str, values: &[f64]) -> Result<(), String> {
            self.0.iter_mut().find(|s| s.0 == key).ok_or("no such stream")?.3 = values[0];
            Ok(())
        }

        fn set_sink(&mut self, _: u32, _: f64, _: usize) -> Result<(), String> {
            Ok(())
        }
    }

    fn dipped() -> CubicOutput<Desk> {
        let desk = Desk(vec![("1", 7, "Spotify", 0.8), ("2", 7, "Firefox", 0.5)]);
        let sink = SinkState { index: 7, volumes: vec![1.0], muted: false, running: true };
        let mut out = CubicOutput::new(desk, Device::default(), sink);
        out.set_volume_db(-20.0, true, 1.0).expect("turned down");
        assert!(out.server.0.iter().all(|s| s.3 < 0.45), "{:?}", out.server.0);
        out
    }

    #[test]
    fn after_a_crash_only_the_same_app_is_turned_up() {
        let saved = dipped().dipped_streams();
        // the sound server restarted too: Discord has the number Spotify had
        let mut out = dipped();
        out.server = Desk(vec![("1", 7, "Discord", 0.1), ("5", 9, "Firefox", 0.2)]);
        out.dipper = Dipper::cubic();
        assert_eq!(out.restore_streams(&saved).expect("restored"), [false, true]);
        assert_eq!(out.server.0.iter().map(|s| s.3).collect::<Vec<_>>(), [0.1, 0.5]);
        // Spotify plays again later
        out.server.0.push(("6", 7, "Spotify", 0.1));
        assert_eq!(out.restore_streams(&saved[..1]).expect("restored"), [true]);
        assert_eq!(out.server.0[2].3, 0.8);
        assert_eq!(out.server.0[0].3, 0.1);
    }

    #[test]
    fn the_app_in_a_windows_session_id() {
        let id = r"{0.0.0.0}.{ab-1}|\Device\HarddiskVolume3\Spotify\Spotify.exe%b{0000}|1%b4242";
        assert_eq!(session_app(id), r"\Device\HarddiskVolume3\Spotify\Spotify.exe");
        assert_eq!(session_app("pid42"), "");
    }

    #[test]
    fn apps_get_their_volume_back_on_the_output_the_server_moved_them_to() {
        let mut out = dipped();
        // a headset went away: the server has moved everything before we hear of it
        out.server.0.iter_mut().for_each(|s| s.1 = 9);
        out.reset_dip(2.0).expect("reset");
        assert_eq!(out.server.0.iter().map(|s| s.3).collect::<Vec<_>>(), [0.8, 0.5]);
    }

    #[test]
    fn one_app_moved_to_another_output_is_let_go() {
        let mut out = dipped();
        out.server.0[0].1 = 9;
        out.refresh(2.0).expect("read");
        assert_eq!(out.server.0[0].3, 0.8);
        assert!(out.server.0[1].3 < 0.45, "the other one is still turned down");
    }

    #[test]
    fn the_next_track_is_not_left_at_the_lowered_volume() {
        let mut out = dipped();
        let low = out.server.0[0].3;
        out.server.0.remove(0);
        out.refresh(2.0).expect("read");
        out.reset_dip(3.0).expect("reset");
        // PipeWire gives Spotify's next stream the volume its last one ended with
        out.server.0.push(("3", 7, "Spotify", low));
        out.refresh(4.0).expect("read");
        assert_eq!(out.server.0.last().expect("the stream").3, 0.8);
        assert!(!out.dipper.waits_for_apps());
    }

    #[test]
    fn what_was_turned_down_is_known_after_the_server_came_back() {
        let old = dipped();
        let low = old.server.0[0].3;
        // a new connection, where every stream has another number
        let desk = Desk(vec![("11", 3, "Spotify", low)]);
        let mut out = CubicOutput::new(desk, Device::default(), SinkState { index: 3, ..old.sink.clone() });
        out.dipper = old.dipper;
        out.refresh(5.0).expect("read");
        out.reset_dip(6.0).expect("reset");
        assert_eq!(out.server.0[0].3, 0.8);
    }
}
