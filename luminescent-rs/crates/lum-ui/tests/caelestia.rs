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

fn steps(h: &mut Harness<'_, State>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

#[test]
fn the_files_are_listed_and_the_theme_notes_are_asked_for() {
    let rig = Rig::new();
    let mut h = rig.harness();
    steps(&mut h, 4);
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
    assert!(h.query_by_label_contains("2 colours").is_some());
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
