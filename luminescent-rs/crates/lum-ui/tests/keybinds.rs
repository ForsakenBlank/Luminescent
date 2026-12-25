//! The Keybinds panel on a temporary copy of the sample Hyprland config (`fixtures/hyprbinds_cases`) with a
//! stand-in Hyprland: the list with its clashes, removing, re-keying and adding Hyprland binds (each with a
//! backup, and undone when Hyprland reports an error), re-keying one of Luminescent's hotkeys, and My keybinds
//! from the dialog to the key press.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_fixtures::{read_json, read_text};
use lum_hypr::hyprbinds::{Hyprland, Places};
use lum_ui::keybinds::{ADD, EDIT, KeybindsModule, REMOVE, Session};
use lum_ui::{HotkeyRow, MY_KEYS, Request, Services, Tokens, UiCx, UiModule};
use serde_json::{Value, json};

const FILES: [&str; 4] = ["hyprland.lua", "variables.lua", "binds.lua", "hyprland.conf"];

/// Hyprland as the fixtures saw it: its binds, a count of reloads, and config errors when told to.
struct FakeHypr {
    binds: Vec<Value>,
    errors: Mutex<Vec<String>>,
    reloads: AtomicUsize,
}

impl Hyprland for FakeHypr {
    fn reload(&self) {
        self.reloads.fetch_add(1, Ordering::SeqCst);
    }

    fn config_errors(&self) -> Vec<String> {
        // they come with the change
        if self.reloads.load(Ordering::SeqCst) == 0 {
            Vec::new()
        } else {
            self.errors.lock().unwrap().clone()
        }
    }
}

impl Session for FakeHypr {
    fn binds(&self) -> Vec<Value> {
        self.binds.clone()
    }
}

struct State {
    module: KeybindsModule,
    services: Services,
    settings: Settings,
    events: EventBus,
    requests: Vec<Request>,
    ready: bool,
}

struct Sample {
    dir: tempfile::TempDir,
    hypr: Arc<FakeHypr>,
}

impl Sample {
    fn new() -> Sample {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("hypr");
        fs::create_dir_all(&config).unwrap();
        for name in FILES {
            fs::write(config.join(name), read_text(&format!("hyprbinds_cases/{name}"))).unwrap();
        }
        let mut binds = read_json("hyprbinds_cases/runtime_binds.json").as_array().unwrap().clone();
        for b in &mut binds {
            if b["lua"]["kind"] == "L" {
                b["lua"]["source"] = json!(config.join("binds.lua").to_string_lossy());
            }
        }
        let hypr = Arc::new(FakeHypr { binds, errors: Mutex::default(), reloads: AtomicUsize::new(0) });
        Sample { dir, hypr }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join("hypr").join(name)
    }

    fn backups(&self) -> usize {
        fs::read_dir(self.dir.path().join("lum").join("data").join("hypr-backups")).map_or(0, |d| d.count())
    }

    fn state(&self) -> State {
        let paths = Paths::custom(self.dir.path().join("lum"));
        paths.create_dirs().unwrap();
        let mut settings = Settings::load(&paths);
        settings.set("notes.hotkey", json!("super+c"));
        let services = Services::detached(paths.data.clone());
        let places =
            Places { config: self.dir.path().join("hypr"), backups: paths.data.join("hypr-backups") };
        let session: Arc<dyn Session> = self.hypr.clone();
        let mut module = KeybindsModule::with(&services, places, Some(session));
        let events = EventBus::new();
        let mut cx =
            ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
        module.start(&mut cx).unwrap();
        State { module, services, settings, events, requests: Vec::new(), ready: false }
    }
}

/// What the app does: lists its hotkeys (yours included), applies a saved setting, keeps the rest.
fn answer(state: &mut State) {
    for request in state.services.take() {
        match &request {
            Request::Hotkeys(reply) => {
                let mut rows = vec![
                    row("ctrl+shift+space", "launcher", "Open Luminescent", "Luminescent"),
                    row("super+c", "notes", "Clashes with Close window", "Notes"),
                ];
                for bind in state.module.custom_binds() {
                    let mut mine = row(&bind.combo, MY_KEYS, &bind.name, "My keybinds");
                    if bind.name == "Refused" {
                        mine.refused = "Hyprland uses it".into();
                    }
                    rows.push(mine);
                }
                reply.send(rows);
            }
            Request::Tools(reply) => reply.send(vec![("notes:new".into(), "Notes: New note".into())]),
            Request::SaveSetting { key, value } => {
                state.settings.set(key, value.clone());
                let mut cx = ModuleCx {
                    settings: &mut state.settings,
                    events: &state.events,
                    notifier: &LogNotifier,
                    safe_mode: false,
                };
                state.module.apply_settings(&mut cx).unwrap();
                state.requests.push(request);
            }
            _ => state.requests.push(request),
        }
    }
}

fn row(combo: &str, owner: &str, label: &str, title: &str) -> HotkeyRow {
    HotkeyRow {
        combo: combo.into(),
        owner: owner.into(),
        label: label.into(),
        owner_title: title.into(),
        refused: String::new(),
    }
}

fn harness(state: State) -> Harness<'static, State> {
    built(state, false)
}

fn built(state: State, render: bool) -> Harness<'static, State> {
    let builder = Harness::builder().with_size([1100.0, 760.0]).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_platform::apps::no_icons();
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            let mut cx = UiCx::new(&ctx, &state.settings);
            state.module.show(&mut cx);
            answer(state);
        },
        state,
    )
}

/// Steps until the list has been read (or an edit is done and the list read again).
fn settle(h: &mut Harness<'_, State>) {
    let start = Instant::now();
    for _ in 0..3 {
        h.step();
    }
    while h.state().module.busy() {
        assert!(start.elapsed() < Duration::from_secs(10), "the keybinds never loaded");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    for _ in 0..4 {
        h.step();
    }
}

fn steps(h: &mut Harness<'_, State>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

/// Clicks the row whose text starts with `start`.
fn pick(h: &mut Harness<'_, State>, start: &str) {
    h.get_by_label_contains(start).click();
    steps(h, 4);
}

/// Types `combo` into the dialog's keys: a click on the key caps makes them a text box.
fn type_keys(h: &mut Harness<'_, State>, caps: &str, combo: &str) {
    h.get_by_label(caps).click();
    steps(h, 3);
    // the table's header has a Keys column too: the dialog's box comes last
    h.query_all_by_label("Keys").last().unwrap().focus();
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.query_all_by_label("Keys").last().unwrap().type_text(combo);
    steps(h, 2);
}

/// Types over whatever app the dialog suggested first.
#[cfg(not(windows))]
fn type_app(h: &mut Harness<'_, State>, app: &str) {
    h.get_by_label("App").focus();
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("App").type_text(app);
    steps(h, 2);
}

/// Says yes to a question whose yes is `label` (a row's ✕ is called that too: the dialog's button comes last).
fn yes(h: &mut Harness<'_, State>, label: &str) {
    h.query_all_by_label(label).last().unwrap().click();
    steps(h, 2);
}

fn open(sample: &Sample) -> Harness<'static, State> {
    let mut h = harness(sample.state());
    h.state_mut().module.bind_pressed("open");
    settle(&mut h);
    assert!(h.state().module.is_open());
    h
}

fn saved(h: &Harness<'_, State>, key: &str) -> Option<Value> {
    h.state().requests.iter().rev().find_map(|r| match r {
        Request::SaveSetting { key: k, value } if k == key => Some(value.clone()),
        _ => None,
    })
}

#[test]
fn the_list_with_clashes_and_a_search() {
    let sample = Sample::new();
    let mut h = open(&sample);
    let rows = h.state().module.rows();
    assert_eq!(rows.len(), 19, "{rows:#?}");
    assert_eq!(rows[0], "SUPER + Q | Open TERMINAL | kitty | binds.lua:4");
    assert!(rows.contains(&"SUPER + 1 | Focus | workspace … | binds.lua:16  (loop)".to_owned()));
    assert!(
        rows.contains(&"SUPER + c | Notes: Clashes with Close window |  | Luminescent · Notes".to_owned())
    );
    // the 1 key bound by its name and by its code is one key
    assert_eq!(h.state().module.clashing(), ["SUPER + C", "SUPER + 1", "SUPER + 1", "SUPER + c"]);
    assert_eq!(h.state().module.count(), "19 shown · 19 keybinds · 4 clashing");

    h.get_by_role(egui::Role::TextInput).type_text("fuzzel");
    steps(&mut h, 2);
    assert_eq!(h.state().module.rows().len(), 2);
    assert_eq!(h.state().module.count(), "2 shown · 19 keybinds · 4 clashing");
}

#[test]
fn remove_rekey_and_add_hyprland_binds_with_backups() {
    let sample = Sample::new();
    let binds = sample.file("binds.lua");
    let mut h = open(&sample);

    // removing comments the line out, after a backup
    pick(&mut h, "SUPER + SHIFT + E  Exit");
    h.get_by_label(REMOVE).click();
    steps(&mut h, 4);
    assert!(h.query_by_label_contains("The line is commented out in binds.lua").is_some());
    yes(&mut h, "Remove");
    settle(&mut h);
    let text = fs::read_to_string(&binds).unwrap();
    assert!(text.contains("\n-- hl.bind(\"SUPER + SHIFT + E\", hl.dsp.exit())\n"), "{text}");
    assert_eq!(sample.backups(), 1);
    assert_eq!(sample.hypr.reloads.load(Ordering::SeqCst), 1);

    // new keys keep the mainMod .. form
    pick(&mut h, "SUPER + F  Fullscreen");
    h.get_by_label(EDIT).click();
    steps(&mut h, 4);
    type_keys(&mut h, "Hotkey: windows+f", "windows+shift+f");
    h.get_by_label("Save").click();
    settle(&mut h);
    let text = fs::read_to_string(&binds).unwrap();
    assert!(
        text.contains("hl.bind(mainMod .. \" + SHIFT + f\", hl.dsp.window.fullscreen({ mode = 1 }))"),
        "{text}"
    );
    assert_eq!(sample.backups(), 2);

    // a new bind goes under the mark in the file with the most binds
    h.get_by_label(ADD).click();
    steps(&mut h, 4);
    type_keys(&mut h, "Hotkey: Not set", "windows+alt+j");
    h.get_by_label("Runs").focus();
    h.step();
    h.get_by_label("Runs").type_text("foot");
    steps(&mut h, 2);
    h.get_by_label("Save").click();
    settle(&mut h);
    let text = fs::read_to_string(&binds).unwrap();
    assert!(
        text.ends_with(
            "-- added with Luminescent\nhl.bind(\"SUPER + ALT + j\", hl.dsp.exec_cmd(\"foot\"))\n"
        ),
        "{text}"
    );
    assert_eq!(sample.backups(), 3);
}

#[test]
fn a_config_error_undoes_the_edit() {
    let sample = Sample::new();
    let binds = sample.file("binds.lua");
    let before = fs::read_to_string(&binds).unwrap();
    let mut h = open(&sample);
    sample.hypr.errors.lock().unwrap().push("binds.lua:3: syntax error".into());
    pick(&mut h, "SUPER + V  Run");
    h.get_by_label(REMOVE).click();
    steps(&mut h, 4);
    yes(&mut h, "Remove");
    settle(&mut h);
    assert_eq!(fs::read_to_string(&binds).unwrap(), before);
    assert_eq!(sample.hypr.reloads.load(Ordering::SeqCst), 2, "once with the change, once without");
    assert!(h.query_by_label_contains("Hyprland did not accept the change, so it was undone").is_some());
}

#[test]
fn luminescent_hotkeys_change_through_their_setting() {
    let sample = Sample::new();
    let mut h = open(&sample);
    // the last rows are below the fold: the search brings them up
    h.get_by_role(egui::Role::TextInput).type_text("Notes");
    steps(&mut h, 2);
    pick(&mut h, "SUPER + c  Notes");
    h.get_by_label(EDIT).click();
    steps(&mut h, 4);
    type_keys(&mut h, "Hotkey: windows+c", "ctrl+alt+n");
    h.get_by_label("Save").click();
    settle(&mut h);
    assert_eq!(saved(&h, "notes.hotkey"), Some(json!("ctrl+alt+n")));
    assert_eq!(
        fs::read_dir(sample.dir.path().join("hypr")).unwrap().count(),
        FILES.len(),
        "the config is untouched"
    );
}

/// On Windows a mouse button can not be a hotkey.
#[cfg(not(windows))]
#[test]
fn my_keybinds_from_the_dialog_to_the_key_press() {
    let sample = Sample::new();
    let mut h = open(&sample);
    h.get_by_label(lum_ui::keybinds::NEW).click();
    steps(&mut h, 4);
    let start = Instant::now();
    while !h.state().module.apps_loaded() {
        assert!(start.elapsed() < Duration::from_secs(10), "the apps never loaded");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    steps(&mut h, 2);
    type_keys(&mut h, "Hotkey: Not set", "ctrl+mouse:276");
    type_app(&mut h, "sh");
    h.get_by_label(lum_ui::keybinds::ALWAYS).click();
    steps(&mut h, 2);
    h.get_by_label("Save").click();
    settle(&mut h);
    let custom = saved(&h, "keybinds.custom").expect("saved");
    let entry = &custom[0];
    assert_eq!(entry["keys"], "ctrl+mouse:276");
    assert_eq!(entry["does"], "app");
    assert_eq!(entry["value"], "sh");
    assert_eq!(entry["name"], "Open sh");
    assert_eq!(entry["always"], true);
    assert_eq!(entry["id"].as_str().unwrap().len(), 8);
    let binds = h.state().module.custom_binds();
    assert_eq!(binds.len(), 1);
    assert!(binds[0].always);
    // it shows in the list, under My keybinds
    assert!(h.state().module.rows().iter().any(|r| r.ends_with("Open sh |  | Luminescent · My keybinds")));

    // a key already taken is refused, and the dialog comes back
    h.get_by_label(lum_ui::keybinds::NEW).click();
    steps(&mut h, 4);
    type_keys(&mut h, "Hotkey: Not set", "super+c");
    type_app(&mut h, "sh");
    h.get_by_label("Save").click();
    steps(&mut h, 4);
    assert!(h.query_by_label_contains("Super+C is already a Luminescent hotkey (Notes).").is_some());
    h.key_press(Key::Enter);
    steps(&mut h, 4);
    assert!(h.query_by_label("Save").is_some(), "the keys dialog is back");

    // the same keys as the first one: refused for every app, fine for one app
    type_keys(&mut h, "Hotkey: windows+c", "ctrl+mouse:276");
    h.get_by_label("Save").click();
    steps(&mut h, 4);
    assert!(h.query_by_label_contains("is already your keybind Open sh. Say for which app").is_some());
    h.key_press(Key::Enter);
    steps(&mut h, 4);
    h.get_by_label("Only in app").focus();
    h.step();
    h.get_by_label("Only in app").type_text("firefox");
    steps(&mut h, 2);
    h.query_all_by_label("Name").last().unwrap().focus();
    h.step();
    h.query_all_by_label("Name").last().unwrap().type_text("Tab");
    steps(&mut h, 2);
    h.get_by_label("Save").click();
    settle(&mut h);
    let custom = saved(&h, "keybinds.custom").expect("saved");
    assert_eq!(custom.as_array().unwrap().len(), 2);
    assert_eq!((&custom[1]["only"], &custom[1]["name"]), (&json!("firefox"), &json!("Tab")));
    assert!(custom[0].get("only").is_none());
    assert_eq!(h.state().module.custom_binds().len(), 1, "one hotkey for both");
    let rows = h.state().module.rows();
    assert!(rows.iter().any(|r| r.contains("Tab (only in firefox)")), "{rows:?}");
    assert!(h.state().module.clashing().iter().all(|c| !c.contains("Side")), "no clash");
}

#[test]
fn a_pressed_keybind_does_what_it_says() {
    let sample = Sample::new();
    let mut state = sample.state();
    state.settings.set(
        "keybinds.custom",
        json!([
            {"id": "a1", "keys": "ctrl+f9", "does": "tool", "value": "notes:new", "name": "Notes: New note", "always": false},
            {"id": "b2", "keys": "mouse:275", "does": "keys", "value": "ctrl+c", "name": "Press Ctrl+C", "always": true},
            {"id": "c3", "keys": "mouse:276", "does": "shortcut", "value": "short_next", "name": "Next video", "always": false}
        ]),
    );
    let mut cx = ModuleCx {
        settings: &mut state.settings,
        events: &state.events,
        notifier: &LogNotifier,
        safe_mode: false,
    };
    state.module.apply_settings(&mut cx).unwrap();
    let binds = state.module.custom_binds();
    let ids: Vec<&str> = binds.iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids, ["mine:a1", "mine:b2", "mine:c3"]);
    assert!(binds[1].always);
    for id in ids.clone() {
        state.module.bind_pressed(id);
    }
    let requests = state.services.take();
    assert_eq!(
        requests,
        [
            Request::RunAction("notes:new".into()),
            Request::SendKeys { combo: "ctrl+c".into(), release_modifiers: false },
            Request::SendKeys { combo: "down".into(), release_modifiers: false },
        ]
    );
}

#[test]
fn the_smoke_stand_in_reads_no_real_config() {
    let dir = tempfile::tempdir().unwrap();
    let services = Services::detached(dir.path().to_path_buf());
    let module = KeybindsModule::new(&services, false);
    let inside = dir.path().join("smoke-home").join(".config").join("hypr");
    assert!(format!("{module:?}").contains(&format!("{inside:?}")), "{module:?}");
}

#[test]
fn a_refused_keybind_stays_in_the_list_and_can_be_removed() {
    let sample = Sample::new();
    let mut state = sample.state();
    state.settings.set(
        "keybinds.custom",
        json!([{"id": "a1", "keys": "ctrl+f9", "does": "tool", "value": "notes:new", "name": "Refused"}]),
    );
    let mut cx = ModuleCx {
        settings: &mut state.settings,
        events: &state.events,
        notifier: &LogNotifier,
        safe_mode: false,
    };
    state.module.apply_settings(&mut cx).unwrap();
    let mut h = harness(state);
    h.state_mut().module.bind_pressed("open");
    settle(&mut h);
    let rows = h.state().module.rows();
    assert!(rows.iter().any(|r| r.contains("Refused | Not active: Hyprland uses it")), "{rows:#?}");
    h.get_by_role(egui::Role::TextInput).type_text("Refused");
    steps(&mut h, 2);
    pick(&mut h, "CTRL + F9  Refused");
    h.get_by_label(REMOVE).click();
    steps(&mut h, 4);
    yes(&mut h, "Remove");
    settle(&mut h);
    assert_eq!(saved(&h, "keybinds.custom"), Some(json!([])));
}

#[test]
fn the_list_from_the_keyboard() {
    let sample = Sample::new();
    let mut h = open(&sample);
    // the cursor is in the search box, and the arrows still move through the list
    for _ in 0..3 {
        h.key_press(Key::ArrowDown);
        steps(&mut h, 2);
    }
    h.key_press(Key::ArrowUp);
    steps(&mut h, 2);
    h.key_press(Key::F2);
    steps(&mut h, 3);
    assert!(h.query_by_label("Save").is_some(), "F2 edits the one it is on");
    h.key_press(Key::Escape);
    steps(&mut h, 3);
    assert!(h.query_by_label("Save").is_none() && h.state().module.is_open());
    h.key_press(Key::Delete);
    steps(&mut h, 3);
    assert!(h.query_by_label("Cancel").is_some(), "Delete asks before it removes");
}

#[test]
fn a_search_without_a_match_can_be_cleared() {
    let sample = Sample::new();
    let mut h = open(&sample);
    let all = h.state().module.rows();
    h.event(egui::Event::Text("zzz".into()));
    steps(&mut h, 3);
    assert!(h.state().module.rows().is_empty());
    h.get_by_label("Clear search").click();
    steps(&mut h, 3);
    assert_eq!(h.state().module.rows(), all);
}

#[test]
fn a_third_click_on_a_header_brings_the_config_order_back() {
    let sample = Sample::new();
    let mut h = open(&sample);
    let config = h.state().module.rows();
    let mut seen = Vec::new();
    for _ in 0..3 {
        h.get_by_label("Action").click();
        steps(&mut h, 2);
        seen.push(h.state().module.rows());
    }
    assert!(seen[0] != config && seen[1] != config);
    assert_eq!(seen[2], config);
}

#[test]
fn the_map_shows_what_super_does_and_a_free_key_starts_a_new_keybind() {
    let sample = Sample::new();
    let mut h = built(sample.state(), true);
    h.state_mut().module.bind_pressed("open");
    settle(&mut h);
    h.get_by_label("Map").click();
    steps(&mut h, 3);
    assert_eq!(saved(&h, "keybinds.view"), Some(json!("map")));
    h.get_by_label("Q: Open TERMINAL");
    if cfg!(target_os = "linux") {
        let options = egui_kittest::SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        h.snapshot_options("keybinds_map_dark", &options);
    }
    // the 1 key bound by its name and by its code is one key, so nothing is free there
    assert!(h.query_by_label("1 is free").is_none());
    h.get_by_label("Shift").click();
    steps(&mut h, 3);
    h.get_by_label("Q is free").click();
    steps(&mut h, 4);
    // the dialog is there, with the keys that were clicked in its box
    assert!(h.query_by_label("Cancel").is_some());
    h.get_by_label("Hotkey: windows+shift+q");
}
