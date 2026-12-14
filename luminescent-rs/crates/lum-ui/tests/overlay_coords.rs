//! Where the overlay puts its pages on a monitor that does not start at x 0 and has bars on every side: the
//! owner's main screen is at x 1920 with Caelestia keeping 60 px on the left and 10 px elsewhere. Pages draw in
//! window coordinates and only dialogs use the desktop ones (audit R1, R2).

#![allow(clippy::unwrap_used)]

use egui::{Rect, pos2, vec2};
use lum_ui::overlay::{ChromeData, Config, MainOverlay, PageFrame, PageSlot};
use lum_ui::window::Screen;

const SIZE: egui::Vec2 = egui::Vec2::new(1600.0, 1000.0);

fn caelestia_screen(x: f32) -> Screen {
    let rect = Rect::from_min_size(pos2(x, 0.0), SIZE);
    let mut screen = Screen::new("HDMI-A-2", rect);
    screen.work = Rect::from_min_max(rect.min + vec2(60.0, 10.0), rect.max - vec2(10.0, 10.0));
    screen
}

#[derive(Debug, Clone, Copy)]
struct Seen {
    drawn_in: Rect,
    on_desktop: Rect,
    to_desktop: egui::Vec2,
}

fn draw(page: &str, screen: Screen) -> Seen {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(true);
    lum_ui::setup(&ctx, lum_ui::Tokens::dark());
    lum_ui::Motion::off().install(&ctx);
    let mut overlay = MainOverlay::default();
    overlay.open(page, vec![screen], 0);
    let mut seen = None;
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), SIZE)),
            ..Default::default()
        };
        let _ = lum_ui::headless_pass(&ctx, input, |ui| {
            let ctx = ui.ctx().clone();
            let mut page = |ui: &mut egui::Ui, slot: &PageSlot<'_>| {
                if slot.extra_screen.is_none() {
                    seen = Some(Seen {
                        drawn_in: ui.max_rect(),
                        on_desktop: slot.on_desktop,
                        to_desktop: slot.to_desktop,
                    });
                }
                PageFrame::default()
            };
            overlay.show(&ctx, &Config::default(), &ChromeData::default(), &mut page);
        });
    }
    seen.expect("the page was drawn")
}

#[test]
fn a_panel_page_on_a_screen_at_x_1920_draws_inside_the_window() {
    let screen = caelestia_screen(1920.0);
    let seen = draw("settings", screen.clone());
    let window = Rect::from_min_size(pos2(0.0, 0.0), SIZE);
    assert!(window.contains_rect(seen.drawn_in), "the page's own rect {:?} is off the window", seen.drawn_in);
    // the desktop rect is the same place, moved by the screen's corner: never what a page should draw into
    assert!(!window.contains_rect(seen.on_desktop));
    assert_eq!(seen.drawn_in.translate(seen.to_desktop), seen.on_desktop);
    assert_eq!(seen.to_desktop, vec2(1920.0, 0.0));
}

#[test]
fn the_page_keeps_clear_of_a_bar_on_the_left() {
    let screen = caelestia_screen(1920.0);
    for page in ["settings", "automation"] {
        let seen = draw(page, screen.clone());
        assert!(seen.drawn_in.min.x >= 60.0, "{page} starts under the left bar: {:?}", seen.drawn_in);
        assert!(seen.drawn_in.max.x <= SIZE.x - 10.0, "{page} runs under the right bar: {:?}", seen.drawn_in);
        assert!(screen.work.contains_rect(seen.on_desktop), "{page} on the desktop: {:?}", seen.on_desktop);
    }
}

#[test]
fn a_point_of_the_window_maps_to_the_same_desktop_point_on_either_screen() {
    for x in [0.0, 1920.0] {
        let seen = draw("dashboard", caelestia_screen(x));
        let press = pos2(300.0, 200.0);
        assert_eq!(press + seen.to_desktop, pos2(x + 300.0, 200.0));
    }
}
