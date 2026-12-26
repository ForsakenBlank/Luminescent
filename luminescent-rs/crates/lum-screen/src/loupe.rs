//! The colour picker's loupe: 11 x 11 real pixels at 13 times their size on a card that follows the mouse,
//! the hex and RGB of the centre pixel under it.

use lum_theme::colour::Rgb;

use crate::{Frame, IRect, Point};

/// How the loupe is set: how big a pixel is drawn, and how many there are across (and down). The middle one is the
/// colour you get, so it is an odd number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Loupe {
    pub zoom: i32,
    pub cells: i32,
    /// Another line under the colour: how it compares with the last pick.
    pub compares: bool,
}

pub const ZOOMS: std::ops::RangeInclusive<i32> = 5..=32;
/// The text under the pixels needs this much.
const LEAST_W: i32 = 156;
pub const PAD: i32 = 6;
/// The part under the pixels with the swatch, the hex and the RGB.
pub const FOOT_H: i32 = 41;
/// The most the pixels take, or big ones and many of them fill the screen.
const LARGEST: i32 = 420;
const COMPARE_H: i32 = 26;
const OFFSET: i32 = 30;

impl Default for Loupe {
    fn default() -> Loupe {
        Loupe { zoom: 13, cells: 11, compares: false }
    }
}

impl Loupe {
    pub fn new(zoom: i64, cells: i64) -> Loupe {
        let zoom = zoom.clamp(i64::from(*ZOOMS.start()), i64::from(*ZOOMS.end())) as i32;
        let most = (LARGEST / zoom).max(5);
        Loupe { zoom, cells: ((cells.clamp(5, 31) as i32).min(most) - 1) | 1, compares: false }
    }

    /// The wheel: pixels get bigger or smaller and the loupe stays about as large as `set` has it.
    pub fn zoomed(self, steps: i32, set: Loupe) -> Loupe {
        let zoom = (self.zoom + steps * 2).clamp(*ZOOMS.start(), *ZOOMS.end());
        if zoom == set.zoom {
            return Loupe { compares: self.compares, ..set };
        }
        Loupe { zoom, cells: (set.side() / zoom).max(3) | 1, compares: self.compares }
    }

    fn side(self) -> i32 {
        self.zoom * self.cells
    }

    /// Width and height of the card.
    pub fn card(self) -> (i32, i32) {
        let foot = FOOT_H + if self.compares { COMPARE_H } else { 0 };
        ((self.side() + PAD * 2 + 1).max(LEAST_W), PAD * 2 + self.side() + foot)
    }

    /// Where the card goes for the mouse at `p`: below and to the right, flipped to the other side near an edge.
    pub fn card_rect(self, p: Point, screen_w: i32, screen_h: i32) -> IRect {
        let (w, h) = self.card();
        let mut x = p.x + OFFSET;
        let mut y = p.y + OFFSET;
        if x + w + 4 > screen_w {
            x = p.x - OFFSET - w;
        }
        if y + h + 4 > screen_h {
            y = p.y - OFFSET - h;
        }
        // a tall one is beside the mouse anyway, so it may move up and down to stay on the screen
        IRect::new(x, y.min(screen_h - h - 4).max(4), w, h)
    }

    /// The zoomed pixels inside the card.
    pub fn zoom_rect(self, card: IRect) -> IRect {
        let side = self.side();
        IRect::new(card.x + (card.w - side) / 2, card.y + PAD, side, side)
    }

    /// The middle of it, `n` pixels wide and high: what the colour is taken from, the part that is ringed.
    pub fn centre(self, zoom: IRect, n: i32) -> IRect {
        let before = (self.cells - n) / 2;
        IRect::new(zoom.x + before * self.zoom, zoom.y + before * self.zoom, n * self.zoom, n * self.zoom)
    }

    /// The real pixels around the one under `p` (layout pixels), row by row; `None` past the frame's edge.
    pub fn pixels(self, frame: &Frame, p: Point, ratio: f64) -> Vec<Option<Rgb>> {
        let cx = (f64::from(p.x) * ratio) as i64;
        let cy = (f64::from(p.y) * ratio) as i64;
        let half = i64::from(self.cells / 2);
        let mut out = Vec::with_capacity((self.cells * self.cells) as usize);
        for dy in -half..=half {
            for dx in -half..=half {
                out.push(frame.get(cx + dx, cy + dy));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_flips_away_from_the_edges() {
        let loupe = Loupe::default();
        assert_eq!(loupe.card_rect(Point::new(100, 100), 1920, 1080), IRect::new(130, 130, 156, 196));
        let near = loupe.card_rect(Point::new(1900, 1000), 1920, 1080);
        assert_eq!((near.x, near.y), (1900 - 30 - 156, 1000 - 30 - 196));
        assert_eq!(loupe.zoom_rect(near).w, 143);
        assert_eq!(loupe.centre(IRect::new(0, 0, 143, 143), 1), IRect::new(65, 65, 13, 13));
    }

    #[test]
    fn cells_are_read_around_the_real_pixel() {
        let mut f = Frame::filled(40, 40, Rgb::BLACK);
        let i = (20 * 40 + 20) * 4;
        f.rgba[i..i + 3].copy_from_slice(&[255, 0, 0]);
        // a 2x screen: layout (10, 10) is real (20, 20)
        let loupe = Loupe::default();
        let c = loupe.pixels(&f, Point::new(10, 10), 2.0);
        assert_eq!(c.len(), 121);
        assert_eq!(c[60], Some(Rgb::new(255, 0, 0)));
        assert_eq!(loupe.pixels(&f, Point::new(0, 0), 1.0)[0], None);
    }

    #[test]
    fn the_wheel_zooms_and_the_card_keeps_its_size() {
        assert_eq!(Loupe::new(32, 31).cells, 13);
        let set = Loupe::new(13, 11);
        assert_eq!((set.zoom, set.cells), (13, 11));
        let near = set.zoomed(3, set);
        assert_eq!((near.zoom, near.cells), (19, 7));
        assert_eq!(near.zoomed(-3, set), set);
        let far = set.zoomed(-40, set);
        assert_eq!((far.zoom, far.cells), (5, 29));
        assert_eq!(set.card(), (156, 196));
        assert_eq!(Loupe { compares: true, ..set }.card(), (156, 222));
        assert_eq!(set.centre(IRect::new(0, 0, 143, 143), 3), IRect::new(52, 52, 39, 39));
    }
}
