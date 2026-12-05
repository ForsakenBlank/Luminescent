//! Against a real sound server when there is one (the cloud container starts PulseAudio with a null sink for
//! this): a tone played into the default output must read at its level through the monitor recording.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use lum_audio::dsp;
use lum_audio::pulse::{self, Conn};

/// These tests play tones and move volumes, so they only run where that is wanted: a container with a null
/// sink, started as CLAUDE.md shows, and `LUM_AUDIO_LIVE=1`. Never on someone's own desktop.
fn live() -> bool {
    let on = std::env::var_os("LUM_AUDIO_LIVE").is_some_and(|v| v == "1");
    if !on {
        eprintln!("LUM_AUDIO_LIVE is not 1; skipped");
    }
    on
}

fn server() -> Option<Conn> {
    match Conn::connect("Luminescent test") {
        Ok(c) => Some(c),
        Err(e) => {
            eprintln!("no sound server here ({e}); skipped");
            None
        }
    }
}

#[test]
fn a_tone_reads_at_its_level() {
    if !live() {
        return;
    }
    let Some(mut conn) = server() else { return };
    let sink = conn.default_sink().expect("a default output");
    let monitor = sink.monitor_source_name.clone().expect("a monitor");
    conn.set_sink_volume(sink.index, pulse::all_channels(&sink.cvolume, 1.0)).expect("volume");
    conn.start_capture(&monitor).expect("recording");
    // 1 kHz at half scale, both channels, from pacat: -6.02 dBFS on the meter
    let rate = 48000;
    let mut data = Vec::new();
    for n in 0..rate * 4 {
        let x = (0.5 * (2.0 * std::f64::consts::PI * 1000.0 * f64::from(n) / f64::from(rate)).sin()) as f32;
        data.extend_from_slice(&x.to_le_bytes());
        data.extend_from_slice(&x.to_le_bytes());
    }
    let mut player = match Command::new("pacat")
        .args(["--raw", "--format=float32le", "--rate=48000", "--channels=2", "--latency-msec=20"])
        .stdin(Stdio::piped())
        .spawn()
    {
        Ok(p) => p,
        Err(_) => {
            eprintln!("pacat is missing; skipped");
            return;
        }
    };
    let mut stdin = player.stdin.take().expect("stdin");
    std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    // wait for the tone to start, then a little more for both ends to settle
    let waited = Instant::now();
    while conn.meter().expect("meter").take().frames == 0 && waited.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(50));
        conn.drain().expect("drain");
    }
    std::thread::sleep(Duration::from_millis(200));
    conn.drain().expect("drain");
    conn.meter().expect("meter").take();
    let started = Instant::now();
    std::thread::sleep(Duration::from_millis(1000));
    conn.drain().expect("drain");
    let m = conn.meter().expect("meter").take();
    let secs = started.elapsed().as_secs_f64();
    let _ = player.kill();
    let level = dsp::level_dbfs(&m, 48000, (m.frames as f64 / 48000.0).max(0.1)).expect("sound");
    eprintln!("{} frames in {secs:.2} s, {level:.2} dBFS, peak {}", m.frames, m.peak);
    assert!((level + 6.02).abs() < 0.3, "{level}");
    assert!(m.frames > 30_000, "{}", m.frames);
    let inputs = conn.sink_inputs().expect("streams");
    assert!(!inputs.is_empty());
    conn.stop_capture();
}
