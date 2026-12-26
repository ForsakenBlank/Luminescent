//! Where everything on the navigation bar goes. Nothing is drawn here, so every edge, shape and number of pages
//! can be tested.
//!
//! The bar is worked out in two directions: *along* the edge it is on, and *across*, away from that edge. Only
//! [`Frame::rect`] knows which of the two is x.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

use super::style::{AccentLine, Along, NavStyle, Shape, Shows, Side};

/// Between the pages and what sits at the two ends.
const GROUP_GAP: f32 = 12.0;
const EXTRA_GAP: f32 = 8.0;
/// Between an icon and its name.
pub const ICON_GAP: f32 = 8.0;

/// How big the things on the bar are.
#[derive(Debug, Clone, Default)]
pub struct Sizes {
    /// Every page's name.
    pub names: Vec<Vec2>,
    pub icon: f32,
    pub start: Vec<Vec2>,
    pub end: Vec<Vec2>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NavLayout {
    pub side: Side,
    pub bar: Rect,
    /// The accent line.
    pub line: Option<Rect>,
    /// The bar and its line.
    pub dock: Rect,
    /// The pages that fit: their number in the list and their place.
    pub pills: Vec<(usize, Rect)>,
    /// The menu with the pages that do not.
    pub more: Option<Rect>,
    pub start: Vec<Rect>,
    pub end: Vec<Rect>,
    pub dividers: Vec<[Pos2; 2]>,
    /// What the pills show, which is less than the style asks when there is no room for it.
    pub shows: Shows,
    /// How far the bar reaches into the screen.
    pub extent: f32,
}

impl NavLayout {
    pub fn pill(&self, page: usize) -> Option<Rect> {
        self.pills.iter().find(|(i, _)| *i == page).map(|(_, r)| *r)
    }

    /// Everything moved by `by` (the bar sliding away).
    pub fn moved(mut self, by: Vec2) -> NavLayout {
        if by == Vec2::ZERO {
            return self;
        }
        self.bar = self.bar.translate(by);
        self.dock = self.dock.translate(by);
        self.line = self.line.map(|r| r.translate(by));
        self.more = self.more.map(|r| r.translate(by));
        for (_, r) in &mut self.pills {
            *r = r.translate(by);
        }
        for r in self.start.iter_mut().chain(&mut self.end) {
            *r = r.translate(by);
        }
        for ends in &mut self.dividers {
            *ends = ends.map(|p| p + by);
        }
        self
    }
}

struct Frame {
    side: Side,
    area: Rect,
}

impl Frame {
    fn length(&self) -> f32 {
        if self.side.lies() { self.area.width() } else { self.area.height() }
    }

    /// `along` and `across` are (from, length).
    fn rect(&self, along: (f32, f32), across: (f32, f32)) -> Rect {
        let a = &self.area;
        match self.side {
            Side::Top => {
                Rect::from_min_size(pos2(a.min.x + along.0, a.min.y + across.0), vec2(along.1, across.1))
            }
            Side::Bottom => Rect::from_min_size(
                pos2(a.min.x + along.0, a.max.y - across.0 - across.1),
                vec2(along.1, across.1),
            ),
            Side::Left => {
                Rect::from_min_size(pos2(a.min.x + across.0, a.min.y + along.0), vec2(across.1, along.1))
            }
            Side::Right => Rect::from_min_size(
                pos2(a.max.x - across.0 - across.1, a.min.y + along.0),
                vec2(across.1, along.1),
            ),
        }
    }

    /// (along, across) of a size on the screen.
    fn turned(&self, size: Vec2) -> (f32, f32) {
        if self.side.lies() { (size.x, size.y) } else { (size.y, size.x) }
    }
}

/// The pills' sizes, (along, across), for one try at making them fit.
fn pill_sizes(
    frame: &Frame,
    sizes: &Sizes,
    open: Option<usize>,
    shows: Shows,
    pad: (f32, f32),
) -> Vec<(f32, f32)> {
    let content = |i: usize| {
        let name = sizes.names[i];
        let tall = name.y.max(sizes.icon);
        let both = vec2(sizes.icon + ICON_GAP + name.x, tall);
        match shows {
            Shows::Names => name,
            Shows::Icons => vec2(sizes.icon, tall),
            Shows::Both => both,
            Shows::Open if open == Some(i) => both,
            Shows::Open => vec2(sizes.icon, tall),
        }
    };
    let mut out: Vec<(f32, f32)> =
        (0..sizes.names.len()).map(|i| frame.turned(content(i) + vec2(2.0 * pad.0, 2.0 * pad.1))).collect();
    // one thickness for all, or the marker would change it as it moves
    let across = out.iter().map(|p| p.1).fold(0.0, f32::max);
    for p in &mut out {
        p.1 = across;
    }
    out
}

/// Lays the bar out in `area`. `keep` is what other things need of the edge's two ends (the ✕ in the corner).
pub fn layout(
    style: &NavStyle,
    area: Rect,
    sizes: &Sizes,
    open: Option<usize>,
    keep: (f32, f32),
) -> NavLayout {
    let frame = Frame { side: style.side, area };
    let bar_pad = style.edge_pad;
    // the least room at the two ends of the edge
    let margin = 2.0 * bar_pad;
    let length = frame.length();
    let full = style.shape == Shape::Full;
    let gap = if style.shape == Shape::Flow { 0.0 } else { style.gap };
    let hangs = gap <= 0.0 && matches!(style.shape, Shape::Tab | Shape::Full | Shape::Flow);
    let keep = if full { (gap, gap) } else { (keep.0.max(margin), keep.1.max(margin)) };
    let room = match style.along {
        // the middle stays the middle, so both ends give up the same
        Along::Centre if !full => length - 2.0 * keep.0.max(keep.1),
        _ => length - keep.0 - keep.1,
    };

    let group = |list: &[Vec2]| {
        let sum: f32 = list.iter().map(|s| frame.turned(*s).0).sum();
        if list.is_empty() { 0.0 } else { sum + EXTRA_GAP * (list.len() - 1) as f32 + GROUP_GAP }
    };
    let (start_len, end_len) = (group(&sizes.start), group(&sizes.end));
    let for_pages = (room - start_len - end_len - 2.0 * bar_pad).max(0.0);

    let lies = style.side.lies();
    // beside the screen a page's name under its neighbour's would make the bar jump wider and narrower
    let wanted = if !lies && style.shows == Shows::Open { Shows::Icons } else { style.shows };
    let tight = |least: f32| {
        if lies { (style.pad.0.min(least), style.pad.1) } else { (style.pad.0, style.pad.1.min(least)) }
    };
    let between = style.spacing * sizes.names.len().saturating_sub(1) as f32;
    let total = |pills: &[(f32, f32)]| pills.iter().map(|p| p.0).sum::<f32>() + between;
    let as_asked = pill_sizes(&frame, sizes, open, wanted, style.pad);
    let tries = if lies {
        vec![
            (wanted, tight(14.0)),
            (wanted, tight(9.0)),
            (Shows::Icons, tight(14.0)),
            (Shows::Icons, tight(8.0)),
        ]
    } else {
        vec![(wanted, tight(6.0)), (wanted, tight(3.0))]
    };
    let mut shows = wanted;
    let mut pills = as_asked;
    for (try_shows, pad) in tries {
        if total(&pills) <= for_pages {
            break;
        }
        shows = try_shows;
        pills = pill_sizes(&frame, sizes, open, shows, pad);
    }

    // what still does not fit goes into a menu, but never the open page
    let mut seen: Vec<usize> = (0..pills.len()).collect();
    let mut more = None;
    if total(&pills) > for_pages && !pills.is_empty() {
        let dots = (sizes.icon + 2.0 * if lies { tight(8.0).0 } else { tight(3.0).1 }, pills[0].1);
        let mut left = for_pages - dots.0;
        let open_len = open.map_or(0.0, |i| pills[i].0 + style.spacing);
        seen.clear();
        for (i, p) in pills.iter().enumerate() {
            let spare = if open.is_some_and(|o| o > i) { open_len } else { 0.0 };
            if left - p.0 - style.spacing < spare {
                break;
            }
            left -= p.0 + style.spacing;
            seen.push(i);
        }
        if let Some(o) = open.filter(|o| !seen.contains(o)) {
            seen.push(o);
        }
        more = Some(dots);
    }

    let pages_len = seen.iter().map(|i| pills[*i].0).chain(more.map(|m| m.0)).sum::<f32>()
        + style.spacing * (seen.len() + usize::from(more.is_some())).saturating_sub(1) as f32;
    let bar_len = if full { length - 2.0 * gap } else { start_len + pages_len + end_len + 2.0 * bar_pad };
    let pill_across = pills.first().map_or(0.0, |p| p.1);
    let extras = sizes.start.iter().chain(&sizes.end).map(|s| frame.turned(*s).1);
    let inside = extras.fold(pill_across, f32::max);
    // a bar that hangs has its border on the inner side only, which takes a pixel of the room there
    let thick = inside + bar_pad + if hangs { bar_pad + 1.0 } else { bar_pad };

    let outside_line = style.accent_line == AccentLine::Outer && hangs;
    let bar_across = gap + if outside_line { style.accent_width } else { 0.0 };
    // on whole pixels of the screen, or the line at the edge is blurred
    let low = if lies { area.min.x } else { area.min.y };
    let bar_from = match style.along {
        _ if full => gap,
        Along::Centre => (low + (length - bar_len) / 2.0).round() - low,
        Along::Start => keep.0,
        Along::End => (low + length - keep.1 - bar_len).round() - low,
    };
    let bar = frame.rect((bar_from, bar_len), (bar_across, thick));

    let pages_from = if full {
        let least = bar_from + bar_pad + start_len;
        let most = (bar_from + bar_len - bar_pad - end_len - pages_len).max(least);
        let at = match style.along {
            Along::Centre => (low + (length - pages_len) / 2.0).round() - low,
            Along::Start => least,
            Along::End => most,
        };
        at.clamp(least, most)
    } else {
        bar_from + bar_pad + start_len
    };

    let pill_from = bar_across + bar_pad + (inside - pill_across) / 2.0;
    let mut at = pages_from;
    let mut placed = Vec::with_capacity(seen.len());
    let mut dividers = Vec::new();
    let divide = |at: f32, dividers: &mut Vec<[Pos2; 2]>| {
        let r = frame.rect((at, 0.0), (bar_across + thick * 0.3, thick * 0.4));
        dividers.push([r.min, r.max]);
    };
    for i in seen {
        if style.dividers && !placed.is_empty() {
            divide(at - style.spacing / 2.0, &mut dividers);
        }
        placed.push((i, frame.rect((at, pills[i].0), (pill_from, pill_across))));
        at += pills[i].0 + style.spacing;
    }
    let more = more.map(|dots| frame.rect((at, dots.0), (pill_from, pill_across)));

    let put = |list: &[Vec2], from: f32| {
        let mut at = from;
        let place = |s: &Vec2| {
            let (len, across) = frame.turned(*s);
            let r = frame.rect((at, len), (bar_across + bar_pad + (inside - across) / 2.0, across));
            at += len + EXTRA_GAP;
            r
        };
        list.iter().map(place).collect::<Vec<_>>()
    };
    let start = put(&sizes.start, bar_from + bar_pad + if lies { 6.0 } else { 0.0 });
    let end =
        put(&sizes.end, bar_from + bar_len - bar_pad - end_len + GROUP_GAP - if lies { 6.0 } else { 0.0 });

    let line = match style.accent_line {
        AccentLine::None => None,
        AccentLine::Outer if outside_line => Some(frame.rect((bar_from, bar_len), (gap, style.accent_width))),
        which => {
            // on a rounded bar the line keeps to the straight part
            let inset = match style.shape {
                Shape::Pill => thick / 2.0,
                Shape::Rounded | Shape::Tab | Shape::Flow => style.rounding.unwrap_or(14.0).min(thick / 2.0),
                Shape::Square | Shape::Full => 0.0,
            };
            let across =
                if which == AccentLine::Outer { bar_across } else { bar_across + thick - style.accent_width };
            let along = (bar_from + inset, (bar_len - 2.0 * inset).max(0.0));
            Some(frame.rect(along, (across, style.accent_width)))
        }
    };
    NavLayout {
        side: style.side,
        bar,
        line,
        dock: line.map_or(bar, |l| l.union(bar)),
        pills: placed,
        more,
        start,
        end,
        dividers,
        shows,
        extent: bar_across + thick,
    }
}

#[cfg(test)]
mod tests {
    use super::super::style::{preset, presets};
    use super::*;

    fn sizes(n: usize) -> Sizes {
        let names = (0..n).map(|i| vec2(50.0 + (i * 13 % 60) as f32, 17.0)).collect();
        Sizes { names, icon: 18.0, ..Sizes::default() }
    }

    fn wide() -> Rect {
        Rect::from_min_max(pos2(60.0, 10.0), pos2(1910.0, 1070.0))
    }

    fn at_ends(side: Side, r: Rect, area: Rect) -> f32 {
        match side {
            Side::Top => r.min.y - area.min.y,
            Side::Bottom => area.max.y - r.max.y,
            Side::Left => r.min.x - area.min.x,
            Side::Right => area.max.x - r.max.x,
        }
    }

    fn check(l: &NavLayout, area: Rect, pages: usize, what: &str) {
        assert!(area.expand(0.6).contains_rect(l.dock), "{what}: {:?} runs off {area:?}", l.dock);
        let mut all: Vec<Rect> = l.start.clone();
        all.extend(l.pills.iter().map(|(_, r)| *r));
        all.extend(l.more);
        all.extend(&l.end);
        for (i, r) in all.iter().enumerate() {
            assert!(l.bar.expand(0.1).contains_rect(*r), "{what}: {r:?} is outside {:?}", l.bar);
            for other in &all[i + 1..] {
                let shared = r.intersect(*other);
                assert!(!(shared.width() > 0.1 && shared.height() > 0.1), "{what}: {r:?} lies on {other:?}");
            }
        }
        assert_eq!(l.pills.len() == pages, l.more.is_none(), "{what}: pages left out need the menu");
    }

    #[test]
    fn the_classic_bar_is_where_it_always_was() {
        let area = wide();
        let s = sizes(5);
        let l = layout(&NavStyle::default(), area, &s, Some(1), (0.0, 0.0));
        let inner: f32 = s.names.iter().map(|n| n.x + 40.0).sum::<f32>() + 8.0;
        assert_eq!(l.bar.size(), vec2(inner + 12.0, 17.0 + 18.0 + 13.0));
        assert_eq!(l.bar.min, pos2((area.center().x - l.bar.width() / 2.0).round(), area.min.y + 2.0));
        assert_eq!(
            l.line,
            Some(Rect::from_min_size(pos2(l.bar.min.x, area.min.y), vec2(l.bar.width(), 2.0)))
        );
        assert_eq!(l.pills[0].1.min, l.bar.min + vec2(6.0, 6.0));
        assert_eq!(l.pills[1].1.width(), s.names[1].x + 40.0, "the marker goes over this one");
        assert_eq!(l.extent, 50.0);
    }

    #[test]
    fn every_edge_place_and_shape_stays_on_the_screen() {
        for side in Side::ALL {
            for along in Along::ALL {
                for shape in Shape::ALL {
                    for shows in Shows::ALL {
                        for gap in [0.0, 24.0] {
                            let style = NavStyle {
                                side: *side,
                                along: *along,
                                shape: *shape,
                                shows: *shows,
                                gap,
                                ..NavStyle::default()
                            };
                            let mut s = sizes(6);
                            s.start = vec![vec2(24.0, 24.0), vec2(48.0, 14.0)];
                            s.end = vec![vec2(28.0, 28.0)];
                            let what = format!("{side:?} {along:?} {shape:?} {shows:?} {gap}");
                            let l = layout(&style, wide(), &s, Some(2), (0.0, 100.0));
                            check(&l, wide(), 6, &what);
                            let gap = if *shape == Shape::Flow { 0.0 } else { gap };
                            assert!((at_ends(*side, l.dock, wide()) - gap).abs() < 0.1, "{what}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn sixteen_pages_never_run_off_a_small_screen() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0));
        for (key, _) in presets() {
            // and with text at 150 %
            for scale in [1.0, 1.5] {
                let mut s = sizes(16);
                s.names.iter_mut().for_each(|n| *n *= scale);
                s.icon *= scale;
                for open in [None, Some(0), Some(15)] {
                    let l = layout(&preset(key).unwrap(), area, &s, open, (0.0, 120.0));
                    check(&l, area, 16, &format!("{key} at {scale}, {open:?}"));
                    assert!(open.is_none_or(|o| l.pill(o).is_some()), "{key}: the open page is on the bar");
                }
            }
        }
        let classic = layout(&NavStyle::default(), area, &sizes(16), Some(3), (0.0, 0.0));
        assert_eq!((classic.shows, classic.more), (Shows::Icons, None), "icons before a menu");
        let few = layout(&NavStyle::default(), area, &sizes(11), Some(3), (0.0, 0.0));
        assert_eq!(few.shows, Shows::Names, "less room in the pills before icons");
    }

    #[test]
    fn lines_go_between_the_pages() {
        let l = layout(&preset("segmented").unwrap(), wide(), &sizes(4), Some(0), (0.0, 0.0));
        assert_eq!(l.dividers.len(), 3);
        for (d, pair) in l.dividers.iter().zip(l.pills.windows(2)) {
            assert!(d[0].x > pair[0].1.max.x && d[0].x < pair[1].1.min.x);
        }
    }
}
