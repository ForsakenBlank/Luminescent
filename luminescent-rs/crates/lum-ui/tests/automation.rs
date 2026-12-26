//! The Automation page: pictures of the first-start example in Dark and Light, and wiring, the picker, fields,
//! ▶ and Delete reaching the engine that runs on its own thread. Pictures are compared on Linux only.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Pos2, pos2};
use egui_kittest::{Harness, SnapshotOptions};
use lum_automation::{Automation, Config, Engine, Host, Out, SystemClock, doc};
use lum_ui::Tokens;
use lum_ui::automation::{AutomationUi, Card, Env, Grid, Style, Wire};
use serde_json::{Value, json};

struct Quiet;

impl Host for Quiet {
    fn send(&self, _out: Out) {}
}

struct State {
    page: AutomationUi,
    auto: Automation,
    light: bool,
    ready: bool,
    /// Settings → Animations on, so pulses glide along their wires.
    animate: bool,
    style: Style,
}

fn make(dir: &std::path::Path, saved: Option<Value>, light: bool) -> State {
    let engine = Engine::new(saved, Arc::new(SystemClock::default()), Arc::new(Quiet), Config::default());
    let auto = Automation::start(engine, dir.join("automation.json"), || {});
    let mut page = AutomationUi::new();
    page.set_engine(auto.handle());
    State { page, auto, light, ready: false, animate: false, style: Style::default() }
}

fn harness(state: State, render: bool) -> Harness<'static, State> {
    let builder = Harness::builder().with_size([1280.0, 800.0]).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let harness = builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                if state.animate { lum_ui::Motion::default() } else { lum_ui::Motion::off() }
                    .install(ui.ctx());
                if state.light { Tokens::light() } else { Tokens::dark() }.install(ui.ctx());
                state.ready = true;
            }
            let rect = ui.max_rect();
            let choices = |name: &str| match name {
                "_themes" => vec![("next".to_owned(), "The next theme".to_owned())],
                _ => Vec::new(),
            };
            let env = Env {
                choices: &choices,
                snap: 8.0,
                minimap: true,
                map_corner: egui::Align2::RIGHT_BOTTOM,
                tooltips: true,
                history: true,
                style: state.style,
                recent: &[],
                hints: lum_ui::dashboard::Hints::Shown,
            };
            state.page.page(ui, rect, &env);
        },
        state,
    );
    // the harness steps a quarter of a second a frame, which is slower than any double click
    harness.ctx.options_mut(|o| o.input_options.max_double_click_delay = 5.0);
    harness
}

fn photograph(harness: &mut Harness<'_, State>, name: &str) {
    harness.run();
    harness.run();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        harness.snapshot_options(name, &options);
    }
}

/// Waits (for real) for the engine's thread.
fn wait_for(h: &mut Harness<'_, State>, what: impl Fn(&State) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if what(h.state()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    false
}

/// A screen point for a canvas point, with the view where a new page starts (0, 0 in the middle, 100 %).
fn at(x: f32, y: f32) -> Pos2 {
    pos2(640.0 + x, 400.0 + y)
}

fn button(h: &mut Harness<'_, State>, at: Pos2, pressed: bool, button: egui::PointerButton) {
    h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
}

fn drag(h: &mut Harness<'_, State>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    button(h, from, true, egui::PointerButton::Primary);
    h.step();
    for step in 1..=6 {
        h.hover_at(from + (to - from) * (step as f32 / 6.0));
        h.step();
    }
    button(h, to, false, egui::PointerButton::Primary);
    h.step();
    h.step();
}

fn click(h: &mut Harness<'_, State>, at: Pos2) {
    h.hover_at(at);
    button(h, at, true, egui::PointerButton::Primary);
    button(h, at, false, egui::PointerButton::Primary);
    h.step();
    h.step();
}

fn workspace(state: &State) -> Value {
    state.auto.read(|e| e.workspace(&e.active()).cloned().unwrap())
}

fn two_nodes() -> Value {
    json!({"version": 1, "vars": {}, "workspaces": [{"id": "w", "name": "Wiring", "enabled": true, "nodes": [
        {"id": "btn", "type": "manual", "x": -300, "y": -100, "fields": {"label": "Go"}},
        {"id": "show", "type": "show", "x": 100, "y": -100, "fields": {}}
    ], "wires": []}]})
}

#[test]
fn example_dark() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(make(dir.path(), None, false), true), "automation_example_dark");
}

#[test]
fn example_light() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(make(dir.path(), None, true), true), "automation_example_light");
}

#[test]
fn angled_wires_on_lines_with_coloured_headers() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), None, false);
    state.style = Style { wire: Wire::Angled, grid: Grid::Lines, node: Card::Header, pulse_text: true };
    photograph(&mut harness(state, true), "automation_header_dark");
}

#[test]
fn compact_nodes_with_straight_wires() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = make(dir.path(), None, false);
    state.style = Style { wire: Wire::Straight, grid: Grid::None, node: Card::Compact, pulse_text: false };
    photograph(&mut harness(state, true), "automation_compact_dark");
}

#[test]
fn two_nodes_added_at_one_place_are_both_to_be_seen() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), None, false), false);
    h.run();
    for _ in 0..2 {
        h.get_by_label("+ Add node").click();
        h.run();
        h.event(egui::Event::Text("wait".into()));
        h.run();
        h.key_press(egui::Key::Enter);
        h.run();
    }
    let ws = h.state().auto.read(|e| e.workspace(&e.active()).cloned().unwrap());
    let nodes = ws["nodes"].as_array().unwrap().clone();
    let places: Vec<(i64, i64)> = nodes
        .iter()
        .rev()
        .take(2)
        .map(|n| (n["x"].as_f64().unwrap() as i64, n["y"].as_f64().unwrap() as i64))
        .collect();
    assert_ne!(places[0], places[1]);
}

#[test]
fn a_wire_drawn_between_ports_reaches_the_engine_and_run_sends_a_pulse() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), Some(two_nodes()), false), false);
    h.run();
    // the Button's fire output (right edge, first row) onto the Show's input (left edge, first row)
    drag(&mut h, at(-300.0 + 260.0, -100.0 + 49.0), at(100.0, -100.0 + 49.0));
    let wires = workspace(h.state())["wires"].clone();
    assert_eq!(wires.as_array().unwrap().len(), 1, "{wires}");
    assert_eq!(wires[0]["src"], json!(["btn", "out:fire"]));
    assert_eq!(wires[0]["dst"], json!(["show", "in:in"]));
    // ▶ on the Button
    click(&mut h, at(-300.0 + 241.0, -100.0 + 16.0));
    assert!(wait_for(&mut h, |s| s.auto.read(|e| e.info("w", "show").is_some_and(|i| i.text == "(empty)"))));
}

#[test]
fn dragging_out_of_an_input_picks_its_wire_up_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut saved = two_nodes();
    saved["workspaces"][0]["wires"] =
        json!([{"id": "w1", "src": ["btn", "out:fire"], "dst": ["show", "in:in"]}]);
    let mut h = harness(make(dir.path(), Some(saved), false), false);
    h.run();
    // dropped on empty space far away: the wire is gone and the picker offers a node to plug it into
    drag(&mut h, at(100.0, -100.0 + 49.0), at(100.0, 250.0));
    assert!(workspace(h.state())["wires"].as_array().unwrap().is_empty());
    // words only Show's help has
    h.event(egui::Event::Text("wire carries".into()));
    h.step();
    h.key_press(Key::Enter);
    h.step();
    h.step();
    let ws = workspace(h.state());
    let nodes = ws["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 3, "{ws}");
    let new = doc::str_of(&nodes[2], "id");
    assert_eq!(ws["wires"][0]["src"], json!(["btn", "out:fire"]));
    assert_eq!(ws["wires"][0]["dst"], json!([new, "in:in"]));
}

#[test]
fn the_picker_adds_the_node_you_search_for_on_the_grid() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), Some(two_nodes()), false), false);
    h.run();
    let spot = at(261.0, 203.0);
    click(&mut h, spot);
    assert!(!h.state().page.picking());
    click(&mut h, spot);
    assert!(h.state().page.picking(), "a double-click on the open space opens the picker");
    h.event(egui::Event::Text("show a notification".into()));
    h.step();
    h.key_press(Key::Enter);
    h.step();
    let ws = workspace(h.state());
    let added = ws["nodes"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(added["type"], "notify");
    // snapped to the 8 px grid as Python's round() does it: 261 / 8 = 32.6 → 264, 203 / 8 = 25.4 → 200
    assert_eq!((added["x"].clone(), added["y"].clone()), (json!(264), json!(200)));
    assert_eq!(added["fields"]["title"], "Luminescent");
}

#[test]
fn moving_selecting_and_deleting_nodes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), Some(two_nodes()), false), false);
    h.run();
    // the Show's header, dragged 50 right and 30 down: it lands on the grid
    drag(&mut h, at(100.0 + 120.0, -100.0 + 16.0), at(100.0 + 170.0, -100.0 + 46.0));
    let ws = workspace(h.state());
    let show = doc::node_in(&ws, "show").unwrap();
    assert_eq!((show["x"].as_f64(), show["y"].as_f64()), (Some(152.0), Some(-72.0)));
    assert_eq!(h.state().page.selection(), ["show"]);
    h.key_press(Key::Escape);
    h.step();
    assert!(h.state().page.selection().is_empty());
    click(&mut h, at(-300.0 + 120.0, -100.0 + 16.0));
    assert_eq!(h.state().page.selection(), ["btn"]);
    h.key_press(Key::Delete);
    h.step();
    let ws = workspace(h.state());
    assert_eq!(ws["nodes"].as_array().unwrap().len(), 1);
    assert!(doc::node_in(&ws, "btn").is_none());
}

#[test]
fn the_wheel_zooms_around_the_mouse_and_f_fits() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), Some(two_nodes()), false), false);
    h.run();
    let spot = at(200.0, 100.0);
    h.hover_at(spot);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 1.0),
        modifiers: Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    h.step();
    let view = h.state().page.view();
    assert!((view.zoom - 1.15).abs() < 1e-4, "{view:?}");
    // the canvas point under the mouse stays under it
    let under = view.center + (spot - pos2(640.0, 400.0)) / view.zoom;
    assert!((under - pos2(200.0, 100.0)).length() < 0.01, "{under:?}");
    h.key_press(Key::F);
    h.step();
    let fitted = h.state().page.view();
    assert!(fitted.zoom <= 1.2 && fitted.zoom > 0.5, "{fitted:?}");
}

#[test]
fn the_editor_has_every_character_it_draws() {
    let dir = tempfile::tempdir().unwrap();
    let mut saved = two_nodes();
    saved["workspaces"][0]["nodes"] = json!([
        {"id": "at", "type": "at_time", "x": -300, "y": -100, "fields": {"time": "25:00"}},
        {"id": "s", "type": "show", "x": 100, "y": -100, "fields": {}}
    ]);
    let mut h = harness(make(dir.path(), Some(saved), false), true);
    // ⚠ in a status line, ▶ on the nodes, ⏎ once Show passes on more than one line
    h.state().auto.with(|e| e.run_node("w", "s", "one\ntwo"));
    assert!(wait_for(&mut h, |s| s.auto.read(|e| e.info("w", "s").is_some_and(|i| i.text == "one ⏎ two"))));
    assert!(wait_for(&mut h, |s| s
        .auto
        .read(|e| e.info("w", "at").is_some_and(|i| i.text.starts_with('⚠')))));
    h.run();
}

fn key(h: &mut Harness<'_, State>, key: Key, modifiers: Modifiers) {
    h.event(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
    h.event(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers });
    h.step();
}

#[test]
fn undo_and_redo_put_the_workspace_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), Some(two_nodes()), false), false);
    h.run();
    drag(&mut h, at(-300.0 + 260.0, -100.0 + 49.0), at(100.0, -100.0 + 49.0));
    click(&mut h, at(100.0 + 120.0, -100.0 + 16.0));
    key(&mut h, Key::Delete, Modifiers::NONE);
    let count = |h: &Harness<'_, State>| {
        let ws = workspace(h.state());
        (ws["nodes"].as_array().unwrap().len(), ws["wires"].as_array().unwrap().len())
    };
    assert_eq!(count(&h), (1, 0), "the Show went, and its wire with it");
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(count(&h), (2, 1));
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(count(&h), (2, 0), "the wire was the step before");
    key(&mut h, Key::Y, Modifiers::COMMAND);
    assert_eq!(count(&h), (2, 1));
    key(&mut h, Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(count(&h), (1, 0));
}

#[test]
fn duplicate_copies_nodes_with_the_wires_between_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut saved = two_nodes();
    saved["workspaces"][0]["wires"] =
        json!([{"id": "w1", "src": ["btn", "out:fire"], "dst": ["show", "in:in"]}]);
    let mut h = harness(make(dir.path(), Some(saved), false), false);
    h.run();
    key(&mut h, Key::A, Modifiers::COMMAND);
    key(&mut h, Key::D, Modifiers::COMMAND);
    let ws = workspace(h.state());
    let nodes = ws["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 4);
    assert_eq!((nodes[2]["x"].as_f64(), nodes[2]["y"].as_f64()), (Some(-260.0), Some(-60.0)));
    assert_ne!(nodes[2]["id"], "btn");
    let wires = ws["wires"].as_array().unwrap();
    assert_eq!(wires.len(), 2);
    assert_eq!(wires[1]["src"][0], nodes[2]["id"]);
    assert_eq!(wires[1]["dst"][0], nodes[3]["id"]);
    assert_eq!(h.state().page.selection().len(), 2, "the copies are selected");
}

/// A Repeat that fires every millisecond, through three wires: well over 1 000 pulses a second.
fn busy() -> Value {
    json!({"version": 1, "vars": {}, "workspaces": [{"id": "w", "name": "Busy", "enabled": true, "nodes": [
        {"id": "go", "type": "manual", "x": -500, "y": -100, "fields": {}},
        {"id": "rep", "type": "repeat", "x": -200, "y": -100, "fields": {"times": 100000, "gap": 0.001}},
        {"id": "a", "type": "show", "x": 150, "y": -200, "fields": {}},
        {"id": "b", "type": "show", "x": 150, "y": 0, "fields": {}}
    ], "wires": [
        {"id": "w0", "src": ["go", "out:fire"], "dst": ["rep", "in:in"]},
        {"id": "w1", "src": ["rep", "out:each"], "dst": ["a", "in:in"]},
        {"id": "w2", "src": ["a", "out:out"], "dst": ["b", "in:in"]}
    ]}]})
}

#[test]
fn pulses_glide_along_their_wires_without_hitching_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut config_ok = make(dir.path(), Some(busy()), false);
    config_ok.animate = true;
    // the safety stop would switch a workspace this busy off
    config_ok.auto.with(|e| {
        let mut c = e.config().clone();
        c.max_rate = 100_000;
        e.set_config(c);
    });
    let mut h = harness(config_ok, false);
    h.step();
    h.state().auto.with(|e| e.run_node("w", "go", ""));
    let mut frames = Vec::new();
    let mut most = 0;
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(2) {
        let t = Instant::now();
        h.step();
        frames.push(t.elapsed().as_secs_f64() * 1000.0);
        most = most.max(h.state().page.pulses_shown());
        // about 60 frames a second, as on screen
        std::thread::sleep(Duration::from_millis(16));
    }
    let count = h.state().auto.read(|e| e.info("w", "rep").map(|s| s.text).unwrap_or_default());
    frames.sort_by(f64::total_cmp);
    let p95 = frames[frames.len() * 95 / 100];
    let max = frames[frames.len() - 1];
    println!(
        "{} frames, p95 {p95:.2} ms, max {max:.2} ms, up to {most} pulses on screen, repeat at {count}",
        frames.len()
    );
    // the harness moves a quarter of a second each frame, so a dot lives two or three frames here
    // (fewer where a 16 ms sleep takes 30, as on Windows)
    assert!(most > if cfg!(windows) { 8 } else { 30 }, "pulses should be on screen, {most}");
    // a debug build without a GPU: a real frame budget is 16 ms, the work here must stay well under it
    assert!(p95 < 16.0, "p95 {p95:.2} ms");
}

#[test]
fn without_the_engine_the_page_offers_to_start_it() {
    use egui_kittest::kittest::Queryable;
    let mut page = AutomationUi::new();
    let mut h = Harness::builder().with_size([1000.0, 700.0]).build_ui(move |ui| {
        lum_ui::setup(ui.ctx(), Tokens::dark());
        let choices = |_: &str| Vec::new();
        let env = Env {
            choices: &choices,
            snap: 8.0,
            minimap: true,
            map_corner: egui::Align2::RIGHT_BOTTOM,
            tooltips: true,
            history: true,
            style: Style::default(),
            recent: &[],
            hints: lum_ui::dashboard::Hints::Shown,
        };
        let rect = ui.max_rect();
        page.page(ui, rect, &env);
        if page.take_out().start {
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("started"), true));
        }
    });
    h.run();
    h.get_by_label("Turn Automation on").click();
    h.run();
    assert!(h.ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("started"))).unwrap_or(false));
}

#[test]
fn moving_a_node_does_not_wind_a_counter_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut saved = two_nodes();
    saved["workspaces"][0]["nodes"].as_array_mut().unwrap().push(json!({
        "id": "count", "type": "counter", "x": -300, "y": 150, "fields": {}, "state": {"count": 5}
    }));
    let mut h = harness(make(dir.path(), Some(saved), false), false);
    h.run();
    h.state().auto.with(|e| e.run_node("w", "count", ""));
    let count = |s: &State| {
        s.auto.read(|e| doc::node_in(&e.doc()["workspaces"][0], "count").unwrap()["state"]["count"].clone())
    };
    assert!(wait_for(&mut h, |s| count(s) == 6), "it counted");
    drag(&mut h, at(100.0 + 120.0, -100.0 + 16.0), at(100.0 + 170.0, -100.0 + 46.0));
    h.run();
    assert_ne!(doc::node_in(&workspace(h.state()), "show").unwrap()["x"], 100, "the node moved");
    assert_eq!(count(h.state()), 6);
}

fn types(h: &Harness<'_, State>) -> Vec<String> {
    let ws = workspace(h.state());
    ws["nodes"].as_array().unwrap().iter().map(|n| n["type"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn a_category_of_the_right_click_menu_adds_its_last_entry() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), Some(two_nodes()), false), false);
    h.run();
    let empty = at(-500.0, -330.0);
    h.hover_at(empty);
    button(&mut h, empty, true, egui::PointerButton::Secondary);
    h.step();
    button(&mut h, empty, false, egui::PointerButton::Secondary);
    h.step();
    h.step();
    let category = h.get_by_label("Values & text").rect().center();
    h.hover_at(category);
    h.run();
    let last = lum_automation::spec::specs().nodes.iter().rfind(|t| t.category == "value").unwrap();
    let entry = h.get_by_label(&last.title).rect().center();
    // on the way there the pointer leaves the first menu
    h.hover_at(entry);
    h.step();
    click(&mut h, entry);
    h.run();
    assert_eq!(types(&h), ["manual", "show", last.id.as_str()]);
    assert!(h.query_by_label("Values & text").is_none(), "the menu went");
}

#[test]
fn cut_takes_the_nodes_along_and_duplicate_leaves_what_was_copied() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), Some(two_nodes()), false), false);
    h.run();
    click(&mut h, at(100.0 + 120.0, -100.0 + 16.0));
    h.event(egui::Event::Cut);
    h.step();
    assert_eq!(types(&h), ["manual"]);
    click(&mut h, at(-300.0 + 120.0, -100.0 + 16.0));
    key(&mut h, Key::D, Modifiers::COMMAND);
    assert_eq!(types(&h), ["manual", "manual"]);
    // the system's clipboard holds nothing: the page is told of the key all the same
    h.event(egui::Event::Paste(String::new()));
    h.step();
    assert_eq!(types(&h), ["manual", "manual", "show"]);
}

#[test]
fn keys_that_are_recorded_do_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let saved = json!({"version": 1, "vars": {}, "workspaces": [{"id": "w", "name": "Keys", "enabled": true,
        "nodes": [{"id": "k", "type": "keys", "x": -200, "y": -100, "fields": {}}], "wires": []}]});
    let mut h = harness(make(dir.path(), Some(saved), false), false);
    h.run();
    click(&mut h, at(-200.0 + 120.0, -100.0 + 16.0));
    let combo = |h: &Harness<'_, State>| workspace(h.state())["nodes"][0]["fields"]["combo"].clone();
    for (event, want) in [
        (None, "delete"),
        (Some(egui::Event::Paste("x".into())), "ctrl+v"),
        (Some(egui::Event::Copy), "ctrl+c"),
    ] {
        click(&mut h, at(-200.0 + 257.0, -100.0 + 97.0));
        h.run();
        match event {
            Some(event) => h.event(event),
            None => h.key_press(Key::Delete),
        }
        h.run();
        assert_eq!(combo(&h), want);
        assert_eq!(types(&h).len(), 1);
    }
    click(&mut h, at(-200.0 + 110.0, -100.0 + 97.0));
    key(&mut h, Key::A, Modifiers::COMMAND);
    h.event(egui::Event::Text("ctrl+alt+Delete".into()));
    h.run();
    assert_eq!(combo(&h), "ctrl+alt+delete");
}

#[test]
fn an_open_choice_says_choose_and_a_node_from_a_newer_version_is_kept() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let saved = json!({"version": 1, "vars": {}, "workspaces": [{"id": "w", "name": "New", "enabled": true,
        "nodes": [
            {"id": "t", "type": "theme", "x": -300, "y": -150, "fields": {"theme": ""}},
            {"id": "u", "type": "teleport", "x": 60, "y": -150, "fields": {"to": "Mars"}},
            {"id": "k", "type": "keys", "x": -300, "y": 80, "fields": {"combo": "ctrl+v"}},
            {"id": "c", "type": "set_clipboard", "x": 60, "y": 80, "fields": {}}
        ], "wires": []}]});
    let mut h = harness(make(dir.path(), Some(saved), false), true);
    h.run();
    photograph(&mut h, "automation_choices_dark");
    h.get_by_label("Unknown node: ⚠ teleport: from a newer version?");
    drag(&mut h, at(60.0 + 120.0, -150.0 + 16.0), at(60.0 + 160.0, -150.0 + 46.0));
    let ws = workspace(h.state());
    assert_eq!(ws["nodes"][1]["fields"]["to"], "Mars");
    assert_ne!(ws["nodes"][1]["x"], 60);
    h.run();
    assert_eq!(h.run_ok(), Some(1), "a page where nothing moves is not painted again");
}

fn node_of(h: &Harness<'_, State>, id: &str) -> Value {
    doc::node_in(&workspace(h.state()), id).cloned().unwrap()
}

fn place(h: &Harness<'_, State>, id: &str) -> (f64, f64) {
    let n = node_of(h, id);
    (n["x"].as_f64().unwrap(), n["y"].as_f64().unwrap())
}

fn right_click(h: &mut Harness<'_, State>, at: Pos2) {
    h.hover_at(at);
    button(h, at, true, egui::PointerButton::Secondary);
    h.step();
    button(h, at, false, egui::PointerButton::Secondary);
    h.step();
    h.step();
}

#[test]
fn an_empty_workspace_offers_recipes_and_a_deleted_one_comes_back() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let empty = json!({"version": 1, "vars": {}, "workspaces": [
        {"id": "w", "name": "Workspace", "enabled": true, "nodes": [], "wires": []}]});
    let mut h = harness(make(dir.path(), Some(empty), false), true);
    photograph(&mut h, "automation_empty_dark");
    h.get_by_label("Low battery warning").click();
    h.run();
    h.run();
    let ws = workspace(h.state());
    assert_eq!((ws["name"].as_str(), ws["enabled"].as_bool()), (Some("Low battery warning"), Some(false)));
    assert_eq!(ws["nodes"].as_array().unwrap().len(), 3);
    photograph(&mut h, "automation_recipe_dark");

    h.get_by_label("Workspaces").click();
    h.run();
    h.get_by_label("New from a recipe").hover();
    h.run();
    h.get_by_label("Break reminder").click();
    h.run();
    let wires = workspace(h.state())["wires"].clone();
    assert_eq!(wires.as_array().unwrap().len(), 3);
    h.get_by_label("Workspaces").click();
    h.run();
    h.get_by_label("Delete “Break reminder”…").click();
    h.run();
    h.get_by_label("Delete").click();
    h.run();
    assert_eq!(workspace(h.state())["name"], "Low battery warning");
    h.get_by_label("Workspaces").click();
    h.run();
    h.get_by_label("Restore deleted").hover();
    h.run();
    h.get_by_label("Break reminder").click();
    h.run();
    assert_eq!(workspace(h.state())["wires"], wires);
}

#[test]
fn the_history_lists_what_ran_and_sends_it_again() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let saved = json!({"version": 1, "vars": {}, "workspaces": [{"id": "w", "name": "Sums", "enabled": true, "nodes": [
        {"id": "btn", "type": "manual", "x": -560, "y": -100, "fields": {"label": "Go"}},
        {"id": "add", "type": "var_set", "x": -240, "y": -100, "title": "Add it up",
         "fields": {"name": "n", "mode": "add", "value": "{input}"}}
    ], "wires": [{"id": "w1", "src": ["btn", "out:fire"], "dst": ["add", "in:run"]}]}]});
    let state = make(dir.path(), Some(saved), false);
    // while the page is closed
    state.auto.with(|e| e.run_node("w", "btn", "2"));
    state.auto.with(|e| e.run_node("w", "btn", "two"));
    let mut h = harness(state, true);
    assert!(wait_for(&mut h, |s| s.auto.read(|e| e.history().entries().len() == 4)));
    h.run();
    h.get_by_label("History").click();
    h.run();
    h.get_by_label("Only failures").click();
    h.run();
    h.get_by_label("Add it up failed: not a number").click();
    h.run();
    assert_eq!(h.state().page.selection(), ["add"]);
    h.get_by_label("Only failures").click();
    h.run();
    h.get_by_label("Add it up done: 2").click();
    h.run();
    h.get_by_label("Send this input again").click();
    assert!(wait_for(&mut h, |s| s.auto.read(|e| e.get_var("n") == "4")));
    h.run();
    h.hover_at(pos2(300.0, 150.0));
    // the times of day would be in the picture
    if cfg!(target_os = "linux") {
        assert!(h.query_by_label("Add it up done: 4").is_some());
    }
    h.get_by_label("Clear").click();
    h.run();
    assert_eq!(h.state().auto.read(|e| e.history().entries().len()), 0);
}

#[test]
fn a_frame_moves_what_stands_in_it_and_every_step_can_be_undone() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let mut saved = two_nodes();
    saved["workspaces"][0]["frames"] =
        json!([{"id": "f", "x": -340, "y": -160, "w": 340, "h": 240, "title": "Start", "colour": "#5DBB74"}]);
    saved["workspaces"][0]["nodes"][1]["colour"] = json!("#A277E8");
    saved["workspaces"][0]["nodes"][1]["folded"] = json!(true);
    let mut h = harness(make(dir.path(), Some(saved), false), true);
    photograph(&mut h, "automation_frame_dark");
    drag(&mut h, at(-200.0, -146.0), at(-120.0, -66.0));
    let frame = |h: &Harness<'_, State>| workspace(h.state())["frames"][0].clone();
    assert_eq!((frame(&h)["x"].as_f64(), frame(&h)["y"].as_f64()), (Some(-256.0), Some(-80.0)));
    assert_eq!((place(&h, "btn"), place(&h, "show")), ((-216.0, -20.0), (100.0, -100.0)));
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!((frame(&h)["x"].as_f64(), place(&h, "btn")), (Some(-340.0), (-300.0, -100.0)));
    // its corner
    drag(&mut h, at(-6.0, 74.0), at(34.0, 114.0));
    assert_eq!(frame(&h)["w"].as_f64(), Some(372.0));
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(frame(&h)["w"].as_f64(), Some(340.0));
    right_click(&mut h, at(-200.0, -146.0));
    h.get_by_label("Delete the frame (its nodes stay)").click();
    h.run();
    assert!(workspace(h.state())["frames"].is_null(), "no key left behind for older versions to meet");
    assert_eq!(workspace(h.state())["nodes"].as_array().unwrap().len(), 2);
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(frame(&h)["title"], "Start");
}

#[test]
fn arrows_nudge_and_nodes_line_up() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path(), Some(two_nodes()), false), false);
    h.run();
    click(&mut h, at(-250.0, -84.0));
    key(&mut h, Key::ArrowRight, Modifiers::NONE);
    key(&mut h, Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(place(&h, "btn"), (-292.0, -60.0));
    key(&mut h, Key::Z, Modifiers::COMMAND);
    assert_eq!(place(&h, "btn"), (-300.0, -100.0), "one step for all of them");
    key(&mut h, Key::ArrowDown, Modifiers::SHIFT);
    key(&mut h, Key::A, Modifiers::COMMAND);
    right_click(&mut h, at(150.0, -84.0));
    h.get_by_label("Line up").hover();
    h.run();
    h.get_by_label("Top edges").click();
    h.run();
    assert_eq!((place(&h, "btn").1, place(&h, "show").1), (-100.0, -100.0));
}

#[test]
fn find_brings_a_node_to_the_middle_and_a_tap_of_space_adds_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut saved = two_nodes();
    saved["workspaces"][0]["nodes"][1]["x"] = json!(4000);
    let mut h = harness(make(dir.path(), Some(saved), false), false);
    h.run();
    key(&mut h, Key::F, Modifiers::COMMAND);
    h.run();
    h.event(egui::Event::Text("show".into()));
    h.run();
    assert_eq!(h.state().page.selection(), ["show"]);
    assert!((h.state().page.view().center.x - 4130.0).abs() < 1.0);
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.run();
    h.hover_at(at(0.0, 0.0));
    for pressed in [true, false] {
        h.event(egui::Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    assert!(h.state().page.picking());
}
