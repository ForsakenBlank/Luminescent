//! The volume actions against a real sound server when there is one.
#![cfg(target_os = "linux")]

use lum_audio::volume;

/// These tests play tones and move volumes, so they only run where that is wanted: a container with a null
/// sink, started as CLAUDE.md shows, and `LUM_AUDIO_LIVE=1`. Never on someone's own desktop.
fn live() -> bool {
    let on = std::env::var_os("LUM_AUDIO_LIVE").is_some_and(|v| v == "1");
    if !on {
        eprintln!("LUM_AUDIO_LIVE is not 1; skipped");
    }
    on
}

#[test]
fn the_volume_moves_and_mutes() {
    if !live() {
        return;
    }
    let Ok((before, was_muted)) = volume::get() else {
        eprintln!("no sound server here; skipped");
        return;
    };
    volume::set("set", 50.0).expect("set");
    assert!((volume::get().expect("get").0 - 50.0).abs() < 0.1);
    volume::set("up", 10.0).expect("up");
    assert!((volume::get().expect("get").0 - 60.0).abs() < 0.1);
    volume::set("up", 200.0).expect("up");
    assert!((volume::get().expect("get").0 - 150.0).abs() < 0.1, "never above 150 %");
    volume::set("down", 500.0).expect("down");
    assert!(volume::get().expect("get").0.abs() < 0.1);
    volume::set("mute", 0.0).expect("mute");
    assert!(volume::get().expect("get").1);
    volume::set("toggle_mute", 0.0).expect("toggle");
    assert!(!volume::get().expect("get").1);
    volume::set("set", before).expect("set");
    volume::set(if was_muted { "mute" } else { "unmute" }, 0.0).expect("mute");
}
