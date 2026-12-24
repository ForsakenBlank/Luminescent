//! The tool strip at the edge of the screen while drawing: the tools, a divider, the fill toggle, the
//! colour, the size and ✕, laid out as Python lays them out.

use super::Tool;
use crate::IRect;

/// A button's side.
pub const BUTTON: i32 = 34;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Tool(Tool),
    Divider,
    Fill,
    Colour,
    Size,
    Undo,
    Redo,
    Clear,
    Close,
}

/// The brush sizes the size on the strip offers.
pub const SIZES: [u32; 7] = [2, 4, 8, 12, 20, 32, 48];
/// The side of a square in the row of colours or sizes.
pub const CELL: i32 = 30;

/// The row of `count` choices that opens beside the button `of`, away from the edge.
pub fn choices(strip: IRect, of: IRect, edge: Edge, count: usize, free: IRect) -> Vec<IRect> {
    let long = count as i32 * CELL;
    (0..count as i32)
        .map(|i| {
            if edge.is_upright() {
                let y = (of.y + of.h / 2 - long / 2).min(free.bottom() - long - 8).max(free.y + 8);
                let x = if edge == Edge::Left { strip.right() + 10 } else { strip.x - 10 - CELL };
                IRect::new(x, y + i * CELL, CELL, CELL)
            } else {
                let x = (of.x + of.w / 2 - long / 2).min(free.right() - long - 8).max(free.x + 8);
                let y = if edge == Edge::Top { strip.bottom() + 10 } else { strip.y - 10 - CELL };
                IRect::new(x + i * CELL, y, CELL, CELL)
            }
        })
        .collect()
}

/// Which edge of the screen the strip is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Edge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    pub fn from_setting(text: &str) -> Edge {
        match text {
            "bottom" => Edge::Bottom,
            "left" => Edge::Left,
            "right" => Edge::Right,
            _ => Edge::Top,
        }
    }

    pub fn is_upright(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

/// How far the strip stays from its edge.
const AWAY: i32 = 18;

/// The parts one after another with their rectangles, in the middle of an edge of `free`, the screen without its
/// bars. `size_w` is the width of the "N PX" text plus its padding.
pub fn parts(free: IRect, edge: Edge, size_w: i32) -> Vec<(Part, IRect)> {
    let upright = edge.is_upright();
    let mut lengths: Vec<(Part, i32)> = Tool::ALL.iter().map(|t| (Part::Tool(*t), BUTTON)).collect();
    lengths.extend([
        (Part::Divider, 13),
        (Part::Fill, BUTTON),
        (Part::Colour, 28),
        (Part::Size, if upright { 26 } else { size_w }),
        (Part::Divider, 13),
        (Part::Undo, BUTTON),
        (Part::Redo, BUTTON),
        (Part::Clear, BUTTON),
        (Part::Close, BUTTON),
    ]);
    let thick = if upright { size_w.max(BUTTON) } else { BUTTON };
    let total: i32 = lengths.iter().map(|(_, l)| l).sum::<i32>() + 8;
    let mut along = if upright { free.y + (free.h - total) / 2 } else { free.x + (free.w - total) / 2 } + 4;
    let across = match edge {
        Edge::Top => free.y + AWAY + 4,
        Edge::Bottom => free.bottom() - AWAY - 4 - thick,
        Edge::Left => free.x + AWAY + 4,
        Edge::Right => free.right() - AWAY - 4 - thick,
    };
    lengths
        .into_iter()
        .map(|(part, l)| {
            let r = if upright {
                IRect::new(across, along, thick, l)
            } else {
                IRect::new(along, across, l, thick)
            };
            along += l;
            (part, r)
        })
        .collect()
}

/// The strip's frame around its parts.
pub fn frame(parts: &[(Part, IRect)]) -> IRect {
    let (Some((_, first)), Some((_, last))) = (parts.first(), parts.last()) else { return IRect::default() };
    IRect::new(first.x - 4, first.y - 4, last.right() - first.x + 8, last.bottom() - first.y + 8)
}

/// What is under `p`: a part that does something, `Some(None)` for the strip itself (a click there does
/// nothing), `None` off the strip.
pub fn hit(parts: &[(Part, IRect)], p: crate::Point) -> Option<Option<Part>> {
    if !frame(parts).contains(p) {
        return None;
    }
    let part = parts.iter().find(|(_, r)| r.contains(p)).map(|(part, _)| *part);
    Some(part.filter(|p| *p != Part::Divider))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Point;

    #[test]
    fn the_strip_is_centred_under_the_bar() {
        let p = parts(IRect::new(0, 40, 1920, 1040), Edge::Top, 50);
        assert_eq!(p.len(), 17);
        let total = 8 * 34 + 13 + 34 + 28 + 50 + 13 + 4 * 34 + 8;
        assert_eq!(p[0].1, IRect::new((1920 - total) / 2 + 4, 62, 34, 34));
        let f = frame(&p);
        assert_eq!((f.y, f.h, f.w), (58, 42, total));
        assert_eq!(hit(&p, Point::new(p[1].1.x + 3, 70)), Some(Some(Part::Tool(Tool::Highlighter))));
        assert_eq!(hit(&p, Point::new(p[10].1.x + 3, 70)), Some(Some(Part::Colour)));
        assert_eq!(hit(&p, Point::new(p[8].1.x + 3, 70)), Some(None), "the divider does nothing");
        assert_eq!(hit(&p, Point::new(5, 5)), None);
        assert_eq!(hit(&p, Point::new(p[16].1.x + 3, 70)), Some(Some(Part::Close)));
    }

    #[test]
    fn the_choices_open_inside_the_screen() {
        let free = IRect::new(0, 0, 700, 400);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let p = parts(free, edge, 50);
            let of = p.iter().find(|(part, _)| *part == Part::Colour).expect("there").1;
            let row = choices(frame(&p), of, edge, 12, free);
            assert!(
                row.iter().all(|r| r.clipped(&free) == *r && r.clipped(&frame(&p)).is_empty()),
                "{edge:?}"
            );
        }
    }

    #[test]
    fn the_strip_can_be_on_any_edge() {
        let free = IRect::new(10, 40, 1900, 1000);
        for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            let p = parts(free, edge, 50);
            let f = frame(&p);
            assert_eq!(f.clipped(&free), f, "{edge:?} stays off the bars");
            assert_eq!(f.h > f.w, edge.is_upright());
            let away = match edge {
                Edge::Top => f.y - free.y,
                Edge::Bottom => free.bottom() - f.bottom(),
                Edge::Left => f.x - free.x,
                Edge::Right => free.right() - f.right(),
            };
            assert_eq!(away, AWAY);
        }
    }
}
