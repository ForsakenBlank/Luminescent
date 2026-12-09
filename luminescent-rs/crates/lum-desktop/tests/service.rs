//! The desktop thread: what a theme's wallpaper does, with stand-in programs.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc;
use std::time::Duration;

use lum_desktop::{Config, Output, Places, ThemeDesktop, Tools};
use serde_json::{Map, Value, json};

fn rig() -> (tempfile::TempDir, ThemeDesktop, mpsc::Receiver<Output>) {
    let dir = tempfile::tempdir().expect("a temp folder");
    fs::create_dir(dir.path().join("bin")).expect("bin");
    let script = format!("#!/bin/sh\necho \"$@\" >> '{}'\n", dir.path().join("swww.log").display());
    let swww = dir.path().join("bin/swww");
    fs::write(&swww, script).expect("script");
    fs::set_permissions(&swww, fs::Permissions::from_mode(0o755)).expect("chmod");
    let places = Places::under(dir.path().join("home"), dir.path().join("data"));
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let desktop = ThemeDesktop::spawn(places, Tools::in_dirs(vec![dir.path().join("bin")]), None, move |o| {
        let _ = tx.lock().expect("lock").send(o);
    });
    (dir, desktop, rx)
}

fn theme(wallpaper: &str) -> Map<String, Value> {
    json!({"id": "t", "name": "Night", "wallpaper": wallpaper}).as_object().cloned().expect("an object")
}

fn log(dir: &tempfile::TempDir) -> String {
    fs::read_to_string(dir.path().join("swww.log")).unwrap_or_default()
}

fn wait_for(dir: &tempfile::TempDir, want: &str) -> bool {
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < end {
        if log(dir).contains(want) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn a_theme_puts_its_wallpaper_on() {
    let (dir, mut desktop, _rx) = rig();
    let pic = dir.path().join("night.png");
    fs::write(&pic, "x").expect("picture");
    desktop.theme_applied(theme(&pic.to_string_lossy()), Config::default());
    assert!(wait_for(&dir, &format!("img {}", pic.display())), "{}", log(&dir));
}

#[test]
fn a_missing_wallpaper_is_told_and_performance_mode_leaves_it_alone() {
    let (dir, mut desktop, rx) = rig();
    desktop.theme_applied(theme("/nowhere/night.png"), Config::default());
    let told = rx.recv_timeout(Duration::from_secs(5)).expect("a notice");
    assert_eq!(
        told,
        Output::Notify {
            title: "Luminescent".into(),
            text: "The wallpaper of Night was not found:\n/nowhere/night.png".into(),
            ms: 6000
        }
    );
    let pic = dir.path().join("night.png");
    fs::write(&pic, "x").expect("picture");
    desktop
        .theme_applied(theme(&pic.to_string_lossy()), Config { performance_mode: true, ..Config::default() });
    desktop.theme_applied(theme(""), Config::default());
    // a job after those, so the earlier ones are certainly done
    desktop.theme_applied(theme(&pic.to_string_lossy()), Config::default());
    assert!(wait_for(&dir, "img"));
    assert_eq!(log(&dir).lines().count(), 1);
}
