//! Screen Doodle on two screens (the second at 2x), drawn side by side in one test window: holding the draw
//! key, strokes, shapes, the highlighter, text, the shared undo, the wheel, the blackboard, Esc and panic, and
//! pictures of the drawing and the tool strip in Dark and Light. Pictures are compared on Linux only.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use egui::{Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, ModuleCx};
use lum_core::settings::Settings;
use lum_platform::capture::Fake;
use lum_screen::doodle::{Mark, ShapeKind, Tool};
use lum_ui::tools::doodle::DoodleModule;
use lum_ui::window::{self, Screen};
use lum_ui::{HoldEvent, Request, Services, Tokens, UiCx, UiModule};

const W: f32 = 640.0;
const H: f32 = 400.0;

struct State {
    module: DoodleModule,
    settings: Settings,
    services: Services,
    light: bool,
    ready: bool,
}

fn make(dir: &std::path::Path, light: bool, set: &[(&str, serde_json::Value)]) -> State {
    let paths = Paths::custom(dir);
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    // drawing starts at once unless a test wants the delay
    settings.set("doodle.solo_delay_ms", serde_json::json!(0));
    for (key, value) in set {
        settings.set(key, value.clone());
    }
    let services = Services::detached(paths.data.clone());
    let mut module = DoodleModule::new(&services);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    lum_core::module::Module::start(&mut module, &mut cx).unwrap();
    State { module, settings, services, light, ready: false }
}

fn harness(state: State, render: bool) -> Harness<'static, State> {
    let builder = Harness::builder().with_size([W * 2.0, H]).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut h = builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                if state.light { Tokens::light() } else { Tokens::dark() }.install(ui.ctx());
                window::install_capture(ui.ctx(), Arc::new(Fake::default()));
                window::install_screens(
                    ui.ctx(),
                    vec![
                        Screen::new("DP-1", Rect::from_min_size(pos2(0.0, 0.0), vec2(W, H))),
                        Screen::new("DP-2", Rect::from_min_size(pos2(W, 0.0), vec2(W, H))).with_scale(2.0),
                    ],
                );
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            let mut cx = UiCx::new(&ctx, &state.settings);
            state.module.show(&mut cx);
        },
        state,
    );
    h.run();
    h
}

fn hold(h: &mut Harness<'_, State>) {
    h.state_mut().module.hold_event(HoldEvent::Down);
    h.run();
}

fn let_go(h: &mut Harness<'_, State>) {
    h.state_mut().module.hold_event(HoldEvent::Up);
    h.run();
}

fn button(h: &mut Harness<'_, State>, at: Pos2, button: egui::PointerButton, pressed: bool) {
    h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: egui::Modifiers::NONE });
    h.run();
}

/// A drag through `points` with a button held.
fn stroke(h: &mut Harness<'_, State>, points: &[Pos2], which: egui::PointerButton) {
    h.hover_at(points[0]);
    h.run();
    button(h, points[0], which, true);
    for p in &points[1..] {
        h.hover_at(*p);
        h.run();
    }
    button(h, *points.last().unwrap(), which, false);
}

fn left(h: &mut Harness<'_, State>, points: &[Pos2]) {
    stroke(h, points, egui::PointerButton::Primary);
}

fn photograph(h: &mut Harness<'_, State>, name: &str) {
    h.run();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(800);
        h.snapshot_options(name, &options);
    }
}

fn notes(state: &State) -> Vec<String> {
    state
        .services
        .take()
        .into_iter()
        .filter_map(|r| match r {
            Request::Notify { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// A drawing with every tool, on both screens.
fn draw_everything(h: &mut Harness<'_, State>) {
    left(h, &[pos2(60.0, 300.0), pos2(120.0, 250.0), pos2(180.0, 320.0), pos2(260.0, 260.0)]);
    for (tool, from, to) in [
        ("Rectangle", pos2(300.0, 150.0), pos2(420.0, 230.0)),
        ("Circle / ellipse", pos2(450.0, 150.0), pos2(600.0, 240.0)),
        ("Arrow", pos2(60.0, 120.0), pos2(240.0, 180.0)),
        ("Highlighter", pos2(W + 60.0, 300.0), pos2(W + 400.0, 300.0)),
        ("Line", pos2(W + 60.0, 340.0), pos2(W + 500.0, 370.0)),
    ] {
        h.get_by_label(tool).click();
        h.run();
        left(h, &[from, (from + to.to_vec2()) / 2.0, to]);
    }
    h.get_by_label("Text").click();
    h.run();
    h.hover_at(pos2(W + 100.0, 200.0));
    h.run();
    button(h, pos2(W + 100.0, 200.0), egui::PointerButton::Primary, true);
    button(h, pos2(W + 100.0, 200.0), egui::PointerButton::Primary, false);
    h.get_by_role(egui::Role::MultilineTextInput).type_text("Look here");
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
}

#[test]
fn drawing_with_every_tool_and_the_strip_dark() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), true);
    hold(&mut h);
    assert!(h.state().module.is_active());
    draw_everything(&mut h);
    assert_eq!(h.state().module.marks(), [4, 3]);
    h.hover_at(pos2(500.0, 330.0));
    photograph(&mut h, "doodle_drawing_dark");
}

#[test]
fn drawing_with_every_tool_and_the_strip_light() {
    let dir = tempfile::tempdir().unwrap();
    let set = [("doodle.colour", serde_json::json!("#2563EB"))];
    let mut h = harness(make(dir.path(), true, &set), true);
    hold(&mut h);
    h.get_by_label("Fill shapes").click();
    h.run();
    draw_everything(&mut h);
    assert!(h.state().module.fill());
    photograph(&mut h, "doodle_drawing_light");
}

#[test]
fn the_drawing_stays_after_letting_go_and_the_blackboard_goes_under_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), true);
    hold(&mut h);
    left(&mut h, &[pos2(100.0, 100.0), pos2(300.0, 200.0), pos2(500.0, 120.0)]);
    let_go(&mut h);
    assert!(!h.state().module.is_active());
    assert!(h.query_by_label("Doodle on DP-1").is_some(), "a screen with a drawing keeps its overlay");
    assert!(h.query_by_label("Doodle on DP-2").is_none(), "an empty screen has none");
    h.state_mut().module.bind_pressed("blackboard");
    h.run();
    assert!(h.state().module.blackboard());
    photograph(&mut h, "doodle_blackboard_dark");
}

fn watches(state: &State) -> Vec<Option<String>> {
    state
        .services
        .take()
        .into_iter()
        .filter_map(|r| match r {
            Request::WatchRelease { owner: "doodle", combo } => Some(combo),
            _ => None,
        })
        .collect()
}

#[test]
fn a_tap_switches_the_blackboard_and_a_hold_covers_everything_until_let_go() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    // a tap: on, and it stays on under the bars
    h.state_mut().module.bind_pressed("blackboard");
    h.step();
    assert!(h.state().module.blackboard());
    assert_eq!(watches(h.state()), [Some("alt+g".to_owned())], "asks to hear when the keys are let go");
    h.state_mut().module.keys_released("alt+g", true);
    h.step();
    assert!(h.state().module.blackboard() && !h.state().module.covers_everything());
    h.state_mut().module.bind_pressed("blackboard");
    h.step();
    assert!(!h.state().module.blackboard(), "a second tap takes it away");

    // a hold: everything covered while the key is down, gone when it is let go
    h.state_mut().module.bind_pressed("blackboard");
    for _ in 0..40 {
        h.step();
    }
    assert!(h.state().module.blackboard() && h.state().module.covers_everything());
    h.state_mut().module.keys_released("alt+g", true);
    h.step();
    assert!(!h.state().module.blackboard() && !h.state().module.covers_everything());

    // where the system can not tell when the keys came up, a press is a tap
    h.state_mut().module.bind_pressed("blackboard");
    for _ in 0..40 {
        h.step();
    }
    h.state_mut().module.keys_released("alt+g", false);
    h.step();
    assert!(h.state().module.blackboard() && !h.state().module.covers_everything());
}

#[test]
fn the_canvas_follows_the_overlay_over_the_bars_and_a_hold_can_be_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let set = [
        ("ui.overlay_over_bars", serde_json::json!(true)),
        ("doodle.bg_hold_covers", serde_json::json!(false)),
    ];
    let mut h = harness(make(dir.path(), false, &set), false);
    assert!(h.state().module.covers_everything(), "as the overlay does");
    h.state_mut().module.bind_pressed("blackboard");
    h.step();
    assert!(watches(h.state()).is_empty(), "no hold to watch for");
    for _ in 0..40 {
        h.step();
    }
    assert!(h.state().module.blackboard(), "held or not, it is a plain switch");
}

#[test]
fn alt_shortcuts_during_the_delay_never_start_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let set = [("doodle.solo_delay_ms", serde_json::json!(120))];
    let mut h = harness(make(dir.path(), false, &set), false);
    h.state_mut().module.hold_event(HoldEvent::Down);
    h.step();
    h.state_mut().module.hold_event(HoldEvent::Interrupted("n".into()));
    for _ in 0..20 {
        h.step();
    }
    assert!(!h.state().module.is_active());
    let_go(&mut h);
    h.state_mut().module.hold_event(HoldEvent::Down);
    h.step();
    assert!(!h.state().module.is_active(), "not before the delay");
    for _ in 0..20 {
        h.step();
    }
    assert!(h.state().module.is_active(), "held on its own past the delay");
    // Alt+Tab while drawing is on: out of the way until Alt is let go
    h.state_mut().module.hold_event(HoldEvent::Interrupted("tab".into()));
    h.run();
    assert!(!h.state().module.is_active());
}

#[test]
fn one_undo_history_for_both_screens() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    left(&mut h, &[pos2(100.0, 100.0), pos2(200.0, 100.0)]);
    left(&mut h, &[pos2(W + 100.0, 100.0), pos2(W + 200.0, 100.0)]);
    h.state_mut().module.bind_pressed("clear");
    h.run();
    assert_eq!(h.state().module.marks(), [2, 2]);
    h.state_mut().module.bind_pressed("undo");
    h.run();
    assert_eq!(h.state().module.marks(), [1, 1], "the clear came off both screens");
    h.state_mut().module.bind_pressed("undo");
    h.run();
    assert_eq!(h.state().module.marks(), [1, 0], "then the last stroke, on the second screen");
}

#[test]
fn shift_draws_a_straight_line_and_the_right_button_rubs_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    left(&mut h, &[pos2(100.0, 100.0), pos2(150.0, 180.0), pos2(300.0, 100.0)]);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run();
    assert!(matches!(
        h.state().module.marks_on(0)[0],
        Mark::Shape { kind: ShapeKind::Line, a: (100.0, 100.0), b: (300.0, 100.0), .. }
    ));
    stroke(&mut h, &[pos2(120.0, 100.0), pos2(180.0, 100.0)], egui::PointerButton::Secondary);
    assert!(matches!(h.state().module.marks_on(0)[1], Mark::Pen { erase: true, width: 12.0, .. }));
}

#[test]
fn the_wheel_changes_the_brush_and_saves_it_quietly() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    h.hover_at(pos2(200.0, 200.0));
    h.run();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0.0, 2.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    h.run();
    assert_eq!(h.state().module.brush_size(), 6);
    assert!(h.query_by_label("6 PX").is_some());
    for _ in 0..90 {
        h.step();
    }
    let saved: Vec<_> =
        h.state().services.take().into_iter().filter(|r| matches!(r, Request::SetSetting { .. })).collect();
    assert_eq!(saved, [Request::SetSetting { key: "doodle.brush_size".into(), value: serde_json::json!(6) }]);
}

#[test]
fn typing_keeps_drawing_on_after_the_key_is_let_go() {
    let dir = tempfile::tempdir().unwrap();
    let set = [("doodle.start_tool", serde_json::json!("text"))];
    let mut h = harness(make(dir.path(), false, &set), false);
    hold(&mut h);
    assert_eq!(h.state().module.tool(), Tool::Text);
    h.hover_at(pos2(150.0, 150.0));
    h.run();
    button(&mut h, pos2(150.0, 150.0), egui::PointerButton::Primary, true);
    button(&mut h, pos2(150.0, 150.0), egui::PointerButton::Primary, false);
    let_go(&mut h);
    assert!(h.state().module.is_active(), "still on while the text box is open");
    h.get_by_role(egui::Role::MultilineTextInput).type_text("Hi");
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(!h.state().module.is_active());
    assert!(matches!(&h.state().module.marks_on(0)[0], Mark::Text { text, .. } if text == "Hi"));
}

#[test]
fn escape_stops_drawing_until_let_go_and_panic_clears_everything() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    left(&mut h, &[pos2(100.0, 100.0), pos2(200.0, 100.0)]);
    h.state_mut().module.bind_pressed("escape");
    h.run();
    assert!(!h.state().module.is_active());
    hold(&mut h);
    assert!(!h.state().module.is_active(), "stays off until the key is let go");
    let_go(&mut h);
    hold(&mut h);
    assert!(h.state().module.is_active());
    h.state_mut().module.bind_pressed("blackboard");
    h.state_mut().module.bind_pressed("panic");
    h.run();
    assert!(!h.state().module.is_active() && !h.state().module.blackboard());
    assert!(h.query_by_label("Doodle on DP-1").is_none(), "nothing left on screen");
}

#[test]
fn the_strip_switches_tools_and_close_stops() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    h.get_by_label("Arrow").click();
    h.run();
    assert_eq!(h.state().module.tool(), Tool::Arrow);
    h.get_by_label("Stop drawing").click();
    h.run();
    assert!(!h.state().module.is_active());
    // the next time it starts with the tool used last
    let_go(&mut h);
    hold(&mut h);
    assert_eq!(h.state().module.tool(), Tool::Arrow);
}

/// The combos of the tool keys, each time the app was asked for them.
fn tool_keys(state: &State) -> Vec<Vec<String>> {
    state
        .services
        .take()
        .into_iter()
        .filter_map(|r| match r {
            Request::ToolKeys { owner: "doodle", binds } => {
                Some(binds.into_iter().map(|b| b.combo).collect())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn number_keys_pick_the_tool_only_while_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    assert!(tool_keys(h.state()).is_empty(), "nothing is taken from other apps yet");
    h.state_mut().module.bind_pressed("tool 4");
    h.run();
    assert_eq!(h.state().module.tool(), Tool::Pen, "a late press after drawing");
    hold(&mut h);
    let asked = tool_keys(h.state());
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].len(), asked[0][3].as_str(), asked[0][10].as_str()), (11, "alt+4", "alt+]"));
    for (id, tool) in [("tool 4", Tool::ALL[3]), ("tool 7", Tool::ALL[6]), ("tool 1", Tool::ALL[0])] {
        h.state_mut().module.bind_pressed(id);
        h.run();
        assert_eq!(h.state().module.tool(), tool);
    }
    let (size, fill) = (h.state().module.brush_size(), h.state().module.fill());
    for id in ["bigger", "bigger", "smaller", "fill"] {
        h.state_mut().module.bind_pressed(id);
        h.run();
    }
    assert_eq!(h.state().module.brush_size(), size + 1);
    assert_eq!(h.state().module.fill(), !fill);
    // the number is one of the doodle's own, so it does not count as an Alt shortcut
    h.state_mut().module.hold_event(HoldEvent::Interrupted("4".into()));
    h.run();
    assert!(h.state().module.is_active());
    let_go(&mut h);
    assert_eq!(tool_keys(h.state()), [Vec::<String>::new()], "given back");
}

#[test]
fn the_tool_keys_are_plain_in_toggle_mode_and_can_be_off_and_go_while_typing() {
    let dir = tempfile::tempdir().unwrap();
    let set =
        [("doodle.mode", serde_json::json!("toggle")), ("doodle.start_tool", serde_json::json!("text"))];
    let mut h = harness(make(dir.path(), false, &set), false);
    h.state_mut().module.bind_pressed("toggle");
    h.run();
    assert_eq!(tool_keys(h.state())[0][0], "1");
    h.hover_at(pos2(150.0, 150.0));
    h.run();
    button(&mut h, pos2(150.0, 150.0), egui::PointerButton::Primary, true);
    button(&mut h, pos2(150.0, 150.0), egui::PointerButton::Primary, false);
    assert_eq!(tool_keys(h.state()), [Vec::<String>::new()], "a 1 is a 1 in the text");

    let mut h = harness(make(dir.path(), false, &[("doodle.tool_keys", serde_json::json!(false))]), false);
    hold(&mut h);
    assert!(h.state().module.is_active() && tool_keys(h.state()).is_empty());
}

#[test]
fn the_button_under_the_mouse_says_what_it_is_dark() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), true);
    hold(&mut h);
    let at = h.get_by_label("Arrow").rect().center();
    h.hover_at(at);
    photograph(&mut h, "doodle_tooltip_dark");
}

#[test]
fn escape_lifts_the_blackboard_when_nothing_is_drawn() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    h.state_mut().module.bind_pressed("blackboard");
    h.step();
    h.state_mut().module.keys_released("alt+g", true);
    h.step();
    assert!(h.query_by_label("Esc: closes the blackboard").is_some());
    hold(&mut h);
    h.state_mut().module.bind_pressed("escape");
    h.run();
    assert!(!h.state().module.is_active() && h.state().module.blackboard(), "the first one ends the drawing");
    h.state_mut().module.bind_pressed("escape");
    h.run();
    assert!(!h.state().module.blackboard());

    let set = [("doodle.esc_closes_blackboard", serde_json::json!(false))];
    let mut h = harness(make(dir.path(), false, &set), false);
    h.state_mut().module.bind_pressed("blackboard");
    h.step();
    h.state_mut().module.bind_pressed("escape");
    h.step();
    assert!(h.state().module.blackboard());
}

#[test]
fn toggle_mode_and_the_keys_it_wants() {
    let dir = tempfile::tempdir().unwrap();
    let set = [("doodle.mode", serde_json::json!("toggle"))];
    let mut h = harness(make(dir.path(), false, &set), false);
    assert_eq!(h.state().module.hold_setting(), None);
    assert!(h.state().module.binds().iter().any(|b| b.id == "toggle"));
    let combos: Vec<_> = h.state().module.fixed_binds().into_iter().map(|b| b.combo).collect();
    assert_eq!(combos, ["esc"]);
    h.state_mut().module.bind_pressed("toggle");
    h.run();
    assert!(h.state().module.is_active());
    h.state_mut().module.bind_pressed("toggle");
    h.run();
    assert!(!h.state().module.is_active());

    let held = make(dir.path(), false, &[]);
    assert_eq!(held.module.hold_setting(), Some("hotkey"));
    let combos: Vec<_> = held.module.fixed_binds().into_iter().map(|b| b.combo).collect();
    assert_eq!(combos, ["esc", "alt+esc"]);
}

#[test]
fn copy_screen_with_the_drawing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    left(&mut h, &[pos2(100.0, 100.0), pos2(200.0, 100.0)]);
    h.state_mut().module.bind_pressed("copy");
    h.step();
    if cfg!(target_os = "linux") {
        // the compositor's copy has our windows in it, so the tools go while it is taken
        assert!(h.query_by_label("Arrow").is_none());
    }
    let said = answer(&mut h);
    assert!(h.query_by_label("Arrow").is_some(), "and come back");
    assert_eq!(said.len(), 1, "{said:?}");
    // the container may have no clipboard to put it on
    assert!(
        said[0].starts_with("Screenshot with your drawing copied") || said[0].starts_with("Could not copy"),
        "{said:?}"
    );
}

/// The screenshot, the picture and the clipboard are on a worker thread: what it says in the end.
fn answer(h: &mut Harness<'_, State>) -> Vec<String> {
    for _ in 0..500 {
        h.step();
        let said = notes(h.state());
        if !said.is_empty() {
            h.run();
            return said;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Vec::new()
}

#[test]
fn a_screen_that_can_not_be_copied_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    window::install_capture(&h.ctx, Arc::new(Fake { fail: Some("no screencopy".into()), ..Fake::default() }));
    h.state_mut().module.bind_pressed("copy");
    assert_eq!(answer(&mut h), ["Could not grab the screen: no screencopy"]);
    window::install_capture(&h.ctx, Arc::new(Fake { fail_only: Some("DP-2".into()), ..Fake::default() }));
    h.state_mut().module.bind_pressed("copy");
    let said = answer(&mut h);
    assert!(said[0].ends_with("Could not grab DP-2: refused"), "{said:?}");
}

#[test]
fn the_tools_are_where_the_mouse_is() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    let x = |h: &Harness<'_, State>| h.get_by_label("Arrow").rect().center().x;
    h.hover_at(pos2(W + 100.0, 300.0));
    h.run();
    assert!(x(&h) > W);
    h.hover_at(pos2(100.0, 300.0));
    h.run();
    assert!(x(&h) < W);
    let set =
        [("doodle.strip_on", serde_json::json!("all")), ("doodle.strip_position", serde_json::json!("left"))];
    let mut h = harness(make(dir.path(), false, &set), true);
    hold(&mut h);
    h.hover_at(pos2(300.0, 300.0));
    h.run();
    assert_eq!(h.query_all_by_label("Arrow").count(), 2);
    photograph(&mut h, "doodle_tools_left_dark");
    let set = [("doodle.strip_on", serde_json::json!("DP-2"))];
    let mut h = harness(make(dir.path(), false, &set), false);
    hold(&mut h);
    h.hover_at(pos2(100.0, 300.0));
    h.run();
    assert!(x(&h) > W);
}

#[test]
fn a_click_that_ends_the_typing_does_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let set = [
        ("doodle.start_tool", serde_json::json!("text")),
        ("doodle.clear_on_release", serde_json::json!(true)),
    ];
    let mut h = harness(make(dir.path(), false, &set), false);
    hold(&mut h);
    let click = |h: &mut Harness<'_, State>, at: Pos2| {
        h.hover_at(at);
        h.run();
        button(h, at, egui::PointerButton::Primary, true);
        button(h, at, egui::PointerButton::Primary, false);
    };
    click(&mut h, pos2(150.0, 150.0));
    let_go(&mut h);
    h.get_by_role(egui::Role::MultilineTextInput).type_text("Hi");
    h.run();
    click(&mut h, pos2(160.0, 150.0));
    assert!(h.query_by_role(egui::Role::MultilineTextInput).is_some(), "a click in the box is the box's");
    click(&mut h, pos2(400.0, 300.0));
    assert!(h.query_by_role(egui::Role::MultilineTextInput).is_none());
    assert!(!h.state().module.is_active());
    assert!(matches!(h.state().module.marks_on(0), [Mark::Text { text, .. }] if text == "Hi"));
}

#[test]
fn clearing_nothing_is_no_step_and_an_empty_canvas_goes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    left(&mut h, &[pos2(100.0, 100.0), pos2(200.0, 100.0)]);
    for id in ["clear", "clear", "undo"] {
        h.state_mut().module.bind_pressed(id);
        h.run();
    }
    assert_eq!((h.state().module.marks(), h.state().module.undo_steps()), (vec![1, 0], 1));
    let_go(&mut h);
    assert!(h.query_by_label("Doodle on DP-1").is_some());
    h.state_mut().module.bind_pressed("undo");
    h.run();
    assert!(h.query_by_label("Doodle on DP-1").is_none(), "nothing is left to show");
}

#[test]
fn a_stroke_flung_over_the_edge_goes_along_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[("doodle.start_tool", serde_json::json!("rect"))]), false);
    hold(&mut h);
    left(&mut h, &[pos2(500.0, 100.0), pos2(W + 200.0, 200.0)]);
    let Mark::Shape { b, .. } = &h.state().module.marks_on(0)[0] else { panic!("a rectangle") };
    assert_eq!(*b, (W - 1.0, 200.0));
    assert_eq!(h.state().module.marks(), [1, 0]);
}

fn screens(h: &Harness<'_, State>, list: &[(&str, f32)]) {
    let one = |(name, x): &(&str, f32)| {
        let screen = Screen::new(*name, Rect::from_min_size(pos2(*x, 0.0), vec2(W, H)));
        if *name == "DP-2" { screen.with_scale(2.0) } else { screen }
    };
    window::install_screens(&h.ctx, list.iter().map(one).collect());
}

#[test]
fn a_drawing_stays_when_the_focused_screen_is_another_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    left(&mut h, &[pos2(60.0, 300.0), pos2(120.0, 250.0)]);
    let_go(&mut h);
    // the list begins with the focused screen, and another monitor was plugged in
    screens(&h, &[("DP-2", W), ("DP-1", 0.0), ("DP-3", 2.0 * W)]);
    hold(&mut h);
    assert_eq!(h.state().module.marks(), [0, 1, 0]);
    let_go(&mut h);
    h.state_mut().module.bind_pressed("undo");
    h.run();
    assert_eq!(h.state().module.marks(), [0, 0, 0], "and undo still finds it");
}

#[test]
fn a_shape_counts_when_the_key_is_let_go_before_the_button() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[("doodle.start_tool", serde_json::json!("rect"))]), false);
    hold(&mut h);
    left(&mut h, &[pos2(W + 60.0, 100.0), pos2(W + 160.0, 200.0)]);
    h.hover_at(pos2(60.0, 100.0));
    h.run();
    button(&mut h, pos2(60.0, 100.0), egui::PointerButton::Primary, true);
    h.hover_at(pos2(200.0, 220.0));
    h.run();
    let_go(&mut h);
    button(&mut h, pos2(200.0, 220.0), egui::PointerButton::Primary, false);
    assert_eq!(h.state().module.marks(), [1, 1]);
    assert_eq!(h.state().module.undo_steps(), 2);
    h.state_mut().module.bind_pressed("undo");
    h.run();
    assert_eq!(h.state().module.marks(), [0, 1], "the one drawn last goes first");
}

#[test]
fn undo_while_a_shape_is_drawn_only_drops_that_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[("doodle.start_tool", serde_json::json!("rect"))]), false);
    hold(&mut h);
    left(&mut h, &[pos2(60.0, 100.0), pos2(160.0, 200.0)]);
    button(&mut h, pos2(160.0, 200.0), egui::PointerButton::Primary, true);
    h.hover_at(pos2(300.0, 300.0));
    h.run();
    h.state_mut().module.bind_pressed("undo");
    h.run();
    button(&mut h, pos2(300.0, 300.0), egui::PointerButton::Primary, false);
    assert_eq!((h.state().module.marks(), h.state().module.undo_steps()), (vec![1, 0], 1));
}

#[test]
fn another_colour_in_settings_leaves_the_drawing_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    left(&mut h, &[pos2(60.0, 300.0), pos2(120.0, 250.0)]);
    let_go(&mut h);
    let state = h.state_mut();
    state.settings.set("doodle.colour", serde_json::json!("#00FF00"));
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut state.settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    lum_core::module::Module::apply_settings(&mut state.module, &mut cx).unwrap();
    h.run();
    assert_eq!(h.state().module.marks(), [1, 0]);
    hold(&mut h);
    left(&mut h, &[pos2(200.0, 300.0), pos2(260.0, 250.0)]);
    let green = lum_theme::Rgb::new(0, 255, 0);
    assert!(
        matches!(h.state().module.marks_on(0).last(), Some(Mark::Pen { colour, .. }) if *colour == green)
    );
}

fn shift(h: &mut Harness<'_, State>, points: &[Pos2]) {
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    left(h, points);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run();
}

fn click(h: &mut Harness<'_, State>, at: Pos2) {
    left(h, &[at, at]);
}

#[test]
fn colour_and_size_from_the_strip() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), true);
    hold(&mut h);
    h.get_by_label("Colour").click();
    h.run();
    photograph(&mut h, "doodle_colours_dark");
    h.get_by_label("Draw in #30A46C").click();
    h.run();
    assert!(h.query_by_label("Draw in #30A46C").is_none(), "choosing closes the row");
    left(&mut h, &[pos2(100.0, 300.0), pos2(200.0, 320.0)]);
    let Mark::Pen { colour, .. } = &h.state().module.marks_on(0)[0] else { panic!("a pen stroke") };
    assert_eq!(colour.hex(), "#30A46C");
    let saved = h.state().services.take();
    let kept = |r: &Request| matches!(r, Request::SetSetting { key, value } if key == "doodle.colour" && value == "#30A46C");
    assert!(saved.iter().any(kept), "{saved:?}");
    h.get_by_label("4 PX").click();
    h.run();
    h.get_by_label("20 pixels wide").click();
    h.run();
    assert_eq!(h.state().module.brush_size(), 20);
    // a click beside the open row only closes it
    h.get_by_label("Colour").click();
    h.run();
    click(&mut h, pos2(100.0, 200.0));
    assert_eq!(h.state().module.marks(), [1, 0]);
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().module.marks(), [0, 0]);
    h.get_by_label("Redo").click();
    h.run();
    h.get_by_label("Clear everything").click();
    h.run();
    assert!(matches!(h.state().module.marks_on(0), [_, Mark::Clear]));
}

#[test]
fn steps_count_up_and_start_again_after_clear() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[("doodle.arrow_head", serde_json::json!("filled"))]), true);
    hold(&mut h);
    h.get_by_label("Numbered steps").click();
    h.run();
    for (x, y) in [(100.0, 300.0), (200.0, 300.0), (W + 100.0, 300.0)] {
        click(&mut h, pos2(x, y));
    }
    let numbers = |h: &Harness<'_, State>, screen: usize| -> Vec<u32> {
        let marks = h.state().module.marks_on(screen).iter();
        marks.filter_map(|m| if let Mark::Step { number, .. } = m { Some(*number) } else { None }).collect()
    };
    assert_eq!((numbers(&h, 0), numbers(&h, 1)), (vec![1, 2], vec![3]));
    h.get_by_label("Arrow").click();
    h.run();
    shift(&mut h, &[pos2(300.0, 200.0), pos2(400.0, 215.0)]);
    let Some(Mark::Shape { kind, b, .. }) = h.state().module.marks_on(0).last() else { panic!("an arrow") };
    assert_eq!((*kind, b.1.round()), (ShapeKind::ArrowFilled, 200.0));
    photograph(&mut h, "doodle_steps_dark");
    h.get_by_label("Clear everything").click();
    h.run();
    h.get_by_label("Numbered steps").click();
    h.run();
    click(&mut h, pos2(100.0, 200.0));
    assert_eq!(numbers(&h, 0), [1, 2, 1]);
}

#[test]
fn text_takes_lines_and_can_be_dragged_somewhere_else() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), false, &[]), false);
    hold(&mut h);
    h.get_by_label("Text").click();
    h.run();
    click(&mut h, pos2(100.0, 200.0));
    h.get_by_role(egui::Role::MultilineTextInput).type_text("Look");
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
    h.run();
    h.event(egui::Event::Text("here".into()));
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    let Some(Mark::Text { text, .. }) = h.state().module.marks_on(0).last() else { panic!("a text") };
    assert_eq!(text, "Look\nhere");
    left(&mut h, &[pos2(120.0, 200.0), pos2(200.0, 250.0), pos2(320.0, 260.0)]);
    let Some(Mark::MoveText { x, centre_y, .. }) = h.state().module.marks_on(0).last() else {
        panic!("moved")
    };
    assert_eq!((*x, *centre_y), (305.0, 260.0));
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().module.marks(), [1, 0]);
}

#[test]
fn the_drawing_alone_is_saved_see_through() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Pictures");
    let set = [("doodle.copy_folder", serde_json::json!(folder.to_string_lossy()))];
    let mut h = harness(make(dir.path(), false, &set), false);
    hold(&mut h);
    left(&mut h, &[pos2(100.0, 300.0), pos2(300.0, 300.0)]);
    let actions = lum_core::module::Module::actions(&h.state().module);
    actions.iter().find(|a| a.id == "save_drawing").unwrap().run();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let said = loop {
        h.run();
        let said = notes(h.state());
        if !said.is_empty() || std::time::Instant::now() > end {
            break said;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert!(said[0].starts_with("Saved to"), "{said:?}");
    let file = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
    let picture = image::open(file).unwrap().to_rgba8();
    assert_eq!((picture.width(), picture.height()), (W as u32, H as u32));
    assert_eq!(picture.get_pixel(200, 300).0, [255, 0, 0, 255]);
    assert_eq!(picture.get_pixel(200, 100).0[3], 0);
}
