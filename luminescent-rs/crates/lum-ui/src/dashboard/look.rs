//! How boxes look: Settings → Dashboard for all of them, and what one box says about itself (right-click its header).

use egui::{Color32, Pos2, Rect, pos2, vec2};
use lum_core::dashboard::{HEAD_ROW_H, HEADER_H, ItemView, ROW_H, SEP_ROW_H, TabView};
use lum_core::settings::Settings;

use crate::theme::Tokens;
use crate::widgets::IconShape;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    List,
    /// Small icons with the name under them.
    Icons,
    /// Two wide tiles in a row.
    Tiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Header {
    #[default]
    Bar,
    /// The bar in the box's colour.
    Filled,
    /// The words with nothing behind them.
    Plain,
    /// Only a thin strip to drag the box by.
    None,
}

pub(super) const VIEWS: &[(&str, &str, View)] =
    &[("list", "A list", View::List), ("icons", "Icons", View::Icons), ("tiles", "Tiles", View::Tiles)];
pub(super) const HEADERS: &[(&str, &str, Header)] = &[
    ("bar", "A bar", Header::Bar),
    ("filled", "A bar in its colour", Header::Filled),
    ("plain", "Only the words", Header::Plain),
    ("none", "None", Header::None),
];

fn view_of(key: &str) -> Option<View> {
    VIEWS.iter().find(|(k, _, _)| *k == key).map(|v| v.2)
}

fn header_of(key: &str) -> Option<Header> {
    HEADERS.iter().find(|(k, _, _)| *k == key).map(|v| v.2)
}

/// Settings → Dashboard & Scripts: what holds for every box that does not say otherwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxLook {
    pub view: View,
    pub header: Header,
    /// 0 to 1: how much of what is behind a box it hides.
    pub solid: f32,
    pub row_h: f32,
    pub badges: bool,
    pub hotkeys: bool,
    pub counts: bool,
}

impl Default for BoxLook {
    fn default() -> BoxLook {
        BoxLook {
            view: View::List,
            header: Header::Bar,
            solid: 1.0,
            row_h: ROW_H as f32,
            badges: true,
            hotkeys: true,
            counts: true,
        }
    }
}

impl BoxLook {
    pub fn from_settings(settings: &Settings) -> BoxLook {
        let on = |key: &str| settings.get_bool(key, true);
        BoxLook {
            view: settings.get_str("dashboard.box_look").and_then(view_of).unwrap_or_default(),
            header: settings.get_str("dashboard.header_style").and_then(header_of).unwrap_or_default(),
            solid: settings.get_f64("dashboard.box_opacity").unwrap_or(1.0).clamp(0.0, 1.0) as f32,
            row_h: match settings.get_str("dashboard.density") {
                Some("compact") => 26.0,
                Some("large") => 40.0,
                _ => ROW_H as f32,
            },
            badges: on("dashboard.show_badges"),
            hotkeys: on("dashboard.show_hotkeys"),
            counts: on("dashboard.show_counts"),
        }
    }
}

/// The look of one box: its own choices over the settings.
#[derive(Debug, Clone, Copy)]
pub(super) struct Look {
    pub base: BoxLook,
    pub accent: Color32,
    pub icon: Option<IconShape>,
}

impl Look {
    pub fn of(tab: &TabView<'_>, base: &BoxLook, tokens: &Tokens) -> Look {
        let own = |key: &str| tab.look(key).unwrap_or_default();
        let mut base = *base;
        if tab.kind() == "widget" {
            base.header = Header::None;
        }
        base.view = view_of(own("view")).unwrap_or(base.view);
        base.header = header_of(own("header")).unwrap_or(base.header);
        if tab.collapsed() && base.header == Header::None {
            // folded, a box without a header would be a line nobody can find again
            base.header = Header::Plain;
        }
        base.solid = tab.solid().map_or(base.solid, |v| v.clamp(0.0, 1.0) as f32);
        let accent = lum_theme::Rgb::parse(own("accent")).map_or(tokens.p.primary, crate::theme::colour);
        let icon = own("icon");
        let icon = crate::widgets::icons::ALL.iter().find(|i| format!("{i:?}") == icon).copied();
        Look { base, accent, icon }
    }

    pub fn head_h(&self) -> f32 {
        if self.base.header == Header::None { 12.0 } else { HEADER_H as f32 }
    }
}

/// Where the items of a box go, from its top left corner, and how tall they are together.
pub(super) fn places<'a>(
    items: impl Iterator<Item = ItemView<'a>>,
    look: &BoxLook,
    width: f32,
) -> (Vec<Rect>, f32) {
    let (tile_h, per_row) = match look.view {
        View::List => (look.row_h, 1),
        View::Icons => (74.0, (width / 78.0).floor().max(1.0) as usize),
        View::Tiles => (54.0, (width / 130.0).floor().max(1.0) as usize),
    };
    let gap = if per_row > 1 || look.view != View::List { 4.0 } else { 0.0 };
    let tile_w = (width - gap * (per_row - 1) as f32) / per_row as f32;
    let (mut out, mut y, mut col) = (Vec::new(), 0.0, 0);
    for item in items {
        let whole = match item.kind() {
            "separator" => Some(SEP_ROW_H as f32),
            "heading" => Some(HEAD_ROW_H as f32),
            _ => None,
        };
        if whole.is_some() && col > 0 {
            (y, col) = (y + tile_h + gap, 0);
        }
        if let Some(h) = whole {
            out.push(Rect::from_min_size(pos2(0.0, y), vec2(width, h)));
            y += h;
            continue;
        }
        let x = col as f32 * (tile_w + gap);
        out.push(Rect::from_min_size(pos2(x, y), vec2(tile_w, tile_h)));
        col += 1;
        if col == per_row {
            (y, col) = (y + tile_h + gap, 0);
        }
    }
    if col > 0 {
        y += tile_h + gap;
    }
    (out, y)
}

/// How many of the rows or tiles come before `at`: the place something dropped there gets.
pub(super) fn index_at(rows: &[Rect], at: Pos2) -> usize {
    let beside = |r: &Rect| rows.iter().any(|o| o.min.y == r.min.y && o.min.x != r.min.x);
    rows.iter()
        .filter(|r| {
            if beside(r) {
                r.max.y <= at.y || (r.min.y <= at.y && r.center().x <= at.x)
            } else {
                r.center().y <= at.y
            }
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_wrap_and_a_heading_takes_a_line_of_its_own() {
        let items: Vec<serde_json::Value> = vec![
            serde_json::json!({"kind": "item"}),
            serde_json::json!({"kind": "item"}),
            serde_json::json!({"kind": "item"}),
            serde_json::json!({"kind": "heading"}),
            serde_json::json!({"kind": "item"}),
        ];
        let views = || items.iter().map(|v| ItemView(v.as_object().unwrap()));
        let look = BoxLook { view: View::Tiles, ..Default::default() };
        let (rows, height) = places(views(), &look, 280.0);
        assert_eq!(rows[0].min.y, rows[1].min.y);
        assert!(rows[2].min.y > rows[1].min.y && rows[2].min.x == 0.0);
        assert!(rows[3].width() == 280.0 && rows[3].min.y >= rows[2].max.y);
        assert!(height >= rows[4].max.y);
        assert_eq!(index_at(&rows, rows[1].left_center()), 1);
        assert_eq!(index_at(&rows, rows[1].right_center()), 2);
        assert_eq!(index_at(&rows, rows[4].right_bottom()), 5);
        let (list, height) = places(views(), &BoxLook::default(), 280.0);
        assert_eq!(height, 4.0 * ROW_H as f32 + HEAD_ROW_H as f32);
        assert_eq!(index_at(&list, list[2].center()), 3);
    }
}
