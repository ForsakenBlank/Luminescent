//! The colour picker, the ruler and text grab on two monitors with different scales (DP-2 is at 2x), grabbed
//! by a stand-in for the system's screenshots and drawn side by side in one test window: pictures in Dark and
//! Light, what a click copies, the keys, and the colour dialog borrowing the picker. Pictures are compared on
//! Linux only.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use egui::{Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, ModuleCx};
use lum_core::settings::Settings;
use lum_platform::capture::Fake;
use lum_ui::window::{self, Screen};
use lum_ui::{Request, Services, Tokens, UiCx, UiModule};

const W: f32 = 640.0;
const H: f32 = 400.0;

fn two_screens() -> Vec<Screen> {
    vec![
        Screen::new("DP-1", Rect::from_min_size(pos2(0.0, 0.0), vec2(W, H))),
        Screen::new("DP-2", Rect::from_min_size(pos2(W, 0.0), vec2(W, H))).with_scale(2.0),
    ]
}

/// Real pixels per layout pixel on DP-2 (Windows lists monitors in real pixels already).
fn k() -> u32 {
    if cfg!(windows) { 1 } else { 2 }
}

struct State<M> {
    module: M,
    settings: Settings,
    services: Services,
    light: bool,
    ready: bool,
}

fn make<M: UiModule>(
    dir: &std::path::Path,
    light: bool,
    new: impl Fn(&Services) -> M,
    set: &[(&str, serde_json::Value)],
) -> State<M> {
    let paths = Paths::custom(dir);
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    for (key, value) in set {
        settings.set(key, value.clone());
    }
    let services = Services::detached(paths.data.clone());
    let mut module = new(&services);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    State { module, settings, services, light, ready: false }
}

fn harness<M: UiModule + 'static>(state: State<M>, render: bool) -> Harness<'static, State<M>> {
    let builder = Harness::builder().with_size([W * 2.0, H]).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut State<M>| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                if state.light { Tokens::light() } else { Tokens::dark() }.install(ui.ctx());
                window::install_capture(ui.ctx(), Arc::new(Fake::default()));
                window::install_screens(ui.ctx(), two_screens());
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            let mut cx = UiCx::new(&ctx, &state.settings);
            state.module.show(&mut cx);
        },
        state,
    )
}

/// Frames until the screens have been grabbed on their thread.
fn settle<M: UiModule>(h: &mut Harness<'_, State<M>>) {
    for _ in 0..20 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run();
}

/// Frames until `what` is so: a busy machine takes longer to hand over the pictures.
fn wait_for<M: UiModule>(h: &mut Harness<'_, State<M>>, what: impl Fn(&M) -> bool) {
    for _ in 0..500 {
        h.step();
        if what(&h.state().module) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    h.run();
}

fn photograph<M: UiModule>(h: &mut Harness<'_, State<M>>, name: &str) {
    h.run();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(600);
        h.snapshot_options(name, &options);
    }
}

fn notes<M>(state: &State<M>) -> Vec<String> {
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

mod colour_picker {
    use super::*;
    use lum_ui::tools::colorpicker::{ColorPickerModule, eyedropper};

    fn opened(
        dir: &std::path::Path,
        light: bool,
        render: bool,
        set: &[(&str, serde_json::Value)],
    ) -> Harness<'static, State<ColorPickerModule>> {
        let mut h = harness(make(dir, light, ColorPickerModule::new, set), render);
        h.run();
        h.state_mut().module.bind_pressed("pick");
        wait_for(&mut h, ColorPickerModule::is_picking);
        assert!(h.state().module.is_picking());
        h
    }

    /// The fake's colour at a layout point of DP-2, as `#RRGGBB`.
    fn on_dp2(x: u32, y: u32) -> String {
        let [r, g, b] = Fake::colour_at(1, x * k(), y * k());
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    #[test]
    fn the_loupe_follows_the_mouse_dark() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, true, &[]);
        h.hover_at(pos2(W + 300.0, 150.0));
        h.run();
        assert!(h.query_by_label(&format!("Loupe {}", on_dp2(300, 150))).is_some());
        photograph(&mut h, "colour_picker_dark");
    }

    #[test]
    fn the_loupe_follows_the_mouse_light() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), true, true, &[]);
        // near the bottom right corner the card goes up and to the left
        h.hover_at(pos2(W + W - 20.0, H - 20.0));
        h.run();
        photograph(&mut h, "colour_picker_light");
    }

    #[test]
    fn a_click_copies_the_real_pixel_and_remembers_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false, &[]);
        h.hover_at(pos2(W + 100.0, 200.0));
        h.run();
        h.drag_at(pos2(W + 100.0, 200.0));
        h.run();
        let want = on_dp2(100, 200);
        assert!(!h.state().module.is_picking());
        assert_eq!(h.state().module.recent(), std::slice::from_ref(&want));
        assert_eq!(notes(h.state()), [format!("{want} copied")]);
        // it is written on a thread
        let file = dir.path().join("data/colours.json");
        for _ in 0..200 {
            if file.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let saved = std::fs::read_to_string(file).unwrap();
        assert_eq!(saved, format!(r#"{{"recent": ["{want}"]}}"#));
        // the tray lists it, with the theme choices
        let tray = h.state().module.tray_menu();
        assert!(
            matches!(&tray[0], lum_platform::tray::MenuItem::Sub { text, .. } if text == "🎯  Recent colours")
        );
    }

    #[test]
    fn arrows_nudge_and_enter_picks_in_the_chosen_format() {
        let dir = tempfile::tempdir().unwrap();
        let set = [("colorpicker.format", serde_json::json!("rgb"))];
        let mut h = opened(dir.path(), false, false, &set);
        h.hover_at(pos2(40.0, 40.0));
        h.run();
        h.key_press(egui::Key::ArrowRight);
        h.run();
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowDown);
        h.run();
        h.key_press(egui::Key::Enter);
        h.run();
        let [r, g, b] = Fake::colour_at(0, 41, 50);
        assert_eq!(notes(h.state()), [format!("rgb({r}, {g}, {b}) copied")]);
    }

    #[test]
    fn tab_changes_the_format_and_the_wheel_the_zoom() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false, &[]);
        h.hover_at(pos2(40.0, 40.0));
        h.run();
        assert!(h.query_by_label_contains("Click: copies HEX").is_some());
        h.key_press(egui::Key::Tab);
        h.run();
        assert!(h.query_by_label_contains("Click: copies RGB").is_some());
        let before = h.get_by_label_contains("Loupe").rect().width();
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 400.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        h.run();
        assert!((h.get_by_label_contains("Loupe").rect().width() - before).abs() < 40.0);
        h.key_press(egui::Key::Enter);
        h.run();
        let [r, g, b] = Fake::colour_at(0, 40, 40);
        let sent = h.state().services.take();
        let kept = Request::SetSetting { key: "colorpicker.format".into(), value: "rgb".into() };
        assert!(sent.contains(&kept), "{sent:?}");
        let text = format!("rgb({r}, {g}, {b}) copied");
        assert!(sent.iter().any(|r| matches!(r, Request::Notify { text: t, .. } if *t == text)), "{sent:?}");
    }

    #[test]
    fn shift_goes_on_picking_and_compares() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, true, &[]);
        h.hover_at(pos2(40.0, 40.0));
        h.run();
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Enter);
        h.run();
        assert!(h.state().module.is_picking());
        assert!(h.query_by_label_contains("1.00:1 too faint").is_some());
        h.hover_at(pos2(330.0, 200.0));
        h.run();
        photograph(&mut h, "colour_picker_compare_dark");
        h.key_press(egui::Key::Enter);
        h.run();
        assert_eq!(h.state().module.recent().len(), 2);
        let services = h.state().services.clone();
        services.take();
        let newest = h.state().module.recent()[0].clone();
        assert!(h.state_mut().module.run_palette(&format!("colour-compare:{newest}"), &services));
        assert!(notes(h.state())[0].starts_with(&format!("{newest} on #")));
    }

    #[test]
    fn escape_and_a_right_click_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false, &[]);
        h.hover_at(pos2(40.0, 40.0));
        h.run();
        h.key_press(egui::Key::Escape);
        h.run();
        assert!(!h.state().module.is_picking());
        h.state_mut().module.bind_pressed("pick");
        wait_for(&mut h, ColorPickerModule::is_picking);
        h.event(egui::Event::PointerButton {
            pos: pos2(50.0, 50.0),
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        h.run();
        assert!(!h.state().module.is_picking());
        assert!(h.state().module.recent().is_empty());
        assert!(notes(h.state()).is_empty());
    }

    #[test]
    fn the_colour_dialog_borrows_the_picker() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(make(dir.path(), false, ColorPickerModule::new, &[]), false);
        h.run();
        let who = egui::Id::unique("a test dialog");
        assert!(eyedropper::available(&h.ctx));
        eyedropper::ask(&h.ctx, who);
        wait_for(&mut h, ColorPickerModule::is_picking);
        assert!(h.state().module.is_picking());
        h.hover_at(pos2(W + 10.0, 10.0));
        h.run();
        h.drag_at(pos2(W + 10.0, 10.0));
        h.run();
        let got = eyedropper::take_answer(&h.ctx, who).unwrap().unwrap();
        assert_eq!(got.hex(), on_dp2(10, 10));
        // nothing was copied: the colour went to the dialog
        assert!(notes(h.state()).is_empty());
        assert_eq!(h.state().module.recent(), [on_dp2(10, 10)]);
    }

    #[test]
    fn recent_colours_are_palette_rows_that_reach_the_theme() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::write(dir.path().join("data/colours.json"), r##"{"recent": ["#7B6CF6"]}"##).unwrap();
        let mut state = make(dir.path(), false, ColorPickerModule::new, &[]);
        let rows: Vec<_> = state.module.palette_entries().into_iter().map(|e| (e.id, e.label)).collect();
        assert_eq!(
            rows,
            [
                ("colour:#7B6CF6".to_owned(), "Colour #7B6CF6".to_owned()),
                ("colour-accent:#7B6CF6".to_owned(), "Accent colour #7B6CF6".to_owned()),
                ("colour-theme:#7B6CF6".to_owned(), "New theme from #7B6CF6".to_owned()),
                ("colour-light:#7B6CF6".to_owned(), "New light theme from #7B6CF6".to_owned()),
            ]
        );
        let services = state.services.clone();
        assert!(state.module.run_palette("colour-accent:#7B6CF6", &services));
        assert!(state.module.run_palette("colour-light:#7B6CF6", &services));
        assert!(!state.module.run_palette("note:1", &services));
        assert_eq!(
            services.take(),
            [
                Request::ThemeAccent("#7B6CF6".into()),
                Request::ThemeFromColour { colour: "#7B6CF6".into(), light: true },
            ]
        );
    }
}

mod ruler {
    use super::*;
    use lum_ui::tools::ruler::RulerModule;

    fn opened(dir: &std::path::Path, light: bool, render: bool) -> Harness<'static, State<RulerModule>> {
        opened_with(dir, light, render, &[])
    }

    fn opened_with(
        dir: &std::path::Path,
        light: bool,
        render: bool,
        set: &[(&str, serde_json::Value)],
    ) -> Harness<'static, State<RulerModule>> {
        let mut h = harness(make(dir, light, RulerModule::new, set), render);
        h.run();
        h.state_mut().module.bind_pressed("measure");
        wait_for(&mut h, RulerModule::is_measuring);
        assert!(h.state().module.is_measuring());
        h
    }

    fn drag(
        h: &mut Harness<'_, State<RulerModule>>,
        from: egui::Pos2,
        to: egui::Pos2,
        modifiers: egui::Modifiers,
    ) {
        h.hover_at(from);
        h.run();
        h.event(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers,
        });
        h.run();
        h.event(egui::Event::ModifiersChanged(modifiers));
        h.hover_at(to);
        h.run();
        h.event(egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers,
        });
        h.run();
        h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        h.run();
    }

    #[test]
    fn crosshairs_before_a_drag_dark() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, true);
        h.hover_at(pos2(200.0, 220.0));
        h.run();
        photograph(&mut h, "ruler_crosshairs_dark");
    }

    #[test]
    fn a_drag_measures_in_real_pixels_and_copies_light() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), true, true);
        // on DP-2, at 2x: 200 x 100 layout pixels are 400 x 200 real ones
        drag(&mut h, pos2(W + 100.0, 120.0), pos2(W + 300.0, 220.0), egui::Modifiers::NONE);
        // both the first and the last pixel count, as in the box
        let (w, hh) = (201 * k(), 101 * k());
        // it says so itself: a card would be under the frozen screen
        assert!(notes(h.state()).is_empty());
        let label = format!("✓ {w} × {hh} px copied");
        assert!(h.query_by_label(&label).is_some());
        // still open after copying, as in Python; Enter copies again and closes
        assert!(h.state().module.is_measuring());
        photograph(&mut h, "ruler_measured_light");
        h.key_press(egui::Key::Enter);
        h.run();
        assert!(!h.state().module.is_measuring());
        assert_eq!(notes(h.state()), [format!("{w} × {hh} px copied")], "now a card can be seen");
    }

    fn off() -> serde_json::Value {
        serde_json::json!(false)
    }

    /// How many pixels of the picture differ between two places of the mouse.
    fn moved_pixels(set: &[(&str, serde_json::Value)]) -> usize {
        let dir = tempfile::tempdir().unwrap();
        let mut h = harness(make(dir.path(), false, RulerModule::new, set), true);
        h.run();
        h.state_mut().module.bind_pressed("measure");
        wait_for(&mut h, RulerModule::is_measuring);
        drag(&mut h, pos2(100.0, 150.0), pos2(200.0, 200.0), egui::Modifiers::NONE);
        h.hover_at(pos2(400.0, 300.0));
        h.run();
        let one = h.render().unwrap();
        h.hover_at(pos2(450.0, 330.0));
        h.run();
        let two = h.render().unwrap();
        one.pixels().zip(two.pixels()).filter(|(a, b)| a != b).count()
    }

    #[test]
    fn crosshairs_follow_the_mouse_after_a_measurement_too() {
        if cfg!(not(target_os = "linux")) {
            return;
        }
        assert!(moved_pixels(&[]) > 500);
        // the test's own picture of the mouse is a few pixels too
        assert!(moved_pixels(&[("ruler.crosshairs", off()), ("ruler.snap_edges", off())]) < 400);
    }

    #[test]
    fn earlier_measurements_can_stay() {
        for (keep, shown) in [(true, 2), (false, 1)] {
            let dir = tempfile::tempdir().unwrap();
            let set = [("ruler.keep_measurements", serde_json::json!(keep))];
            let mut h = harness(make(dir.path(), false, RulerModule::new, &set), keep);
            h.run();
            h.state_mut().module.bind_pressed("measure");
            wait_for(&mut h, RulerModule::is_measuring);
            drag(&mut h, pos2(60.0, 120.0), pos2(200.0, 200.0), egui::Modifiers::NONE);
            drag(&mut h, pos2(300.0, 220.0), pos2(420.0, 330.0), egui::Modifiers::NONE);
            assert_eq!(h.query_all_by_label_contains(" px").count(), shown, "kept: {keep}");
            if keep {
                photograph(&mut h, "ruler_kept_dark");
            }
        }
    }

    #[test]
    fn the_keys_need_not_be_shown() {
        let dir = tempfile::tempdir().unwrap();
        let set = [("ui.tool_hints", serde_json::json!(false))];
        let mut h = harness(make(dir.path(), false, RulerModule::new, &set), false);
        h.run();
        h.state_mut().module.bind_pressed("measure");
        wait_for(&mut h, RulerModule::is_measuring);
        assert!(h.query_by_label_contains("Esc: closes").is_none());
    }

    #[test]
    fn a_drag_beyond_the_edge_ends_on_it_and_arrows_stay_on_the_screens() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false);
        drag(&mut h, pos2(W + 540.0, 100.0), pos2(W * 2.0 + 300.0, 100.0), egui::Modifiers::NONE);
        let w = 100 * k();
        assert!(h.query_by_label_contains(&format!("✓ {w} × {} px copied", k())).is_some());
        // the left edge of the left screen: the point stays at 0, so one step back is 1
        h.hover_at(pos2(1.0, 100.0));
        h.run();
        for _ in 0..4 {
            h.key_press(egui::Key::ArrowLeft);
            h.run();
        }
        h.key_press(egui::Key::ArrowRight);
        h.run();
        assert_eq!(h.state().module.pointer(0), Some((1, 100)));
    }

    #[test]
    fn the_same_hotkey_puts_it_away() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false);
        h.state_mut().module.bind_pressed("measure");
        h.run();
        assert!(!h.state().module.is_measuring());
    }

    #[test]
    fn crosshairs_light() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), true, true);
        h.hover_at(pos2(W + 200.0, 220.0));
        h.run();
        photograph(&mut h, "ruler_crosshairs_light");
    }

    #[test]
    fn a_measure_backwards_dark() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, true);
        drag(&mut h, pos2(400.0, 300.0), pos2(150.0, 100.0), egui::Modifiers::NONE);
        photograph(&mut h, "ruler_measured_dark");
    }

    #[test]
    fn shift_keeps_it_level_and_ctrl_copies_the_distance() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false);
        drag(&mut h, pos2(50.0, 50.0), pos2(170.0, 60.0), egui::Modifiers::SHIFT);
        assert!(h.query_by_label_contains("✓ 121 × 1 px copied").is_some());
        drag(&mut h, pos2(50.0, 50.0), pos2(79.0, 89.0), egui::Modifiers::CTRL);
        assert!(h.query_by_label_contains("✓ 50 px copied").is_some());
    }

    #[test]
    fn a_click_on_something_copies_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false);
        h.hover_at(pos2(W + 100.0, 200.0));
        h.run();
        // the stand-in's checks are two real pixels wide
        let size = 2 * k() / if cfg!(windows) { 1 } else { 2 };
        let shown = format!("{size} × {size} px");
        assert!(h.query_by_label(&shown).is_some());
        drag(&mut h, pos2(W + 100.0, 200.0), pos2(W + 100.0, 200.0), egui::Modifiers::NONE);
        assert!(h.query_by_label(&format!("✓ {shown} copied")).is_some(), "{shown}");
        assert!(h.state().module.is_measuring());
        // Alt fits the box round what is in it, whole when that is nothing
        drag(&mut h, pos2(W + 100.0, 200.0), pos2(W + 110.0, 210.0), egui::Modifiers::ALT);
        assert!(h.query_by_label_contains(" px copied").is_some());
    }

    #[test]
    fn a_click_without_a_drag_copies_nothing_and_escape_closes() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened_with(dir.path(), false, false, &[("ruler.snap_edges", off())]);
        drag(&mut h, pos2(50.0, 50.0), pos2(50.0, 50.0), egui::Modifiers::NONE);
        assert!(h.query_by_label_contains(" px").is_none());
        h.key_press(egui::Key::Enter);
        h.run();
        assert!(h.state().module.is_measuring(), "there is nothing to copy");
        assert!(notes(h.state()).is_empty());
        h.key_press(egui::Key::Escape);
        h.run();
        assert!(!h.state().module.is_measuring());
    }
}

mod text_grab {
    use super::*;
    use lum_ui::tools::textgrab::TextGrabModule;
    use std::sync::Mutex;

    /// The size of the picture the recogniser was given, and what it answers.
    type Seen = Arc<Mutex<Vec<(u32, u32)>>>;

    fn opened(
        dir: &std::path::Path,
        light: bool,
        render: bool,
        set: &[(&str, serde_json::Value)],
        answer: Result<&'static str, &'static str>,
    ) -> (Harness<'static, State<TextGrabModule>>, Seen) {
        let seen: Seen = Arc::default();
        let record = seen.clone();
        let mut state = make(dir, light, TextGrabModule::new, set);
        state.module.set_recogniser(Arc::new(move |frame, _reading| {
            record.lock().unwrap().push((frame.width, frame.height));
            answer.map(str::to_owned).map_err(str::to_owned)
        }));
        let mut h = harness(state, render);
        h.run();
        h.state_mut().module.bind_pressed("grab");
        wait_for(&mut h, TextGrabModule::is_selecting);
        assert!(h.state().module.is_selecting());
        (h, seen)
    }

    fn press_and_move(h: &mut Harness<'_, State<TextGrabModule>>, from: egui::Pos2, to: egui::Pos2) {
        h.hover_at(from);
        h.run();
        h.event(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        h.run();
        h.hover_at(to);
        h.run();
    }

    fn release(h: &mut Harness<'_, State<TextGrabModule>>, at: egui::Pos2) {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        h.run();
        settle(h);
    }

    #[test]
    fn the_screens_are_dimmed_until_a_box_is_dragged_dark() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, _) = opened(dir.path(), false, true, &[], Ok("hi"));
        // on the screen with the mouse, not on both
        let said = "Drag: a box around the text, Esc: closes";
        assert_eq!(h.query_all_by_label(said).count(), 1);
        press_and_move(&mut h, pos2(W + 100.0, 100.0), pos2(W + 400.0, 220.0));
        photograph(&mut h, "text_grab_selecting_dark");
    }

    #[test]
    fn the_screens_are_dimmed_until_a_box_is_dragged_light() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, _) = opened(dir.path(), true, true, &[], Ok("hi"));
        press_and_move(&mut h, pos2(80.0, 120.0), pos2(500.0, 260.0));
        photograph(&mut h, "text_grab_selecting_light");
    }

    #[test]
    fn a_box_is_read_at_real_pixels_and_copied() {
        let dir = tempfile::tempdir().unwrap();
        let set = [("textgrab.upscale", serde_json::json!(false))];
        let (mut h, seen) = opened(dir.path(), false, false, &set, Ok("Hello there\nsecond line"));
        press_and_move(&mut h, pos2(W + 100.0, 100.0), pos2(W + 199.0, 149.0));
        release(&mut h, pos2(W + 199.0, 149.0));
        assert!(!h.state().module.is_selecting());
        // 100 x 50 layout pixels on the 2x screen
        assert_eq!(*seen.lock().unwrap(), [(100 * k(), 50 * k())]);
        assert_eq!(notes(h.state()), ["Copied: Hello there second line"]);
    }

    #[test]
    fn a_card_says_it_is_reading_and_the_same_area_can_be_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, seen) = opened(dir.path(), false, false, &[], Ok("x"));
        press_and_move(&mut h, pos2(W + 10.0, 10.0), pos2(W + 109.0, 129.0));
        release(&mut h, pos2(W + 109.0, 129.0));
        let cards = |h: &Harness<'_, State<TextGrabModule>>| -> Vec<String> {
            let sent = h.state().services.take().into_iter();
            sent.filter_map(|r| match r {
                Request::Working { text, .. } => Some(text),
                Request::WorkDone(_) => Some("done".to_owned()),
                Request::Notify { text, .. } => Some(text),
                _ => None,
            })
            .collect()
        };
        assert_eq!(cards(&h), ["Reading the text…", "done", "Copied: x"]);
        h.state_mut().module.bind_pressed("again");
        settle(&mut h);
        assert!(!h.state().module.is_selecting());
        assert_eq!(cards(&h), ["Reading the text…", "done", "Copied: x"]);
        let seen = seen.lock().unwrap();
        assert_eq!((seen.len(), seen[0]), (2, seen[1]));
    }

    #[test]
    fn small_boxes_are_enlarged_before_reading() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, seen) = opened(dir.path(), false, false, &[], Ok("x"));
        press_and_move(&mut h, pos2(10.0, 10.0), pos2(109.0, 29.0));
        release(&mut h, pos2(109.0, 29.0));
        assert_eq!(*seen.lock().unwrap(), [(300, 60)]);
    }

    #[test]
    fn a_slip_of_the_mouse_reads_nothing_and_escape_cancels() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, seen) = opened(dir.path(), false, false, &[], Ok("x"));
        press_and_move(&mut h, pos2(10.0, 10.0), pos2(13.0, 40.0));
        release(&mut h, pos2(13.0, 40.0));
        assert!(seen.lock().unwrap().is_empty());
        assert!(h.state().module.is_selecting());
        h.key_press(egui::Key::Escape);
        h.run();
        assert!(!h.state().module.is_selecting());
    }

    #[test]
    fn nothing_found_and_errors_are_said() {
        let dir = tempfile::tempdir().unwrap();
        let (mut h, _) = opened(dir.path(), false, false, &[], Ok("  \n "));
        press_and_move(&mut h, pos2(10.0, 10.0), pos2(100.0, 100.0));
        release(&mut h, pos2(100.0, 100.0));
        assert_eq!(notes(h.state()), ["No text found in that area."]);

        let (mut h, _) = opened(dir.path(), false, false, &[], Err("Tesseract is not installed."));
        press_and_move(&mut h, pos2(10.0, 10.0), pos2(100.0, 100.0));
        release(&mut h, pos2(100.0, 100.0));
        let toasts: Vec<_> =
            h.state().services.take().into_iter().filter(|r| matches!(r, Request::Toast { .. })).collect();
        assert_eq!(
            toasts,
            [Request::Toast {
                title: "Text Grab".into(),
                text: "Tesseract is not installed.".into(),
                ms: 6000
            }]
        );
    }

    fn reviewed(light: bool) -> (tempfile::TempDir, Harness<'static, State<TextGrabModule>>) {
        let dir = tempfile::tempdir().unwrap();
        let set = [("textgrab.review", serde_json::json!(true))];
        let (mut h, _) = opened(dir.path(), light, true, &set, Ok("Invoice 2041\nTotal: £18.40"));
        press_and_move(&mut h, pos2(10.0, 10.0), pos2(200.0, 100.0));
        release(&mut h, pos2(200.0, 100.0));
        assert_eq!(h.state().module.review_text(), Some("Invoice 2041\nTotal: £18.40"));
        (dir, h)
    }

    #[test]
    fn the_review_box_dark() {
        let (_dir, mut h) = reviewed(false);
        photograph(&mut h, "text_grab_review_dark");
    }

    #[test]
    fn the_review_box_light_copies_with_ctrl_enter() {
        let (_dir, mut h) = reviewed(true);
        photograph(&mut h, "text_grab_review_light");
        assert!(notes(h.state()).is_empty(), "nothing is copied before Copy");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
        h.run();
        assert_eq!(notes(h.state()), ["Copied."]);
        for _ in 0..30 {
            h.step();
        }
        assert_eq!(h.state().module.review_text(), None);
    }
}

mod snap_picker {
    use super::*;
    use lum_platform::snap::{Area, Before, Found, OnScreen, Window as Snapped};
    use lum_ui::tools::snapper::{Mover, SnapperModule};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Moves(Mutex<Vec<Area>>);

    impl Mover for Moves {
        fn active(&self) -> Found {
            let area = (0, 20, W as i32, H as i32 - 20);
            Found::Window(Snapped {
                id: "0xabc".into(),
                floating: true,
                fullscreen: false,
                rect: None,
                area,
                scale: 1.0,
                screens: vec![OnScreen { area, workspace: "1".into() }],
                on: 0,
            })
        }

        fn place(&self, _window: &Snapped, rect: Area) {
            self.0.lock().unwrap().push(rect);
        }

        fn rect(&self, _window: &Snapped) -> Option<Area> {
            None
        }

        fn put_back(&self, _window: &Snapped, _before: Before) {}

        fn send(&self, _window: &Snapped, _to: usize) {}
    }

    #[test]
    fn a_place_is_chosen_with_the_mouse_or_the_arrows() {
        let dir = tempfile::tempdir().unwrap();
        let moves = Arc::new(Moves::default());
        let mut state = make(dir.path(), false, SnapperModule::new, &[]);
        state.module.set_mover(moves.clone());
        let mut h = harness(state, true);
        h.run();
        for by_keys in [false, true] {
            h.state_mut().module.bind_pressed("picker");
            settle(&mut h);
            if by_keys {
                h.hover_at(pos2(300.0, 390.0));
                h.run();
                for key in [egui::Key::ArrowRight, egui::Key::ArrowDown, egui::Key::Enter] {
                    h.key_press(key);
                    h.run();
                }
            } else {
                h.get_by_label("Top-right quarter").hover();
                h.run();
                photograph(&mut h, "snap_picker_dark");
                h.get_by_label("Top-right quarter").click();
                h.run();
            }
            settle(&mut h);
            assert!(h.query_by_label("Top-right quarter").is_none());
        }
        // the mouse was still on the quarter when it opened again: two steps on from there
        assert_eq!(*moves.0.lock().unwrap(), [(324, 28, 308, 178), (324, 214, 308, 178)]);
    }
}

mod screenshot {
    use super::*;
    use lum_screen::{Frame, IRect};
    use lum_ui::tools::screenshot::ScreenshotModule;

    type H = Harness<'static, State<ScreenshotModule>>;

    /// What is set besides: the folder for saved ones in the test's own, and no loupe over the picture.
    fn opened(dir: &std::path::Path, light: bool, render: bool, set: &[(&str, serde_json::Value)]) -> H {
        let folder = dir.join("shots").display().to_string();
        let mut all = vec![("screenshot.folder", folder.into()), ("screenshot.name", "shot".into())];
        all.extend(set.iter().map(|(k, v)| (*k, v.clone())));
        let mut h = harness(make(dir, light, ScreenshotModule::new, &all), render);
        h.run();
        h.state_mut().module.bind_pressed("area");
        wait_for(&mut h, ScreenshotModule::is_picking);
        h
    }

    fn button(h: &mut H, at: egui::Pos2, pressed: bool) {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run();
    }

    fn drag(h: &mut H, from: egui::Pos2, to: egui::Pos2) {
        h.hover_at(from);
        h.run();
        button(h, from, true);
        h.hover_at(to);
        h.run();
        button(h, to, false);
    }

    fn saved(dir: &std::path::Path) -> Vec<Frame> {
        let Ok(found) = std::fs::read_dir(dir.join("shots")) else { return Vec::new() };
        let mut paths: Vec<_> = found.flatten().map(|e| e.path()).collect();
        // a picture has another name until all of it is written
        paths.retain(|p| p.extension().is_none_or(|e| e != "part"));
        paths.sort();
        paths.iter().map(|p| Frame::from_image(image::open(p).unwrap().to_rgba8())).collect()
    }

    fn save(h: &mut H, dir: &std::path::Path) -> Frame {
        let before = saved(dir).len();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
        h.run();
        for _ in 0..300 {
            if saved(dir).len() > before && !h.state().module.kept().is_empty() {
                break;
            }
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!h.state().module.is_picking(), "saving closes it");
        saved(dir).pop().expect("a saved picture")
    }

    /// The stand-in screen's own picture of DP-2.
    fn second() -> Frame {
        Fake::frame(1, &two_screens()[1].monitor())
    }

    #[test]
    fn an_area_is_dragged_pulled_and_saved_at_real_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false, &[]);
        drag(&mut h, pos2(W + 100.0, 100.0), pos2(W + 300.0, 200.0));
        assert_eq!(h.state().module.chosen(), Some((1, IRect::new(100, 100, 201, 101))));
        // by its corner, then all of it, then a pixel with the keys
        drag(&mut h, pos2(W + 301.0, 201.0), pos2(W + 280.0, 180.0));
        drag(&mut h, pos2(W + 150.0, 150.0), pos2(W + 160.0, 155.0));
        h.key_press(egui::Key::ArrowLeft);
        h.run();
        let area = IRect::new(109, 105, 180, 80);
        assert_eq!(h.state().module.chosen(), Some((1, area)));
        let picture = save(&mut h, dir.path());
        let k = k() as i32;
        assert_eq!(picture, second().crop(IRect::new(area.x * k, area.y * k, area.w * k, area.h * k)));

        // the same area again, by its key
        h.state_mut().module.bind_pressed("last");
        wait_for(&mut h, ScreenshotModule::is_picking);
        assert_eq!(h.state().module.chosen(), Some((1, area)));
        h.key_press(egui::Key::Escape);
        h.run();
        assert!(!h.state().module.is_picking());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_area_is_recorded_until_stop() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let set = [("screenshot.record_folder", dir.path().join("films").display().to_string().into())];
        let mut h = harness(make(dir.path(), false, ScreenshotModule::new, &set), true);
        h.run();
        // the same words as wf-recorder's, and a film that is only whole once it was asked to stop
        let exe = dir.path().join("recorder");
        let script = r##"#!/bin/bash
echo $@ > ${0}.args
for to; do :; done
film() { printf '\0\0\0\010ftyp\0\0\0\010moov' > "$to"; }
trap 'film; exit 0' INT
> ${0}.ready
while :; do sleep 0.02; done"##;
        std::fs::write(&exe, script).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        h.state_mut().module.film_with(exe.clone());
        h.state_mut().module.bind_pressed("record");
        wait_for(&mut h, ScreenshotModule::is_picking);
        drag(&mut h, pos2(W + 100.0, 100.0), pos2(W + 300.0, 200.0));
        assert!(h.state().module.is_filming() && !h.state().module.is_picking());
        assert_eq!(h.state().module.tray_actions()[0].1, "Stop recording");
        let args = dir.path().join("recorder.args");
        for _ in 0..500 {
            if args.exists() && !std::fs::read_to_string(&args).unwrap().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let args = std::fs::read_to_string(&args).unwrap();
        assert!(args.starts_with(&format!("-y -r 60 -g {},100 200x100 -f ", W + 100.0)), "{args}");
        photograph(&mut h, "screenshot_recording_dark");
        while !dir.path().join("recorder.ready").exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
        h.get_by_label("Stop").click();
        wait_for(&mut h, |m| !m.is_filming());
        let films: Vec<_> = std::fs::read_dir(dir.path().join("films")).unwrap().flatten().collect();
        assert_eq!(films.len(), 1);
        assert!(films[0].file_name().to_string_lossy().ends_with(".mp4"));
        assert!(notes(h.state()).iter().any(|n| n.starts_with("Saved as")));
    }

    #[test]
    fn drawing_and_hiding_are_in_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, true, &[("screenshot.loupe", false.into())]);
        drag(&mut h, pos2(60.0, 60.0), pos2(500.0, 280.0));
        h.key_press(egui::Key::Num0);
        h.run();
        drag(&mut h, pos2(100.0, 100.0), pos2(220.0, 160.0));
        h.key_press(egui::Key::Num4);
        h.run();
        drag(&mut h, pos2(260.0, 100.0), pos2(420.0, 200.0));
        h.key_press(egui::Key::Num8);
        h.run();
        for at in [pos2(120.0, 230.0), pos2(170.0, 230.0)] {
            h.hover_at(at);
            h.run();
            button(&mut h, at, true);
            button(&mut h, at, false);
        }
        // a hidden part gets its picture from a thread
        settle(&mut h);
        h.hover_at(pos2(300.0, 250.0));
        photograph(&mut h, "screenshot_drawing_dark");
        let picture = save(&mut h, dir.path());
        let plain = Fake::frame(0, &two_screens()[0].monitor()).crop(IRect::new(60, 60, 441, 221));
        assert_eq!(picture.get(5, 5), plain.get(5, 5), "nothing happened here");
        assert_eq!(picture.get(41, 41), picture.get(44, 44), "one square of the pixelated part");
        assert_eq!(picture.get(200, 90).map(|c| (c.r, c.g)), Some((255, 0)), "the red frame");
    }

    #[test]
    fn choosing_shows_the_size_and_the_loupe() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), true, true, &[]);
        h.hover_at(pos2(W + 120.0, 90.0));
        h.run();
        button(&mut h, pos2(W + 120.0, 90.0), true);
        h.hover_at(pos2(W + 380.0, 230.0));
        photograph(&mut h, "screenshot_choosing_light");
    }

    #[test]
    fn done_at_once_when_the_settings_say_so() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, false, &[("screenshot.after", "copy_and_save".into())]);
        h.hover_at(pos2(W + 200.0, 100.0));
        h.run();
        h.key_press(egui::Key::Space);
        h.run();
        for _ in 0..500 {
            if !h.state().module.kept().is_empty() {
                break;
            }
            h.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!h.state().module.is_picking());
        assert_eq!(saved(dir.path()), vec![second()], "the whole screen with the mouse");
    }

    #[test]
    fn a_pin_stays_where_it_was_taken() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = opened(dir.path(), false, true, &[]);
        drag(&mut h, pos2(80.0, 60.0), pos2(400.0, 260.0));
        h.key_press(egui::Key::P);
        wait_for(&mut h, |m| !m.pins().is_empty());
        let at = Rect::from_min_size(pos2(80.0, 60.0), vec2(321.0, 201.0));
        assert_eq!(h.state().module.pins(), vec![at]);
        drag(&mut h, pos2(100.0, 100.0), pos2(130.0, 110.0));
        assert_eq!(h.state().module.pins(), vec![at.translate(vec2(30.0, 10.0))]);
        let on = pos2(200.0, 150.0);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: on,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.run();
        }
        photograph(&mut h, "screenshot_pin_dark");
        h.get_by_label("Close").click();
        h.run();
        settle(&mut h);
        assert!(h.state().module.pins().is_empty());
    }
}

#[test]
fn the_screenshots_page_has_the_last_ones() {
    use lum_ui::tools::screenshot::ScreenshotModule;
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::custom(dir.path());
    paths.create_dirs().unwrap();
    let folder = paths.data.join("screenshots");
    std::fs::create_dir_all(&folder).unwrap();
    for (i, (w, h)) in [(640, 400), (300, 120), (120, 300), (64, 48), (500, 500)].into_iter().enumerate() {
        let screen = Screen::new("A", Rect::from_min_size(pos2(0.0, 0.0), vec2(w as f32, h as f32)));
        let frame = Fake::frame(i, &screen.monitor());
        // noon on different days, whatever the time zone
        let ms = 1_760_000_000_000_i64 + i as i64 * 86_400_000;
        frame.to_image().save(folder.join(format!("{ms}.png"))).unwrap();
    }
    let state = make(dir.path(), false, ScreenshotModule::new, &[]);
    let builder = Harness::builder().with_size([900.0, 520.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut h = builder.build_ui_state(
        |ui, state: &mut State<ScreenshotModule>| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            let mut cx = UiCx::new(&ctx, &state.settings);
            state.module.show(&mut cx);
            state.module.page(ui, ui.max_rect(), &mut cx);
        },
        state,
    );
    wait_for(&mut h, |m| m.kept().len() == 5);
    settle(&mut h);
    let at = pos2(120.0, 150.0);
    h.hover_at(at);
    photograph(&mut h, "screenshots_page_dark");
}
