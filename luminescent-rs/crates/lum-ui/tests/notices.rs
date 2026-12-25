//! The Notifications page and the buttons on a card.

#![allow(clippy::unwrap_used)]

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lum_core::notices::Notices;
use lum_ui::Tokens;
use lum_ui::notices::{self, Out};
use lum_ui::toast::{Look, Toasts};

struct State {
    notices: Notices,
    toasts: Toasts,
    outs: Vec<Out>,
    actions: Vec<String>,
    ready: bool,
}

const DAY: i64 = 86_400_000;

fn harness(dir: &std::path::Path) -> Harness<'static, State> {
    let mut notices = Notices::load(&dir.join("notifications.json"));
    // midday, so that no time zone moves it to another day
    let noon = 1_795_694_400_000;
    notices.add("Reminders", "Bins out", false, noon - DAY);
    notices.add("Text Grab failed", "Tesseract is not installed.", false, noon);
    for _ in 0..3 {
        notices.add("Colour Picker", "#FF8800 copied", true, noon + 60_000);
    }
    let state =
        State { notices, toasts: Toasts::default(), outs: Vec::new(), actions: Vec::new(), ready: false };
    let builder = Harness::builder().with_size([820.0, 460.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                state.ready = true;
            }
            let today = jiff::civil::date(2026, 11, 26);
            let out = notices::page(ui, ui.max_rect(), &mut state.notices, false, true, today);
            if out != Out::default() {
                state.outs.push(out);
            }
            let ctx = ui.ctx().clone();
            let screen = ui.max_rect();
            state.actions.extend(state.toasts.show(&ctx, &Look::default(), screen, &[]).action);
        },
        state,
    )
}

#[test]
fn the_page_lists_them_by_day_and_copies_and_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(dir.path());
    h.run();
    if cfg!(target_os = "linux") {
        h.snapshot("notices_page_dark");
    }
    h.get_by_role_and_label(egui::Role::Switch, "Do not disturb").click();
    h.run();
    h.query_all_by_label("Copy the text").next().unwrap().click();
    h.run();
    h.query_all_by_label("Delete").next().unwrap().click();
    h.run();
    let outs = &h.state().outs;
    assert_eq!(outs[0].quiet, Some(true));
    assert_eq!(outs[1].copy.as_deref(), Some("Colour Picker\n#FF8800 copied"));
    assert_eq!(h.state().notices.list().len(), 2);
    h.get_by_label("Clear all").click();
    h.run();
    assert!(h.query_by_label_contains("No notifications").is_some());
}

#[test]
fn a_cards_button_says_what_it_is_for_and_closes_the_card() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(dir.path());
    let actions = [("Update now", "app:update"), ("Skip", "app:skip")];
    let actions = actions.map(|(a, b)| (a.to_owned(), b.to_owned()));
    let text = "You have 2.0.5. Your notes and settings are kept.";
    h.state_mut().toasts.push_with("Luminescent v2.0.6 is out", text, 8000, &actions, &Look::default());
    h.run_steps(4);
    if cfg!(target_os = "linux") {
        h.snapshot("toast_with_buttons_dark");
    }
    h.get_by_label("Update now").click();
    h.run_steps(4);
    assert_eq!(h.state().actions, ["app:update"]);
    assert!(h.state().toasts.is_empty());
}
