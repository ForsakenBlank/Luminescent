//! The Dashboard on the overlay: pictures in Dark and Light, and checks of dragging, folding, selecting,
//! tidying up, searching, the menus and the item dialog. Pictures are compared on Linux only, like `snapshots.rs`.

#![allow(clippy::unwrap_used)]

use std::time::Instant;

use egui::{Key, Modifiers, Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_core::dashboard::DashboardStore;
use lum_ui::dashboard::{BoxLook, DashboardUi, Env, Hints, Out as DashOut, Toolbar, WidgetData};
use lum_ui::overlay::{ChromeData, Config, MainOverlay, PageFrame, PageSlot, pages};
use lum_ui::themes::demo::{Demo, Look};
use lum_ui::window::Screen;
use serde_json::Map;

const SIZE: [f32; 2] = [1600.0, 1000.0];

struct State {
    overlay: MainOverlay,
    config: Config,
    demo: Demo,
    store: DashboardStore,
    ui: DashboardUi,
    outs: Vec<DashOut>,
    running: Vec<String>,
    snap: i64,
    guides: bool,
    single_click: bool,
    hints: Hints,
    toolbar: Toolbar,
    look: BoxLook,
}

fn data() -> WidgetData {
    let line = |icon: &str, text: &str| (icon.to_owned(), text.to_owned());
    WidgetData {
        time: "14:30".into(),
        date: "MONDAY 23 NOVEMBER".into(),
        today: jiff::civil::date(2026, 11, 23),
        timers: vec![line("⏱", "Focus: 12:30 left")],
        upcoming: vec![line("⏰", "17:00  Stretch"), line("📅", "Tue 09:30  Stand-up with the whole team")],
        system: vec![("CPU", 12.0), ("GPU", 64.0), ("RAM", 41.0)],
    }
}

fn wall() -> String {
    // it goes into JSON text, where a Windows path's \ would start an escape
    format!("{}/../../fixtures/lumtheme/wall.png", env!("CARGO_MANIFEST_DIR")).replace('\\', "/")
}

fn layout() -> String {
    let wall = wall();
    format!(
        r#"{{"layout": 3, "active": "main", "boards": [{{"id": "main", "name": "Main", "tabs": [
  {{"id": "apps", "title": "Apps", "x": 96, "y": 232, "items": [
     {{"id": "ff", "name": "Firefox", "path": "/usr/bin/firefox", "args": "--private-window", "hotkey": "ctrl+alt+f"}},
     {{"id": "h1", "kind": "heading", "name": "Work"}},
     {{"id": "code", "name": "Editor", "path": "code", "admin": true}},
     {{"id": "sep", "kind": "separator"}},
     {{"id": "grp", "kind": "group", "name": "Morning", "group": ["ff", "code"]}},
     {{"id": "url", "name": "Luminescent", "path": "https://example.org"}}]}},
  {{"id": "games", "title": "Games", "x": 392, "y": 232, "items": [
     {{"id": "g1", "name": "Chess", "path": "~/Games/chess"}}, {{"id": "g2", "name": "Cards", "path": "~/Games/cards"}}]}},
  {{"id": "empty", "title": "Empty", "x": 688, "y": 232, "collapsed": false, "items": []}},
  {{"id": "page", "kind": "page", "page": "themes", "title": "Themes", "x": 96, "y": 560, "w": 720, "h": 300}},
  {{"id": "pic", "kind": "picture", "title": "Wall", "path": "{wall}", "x": 1100, "y": 232, "w": 300, "h": 200}}
]}}]}}"#
    )
}

fn many(boxes: usize, per_box: usize) -> String {
    let tabs: Vec<String> = (0..boxes)
        .map(|b| {
            let items: Vec<String> = (0..per_box)
                .map(|i| format!(r#"{{"id": "i{b}_{i}", "name": "Item {b} {i}", "path": "~/x{b}_{i}"}}"#))
                .collect();
            format!(
                r#"{{"id": "t{b}", "title": "Box {b}", "x": {}, "y": {}, "items": [{}]}}"#,
                96 + (b % 5) * 300,
                140 + (b / 5) * 140,
                items.join(",")
            )
        })
        .collect();
    format!(
        r#"{{"layout": 3, "active": "main", "boards": [{{"id": "main", "name": "Main", "tabs": [{}]}}]}}"#,
        tabs.join(",")
    )
}

fn harness(dir: &tempfile::TempDir, look: Look, json: &str) -> Harness<'static, State> {
    build(dir, look, json, false)
}

fn shot_harness(dir: &tempfile::TempDir, look: Look, json: &str) -> Harness<'static, State> {
    build(dir, look, json, true)
}

fn build(dir: &tempfile::TempDir, look: Look, json: &str, render: bool) -> Harness<'static, State> {
    let path = dir.path().join("dashboard.json");
    std::fs::write(&path, json).unwrap();
    let mut overlay = MainOverlay::default();
    overlay.open(
        "dashboard",
        vec![Screen::new("screen", Rect::from_min_size(pos2(0.0, 0.0), vec2(SIZE[0], SIZE[1])))],
        0,
    );
    let state = State {
        overlay,
        config: Config::default(),
        demo: Demo::new(dir.path(), look),
        store: DashboardStore::load(&path, &[], &Map::new()),
        ui: DashboardUi::default(),
        outs: Vec::new(),
        running: vec!["code".into()],
        snap: 8,
        guides: true,
        single_click: false,
        hints: Hints::Shown,
        toolbar: Toolbar::default(),
        look: BoxLook::default(),
    };
    let builder = Harness::builder().with_size(SIZE).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let harness = builder.build_ui_state(
        |ui, state: &mut State| {
            let ctx = ui.ctx().clone();
            state.demo.ready(&ctx);
            let State {
                overlay,
                config,
                demo,
                store,
                ui: dash,
                outs,
                running,
                snap,
                guides,
                single_click,
                hints,
                toolbar,
                look,
            } = state;
            let is_running = |id: &str| running.iter().any(|r| r == id);
            let owner = |_: &str| None::<String>;
            let env = Env {
                snap: *snap,
                tidy_style: "columns",
                tidy_order: "position",
                show_icons: false,
                safe_mode: false,
                is_running: &is_running,
                key_owner: &owner,
                tools: &[],
                guides: *guides,
                single_click: *single_click,
                run_stats: &|id| (id == "code").then(|| "Run 12 times, last Tue 14:30".to_owned()),
                hints: *hints,
                toolbar: *toolbar,
                undo_steps: 50,
                app_picker: true,
                lock_screen: false,
                look: *look,
                widgets: &data(),
            };
            let mut page = |ui: &mut egui::Ui, slot: &PageSlot<'_>| {
                let mut sub = |ui: &mut egui::Ui, key: &str, rect: Rect| {
                    if key == "themes" {
                        demo.page(ui, rect);
                    } else {
                        pages::placeholder(ui, key);
                    }
                    PageFrame::default()
                };
                dash.show(ui, slot, store, &env, &mut sub)
            };
            let data = ChromeData {
                time: "14:30".into(),
                date: "MONDAY 23 NOVEMBER".into(),
                hour: 14,
                ..Default::default()
            };
            overlay.show(&ctx, config, &data, &mut page);
            outs.push(dash.take_out());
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
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(400);
        harness.snapshot_options(name, &options);
    }
}

fn press(h: &mut Harness<'_, State>, at: Pos2, mods: Modifiers) {
    h.hover_at(at);
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: mods,
    });
}

fn release(h: &mut Harness<'_, State>, at: Pos2, mods: Modifiers) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: mods,
    });
}

fn click(h: &mut Harness<'_, State>, at: Pos2) {
    press(h, at, Modifiers::NONE);
    release(h, at, Modifiers::NONE);
    h.run();
}

fn right_click(h: &mut Harness<'_, State>, at: Pos2) {
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
}

/// Drags in steps, running a frame between them like a real mouse.
fn drag(h: &mut Harness<'_, State>, from: Pos2, to: Pos2) {
    press(h, from, Modifiers::NONE);
    h.step();
    for step in 1..=6 {
        let at = from + (to - from) * (step as f32 / 6.0);
        h.hover_at(at);
        // a drag asks for a frame after every move, so it never settles: `run` would fail
        h.step();
    }
    release(h, to, Modifiers::NONE);
    h.run();
    h.run();
}

fn tab_xy(h: &Harness<'_, State>, id: &str) -> (i64, i64) {
    let t = h.state().store.tab(id).unwrap();
    (t.x(), t.y())
}

#[test]
fn dashboard_dark() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut shot_harness(&dir, Look::Dark, &layout()), "dashboard_dark");
}

#[test]
fn dashboard_light() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut shot_harness(&dir, Look::Light, &layout()), "dashboard_light");
}

#[test]
fn an_empty_dashboard_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = shot_harness(
        &dir,
        Look::Dark,
        r#"{"layout": 3, "boards": [{"id": "main", "name": "Main", "tabs": []}]}"#,
    );
    photograph(&mut h, "dashboard_empty");
    h.get_by_label("Widgets").click();
    h.run();
    h.run();
    assert!(h.query_by_label_contains("This dashboard is empty").is_none(), "it has boxes now");
    photograph(&mut h, "dashboard_widgets");
}

#[test]
fn boxes_have_looks_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let items = r#"[{"id": "ID1", "name": "Firefox", "path": "firefox"}, {"id": "ID2", "name": "Files", "path": "nautilus",
        "hotkey": "ctrl+alt+f"}, {"id": "ID3", "name": "Visual Studio Code", "path": "code"}, {"id": "ID4", "kind":
        "heading", "name": "Games"}, {"id": "ID5", "name": "Steam", "path": "steam"}]"#;
    let tab = |id: &str, x: i64, y: i64, look: &str| {
        let items = items.replace("ID", id);
        format!(
            r#"{{"id": "{id}", "kind": "items", "title": "Apps {id}", "x": {x}, "y": {y}, "w": 288, "items": {items}{look}}}"#
        )
    };
    let tabs = [
        tab("a", 40, 220, ""),
        tab("b", 344, 220, r##", "view": "icons", "accent": "#E5484D", "icon": "Gamepad""##),
        tab("c", 648, 220, r##", "view": "tiles", "header": "filled", "accent": "#30A46C""##),
        tab("d", 952, 220, r#", "header": "none", "solid": 0.45"#),
        r#"{"id": "clock", "kind": "widget", "widget": "clock", "x": 40, "y": 560, "w": 420, "h": 160, "items": []}"#
            .to_owned(),
        r#"{"id": "power", "kind": "widget", "widget": "power", "x": 480, "y": 560, "title": "Power", "w": 296, "h": 72, "header": "bar",
            "items": []}"#
            .to_owned(),
    ];
    let json = format!(
        r#"{{"layout": 3, "boards": [{{"id": "main", "name": "Main", "tabs": [{}]}}]}}"#,
        tabs.join(",")
    );
    let mut h = shot_harness(&dir, Look::Dark, &json);
    photograph(&mut h, "dashboard_box_looks");
}

#[cfg(unix)]
#[test]
fn script_boxes_show_what_is_printed_and_ask_when_they_came_from_someone_else() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("clicked");
    let boxes = [
        ("a", 40, "text", "printf 'one\\\\ntwo\\\\n'", ""),
        ("b", 344, "number", "printf '42\\\\nupdates'", ""),
        ("c", 648, "bar", "echo 64", ""),
        ("d", 952, "json", "cat $LUM_TEST_JSON", ""),
    ];
    let json_file = dir.path().join("json");
    std::fs::write(
        &json_file,
        r##"{"text": "21°", "sub": "Sunny", "icon": "☀", "colour": "#ffcc00", "percent": 60}"##,
    )
    .unwrap();
    let mut tabs: Vec<String> = boxes
        .iter()
        .map(|(id, x, shows, command, _)| {
            let command = command.replace("$LUM_TEST_JSON", &json_file.to_string_lossy());
            let click = if *id == "b" { format!("touch {}", marker.display()) } else { String::new() };
            format!(
                r#"{{"id": "{id}", "kind": "widget", "widget": "script", "title": "Box {id}", "x": {x}, "y": 220, "w": 288,
                    "h": 100, "items": [], "script": {{"command": "{command}", "shows": "{shows}", "every": 0,
                    "click": "{click}"}}}}"#
            )
        })
        .collect();
    let bad = |id: &str, x: i64, more: &str| {
        format!(
            r#"{{"id": "{id}", "kind": "widget", "widget": "script", "title": "Box {id}", "x": {x}, "y": 400, "w": 288, "h": 100,
                "items": [] {more}}}"#
        )
    };
    tabs.push(bad("e", 40, r#", "script": {"command": "no-such-program-anywhere"}"#));
    tabs.push(bad("f", 344, r#", "script": {"command": "true /tmp/never", "ask": true}"#));
    tabs.push(bad("g", 648, ""));
    let json = format!(
        r#"{{"layout": 3, "boards": [{{"id": "main", "name": "Main", "tabs": [{}]}}]}}"#,
        tabs.join(",")
    );
    let mut h = shot_harness(&dir, Look::Dark, &json);
    let start = std::time::Instant::now();
    while h.query_by_label("Running…").is_some() || h.query_by_label("Sunny").is_none() {
        assert!(start.elapsed().as_secs() < 20, "they never answered");
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
    for text in ["one\ntwo", "42", "updates", "64%", "21°"] {
        assert!(h.query_by_label(text).is_some(), "{text:?} is missing");
    }
    assert!(h.query_by_label_contains("not found").is_some());
    photograph(&mut h, "dashboard_script_boxes");

    h.query_all_by_label("Box b").last().unwrap().click();
    h.run();
    while !marker.exists() {
        assert!(start.elapsed().as_secs() < 20, "the click ran nothing");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!std::path::Path::new("/tmp/never").exists(), "it ran without being asked");
    h.get_by_label("Look at it…").click();
    h.run();
    h.query_all_by_label("Command").last().unwrap().focus();
    h.run();
    h.get_by_label("Save").click();
    h.run();
    assert!(h.query_by_label("Look at it…").is_none(), "it is allowed now");
}

#[test]
fn shutting_down_takes_two_clicks() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{"layout": 3, "boards": [{"id": "main", "name": "Main", "tabs": [
        {"id": "p", "kind": "widget", "widget": "power", "x": 400, "y": 300, "w": 400, "h": 72, "items": []}]}]}"#;
    let mut h = harness(&dir, Look::Dark, json);
    h.run();
    let press = |h: &mut Harness<'_, State>, name: &str| {
        h.get_by_label(name).click();
        h.step();
        h.step();
    };
    let asked = |h: &Harness<'_, State>| h.state().outs.iter().rev().find_map(|o| o.power);
    press(&mut h, "Shut down");
    assert_eq!(asked(&h), None);
    press(&mut h, "Shut down now");
    assert_eq!(asked(&h), Some("shutdown"));
    press(&mut h, "Lock");
    assert_eq!(asked(&h), Some("lock"), "that one can not lose anything");
}

#[test]
fn it_is_quiet_once_it_is_up() {
    // `run` fails when something asks for a frame every frame
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
}

#[test]
fn the_grabbed_box_follows_the_mouse_exactly_from_the_first_frame() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.state_mut().snap = 0;
    h.state_mut().guides = false;
    h.run();
    h.run();
    let from = pos2(500.0, 249.0);
    press(&mut h, from, Modifiers::NONE);
    h.step();
    for step in 1..=10 {
        h.hover_at(from + vec2(10.0 * step as f32, 0.0));
        h.step();
        if let Some(at) = h.state().ui.dragged_to("games") {
            assert_eq!(at, (392 + 10 * step, 232), "frame {step}");
        } else {
            // egui starts a drag once the mouse has moved a few pixels
            assert!(step <= 1, "no drag after {step} moves");
        }
    }
    release(&mut h, from + vec2(100.0, 0.0), Modifiers::NONE);
    h.run();
    assert_eq!(tab_xy(&h, "games"), (492, 232));
}

/// Every frame of a drag and of the drop, as drawn: the owner saw a dropped box flick back to where it came from.
#[test]
fn a_dropped_box_is_never_drawn_anywhere_but_under_the_mouse() {
    for guides in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(&dir, Look::Dark, &layout());
        h.state_mut().snap = 0;
        h.state_mut().guides = guides;
        h.run();
        h.run();
        let from = pos2(500.0, 249.0);
        let start = h.state().ui.drawn_at("games").unwrap().1.min;
        press(&mut h, from, Modifiers::NONE);
        h.step();
        let near = if guides { 6.5 } else { 0.5 };
        let mut last = start;
        for step in 1..=12 {
            let by = vec2(11.0 * step as f32, 23.0 * step as f32);
            h.hover_at(from + by);
            h.step();
            last = h.state().ui.drawn_at("games").unwrap().1.min;
            if step > 1 {
                assert!((last - (start + by)).length() <= near * 1.5, "frame {step}: drawn at {last}");
            }
        }
        release(&mut h, from + vec2(132.0, 276.0), Modifiers::NONE);
        for frame in 0..4 {
            h.step();
            let at = h.state().ui.drawn_at("games").unwrap().1.min;
            assert_eq!(at, last, "guides {guides}: frame {frame} after letting go");
        }
        let (x, y) = tab_xy(&h, "games");
        assert_eq!(pos2(x as f32, y as f32), last, "saved where it was drawn");
    }
}

#[test]
fn with_the_grid_off_a_box_lines_up_with_its_neighbour_unless_alt_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.state_mut().snap = 0;
    h.run();
    h.run();
    // Games ends at x 656 and Empty starts at 688: 29 px to the right leaves a 3 px gap, which the guide closes
    drag(&mut h, pos2(500.0, 249.0), pos2(529.0, 249.0));
    let (x, _) = tab_xy(&h, "games");
    let games_w = 656 - 392;
    assert_eq!(x + games_w, 688, "the right edge was pulled to the neighbour's left edge");

    let mut h = harness(&tempfile::tempdir().unwrap(), Look::Dark, &layout());
    h.state_mut().snap = 0;
    h.run();
    h.run();
    press(&mut h, pos2(500.0, 249.0), Modifiers::NONE);
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    for step in 1..=6 {
        h.hover_at(pos2(500.0 + 29.0 * step as f32 / 6.0, 249.0));
        h.step();
    }
    release(&mut h, pos2(529.0, 249.0), Modifiers::ALT);
    h.run();
    assert_eq!(tab_xy(&h, "games"), (421, 232), "Alt places it freely");
}

#[test]
fn shift_keeps_a_move_on_one_axis_and_the_arrows_nudge() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.state_mut().snap = 0;
    h.run();
    h.run();
    press(&mut h, pos2(500.0, 249.0), Modifiers::NONE);
    h.step();
    // the drag starts without Shift (Shift on a header picks boxes), then Shift is held
    h.hover_at(pos2(505.0, 260.0));
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    for step in 1..=6 {
        h.hover_at(pos2(500.0 + 80.0 * step as f32 / 6.0, 249.0 + 300.0 * step as f32 / 6.0));
        h.step();
    }
    release(&mut h, pos2(580.0, 549.0), Modifiers::SHIFT);
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run();
    let (x, y) = tab_xy(&h, "games");
    assert_eq!(x, 392, "mostly down, so it only went down");
    assert!(y > 232);

    h.key_press_modifiers(Modifiers::CTRL, Key::A);
    h.run();
    let before = tab_xy(&h, "apps");
    h.key_press(Key::ArrowRight);
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    h.run();
    assert_eq!(tab_xy(&h, "apps"), (before.0 + 1, before.1 + 1), "grid 0 nudges by a pixel either way");
}

#[test]
fn a_header_drags_its_box_onto_the_snap_grid() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    h.run();
    // the Games header: x 392..656, y 232..266
    drag(&mut h, pos2(500.0, 249.0), pos2(500.0 + 53.0, 249.0 + 29.0));
    assert_eq!(tab_xy(&h, "games"), (448, 264), "53 and 29 px snapped to the 8 px grid");
}

#[test]
fn snap_off_moves_pixel_by_pixel_and_a_lock_stops_the_drag() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.state_mut().snap = 0;
    h.state_mut().guides = false;
    h.run();
    drag(&mut h, pos2(500.0, 249.0), pos2(537.0, 261.0));
    assert_eq!(tab_xy(&h, "games"), (429, 244));
    h.state_mut().store.set_locked(true);
    h.run();
    drag(&mut h, pos2(540.0, 261.0), pos2(700.0, 400.0));
    assert_eq!(tab_xy(&h, "games"), (429, 244), "locked");
}

#[test]
fn a_click_on_a_header_folds_the_box() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    click(&mut h, pos2(500.0, 249.0));
    h.run();
    assert!(h.state().store.tab("games").unwrap().collapsed());
    click(&mut h, pos2(500.0, 249.0));
    h.run();
    assert!(!h.state().store.tab("games").unwrap().collapsed());
}

#[test]
fn double_clicking_a_row_runs_it_and_hides_the_overlay_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    // both clicks in one frame, so they count as a double click
    h.get_by_label("Chess").click();
    h.get_by_label("Chess").click();
    h.run();
    let runs: Vec<_> = h.state().outs.iter().flat_map(|o| o.run.clone()).collect();
    assert_eq!(runs, [("g1".to_owned(), None)]);
    assert!(h.state().outs.iter().any(|o| o.hide_overlay));
}

#[test]
fn an_item_runs_with_the_keyboard_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    let ran = |h: &Harness<'_, State>| -> Vec<String> {
        h.state().outs.iter().flat_map(|o| o.run.iter().map(|(id, _)| id.clone())).collect()
    };
    let focused = |h: &Harness<'_, State>, name: &str| h.get_by_label(name).is_focused();
    h.key_press(Key::ArrowDown);
    h.run();
    assert!(focused(&h, "Firefox"), "an arrow goes to the first item");
    h.key_press(Key::ArrowDown);
    h.run();
    h.run();
    assert!(!focused(&h, "Firefox"), "and on from there");
    h.key_press(Key::ArrowUp);
    h.run();
    h.run();
    assert!(ran(&h).is_empty());
    h.key_press(Key::Menu);
    h.run();
    assert!(h.query_by_label("Edit…").is_some(), "the menu key opens its menu");
    h.key_press(Key::Escape);
    h.run();
    h.get_by_label("Firefox").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(ran(&h).len(), 1);
}

#[test]
fn one_click_runs_an_item_only_when_it_is_wanted() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    let at = h.get_by_label("Firefox").rect().center();
    click(&mut h, at);
    h.run();
    assert!(h.state().outs.iter().all(|o| o.run.is_empty()));
    let mut h = harness(&dir, Look::Dark, &layout());
    h.state_mut().single_click = true;
    h.run();
    click(&mut h, at);
    h.run();
    assert_eq!(h.state().outs.iter().map(|o| o.run.len()).sum::<usize>(), 1);
}

#[test]
fn a_box_that_comes_later_fades_in_and_the_first_ones_do_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    lum_ui::Motion::default().install(&h.ctx);
    h.run();
    let steps = |h: &mut Harness<'_, State>| h.run();
    assert!(steps(&mut h) <= 2, "nothing moves");
    let screen = h.state().ui.drawn_at("page").map(|(s, _)| s.to_owned()).unwrap();
    assert!(!screen.is_empty());
    h.state_mut().store.add_tab("Later", 900, 500, "", "");
    assert!(steps(&mut h) > 2, "the new one fades in");
    // hiding forgets the selection
    h.key_press_modifiers(Modifiers::CTRL, Key::A);
    h.run();
    h.state_mut().ui.hidden();
    h.key_press(Key::Delete);
    h.run();
    assert!(h.query_by_label_contains("Delete 3").is_none());
}

#[test]
fn the_toolbar_tips_can_be_folded_or_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    assert!(h.query_by_label_contains("Drag headers").is_some());
    h.state_mut().hints = Hints::Never;
    h.run();
    assert!(h.query_by_label_contains("Drag headers").is_none());
}

#[test]
fn a_selection_band_picks_the_boxes_it_touches_and_delete_asks_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    h.run();
    drag(&mut h, pos2(60.0, 200.0), pos2(700.0, 280.0));
    h.key_press_modifiers(Modifiers::NONE, Key::Delete);
    h.run();
    h.run();
    h.get_by_label_contains("Delete 3 box(es)");
}

#[test]
fn tidy_up_lines_the_boxes_up_and_undo_puts_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    let before = tab_xy(&h, "games");
    h.get_by_label("Tidy up").click();
    h.run();
    h.run();
    assert_ne!(tab_xy(&h, "games"), before);
    h.get_by_label_contains("Undo").click();
    h.run();
    h.run();
    assert_eq!(tab_xy(&h, "games"), before);
}

#[test]
fn tidying_beside_a_bar_on_the_left_puts_back_exactly_and_does_not_drift() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    let mut screen = Screen::new("screen", Rect::from_min_size(pos2(0.0, 0.0), vec2(SIZE[0], SIZE[1])));
    screen.work.min.x += 60.0;
    screen.work.max.x -= 10.0;
    h.state_mut().overlay.open("dashboard", vec![screen], 0);
    h.run();
    let before = tab_xy(&h, "games");
    h.get_by_label("Tidy up").click();
    h.run();
    h.run();
    let tidied = tab_xy(&h, "games");
    assert_ne!(tidied, before);
    h.get_by_label("Tidy up").click();
    h.run();
    h.run();
    assert_eq!(tab_xy(&h, "games"), tidied, "a second time changes nothing");
    h.get_by_label_contains("Undo").click();
    h.run();
    h.run();
    assert_eq!(tab_xy(&h, "games"), before, "and is nothing to undo");

    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    let mut screen = Screen::new("screen", Rect::from_min_size(pos2(0.0, 0.0), vec2(SIZE[0], SIZE[1])));
    screen.work.min.x += 60.0;
    h.state_mut().overlay.open("dashboard", vec![screen], 0);
    h.run();
    h.get_by_label("Tidy up").click();
    h.run();
    h.run();
    h.get_by_label_contains("Undo").click();
    h.run();
    h.run();
    assert_eq!(tab_xy(&h, "games"), before, "Undo puts it back to the pixel");
}

#[test]
fn ctrl_z_brings_back_a_box_with_its_items_and_ctrl_shift_z_takes_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    h.run();
    h.key_press_modifiers(Modifiers::CTRL, Key::A);
    h.run();
    h.key_press(Key::Delete);
    h.run();
    h.get_by_label("Remove").click();
    h.run();
    let there = |h: &Harness<'_, State>| h.state().store.tab("games").map(|t| t.items().count());
    assert_eq!(there(&h), None);
    h.get_by_label_contains("Undo");
    h.key_press_modifiers(Modifiers::CTRL, Key::Z);
    h.run();
    assert_eq!(there(&h), Some(2));
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::Z);
    h.run();
    assert_eq!(there(&h), None);
}

#[test]
fn boxes_keep_clear_of_the_toolbar_on_every_edge() {
    use lum_ui::overlay::nav::Side;
    for side in [Side::Top, Side::Left, Side::Right, Side::Bottom] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(&dir, Look::Dark, &many(12, 6));
        h.state_mut().toolbar.side = side;
        h.run();
        h.get_by_label("Tidy up").click();
        h.run();
        h.run();
        let bar = h.get_by_label("+ Add").rect().union(h.get_by_label("Find an item").rect());
        for b in 0..12 {
            let (_, drawn) = h.state().ui.drawn_at(&format!("t{b}")).unwrap();
            assert!(!drawn.intersects(bar), "{side:?}: box {b} {drawn:?} lies on the toolbar {bar:?}");
        }
    }
}

#[test]
fn a_hidden_toolbar_comes_when_the_mouse_is_at_its_edge() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.state_mut().toolbar.hides = true;
    h.run();
    assert!(h.query_by_label("Tidy up").is_none());
    h.hover_at(pos2(SIZE[0] / 2.0, SIZE[1] - 6.0));
    h.run();
    let tidy = h.get_by_label("Tidy up").rect().center();
    h.hover_at(tidy);
    h.run();
    h.get_by_label("Tidy up");
    h.hover_at(pos2(60.0, 500.0));
    h.run();
    assert!(h.query_by_label("Tidy up").is_none());
}

#[test]
fn the_toolbar_on_the_left() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = shot_harness(&dir, Look::Dark, &many(6, 4));
    h.state_mut().toolbar.side = lum_ui::overlay::nav::Side::Left;
    h.run();
    h.get_by_label("Tidy up").click();
    photograph(&mut h, "dashboard_toolbar_left_dark");
}

#[test]
fn the_app_list_ticks_several() {
    use lum_ui::dashboard::app_picker::{App, AppPicker, Picked};
    let names = ["Dolphin", "Firefox", "GIMP", "kitty", "Spotify", "Steam"];
    let apps: Vec<App> = names.map(|n| (n.to_owned(), format!("/apps/{n}.desktop"))).to_vec();
    let mut picker = AppPicker::with(Some(apps), true);
    let picked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = picked.clone();
    let mut ready = false;
    let builder = Harness::builder().with_size([560.0, 660.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut h = builder.build_ui(move |ui| {
        if !std::mem::replace(&mut ready, true) {
            lum_ui::setup(ui.ctx(), lum_ui::Tokens::dark());
            return;
        }
        if let Picked::Apps(apps) = picker.show(ui.ctx()) {
            *seen.borrow_mut() = apps.into_iter().map(|(name, _)| name).collect::<Vec<String>>();
        }
    });
    // the first frame of a dialog only measures it
    h.run();
    h.run();
    h.get_by_label("Firefox").click();
    h.run();
    h.get_by_label("Steam").click();
    h.run();
    if cfg!(target_os = "linux") {
        h.snapshot_options(
            "dashboard_app_picker_dark",
            &SnapshotOptions::new().threshold(1.5).max_failed_pixels(400),
        );
    }
    h.get_by_label("Add 2 apps").click();
    h.run();
    assert_eq!(*picked.borrow(), ["Firefox", "Steam"]);
}

#[test]
fn the_search_box_runs_the_first_match() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    h.get_by_label("Find an item").focus();
    h.run();
    h.get_by_label("Find an item").type_text("chess");
    h.run();
    h.key_press(Key::Enter);
    h.run();
    h.run();
    let runs: Vec<_> = h.state().outs.iter().flat_map(|o| o.run.clone()).collect();
    assert_eq!(runs, [("g1".to_owned(), None)], "Enter runs the first match");
}

#[test]
fn dragging_a_row_onto_another_box_moves_the_item() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    h.run();
    // the Chess row of Games, dropped on the empty box
    drag(&mut h, pos2(500.0, 232.0 + 34.0 + 4.0 + 16.0), pos2(780.0, 232.0 + 60.0));
    let empty: Vec<String> =
        h.state().store.tab("empty").unwrap().items().map(|i| i.name().to_owned()).collect();
    assert_eq!(empty, ["Chess"]);
}

#[test]
fn the_row_menu_opens_the_item_dialog_and_saving_renames() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    right_click(&mut h, pos2(500.0, 232.0 + 34.0 + 4.0 + 16.0));
    h.run();
    h.get_by_label("Edit…").click();
    h.run();
    h.run();
    let name = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Name");
    name.focus();
    h.run();
    h.event(egui::Event::Text(" 2".into()));
    h.run();
    h.get_by_label("Save").click();
    h.run();
    h.run();
    assert_eq!(h.state().store.find_item("g1").unwrap().1.name(), "Chess 2");
}

#[test]
fn dragging_thirty_boxes_with_three_hundred_items_stays_smooth() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &many(30, 10));
    h.run();
    h.run();
    let start = Instant::now();
    let frames = 60;
    press(&mut h, pos2(150.0, 150.0), Modifiers::NONE);
    h.run();
    for step in 0..frames {
        h.hover_at(pos2(150.0 + step as f32 * 3.0, 150.0 + step as f32 * 2.0));
        h.step();
    }
    release(&mut h, pos2(330.0, 270.0), Modifiers::NONE);
    h.run();
    let per_frame = start.elapsed().as_secs_f64() * 1000.0 / f64::from(frames);
    println!("dragging 30 boxes with 300 items: {per_frame:.2} ms a frame");
    let limit = if cfg!(debug_assertions) { 120.0 } else { 16.0 };
    assert!(per_frame < limit, "{per_frame:.2} ms a frame");
}

mod two_screens {
    use super::*;
    use egui::UiBuilder;

    struct Two {
        store: DashboardStore,
        ui: DashboardUi,
        screens: Vec<Screen>,
        ready: bool,
    }

    /// Screen A is the left half of the window and DP-2 the right half, like two monitors side by side.
    fn harness(dir: &tempfile::TempDir) -> Harness<'static, Two> {
        let path = dir.path().join("dashboard.json");
        std::fs::write(
            &path,
            r#"{"layout": 3, "active": "main", "screens": {"DP-2": "side"}, "boards": [
              {"id": "main", "name": "Main", "tabs": [{"id": "a", "title": "A", "x": 40, "y": 140, "items": []},
                                                      {"id": "b", "title": "B", "x": 340, "y": 140, "screen": "DP-3", "items": []}]},
              {"id": "side", "name": "Side", "tabs": [{"id": "s", "title": "Side box", "x": 20, "y": 140, "items": [{"id": "si", "name": "Only on the side", "path": "x"}]}]}]}"#,
        )
        .unwrap();
        let screens = vec![
            Screen::new("A", Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 800.0))),
            Screen::new("DP-2", Rect::from_min_size(pos2(800.0, 0.0), vec2(800.0, 800.0))),
        ];
        let state = Two {
            store: DashboardStore::load(&path, &[], &Map::new()),
            ui: DashboardUi::default(),
            screens,
            ready: false,
        };
        Harness::builder().with_size([1600.0, 800.0]).build_ui_state(
            |ui, state: &mut Two| {
                if !state.ready {
                    lum_platform::apps::no_icons();
                    lum_ui::fonts::install(ui.ctx());
                    lum_ui::Tokens::dark().install(ui.ctx());
                    lum_ui::Motion::off().install(ui.ctx());
                    state.ready = true;
                }
                let owner = |_: &str| None::<String>;
                let running = |_: &str| false;
                let env = Env {
                    snap: 8,
                    tidy_style: "columns",
                    tidy_order: "position",
                    show_icons: false,
                    safe_mode: false,
                    is_running: &running,
                    key_owner: &owner,
                    tools: &[],
                    guides: true,
                    single_click: false,
                    run_stats: &|_| None,
                    hints: Hints::Shown,
                    toolbar: Default::default(),
                    undo_steps: 50,
                    app_picker: true,
                    lock_screen: false,
                    look: Default::default(),
                    widgets: &Default::default(),
                };
                for (i, screen) in state.screens.clone().iter().enumerate() {
                    let canvas = Rect::from_min_size(pos2(800.0 * i as f32, 0.0), vec2(800.0, 800.0));
                    let slot = PageSlot {
                        key: "dashboard",
                        on_desktop: canvas,
                        extra_screen: (i > 0).then_some(screen.name.as_str()),
                        screen: &screen.name,
                        canvas,
                        area: canvas,
                        to_desktop: vec2(0.0, 0.0),
                        screens: &state.screens,
                        alone: false,
                        chrome_bottom: 0.0,
                        bar_above: 0.0,
                        bar_below: 0.0,
                    };
                    let mut child = ui.new_child(UiBuilder::new().max_rect(canvas));
                    let mut sub = |_: &mut egui::Ui, _: &str, _: Rect| PageFrame::default();
                    state.ui.show(&mut child, &slot, &mut state.store, &env, &mut sub);
                }
            },
            state,
        )
    }

    #[test]
    fn a_screen_shows_the_board_pinned_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(&dir);
        h.run();
        let row = h.get_by_label("Only on the side").rect();
        assert!(row.min.x >= 800.0, "the Side board is drawn on the right screen, not the left");
    }

    #[test]
    fn dragging_a_box_across_to_the_other_screen_puts_it_there() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(&dir);
        h.run();
        h.run();
        // box A's header, dragged to x 1000 on the right screen (200 into it) and 200 down
        let from = pos2(100.0, 157.0);
        let to = pos2(1000.0, 357.0);
        h.hover_at(from);
        h.event(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
        for step in 1..=8 {
            h.hover_at(from + (to - from) * (step as f32 / 8.0));
            h.step();
        }
        h.step();
        let (screen, rect) = h.state().ui.drawn_at("a").unwrap();
        assert_eq!((screen, rect.min), ("DP-2", pos2(944.0, 336.0)), "it is carried along, not left behind");
        h.event(egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        });
        h.run();
        h.run();
        let tab = h.state().store.tab("a").unwrap();
        assert_eq!(tab.screen(), "DP-2");
        assert_eq!(
            h.state().store.board_of_tab("a").unwrap().id(),
            "side",
            "that screen shows the Side board, so the box joined it"
        );
        // the mouse let go at 200 into the screen and 357 down, 60 and 17 px into the box: 140 and 340, which
        // snap to the 8 px grid with halves going to the even number, as Python's round() does
        assert_eq!((tab.x(), tab.y()), (144, 336));
    }
}

#[test]
fn a_box_saved_past_the_edge_moves_with_the_first_arrow_and_keeps_a_sane_width() {
    let dir = tempfile::tempdir().unwrap();
    let far = layout().replace(r#""title": "Games", "x": 392"#, r#""title": "Games", "x": 5000"#);
    let mut h = harness(&dir, Look::Dark, &far);
    h.run();
    h.run();
    let drawn = h.state().ui.drawn_at("games").map(|(_, r)| r).unwrap();
    h.key_press_modifiers(Modifiers::CTRL, Key::A);
    h.run();
    h.key_press(Key::ArrowLeft);
    h.run();
    let (x, _) = tab_xy(&h, "games");
    assert_eq!(x, drawn.min.x as i64 - 1, "one press, one pixel from where it was seen");

    let edge = h.state().ui.drawn_at("games").map(|(_, r)| r).unwrap();
    let grip = pos2(edge.max.x - 2.0, edge.center().y);
    drag(&mut h, grip, grip - vec2(40.0, 0.0));
    let w = h.state().store.tab("games").unwrap().w();
    assert!((184..=720).contains(&w), "{w}");
}

#[test]
fn enter_in_the_search_box_runs_the_marked_match_and_the_overlay_goes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, &layout());
    h.run();
    h.run();
    h.get_by_label("Find an item").focus();
    h.run();
    h.get_by_label("Find an item").type_text("games/c");
    h.run();
    assert!(h.query_by_label_contains("↑↓ pick").is_some());
    h.key_press(Key::ArrowDown);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let out = h.state().outs.iter().find(|o| !o.run.is_empty()).expect("something ran");
    assert_eq!(out.run[0].0, "g2", "Cards, the one after Chess");
    assert!(out.hide_overlay);
}
