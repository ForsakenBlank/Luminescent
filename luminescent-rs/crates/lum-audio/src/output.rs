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
}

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
    fn dipped_streams(&self) -> Vec<(String, Vec<f64>)> {
        Vec::new()
    }

    /// After a crash: gives streams that are still below the volume they had it back; how many it changed.
    fn restore_streams(&mut self, _saved: &[(String, Vec<f64>)]) -> Result<usize, String> {
        Ok(0)
    }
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
    streams: HashMap<String, (Vec<f64>, Vec<f64>)>,
    /// (time, dip) for matching recorded audio to the dip it was played at.
    dips: VecDeque<(f64, f64)>,
    pub dip_db: f64,
}

impl Dipper {
    pub fn cubic() -> Dipper {
        Dipper::new(60.0, true)
    }

    pub fn linear() -> Dipper {
        Dipper::new(20.0, false)
    }

    fn new(scale: f64, steps: bool) -> Dipper {
        Dipper { scale, steps, streams: HashMap::new(), dips: VecDeque::from([(0.0, 0.0)]), dip_db: 0.0 }
    }

    /// The dip that was in force at monotonic time `t`.
    pub fn dip_at(&self, t: f64) -> f64 {
        self.dips.iter().rev().find(|(when, _)| *when <= t).or(self.dips.front()).map_or(0.0, |d| d.1)
    }

    pub fn holds_streams(&self) -> bool {
        !self.streams.is_empty()
    }

    /// Works out the dip on every stream now playing on the output; gives back the volumes to set.
    pub fn apply(&mut self, dip: f64, now: f64, streams: &[StreamVolume]) -> Vec<StreamVolume> {
        let factor = 10f64.powf(dip / self.scale);
        let mut out = Vec::new();
        for s in streams {
            let base = match self.streams.get(&s.key) {
                // a stream we have not touched: its volume is yours
                None => s.values.clone(),
                Some((base, applied)) => {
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
                out.push(StreamVolume { key: s.key.clone(), values: target.clone() });
            }
            if dip >= 0.0 {
                self.streams.remove(&s.key);
            } else {
                self.streams.insert(s.key.clone(), (base, target));
            }
        }
        self.streams.retain(|key, _| streams.iter().any(|s| &s.key == key));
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
    pub fn bases(&self) -> Vec<(String, Vec<f64>, Vec<f64>)> {
        let mut out: Vec<_> = self
            .streams
            .iter()
            .map(|(k, (base, applied))| (k.clone(), base.clone(), applied.clone()))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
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
            self.apply_dip(0.0, now)?;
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
        if self.dipper.dip_db < 0.0 {
            // streams that started since the last tick get the dip too
            self.apply_dip(self.dipper.dip_db, now)?;
        }
        Ok(())
    }

    fn dipped_streams(&self) -> Vec<(String, Vec<f64>)> {
        self.dipper.bases().into_iter().map(|(key, base, _)| (key, base)).collect()
    }

    fn restore_streams(&mut self, saved: &[(String, Vec<f64>)]) -> Result<usize, String> {
        let mut done = 0;
        for s in self.server.streams(self.sink.index)? {
            if let Some((_, base)) = saved.iter().find(|(key, _)| *key == s.key)
                && still_dipped(&s.values, base)
            {
                self.server.set_stream(&s.key, base)?;
                done += 1;
            }
        }
        Ok(done)
    }
}
