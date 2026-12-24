//! Hearing Guard on PipeWire / PulseAudio: the default output (a sink), the dip on its app streams and a
//! recording of its monitor while it plays (Python's `AudioMonitor`, `Endpoint` and `Loopback`).

use std::ffi::CString;
use std::os::fd::AsRawFd;
use std::time::Duration;

use pulseaudio::protocol::port_info::PortType;
use pulseaudio::protocol::{Prop, SinkInfo, SinkInputInfo, SinkState as PaState};

use crate::dsp;
use crate::output::{
    CubicOutput, Device, Dipper, Output, PORT, Reading, Server, SinkState, Source, StreamVolume,
};
use crate::pulse::{self, Conn};
use crate::service::{App, Monitor};
use crate::wake::Wake;

/// How often to ask the sound server which output is the default while something plays (it also says so
/// itself, through the subscription).
const DEVICE_CHECK_S: f64 = 2.0;
/// Stop recording after this long without sound.
const LOOPBACK_IDLE_S: f64 = 10.0;
/// -100 dBFS
const PLAYING_PEAK: f32 = 1e-5;
/// Audio being read now was played this long ago (at that moment's dip).
const DIP_LATENCY_S: f64 = 0.12;

fn err(e: pulse::Error) -> String {
    e.to_string()
}

impl Server for Conn {
    fn sink(&mut self, index: u32) -> Result<SinkState, String> {
        let s = self.sink_at(index).map_err(err)?;
        Ok(SinkState {
            index: s.index,
            volumes: pulse::values(&s.cvolume),
            muted: s.muted,
            running: s.state == PaState::Running,
        })
    }

    fn streams(&mut self, sink: u32) -> Result<Vec<StreamVolume>, String> {
        let inputs = self.sink_inputs().map_err(err)?;
        Ok(inputs.iter().filter(|si| si.sink_index == sink).map(stream_of).collect())
    }

    fn all_streams(&mut self) -> Result<Vec<StreamVolume>, String> {
        Ok(self.sink_inputs().map_err(err)?.iter().map(stream_of).collect())
    }

    fn set_stream(&mut self, key: &str, values: &[f64]) -> Result<(), String> {
        let index = key.parse().map_err(|_| format!("not a stream: {key}"))?;
        self.set_input_volume(index, pulse::per_channel(values)).map_err(err)
    }

    fn set_sink(&mut self, index: u32, value: f64, channels: usize) -> Result<(), String> {
        self.set_sink_volume(index, pulse::per_channel(&vec![value; channels.max(1)])).map_err(err)
    }
}

fn stream_of(si: &SinkInputInfo) -> StreamVolume {
    // both: Discord, for one, calls itself after the library that makes its sound
    let name = pulse::prop(&si.props, Prop::ApplicationName).unwrap_or_default();
    let app = match pulse::prop(&si.props, Prop::ApplicationProcessBinary) {
        Some(program) if !program.is_empty() => format!("{name} ({program})"),
        _ => name,
    };
    StreamVolume { key: si.index.to_string(), values: pulse::values(&si.cvolume), app }
}

/// The default output's monitor source.
#[derive(Debug, Clone, Default)]
struct MonitorSource {
    name: CString,
    index: u32,
}

#[derive(Debug, Default)]
pub struct PulseMonitor {
    out: Option<CubicOutput<Conn>>,
    /// What was turned down when the sound server went away or the output changed: the next one goes on from it.
    kept: Option<Dipper>,
    source: MonitorSource,
    error: String,
    loopback_error: String,
    check_at: f64,
    retry_at: f64,
    backoff: f64,
    loopback_retry_at: f64,
    last_sound: f64,
}

impl PulseMonitor {
    pub fn new() -> PulseMonitor {
        PulseMonitor { backoff: 1.0, ..PulseMonitor::default() }
    }

    fn ensure_device(&mut self, now: f64) -> bool {
        let changed = self.out.as_mut().is_some_and(|o| o.server.take_changed());
        if self.out.is_some() && now < self.check_at && !changed {
            return true;
        }
        if self.out.is_none() && now < self.retry_at {
            return false;
        }
        self.check_at = now + DEVICE_CHECK_S;
        match self.find_device() {
            Ok(()) => {
                self.error.clear();
                self.backoff = 1.0;
                true
            }
            Err(e) => {
                self.fail(e, now);
                false
            }
        }
    }

    fn find_device(&mut self) -> Result<(), String> {
        let mut conn = match self.out.take() {
            Some(out) => {
                let name = out.device.id.clone();
                let mut conn_out = out;
                let info = match conn_out.server.default_sink() {
                    Ok(info) => info,
                    Err(e) => {
                        self.kept = Some(conn_out.dipper);
                        return Err(err(e));
                    }
                };
                if device_of(&info).id == name {
                    self.out = Some(conn_out);
                    return Ok(());
                }
                // another output became the default: the old one gets its apps back
                if let Err(e) = conn_out.reset_dip(0.0) {
                    tracing::warn!("could not restore the app volumes: {e}");
                }
                conn_out.server.stop_capture();
                conn_out.server.watch_peaks(0, &[]).ok();
                self.kept = Some(conn_out.dipper);
                conn_out.server
            }
            None => {
                let mut conn = Conn::connect("Luminescent Hearing Guard").map_err(err)?;
                conn.subscribe().map_err(err)?;
                conn
            }
        };
        let info = conn.default_sink().map_err(err)?;
        self.source = MonitorSource {
            name: info.monitor_source_name.clone().unwrap_or_default(),
            index: info.monitor_source_index.unwrap_or(u32::MAX),
        };
        let sink = SinkState {
            index: info.index,
            volumes: pulse::values(&info.cvolume),
            muted: info.muted,
            running: info.state == PaState::Running,
        };
        let device = device_of(&info);
        tracing::info!("output device: {}", device.name);
        let mut out = CubicOutput::new(conn, device, sink);
        if let Some(dipper) = self.kept.take() {
            out.dipper = dipper;
        }
        self.out = Some(out);
        self.loopback_retry_at = 0.0;
        Ok(())
    }

    fn fail(&mut self, msg: String, now: f64) {
        // log each new problem once, not five times a second
        if msg != self.error {
            tracing::warn!("audio unavailable: {msg}");
        }
        self.error = msg;
        // the sound server may have restarted
        self.drop_output(now);
        self.retry_at = now + self.backoff;
        self.backoff = (self.backoff * 2.0).min(10.0);
    }

    fn drop_output(&mut self, now: f64) {
        if let Some(mut out) = self.out.take() {
            // never leave the apps turned down
            if let Err(e) = out.reset_dip(now) {
                tracing::warn!("could not restore the app volumes: {e}");
            }
            out.server.stop_capture();
            self.kept = Some(out.dipper);
        }
    }

    fn measure(&mut self, now: f64, dt: f64) -> Result<(Option<f64>, f64, Source), String> {
        let out = self.out.as_mut().expect("measure runs with an output");
        let (running, muted) = (out.sink.running, out.sink.muted);
        if !out.server.capturing() && running && !muted && now >= self.loopback_retry_at {
            match out.server.start_capture(&self.source.name) {
                Ok(()) => {
                    self.last_sound = now;
                    self.loopback_error.clear();
                }
                Err(e) => {
                    let msg = e.to_string();
                    if msg != self.loopback_error {
                        tracing::warn!("monitor recording unavailable: {msg}");
                    }
                    self.loopback_error = msg;
                    self.loopback_retry_at = now + 60.0;
                }
            }
        }
        let mut result = (None, dt, Source::Silence);
        if !out.server.capturing() {
            return Ok(result);
        }
        out.server.drain().map_err(err)?;
        if out.server.capture_killed() {
            tracing::warn!("the sound server ended the monitor recording");
            out.server.stop_capture();
            self.loopback_retry_at = now + 5.0;
            return Ok(result);
        }
        let Some(meter) = out.server.meter() else { return Ok(result) };
        let rate = meter.rate();
        let m = meter.take();
        if m.frames > 0 {
            // fewer frames than wall time: the rest was silence
            let secs = dt.max(m.frames as f64 / f64::from(rate));
            result.1 = secs;
            if let Some(level) = dsp::level_dbfs(&m, rate, secs)
                && !muted
            {
                // the recording already has our dip in it; the guard wants the level before it
                let dip = out.dipper.dip_at(now - DIP_LATENCY_S);
                result.0 = Some(level - dip);
                result.2 = Source::Loopback;
            }
            if m.peak > PLAYING_PEAK && !muted {
                self.last_sound = now;
            }
        }
        if now - self.last_sound > LOOPBACK_IDLE_S {
            // lets the sink go idle; restarted when it plays
            out.server.stop_capture();
        }
        Ok(result)
    }
}

impl Monitor for PulseMonitor {
    fn poll(&mut self, now: f64, dt: f64) -> Option<Reading> {
        if !self.ensure_device(now) {
            return None;
        }
        let read = (|| {
            let out = self.out.as_mut().expect("ensure_device found an output");
            out.refresh(now)?;
            let (volume_db, volume_pct, muted, dip_db) =
                (out.volume_db(), out.volume_linear() * 100.0, out.sink.muted, out.dip_db());
            let (level, secs, source) = self.measure(now, dt)?;
            Ok::<_, String>(Reading { level, secs, source, volume_db, volume_pct, muted, dip_db })
        })();
        match read {
            Ok(r) => Some(r),
            Err(e) => {
                self.fail(e, now);
                None
            }
        }
    }

    fn output(&mut self) -> Option<&mut dyn Output> {
        self.out.as_mut().map(|o| o as &mut dyn Output)
    }

    fn error(&self) -> &str {
        &self.error
    }

    fn busy(&self) -> bool {
        self.out.as_ref().is_some_and(|o| o.server.capturing() || (o.sink.running && !o.sink.muted))
    }

    fn retry_at(&self) -> Option<f64> {
        self.out.is_none().then_some(self.retry_at)
    }

    fn wait(&mut self, timeout: Option<Duration>, wake: &Wake) {
        let fd = self.out.as_ref().map(|o| o.server.as_raw_fd());
        if wake.sleep(timeout, fd)
            && let Some(out) = self.out.as_mut()
            && out.server.wait(Duration::from_millis(1)).is_err()
        {
            // the server went away: try again at the next tick
            self.kept = self.out.take().map(|out| out.dipper);
            self.retry_at = 0.0;
        }
    }

    fn apps(&mut self) -> Result<Vec<App>, String> {
        let Some(out) = self.out.as_mut() else { return Err(self.error.clone()) };
        let sink = out.sink.index;
        let conn = &mut out.server;
        let inputs: Vec<_> =
            conn.sink_inputs().map_err(err)?.into_iter().filter(|si| si.sink_index == sink).collect();
        let indices: Vec<u32> = inputs.iter().map(|si| si.index).collect();
        conn.watch_peaks(self.source.index, &indices).map_err(err)?;
        conn.drain().map_err(err)?;
        let mut apps: Vec<App> = inputs
            .iter()
            .map(|si| App {
                key: si.index.to_string(),
                name: pulse::prop(&si.props, Prop::ApplicationName)
                    .or_else(|| pulse::prop(&si.props, Prop::MediaName))
                    .or_else(|| pulse::prop(&si.props, Prop::ApplicationProcessBinary))
                    .unwrap_or_else(|| format!("Stream {}", si.index)),
                volume: pulse::flat(&si.cvolume),
                peak: f64::from(conn.take_peak(si.index)),
                paused: si.corked,
            })
            .collect();
        apps.sort_by(|a, b| b.peak.total_cmp(&a.peak));
        Ok(apps)
    }

    fn end_apps(&mut self) {
        if let Some(out) = self.out.as_mut() {
            let _ = out.server.watch_peaks(self.source.index, &[]);
        }
    }

    fn set_app_volume(&mut self, key: &str, value: f64) -> Result<(), String> {
        let Some(out) = self.out.as_mut() else { return Ok(()) };
        let index: u32 = key.parse().map_err(|_| format!("not a stream: {key}"))?;
        let channels = out
            .server
            .sink_inputs()
            .map_err(err)?
            .into_iter()
            .find(|si| si.index == index)
            .map(|si| si.cvolume.channels().len());
        match channels {
            Some(n) => {
                out.server.set_input_volume(index, pulse::per_channel(&vec![value; n.max(1)])).map_err(err)
            }
            None => Ok(()),
        }
    }

    fn close(&mut self, now: f64) {
        self.drop_output(now);
    }
}
/// The output behind a sink. One with several jacks (an analogue card's speakers and headphones) is a different
/// output for each: they are nothing alike to the ear.
fn device_of(info: &SinkInfo) -> Device {
    let sink = pulse::text(&info.name);
    let mut name =
        info.description.as_deref().map(pulse::text).filter(|d| !d.is_empty()).unwrap_or(sink.clone());
    let mut id = sink;
    let port = info.ports.get(info.active_port);
    if let Some(port) = port.filter(|_| info.ports.len() > 1) {
        id = format!("{id}{PORT}{}", pulse::text(&port.name));
        if let Some(jack) = port.description.as_deref().map(pulse::text).filter(|d| !d.is_empty()) {
            name = format!("{name} · {jack}");
        }
    }
    let speakers = port.is_some_and(|p| p.port_type == PortType::Speaker);
    // PipeWire records the monitor before the sink volume, like Windows loopback did
    Device { id, name, hw_volume: false, speakers }
}
