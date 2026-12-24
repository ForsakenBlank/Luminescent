//! Hearing Guard's thread against a real sound server when there is one (the cloud container starts
//! PulseAudio with a null sink): a loud app is turned down, and given its volume back when the guard stops,
//! and after a crash.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lum_audio::guard::{GuardSettings, Mode, Notice};
use lum_audio::pulse::{self, Conn};
use lum_audio::service::{Files, Hearing, Hooks};

/// These tests play tones and move volumes, so they only run where that is wanted: a container with a null
/// sink, started as CLAUDE.md shows, and `LUM_AUDIO_LIVE=1`. Never on someone's own desktop.
fn live() -> bool {
    let on = std::env::var_os("LUM_AUDIO_LIVE").is_some_and(|v| v == "1");
    if !on {
        eprintln!("LUM_AUDIO_LIVE is not 1; skipped");
    }
    on
}

/// 1 kHz at half scale for `secs`: about 99 dB(A) at the default calibration, well over the limit.
fn tone(secs: u32) -> Option<Child> {
    let rate = 48000;
    let mut data = Vec::new();
    for n in 0..rate * secs {
        let x = (0.5 * (2.0 * std::f64::consts::PI * 1000.0 * f64::from(n) / f64::from(rate)).sin()) as f32;
        data.extend_from_slice(&x.to_le_bytes());
        data.extend_from_slice(&x.to_le_bytes());
    }
    let mut player = Command::new("pacat")
        .args(["--raw", "--format=float32le", "--rate=48000", "--channels=2", "--latency-msec=20"])
        .stdin(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdin = player.stdin.take()?;
    std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    Some(player)
}

/// The player's stream on the default output: (index, volume).
fn player_stream(conn: &mut Conn, pid: u32) -> Option<(u32, f64)> {
    let pid = pid.to_string();
    conn.sink_inputs().ok()?.into_iter().find_map(|si| {
        (pulse::prop(&si.props, pulseaudio::protocol::Prop::ApplicationProcessId).as_deref() == Some(&pid))
            .then(|| (si.index, pulse::flat(&si.cvolume)))
    })
}

fn wait_for(limit: Duration, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn start(dir: &std::path::Path, mode: Mode) -> (Hearing, Arc<Mutex<Vec<Notice>>>) {
    let notices = Arc::new(Mutex::new(Vec::new()));
    let said = notices.clone();
    let files = Files { data: dir.join("hearing.json"), dips: dir.join("hearing_dips.json") };
    let settings = GuardSettings { mode, ..GuardSettings::default() };
    let hooks =
        Hooks { changed: Box::new(|| {}), notice: Box::new(move |n| said.lock().expect("notices").push(n)) };
    let hearing = Hearing::start(files, settings, lum_audio::system_monitor(), hooks).expect("the thread");
    (hearing, notices)
}

#[test]
fn a_loud_app_is_turned_down_and_given_back() {
    if !live() {
        return;
    }
    let Ok(mut conn) = Conn::connect("Luminescent test") else {
        eprintln!("no sound server here; skipped");
        return;
    };
    let sink = conn.default_sink().expect("a default output");
    conn.set_sink_volume(sink.index, pulse::all_channels(&sink.cvolume, 1.0)).expect("volume");
    let dir = tempfile::tempdir().expect("temp dir");
    let Some(mut player) = tone(8) else {
        eprintln!("pacat is missing; skipped");
        return;
    };
    let pid = player.id();
    assert!(wait_for(Duration::from_secs(3), || player_stream(&mut conn, pid).is_some()), "the tone plays");
    let (index, before) = player_stream(&mut conn, pid).expect("the stream");
    let app = lum_audio::output::Server::all_streams(&mut conn)
        .expect("streams")
        .into_iter()
        .find(|s| s.key == index.to_string())
        .expect("the stream")
        .app;

    let (mut hearing, _) = start(dir.path(), Mode::Limit);
    assert!(
        // the reading is taken before the tick acts on it: the next one shows the dip
        wait_for(Duration::from_secs(5), || hearing.snapshot().reading.is_some_and(|r| r.dip_db < -5.0)),
        "the guard dips: {:?}",
        hearing.snapshot()
    );
    let s = hearing.snapshot();
    assert!(s.dipping);
    assert_eq!(s.device.as_ref().map(|d| d.id.as_str()), Some("test_out"));
    let (_, dipped) = player_stream(&mut conn, pid).expect("the stream");
    assert!(dipped < before - 0.05, "the app was turned down: {dipped} from {before}");
    assert!(dir.path().join("hearing_dips.json").exists(), "the dip is written down while it lasts");
    hearing.stop();
    let (_, after) = player_stream(&mut conn, pid).expect("the stream");
    assert!((after - before).abs() < 0.01, "the app has its volume back: {after} against {before}");
    assert!(!dir.path().join("hearing_dips.json").exists(), "nothing is left to put back");
    assert_eq!(hearing.snapshot().display_level, None);

    // a crash with the app turned down: the next start puts it back
    conn.set_input_volume(index, pulse::per_channel(&[0.3, 0.3])).expect("volume");
    std::fs::write(
        dir.path().join("hearing_dips.json"),
        serde_json::json!({"dips": [{
            "key": "another number", "app": app, "volumes": [1.0, 1.0],
            "since": jiff::Timestamp::now().as_second(),
        }]})
        .to_string(),
    )
    .expect("dips file");
    let (mut hearing, _) = start(dir.path(), Mode::Record);
    assert!(
        wait_for(Duration::from_secs(3), || player_stream(&mut conn, pid).is_some_and(|(_, v)| v > 0.99)),
        "the volume came back after the restart: {:?}",
        player_stream(&mut conn, pid)
    );
    hearing.stop();
    assert!(!dir.path().join("hearing_dips.json").exists());
    let _ = player.kill();
    let _ = player.wait();

    // silence: the thread sleeps instead of ticking
    let ticks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = ticks.clone();
    let files = Files { data: dir.path().join("hearing.json"), dips: dir.path().join("hearing_dips.json") };
    let hooks = Hooks {
        changed: Box::new(move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }),
        notice: Box::new(|_| {}),
    };
    let mut hearing = Hearing::start(files, GuardSettings::default(), lum_audio::system_monitor(), hooks)
        .expect("the thread");
    hearing.send(lum_audio::service::Command::Watch(true));
    // the stream's end and the sink going idle take a moment to settle
    std::thread::sleep(Duration::from_secs(2));
    let settled = ticks.load(std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(3));
    let quiet = ticks.load(std::sync::atomic::Ordering::Relaxed) - settled;
    assert!(quiet <= 2, "{quiet} ticks in three seconds of silence");
    hearing.stop();
}
