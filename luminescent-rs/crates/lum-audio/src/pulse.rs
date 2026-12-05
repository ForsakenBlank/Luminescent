//! A small client for the PulseAudio protocol, which PipeWire's pipewire-pulse speaks too, written over the
//! `pulseaudio` crate's message types. Python used pulsectl (libpulse) and a `parec` child process; this talks
//! to the server's socket itself, so nothing has to be installed or linked, and one thread can ask questions,
//! set volumes and read a recording on the same connection.
//!
//! Every call blocks until the server answers (two seconds at most), so callers keep it off the UI thread.

use std::ffi::{CStr, CString};
use std::io::{self, Cursor, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use pulseaudio::protocol::{
    self, ChannelMap, ChannelVolume, Command, CommandReply, Prop, Props, SampleFormat, SampleSpec, SinkInfo,
    SinkInputInfo, SubscriptionMask, Volume,
};

use crate::dsp::Meter;

const DESCRIPTOR: usize = protocol::DESCRIPTOR_SIZE;
const ANSWER_WITHIN: Duration = Duration::from_secs(2);
/// The command tags of an answer (`PA_COMMAND_REPLY`) and a refusal (`PA_COMMAND_ERROR`).
const TAG_ERROR: u32 = 0;
const TAG_REPLY: u32 = 2;
/// What the recording is asked for, as Python's parec was: 48 kHz stereo floats, the server converts.
pub const RATE: u32 = 48_000;
pub const CHANNELS: u8 = 2;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the sound server (PipeWire / PulseAudio) is not reachable")]
    Unreachable,
    #[error("the sound server stopped answering")]
    Timeout,
    #[error("the sound server refused: {0}")]
    Refused(String),
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("sound server protocol: {0}")]
    Protocol(String),
}

impl From<protocol::ProtocolError> for Error {
    fn from(e: protocol::ProtocolError) -> Error {
        match e {
            protocol::ProtocolError::Io(e) => Error::Io(e),
            protocol::ProtocolError::ServerError(code) => Error::Refused(format!("{code:?}")),
            protocol::ProtocolError::Timeout => Error::Timeout,
            other => Error::Protocol(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A recording on this connection: the default output's monitor, fed straight into a meter as it arrives.
#[derive(Debug)]
struct Capture {
    channel: u32,
    meter: Meter,
    killed: bool,
}

/// A peak-detecting recording of one app's stream (the APPS view): the server sends the loudest sample of each
/// 40 ms, and only the largest since the last read is kept.
#[derive(Debug)]
struct PeakStream {
    channel: u32,
    input: u32,
    peak: f32,
}

pub struct Conn {
    sock: UnixStream,
    version: u16,
    seq: u32,
    /// Bytes read from the socket and not handled yet are `buf[start..end]`. Sized once, so the recording's
    /// data never makes it grow; only an answer bigger than it (a long list) does.
    buf: Vec<u8>,
    start: usize,
    end: usize,
    capture: Option<Capture>,
    peaks: Vec<PeakStream>,
    /// Set when a subscription event came in; the caller takes it.
    changed: bool,
}

impl std::fmt::Debug for Conn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Conn").field("version", &self.version).finish_non_exhaustive()
    }
}

impl Conn {
    /// Connects to the user's sound server and says who we are (`stream_name` shows up in pavucontrol).
    pub fn connect(client: &str) -> Result<Conn> {
        let path = pulseaudio::socket_path_from_env().ok_or(Error::Unreachable)?;
        let sock = UnixStream::connect(path).map_err(|_| Error::Unreachable)?;
        sock.set_read_timeout(Some(ANSWER_WITHIN))?;
        sock.set_write_timeout(Some(ANSWER_WITHIN))?;
        let mut conn = Conn {
            sock,
            version: protocol::MAX_VERSION,
            seq: 0,
            buf: vec![0; 1 << 18],
            start: 0,
            end: 0,
            capture: None,
            peaks: Vec::new(),
            changed: false,
        };
        // PipeWire ignores the cookie; PulseAudio wants it when the socket is not only ours
        let cookie =
            pulseaudio::cookie_path_from_env().and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
        let auth = protocol::AuthParams {
            version: protocol::MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie,
        };
        let reply: protocol::AuthReply = conn.request(&Command::Auth(auth))?;
        conn.version = protocol::MAX_VERSION.min(reply.version);
        let mut props = Props::new();
        props.set(Prop::ApplicationName, cstring(client));
        props.set(Prop::ApplicationIconName, cstring("luminescent"));
        let _: protocol::SetClientNameReply = conn.request(&Command::SetClientName(props))?;
        Ok(conn)
    }

    fn send(&mut self, command: &Command) -> Result<u32> {
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        let mut out = Vec::with_capacity(128);
        protocol::write_command_message(&mut out, seq, command, self.version)?;
        self.sock.write_all(&out)?;
        Ok(seq)
    }

    /// Sends a command and waits for its answer, handling whatever else arrives meanwhile.
    pub fn request<T: CommandReply>(&mut self, command: &Command) -> Result<T> {
        let seq = self.send(command)?;
        let mut reply = None;
        self.pump(Some((seq, &mut |bytes: &[u8], version| {
            reply = Some(protocol::read_reply_message::<T>(&mut Cursor::new(bytes), version).map(|r| r.1));
        })))?;
        Ok(reply.ok_or(Error::Timeout)??)
    }

    /// Sends a command whose answer carries nothing (setting a volume) and waits for it.
    pub fn ack(&mut self, command: &Command) -> Result<()> {
        let seq = self.send(command)?;
        let mut answer = None;
        self.pump(Some((seq, &mut |bytes: &[u8], _version| {
            answer = Some(protocol::read_ack_message(&mut Cursor::new(bytes)).map(|_| ()));
        })))?;
        Ok(answer.ok_or(Error::Timeout)??)
    }

    /// Handles everything that has arrived without waiting: recorded audio goes into its meter, events are
    /// noted. This is the hot path while music plays, so it neither allocates nor waits.
    pub fn drain(&mut self) -> Result<()> {
        self.sock.set_nonblocking(true)?;
        let result = self.pump(None);
        self.sock.set_nonblocking(false)?;
        result
    }

    /// Reads and dispatches messages until the answer to `waiting` came (or, without one, until the socket
    /// has nothing more).
    #[allow(clippy::type_complexity)]
    fn pump(&mut self, mut waiting: Option<(u32, &mut dyn FnMut(&[u8], u16))>) -> Result<()> {
        let deadline = Instant::now() + ANSWER_WITHIN;
        loop {
            while let Some((channel, len)) = self.next_message() {
                let at = self.start;
                let message = at..at + DESCRIPTOR + len;
                self.start = message.end;
                if channel != u32::MAX {
                    self.on_data(channel, at + DESCRIPTOR, len);
                    continue;
                }
                let payload = &self.buf[at + DESCRIPTOR..message.end];
                let (tag, seq) = (tag_u32(payload, 0), tag_u32(payload, 5));
                if matches!(tag, Some(TAG_REPLY | TAG_ERROR)) {
                    if let Some((want, answer)) = waiting.as_mut()
                        && seq == Some(*want)
                    {
                        answer(&self.buf[message], self.version);
                        return Ok(());
                    }
                    continue;
                }
                self.on_event(at + DESCRIPTOR, len);
            }
            self.make_room();
            let read = self.sock.read(&mut self.buf[self.end..]);
            match read {
                Ok(0) => return Err(Error::Unreachable),
                Ok(n) => self.end += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && waiting.is_none() => return Ok(()),
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                    return Err(Error::Timeout);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
            if waiting.is_some() && Instant::now() > deadline {
                return Err(Error::Timeout);
            }
        }
    }

    /// The channel and payload length of the next whole message in the buffer.
    fn next_message(&self) -> Option<(u32, usize)> {
        let rest = &self.buf[self.start..self.end];
        if rest.len() < DESCRIPTOR {
            return None;
        }
        let len = u32::from_be_bytes(rest[0..4].try_into().ok()?) as usize;
        let channel = u32::from_be_bytes(rest[4..8].try_into().ok()?);
        (rest.len() >= DESCRIPTOR + len).then_some((channel, len))
    }

    /// Moves what is left to the front, and grows the buffer when one message needs more than it holds.
    fn make_room(&mut self) {
        if self.start > 0 {
            self.buf.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        let need = match self.next_header_len() {
            Some(len) => DESCRIPTOR + len,
            None => DESCRIPTOR,
        };
        if need > self.buf.len() || self.end == self.buf.len() {
            self.buf.resize((need + (1 << 16)).max(self.buf.len()), 0);
        }
    }

    fn next_header_len(&self) -> Option<usize> {
        let rest = self.buf.get(self.start..self.end)?;
        Some(u32::from_be_bytes(rest.get(0..4)?.try_into().ok()?) as usize)
    }

    fn on_data(&mut self, channel: u32, at: usize, len: usize) {
        let data = &self.buf[at..at + len];
        if let Some(capture) = self.capture.as_mut().filter(|c| c.channel == channel) {
            let mut samples = [0f32; 256];
            for block in data.chunks(samples.len() * 4) {
                let n = block.len() / 4;
                for (s, b) in samples.iter_mut().zip(block.chunks_exact(4)) {
                    *s = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                }
                capture.meter.feed(&samples[..n]);
            }
        } else if let Some(peak) = self.peaks.iter_mut().find(|p| p.channel == channel) {
            for b in data.chunks_exact(4) {
                peak.peak = peak.peak.max(f32::from_le_bytes([b[0], b[1], b[2], b[3]]).abs());
            }
        }
    }

    fn on_event(&mut self, at: usize, len: usize) {
        let mut payload = &self.buf[at..at + len];
        match Command::read_tag_prefixed(&mut payload, self.version) {
            Ok((_, Command::SubscribeEvent(_))) => self.changed = true,
            Ok((_, Command::RecordStreamKilled(channel))) => {
                if let Some(c) = self.capture.as_mut().filter(|c| c.channel == channel) {
                    c.killed = true;
                }
                self.peaks.retain(|p| p.channel != channel);
            }
            _ => {}
        }
    }

    /// Asks to be told about changes to outputs, app streams and the server (the default output).
    pub fn subscribe(&mut self) -> Result<()> {
        self.ack(&Command::Subscribe(
            SubscriptionMask::SINK | SubscriptionMask::SINK_INPUT | SubscriptionMask::SERVER,
        ))
    }

    /// Whether a subscription event came since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Waits up to `timeout` for anything from the server; true when something came.
    pub fn wait(&mut self, timeout: Duration) -> Result<bool> {
        self.sock.set_read_timeout(Some(timeout.max(Duration::from_millis(1))))?;
        self.make_room();
        let read = self.sock.read(&mut self.buf[self.end..]);
        self.sock.set_read_timeout(Some(ANSWER_WITHIN))?;
        match read {
            Ok(0) => Err(Error::Unreachable),
            Ok(n) => {
                self.end += n;
                self.drain()?;
                Ok(true)
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn server_info(&mut self) -> Result<protocol::ServerInfo> {
        self.request(&Command::GetServerInfo)
    }

    pub fn sink(&mut self, name: &CStr) -> Result<SinkInfo> {
        self.request(&Command::GetSinkInfo(protocol::GetSinkInfo {
            index: None,
            name: Some(name.to_owned()),
        }))
    }

    pub fn sink_at(&mut self, index: u32) -> Result<SinkInfo> {
        self.request(&Command::GetSinkInfo(protocol::GetSinkInfo { index: Some(index), name: None }))
    }

    pub fn default_sink(&mut self) -> Result<SinkInfo> {
        self.sink(protocol::DEFAULT_SINK)
    }

    pub fn sink_inputs(&mut self) -> Result<Vec<SinkInputInfo>> {
        self.request(&Command::GetSinkInputInfoList)
    }

    pub fn set_sink_volume(&mut self, index: u32, volume: ChannelVolume) -> Result<()> {
        self.ack(&Command::SetSinkVolume(protocol::SetDeviceVolumeParams {
            device_index: Some(index),
            device_name: None,
            volume,
        }))
    }

    pub fn set_sink_mute(&mut self, index: u32, mute: bool) -> Result<()> {
        self.ack(&Command::SetSinkMute(protocol::SetDeviceMuteParams {
            device_index: Some(index),
            device_name: None,
            mute,
        }))
    }

    pub fn set_input_volume(&mut self, index: u32, volume: ChannelVolume) -> Result<()> {
        self.ack(&Command::SetSinkInputVolume(protocol::SetStreamVolumeParams { index, volume }))
    }

    /// Starts recording `source` (an output's monitor) into a meter.
    pub fn start_capture(&mut self, source: &CStr) -> Result<()> {
        self.stop_capture();
        let mut props = Props::new();
        props.set(Prop::MediaName, cstring("Hearing Guard meter"));
        let params = protocol::RecordStreamParams {
            sample_spec: SampleSpec {
                format: SampleFormat::Float32Le,
                channels: CHANNELS,
                sample_rate: RATE,
            },
            channel_map: ChannelMap::stereo(),
            source_name: Some(source.to_owned()),
            // 50 ms fragments, as parec's --latency-msec=50
            buffer_attr: protocol::stream::BufferAttr {
                fragment_size: RATE / 20 * u32::from(CHANNELS) * 4,
                ..Default::default()
            },
            flags: protocol::stream::StreamFlags { adjust_latency: true, ..Default::default() },
            props,
            ..Default::default()
        };
        let reply: protocol::CreateRecordStreamReply = self.request(&Command::CreateRecordStream(params))?;
        let rate = reply.sample_spec.sample_rate;
        if reply.sample_spec.format != SampleFormat::Float32Le || reply.sample_spec.channels != CHANNELS {
            let _ = self.ack(&Command::DeleteRecordStream(reply.channel));
            return Err(Error::Protocol(format!("the server records {:?}", reply.sample_spec)));
        }
        self.capture = Some(Capture {
            channel: reply.channel,
            meter: Meter::new(rate, usize::from(CHANNELS)),
            killed: false,
        });
        Ok(())
    }

    pub fn stop_capture(&mut self) {
        if let Some(c) = self.capture.take()
            && !c.killed
        {
            let _ = self.ack(&Command::DeleteRecordStream(c.channel));
        }
    }

    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// The capture's meter, `None` when there is no recording or the server ended it.
    pub fn meter(&mut self) -> Option<&mut Meter> {
        self.capture.as_mut().filter(|c| !c.killed).map(|c| &mut c.meter)
    }

    /// Whether the server ended the recording (the output went away).
    pub fn capture_killed(&self) -> bool {
        self.capture.as_ref().is_some_and(|c| c.killed)
    }

    /// Follows the loudness of the app streams `inputs` on `monitor` (the output's monitor source), starting
    /// and ending peak recordings as streams come and go.
    pub fn watch_peaks(&mut self, monitor: u32, inputs: &[u32]) -> Result<()> {
        let gone: Vec<u32> =
            self.peaks.iter().filter(|p| !inputs.contains(&p.input)).map(|p| p.channel).collect();
        for channel in gone {
            self.peaks.retain(|p| p.channel != channel);
            let _ = self.ack(&Command::DeleteRecordStream(channel));
        }
        for &input in inputs {
            if self.peaks.iter().any(|p| p.input == input) {
                continue;
            }
            let mut props = Props::new();
            props.set(Prop::MediaName, cstring("Hearing Guard app level"));
            let params = protocol::RecordStreamParams {
                sample_spec: SampleSpec { format: SampleFormat::Float32Le, channels: 1, sample_rate: 25 },
                channel_map: ChannelMap::mono(),
                source_index: Some(monitor),
                buffer_attr: protocol::stream::BufferAttr { fragment_size: 4, ..Default::default() },
                flags: protocol::stream::StreamFlags {
                    peak_detect: true,
                    adjust_latency: true,
                    ..Default::default()
                },
                direct_on_input_index: Some(input),
                props,
                ..Default::default()
            };
            // a stream that ended between the list and now is refused; it drops off the next list anyway
            if let Ok(reply) =
                self.request::<protocol::CreateRecordStreamReply>(&Command::CreateRecordStream(params))
            {
                self.peaks.push(PeakStream { channel: reply.channel, input, peak: 0.0 });
            }
        }
        Ok(())
    }

    /// The loudest sample of app stream `input` since the last call.
    pub fn take_peak(&mut self, input: u32) -> f32 {
        self.peaks.iter_mut().find(|p| p.input == input).map_or(0.0, |p| std::mem::take(&mut p.peak))
    }
}

impl std::os::fd::AsRawFd for Conn {
    fn as_raw_fd(&self) -> std::os::fd::RawFd {
        self.sock.as_raw_fd()
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        let _ = self.sock.shutdown(std::net::Shutdown::Both);
    }
}

fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).expect("no NUL bytes left")
}

/// The u32 of a tagstruct field at `at` (a tag byte `L`, then four bytes big-endian).
fn tag_u32(payload: &[u8], at: usize) -> Option<u32> {
    let field = payload.get(at..at + 5)?;
    (field[0] == b'L').then(|| u32::from_be_bytes([field[1], field[2], field[3], field[4]]))
}

/// A PulseAudio volume as the linear factor pulsectl reported (1.0 = 100 %, the cubic scale).
pub fn linear(v: Volume) -> f64 {
    f64::from(v.as_u32()) / f64::from(Volume::NORM.as_u32())
}

/// pulsectl's `value_flat`: the average of the channels.
pub fn flat(v: &ChannelVolume) -> f64 {
    let ch = v.channels();
    if ch.is_empty() { 0.0 } else { ch.iter().map(|c| linear(*c)).sum::<f64>() / ch.len() as f64 }
}

/// Every channel at `value` (1.0 = 100 %), as pulsectl's `volume_set_all_chans`.
pub fn all_channels(like: &ChannelVolume, value: f64) -> ChannelVolume {
    let mut out = ChannelVolume::empty();
    for _ in 0..like.channels().len().max(1) {
        out.push(to_volume(value));
    }
    out
}

/// Each channel at its own value.
pub fn per_channel(values: &[f64]) -> ChannelVolume {
    let mut out = ChannelVolume::empty();
    for v in values {
        out.push(to_volume(*v));
    }
    out
}

pub fn values(v: &ChannelVolume) -> Vec<f64> {
    v.channels().iter().map(|c| linear(*c)).collect()
}

fn to_volume(value: f64) -> Volume {
    Volume::from_u32_clamped((value.max(0.0) * f64::from(Volume::NORM.as_u32())).round() as u32)
}

/// A property of a stream as text (`application.name`).
pub fn prop(props: &Props, which: Prop) -> Option<String> {
    let bytes = props.get(which)?;
    let text = bytes.strip_suffix(&[0]).unwrap_or(bytes);
    let s = String::from_utf8_lossy(text).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

pub fn text(s: &CStr) -> String {
    s.to_string_lossy().into_owned()
}
