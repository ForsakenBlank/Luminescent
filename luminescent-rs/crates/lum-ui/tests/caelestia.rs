//! Caelestia & Glass on a temporary copy of `~/.config` and `~/.local/state`: the shell files with a backup on
//! save, the glass rules, and the colours of the scheme.

#![allow(clippy::unwrap_used)]

use std::fs;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_desktop::Places;
use lum_ui::caelestia::CaelestiaModule;
use lum_ui::{CaelestiaAsk, Request, Services, Tokens, UiCx, UiModule};
use serde_json::{Value, json};

struct State {
    module: CaelestiaModule,
    services: Services,
    settings: Settings,
    requests: Vec<Request>,
    ready: bool,
}

struct Rig {
    dir: tempfile::TempDir,
    places: Places,
}

impl Rig {
    fn new() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let places = Places::under(dir.path().join("home"), dir.path().join("lum").join("data"));
        let config = places.config.join("caelestia");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("shell.json"), "{\n    \"border\": {\n        \"thickness\": 10\n    }\n}\n")
            .unwrap();
        let scheme = places.state.join("caelestia");
        fs::create_dir_all(&scheme).unwrap();
        fs::write(
            scheme.join("scheme.json"),
            r##"{"name": "dynamic", "mode": "dark", "colours": {"primary": "#112233", "surface": "#000000"}}"##,
        )
        .unwrap();
        Rig { dir, places }
    }

    fn harness(&self) -> Harness<'static, State> {
        let paths = Paths::custom(self.dir.path().join("lum"));
        paths.create_dirs().unwrap();
        let mut settings = Settings::load(&paths);
        let services = Services::detached(paths.data.clone());
        let mut module = CaelestiaModule::new(&services, self.places.clone(), false);
        let events = EventBus::new();
        let mut cx =
            ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
        module.start(&mut cx).unwrap();
        module.bind_pressed("open");
        let state = State { module, services, settings, requests: Vec::new(), ready: false };
        Harness::builder().with_size([1100.0, 760.0]).with_pixels_per_point(1.0).build_ui_state(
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
                for request in state.services.take() {
                    match request {
                        Request::SetSetting { key, value } => {
                            state.settings.set(&key, value.clone());
                            state.requests.push(Request::SetSetting { key, value });
                        }
                        other => state.requests.push(other),
                    }
                }
            },
            state,
        )
    }
}

/// Steps until something is on screen: files are read on threads.
fn wait_for(h: &mut Harness<'_, State>, label: &str) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while h.query_by_label_contains(label).is_none() {
        assert!(std::time::Instant::now() < end, "{label} did not show");
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
}

fn steps(h: &mut Harness<'_, State>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

#[test]
fn the_files_are_listed_and_the_theme_notes_are_asked_for() {
    let rig = Rig::new();
    let mut h = rig.harness();
    steps(&mut h, 3);
    h.get_by_label("Shell files").click();
    wait_for(&mut h, "Thickness");
    assert!(h.query_all_by_label_contains("shell.json").next().is_some());
    assert!(h.state().requests.iter().any(|r| matches!(r, Request::Caelestia(CaelestiaAsk::Themes(_)))));
}

#[test]
fn a_changed_colour_goes_to_caelestia_when_applied() {
    let rig = Rig::new();
    let mut h = rig.harness();
    steps(&mut h, 3);
    h.get_by_label("Colours").click();
    steps(&mut h, 4);
    wait_for(&mut h, "2 colours");
    h.query_all_by_label("Primary").next().expect("primary's box").focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.query_all_by_label("Primary").next().unwrap().type_text("#AA0000");
    steps(&mut h, 3);
    assert!(h.query_by_label_contains("1 colour changed").is_some());
    h.get_by_label("Apply to Caelestia").click();
    steps(&mut h, 3);
    let asked: Vec<_> = h
        .state()
        .requests
        .iter()
        .filter_map(|r| match r {
            Request::Caelestia(CaelestiaAsk::Colours(c)) => Some(c.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(asked, vec![vec![("primary".to_owned(), "#AA0000".to_owned())]]);
}

#[test]
fn an_app_is_added_to_the_glass_list_and_stored() {
    let rig = Rig::new();
    let mut h = rig.harness();
    steps(&mut h, 3);
    h.get_by_label("Glass").click();
    steps(&mut h, 4);
    h.get_by_label("Window class").focus();
    h.step();
    h.get_by_label("Window class").type_text("kitty");
    steps(&mut h, 2);
    h.get_by_label("Add app").click();
    steps(&mut h, 3);
    let stored: Vec<Value> = h
        .state()
        .requests
        .iter()
        .filter_map(|r| match r {
            Request::SetSetting { key, value } if key == "caelestia.glass" => Some(value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(stored, vec![json!([{"cls": "kitty", "active": 0.92, "inactive": 0.78, "blur": true}])]);
    assert!(h.state().requests.iter().any(|r| matches!(r, Request::Caelestia(CaelestiaAsk::Glass))));
}

/// The file as text, with what is typed in place of it.
fn type_file(h: &mut Harness<'_, State>, text: &str) {
    h.get_by_label("File text").focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("File text").type_text(text);
    steps(h, 2);
}

#[test]
fn edits_survive_another_tab_and_a_file_changed_elsewhere_is_asked_about() {
    let rig = Rig::new();
    let shell = rig.places.config.join("caelestia/shell.json");
    let mut h = rig.harness();
    steps(&mut h, 3);
    h.get_by_label("Shell files").click();
    wait_for(&mut h, "Thickness");
    h.get_by_label("Edit as text").click();
    steps(&mut h, 2);
    type_file(&mut h, r#"{"border": {"thickness": 3}}"#);
    h.get_by_label("Glass").click();
    steps(&mut h, 3);
    h.get_by_label("Shell files").click();
    steps(&mut h, 3);
    std::thread::sleep(std::time::Duration::from_millis(50));
    steps(&mut h, 3);
    assert!(h.query_by_label_contains("unsaved changes").is_some(), "the edit is still there");

    let theirs = "{\"border\": {\"thickness\": 25}, \"more\": true}\n";
    fs::write(&shell, theirs).unwrap();
    h.get_by_label("Save").click();
    wait_for(&mut h, "changed on disk while you were editing");
    assert_eq!(fs::read_to_string(&shell).unwrap(), theirs, "nothing is written over it unasked");
    h.get_by_label("Overwrite it").click();
    wait_for(&mut h, "· saved");
    assert_eq!(fs::read_to_string(&shell).unwrap(), r#"{"border": {"thickness": 3}}"#);
}

#[test]
fn text_that_is_not_json_stays_in_the_text_view() {
    let rig = Rig::new();
    let mut h = rig.harness();
    steps(&mut h, 3);
    h.get_by_label("Shell files").click();
    wait_for(&mut h, "Thickness");
    h.get_by_label("Edit as text").click();
    steps(&mut h, 2);
    type_file(&mut h, "{\"border\": 1,}");
    h.get_by_label("Edit as text").click();
    steps(&mut h, 3);
    assert!(h.query_by_label_contains("not valid JSON: trailing comma at line 1 column 14").is_some());
    assert!(h.query_by_label("File text").is_some(), "still the text, with what was typed");
    type_file(&mut h, "{\"border\": {\"rounding\": 1}}");
    h.get_by_label("Edit as text").click();
    wait_for(&mut h, "Rounding");
}

fn colours_asked(h: &Harness<'_, State>) -> Vec<(bool, Vec<(String, String)>)> {
    let asked = h.state().requests.iter().filter_map(|r| match r {
        Request::Caelestia(CaelestiaAsk::Colours(c)) => Some((false, c.clone())),
        Request::Caelestia(CaelestiaAsk::MoreColours(c)) => Some((true, c.clone())),
        _ => None,
    });
    asked.collect()
}

fn type_primary(h: &mut Harness<'_, State>, hex: &str) {
    h.query_all_by_label("Primary").next().expect("primary's box").focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.query_all_by_label("Primary").next().unwrap().type_text(hex);
    steps(h, 3);
}

#[test]
fn a_click_on_a_swatch_opens_the_picker() {
    let rig = Rig::new();
    let mut h = rig.harness();
    steps(&mut h, 3);
    h.get_by_label("Colours").click();
    steps(&mut h, 4);
    wait_for(&mut h, "2 colours");
    h.get_by_label("Pick Primary").click();
    steps(&mut h, 4);
    assert!(h.query_by_label("Done").is_some(), "the picker is there");
    // the hex box of the picker: the page's box and the count follow it
    let hex = h.query_all_by_role(egui::Role::TextInput).last().unwrap();
    hex.focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.query_all_by_role(egui::Role::TextInput).last().unwrap().type_text("#AA0000");
    h.key_press(egui::Key::Enter);
    steps(&mut h, 4);
    assert!(h.query_by_label_contains("1 colour changed").is_some());
    assert!(colours_asked(&h).is_empty(), "nothing goes to Caelestia before Apply");
}

#[test]
fn a_live_preview_follows_and_is_undone() {
    let rig = Rig::new();
    let mut h = rig.harness();
    h.state_mut().settings.set("caelestia.live_colours", json!(true));
    steps(&mut h, 3);
    h.get_by_label("Colours").click();
    steps(&mut h, 4);
    wait_for(&mut h, "2 colours");
    type_primary(&mut h, "#AA0000");
    steps(&mut h, 4);
    type_primary(&mut h, "#BB0000");
    steps(&mut h, 4);
    h.get_by_label("Undo changes").click();
    steps(&mut h, 4);
    let one = |hex: &str| vec![("primary".to_owned(), hex.to_owned())];
    // only the first keeps a copy of the scheme, and the last brings the old colour back
    let wanted = vec![(false, one("#AA0000")), (true, one("#BB0000")), (true, one("#112233"))];
    assert_eq!(colours_asked(&h), wanted);
}

const ALWAYS: &str = "Always there (off: only while it is needed)";

/// shell.json once `ready` is so: it is written on a thread, a moment after the change.
fn shell_when(h: &mut Harness<'_, State>, rig: &Rig, ready: impl Fn(&Value) -> bool) -> Value {
    let file = rig.places.config.join("caelestia/shell.json");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        h.step();
        let now: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        if ready(&now) {
            return now;
        }
        assert!(std::time::Instant::now() < end, "{now}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn an_option_is_set_and_reset_and_the_bar_is_put_in_order() {
    let rig = Rig::new();
    let mut h = rig.harness();
    wait_for(&mut h, "Drag to change");
    h.get_by_role_and_label(egui::Role::CheckBox, ALWAYS).click();
    let now = shell_when(&mut h, &rig, |v| v["bar"]["persistent"] == json!(false));
    assert_eq!(now["border"]["thickness"], json!(10), "the rest stays");
    wait_for(&mut h, "Reset Always");
    h.get_by_label_contains("Reset Always").click();
    shell_when(&mut h, &rig, |v| v.get("bar").is_none());

    h.get_by_role_and_label(egui::Role::Switch, "Clock").click();
    let now = shell_when(&mut h, &rig, |v| v["bar"]["entries"].is_array());
    let clock = now["bar"]["entries"].as_array().unwrap().iter().find(|e| e["id"] == json!("clock")).unwrap();
    assert_eq!(clock["enabled"], json!(false));
    let copies = fs::read_dir(rig.places.caelestia_backups()).unwrap().count();
    assert_eq!(copies, 1, "one copy for all of it");
}

#[test]
fn an_option_is_found_by_its_name_dark() {
    let rig = Rig::new();
    let mut h = rig.harness();
    wait_for(&mut h, "Drag to change");
    if cfg!(target_os = "linux") {
        // the bar, with its order
        h.snapshot("caelestia_options_dark");
    }
    h.get_by_label("Find an option").focus();
    h.step();
    h.get_by_label("Find an option").type_text("rounding");
    steps(&mut h, 3);
    assert!(h.query_all_by_label_contains("Screen border rounding").next().is_some());
    assert!(h.query_by_label_contains("Drag to change").is_none());
}
