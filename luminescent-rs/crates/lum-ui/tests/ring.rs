//! The quick ring on screen, and the window that sets it up.

#![allow(clippy::unwrap_used)]

use egui::{Modifiers, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::paths::Paths;
use lum_core::settings::Settings;
use lum_ui::palette::Entry;
use lum_ui::tools::ring::RingModule;
use lum_ui::{HoldEvent, Request, Services, Tokens, UiCx, UiModule};
use serde_json::{Value, json};

struct State {
    module: RingModule,
    services: Services,
    settings: Settings,
    ran: Vec<String>,
    ready: bool,
}

fn items() -> Value {
    let item = |id: &str, label: &str, kind: &str| json!({"id": id, "label": label, "kind": kind});
    json!([
        item("page:dashboard", "Dashboard", "page"),
        item("act:colorpicker:pick", "Pick a colour from the screen", "action"),
        item("page:notes", "Notes", "page"),
        {"id": "ring", "label": "Music", "kind": "ring",
            "items": [item("act:media:next", "Next song", "action"), item("act:media:play", "Play or pause", "action")]},
        item("theme:light", "Theme: Light", "theme"),
        item("key:mine:1", "Open Firefox", "key"),
    ])
}

fn start(state: &mut State) {
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut state.settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    state.module.apply_settings(&mut cx).unwrap();
}

fn harness(style: &str, items: Value) -> (tempfile::TempDir, Harness<'static, State>) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::custom(dir.path().join("lum"));
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    settings.set("ring.items", items);
    settings.set("ring.style", json!(style));
    let services = Services::detached(paths.data.clone());
    let module = RingModule::new(&services);
    let mut state = State { module, services, settings, ran: Vec::new(), ready: false };
    start(&mut state);
    let builder = Harness::builder().with_size([920.0, 600.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut h = builder.build_ui_state(
        |ui, s: &mut State| {
            if !s.ready {
                lum_platform::apps::no_icons();
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                s.ready = true;
            }
            let ctx = ui.ctx().clone();
            s.module.show(&mut UiCx::new(&ctx, &s.settings));
            for request in s.services.take() {
                match request {
                    Request::RunEntry(entry) => s.ran.push(entry.id),
                    Request::Entries(reply) => reply.send(vec![
                        Entry::new("page:calculator", "Open Calculator", "Luminescent", "page"),
                        Entry::new("act:qr:scan", "Read the QR code on the screen", "QR Code", "action"),
                    ]),
                    Request::SaveSetting { key, value } => {
                        s.settings.set(&key, value);
                        start(s);
                    }
                    _ => {}
                }
            }
        },
        state,
    );
    h.run_steps(3);
    (dir, h)
}

fn hold(h: &mut Harness<'_, State>, down: bool) {
    h.state_mut().module.hold_event(if down { HoldEvent::Down } else { HoldEvent::Up });
    h.run_steps(2);
}

fn press(h: &mut Harness<'_, State>, at: Pos2, pressed: bool) {
    let button = egui::PointerButton::Primary;
    h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
    h.step();
}

const MIDDLE: Pos2 = Pos2::new(460.0, 300.0);

#[test]
fn hold_move_and_let_go_runs_it() {
    let (_dir, mut h) = harness("pie", items());
    h.hover_at(MIDDLE);
    hold(&mut h, true);
    assert_eq!(h.state().module.picked(), None);
    h.hover_at(MIDDLE + vec2(80.0, -40.0));
    h.run_steps(2);
    assert_eq!(h.state().module.picked(), Some("Pick a colour from the screen"));
    if cfg!(target_os = "linux") {
        h.snapshot("ring_pie_dark");
    }
    hold(&mut h, false);
    assert!(!h.state().module.is_open());
    assert_eq!(h.state().ran, ["act:colorpicker:pick"]);

    // let go in the middle: nothing
    h.hover_at(MIDDLE);
    hold(&mut h, true);
    hold(&mut h, false);
    assert_eq!(h.state().ran.len(), 1);

    // past the ring that is below, into it, and up there
    hold(&mut h, true);
    h.hover_at(MIDDLE + vec2(0.0, 150.0));
    h.run_steps(2);
    h.hover_at(MIDDLE + vec2(0.0, 80.0));
    h.run_steps(2);
    assert_eq!(h.state().module.picked(), Some("Next song"));
    hold(&mut h, false);
    assert_eq!(h.state().ran.last().unwrap(), "act:media:next");
}

#[test]
fn opened_by_a_key_it_waits_for_a_click() {
    let mut pictures = egui_kittest::SnapshotResults::new();
    for (style, name) in [("bubbles", "ring_bubbles_dark"), ("minimal", "ring_minimal_dark")] {
        let (_dir, mut h) = harness(style, items());
        h.hover_at(MIDDLE);
        h.state_mut().module.bind_pressed("open");
        h.run_steps(2);
        h.hover_at(MIDDLE + vec2(0.0, -90.0));
        h.run_steps(2);
        if cfg!(target_os = "linux") {
            h.snapshot(name);
        }
        press(&mut h, MIDDLE + vec2(0.0, -90.0), true);
        press(&mut h, MIDDLE + vec2(0.0, -90.0), false);
        h.run_steps(2);
        assert_eq!(h.state().ran, ["page:dashboard"]);
        h.state_mut().module.bind_pressed("open");
        h.run_steps(2);
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert!(!h.state().module.is_open());
        pictures.extend_harness(&mut h);
    }
}

#[test]
fn the_ring_is_filled_by_dragging() {
    let (_dir, mut h) = harness("pie", items());
    let edit = h.state().module.actions().into_iter().find(|a| a.id == "edit").unwrap();
    let mut registry = lum_core::actions::ActionRegistry::new();
    registry.set_owner("ring", vec![edit]);
    registry.run("ring:edit").unwrap();
    h.run_steps(6);
    let from = h.get_by_role_and_label(egui::Role::ListItem, "Open Calculator").rect().center();
    let to = h.get_by_label("On the ring: Notes").rect().center();
    h.hover_at(from);
    press(&mut h, from, true);
    for t in [0.3, 0.7, 1.0] {
        h.hover_at(from + (to - from) * t);
        h.run_steps(2);
    }
    if cfg!(target_os = "linux") {
        h.snapshot("ring_editor_dark");
    }
    press(&mut h, to, false);
    h.run_steps(4);
    let ids = |h: &Harness<'_, State>| -> Vec<String> {
        let items = h.state().settings.get("ring.items").unwrap().as_array().unwrap().clone();
        items.iter().map(|i| i["id"].as_str().unwrap().to_owned()).collect()
    };
    let now = ids(&h);
    assert_eq!(now.len(), 7);
    assert!((1..=4).contains(&now.iter().position(|i| i == "page:calculator").unwrap()), "{now:?}");

    // off the ring again
    let from = h.get_by_label("On the ring: Open Calculator").rect().center();
    h.hover_at(from);
    press(&mut h, from, true);
    for x in [200.0, 60.0] {
        h.hover_at(from + vec2(x, 0.0));
        h.run_steps(2);
    }
    h.hover_at(Pos2::new(700.0, 500.0));
    h.run_steps(2);
    press(&mut h, Pos2::new(700.0, 500.0), false);
    h.run_steps(4);
    assert_eq!(ids(&h).len(), 6);
}
