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
    canvas: Rect,
    on_desktop: Rect,
    to_desktop: egui::Vec2,
    /// The first and the last page's name in the switcher, and the ✕.
    first_tab: Rect,
    last_tab: Rect,
    close: Rect,
}

fn draw(page: &str, screen: Screen) -> Seen {
    draw_with(page, screen, &Config::default())
}

fn draw_with(page: &str, screen: Screen, config: &Config) -> Seen {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(true);
    lum_ui::setup(&ctx, lum_ui::Tokens::dark());
    lum_ui::Motion::off().install(&ctx);
    ctx.enable_accesskit();
    let mut overlay = MainOverlay::default();
    overlay.open(page, vec![screen], 0);
    let mut seen = None;
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), SIZE)),
            ..Default::default()
        };
        let out = lum_ui::headless_pass(&ctx, input, |ui| {
            let ctx = ui.ctx().clone();
            let mut page = |ui: &mut egui::Ui, slot: &PageSlot<'_>| {
                if slot.extra_screen.is_none() {
                    seen = Some(Seen {
                        canvas: slot.canvas,
                        first_tab: Rect::NOTHING,
                        last_tab: Rect::NOTHING,
                        close: Rect::NOTHING,
                        drawn_in: ui.max_rect(),
                        on_desktop: slot.on_desktop,
                        to_desktop: slot.to_desktop,
                    });
                }
                PageFrame::default()
            };
            overlay.show(&ctx, config, &ChromeData::default(), &mut page);
        });
        let place = |name: &str| {
            let update = out.platform_output.accesskit_update.as_ref()?;
            let node = update.nodes.iter().find(|(_, n)| n.label().is_some_and(|l| l.starts_with(name)))?;
            let b = node.1.bounds()?;
            Some(Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32)))
        };
        if let Some(seen) = &mut seen {
            seen.first_tab = place("Dashboard").unwrap_or(Rect::NOTHING);
            seen.last_tab = place("Settings").unwrap_or(Rect::NOTHING);
            seen.close = place("Hide (Esc)").unwrap_or(Rect::NOTHING);
        }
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

#[test]
fn the_switcher_hangs_from_the_top_of_what_the_overlay_covers() {
    let screen = caelestia_screen(1920.0);
    let clear = Config::default();
    let covering = Config { over_bars: true, ..Config::default() };
    let beside = draw_with("settings", screen.clone(), &clear);
    let over = draw_with("settings", screen.clone(), &covering);
    let middle = |s: &Seen| (s.first_tab.min.x + s.last_tab.max.x) / 2.0;
    // 2 px of accent line and 6 px of room above the pills
    assert_eq!(beside.first_tab.min.y, 10.0 + 8.0, "below Caelestia's border");
    assert_eq!(over.first_tab.min.y, 8.0, "at the very top once that is covered");
    assert!((middle(&beside) - (60.0 + 1590.0) / 2.0).abs() <= 1.0, "{}", middle(&beside));
    assert!((middle(&over) - 800.0).abs() <= 1.0, "in the middle of the monitor: {}", middle(&over));
    assert!((over.drawn_in.center().x - middle(&over)).abs() <= 1.0, "the page is on the same axis");
    assert_eq!(over.close.max.x - beside.close.max.x, 10.0, "the ✕ goes to the corner with it");
    assert_eq!(beside.close.min.y - over.close.min.y, 10.0);
}

#[test]
fn the_dashboards_boxes_stay_where_they_are_when_the_bars_are_covered() {
    let screen = caelestia_screen(0.0);
    let over = Config { over_bars: true, ..Config::default() };
    let canvas = draw("dashboard", screen.clone()).canvas;
    assert_eq!(draw_with("dashboard", screen, &over).canvas, canvas);
}
