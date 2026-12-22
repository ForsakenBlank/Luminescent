//! The navigation bar: a picture of every ready-made style on the overlay, and clicking, dragging, scrolling and
//! typing on it. Pictures are compared on Linux only, like `snapshots.rs`.

#![allow(clippy::unwrap_used)]

use egui::{Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions, SnapshotResults};
use lum_ui::overlay::nav::{Extra, Hides, NavAct, NavStyle, Side, preset, presets};
use lum_ui::overlay::{ChromeData, Config, MainOverlay, Out, PageFrame, PageSlot, pages};
use lum_ui::themes::demo::{Demo, Look};
use lum_ui::window::Screen;

struct State {
    overlay: MainOverlay,
    config: Config,
    demo: Demo,
    out: Vec<Out>,
}

fn harness(
    dir: &tempfile::TempDir,
    look: Look,
    page: &str,
    style: NavStyle,
    render: bool,
) -> Harness<'static, State> {
    let size = [1280.0, 720.0];
    let mut overlay = MainOverlay::default();
    overlay.open(page, vec![Screen::new("screen", Rect::from_min_size(Pos2::ZERO, size.into()))], 0);
    let config = Config { bar: style, ..Config::default() };
    let state = State { overlay, config, demo: Demo::new(dir.path(), look), out: Vec::new() };
    let builder = Harness::builder().with_size(size).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut State| {
            let ctx = ui.ctx().clone();
            state.demo.ready(&ctx);
            let mut page = |ui: &mut egui::Ui, slot: &PageSlot<'_>| {
                if slot.key != "dashboard" {
                    pages::placeholder(ui, slot.key, None);
                }
                PageFrame::default()
            };
            let data = ChromeData {
                time: "14:30".into(),
                date: "MONDAY 23 NOVEMBER".into(),
                battery: "84 %".into(),
                media: vec![("▶".into(), "Weird Fishes · Radiohead".into())],
                ..Default::default()
            };
            let out = state.overlay.show(&ctx, &state.config, &data, &mut page);
            state.out.push(out);
        },
        state,
    )
}

fn plain(style: NavStyle) -> (tempfile::TempDir, Harness<'static, State>) {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, "themes", style, false);
    h.run();
    (dir, h)
}

fn acts(h: &Harness<'_, State>) -> Vec<NavAct> {
    h.state().out.iter().flat_map(|o| o.nav.clone()).collect()
}

fn centre(h: &Harness<'_, State>, name: &str) -> Pos2 {
    h.get_by_role_and_label(egui::accesskit::Role::Tab, name).rect().center()
}

fn press(h: &mut Harness<'_, State>, at: Pos2, button: PointerButton, pressed: bool) {
    h.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
    h.run();
}

fn drag(h: &mut Harness<'_, State>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run();
    press(h, from, PointerButton::Primary, true);
    for i in 1..=4 {
        h.hover_at(from + (to - from) * (i as f32 / 4.0));
        h.run();
    }
    press(h, to, PointerButton::Primary, false);
}

#[test]
fn every_ready_made_style() {
    let mut results = SnapshotResults::new();
    for (key, _) in presets() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(&dir, Look::Dark, "themes", preset(key).unwrap(), true);
        h.run();
        if cfg!(target_os = "linux") {
            let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
            h.snapshot_options(format!("nav_{key}"), &options);
        }
        results.extend_harness(&mut h);
    }
}

#[test]
fn ends_full_of_things_and_a_light_theme() {
    let mut results = SnapshotResults::new();
    let start = vec![Extra::Logo, Extra::Clock, Extra::Playing];
    let end = vec![Extra::Battery, Extra::Search, Extra::Edit, Extra::Close];
    let full = NavStyle { start, end, ..preset("underline").unwrap() };
    for (look, name, style) in [
        (Look::Light, "nav_full_light", full.clone()),
        (
            Look::Gradient,
            "nav_caelestia_right",
            NavStyle { side: Side::Right, ..preset("caelestia").unwrap() },
        ),
        (Look::Light, "nav_glow_light", preset("glow").unwrap()),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(&dir, look, "themes", style, true);
        h.run();
        if cfg!(target_os = "linux") {
            let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
            h.snapshot_options(name, &options);
        }
        results.extend_harness(&mut h);
    }
}

#[test]
fn every_style_switches_pages_with_a_click() {
    for (key, _) in presets().filter(|(key, _)| *key != "island") {
        let (_dir, mut h) = plain(preset(key).unwrap());
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "Clipboard").click();
        h.run();
        assert_eq!(h.state().overlay.current(), "clipboard", "{key}");
    }
}

#[test]
fn the_island_opens_under_the_mouse() {
    let (_dir, mut h) = plain(preset("island").unwrap());
    assert!(h.query_by_label("Clipboard").is_none(), "only the open page");
    let at = centre(&h, "Themes");
    h.hover_at(at);
    h.run();
    let clipboard = centre(&h, "Clipboard");
    h.hover_at(clipboard);
    h.run();
    h.get_by_label("Clipboard").click();
    h.run();
    assert_eq!(h.state().overlay.current(), "clipboard");
    h.hover_at(pos2(640.0, 600.0));
    h.run();
    assert!(h.query_by_label("Settings").is_none(), "closed again");
}

#[test]
fn a_page_dragged_along_the_bar_changes_the_order() {
    let (_dir, mut h) = plain(NavStyle::default());
    let (from, to) = (centre(&h, "Automation"), centre(&h, "Clipboard"));
    drag(&mut h, from, to + vec2(8.0, 0.0));
    let order = ["dashboard", "themes", "clipboard", "automation", "settings"].map(str::to_owned).to_vec();
    assert_eq!(acts(&h), [NavAct::Order(order)]);
    assert_eq!(h.state().overlay.current(), "themes", "a drag is not a click");
}

#[test]
fn in_edit_mode_the_bar_goes_to_another_edge() {
    let (_dir, mut h) = plain(NavStyle::default());
    h.get_by_label_contains("Edit the layout").click();
    h.run();
    let at = centre(&h, "Themes");
    drag(&mut h, at, pos2(20.0, 360.0));
    let done = acts(&h);
    let [NavAct::Style(options)] = done.as_slice() else { panic!("{done:?}") };
    assert_eq!(options.get("edge"), Some(&serde_json::json!("left")));
    assert_eq!(h.state().overlay.current(), "themes");
}

#[test]
fn the_wheel_and_ctrl_tab_go_through_the_pages() {
    let (_dir, mut h) = plain(NavStyle::default());
    let at = centre(&h, "Themes");
    h.hover_at(at);
    h.run();
    let turn = |h: &mut Harness<'_, State>, y: f32| {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            source: egui::MouseWheelSource::Wheel,
            delta: vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        });
        h.run_steps(8);
        h.state().overlay.current().to_owned()
    };
    assert_eq!(turn(&mut h, -1.0), "clipboard");
    assert_eq!(turn(&mut h, -1.0), "settings");
    assert_eq!(turn(&mut h, -1.0), "settings", "it stops at the end");
    assert_eq!(turn(&mut h, 1.0), "clipboard");
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    h.run();
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    h.run();
    assert_eq!(h.state().overlay.current(), "dashboard", "round to the first");
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    h.run();
    assert_eq!(h.state().overlay.current(), "settings");
}

#[test]
fn a_page_that_is_not_on_the_bar_has_a_pill_while_it_is_open() {
    let (_dir, mut h) = plain(NavStyle::default());
    assert!(h.query_by_label("Calendar").is_none());
    h.key_press_modifiers(Modifiers::CTRL, Key::Num1);
    h.run();
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, "calendar", NavStyle::default(), false);
    h.run();
    assert!(centre(&h, "Calendar").x > centre(&h, "Settings").x);
    h.state_mut().config.temporary_page = false;
    h.run();
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Tab, "Calendar").is_none());
}

#[test]
fn a_bar_that_hides_comes_when_the_mouse_reaches_its_edge() {
    let (_dir, mut h) = plain(NavStyle { hides: Hides::Always, ..NavStyle::default() });
    let shown = |h: &Harness<'_, State>| centre(h, "Themes").y > 0.0;
    h.hover_at(pos2(300.0, 400.0));
    h.run();
    assert!(!shown(&h));
    h.hover_at(pos2(300.0, 2.0));
    h.run();
    assert!(shown(&h));
    let at = centre(&h, "Themes");
    h.hover_at(at);
    h.run();
    assert!(shown(&h), "it stays while the mouse is on it");
    h.hover_at(pos2(300.0, 400.0));
    h.run();
    assert!(!shown(&h));
}

#[test]
fn a_middle_click_asks_for_the_page_as_a_panel_and_tab_reaches_the_pages() {
    let (_dir, mut h) = plain(NavStyle::default());
    let at = centre(&h, "Clipboard");
    h.hover_at(at);
    h.run();
    press(&mut h, at, PointerButton::Middle, true);
    press(&mut h, at, PointerButton::Middle, false);
    assert_eq!(acts(&h), [NavAct::Panel("clipboard".into())]);
    assert_eq!(h.state().overlay.current(), "themes");
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Automation").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().overlay.current(), "automation");
}

#[test]
fn a_right_click_offers_the_styles_and_hides_a_page() {
    let (_dir, mut h) = plain(NavStyle::default());
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Clipboard").click_secondary();
    h.run();
    for entry in ["Style", "Show", "Move to", "Open Luminescent on this page", "Edit the bar…"] {
        h.get_by_label_contains(entry);
    }
    h.get_by_label("Hide this page").click();
    h.run();
    let order = ["dashboard", "automation", "themes", "settings"].map(str::to_owned).to_vec();
    assert_eq!(acts(&h), [NavAct::Order(order)]);
}
