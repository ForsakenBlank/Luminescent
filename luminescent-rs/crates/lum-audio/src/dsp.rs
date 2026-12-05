//! The sums behind Hearing Guard's estimate: an A-weighting filter like a sound-level meter's, the RMS level of
//! what was played in dBFS, and the NIOSH safe-listening times (`modules/hearing.py`).
//!
//! Python weighted the audio with an 85 ms FIR applied by FFT. Here it is three biquads (IEC 61672's poles
//! through the bilinear transform for the low end, a matched second-order section for the 12.2 kHz roll-off,
//! whose plain bilinear copy would be several dB short at 16 kHz): a few multiplications a sample, no buffers,
//! and the same level within a fraction of a dB (`tests/weighting.rs` checks it against the Python filter).

use std::f64::consts::PI;

pub const CRITERION_DB: f64 = 85.0;
pub const CRITERION_HOURS: f64 = 8.0;
/// Every +3 dB halves the allowed time.
pub const EXCHANGE_DB: f64 = 3.0;
/// Estimates below this count as silence.
pub const AUDIBLE_DB: f64 = 40.0;
/// RMS levels are given relative to a full-scale sine, so "calibration" is that sine's dB.
pub const SINE_RMS_DB: f64 = 3.0103;

/// The most channels a meter weighs; a 7.1 mix format still fits.
pub const MAX_CHANNELS: usize = 8;

// the pole frequencies as Python's curve has them (IEC rounds them the same way)
const F1: f64 = 20.6;
const F2: f64 = 107.7;
const F3: f64 = 737.9;
const F4: f64 = 12_194.0;

/// IEC 61672 A-weighting in dB at `f` Hz (0 at 1 kHz), as Python's `a_weighting` gives it.
pub fn a_weighting_db(f: f64) -> f64 {
    let f2 = f * f;
    let ra =
        (F4 * F4 * f2 * f2) / ((f2 + F1 * F1) * ((f2 + F2 * F2) * (f2 + F3 * F3)).sqrt() * (f2 + F4 * F4));
    20.0 * (ra / 0.794_328_234_724_281_5).log10()
}

/// Allowed daily exposure at a steady `db`, in seconds (NIOSH).
pub fn safe_seconds(db: f64) -> f64 {
    CRITERION_HOURS * 3600.0 * 2f64.powf((CRITERION_DB - db) / EXCHANGE_DB)
}

/// The energy average of summed `10^(dB/10) * seconds`, `None` when there is nothing to average.
pub fn energy_db(energy: f64, seconds: f64) -> Option<f64> {
    (energy > 0.0 && seconds > 0.0).then(|| 10.0 * (energy / seconds).log10())
}

/// `2 h 05 m`, `4 m 09 s`, `> 48 h` (Python's `fmt_duration`).
pub fn fmt_duration(sec: f64) -> String {
    if sec >= 48.0 * 3600.0 {
        return "> 48 h".into();
    }
    if sec >= 3600.0 {
        let (h, m) = ((sec / 3600.0).floor() as i64, ((sec % 3600.0) / 60.0).floor() as i64);
        return if m > 0 { format!("{h} h {m:02} m") } else { format!("{h} h") };
    }
    if sec >= 60.0 {
        return format!("{} m {:02} s", (sec / 60.0).floor() as i64, (sec % 60.0).floor() as i64);
    }
    format!("{} s", sec.floor() as i64)
}

/// The safe-time table's short form: `8 h`, `15 m`, `1.9 m`, `28 s`.
pub fn short_duration(sec: f64) -> String {
    if sec >= 3600.0 {
        return format!("{} h", py_round(sec / 3600.0));
    }
    if sec >= 60.0 {
        return if sec >= 600.0 {
            format!("{} m", py_round(sec / 60.0))
        } else {
            format!("{:.1} m", sec / 60.0)
        };
    }
    format!("{} s", py_round(sec))
}

/// `f"{x:.0f}"`: halves go to the even neighbour, as Python's formatting does.
fn py_round(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// One second-order section, transposed direct form II.
#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Biquad {
    /// The analog `(b2 s² + b1 s + b0) / (a2 s² + a1 s + a0)` through the bilinear transform.
    fn bilinear(b: [f64; 3], a: [f64; 3], rate: f64) -> Biquad {
        let k = 2.0 * rate;
        let k2 = k * k;
        let a0 = a[2] * k2 + a[1] * k + a[0];
        Biquad {
            b0: (b[2] * k2 + b[1] * k + b[0]) / a0,
            b1: (2.0 * b[0] - 2.0 * b[2] * k2) / a0,
            b2: (b[2] * k2 - b[1] * k + b[0]) / a0,
            a1: (2.0 * a[0] - 2.0 * a[2] * k2) / a0,
            a2: (a[2] * k2 - a[1] * k + a[0]) / a0,
        }
    }

    /// A low-pass with a double real pole at `f0` whose magnitude follows the analog one right up to Nyquist
    /// (Vicanek, "Matched Second Order Digital Filters", 2016, with Q = 0.5).
    fn matched_low_pass(f0: f64, rate: f64) -> Biquad {
        let w0 = 2.0 * PI * f0 / rate;
        let q = 0.5;
        let a1 = -2.0 * (-w0).exp();
        let a2 = (-2.0 * w0).exp();
        let big_a0 = (1.0 + a1 + a2).powi(2);
        let big_a1 = (1.0 - a1 + a2).powi(2);
        let big_a2 = -4.0 * a2;
        let phi1 = (w0 / 2.0).sin().powi(2);
        let phi0 = 1.0 - phi1;
        let phi2 = 4.0 * phi0 * phi1;
        let r1 = (big_a0 * phi0 + big_a1 * phi1 + big_a2 * phi2) * q * q;
        let big_b1 = ((r1 - big_a0 * phi0) / phi1).max(0.0);
        let b0 = 0.5 * (big_a0.sqrt() + big_b1.sqrt());
        Biquad { b0, b1: big_a0.sqrt() - b0, b2: 0.0, a1, a2 }
    }

    fn gain_at(&self, f: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * f / rate;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let num =
            ((self.b0 + self.b1 * c1 + self.b2 * c2).powi(2) + (self.b1 * s1 + self.b2 * s2).powi(2)).sqrt();
        let den =
            ((1.0 + self.a1 * c1 + self.a2 * c2).powi(2) + (self.a1 * s1 + self.a2 * s2).powi(2)).sqrt();
        num / den
    }

    #[inline]
    fn step(&self, x: f64, z: &mut [f64; 2]) -> f64 {
        let y = self.b0 * x + z[0];
        z[0] = self.b1 * x - self.a1 * y + z[1];
        z[1] = self.b2 * x - self.a2 * y;
        y
    }
}

/// The A-weighting filter for one sample rate and its memory for each channel.
#[derive(Debug, Clone)]
pub struct AWeighting {
    sections: [Biquad; 3],
    gain: f64,
    channels: usize,
    state: [[[f64; 2]; 3]; MAX_CHANNELS],
}

impl AWeighting {
    pub fn new(rate: u32, channels: usize) -> AWeighting {
        let rate = f64::from(rate.max(8000));
        let (w1, w2, w3) = (2.0 * PI * F1, 2.0 * PI * F2, 2.0 * PI * F3);
        let sections = [
            Biquad::bilinear([0.0, 0.0, 1.0], [w1 * w1, 2.0 * w1, 1.0], rate),
            Biquad::bilinear([0.0, 0.0, 1.0], [w2 * w3, w2 + w3, 1.0], rate),
            Biquad::matched_low_pass(F4, rate),
        ];
        let mut filter = AWeighting {
            sections,
            gain: 1.0,
            channels: channels.clamp(1, MAX_CHANNELS),
            state: Default::default(),
        };
        // the same 0 dB point as the analog curve: 1 kHz
        let at_1k = filter.response_db(1000.0, rate);
        filter.gain = 10f64.powf((a_weighting_db(1000.0) - at_1k) / 20.0);
        filter
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The filter's own gain at `f` Hz in dB.
    pub fn response_db(&self, f: f64, rate: f64) -> f64 {
        let g: f64 = self.sections.iter().map(|s| s.gain_at(f, rate)).product();
        20.0 * (g * self.gain).log10()
    }

    #[inline]
    pub fn step(&mut self, channel: usize, x: f64) -> f64 {
        let mut y = x * self.gain;
        let state = &mut self.state[channel];
        for (section, z) in self.sections.iter().zip(state.iter_mut()) {
            y = section.step(y, z);
        }
        y
    }

    pub fn reset(&mut self) {
        self.state = Default::default();
    }
}

/// What the meter collected since it was last read.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measure {
    /// The A-weighted energy (sum of squares) of the loudest channel.
    pub energy: f64,
    pub frames: u64,
    /// The largest sample, unweighted.
    pub peak: f32,
}

/// Weighs interleaved samples as they come and adds up each channel's energy. Nothing in here allocates, so
/// the capture side can feed it straight from its buffers.
#[derive(Debug, Clone)]
pub struct Meter {
    filter: AWeighting,
    rate: u32,
    energy: [f64; MAX_CHANNELS],
    frames: u64,
    peak: f32,
    channel: usize,
}

impl Meter {
    pub fn new(rate: u32, channels: usize) -> Meter {
        Meter {
            filter: AWeighting::new(rate, channels),
            rate,
            energy: [0.0; MAX_CHANNELS],
            frames: 0,
            peak: 0.0,
            channel: 0,
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> usize {
        self.filter.channels()
    }

    /// Interleaved samples. A frame cut in half by the end of a buffer carries on with the next call.
    pub fn feed(&mut self, samples: &[f32]) {
        let channels = self.filter.channels();
        for &x in samples {
            let c = self.channel;
            let y = self.filter.step(c, f64::from(x));
            self.energy[c] += y * y;
            self.peak = self.peak.max(x.abs());
            self.channel += 1;
            if self.channel == channels {
                self.channel = 0;
                self.frames += 1;
            }
        }
    }

    /// `frames` of silence (Windows marks a captured packet as silent instead of sending zeros).
    pub fn feed_silence(&mut self, frames: u64) {
        let channels = self.filter.channels();
        // the filter rings down through the silence; a few hundred samples are plenty for that
        let ring = frames.min(u64::from(self.rate / 50));
        for _ in 0..ring {
            for c in 0..channels {
                let y = self.filter.step(c, 0.0);
                self.energy[c] += y * y;
            }
        }
        self.frames += frames;
    }

    /// What was measured since the last call; starts counting again.
    pub fn take(&mut self) -> Measure {
        let channels = self.filter.channels();
        let energy = self.energy[..channels].iter().copied().fold(0.0, f64::max);
        let m = Measure { energy, frames: self.frames, peak: self.peak };
        self.energy = [0.0; MAX_CHANNELS];
        self.frames = 0;
        self.peak = 0.0;
        m
    }
}

/// The level of a measure in dBFS, as Python's AudioMonitor works it out: the energy spread over `secs` (fewer
/// frames than wall time means the rest was silence), relative to a full-scale sine. `None` below -110 dBFS.
pub fn level_dbfs(m: &Measure, rate: u32, secs: f64) -> Option<f64> {
    let ms = m.energy / (secs * f64::from(rate));
    (ms > 1e-11).then(|| 10.0 * ms.log10() + SINE_RMS_DB)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_matches_iec_at_both_rates() {
        for rate in [44100.0, 48000.0, 96000.0] {
            let filter = AWeighting::new(rate as u32, 2);
            for f in [31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 12500.0, 16000.0] {
                let want = a_weighting_db(f);
                let got = filter.response_db(f, rate);
                assert!((got - want).abs() < 0.5, "{rate} Hz rate, {f} Hz: {got:.2} dB, IEC says {want:.2}");
            }
        }
    }

    #[test]
    fn a_full_scale_sine_at_1k_reads_0_dbfs() {
        let rate = 48000;
        let mut meter = Meter::new(rate, 1);
        let samples: Vec<f32> =
            (0..rate).map(|n| (2.0 * PI * 1000.0 * f64::from(n) / f64::from(rate)).sin() as f32).collect();
        meter.feed(&samples);
        let m = meter.take();
        let level = level_dbfs(&m, rate, 1.0).expect("a loud tone");
        assert!(level.abs() < 0.05, "{level}");
        assert_eq!(m.frames, u64::from(rate));
        assert!((m.peak - 1.0).abs() < 1e-3);
    }

    #[test]
    fn frames_split_across_buffers_keep_their_channels() {
        let mut a = Meter::new(48000, 2);
        let mut b = Meter::new(48000, 2);
        let samples: Vec<f32> = (0..2000).map(|n| if n % 2 == 0 { 0.5 } else { 0.0 }).collect();
        a.feed(&samples);
        b.feed(&samples[..777]);
        b.feed(&samples[777..]);
        assert_eq!(a.take(), b.take());
    }
}
