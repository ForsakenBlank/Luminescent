//! The screen ruler's measuring: two points in layout pixels, the size between them in real pixels.

use lum_theme::colour::Rgb;

use crate::{Frame, IRect, Point};

/// What a drag measured, in real pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    pub w: i64,
    pub h: i64,
    pub distance: f64,
}

impl Measure {
    /// The line on the tag next to the pointer.
    pub fn label(&self) -> String {
        format!("{} × {} px   ·   {:.1} px", self.w, self.h, self.distance)
    }

    /// Nothing was measured yet (a click without a drag).
    pub fn is_nothing(&self) -> bool {
        self.w == 0 && self.h == 0
    }

    /// (what goes on the clipboard, what the notification says): `WxH` or the distance.
    pub fn copy_text(&self, distance: bool) -> (String, String) {
        if distance {
            let d = format!("{:.0}", self.distance);
            (d.clone(), format!("{d} px copied"))
        } else {
            (format!("{}x{}", self.w, self.h), format!("{} × {} px copied", self.w, self.h))
        }
    }
}

/// With Shift the end point keeps the line level or upright, whichever it is closer to.
pub fn locked(a: Point, b: Point, shift: bool) -> Point {
    if !shift {
        return b;
    }
    if (b.x - a.x).abs() >= (b.y - a.y).abs() { Point::new(b.x, a.y) } else { Point::new(a.x, b.y) }
}

/// Width, height and straight distance in real pixels (`ratio` real pixels to a layout pixel). `both_ends` counts the
/// first pixel and the last, as the box that is drawn does: from one edge of a 100 px button to the other is 100.
pub fn measure(a: Point, b: Point, ratio: f64, both_ends: bool) -> Measure {
    let (dx, dy) = (f64::from((b.x - a.x).abs()), f64::from((b.y - a.y).abs()));
    if !both_ends || a == b {
        let (dx, dy) = (dx * ratio, dy * ratio);
        return Measure { w: crate::py_round(dx), h: crate::py_round(dy), distance: dx.hypot(dy) };
    }
    let side = |d: f64| (d + 1.0) * ratio;
    // a level line is as long as it is wide, whatever the thickness of its one row
    let along = |d: f64| if d > 0.0 { side(d) } else { 0.0 };
    Measure {
        w: crate::py_round(side(dx)),
        h: crate::py_round(side(dy)),
        distance: along(dx).hypot(along(dy)),
    }
}

/// What a box in real pixels measures.
pub fn measure_box(r: IRect) -> Measure {
    let (w, h) = (i64::from(r.w), i64::from(r.h));
    Measure { w, h, distance: (w as f64).hypot(h as f64) }
}

/// The biggest difference in one channel.
fn apart(a: Rgb, b: Rgb) -> u8 {
    a.r.abs_diff(b.r).max(a.g.abs_diff(b.g)).max(a.b.abs_diff(b.b))
}

/// The box round the real pixel (x, y) whose sides are where the colour changes: the button, picture or gap it is
/// in. Each side is looked for straight left, right, up and down. A gradient is followed, step by small step, until
/// it is a different colour altogether.
pub fn element_at(frame: &Frame, x: i32, y: i32, tolerance: u8) -> Option<IRect> {
    let start = frame.get(i64::from(x), i64::from(y))?;
    let most = tolerance.saturating_mul(3);
    let walk = |dx: i64, dy: i64| {
        let (mut n, mut last) = (0, start);
        loop {
            let next = n + 1;
            let Some(c) = frame.get(i64::from(x) + dx * next, i64::from(y) + dy * next) else { return n };
            if apart(c, last) > tolerance || apart(c, start) > most {
                return n;
            }
            (n, last) = (next, c);
        }
    };
    let (left, right, up, down) =
        (walk(-1, 0) as i32, walk(1, 0) as i32, walk(0, -1) as i32, walk(0, 1) as i32);
    Some(IRect::new(x - left, y - up, left + right + 1, up + down + 1))
}

/// `area` (real pixels) made smaller until each side touches something that is not the ground it was drawn on, which
/// is the colour of its first corner. The box itself when there is nothing in it.
pub fn fitted(frame: &Frame, area: IRect, tolerance: u8) -> IRect {
    let area = area.clipped(&IRect::new(0, 0, frame.width as i32, frame.height as i32));
    let Some(ground) = frame.get(i64::from(area.x), i64::from(area.y)) else { return area };
    let is_ground =
        |x: i32, y: i32| frame.get(i64::from(x), i64::from(y)).is_none_or(|c| apart(c, ground) <= tolerance);
    let (mut l, mut t, mut r, mut b) = (area.x, area.y, area.right(), area.bottom());
    while t < b && (l..r).all(|x| is_ground(x, t)) {
        t += 1;
    }
    if t == b {
        return area;
    }
    while (l..r).all(|x| is_ground(x, b - 1)) {
        b -= 1;
    }
    while (t..b).all(|y| is_ground(l, y)) {
        l += 1;
    }
    while (t..b).all(|y| is_ground(r - 1, y)) {
        r -= 1;
    }
    IRect::new(l, t, r - l, b - t)
}

/// Where the tag with the measurement goes for an end point `b`: below and to the right, moved to the other
/// side of the point when it would leave the screen.
pub fn tag_rect(b: Point, tag_w: i32, tag_h: i32, screen_w: i32, screen_h: i32) -> IRect {
    let mut tag = IRect::new(b.x + 14, b.y + 14, tag_w, tag_h);
    if tag.right() > screen_w {
        tag.x = (b.x - 14 - tag_w).max(0);
    }
    if tag.bottom() > screen_h {
        tag.y = b.y - 14 - tag_h;
    }
    tag
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_keeps_the_line_level_or_upright() {
        let a = Point::new(10, 10);
        assert_eq!(locked(a, Point::new(50, 14), true), Point::new(50, 10));
        assert_eq!(locked(a, Point::new(12, 60), true), Point::new(10, 60));
        assert_eq!(locked(a, Point::new(12, 60), false), Point::new(12, 60));
    }

    #[test]
    fn sizes_are_in_real_pixels() {
        let m = measure(Point::new(0, 0), Point::new(30, 40), 1.0, false);
        assert_eq!((m.w, m.h), (30, 40));
        assert!((m.distance - 50.0).abs() < 1e-9);
        assert_eq!(m.label(), "30 × 40 px   ·   50.0 px");
        // on a 1.5x monitor 100 layout pixels are 150 real ones
        let m = measure(Point::new(100, 0), Point::new(0, 0), 1.5, false);
        assert_eq!((m.w, m.h), (150, 0));
        assert_eq!(m.copy_text(false), ("150x0".to_owned(), "150 × 0 px copied".to_owned()));
        assert_eq!(m.copy_text(true), ("150".to_owned(), "150 px copied".to_owned()));
        assert!(measure(Point::new(5, 5), Point::new(5, 5), 2.0, false).is_nothing());
    }

    #[test]
    fn both_ends_count() {
        // the first and the last pixel of something 100 wide
        let m = measure(Point::new(10, 5), Point::new(109, 5), 1.0, true);
        assert_eq!((m.w, m.h, m.distance), (100, 1, 100.0));
        let m = measure(Point::new(99, 49), Point::new(0, 0), 2.0, true);
        assert_eq!((m.w, m.h), (200, 100));
        assert!(measure(Point::new(5, 5), Point::new(5, 5), 2.0, true).is_nothing());
    }

    /// A 40 x 20 button at (30, 10) with a gradient on it, on a white 100 x 50 page.
    fn page() -> Frame {
        let mut f = Frame::filled(100, 50, Rgb::WHITE);
        for y in 10..30u32 {
            for x in 30..70u32 {
                let i = ((y * 100 + x) * 4) as usize;
                f.rgba[i..i + 3].copy_from_slice(&[40, 60, 100 + (y as u8 - 10)]);
            }
        }
        f
    }

    #[test]
    fn the_element_under_the_mouse_is_found() {
        let f = page();
        assert_eq!(element_at(&f, 50, 20, 20), Some(IRect::new(30, 10, 40, 20)));
        // the gap left of it, as high as the page
        assert_eq!(element_at(&f, 5, 15, 20), Some(IRect::new(0, 0, 30, 50)));
        assert_eq!(element_at(&f, 500, 15, 20), None);
        assert_eq!(measure_box(IRect::new(30, 10, 40, 20)).copy_text(false).0, "40x20");
    }

    #[test]
    fn a_rough_box_is_fitted_round_what_is_in_it() {
        let f = page();
        assert_eq!(fitted(&f, IRect::new(20, 3, 70, 44), 20), IRect::new(30, 10, 40, 20));
        let nothing = IRect::new(1, 1, 20, 20);
        assert_eq!(fitted(&f, nothing, 20), nothing);
    }

    #[test]
    fn the_tag_stays_on_screen() {
        assert_eq!(tag_rect(Point::new(100, 100), 200, 30, 1920, 1080), IRect::new(114, 114, 200, 30));
        assert_eq!(tag_rect(Point::new(1900, 1070), 200, 30, 1920, 1080), IRect::new(1686, 1026, 200, 30));
    }
}
