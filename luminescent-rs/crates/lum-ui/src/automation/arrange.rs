//! Where nodes go when they are lined up, spread out or tidied. Only sums: the page moves them.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use egui::{Pos2, Rect, pos2, vec2};

/// A node: its id and where it is now, with its size.
pub type Placed = (String, Rect);
/// Where each node goes: its new top-left corner.
pub type Moves = Vec<(String, Pos2)>;

/// Between two columns and between two nodes of a column when tidying.
const COLUMN_GAP: f32 = 96.0;
const ROW_GAP: f32 = 32.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    Left,
    Top,
    /// The same gap between all of them, from the leftmost to the rightmost.
    Across,
    Down,
}

pub fn line_up(boxes: &[Placed], how: Line) -> Moves {
    let least = |f: fn(&Rect) -> f32| boxes.iter().map(|(_, r)| f(r)).fold(f32::INFINITY, f32::min);
    match how {
        Line::Left => {
            let x = least(|r| r.min.x);
            boxes.iter().map(|(id, r)| (id.clone(), pos2(x, r.min.y))).collect()
        }
        Line::Top => {
            let y = least(|r| r.min.y);
            boxes.iter().map(|(id, r)| (id.clone(), pos2(r.min.x, y))).collect()
        }
        Line::Across => spread(boxes, |r| (r.min.x, r.width()), |r, x| pos2(x, r.min.y)),
        Line::Down => spread(boxes, |r| (r.min.y, r.height()), |r, y| pos2(r.min.x, y)),
    }
}

fn spread(boxes: &[Placed], along: fn(&Rect) -> (f32, f32), put: fn(&Rect, f32) -> Pos2) -> Moves {
    let mut sorted: Vec<&Placed> = boxes.iter().collect();
    sorted.sort_by(|a, b| along(&a.1).0.total_cmp(&along(&b.1).0));
    let (Some(first), true) = (sorted.first(), sorted.len() > 1) else { return Moves::new() };
    let start = along(&first.1).0;
    let end = sorted.iter().map(|(_, r)| along(r).0 + along(r).1).fold(start, f32::max);
    let filled: f32 = sorted.iter().map(|(_, r)| along(r).1).sum();
    // nodes that do not fit side by side in that room still must not lie on each other
    let gap = ((end - start - filled) / (sorted.len() - 1) as f32).max(8.0);
    let mut at = start;
    sorted
        .into_iter()
        .map(|(id, r)| {
            let moved = (id.clone(), put(r, at));
            at += along(r).1 + gap;
            moved
        })
        .collect()
}

/// Lays the nodes out from left to right the way the wires run, each group of wired nodes under the one before. What
/// has no wires (notes) goes in a row at the bottom. The top-left corner of it all stays where it was.
pub fn tidy(boxes: &[Placed], wires: &[(String, String)]) -> Moves {
    let rects: BTreeMap<&str, Rect> = boxes.iter().map(|(id, r)| (id.as_str(), *r)).collect();
    let wires: BTreeSet<(&str, &str)> = wires
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .filter(|(a, b)| a != b && rects.contains_key(a) && rects.contains_key(b))
        .collect();
    let Some(all) = boxes.iter().map(|(_, r)| *r).reduce(|a, b| a.union(b)) else { return Moves::new() };
    let mut moves = Moves::new();
    let mut top = all.min.y;
    let (wired, loose): (Vec<_>, Vec<_>) =
        groups(boxes, &wires).into_iter().partition(|group| group.len() > 1);
    for group in wired {
        let columns = in_order(columns(&group, &wires), &wires, &rects);
        let tall = |c: &[&str]| {
            c.iter().map(|id| rects[id].height()).sum::<f32>() + ROW_GAP * c.len().saturating_sub(1) as f32
        };
        let height = columns.iter().map(|c| tall(c)).fold(0.0, f32::max);
        let mut x = all.min.x;
        for column in &columns {
            let mut y = top + (height - tall(column)) / 2.0;
            for id in column {
                moves.push(((*id).to_owned(), pos2(x, y)));
                y += rects[id].height() + ROW_GAP;
            }
            x += column.iter().map(|id| rects[id].width()).fold(0.0, f32::max) + COLUMN_GAP;
        }
        top += height + 2.0 * ROW_GAP;
    }
    let mut at = pos2(all.min.x, top);
    for id in loose.into_iter().flatten() {
        moves.push((id.to_owned(), at));
        at += vec2(rects[id].width() + ROW_GAP, 0.0);
    }
    moves
}

/// Nodes that hang together by their wires, the highest group first.
fn groups<'a>(boxes: &'a [Placed], wires: &BTreeSet<(&'a str, &'a str)>) -> Vec<Vec<&'a str>> {
    let mut sorted: Vec<&Placed> = boxes.iter().collect();
    sorted.sort_by(|a, b| {
        (a.1.min.y, a.1.min.x).partial_cmp(&(b.1.min.y, b.1.min.x)).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (id, _) in sorted {
        if !seen.insert(id.as_str()) {
            continue;
        }
        let mut group = vec![id.as_str()];
        let mut open = VecDeque::from([id.as_str()]);
        while let Some(at) = open.pop_front() {
            for (a, b) in wires.iter().filter(|(a, b)| *a == at || *b == at) {
                let other = if *a == at { b } else { a };
                if seen.insert(other) {
                    group.push(other);
                    open.push_back(other);
                }
            }
        }
        out.push(group);
    }
    out
}

/// Every node one column right of the last one that leads to it. A wire that closes a loop does not count.
fn columns<'a>(group: &[&'a str], wires: &BTreeSet<(&'a str, &'a str)>) -> Vec<Vec<&'a str>> {
    let forward = without_loops(group, wires);
    let mut column: BTreeMap<&str, usize> = group.iter().map(|id| (*id, 0)).collect();
    // each round moves something at least one on, and no way is longer than the group
    for _ in 0..group.len() {
        let mut moved = false;
        for (a, b) in &forward {
            let next = column[a] + 1;
            if column[b] < next {
                column.insert(b, next);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    // what only feeds a value sits right in front of the first node that reads it, not at the far left
    for id in group {
        let leads_in = forward.iter().any(|(_, b)| b == id);
        let first = forward.iter().filter(|(a, _)| a == id).map(|(_, b)| column[b]).min();
        if let (false, Some(first)) = (leads_in, first) {
            column.insert(id, first - 1);
        }
    }
    let mut out = vec![Vec::new(); column.values().max().map_or(0, |m| m + 1)];
    for id in group {
        out[column[id]].push(*id);
    }
    out.retain(|c| !c.is_empty());
    out
}

fn without_loops<'a>(group: &[&'a str], wires: &BTreeSet<(&'a str, &'a str)>) -> Vec<(&'a str, &'a str)> {
    let mut kept: Vec<(&str, &str)> = Vec::new();
    // the group starts with its highest, leftmost node, so a loop is cut where it comes back to that
    let place = |id: &str| group.iter().position(|g| *g == id);
    let mut sorted: Vec<(&str, &str)> = wires.iter().filter(|(a, _)| group.contains(a)).copied().collect();
    sorted.sort_by_key(|(a, b)| (place(a), place(b)));
    for (a, b) in sorted {
        let mut open = vec![b];
        let mut seen = BTreeSet::from([b]);
        while let Some(at) = open.pop() {
            open.extend(
                kept.iter().filter(|(from, _)| *from == at).map(|(_, to)| *to).filter(|to| seen.insert(to)),
            );
        }
        if !seen.contains(a) {
            kept.push((a, b));
        }
    }
    kept
}

/// Within a column the nodes stand in the order of what they are wired to on the left, so few wires cross.
fn in_order<'a>(
    mut columns: Vec<Vec<&'a str>>,
    wires: &BTreeSet<(&'a str, &'a str)>,
    rects: &BTreeMap<&str, Rect>,
) -> Vec<Vec<&'a str>> {
    let mut row: BTreeMap<&str, f32> = BTreeMap::new();
    for column in &mut columns {
        let key = |id: &str| {
            let from: Vec<f32> =
                wires.iter().filter(|(_, b)| *b == id).filter_map(|(a, _)| row.get(a).copied()).collect();
            if from.is_empty() { f32::INFINITY } else { from.iter().sum::<f32>() / from.len() as f32 }
        };
        let mut keyed: Vec<(f32, f32, &str)> =
            column.iter().map(|id| (key(id), rects[id].min.y, *id)).collect();
        keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        *column = keyed.into_iter().map(|(_, _, id)| id).collect();
        for (i, id) in column.iter().enumerate() {
            row.insert(id, i as f32);
        }
    }
    columns
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, x: f32, y: f32) -> Placed {
        (id.to_owned(), Rect::from_min_size(pos2(x, y), vec2(200.0, 100.0)))
    }

    fn at(moves: &Moves, id: &str) -> Pos2 {
        moves.iter().find(|(i, _)| i == id).map(|(_, p)| *p).unwrap_or(Pos2::new(f32::NAN, f32::NAN))
    }

    #[test]
    fn nodes_line_up_and_spread_evenly() {
        let boxes = [node("a", 10.0, 0.0), node("b", 900.0, 30.0), node("c", 300.0, 60.0)];
        assert!(line_up(&boxes, Line::Left).iter().all(|(_, p)| p.x == 10.0));
        assert!(line_up(&boxes, Line::Top).iter().all(|(_, p)| p.y == 0.0));
        let across = line_up(&boxes, Line::Across);
        assert_eq!((at(&across, "a").x, at(&across, "c").x, at(&across, "b").x), (10.0, 455.0, 900.0));
        assert_eq!(at(&across, "c").y, 60.0);
        // too close together: they end up beside each other, not on top
        let down = line_up(&boxes, Line::Down);
        assert_eq!((at(&down, "a").y, at(&down, "b").y, at(&down, "c").y), (0.0, 108.0, 216.0));
    }

    #[test]
    fn tidy_runs_from_left_to_right_and_nothing_overlaps() {
        let boxes = [
            node("end", -50.0, 0.0),
            node("start", 700.0, 20.0),
            node("mid", 100.0, 10.0),
            node("value", 0.0, 500.0),
            node("note", 30.0, 30.0),
        ];
        let wire = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let wires = [wire("start", "mid"), wire("mid", "end"), wire("value", "end"), wire("gone", "end")];
        let moves = tidy(&boxes, &wires);
        assert_eq!(moves.len(), 5);
        let x = |id: &str| at(&moves, id).x;
        assert!(x("start") < x("mid") && x("mid") < x("end"));
        assert_eq!(x("value"), x("mid"), "right in front of what reads it");
        for (a, pa) in &moves {
            for (b, pb) in moves.iter().filter(|(b, _)| b != a) {
                let (ra, rb) = (
                    Rect::from_min_size(*pa, vec2(200.0, 100.0)),
                    Rect::from_min_size(*pb, vec2(200.0, 100.0)),
                );
                assert!(!ra.intersects(rb), "{a} and {b}");
            }
        }
    }

    #[test]
    fn a_loop_does_not_hang_it() {
        let boxes = [node("a", 0.0, 0.0), node("b", 0.0, 200.0), node("c", 0.0, 400.0)];
        let wire = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let moves = tidy(&boxes, &[wire("a", "b"), wire("b", "c"), wire("c", "a"), wire("b", "b")]);
        assert!(at(&moves, "a").x < at(&moves, "b").x && at(&moves, "b").x < at(&moves, "c").x);
    }
}
