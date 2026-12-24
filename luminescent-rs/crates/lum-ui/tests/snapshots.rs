//! Pictures of the widget gallery and the dialogs in Dark and Light, compared with the ones in
//! `tests/snapshots/`. After a change to the look, look at the `.new.png` files, and if they are right run
//! `UPDATE_SNAPSHOTS=1 cargo test -p lum-ui --test snapshots` and commit the pictures.
//!
//! Only Linux compares pixels (CI draws with Mesa's lavapipe there). Other systems' software renderers smooth
//! edges a little differently, so there the gallery is built and stepped but not photographed.

#![allow(clippy::unwrap_used)]

use egui_kittest::{Harness, SnapshotOptions, SnapshotResults};
use lum_ui::Tokens;
use lum_ui::gallery::Gallery;
use lum_ui::widgets::icons::{IconLook, IconStyle};

fn harness(gallery: Gallery, height: f32) -> Harness<'static, Gallery> {
    let builder = Harness::builder().with_size([1280.0, height]).with_pixels_per_point(1.0);
    // only Linux takes pictures, so only Linux needs a GPU adapter (CI's Windows runners may have none)
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(|ui, gallery: &mut Gallery| gallery.ui(ui), gallery)
}

fn photograph(harness: &mut Harness<'_, Gallery>, name: &str) {
    harness.run();
    if cfg!(target_os = "linux") {
        // a little slack for Mesa versions that round an edge pixel differently
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(200);
        harness.snapshot_options(name, &options);
    }
}

#[test]
fn gallery_dark() {
    photograph(&mut harness(Gallery::still(false), 1420.0), "gallery_dark");
}

#[test]
fn gallery_light() {
    photograph(&mut harness(Gallery::still(true), 1420.0), "gallery_light");
}

#[test]
fn dialogs() {
    let mut results = SnapshotResults::new();
    for (light, theme) in [(false, "dark"), (true, "light")] {
        for (which, name) in [(2, "confirm"), (4, "ask_text")] {
            let mut gallery = Gallery::still(light);
            gallery.panel.close();
            gallery.open_dialog(which);
            let mut harness = harness(gallery, 700.0);
            photograph(&mut harness, &format!("dialog_{name}_{theme}"));
            results.extend_harness(&mut harness);
        }
    }
    results.unwrap();
}

fn icons(name: &str, tokens: fn() -> Tokens, style: IconStyle, weight: f32) {
    let mut ready = false;
    let builder = Harness::builder().with_size([1200.0, 900.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut h = builder.build_ui(|ui| {
        if !std::mem::replace(&mut ready, true) {
            lum_ui::fonts::install(ui.ctx());
            tokens().install(ui.ctx());
            lum_ui::fonts::follow_icons(ui.ctx(), IconLook { style, weight });
            // the fonts are there from the next pass on
            return;
        }
        lum_ui::gallery::icon_sheet(ui);
    });
    h.run();
    if cfg!(target_os = "linux") {
        h.snapshot_options(name, &SnapshotOptions::new().threshold(1.5).max_failed_pixels(300));
    }
}

#[test]
fn every_icon_as_lines() {
    icons("icons_line_light", Tokens::light, IconStyle::Line, 1.7);
}

#[test]
fn every_icon_as_bold_lines() {
    icons("icons_bold_dark", Tokens::dark, IconStyle::Line, 2.2);
}

#[test]
fn every_icon_filled() {
    icons("icons_filled_dark", Tokens::dark, IconStyle::Filled, 1.7);
}

/// The gallery in a style a theme brings and with what Settings → Appearance says about shapes.
fn styled(name: &str, preset: &str, prepare: impl Fn(&mut Tokens)) {
    let (_, radius, style) = lum_theme::style::presets().into_iter().find(|p| p.0 == preset).unwrap();
    let mut tokens = Tokens::dark();
    tokens.p.radius = radius as u8;
    tokens.p.style = lum_theme::style::Style::from_value(Some(&style));
    prepare(&mut tokens);
    let mut gallery = Gallery::still(false);
    gallery.panel.close();
    let builder = Harness::builder().with_size([1100.0, 1000.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut h = builder.build_ui(|ui| {
        gallery.ui(ui);
        tokens.clone().install(ui.ctx());
    });
    h.run_steps(4);
    if cfg!(target_os = "linux") {
        h.snapshot_options(name, &SnapshotOptions::new().threshold(1.5).max_failed_pixels(300));
    }
}

#[test]
fn a_sharp_theme_squares_everything_and_compact_fits_big_text() {
    styled("style_sharp_compact_dark", "Sharp", |t| {
        t.density = 0.85;
        t.text_scale = 1.6;
    });
}

#[test]
fn a_soft_theme_with_roomy_controls() {
    styled("style_soft_roomy_dark", "Soft", |t| {
        t.density = 1.15;
        t.p.radius = 24;
    });
}

#[test]
fn a_terminal_theme() {
    styled("style_terminal_dark", "Terminal", |_| {});
}
