//! The screenshot tool's thinking without its windows: the area and its handles, what blur and pixelate do to a picture,
//! and putting the finished picture together at the screen's real pixels.

use crate::{Frame, IRect, Point};

/// Smaller than this (layout pixels) is a click and not an area.
pub const LEAST: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    /// The middle: moves the whole area.
    Move,
    /// An edge or a corner: -1, 0 or 1 across and down.
    Edge(i32, i32),
}

/// The eight handles of an area, with the middle of each.
pub fn handles(area: IRect) -> [(Handle, Point); 8] {
    let (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
    let across = [area.x, x, area.right()];
    let down = [area.y, y, area.bottom()];
    [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].map(|(dx, dy)| {
        (Handle::Edge(dx, dy), Point::new(across[(dx + 1) as usize], down[(dy + 1) as usize]))
    })
}

/// What the mouse would take hold of: a handle within `reach`, or the area itself.
pub fn handle_at(area: IRect, p: Point, reach: i32) -> Option<Handle> {
    let near = |q: Point| (q.x - p.x).abs() <= reach && (q.y - p.y).abs() <= reach;
    if let Some((handle, _)) = handles(area).into_iter().find(|(_, at)| near(*at)) {
        return Some(handle);
    }
    let inside = p.x >= area.x && p.x < area.right() && p.y >= area.y && p.y < area.bottom();
    inside.then_some(Handle::Move)
}

/// The area after a drag of `handle` by (`dx`, `dy`), kept on a screen of `size`. Pulled past the other side it turns
/// inside out, as everywhere.
pub fn dragged(area: IRect, handle: Handle, dx: i32, dy: i32, size: (i32, i32)) -> IRect {
    match handle {
        Handle::Move => {
            let x = (area.x + dx).clamp(0, (size.0 - area.w).max(0));
            let y = (area.y + dy).clamp(0, (size.1 - area.h).max(0));
            IRect::new(x, y, area.w, area.h)
        }
        Handle::Edge(across, down) => {
            let (mut x0, mut x1, mut y0, mut y1) = (area.x, area.right(), area.y, area.bottom());
            match across {
                -1 => x0 = (x0 + dx).clamp(0, size.0),
                1 => x1 = (x1 + dx).clamp(0, size.0),
                _ => {}
            }
            match down {
                -1 => y0 = (y0 + dy).clamp(0, size.1),
                1 => y1 = (y1 + dy).clamp(0, size.1),
                _ => {}
            }
            let (x0, x1, y0, y1) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
            IRect::new(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
        }
    }
}

/// An area in layout pixels as the real pixels of a screen with `ratio` of them to one: every pixel it touches.
pub fn real(area: IRect, ratio: f64) -> IRect {
    let at = |v: i32| (f64::from(v) * ratio).round() as i32;
    IRect::new(at(area.x), at(area.y), at(area.right()) - at(area.x), at(area.bottom()) - at(area.y))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cover {
    Blur,
    Pixelate,
}

/// Hides `area` (real pixels) of a picture. Pixelate takes the mean of whole squares, so nothing of what was written
/// there is left to work back from.
pub fn cover(frame: &mut Frame, area: IRect, how: Cover, strength: i32) {
    let area = area.clipped(&IRect::new(0, 0, frame.width as i32, frame.height as i32));
    if area.is_empty() {
        return;
    }
    let strength = strength.max(2);
    match how {
        Cover::Pixelate => pixelate(frame, area, strength),
        Cover::Blur => {
            // squares first: a plain blur of text can be undone well enough to read it
            pixelate(frame, area, (strength / 2).max(2));
            for _ in 0..3 {
                blur(frame, area, strength);
            }
        }
    }
}

fn pixelate(frame: &mut Frame, area: IRect, cell: i32) {
    let wide = frame.width as usize;
    for y0 in (area.y..area.bottom()).step_by(cell as usize) {
        for x0 in (area.x..area.right()).step_by(cell as usize) {
            let (x1, y1) = ((x0 + cell).min(area.right()), (y0 + cell).min(area.bottom()));
            let at = |x: i32, y: i32| (y as usize * wide + x as usize) * 4;
            let mut sum = [0u64; 3];
            for y in y0..y1 {
                for px in frame.rgba[at(x0, y)..at(x1, y)].chunks_exact(4) {
                    for (s, c) in sum.iter_mut().zip(px) {
                        *s += u64::from(*c);
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)).max(1) as u64;
            let mean = sum.map(|s| (s / n) as u8);
            for y in y0..y1 {
                for px in frame.rgba[at(x0, y)..at(x1, y)].chunks_exact_mut(4) {
                    px[..3].copy_from_slice(&mean);
                }
            }
        }
    }
}

/// One box blur across and down, with running sums, so its cost does not grow with the radius.
fn blur(frame: &mut Frame, area: IRect, radius: i32) {
    let wide = frame.width as usize;
    let (w, h) = (area.w as usize, area.h as usize);
    let start = |x: usize, y: usize| ((area.y as usize + y) * wide + area.x as usize + x) * 4;
    let mut line = Vec::new();
    let mut run = |frame: &mut Frame, n: usize, place: &dyn Fn(usize) -> usize| {
        line.clear();
        line.extend((0..n).map(|i| {
            let at = place(i);
            [frame.rgba[at], frame.rgba[at + 1], frame.rgba[at + 2]]
        }));
        let r = (radius as usize).min(n.saturating_sub(1));
        let mut sum = [0u32; 3];
        let add = |sum: &mut [u32; 3], px: &[u8; 3], sign: bool| {
            for (s, c) in sum.iter_mut().zip(px) {
                *s = if sign { *s + u32::from(*c) } else { *s - u32::from(*c) };
            }
        };
        for px in &line[..=r.min(n - 1)] {
            add(&mut sum, px, true);
        }
        for i in 0..n {
            let count = ((i + r).min(n - 1) - i.saturating_sub(r) + 1) as u32;
            let at = place(i);
            for (c, s) in frame.rgba[at..at + 3].iter_mut().zip(sum) {
                *c = (s / count) as u8;
            }
            if i + r + 1 < n {
                add(&mut sum, &line[i + r + 1], true);
            }
            if i >= r {
                add(&mut sum, &line[i - r], false);
            }
        }
    };
    for y in 0..h {
        run(frame, w, &|x| start(x, y));
    }
    for x in 0..w {
        run(frame, h, &|y| start(x, y));
    }
}

/// Cuts the corners of a window off, so that a round one is not saved with a bit of the desktop in each corner.
pub fn round_corners(frame: &mut Frame, radius: f32) {
    let (w, h) = (frame.width as i32, frame.height as i32);
    let r = radius.min(w.min(h) as f32 / 2.0);
    if r < 1.0 {
        return;
    }
    let n = r.ceil() as i32;
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (r - x as f32 - 0.5, r - y as f32 - 0.5);
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cover >= 1.0 {
                continue;
            }
            for (px, py) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                let at = (py * w + px) as usize * 4 + 3;
                frame.rgba[at] = (f32::from(frame.rgba[at]) * cover) as u8;
            }
        }
    }
}

/// Paints a drawing over the whole screen (premultiplied, as big as the screen) onto the part of it that is kept.
pub fn draw_over(cut: &mut Frame, drawing: &[u8], drawing_width: u32, area: IRect) {
    for y in 0..cut.height as usize {
        let from = ((area.y as usize + y) * drawing_width as usize + area.x as usize) * 4;
        let row = y * cut.width as usize * 4;
        for x in 0..cut.width as usize {
            let Some(over) = drawing.get(from + x * 4..from + x * 4 + 4) else { continue };
            if over[3] == 0 {
                continue;
            }
            let left = 255 - u32::from(over[3]);
            let px = &mut cut.rgba[row + x * 4..row + x * 4 + 4];
            for c in 0..3 {
                px[c] = (u32::from(over[c]) + (u32::from(px[c]) * left + 127) / 255).min(255) as u8;
            }
            px[3] = px[3].max(over[3]);
        }
    }
}

/// `Screenshot 2026-11-23 14-30-05` from `Screenshot %Y-%m-%d %H-%M-%S`, with nothing in it that a file can not be
/// called.
pub fn file_name(pattern: &str, now: jiff::civil::DateTime) -> String {
    let pattern = if pattern.trim().is_empty() { "Screenshot %Y-%m-%d %H-%M-%S" } else { pattern };
    // a pattern that is not one is a name as it stands
    let made = jiff::fmt::strtime::format(pattern, now).unwrap_or_else(|_| pattern.to_owned());
    let clean: String = made.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').to_owned();
    if clean.is_empty() { "Screenshot".to_owned() } else { clean }
}

/// The first name in `folder` that is not taken: two in the same second keep both.
pub fn free_path(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    let first = folder.join(format!("{name}.png"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| folder.join(format!("{name} ({n}).png"))).find(|p| !p.exists()).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lum_theme::colour::Rgb;

    fn stripes(w: u32, h: u32) -> Frame {
        let px = |i: u32| if (i % w).is_multiple_of(2) { [255, 255, 255, 255] } else { [0, 0, 0, 255] };
        Frame::new(w, h, (0..w * h).flat_map(px).collect()).expect("the right size")
    }

    #[test]
    fn an_area_is_moved_and_pulled_by_its_handles() {
        let area = IRect::new(10, 10, 40, 30);
        assert_eq!(handle_at(area, Point::new(11, 9), 4), Some(Handle::Edge(-1, -1)));
        assert_eq!(handle_at(area, Point::new(30, 25), 4), Some(Handle::Move));
        assert_eq!(handle_at(area, Point::new(80, 25), 4), None);
        assert_eq!(dragged(area, Handle::Move, -50, 5, (100, 100)), IRect::new(0, 15, 40, 30));
        assert_eq!(dragged(area, Handle::Edge(1, 1), 10, 200, (100, 100)), IRect::new(10, 10, 50, 90));
        let turned = dragged(area, Handle::Edge(-1, 0), 60, 0, (100, 100));
        assert_eq!(turned, IRect::new(50, 10, 20, 30), "past the other side");
    }

    #[test]
    fn a_scaled_screen_gives_its_real_pixels() {
        // two areas beside each other neither overlap nor leave a gap
        let (a, b) = (real(IRect::new(0, 0, 11, 7), 1.5), real(IRect::new(11, 0, 5, 7), 1.5));
        assert_eq!((a.right(), b.x), (17, 17));
        assert_eq!(real(IRect::new(3, 3, 10, 10), 1.0), IRect::new(3, 3, 10, 10));
    }

    #[test]
    fn what_is_covered_is_gone_and_the_rest_stays() {
        for how in [Cover::Pixelate, Cover::Blur] {
            let mut frame = stripes(40, 20);
            cover(&mut frame, IRect::new(8, 4, 20, 10), how, 8);
            let inside = frame.get(16, 8).expect("a pixel");
            assert!((100..160).contains(&inside.r), "{how:?}: {inside:?}");
            assert_eq!(frame.get(2, 2), Some(Rgb::new(255, 255, 255)));
            assert_eq!(frame.get(30, 15), Some(Rgb::new(255, 255, 255)));
            // off the edge is no trouble
            cover(&mut frame, IRect::new(-10, 15, 200, 50), how, 6);
        }
    }

    #[test]
    fn round_corners_and_a_drawing_on_top() {
        let mut frame = Frame::filled(20, 20, Rgb::new(10, 20, 30));
        round_corners(&mut frame, 6.0);
        assert_eq!((frame.rgba[3], frame.rgba[(10 * 20 + 10) * 4 + 3]), (0, 255));
        let mut cut = Frame::filled(4, 4, Rgb::new(0, 0, 0));
        // a drawing 10 wide with one red pixel at (3, 2), half see-through
        let mut drawing = vec![0u8; 10 * 10 * 4];
        drawing[(2 * 10 + 3) * 4..][..4].copy_from_slice(&[128, 0, 0, 128]);
        draw_over(&mut cut, &drawing, 10, IRect::new(2, 2, 4, 4));
        assert_eq!(cut.get(1, 0), Some(Rgb::new(128, 0, 0)));
        assert_eq!(cut.get(0, 0), Some(Rgb::new(0, 0, 0)));
    }

    #[test]
    fn names_for_files() {
        let now = jiff::civil::date(2026, 11, 23).at(14, 30, 5, 0);
        assert_eq!(file_name("", now), "Screenshot 2026-11-23 14-30-05");
        assert_eq!(file_name("%H:%M shot/a", now), "14-30 shot-a");
        assert!(!file_name("50% off %Q", now).is_empty());
        let dir = tempfile::tempdir().expect("a folder");
        let first = free_path(dir.path(), "a");
        std::fs::write(&first, "x").expect("written");
        assert_eq!(free_path(dir.path(), "a"), dir.path().join("a (2).png"));
    }
}
