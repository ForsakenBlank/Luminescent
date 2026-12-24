//! Hearing Guard on Windows: the default output through Core Audio (Python's hearing_win.py).
//!
//! * the level comes from a shared-mode WASAPI loopback capture ("what you hear"), A-weighted like a
//!   sound-level meter; while it starts up (or an exclusive-mode app bypasses it) the endpoint's peak meter
//!   stands in, corrected by the peak-to-RMS gap it has learnt
//! * dips are made on the app sessions (`ISimpleAudioVolume`), not the master volume: the volume flyout stays
//!   put, and an app is never turned above the volume you gave it
//! * the APPS view reads every session's own peak meter, which costs nothing (no extra capture)
//!
//! Every COM object here is made and used on Hearing Guard's own thread, in its multithreaded apartment.

use std::time::Duration;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AudioSessionStateExpired, IAudioCaptureClient, IAudioClient, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{Interface, PWSTR};

use crate::dsp::{self, MAX_CHANNELS, Meter};
use crate::output::{
    Device, Dipper, Output, Reading, SavedDip, Source, StreamVolume, session_app, still_dipped,
};
use crate::service::{App, Monitor};
use crate::wake::Wake;

/// How often to ask Windows which device is the default (about 1 ms).
const DEVICE_CHECK_S: f64 = 2.0;
/// Stop capturing after this long without sound.
const LOOPBACK_IDLE_S: f64 = 10.0;
/// -100 dBFS
const PLAYING_PEAK: f64 = 1e-5;
/// Audio being read now was played this long ago (at that moment's dip).
const DIP_LATENCY_S: f64 = 0.05;
/// The peak-to-RMS gap of typical music, until the loopback has measured it.
const DEFAULT_CREST_DB: f64 = 12.0;
/// 2 s of buffer, so a busy moment loses nothing.
const BUFFER_HNS: i64 = 20_000_000;
/// While nothing plays, look at the peak meter this often (Windows has no cheap "something started" signal
/// short of a COM callback, and one look a second costs next to nothing).
const QUIET_CHECK_S: f64 = 1.0;
const ENDPOINT_HARDWARE_SUPPORT_VOLUME: u32 = 1;
const WAVE_FORMAT_PCM: u32 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u32 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

fn describe(e: &windows::core::Error) -> String {
    match e.code().0 as u32 {
        0x8889_0004 => "the output device was removed or reconfigured".into(),
        0x8889_0010 => "the Windows Audio service is not running".into(),
        0x8007_0490 => "no audio output device".into(),
        _ => e.message().trim().to_owned(),
    }
}

fn text(p: PWSTR) -> String {
    // SAFETY: a string Core Audio handed over for us to free with CoTaskMemFree.
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// The sample type of the mix format.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Samples {
    F32,
    I16,
    I32,
}

/// The loopback capture of one output device.
struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    samples: Samples,
    channels: usize,
    meter: Meter,
}

impl Loopback {
    fn open(device: &IMMDevice) -> Result<Loopback, String> {
        // SAFETY: COM calls on a live device; the mix format is read by value and freed before returning.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(|e| describe(&e))?;
            let fmt = client.GetMixFormat().map_err(|e| describe(&e))?;
            let wf: WAVEFORMATEX = std::ptr::read_unaligned(fmt);
            let mut tag = u32::from(wf.wFormatTag);
            if wf.wFormatTag == WAVE_FORMAT_EXTENSIBLE && wf.cbSize >= 22 {
                let ext: WAVEFORMATEXTENSIBLE = std::ptr::read_unaligned(fmt.cast());
                tag = { ext.SubFormat }.data1;
            }
            let (rate, channels, bits) = (wf.nSamplesPerSec, usize::from(wf.nChannels), wf.wBitsPerSample);
            let samples = match (tag, bits) {
                (WAVE_FORMAT_IEEE_FLOAT, 32) => Some(Samples::F32),
                (WAVE_FORMAT_PCM, 16) => Some(Samples::I16),
                (WAVE_FORMAT_PCM, 32) => Some(Samples::I32),
                _ => None,
            };
            let result = match samples {
                None => Err(format!("unsupported mix format (tag {tag:#x}, {bits} bit)")),
                Some(_) if channels == 0 || channels > MAX_CHANNELS => {
                    Err(format!("unsupported mix format ({channels} channels)"))
                }
                Some(_) => client
                    .Initialize(
                        AUDCLNT_SHAREMODE_SHARED,
                        AUDCLNT_STREAMFLAGS_LOOPBACK,
                        BUFFER_HNS,
                        0,
                        fmt,
                        None,
                    )
                    .map_err(|e| describe(&e)),
            };
            CoTaskMemFree(Some(fmt as _));
            result?;
            let capture: IAudioCaptureClient = client.GetService().map_err(|e| describe(&e))?;
            client.Start().map_err(|e| describe(&e))?;
            Ok(Loopback {
                client,
                capture,
                samples: samples.expect("checked above"),
                channels,
                meter: Meter::new(rate, channels),
            })
        }
    }

    /// Feeds everything captured since the last call into the meter. The hot loop: no allocation, no lock.
    fn read(&mut self) -> windows::core::Result<()> {
        // SAFETY: each packet's buffer is valid for `n` frames of `channels` samples of the mix format until
        // ReleaseBuffer, and it is only read before that.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                self.capture.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                let count = n as usize * self.channels;
                if n > 0 {
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        self.meter.feed_silence(u64::from(n));
                    } else {
                        match self.samples {
                            Samples::F32 => {
                                self.meter.feed(std::slice::from_raw_parts(data.cast::<f32>(), count))
                            }
                            Samples::I16 => {
                                let raw = std::slice::from_raw_parts(data.cast::<i16>(), count);
                                feed_scaled(&mut self.meter, raw, 1.0 / 32768.0);
                            }
                            Samples::I32 => {
                                let raw = std::slice::from_raw_parts(data.cast::<i32>(), count);
                                feed_scaled(&mut self.meter, raw, 1.0 / 2_147_483_648.0);
                            }
                        }
                    }
                }
                self.capture.ReleaseBuffer(n)?;
            }
        }
        Ok(())
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        // SAFETY: stopping a client we started.
        let _ = unsafe { self.client.Stop() };
    }
}

/// Integer samples to floats through a buffer on the stack, so nothing is allocated.
fn feed_scaled<T: Copy + Into<f64>>(meter: &mut Meter, raw: &[T], scale: f64) {
    let mut buf = [0f32; 256];
    for chunk in raw.chunks(buf.len()) {
        for (b, s) in buf.iter_mut().zip(chunk) {
            *b = ((*s).into() * scale) as f32;
        }
        meter.feed(&buf[..chunk.len()]);
    }
}

/// One app session on the output.
struct Session {
    key: String,
    pid: u32,
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
}

/// The default output device: master volume, peak meter, the app sessions and, while audio plays, a loopback
/// capture.
pub struct Endpoint {
    device: IMMDevice,
    info: Device,
    volume: IAudioEndpointVolume,
    meter: IAudioMeterInformation,
    sessions: IAudioSessionManager2,
    min_db: f64,
    max_db: f64,
    master_db: f64,
    scalar: f64,
    muted: bool,
    dipper: Dipper,
    loopback: Option<Loopback>,
}

impl Endpoint {
    fn open(device: IMMDevice, id: String) -> windows::core::Result<Endpoint> {
        // SAFETY: COM calls on a live device; out-pointers are locals.
        unsafe {
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            let meter: IAudioMeterInformation = device.Activate(CLSCTX_ALL, None)?;
            let sessions: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let (mut lo, mut hi, mut step) = (0f32, 0f32, 0f32);
            volume.GetVolumeRange(&mut lo, &mut hi, &mut step)?;
            // hardware volume is applied after anything software can tap, so the signal is certainly before it
            let hw_volume = volume.QueryHardwareSupport()? & ENDPOINT_HARDWARE_SUPPORT_VOLUME != 0;
            let name = device
                .OpenPropertyStore(STGM_READ)
                .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
                .map(|v| v.to_string())
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Default output".into());
            let mut ep = Endpoint {
                device,
                info: Device { id, name, hw_volume, speakers: false },
                volume,
                meter,
                sessions,
                min_db: f64::from(lo),
                max_db: f64::from(hi),
                master_db: 0.0,
                scalar: 0.0,
                muted: false,
                dipper: Dipper::linear(),
                loopback: None,
            };
            ep.read_volume()?;
            Ok(ep)
        }
    }

    fn read_volume(&mut self) -> windows::core::Result<()> {
        // SAFETY: reading a live volume control.
        unsafe {
            self.master_db = f64::from(self.volume.GetMasterVolumeLevel()?);
            self.scalar = f64::from(self.volume.GetMasterVolumeLevelScalar()?);
            self.muted = self.volume.GetMute()?.as_bool();
        }
        Ok(())
    }

    fn peak(&self) -> windows::core::Result<f64> {
        // SAFETY: reading a live meter.
        unsafe { self.meter.GetPeakValue().map(f64::from) }
    }

    /// The app sessions on this output that are still around.
    fn sessions(&self) -> windows::core::Result<Vec<Session>> {
        let mut out = Vec::new();
        // SAFETY: COM calls on the session manager and the sessions it lists.
        unsafe {
            let list = self.sessions.GetSessionEnumerator()?;
            for i in 0..list.GetCount()? {
                let Ok(control) = list.GetSession(i).and_then(|c| c.cast::<IAudioSessionControl2>()) else {
                    continue;
                };
                if control.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                    continue;
                }
                let Ok(volume) = control.cast::<ISimpleAudioVolume>() else { continue };
                let pid = control.GetProcessId().unwrap_or(0);
                let key =
                    control.GetSessionInstanceIdentifier().map(text).unwrap_or_else(|_| format!("pid{pid}"));
                out.push(Session { key, pid, control, volume });
            }
        }
        Ok(out)
    }

    fn apply_dip(&mut self, dip: f64, now: f64) -> Result<(), String> {
        let sessions = self.sessions().map_err(|e| describe(&e))?;
        let current: Vec<StreamVolume> = sessions
            .iter()
            .filter_map(|s| {
                // SAFETY: reading a live session's volume.
                let v = unsafe { s.volume.GetMasterVolume() }.ok()?;
                Some(StreamVolume { key: s.key.clone(), values: vec![f64::from(v)], app: String::new() })
            })
            .collect();
        for change in self.dipper.apply(dip, now, &current) {
            if let Some(s) = sessions.iter().find(|s| s.key == change.key) {
                let v = change.values.first().copied().unwrap_or(1.0).clamp(0.0, 1.0);
                // SAFETY: setting a live session's volume; no event context.
                unsafe { s.volume.SetMasterVolume(v as f32, std::ptr::null()) }.map_err(|e| describe(&e))?;
            }
        }
        Ok(())
    }
}

impl Output for Endpoint {
    fn device(&self) -> Option<&Device> {
        Some(&self.info)
    }

    fn master_db(&self) -> f64 {
        self.master_db
    }

    fn dip_db(&self) -> f64 {
        self.dipper.dip_db
    }

    fn volume_linear(&self) -> f64 {
        self.scalar
    }

    fn set_volume_db(&mut self, db: f64, dip: bool, now: f64) -> Result<f64, String> {
        let db = db.clamp(self.min_db, self.max_db.max(self.min_db));
        if dip {
            let new = (db - self.master_db).clamp(-60.0, 0.0);
            if (new - self.dipper.dip_db).abs() > 0.01 {
                self.apply_dip(new, now)?;
                self.dipper.record(new, now);
            }
            return Ok(self.volume_db());
        }
        // SAFETY: setting a live volume control; no event context.
        unsafe { self.volume.SetMasterVolumeLevel(db as f32, std::ptr::null()) }.map_err(|e| describe(&e))?;
        self.read_volume().map_err(|e| describe(&e))?;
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
        let level = (pct / 100.0).clamp(0.0, 1.0) as f32;
        // SAFETY: setting a live volume control; no event context.
        unsafe { self.volume.SetMasterVolumeLevelScalar(level, std::ptr::null()) }
            .map_err(|e| describe(&e))?;
        self.read_volume().map_err(|e| describe(&e))
    }

    fn refresh(&mut self, now: f64) -> Result<(), String> {
        self.read_volume().map_err(|e| describe(&e))?;
        if self.dipper.dip_db < 0.0 {
            // apps that started since the last tick get the dip too
            self.apply_dip(self.dipper.dip_db, now)?;
        }
        Ok(())
    }

    fn dipped_streams(&self) -> Vec<SavedDip> {
        self.dipper.bases().into_iter().map(|dip| SavedDip { app: session_app(&dip.key), ..dip }).collect()
    }

    fn restore_streams(&mut self, saved: &[SavedDip]) -> Result<Vec<bool>, String> {
        let mut there = vec![false; saved.len()];
        for s in self.sessions().map_err(|e| describe(&e))? {
            let stream = StreamVolume { app: session_app(&s.key), key: s.key, values: Vec::new() };
            let Some(at) = saved.iter().position(|dip| dip.is_for(&stream)) else { continue };
            for (there, dip) in there.iter_mut().zip(saved) {
                *there |= dip.is_for(&stream);
            }
            // one this run has turned down already took the volume it found for the app's own
            if self.dipper.holds(&stream.key) {
                continue;
            }
            let base = &saved[at].base;
            // SAFETY: reading and setting a live session's volume; no event context.
            unsafe {
                let v = f64::from(s.volume.GetMasterVolume().map_err(|e| describe(&e))?);
                if still_dipped(&[v], base) {
                    let to = base.first().copied().unwrap_or(1.0).clamp(0.0, 1.0) as f32;
                    s.volume.SetMasterVolume(to, std::ptr::null()).map_err(|e| describe(&e))?;
                }
            }
        }
        Ok(there)
    }
}

pub struct WasapiMonitor {
    com: bool,
    devices: Option<IMMDeviceEnumerator>,
    endpoint: Option<Endpoint>,
    error: String,
    loopback_error: String,
    crest_db: f64,
    check_at: f64,
    retry_at: f64,
    backoff: f64,
    loopback_retry_at: f64,
    last_sound: f64,
    last_poll: f64,
    playing: bool,
}

// SAFETY: the monitor is made empty on the UI thread and moved to Hearing Guard's thread before any COM object
// in it exists; from then on every object is made and used on that thread only.
unsafe impl Send for WasapiMonitor {}

impl Default for WasapiMonitor {
    fn default() -> WasapiMonitor {
        WasapiMonitor::new()
    }
}

impl WasapiMonitor {
    pub fn new() -> WasapiMonitor {
        WasapiMonitor {
            com: false,
            devices: None,
            endpoint: None,
            error: String::new(),
            loopback_error: String::new(),
            crest_db: DEFAULT_CREST_DB,
            check_at: 0.0,
            retry_at: 0.0,
            backoff: 1.0,
            loopback_retry_at: 0.0,
            last_sound: 0.0,
            last_poll: 0.0,
            playing: false,
        }
    }

    fn ensure_device(&mut self, now: f64) -> bool {
        if self.endpoint.is_some() && now < self.check_at {
            return true;
        }
        if self.endpoint.is_none() && now < self.retry_at {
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
                self.fail(describe(&e), now);
                false
            }
        }
    }

    fn find_device(&mut self) -> windows::core::Result<()> {
        // SAFETY: COM is started for this thread once (a second call only says it already is) before any
        // object; the rest are plain COM calls.
        unsafe {
            if !self.com {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                self.com = true;
            }
            if self.devices.is_none() {
                self.devices = Some(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?);
            }
            let devices = self.devices.as_ref().expect("made above");
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let id = text(device.GetId()?);
            if self.endpoint.as_ref().is_none_or(|ep| ep.info.id != id) {
                self.close_endpoint(0.0);
                let ep = Endpoint::open(device, id)?;
                tracing::info!(
                    "output device: {}{}",
                    ep.info.name,
                    if ep.info.hw_volume { " (hardware volume)" } else { "" }
                );
                self.endpoint = Some(ep);
                self.loopback_retry_at = 0.0;
            }
        }
        Ok(())
    }

    fn close_endpoint(&mut self, now: f64) {
        if let Some(mut ep) = self.endpoint.take() {
            // never leave the apps turned down
            if let Err(e) = ep.reset_dip(now) {
                tracing::warn!("could not restore the app volumes: {e}");
            }
        }
    }

    fn fail(&mut self, msg: String, now: f64) {
        // log each new problem once, not five times a second
        if msg != self.error {
            tracing::warn!("audio unavailable: {msg}");
        }
        self.error = msg;
        self.close_endpoint(now);
        // the audio service may have restarted
        self.devices = None;
        self.retry_at = now + self.backoff;
        self.backoff = (self.backoff * 2.0).min(10.0);
    }

    fn measure(&mut self, now: f64, dt: f64, peak: f64, muted: bool) -> (Option<f64>, f64, Source) {
        let ep = self.endpoint.as_mut().expect("measure runs with an output");
        let playing = peak > PLAYING_PEAK && !muted;
        if playing {
            self.last_sound = now;
        }
        if ep.loopback.is_none() && playing && now >= self.loopback_retry_at {
            match Loopback::open(&ep.device) {
                Ok(lb) => {
                    ep.loopback = Some(lb);
                    self.loopback_error.clear();
                }
                Err(msg) => {
                    if msg != self.loopback_error {
                        tracing::warn!("loopback capture unavailable ({msg}); using the peak meter");
                    }
                    self.loopback_error = msg;
                    self.loopback_retry_at = now + 60.0;
                }
            }
        }
        let mut result = (None, dt, Source::Silence);
        if let Some(lb) = ep.loopback.as_mut() {
            if let Err(e) = lb.read() {
                tracing::warn!("loopback capture stopped: {}", describe(&e));
                ep.loopback = None;
                self.loopback_retry_at = now + 5.0;
            } else {
                let rate = lb.meter.rate();
                let m = lb.meter.take();
                if m.frames > 0 {
                    // fewer frames than wall time: the rest was silence
                    let secs = dt.max(m.frames as f64 / f64::from(rate));
                    result.1 = secs;
                    if let Some(level) = dsp::level_dbfs(&m, rate, secs)
                        && !muted
                    {
                        // the capture already has our dip in it; the guard wants the level before it
                        let level = level - ep.dipper.dip_at(now - DIP_LATENCY_S);
                        result.0 = Some(level);
                        result.2 = Source::Loopback;
                        self.last_sound = now;
                        if playing && level > -60.0 {
                            // learn the peak-to-RMS gap for the fallback
                            self.crest_db += 0.02 * (20.0 * peak.log10() - level - self.crest_db);
                        }
                    }
                }
                if now - self.last_sound > LOOPBACK_IDLE_S {
                    ep.loopback = None;
                }
            }
        }
        if result.0.is_none() && playing {
            // loopback starting up, unavailable, or bypassed by an exclusive-mode app
            result.0 = Some(20.0 * peak.log10() - self.crest_db - ep.dipper.dip_db);
            result.2 = Source::Peak;
        }
        result
    }
}

impl Monitor for WasapiMonitor {
    fn poll(&mut self, now: f64, dt: f64) -> Option<Reading> {
        self.last_poll = now;
        if !self.ensure_device(now) {
            self.playing = false;
            return None;
        }
        let read = (|| {
            let ep = self.endpoint.as_mut().expect("ensure_device found an output");
            ep.refresh(now)?;
            let peak = ep.peak().map_err(|e| describe(&e))?;
            let (volume_db, volume_pct, muted, dip_db) =
                (ep.volume_db(), ep.volume_linear() * 100.0, ep.muted, ep.dip_db());
            self.playing = peak > PLAYING_PEAK && !muted;
            let (level, secs, source) = self.measure(now, dt, peak, muted);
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
        self.endpoint.as_mut().map(|e| e as &mut dyn Output)
    }

    fn error(&self) -> &str {
        &self.error
    }

    fn busy(&self) -> bool {
        self.playing || self.endpoint.as_ref().is_some_and(|e| e.loopback.is_some())
    }

    fn retry_at(&self) -> Option<f64> {
        Some(if self.endpoint.is_none() { self.retry_at } else { self.last_poll + QUIET_CHECK_S })
    }

    fn wait(&mut self, timeout: Option<Duration>, wake: &Wake) {
        wake.sleep(timeout);
    }

    fn apps(&mut self) -> Result<Vec<App>, String> {
        let Some(ep) = self.endpoint.as_ref() else { return Err(self.error.clone()) };
        let mut out: Vec<App> = Vec::new();
        for s in ep.sessions().map_err(|e| describe(&e))? {
            // SAFETY: reading a live session's meter and volume.
            let (peak, volume) = unsafe {
                let Ok(meter) = s.control.cast::<IAudioMeterInformation>() else { continue };
                let (Ok(p), Ok(v)) = (meter.GetPeakValue(), s.volume.GetMasterVolume()) else { continue };
                (f64::from(p), f64::from(v))
            };
            let key = s.pid.to_string();
            match out.iter_mut().find(|a| a.key == key) {
                // an app with several sessions: the loudest
                Some(a) if peak > a.peak => {
                    a.peak = peak;
                    a.volume = volume;
                }
                Some(_) => {}
                None => out.push(App { key, name: session_name(&s), volume, peak, paused: false }),
            }
        }
        out.sort_by(|a, b| b.peak.total_cmp(&a.peak));
        Ok(out)
    }

    fn set_app_volume(&mut self, key: &str, value: f64) -> Result<(), String> {
        let Some(ep) = self.endpoint.as_ref() else { return Ok(()) };
        let pid: u32 = key.parse().map_err(|_| format!("not a process: {key}"))?;
        for s in ep.sessions().map_err(|e| describe(&e))?.into_iter().filter(|s| s.pid == pid) {
            // SAFETY: setting a live session's volume; no event context.
            unsafe { s.volume.SetMasterVolume(value.clamp(0.0, 1.0) as f32, std::ptr::null()) }
                .map_err(|e| describe(&e))?;
        }
        Ok(())
    }

    fn close(&mut self, now: f64) {
        self.close_endpoint(now);
        self.devices = None;
    }
}

fn session_name(s: &Session) -> String {
    if s.pid != 0
        && let Some(name) = process_name(s.pid)
    {
        return name;
    }
    // SAFETY: reading a live session's display name.
    if let Ok(name) = unsafe { s.control.GetDisplayName() }.map(text)
        && !name.is_empty()
        && !name.starts_with('@')
    {
        return name;
    }
    if s.pid == 0 { "System sounds".into() } else { format!("Process {}", s.pid) }
}

/// The program's file name without `.exe`.
fn process_name(pid: u32) -> Option<String> {
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    // SAFETY: the handle is closed below; the buffer outlives the call and its length is passed.
    let path = unsafe {
        let handle: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(handle);
        ok.ok()?;
        String::from_utf16_lossy(&buf[..len as usize])
    };
    let file = path.rsplit(['\\', '/']).next()?.to_owned();
    Some(match file.len().checked_sub(4) {
        Some(cut) if file[cut..].eq_ignore_ascii_case(".exe") => file[..cut].to_owned(),
        _ => file,
    })
}
