//! Pictures of the overlay (the backdrop, the switcher, the panel with the Themes page in it, the page of a
//! module that is off) and checks of how it opens, switches and closes. Pictures are compared on Linux only, like
//! `snapshots.rs`.

#![allow(clippy::unwrap_used)]

use egui::{Key, Modifiers, Rect, pos2, vec2};
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_ui::dialog::{AskDialog, Outcome};
use lum_ui::overlay::{ChromeData, Config, MainOverlay, Out, PageFrame, PageSlot, pages};
use lum_ui::themes::demo::{Demo, Look};
use lum_ui::window::Screen;

const SIZE: [f32; 2] = [1600.0, 1000.0];
const LONG: &str = "17:30  Call the garage about the winter tyres and the squeaking brakes";

struct State {
    overlay: MainOverlay,
    config: Config,
    demo: Demo,
    out: Vec<Out>,
    /// What the Notes page has open: a question, a hotkey being recorded.
    dialog: Option<AskDialog>,
    recording: bool,
}

fn harness(dir: &tempfile::TempDir, look: Look, page: &str) -> Harness<'static, State> {
    sized(dir, look, page, SIZE, "17:30  Call the garage")
}

fn sized(
    dir: &tempfile::TempDir,
    look: Look,
    page: &str,
    size: [f32; 2],
    reminder: &str,
) -> Harness<'static, State> {
    let reminder = reminder.to_owned();
    let mut overlay = MainOverlay::default();
    let screen = Screen::new("screen", Rect::from_min_size(pos2(0.0, 0.0), vec2(size[0], size[1])));
    overlay.open(page, vec![screen], 0);
    let state = State {
        overlay,
        config: Config::default(),
        demo: Demo::new(dir.path(), look),
        out: Vec::new(),
        dialog: None,
        recording: false,
    };
    let builder = Harness::builder().with_size(size).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        move |ui, state: &mut State| {
            let ctx = ui.ctx().clone();
            state.demo.ready(&ctx);
            let State { overlay, config, demo, out, dialog, recording } = state;
            let mut page = |ui: &mut egui::Ui, slot: &PageSlot<'_>| {
                if slot.key == "themes" {
                    demo.page(ui, slot.on_desktop);
                } else if slot.key == "automation" {
                    let all = ui.interact(ui.max_rect(), ui.scope_id().with("menu"), egui::Sense::click());
                    all.context_menu(|ui| {
                        lum_ui::widgets::menu::item(ui, "Paste");
                    });
                } else if slot.extra_screen.is_none() {
                    pages::placeholder(ui, slot.key);
                }
                // as the real pages do: the question is gone from the page before the overlay looks at the keys
                if dialog.as_mut().is_some_and(|d| d.show(ui.ctx()) != Outcome::Open) {
                    *dialog = None;
                }
                if *recording && lum_ui::widgets::recorded_key(ui).is_some() {
                    *recording = false;
                }
                PageFrame { busy: dialog.is_some() || *recording }
            };
            let data = ChromeData {
                time: "14:30".into(),
                date: "MONDAY 23 NOVEMBER".into(),
                hour: 14,
                now: Some(jiff::civil::date(2026, 11, 23).at(14, 30, 5, 0)),
                status: vec![("⏰".into(), reminder.clone())],
                upcoming: vec![
                    ("⏰".into(), "17:30  Call the garage".into()),
                    ("📅".into(), "Tue 24 Nov  All day  Mum's birthday".into()),
                    ("✓".into(), "Wed 25 Nov  Task  Send the tax papers".into()),
                ],
                ..Default::default()
            };
            out.push(overlay.show(&ctx, config, &data, &mut page));
        },
        state,
    )
}

fn click_at(harness: &mut Harness<'_, State>, at: egui::Pos2) {
    harness.hover_at(at);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
}

fn photograph(harness: &mut Harness<'_, State>, name: &str) {
    harness.run();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        harness.snapshot_options(name, &options);
    }
}

#[test]
fn themes_page_dark() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(&dir, Look::Dark, "themes"), "overlay_themes_dark");
}

#[test]
fn themes_page_light() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(&dir, Look::Light, "themes"), "overlay_themes_light");
}

#[test]
fn themes_page_gradient() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(&dir, Look::Gradient, "themes"), "overlay_themes_gradient");
}

#[test]
fn the_page_of_a_module_that_is_off() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut harness(&dir, Look::Dark, "notes"), "overlay_module_off");
}

#[test]
fn the_clipboard_page_offers_to_turn_snippets_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "clipboard");
    harness.run();
    harness.get_by_label("Turn it on");
}

#[test]
fn a_page_whose_module_is_off_says_what_was_clicked() {
    use pages::Asked;
    let answer = std::rc::Rc::new(std::cell::Cell::new(None));
    let seen = answer.clone();
    let mut ready = false;
    let mut harness = Harness::builder().with_size([700.0, 500.0]).build_ui(move |ui| {
        if !std::mem::replace(&mut ready, true) {
            // the fonts are there from the next pass on
            lum_ui::fonts::install(ui.ctx());
            lum_ui::Tokens::dark().install(ui.ctx());
            return;
        }
        if let Some(asked) = pages::placeholder(ui, "timers") {
            seen.set(Some(asked));
        }
    });
    harness.run();
    harness.get_by_label("Turn it on").click();
    harness.run();
    assert_eq!(answer.take(), Some(Asked::TurnOn));
    harness.get_by_label("Open its settings").click();
    harness.run();
    assert_eq!(answer.take(), Some(Asked::Settings));
}

#[test]
fn chips_stay_beside_the_page() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut sized(&dir, Look::Dark, "themes", SIZE, LONG), "overlay_chips_beside_a_page");
}

#[test]
fn chips_and_the_clock_make_room_on_a_small_screen() {
    let dir = tempfile::tempdir().unwrap();
    photograph(&mut sized(&dir, Look::Dark, "themes", [1280.0, 720.0], LONG), "overlay_chips_small_screen");
}

#[test]
fn opening_again_during_the_fade_carries_on_from_there() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    // the demo's theme is installed on the first pass, with the animations off
    lum_ui::anim::Motion::default().install(&harness.ctx);
    harness.run();
    harness.state_mut().overlay.hide();
    harness.step();
    assert!(harness.state().overlay.is_visible() && !harness.state().overlay.is_open());
    let screens = harness.state().overlay.screens().to_vec();
    harness.state_mut().overlay.open("dashboard", screens, 0);
    harness.run();
    assert!(harness.state().overlay.is_open());
    assert!(!harness.state().out.iter().any(|o| o.closed), "it never went away in between");
}

#[test]
fn every_way_of_opening_comes_to_rest() {
    use lum_ui::overlay::OpenStyle;
    for style in [OpenStyle::Fade, OpenStyle::Drop, OpenStyle::Zoom] {
        let dir = tempfile::tempdir().unwrap();
        let mut harness = harness(&dir, Look::Dark, "themes");
        harness.state_mut().config.open_style = style;
        lum_ui::anim::Motion::default().install(&harness.ctx);
        // `run` fails when something asks for a frame every frame
        harness.run();
        harness.state_mut().overlay.hide();
        harness.run();
        assert!(harness.state().out.iter().any(|o| o.closed), "{style:?}");
    }
}

#[test]
fn it_is_quiet_once_it_is_up() {
    // `run` fails when something asks for a frame every frame
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    harness.run();
    assert!(harness.state().out.iter().any(|o| o.first_frame));
}

#[test]
fn ctrl_and_a_number_switch_pages_and_esc_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    harness.run();
    harness.key_press_modifiers(Modifiers::CTRL, Key::Num3);
    harness.run();
    assert_eq!(harness.state().overlay.current(), "themes");
    assert!(harness.state().out.iter().any(|o| o.page_shown.as_deref() == Some("themes")));
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().overlay.is_visible());
    assert!(harness.state().out.iter().any(|o| o.closed));
}

#[test]
fn esc_closes_an_open_menu_before_the_overlay() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "automation");
    harness.run();
    let at = pos2(500.0, 400.0);
    harness.hover_at(at);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run();
    harness.get_by_label("Paste");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Paste").is_none(), "the menu is gone");
    assert!(harness.state().overlay.is_visible(), "the overlay is not");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().overlay.is_visible());
}

#[test]
fn esc_that_answers_a_page_does_not_close_the_overlay_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, "notes");
    h.run();
    let id = egui::Id::unique("question");
    h.state_mut().dialog = Some(AskDialog::ask_text(id, "Rename", "Name:", "Tools"));
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().dialog.is_none(), "the question is answered");
    assert!(h.state().overlay.is_open(), "and the overlay stays");

    h.state_mut().recording = true;
    h.run();
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().recording);
    assert!(h.state().overlay.is_open(), "Esc only gave up the recording");

    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().overlay.is_visible(), "with nothing open it closes the overlay");
}

#[test]
fn esc_in_the_text_question_of_edit_mode_keeps_edit_mode() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, "dashboard");
    h.run();
    h.get_by_label_contains("Edit the layout").click();
    h.run();
    h.get_by_label("+ Add").click();
    h.run();
    h.get_by_label("Your own text").click();
    h.run();
    assert!(h.query_by_label("Cancel").is_some(), "it asks for the text");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Cancel").is_none());
    assert!(h.state().overlay.chrome.editing, "still editing the layout");
}

#[test]
fn clicking_a_page_in_the_switcher_shows_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    harness.run();
    harness.get_by_label("Clipboard").click();
    harness.run();
    assert_eq!(harness.state().overlay.current(), "clipboard");
}

#[test]
fn typing_on_the_themes_page_asks_for_the_palette() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "themes");
    harness.run();
    harness.state_mut().out.clear();
    harness.event(egui::Event::Text("ti".into()));
    harness.run();
    assert!(harness.state().out.iter().any(|o| o.palette.as_deref() == Some("ti")));
}

#[test]
fn a_click_on_the_dim_closes_it_around_a_panel_page_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    harness.run();
    click_at(&mut harness, pos2(40.0, 900.0));
    harness.run();
    assert!(harness.state().overlay.is_open(), "the Dashboard works like a desktop");
    harness.state_mut().overlay.show_page("settings");
    harness.run();
    click_at(&mut harness, pos2(40.0, 900.0));
    harness.run();
    assert!(!harness.state().overlay.is_visible());
}

#[test]
fn edit_mode_shows_the_bar_and_esc_leaves_it_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    harness.run();
    harness.get_by_label_contains("Edit the layout").click();
    harness.run();
    assert!(harness.state().overlay.chrome.editing);
    let saved =
        harness.state().out.iter().find_map(|o| o.chrome.clone()).expect("the default layout is saved");
    assert_eq!(saved.len(), 3);
    photograph(&mut harness, "overlay_chrome_editing");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!harness.state().overlay.chrome.editing);
    assert!(harness.state().overlay.is_open(), "Esc left edit mode only");
}

#[test]
fn dragging_an_element_moves_it_on_the_grid() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    harness.run();
    harness.state_mut().overlay.chrome.set_editing(true, true);
    harness.run();
    let start = pos2(60.0, 50.0);
    harness.hover_at(start);
    harness.event(egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    for step in 1..=5 {
        harness.hover_at(start + vec2(30.0 * step as f32, 21.0 * step as f32));
        harness.run();
    }
    let end = start + vec2(150.0, 105.0);
    harness.event(egui::Event::PointerButton {
        pos: end,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    harness.run();
    let saved = harness.state().out.iter().rev().find_map(|o| o.chrome.clone()).unwrap();
    let logo = saved.iter().find(|v| v["kind"] == "logo").unwrap();
    assert_eq!(
        (logo["x"].as_i64(), logo["y"].as_i64()),
        (Some(176), Some(128)),
        "30 + 150 and 24 + 105, on 8 px"
    );
    harness.key_press_modifiers(Modifiers::CTRL, Key::Z);
    harness.run();
    let saved = harness.state().out.iter().rev().find_map(|o| o.chrome.clone()).unwrap();
    let logo = saved.iter().find(|v| v["kind"] == "logo").unwrap();
    assert_eq!((logo["x"].as_f64(), logo["y"].as_f64()), (Some(30.0), Some(24.0)), "Ctrl+Z puts it back");
}

#[test]
fn the_welcome_tour_is_drawn_over_the_dashboard_and_esc_ends_it_first() {
    use lum_ui::overlay::{Tour, TourAct};
    let tour = || Tour {
        overlay: "ctrl+shift+space".into(),
        palette: "ctrl+k".into(),
        cheat_sheet: "super+slash".into(),
    };
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    harness.state_mut().overlay.tour = Some(tour());
    photograph(&mut harness, "overlay_tour_dark");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().overlay.tour.is_none() && harness.state().overlay.is_open());
    harness.state_mut().overlay.tour = Some(tour());
    harness.run();
    harness.get_by_label("Add your first item").click();
    harness.run();
    assert!(harness.state().out.iter().any(|o| o.tour == Some(TourAct::AddItem)));
    assert!(harness.state().overlay.tour.is_none());
}

#[test]
fn the_welcome_tour_on_a_small_light_screen() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = sized(&dir, Look::Light, "dashboard", [900.0, 960.0], "17:30  Call the garage");
    harness.state_mut().overlay.tour = Some(lum_ui::overlay::Tour::default());
    photograph(&mut harness, "overlay_tour_small_light");
}

#[test]
fn what_is_coming_up_is_an_element_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let mut harness = harness(&dir, Look::Dark, "dashboard");
    harness.state_mut().config.chrome_items =
        vec![serde_json::json!({"id": "a", "kind": "upcoming", "x": 40, "y": 40, "scale": 1.0})];
    photograph(&mut harness, "overlay_coming_up_dark");
}

#[test]
fn a_page_as_large_as_the_screen_on_a_tinted_backdrop_with_a_clock_of_its_own() {
    use lum_ui::overlay::{PagePlace, PageSize, backdrop};
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(&dir, Look::Dark, "themes");
    let state = h.state_mut();
    state.config.page_size = PageSize::Compact;
    state.config.page_place = PagePlace::Right;
    state.config.backdrop = backdrop::Look {
        pattern: Some(lum_theme::style::Dots::Lines),
        halo: false,
        tint: 0.6,
        vignette: true,
    };
    state.config.chrome_items = vec![serde_json::json!({
        "id": "c", "kind": "clock", "x": 40, "y": 60, "scale": 2.0, "format": "12s", "date_format": "short",
        "colour": "accent", "align": "right",
    })];
    photograph(&mut h, "overlay_compact_right_dark");
    h.state_mut().config.page_sizes = vec![("themes".to_owned(), PageSize::Full)];
    h.run();
    let panel = h.get_by_label("New folder").rect();
    assert!(panel.max.x > 1300.0, "{panel}");
}
