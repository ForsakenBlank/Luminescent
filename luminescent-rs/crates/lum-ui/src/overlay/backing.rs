//! What is drawn behind words that sit straight on the overlay (the clock, the logo, the hotkey, the dashboard's
//! hints). With a light dim they would be read against the wallpaper itself, and no text colour works on every
//! wallpaper.

use egui::epaint::Shadow;
use egui::{Context, Id, Rect, Shape, Stroke, StrokeKind, vec2};

use crate::theme::{Tokens, alpha};

/// `ui.chrome_backing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Backing {
    None,
    #[default]
    Shadow,
    Pill,
}

/// How strong the soft patch is in its middle: enough for 4.5:1 on a white or a black wallpaper.
const SHADOW: f32 = 0.52;

impl Backing {
    pub fn from_key(key: &str) -> Backing {
        match key {
            "none" => Backing::None,
            "pill" => Backing::Pill,
            _ => Backing::Shadow,
        }
    }

    /// The overlay says it once a frame, and whatever draws on it asks.
    pub(super) fn install(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Id::unique("lum-overlay-backing"), self));
    }

    pub fn of(ctx: &Context) -> Backing {
        ctx.data(|d| d.get_temp(Id::unique("lum-overlay-backing"))).unwrap_or_default()
    }

    /// The backing for words that take up `rect`.
    pub fn shape(self, rect: Rect, tokens: &Tokens) -> Shape {
        match self {
            Backing::None => Shape::Noop,
            Backing::Shadow => {
                let shadow =
                    Shadow { offset: [0, 0], blur: 32, spread: 13, color: alpha(tokens.scrim(), SHADOW) };
                shadow.as_shape(rect, 14).into()
            }
            Backing::Pill => {
                let rect = rect.expand2(vec2(12.0, 6.0));
                let radius = (rect.height() / 2.0).min(13.0);
                let stroke = Stroke::new(1.0, tokens.p.border);
                egui::epaint::RectShape::new(
                    rect,
                    radius,
                    alpha(tokens.p.bg_base, 0.88),
                    stroke,
                    StrokeKind::Inside,
                )
                .into()
            }
        }
    }
}

/// Draws words straight on the overlay, backed and in a colour meant for reading.
pub fn words(ui: &egui::Ui, at: egui::Pos2, galley: std::sync::Arc<egui::Galley>, tokens: &Tokens) {
    let rect = Rect::from_min_size(at, galley.size());
    ui.painter().add(Backing::of(ui.ctx()).shape(rect, tokens));
    ui.painter().galley(at, galley, tokens.p.text_primary);
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::*;

    fn over(top: Color32, a: f32, under: Color32) -> Color32 {
        let mix = |t: u8, u: u8| (f32::from(t) * a + f32::from(u) * (1.0 - a)).round() as u8;
        Color32::from_rgb(mix(top.r(), under.r()), mix(top.g(), under.g()), mix(top.b(), under.b()))
    }

    fn rgb(c: Color32) -> lum_theme::Rgb {
        lum_theme::Rgb::new(c.r(), c.g(), c.b())
    }

    #[test]
    fn the_words_can_be_read_on_any_wallpaper_with_a_light_dim() {
        for tokens in [Tokens::dark(), Tokens::light()] {
            for wallpaper in [Color32::WHITE, Color32::from_gray(128), Color32::BLACK] {
                let dimmed = over(tokens.scrim(), 0.27, wallpaper);
                let behind = over(tokens.scrim(), SHADOW, dimmed);
                let ratio = lum_theme::picker::contrast(rgb(tokens.p.text_primary), rgb(behind));
                assert!(ratio >= 4.5, "{ratio:.2}:1 on {wallpaper:?}, light: {}", tokens.p.is_light());
            }
        }
    }
}
