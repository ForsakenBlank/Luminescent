//! The window snapper's geometry: where each spot is inside a screen's usable area, the gaps, and what
//! pressing the same direction again moves on to.

use std::collections::HashMap;

/// A spot as fractions of the usable screen: x, y, width, height.
pub type Fractions = (f64, f64, f64, f64);

/// Every spot, its label and where it is, in the order the palette lists them.
pub const SPOTS: [(&str, &str, Fractions); 15] = [
    ("left", "Left half", (0.0, 0.0, 0.5, 1.0)),
    ("right", "Right half", (0.5, 0.0, 0.5, 1.0)),
    ("top", "Top half", (0.0, 0.0, 1.0, 0.5)),
    ("bottom", "Bottom half", (0.0, 0.5, 1.0, 0.5)),
    ("left_third", "Left third", (0.0, 0.0, 1.0 / 3.0, 1.0)),
    ("centre_third", "Centre third", (1.0 / 3.0, 0.0, 1.0 / 3.0, 1.0)),
    ("right_third", "Right third", (2.0 / 3.0, 0.0, 1.0 / 3.0, 1.0)),
    ("left_two_thirds", "Left two thirds", (0.0, 0.0, 2.0 / 3.0, 1.0)),
    ("right_two_thirds", "Right two thirds", (1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0)),
    ("top_left", "Top-left quarter", (0.0, 0.0, 0.5, 0.5)),
    ("top_right", "Top-right quarter", (0.5, 0.0, 0.5, 0.5)),
    ("bottom_left", "Bottom-left quarter", (0.0, 0.5, 0.5, 0.5)),
    ("bottom_right", "Bottom-right quarter", (0.5, 0.5, 0.5, 0.5)),
    ("maximise", "Fill the screen", (0.0, 0.0, 1.0, 1.0)),
    ("centre", "Centre, large", (0.15, 0.1, 0.7, 0.8)),
];

/// What pressing a direction again moves on to.
pub const CYCLES: [(&str, &[&str]); 4] = [
    ("left", &["left", "left_third", "left_two_thirds"]),
    ("right", &["right", "right_third", "right_two_thirds"]),
    ("up", &["top", "maximise"]),
    ("down", &["bottom", "centre"]),
];

/// The spots with a hotkey of their own (besides the four directions).
pub const SPOT_KEYS: [&str; 5] = ["top_left", "top_right", "bottom_left", "bottom_right", "centre_third"];

pub fn label(spot: &str) -> Option<&'static str> {
    SPOTS.iter().find(|(id, _, _)| *id == spot).map(|(_, label, _)| *label)
}

pub fn cycle(direction: &str) -> Option<&'static [&'static str]> {
    CYCLES.iter().find(|(d, _)| *d == direction).map(|(_, spots)| *spots)
}

/// A rectangle: x, y, width, height.
pub type Area = (i32, i32, i32, i32);

/// A Hyprland monitor's area in layout pixels, minus what bars and docks reserve. `width` and `height` are
/// the mode in real pixels; `reserved` is left, top, right, bottom.
pub fn usable_area(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
    transform: u32,
    reserved: [i32; 4],
) -> Area {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    // int() in Python cuts towards zero; the sizes are never negative
    let (mut w, mut h) = ((f64::from(width) / scale) as i32, (f64::from(height) / scale) as i32);
    if transform % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    let [left, top, right, bottom] = reserved;
    (x + left, y + top, w - left - right, h - top - bottom)
}

/// The room left around a snapped window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gaps {
    /// Along the edges of the screen.
    pub edge: i32,
    /// On a side where another window may be: two of them meet there.
    pub inside: i32,
}

impl Gaps {
    /// The same everywhere, so half of it on a side that is shared.
    pub fn even(gap: i32) -> Gaps {
        Gaps { edge: gap, inside: gap / 2 }
    }
}

/// A named spot's fractions.
pub fn fractions(spot: &str) -> Option<Fractions> {
    SPOTS.iter().find(|(id, _, _)| *id == spot).map(|(_, _, f)| *f)
}

/// Places of one's own: a name and four numbers, with a semicolon between places. Numbers above 1 are percent. What
/// can not be read, or would leave the screen, is left out.
pub fn custom_spots(text: &str) -> Vec<(String, Fractions)> {
    let one = |part: &str| {
        let words: Vec<&str> = part
            .split(|c: char| c.is_whitespace() || matches!(c, ':' | ','))
            .filter(|w| !w.is_empty())
            .collect();
        let (name, numbers) = words.split_at_checked(words.len().checked_sub(4)?)?;
        let n: Vec<f64> = numbers.iter().filter_map(|w| w.trim_end_matches('%').parse().ok()).collect();
        let k = if n.iter().any(|v| *v > 1.0) { 100.0 } else { 1.0 };
        let [x, y, w, h] = n[..] else { return None };
        let (x, y, w, h) = (x / k, y / k, w / k, h / k);
        let fits = |at: f64, size: f64| at >= 0.0 && size >= 0.05 && at + size <= 1.0 + 1e-6;
        (!name.is_empty() && fits(x, w) && fits(y, h)).then(|| (name.join(" "), (x, y, w, h)))
    };
    text.split(';').filter_map(one).collect()
}

/// What the picker shows: each layout and the spots it is made of.
pub const LAYOUTS: [&[&str]; 8] = [
    &["left", "right"],
    &["top", "bottom"],
    &["left_third", "centre_third", "right_third"],
    &["left_two_thirds", "right_third"],
    &["left_third", "right_two_thirds"],
    &["top_left", "top_right", "bottom_left", "bottom_right"],
    &["maximise"],
    &["centre"],
];

/// The screen next to `on` on the left or the right: the nearest one that has some height in common.
pub fn neighbour(screens: &[Area], on: usize, right: bool) -> Option<usize> {
    let &(x, y, w, h) = screens.get(on)?;
    let beside = |&(ox, oy, ow, oh): &Area| {
        let away = if right { ox - (x + w) } else { x - (ox + ow) };
        // a bar down the side of a screen leaves a hole between the two areas, never an overlap
        (away >= 0 && oy < y + h && y < oy + oh).then_some(away)
    };
    let others = screens.iter().enumerate().filter(|(i, _)| *i != on);
    others.filter_map(|(i, s)| Some((beside(s)?, i))).min().map(|(_, i)| i)
}

/// The screen after `on`, from left to right and round again.
pub fn next_screen(screens: &[Area], on: usize) -> Option<usize> {
    let mut order: Vec<usize> = (0..screens.len()).collect();
    order.sort_by_key(|i| (screens[*i].0, screens[*i].1));
    let at = order.iter().position(|i| *i == on)?;
    order.get((at + 1) % order.len()).copied().filter(|i| *i != on)
}

/// The same part of screen `to` that `rect` is of screen `from`.
pub fn carried(rect: Area, from: Area, to: Area) -> Area {
    let (x, y, w, h) = rect;
    let scale = |v: i32, a: i32, b: i32| (f64::from(v) * f64::from(b) / f64::from(a.max(1))).round() as i32;
    let (w, h) = (scale(w, from.2, to.2).min(to.2), scale(h, from.3, to.3).min(to.3));
    let x = to.0 + scale(x - from.0, from.2, to.2).clamp(0, to.2 - w);
    let y = to.1 + scale(y - from.1, from.3, to.3).clamp(0, to.3 - h);
    (x, y, w, h)
}

/// Where `spot` is inside `area`, with `gap` pixels around it (half a gap between two snapped windows).
pub fn spot_rect(area: Area, spot: &str, gap: i32) -> Option<Area> {
    Some(rect_in(area, fractions(spot)?, Gaps::even(gap)))
}

/// The part of `area` that `fractions` say, with the gaps taken off.
pub fn rect_in(area: Area, (fx, fy, fw, fh): Fractions, gaps: Gaps) -> Area {
    let (ax, ay, aw, ah) = area;
    let at = |base: i32, size: i32, f: f64| base + (f64::from(size) * f).round_ties_even() as i32;
    let (x0, y0) = (at(ax, aw, fx), at(ay, ah, fy));
    let (x1, y1) = (at(ax, aw, fx + fw), at(ay, ah, fy + fh));
    let Gaps { edge: g, inside: half } = gaps;
    let left = if fx == 0.0 { g } else { half };
    let top = if fy == 0.0 { g } else { half };
    let right = if (fx + fw - 1.0).abs() < 1e-6 { g } else { half };
    let bottom = if (fy + fh - 1.0).abs() < 1e-6 { g } else { half };
    (x0 + left, y0 + top, (x1 - x0 - left - right).max(50), (y1 - y0 - top - bottom).max(50))
}

/// What a direction press does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// This spot on the screen the window is on.
    Spot(&'static str),
    /// This spot on the screen next to it: the half where the two meet.
    Cross(&'static str),
}

/// The window has just come over from the other screen: the next press starts the cycle here.
const CROSSED: usize = usize::MAX;

/// Which step of its cycle each window is on, so pressing a direction again moves on.
#[derive(Debug, Default)]
pub struct Cycler {
    last: HashMap<String, (String, usize)>,
}

impl Cycler {
    /// The spot a direction press puts this window in: the first of the cycle, or the next one when the
    /// last press for this window was the same direction. After the last of them the window goes over to the
    /// screen on that side, when there is one (`beside`).
    pub fn step(&mut self, window: &str, direction: &str, beside: bool) -> Option<Step> {
        let spots = cycle(direction)?;
        let n = match self.last.get(window) {
            Some((d, CROSSED)) if d == direction => 0,
            Some((d, n)) if d == direction && beside && n + 1 == spots.len() => {
                self.last.insert(window.to_owned(), (direction.to_owned(), CROSSED));
                return Some(Step::Cross(if direction == "left" { "right" } else { "left" }));
            }
            Some((d, n)) if d == direction => (n + 1) % spots.len(),
            _ => 0,
        };
        self.last.insert(window.to_owned(), (direction.to_owned(), n));
        Some(Step::Spot(spots[n]))
    }

    /// The window went back into tiling: the next press starts over.
    pub fn forget(&mut self, window: &str) {
        self.last.remove(window);
    }
}

/// Windows: the outer rectangle to give `SetWindowPos` so the visible frame lands on `rect`, given the
/// invisible resize borders (left, top, right, bottom) Windows 10 and 11 put around a window.
pub fn with_borders(rect: Area, borders: [i32; 4]) -> Area {
    let (x, y, w, h) = rect;
    let [l, t, r, b] = borders;
    (x - l, y - t, w + l + r, h + t + b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_leave_a_full_gap_at_the_edges_and_half_between() {
        let area = (0, 30, 1920, 1050);
        assert_eq!(spot_rect(area, "left", 8), Some((8, 38, 948, 1034)));
        assert_eq!(spot_rect(area, "right", 8), Some((964, 38, 948, 1034)));
        assert_eq!(spot_rect(area, "maximise", 8), Some((8, 38, 1904, 1034)));
        assert_eq!(spot_rect(area, "centre", 0), Some((288, 135, 1344, 840)));
        assert_eq!(spot_rect(area, "left_third", 8), Some((8, 38, 628, 1034)));
        assert_eq!(spot_rect(area, "centre_third", 8), Some((644, 38, 632, 1034)));
        assert_eq!(spot_rect(area, "bottom_right", 10), Some((965, 560, 945, 510)));
        assert_eq!(spot_rect(area, "nowhere", 8), None);
        // never smaller than 50 pixels
        assert_eq!(spot_rect((0, 0, 60, 60), "top_left", 30), Some((30, 30, 50, 50)));
    }

    #[test]
    fn the_usable_area_is_in_layout_pixels_without_the_bars() {
        // a 4K monitor at 1.5 with a 40 px bar on top, to the right of a 1920 one
        assert_eq!(usable_area(1920, 0, 3840, 2160, 1.5, 0, [0, 40, 0, 0]), (1920, 40, 2560, 1400));
        // turned on its side
        assert_eq!(usable_area(0, 0, 1920, 1080, 1.0, 1, [0, 0, 0, 0]), (0, 0, 1080, 1920));
    }

    #[test]
    fn pressing_a_direction_again_steps_through_its_sizes() {
        let mut c = Cycler::default();
        assert_eq!(c.step("0x1", "left", false), Some(Step::Spot("left")));
        assert_eq!(c.step("0x1", "left", false), Some(Step::Spot("left_third")));
        assert_eq!(c.step("0x1", "left", false), Some(Step::Spot("left_two_thirds")));
        assert_eq!(c.step("0x1", "left", false), Some(Step::Spot("left")));
        // another window starts at the beginning, and so does another direction
        assert_eq!(c.step("0x2", "left", false), Some(Step::Spot("left")));
        assert_eq!(c.step("0x1", "up", false), Some(Step::Spot("top")));
        assert_eq!(c.step("0x1", "up", false), Some(Step::Spot("maximise")));
        c.forget("0x1");
        assert_eq!(c.step("0x1", "up", false), Some(Step::Spot("top")));
        assert_eq!(c.step("0x1", "sideways", false), None);
        assert_eq!(label("centre"), Some("Centre, large"));
    }

    #[test]
    fn after_the_last_size_the_window_goes_to_the_screen_beside_it() {
        let mut c = Cycler::default();
        let mut press = |beside| c.step("0x1", "right", beside);
        assert_eq!(press(true), Some(Step::Spot("right")));
        assert_eq!(press(true), Some(Step::Spot("right_third")));
        assert_eq!(press(true), Some(Step::Spot("right_two_thirds")));
        assert_eq!(press(true), Some(Step::Cross("left")));
        // nothing further to the right: the sizes go round
        assert_eq!(press(false), Some(Step::Spot("right")));
        for _ in 0..2 {
            press(false);
        }
        assert_eq!(press(false), Some(Step::Spot("right")));
    }

    #[test]
    fn screens_beside_each_other() {
        // the right one listed first, and one below that is not beside either
        let screens = [(1920, 40, 1920, 1040), (0, 30, 1920, 1050), (0, 1080, 1920, 1080)];
        assert_eq!(neighbour(&screens, 1, true), Some(0));
        assert_eq!(neighbour(&screens, 0, false), Some(1));
        assert_eq!(neighbour(&screens, 0, true), None);
        assert_eq!(neighbour(&screens, 2, true), None);
        assert_eq!(next_screen(&screens, 0), Some(1));
        assert_eq!(next_screen(&screens[..1], 0), None);
        assert_eq!(carried((960, 30, 960, 525), screens[1], screens[0]), (2880, 40, 960, 520));
        assert_eq!(carried((-50, 0, 4000, 50), screens[1], (0, 0, 1000, 500)), (0, 0, 1000, 24));
    }

    #[test]
    fn places_of_ones_own() {
        let got = custom_spots("Chat 0.75 0 0.25 1; My video: 20% 10% 60% 60%;; broken 1 2; Out 0.5 0 0.8 1");
        let want =
            [("Chat".to_owned(), (0.75, 0.0, 0.25, 1.0)), ("My video".to_owned(), (0.2, 0.1, 0.6, 0.6))];
        assert_eq!(got, want);
        assert!(LAYOUTS.iter().flat_map(|l| l.iter()).all(|s| fractions(s).is_some()));
        let gaps = Gaps { edge: 20, inside: 5 };
        assert_eq!(rect_in((0, 0, 1000, 500), (0.5, 0.0, 0.5, 1.0), gaps), (505, 20, 475, 460));
    }

    #[test]
    fn windows_borders_are_added_around_the_frame() {
        assert_eq!(with_borders((8, 8, 952, 1034), [7, 0, 7, 7]), (1, 8, 966, 1041));
    }
}
