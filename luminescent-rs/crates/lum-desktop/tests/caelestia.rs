//! The Caelestia writers in temporary copies of `~/.config` and `~/.local/state`.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use lum_desktop::caelestia::look::{Look, MirrorState, clean, plan_shell};
use lum_desktop::caelestia::scheme;
use lum_desktop::service::CaelestiaConfig;
use lum_desktop::{Config, Output, Places, ThemeDesktop, Tools};
use serde_json::{Map, Value, json};

struct Rig {
    dir: tempfile::TempDir,
    places: Places,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().expect("temp folder");
    let places = Places::under(dir.path().join("home"), dir.path().join("data"));
    Rig { dir, places }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, text).expect("file");
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().expect("an object")
}

#[test]
fn shell_json_is_changed_with_a_backup_and_written_like_python() {
    let r = rig();
    write(
        &r.places.config.join("caelestia/shell.json"),
        "{\n    \"border\": {\n        \"thickness\": 10\n    }\n}\n",
    );
    let look = Look::new(r.places.clone(), Tools::in_dirs(Vec::new()));
    assert!(look.available());
    let wanted = clean(Some(&json!({"border.thickness": 20, "appearance.rounding.scale": 1.5})));
    let (changes, before) = plan_shell(&look.read_shell(), &wanted, &Map::new());
    look.write_shell(&changes).expect("written");
    assert_eq!(
        fs::read_to_string(r.places.config.join("caelestia/shell.json")).expect("file"),
        "{\n    \"border\": {\n        \"thickness\": 20\n    },\n    \"appearance\": {\n        \"rounding\": {\n            \"scale\": 1.5\n        }\n    }\n}\n"
    );
    let copies: Vec<_> = fs::read_dir(r.places.caelestia_backups()).expect("backups").collect();
    assert_eq!(copies.len(), 1);

    // a theme that wants nothing puts the old values back, and the setting it added goes
    let (changes, kept) = plan_shell(&look.read_shell(), &Map::new(), &before);
    look.write_shell(&changes).expect("put back");
    assert!(kept.is_empty());
    let back: Value = serde_json::from_str(
        &fs::read_to_string(r.places.config.join("caelestia/shell.json")).expect("file"),
    )
    .expect("json");
    assert_eq!(back, json!({"border": {"thickness": 10}}));
}

#[test]
fn only_the_newest_forty_copies_of_a_file_are_kept() {
    let r = rig();
    let file = r.places.config.join("caelestia/shell.json");
    write(&file, "{}");
    fs::create_dir_all(r.places.caelestia_backups()).expect("backups");
    for i in 0..45 {
        write(&r.places.caelestia_backups().join(format!("20200101-0000{i:02}-shell.json")), "{}");
    }
    lum_desktop::caelestia::backup(&r.places, &file).expect("copied");
    let n = fs::read_dir(r.places.caelestia_backups()).expect("backups").count();
    assert_eq!(n, 40);
}

#[test]
fn scheme_colours_keep_the_files_way_of_writing_them() {
    let r = rig();
    let path = scheme::path(&r.places);
    write(
        &path,
        r##"{"name": "dynamic", "mode": "dark", "colours": {"primary": "aabbcc", "surface": "112233"}}"##,
    );
    scheme::write_colours(
        &r.places,
        &[("primary".into(), "#FF0000".into()), ("nope".into(), "#00FF00".into())],
    )
    .expect("written");
    let d: Value = serde_json::from_str(&fs::read_to_string(&path).expect("file")).expect("json");
    assert_eq!(d["colours"]["primary"], "ff0000");
    assert!(d["colours"].get("nope").is_none());
    assert_eq!(
        scheme::colours(&r.places),
        vec![("primary".to_owned(), "#ff0000".to_owned()), ("surface".into(), "#112233".into())]
    );
    assert_eq!(scheme::scheme_id(scheme::file(&r.places).as_ref()), "dynamic / dark");
    assert!(fs::read_dir(r.places.caelestia_backups()).expect("backups").count() >= 1);
}

#[test]
fn the_mirror_links_everything_and_patches_two_files() {
    let r = rig();
    let system = r.dir.path().join("system");
    write(&system.join("shell.qml"), "x");
    write(
        &system.join("modules/dashboard/media/LyricsAndSelector.qml"),
        "import Quickshell\nItem {\n    ColumnLayout {\n        LyricList {\n            Layout.fillWidth: true\n            Layout.fillHeight: true\n        }\n    }\n}\n",
    );
    write(&system.join("modules/other/Thing.qml"), "other");
    write(&system.join("modules/lock/LockSurface.qml"), "a file Caelestia changed");
    let look = Look::new(r.places.clone(), Tools::in_dirs(Vec::new())).with_system_files(&system);
    assert_eq!(look.mirror_state(), MirrorState::Off);
    let msg = look.build_mirror().expect("built");
    assert!(msg.contains("the lock screen picture"), "{msg}");
    assert!(msg.contains("the glow"), "{msg}");
    assert_eq!(look.mirror_state(), MirrorState::On);
    let mirror = look.mirror();
    assert!(fs::symlink_metadata(mirror.join("shell.qml")).expect("link").file_type().is_symlink());
    assert!(fs::symlink_metadata(mirror.join("modules/other")).expect("link").file_type().is_symlink());
    let patched =
        fs::read_to_string(mirror.join("modules/dashboard/media/LyricsAndSelector.qml")).expect("patched");
    assert!(patched.contains("lum.lyrics_image"));
    assert!(!look.mirror_outdated());

    // a new file in Caelestia means the mirror has to be built again
    write(&system.join("added.qml"), "new");
    assert!(look.mirror_outdated());

    look.remove_mirror().expect("removed");
    assert_eq!(look.mirror_state(), MirrorState::Off);
    assert!(system.join("shell.qml").exists(), "Caelestia's own files are never touched");

    // newer Caelestia draws its drawers' shadow in ContentWindow.qml: the glow goes there
    write(
        &system.join("modules/drawers/ContentWindow.qml"),
        "import Quickshell\nStyledWindow {\n    Item {\n        layer.effect: MultiEffect {\n            blurMax: 15\n            shadowColor: Qt.alpha(Colours.palette.m3shadow, 0.7)\n        }\n    }\n}\n",
    );
    write(&system.join("modules/drawers/Drawers.qml"), "import Quickshell\nVariants {}\n");
    let msg = look.build_mirror().expect("built");
    assert!(!msg.contains("glow"), "{msg}");
    let glow = fs::read_to_string(mirror.join("modules/drawers/ContentWindow.qml")).expect("patched");
    assert!(glow.contains("lum.glow_colour"));
    assert!(
        fs::symlink_metadata(mirror.join("modules/drawers/Drawers.qml"))
            .expect("link")
            .file_type()
            .is_symlink()
    );
}

#[test]
fn someone_elses_quickshell_folder_is_left_alone() {
    let r = rig();
    let system = r.dir.path().join("system");
    write(&system.join("shell.qml"), "x");
    write(&r.places.config.join("quickshell/caelestia/mine.qml"), "mine");
    let look = Look::new(r.places.clone(), Tools::in_dirs(Vec::new())).with_system_files(&system);
    assert_eq!(look.mirror_state(), MirrorState::Foreign);
    assert!(look.build_mirror().is_err());
    look.remove_mirror().expect("nothing to do");
    assert!(r.places.config.join("quickshell/caelestia/mine.qml").exists());
}

fn desktop(r: &Rig) -> (ThemeDesktop, mpsc::Receiver<Output>) {
    let (tx, rx) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    let d = ThemeDesktop::spawn(r.places.clone(), Tools::in_dirs(Vec::new()), None, move |o| {
        let _ = tx.lock().expect("lock").send(o);
    });
    (d, rx)
}

fn first(r: &Rig) -> String {
    scheme::colours(&r.places)[0].1.clone()
}

fn running() -> Config {
    Config { caelestia: CaelestiaConfig { running: true, ..Default::default() }, ..Config::default() }
}

fn next_setting(rx: &mpsc::Receiver<Output>, key: &str) -> Value {
    loop {
        match rx.recv_timeout(Duration::from_secs(5)).expect("a setting") {
            Output::Setting { key: k, value } if k == key => return value,
            _ => {}
        }
    }
}

#[test]
fn a_theme_gives_caelestia_its_colours_and_the_next_one_puts_the_old_ones_back() {
    let r = rig();
    write(
        &scheme::path(&r.places),
        r##"{"mode": "dark", "colours": {"primary": "#111111", "surface": "#222222"}}"##,
    );
    let (mut d, rx) = desktop(&r);
    let night = obj(
        json!({"id": "n", "name": "Night", "caelestia": {"colours": {"primary": "#AA0000", "bogus": "#00FF00"}}}),
    );
    d.theme_applied(night, running());
    let before = next_setting(&rx, "caelestia.before_theme");
    assert_eq!(before, json!({"primary": "#111111"}));
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while !first(&r).eq_ignore_ascii_case("#aa0000") && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(first(&r).eq_ignore_ascii_case("#aa0000"));

    let mut config = running();
    config.caelestia.before_theme = before.as_object().cloned().expect("object");
    d.theme_applied(obj(json!({"id": "p", "name": "Plain"})), config);
    assert_eq!(next_setting(&rx, "caelestia.before_theme"), json!({}));
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while !first(&r).eq_ignore_ascii_case("#111111") && std::time::Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(scheme::colours(&r.places)[0].1, "#111111");
}

#[test]
fn a_switched_off_module_leaves_caelestia_alone() {
    let r = rig();
    write(&scheme::path(&r.places), r##"{"colours": {"primary": "#111111"}}"##);
    let (mut d, rx) = desktop(&r);
    d.theme_applied(
        obj(json!({"id": "n", "caelestia": {"colours": {"primary": "#AA0000"}}})),
        Config::default(),
    );
    d.theme_applied(obj(json!({"id": "m", "name": "x", "wallpaper": ""})), Config::default());
    // a later job, so the earlier ones are certainly done
    d.settings_applied(Config::default());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(scheme::colours(&r.places)[0].1, "#111111");
    assert!(rx.try_recv().is_err());
}

#[test]
fn kept_colours_come_back_when_caelestia_changes_scheme() {
    let r = rig();
    write(&scheme::path(&r.places), r##"{"name": "a", "mode": "dark", "colours": {"primary": "#111111"}}"##);
    let (mut d, rx) = desktop(&r);
    let mut config = running();
    config.caelestia.keep_scheme_colours = true;
    config.caelestia.scheme_colours = obj(json!({"a / dark": {"primary": "#00FF00"}}));
    d.theme_started(obj(json!({"id": "n", "name": "Night"})), config);
    // the watcher is on once the module runs; Caelestia switches to a scheme with kept colours
    std::thread::sleep(Duration::from_millis(300));
    write(&scheme::path(&r.places), r##"{"name": "a", "mode": "dark", "colours": {"primary": "#222222"}}"##);
    loop {
        if let Output::SchemeChanged = rx.recv_timeout(Duration::from_secs(5)).expect("the scheme change") {
            break;
        }
    }
    assert!(first(&r).eq_ignore_ascii_case("#00ff00"));
}

#[test]
fn a_shell_json_with_a_mistake_in_it_is_left_alone() {
    let r = rig();
    let file = r.places.config.join("caelestia/shell.json");
    let broken = "{\n  \"border\": {\"thickness\": 10},\n}";
    fs::create_dir_all(file.parent().expect("a folder")).expect("made");
    fs::write(&file, broken).expect("written");
    let look = Look::new(r.places.clone(), Tools::in_dirs(Vec::new()));
    let changes = json!({"border.thickness": 20});
    let said = look.write_shell(changes.as_object().expect("changes"));
    assert!(said.is_err_and(|e| e.contains("left alone")));
    assert_eq!(fs::read_to_string(&file).expect("read"), broken);
}

#[test]
fn an_update_with_old_times_or_a_file_deep_down_is_noticed() {
    let r = rig();
    let system = r.dir.path().join("system");
    let media = system.join("modules/dashboard/media/LyricsAndSelector.qml");
    let text = "import Quickshell\nItem {\n    ColumnLayout {\n        LyricList {\n            Layout.fillWidth: true\n            Layout.fillHeight: true\n        }\n    }\n}\n";
    write(&system.join("shell.qml"), "x");
    write(&media, text);
    let look = Look::new(r.places.clone(), Tools::in_dirs(Vec::new())).with_system_files(&system);
    look.build_mirror().expect("built");
    assert!(!look.mirror_outdated());

    // a package keeps the time it was built at, which can be long before the mirror was made
    write(&media, &format!("{text}// new\n"));
    let old = std::time::SystemTime::now() - Duration::from_secs(90 * 86_400);
    fs::File::options().write(true).open(&media).and_then(|f| f.set_modified(old)).expect("an old time");
    assert!(look.mirror_outdated());
    look.build_mirror().expect("built again");
    assert!(!look.mirror_outdated());

    write(&system.join("modules/dashboard/media/New.qml"), "new");
    assert!(look.mirror_outdated(), "beside a patched file, three folders down");
}

#[test]
fn every_number_and_switch_has_caelestias_own_default() {
    use lum_desktop::caelestia::look::{Kind, OPTIONS, default_of};
    for row in OPTIONS.iter().flat_map(|g| g.rows) {
        let default = default_of(row.key);
        match row.kind {
            Kind::Bool => assert!(default.is_some_and(|v| v.is_boolean()), "{}", row.key),
            Kind::Real { lo, hi, .. } => {
                assert!(default.and_then(|v| v.as_f64()).is_some_and(|v| v >= lo && v <= hi), "{}", row.key);
            }
            Kind::Int { lo, hi } => {
                assert!(default.and_then(|v| v.as_i64()).is_some_and(|v| v >= lo && v <= hi), "{}", row.key);
            }
            Kind::Choice(words) => {
                assert!(words.iter().any(|(w, _)| default.as_ref().is_some_and(|v| v == w)), "{}", row.key);
            }
            Kind::Font | Kind::Image => {}
        }
    }
}

#[test]
fn switching_the_module_off_gives_caelestia_its_own_look_back() {
    let r = rig();
    let shell = r.places.config.join("caelestia/shell.json");
    write(&shell, r#"{"border": {"thickness": 7}}"#);
    write(&scheme::path(&r.places), r##"{"colours": {"primary": "#111111"}}"##);
    let (mut d, rx) = desktop(&r);
    let mut config = running();
    config.caelestia.restore_on_off = true;
    let theme = json!({"id": "n", "name": "Night", "caelestia": {
        "colours": {"primary": "#AA0000"},
        "shell": {"border.thickness": 20, "appearance.rounding.scale": 2.0}
    }});
    d.theme_applied(obj(theme), config.clone());
    config.caelestia.before_shell = obj(next_setting(&rx, "caelestia.before_shell"));
    config.caelestia.before_theme = obj(next_setting(&rx, "caelestia.before_theme"));
    d.settings_applied(config.clone());
    config.caelestia.running = false;
    d.settings_applied(config);
    assert_eq!(next_setting(&rx, "caelestia.before_shell"), json!({}));
    assert_eq!(next_setting(&rx, "caelestia.before_theme"), json!({}));
    d.quit();
    let now: Value = serde_json::from_str(&fs::read_to_string(&shell).expect("read")).expect("JSON");
    assert_eq!(now, json!({"border": {"thickness": 7}}));
    assert_eq!(first(&r), "#111111");
}

#[test]
fn hyprland_gets_its_own_borders_back_at_quit_and_after_a_crash() {
    use lum_hypr::fake::FakeHyprland;
    let fake = FakeHyprland::start();
    let now = std::sync::Arc::new(std::sync::Mutex::new("ff33ccff 0deg".to_owned()));
    let seen = now.clone();
    fake.answer(move |c| {
        c.starts_with("j/getoption general:col.active_border").then(|| {
            json!({"option": "general:col.active_border", "gradient": *seen.lock().expect("lock")})
                .to_string()
        })
    });
    let r = rig();
    let spawn =
        || ThemeDesktop::spawn(r.places.clone(), Tools::in_dirs(Vec::new()), Some(fake.hypr()), |_| {});
    let theme = obj(json!({"id": "n", "borders": {"active": "#FF0000"}}));
    let config = Config { performance_mode: true, ..Config::default() };
    let mut d = spawn();
    d.theme_started(theme.clone(), config.clone());
    fake.wait_for(|c| c.contains("rgba(ff0000ff)")).expect("the theme's border");
    // it crashed: the next run finds the theme's border in Hyprland, and what was there before on disk
    std::thread::sleep(Duration::from_millis(100));
    *now.lock().expect("lock") = "ffff0000 0deg".into();
    fake.clear();
    let mut again = spawn();
    again.theme_started(theme, config);
    fake.wait_for(|c| c.contains("rgba(ff0000ff)")).expect("the theme's border again");
    fake.clear();
    again.quit();
    assert!(
        fake.sent().iter().any(|c| c.contains("active_border") && c.contains("rgba(33ccffff)")),
        "yours, not the theme's: {:?}",
        fake.sent()
    );
}

#[test]
fn what_caelestia_draws_with_is_told_at_the_start_and_when_it_changes_also_with_the_module_off() {
    let r = rig();
    write(&scheme::path(&r.places), r##"{"mode": "dark", "colours": {"primary": "111111"}}"##);
    write(
        &r.places.config.join("caelestia/shell.json"),
        r#"{"appearance": {"font": {"body": {"family": "Rubik"}}}}"#,
    );
    let (mut d, rx) = desktop(&r);
    let told = || loop {
        if let Output::Scheme(s) = rx.recv_timeout(Duration::from_secs(5)).expect("the scheme") {
            return s.expect("Caelestia is there");
        }
    };
    d.theme_started(obj(json!({"id": "caelestia", "name": "Follow Caelestia"})), Config::default());
    let at_start = told();
    assert_eq!(at_start.colours, [("primary".to_owned(), "#111111".to_owned())]);
    assert_eq!(at_start.font.as_deref(), Some("Rubik"));
    std::thread::sleep(Duration::from_millis(300));
    write(&scheme::path(&r.places), r##"{"mode": "light", "colours": {"primary": "222222"}}"##);
    assert_eq!(told().colours[0].1, "#222222");
}
