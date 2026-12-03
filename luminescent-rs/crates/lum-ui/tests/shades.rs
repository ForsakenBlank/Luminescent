//! Pictures of the shades the Main colours tool makes before and after "Keep my colour in the shades", for a
//! blue, green, red, purple, grey and near-black background in a dark and a light theme. Pictures are compared on
//! Linux only, like `snapshots.rs`; the numbers behind them are tested in `lum-theme`.

#![allow(clippy::unwrap_used)]

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use egui_kittest::{Harness, SnapshotOptions};
use lum_theme::Rgb;
use lum_theme::tones::{self, Colours, Main};

const BACKGROUNDS: [(&str, u32); 6] = [
    ("Blue", 0x0F1E44),
    ("Green", 0x10301F),
    ("Red", 0x3A1414),
    ("Purple", 0x2A1650),
    ("Grey", 0x242424),
    ("Near black", 0x05060F),
];

const ROLES: [&str; 8] = [
    "bg_base",
    "bg_card",
    "bg_card_hover",
    "bg_frame",
    "bg_header",
    "border",
    "text_secondary",
    "text_muted",
];

fn colour(c: &Colours, key: &str) -> Color32 {
    let rgb = Rgb::parse(&c[key]).unwrap();
    Color32::from_rgb(rgb.r, rgb.g, rgb.b)
}

fn background(value: u32, light: bool) -> Rgb {
    let rgb = Rgb::from_u32(value);
    if !light {
        return rgb;
    }
    let (_, chroma, hue) = tones::oklch(rgb);
    tones::at_tone(hue, chroma * 0.4, 95.0)
}

fn row(ui: &mut Ui, label: &str, colours: &Colours) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let card = colour(colours, "bg_card");
    ui.painter().rect_filled(rect, 0.0, colour(colours, "bg_base"));
    let mut x = rect.left() + 100.0;
    for key in ROLES {
        let swatch = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(56.0, 26.0));
        ui.painter().rect_filled(swatch, 3.0, colour(colours, key));
        ui.painter().rect_stroke(swatch, 3.0, Stroke::new(1.0, Color32::from_gray(128)), StrokeKind::Inside);
        if key.starts_with("text") {
            ui.painter().rect_filled(swatch, 3.0, card);
            ui.painter().text(
                swatch.center(),
                Align2::CENTER_CENTER,
                "Aa",
                FontId::proportional(14.0),
                colour(colours, key),
            );
        }
        x += 62.0;
    }
    ui.painter().text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        colour(colours, "text_primary"),
    );
}

fn draw(ui: &mut Ui, light: bool) {
    ui.spacing_mut().item_spacing.y = 2.0;
    for (name, value) in BACKGROUNDS {
        let main =
            Main { accent: "#7B6CF6".into(), background: background(value, light).hex(), ..Main::default() };
        row(ui, &format!("{name} before"), &tones::lum_roles(&main));
        row(ui, &format!("{name} after"), &tones::lum_roles_keeping(&main));
        ui.add_space(6.0);
    }
}

fn photograph(light: bool, name: &str) {
    let builder = Harness::builder().with_size([620.0, 520.0]).with_pixels_per_point(1.0);
    let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    let mut harness = builder.build_ui(move |ui| draw(ui, light));
    harness.run();
    if cfg!(target_os = "linux") {
        harness.snapshot_options(name, &SnapshotOptions::new().threshold(1.5).max_failed_pixels(300));
    }
}

#[test]
fn shades_in_dark_themes() {
    photograph(false, "shades_dark");
}

#[test]
fn shades_in_light_themes() {
    photograph(true, "shades_light");
}
