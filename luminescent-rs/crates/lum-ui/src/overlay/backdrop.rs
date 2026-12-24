//! What every screen of the overlay shows behind the pages: the dim, the theme's background picture, the dot
//! grid and, on the screen with the switcher, the halo hanging from the top edge.
//!
//! In the Python app this was painted once into a full-screen pixmap per screen. Here each layer is a texture
//! made once (the dot tile, the halo, the glow, the picture decoded on its own thread) and a frame draws a
//! handful of quads, which costs the same as one blit without a full-screen texture per screen in memory.

use egui::{Color32, Painter, Pos2, Rect, StrokeKind, pos2, vec2};

use super::nav::Room;
use crate::gif::Gifs;
use crate::paint;
use crate::theme::{Role, Tokens};
use crate::themes::pictures::Pictures;
use crate::widgets::dim;
use crate::window::Edge;

/// Big enough for a 4K screen; anything larger is shrunk on its decoding thread.
const LARGEST_PICTURE: u32 = 3840;
/// A GIF background is kept at a smaller size: every frame is a whole picture in memory.
const LARGEST_GIF: u32 = 1280;

#[derive(Debug)]
pub struct Backdrop {
    pictures: Pictures,
    gifs: Gifs,
    /// The picture shown now and the one before it (on its way out while a theme change blends).
    shown: [String; 2],
}

impl Default for Backdrop {
    fn default() -> Backdrop {
        Backdrop {
            pictures: Pictures::with_largest(LARGEST_PICTURE),
            gifs: Gifs::with_largest(LARGEST_GIF),
            shown: Default::default(),
        }
    }
}

impl Backdrop {
    /// Paints one screen's backdrop: `rect` is the whole monitor, and nothing is painted past `edge`.
    pub fn paint(&mut self, painter: &Painter, rect: Rect, edge: &Edge, tokens: &Tokens, dim_amount: f32) {
        let painter = &painter.with_clip_rect(painter.clip_rect().intersect(edge.reach()));
        dim::scrim_to_edge(painter, edge, tokens, dim_amount.clamp(0.02, 1.0));
        // inside the border's rounded corners only, so its corners and the dim meet without a gap or overlap
        let within = edge.rounded();
        if !tokens.performance {
            self.picture(painter, rect, within, tokens);
        }
        paint::dot_grid_within(painter, rect, within, tokens);
    }

    /// Starts decoding the theme's picture ahead of the first open (prewarm), so it is there on the first frame.
    pub fn prepare(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        if !tokens.performance {
            let path = &tokens.p.background_image;
            if is_gif(path) {
                let _ = self.gifs.frame(ctx, path, tokens.gif_speed);
            }
            let _ = self.pictures.get(ctx, path);
        }
    }

    /// The picture scaled to cover the whole screen and centred, like `KeepAspectRatioByExpanding`.
    fn picture(&mut self, painter: &Painter, rect: Rect, within: Option<(Rect, f32)>, tokens: &Tokens) {
        let path = &tokens.p.background_image;
        if *path != self.shown[0] {
            let [now, before] = &mut self.shown;
            std::mem::swap(now, before);
            now.clone_from(path);
            let keep = [now.as_str(), before.as_str()];
            self.pictures.keep(&keep);
            self.gifs.keep(&keep);
        }
        // a GIF plays, and shows the still picture while its frames load
        let playing =
            if is_gif(path) { self.gifs.frame(painter.ctx(), path, tokens.gif_speed) } else { None };
        let (id, size) = match playing {
            Some(frame) => frame,
            None => match self.pictures.get(painter.ctx(), path) {
                Some(texture) => (texture.id(), texture.size_vec2()),
                None => return,
            },
        };
        if size.x <= 0.0 || size.y <= 0.0 {
            return;
        }
        let scale = (rect.width() / size.x).max(rect.height() / size.y);
        let shown = size * scale;
        let at = rect.center() - shown / 2.0;
        let opacity = tokens.p.image_opacity.clamp(0.0, 1.0);
        let tint = Color32::from_white_alpha((opacity * 255.0).round() as u8);
        let whole = Rect::from_min_size(at, shown);
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        match within {
            Some((clip, round)) => paint::image_rounded(painter, id, whole, uv, tint, clip, round),
            None => {
                painter.image(id, whole, uv, tint);
            }
        }
    }
}

fn is_gif(path: &str) -> bool {
    path.to_lowercase().ends_with(".gif")
}

/// The panel the pages other than the Dashboard sit in: its glow and ring on the backdrop, the background
/// (a little see-through when the theme has a picture) and a 1 px border.
pub fn panel(painter: &Painter, rect: Rect, tokens: &Tokens) {
    painter.extend(tokens.page_shadow(rect, tokens.r()));
    paint::panel_glow(painter, rect, tokens);
    let see_through = if tokens.p.background_image.is_empty() || tokens.performance { 1.0 } else { 0.9 };
    paint::fill(painter, rect, tokens.r(), tokens, Role::BgBase, see_through);
    painter.rect_stroke(rect, tokens.r(), tokens.p.line(), StrokeKind::Inside);
}

/// Where the panel goes in `area`, the part of the screen the overlay lays itself out in: at most 1180 x 780,
/// centred, clear of the navigation bar.
pub fn panel_rect(area: Rect, bar: &Room) -> Rect {
    // the ✕ and ✎ are in the top corner whichever edge the bar is on
    const TOP: f32 = 72.0;
    const BOTTOM: f32 = 56.0;
    let top = if bar.top > 0.0 { (bar.top + 46.0).max(96.0) } else { TOP };
    let bottom = if bar.bottom > 0.0 { (bar.bottom + 24.0).max(BOTTOM) } else { BOTTOM };
    let beside = |taken: f32| if taken > 0.0 { taken + 20.0 } else { 0.0 };
    let (left, right) = (beside(bar.left), beside(bar.right));
    let wide = area.width() - left - right;
    let w = 1180.0_f32.min((wide * 0.84).floor());
    let h = 780.0_f32.min(area.height() - top - bottom).max(200.0);
    let x = left + ((wide - w) / 2.0).floor();
    // a little under the middle when a bar hangs over it
    let nudge = if bar.top > 0.0 { 20.0 } else { 0.0 };
    let lowest = (area.height() - bottom - h).max(top);
    let y = (((area.height() - h) / 2.0).floor() + nudge).clamp(top, lowest);
    Rect::from_min_size(area.min + vec2(x, y), vec2(w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_sits_below_the_switcher_and_keeps_its_size_limits() {
        let bar = Room { top: 50.0, ..Room::default() };
        let r = panel_rect(Rect::from_min_size(Pos2::ZERO, vec2(2560.0, 1440.0)), &bar);
        assert_eq!(r.size(), vec2(1180.0, 780.0));
        assert_eq!(r.min.x, 690.0);
        assert_eq!(r.min.y, 350.0);
        let small = panel_rect(Rect::from_min_max(pos2(0.0, 40.0), pos2(1280.0, 720.0)), &bar);
        assert_eq!(small.width(), 1075.0);
        assert_eq!(small.min.y, 40.0 + 96.0);
        assert!(small.max.y <= 720.0 - 56.0 + 0.5);
        for bar in [
            Room { bottom: 90.0, ..Room::default() },
            Room { left: 70.0, ..Room::default() },
            Room { right: 180.0, ..Room::default() },
            Room { top: 110.0, ..Room::default() },
        ] {
            let area = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
            let r = panel_rect(area, &bar);
            assert!(bar.leave(area).shrink(16.0).contains_rect(r), "{r:?} is under the bar: {bar:?}");
        }
    }
}
