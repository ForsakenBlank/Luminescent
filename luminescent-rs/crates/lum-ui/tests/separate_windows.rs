//! What only shows with real separate windows: where a question is drawn, and which window a key belongs to.

#![allow(clippy::unwrap_used)]

mod windows;

use egui::{Key, Rect, pos2, vec2};
use lum_ui::overlay::{ChromeData, Config, MainOverlay, PageFrame, PageSlot, covering};
use lum_ui::themes::demo::{Demo, Look};
use lum_ui::window::Screen;
use windows::{Windows, key};

const EDITOR: &str = "Theme settings";

fn frame(w: &mut Windows, demo: &mut Demo, target: &str, events: Vec<egui::Event>) {
    w.frame_with(target, events, |ui| {
        let ctx = ui.ctx().clone();
        demo.ready(&ctx);
        demo.windows(&ctx);
    });
}

fn click(w: &mut Windows, demo: &mut Demo, target: &str, name: &str) {
    for events in w.click_on(target, name) {
        frame(w, demo, target, events);
    }
    frame(w, demo, target, Vec::new());
}

/// The theme editor with a change in it.
fn changed_editor(dir: &tempfile::TempDir) -> (Windows, Demo) {
    let (mut w, mut demo) = (Windows::new(), Demo::new(dir.path(), Look::Dark));
    demo.edit_active();
    for _ in 0..3 {
        frame(&mut w, &mut demo, EDITOR, Vec::new());
    }
    click(&mut w, &mut demo, EDITOR, "Colours");
    let tool = "Light ⇄ dark";
    click(&mut w, &mut demo, EDITOR, tool);
    click(&mut w, &mut demo, tool, "Use these colours");
    for _ in 0..2 {
        frame(&mut w, &mut demo, EDITOR, Vec::new());
    }
    assert!(w.window_of("UNSAVED CHANGES").is_some(), "the colours were flipped");
    (w, demo)
}

#[test]
fn the_theme_editor_asks_in_its_own_window() {
    let dir = tempfile::tempdir().unwrap();
    let (mut w, mut demo) = changed_editor(&dir);
    click(&mut w, &mut demo, EDITOR, "Cancel");
    let asked = w.window_of("Keep editing").expect("it asks before dropping the changes");
    assert!(asked.contains(EDITOR), "the question is in {asked:?}");
    click(&mut w, &mut demo, EDITOR, "Discard");
    assert!(w.open().is_empty(), "still open: {:?}", w.open());
}

#[test]
fn esc_in_the_theme_editor_asks_and_a_second_one_keeps_editing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut w, mut demo) = changed_editor(&dir);
    frame(&mut w, &mut demo, EDITOR, key(Key::Escape));
    // the first frame of a dialog only measures it
    frame(&mut w, &mut demo, EDITOR, Vec::new());
    frame(&mut w, &mut demo, EDITOR, Vec::new());
    assert!(w.window_of("Keep editing").is_some_and(|t| t.contains(EDITOR)));
    frame(&mut w, &mut demo, EDITOR, key(Key::Escape));
    frame(&mut w, &mut demo, EDITOR, Vec::new());
    assert!(w.window_of("Keep editing").is_none(), "Esc answers the question");
    assert!(w.window_of("UNSAVED CHANGES").is_some(), "and the editor stays open");
}

#[test]
fn enter_saves_in_the_window_it_is_pressed_in() {
    let dir = tempfile::tempdir().unwrap();
    let (mut w, mut demo) = changed_editor(&dir);
    frame(&mut w, &mut demo, EDITOR, key(Key::Enter));
    frame(&mut w, &mut demo, EDITOR, Vec::new());
    assert!(w.open().is_empty(), "saved and closed, but these are open: {:?}", w.open());
}

// here and not with the other overlay tests: those run side by side and share what this one reads
#[test]
fn cards_know_when_the_overlay_covers_everything_and_when_it_is_gone() {
    let ctx = egui::Context::default();
    lum_ui::setup(&ctx, lum_ui::Tokens::dark());
    lum_ui::Motion::off().install(&ctx);
    lum_ui::window::install_layers(&ctx, true);
    let config = Config { over_bars: true, ..Config::default() };
    let mut overlay = MainOverlay::default();
    overlay.open(
        "settings",
        vec![Screen::new("DP-1", Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 1000.0)))],
        0,
    );
    let frame = |overlay: &mut MainOverlay| {
        let mut closed = false;
        let _ = lum_ui::headless_pass(&ctx, egui::RawInput::default(), |ui| {
            let mut page = |_: &mut egui::Ui, _: &PageSlot<'_>| PageFrame::default();
            closed = overlay.show(ui.ctx(), &config, &ChromeData::default(), &mut page).closed;
        });
        closed
    };
    frame(&mut overlay);
    assert!(covering());
    overlay.hide();
    assert!((0..5).any(|_| frame(&mut overlay)), "it closes");
    assert!(!covering(), "nobody asks the overlay again until it opens");
}
