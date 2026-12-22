//! Draws the navigation bar from its layout: the overlay's own bar, the preview in the settings and the small
//! pictures of the ready-made styles all come through here.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use egui::epaint::{Mesh, PathShape, PathStroke, Shadow};
use egui::{
    Color32, CornerRadius, Galley, Painter, Pos2, Rect, Shape as Drawn, Stroke, StrokeKind, Vec2, pos2, vec2,
};

use super::layout::{ICON_GAP, NavLayout};
use super::style::{Border, Face, Ground, Heft, Marker, NavStyle, Numbers, Shape, Shows, Side};
use crate::fonts::Weight;
use crate::overlay::backing::Backing;
use crate::paint::{self, Corners};
use crate::text::Text;
use crate::theme::{Gradient, GradientKind, Role, Tokens, alpha, mix};
use crate::widgets::IconShape;

/// Caelestia's surface colour as `0xRRGGBB`, or `u32::MAX` when Caelestia is off.
static CAELESTIA: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn set_caelestia_colour(colour: Option<Color32>) {
    let packed = colour.map_or(u32::MAX, |c| u32::from_be_bytes([0, c.r(), c.g(), c.b()]));
    CAELESTIA.store(packed, Ordering::Relaxed);
}

fn caelestia_colour() -> Option<Color32> {
    let packed = CAELESTIA.load(Ordering::Relaxed);
    let [_, r, g, b] = packed.to_be_bytes();
    (packed != u32::MAX).then(|| Color32::from_rgb(r, g, b))
}

/// The colours that go together on one background.
struct Inks {
    idle: Color32,
    hover: Color32,
    open: Color32,
    /// Markers that are lines or dots.
    line: Color32,
    hovered: Color32,
}

pub struct Brush<'a> {
    pub painter: &'a Painter,
    pub tokens: &'a Tokens,
    pub style: &'a NavStyle,
    /// How round Caelestia's border is, for a bar that grows out of it.
    pub border_round: Option<f32>,
}

/// A page's or an extra's words, laid out in the bar's font without a colour yet.
pub fn words(painter: &Painter, tokens: &Tokens, style: &NavStyle, text: &str) -> Arc<Galley> {
    let shown = if style.capitals { text.to_uppercase() } else { text.to_owned() };
    let weight = match style.heft {
        Heft::Regular => Weight::Regular,
        Heft::Medium => Weight::Medium,
        Heft::Bold => Weight::SemiBold,
    };
    let mut words = Text::new(shown).px(style.text_size).weight(weight).colour(Color32::PLACEHOLDER);
    if style.letters > 0.0 {
        words = words.spacing(style.letters / 100.0);
    }
    if style.face == Face::Mono {
        words = words.mono();
    }
    painter.layout_job(words.job(tokens))
}

/// The side of an icon next to text of the style's size.
pub fn icon_size(tokens: &Tokens, style: &NavStyle) -> f32 {
    (tokens.fs(style.text_size) * 1.28).round()
}

impl Brush<'_> {
    fn accent(&self) -> Gradient {
        let p = &self.tokens.p;
        p.gradient(Role::Primary).cloned().unwrap_or_else(|| Gradient {
            kind: GradientKind::Linear,
            angle: 100.0,
            stops: vec![(0.0, p.primary), (1.0, mix(p.primary, p.primary_text, 0.55))],
        })
    }

    /// 1, or less in a small picture of the bar.
    fn scale(&self) -> f32 {
        self.style.edge_pad / 6.0
    }

    fn on_accent(&self) -> bool {
        matches!(self.style.ground, Ground::Accent | Ground::Gradient)
    }

    /// The background's colour; a gradient's beginning.
    fn ground(&self) -> Option<Color32> {
        let p = &self.tokens.p;
        let c = match self.style.ground {
            Ground::Base => p.bg_base,
            Ground::Card => p.bg_card,
            Ground::Accent => p.primary,
            Ground::Gradient => self.accent().at(0.0),
            // the overlay is blurred behind it, unless performance mode turned that off
            Ground::Glass if self.tokens.performance => p.bg_base,
            Ground::Glass => alpha(mix(p.bg_base, p.text_primary, 0.05), 0.62),
            Ground::Caelestia => caelestia_colour().unwrap_or(p.bg_base),
            Ground::None => return None,
        };
        Some(c.gamma_multiply(self.style.opacity))
    }

    fn inks(&self) -> Inks {
        let p = &self.tokens.p;
        if self.on_accent() {
            return Inks {
                idle: p.on_primary.gamma_multiply(0.78),
                hover: p.on_primary,
                open: if self.style.marker == Marker::Pill { p.primary } else { p.on_primary },
                line: p.on_primary,
                hovered: p.on_primary.gamma_multiply(0.14),
            };
        }
        let bare = self.style.ground == Ground::None || self.style.opacity < 0.4;
        let open = match self.style.marker {
            Marker::Pill | Marker::Glow => p.on_primary,
            Marker::Card => p.text_primary,
            _ => p.primary_text,
        };
        Inks {
            // straight on the wallpaper the quieter colour cannot be read
            idle: if bare { p.text_primary.gamma_multiply(0.86) } else { p.text_secondary },
            hover: p.text_primary,
            open,
            line: p.primary,
            hovered: if bare { p.bg_card_hover.gamma_multiply(0.6) } else { p.bg_card_hover },
        }
    }

    fn round(&self) -> f32 {
        self.style.rounding.unwrap_or_else(|| self.tokens.r())
    }

    /// The bar's corners: a bar that hangs is square where it touches the edge.
    fn corners(&self, bar: Rect) -> Corners {
        let most = bar.width().min(bar.height()) / 2.0;
        let r = self.round().min(most);
        match self.style.shape {
            Shape::Pill => Corners([most; 4]),
            Shape::Rounded => Corners([r; 4]),
            Shape::Square | Shape::Full => Corners([0.0; 4]),
            Shape::Tab | Shape::Flow => Corners(match self.style.side {
                Side::Top => [0.0, 0.0, r, r],
                Side::Bottom => [r, r, 0.0, 0.0],
                Side::Left => [0.0, r, r, 0.0],
                Side::Right => [r, 0.0, 0.0, r],
            }),
        }
    }

    fn pill_round(&self, pill: Rect) -> f32 {
        let most = pill.width().min(pill.height()) / 2.0;
        match self.style.shape {
            Shape::Square => 0.0,
            Shape::Pill => most,
            // inside a round corner a smaller round one looks parallel
            Shape::Rounded => (self.round() - 5.0).clamp(0.0, most),
            Shape::Tab | Shape::Full | Shape::Flow => self.round().min(most),
        }
    }

    /// The two hollow corners between the bar and the edge it grows out of: the corner itself and the points of its
    /// arc, from the edge to the bar's side.
    fn hollows(&self, layout: &NavLayout) -> Vec<(Pos2, Vec<Pos2>)> {
        if self.style.shape != Shape::Flow {
            return Vec::new();
        }
        let bar = layout.bar;
        let r = self.border_round.unwrap_or(self.round()).clamp(4.0, layout.extent.max(4.0));
        let (inward, ends) = match self.style.side {
            Side::Top => {
                (vec2(0.0, 1.0), [(bar.left_top(), vec2(-1.0, 0.0)), (bar.right_top(), vec2(1.0, 0.0))])
            }
            Side::Bottom => (
                vec2(0.0, -1.0),
                [(bar.left_bottom(), vec2(-1.0, 0.0)), (bar.right_bottom(), vec2(1.0, 0.0))],
            ),
            Side::Left => {
                (vec2(1.0, 0.0), [(bar.left_top(), vec2(0.0, -1.0)), (bar.left_bottom(), vec2(0.0, 1.0))])
            }
            Side::Right => {
                (vec2(-1.0, 0.0), [(bar.right_top(), vec2(0.0, -1.0)), (bar.right_bottom(), vec2(0.0, 1.0))])
            }
        };
        let arc = |corner: Pos2, away: Vec2| {
            (0..=12)
                .map(|i| {
                    let t = (90.0 * i as f32 / 12.0).to_radians();
                    corner + away * r * (1.0 - t.sin()) + inward * r * (1.0 - t.cos())
                })
                .collect::<Vec<_>>()
        };
        ends.into_iter().map(|(corner, away)| (corner, arc(corner, away))).collect()
    }

    /// The bar without its pages.
    pub fn bar(&self, layout: &NavLayout) {
        let (painter, tokens, style) = (self.painter, self.tokens, self.style);
        let bar = layout.bar;
        let corners = self.corners(bar);
        let [nw, ne, se, sw] = corners.0.map(|r| r.round() as u8);
        let rounding = CornerRadius { nw, ne, se, sw };
        let ground = self.ground();
        let small = self.scale() < 0.8;
        if ground.is_none() && !small && Backing::of(painter.ctx()) != Backing::None {
            painter.add(Backing::Shadow.shape(bar.shrink(10.0), tokens));
        }
        if style.glow > 0.0 && !tokens.performance {
            let color = alpha(tokens.p.primary, style.glow / 100.0 * 0.6);
            painter.add(Shadow { offset: [0, 0], blur: 30, spread: 2, color }.as_shape(bar, rounding));
        }
        if style.shadow > 0.0 && ground.is_some() {
            let color = Color32::from_black_alpha((style.shadow / 100.0 * 170.0) as u8);
            painter.add(Shadow { offset: [0, 5], blur: 26, spread: 0, color }.as_shape(bar, rounding));
        }
        if let Some(colour) = ground {
            if style.ground == Ground::Gradient {
                let mesh = paint::gradient_mesh(bar, corners, &self.accent(), style.opacity, 1.0);
                painter.add(Drawn::mesh(mesh));
            } else {
                painter.rect_filled(bar, rounding, colour);
            }
            let far = if style.ground == Ground::Gradient {
                self.accent().at(1.0).gamma_multiply(style.opacity)
            } else {
                colour
            };
            for ((corner, arc), colour) in self.hollows(layout).into_iter().zip([colour, far]) {
                let mut mesh = Mesh::default();
                mesh.colored_vertex(corner, colour);
                arc.iter().for_each(|p| mesh.colored_vertex(*p, colour));
                (1..arc.len() as u32).for_each(|i| mesh.add_triangle(0, i, i + 1));
                painter.add(Drawn::mesh(mesh));
                // a mesh has hard edges, so a thin line softens the curve
                painter.add(Drawn::line(arc, Stroke::new(1.0, colour.gamma_multiply(0.5))));
            }
        }
        self.border(layout, rounding);
        if let Some(line) = layout.line {
            if self.on_accent() {
                painter.rect_filled(line, 0.0, tokens.p.on_primary.gamma_multiply(0.6));
            } else {
                paint::fill(painter, line, 0.0, tokens, Role::Primary, 1.0);
            }
        }
        for ends in &layout.dividers {
            let colour =
                if self.on_accent() { tokens.p.on_primary.gamma_multiply(0.3) } else { tokens.p.border };
            painter.line_segment(*ends, Stroke::new(1.0, colour));
        }
    }

    fn border(&self, layout: &NavLayout, rounding: CornerRadius) {
        let (painter, tokens, style) = (self.painter, self.tokens, self.style);
        let bar = layout.bar;
        let width = style.border_width;
        // where the bar touches the edge there is no border
        let touches = matches!(style.shape, Shape::Tab | Shape::Full | Shape::Flow)
            && (style.gap <= 0.0 || style.shape == Shape::Flow);
        let clip = if touches {
            let mut open = bar.expand(1.0);
            match style.side {
                Side::Top => open.min.y = bar.min.y + width,
                Side::Bottom => open.max.y = bar.max.y - width,
                Side::Left => open.min.x = bar.min.x + width,
                Side::Right => open.max.x = bar.max.x - width,
            }
            open
        } else {
            bar.expand(1.0)
        };
        let clipped = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
        let flat = match style.border {
            Border::None => return,
            Border::Line => Some(tokens.p.border),
            Border::Accent => Some(tokens.p.primary),
            Border::Gradient => None,
        };
        let colours = self.accent();
        let gradient = move |over: Rect, at: Pos2| {
            let along = (at.x - over.min.x) / over.width().max(1.0);
            let down = (at.y - over.min.y) / over.height().max(1.0);
            colours.at((along * 0.8 + down * 0.2).clamp(0.0, 1.0))
        };
        let hollows = self.hollows(layout);
        if hollows.is_empty() {
            match flat {
                Some(colour) => {
                    clipped.rect_stroke(bar, rounding, Stroke::new(width, colour), StrokeKind::Inside);
                }
                None => {
                    let r = Corners(self.corners(bar).0.map(|r| (r - width / 2.0).max(0.0)));
                    let points = paint::rounded_outline(bar.shrink(width / 2.0), r);
                    clipped.add(PathShape::closed_line(points, PathStroke::new_uv(width, gradient)));
                }
            }
            return;
        }
        // one line from the edge down the first hollow, around the bar and up the second one
        let r = Corners(self.corners(bar).0.map(|r| (r - width / 2.0).max(0.0)));
        let first = &hollows[0].1;
        let inner: Vec<Pos2> = {
            let outline = paint::rounded_outline(bar.shrink(width / 2.0), r);
            let deep = |p: &Pos2| match style.side {
                Side::Top => p.y > bar.min.y + first[first.len() - 1].y - first[0].y,
                Side::Bottom => p.y < bar.max.y - (first[0].y - first[first.len() - 1].y),
                Side::Left => p.x > bar.min.x + first[first.len() - 1].x - first[0].x,
                Side::Right => p.x < bar.max.x - (first[0].x - first[first.len() - 1].x),
            };
            let mut points: Vec<Pos2> = outline.into_iter().filter(deep).collect();
            // from the end the first hollow is at to the other
            if style.side.lies() {
                points.sort_by(|a, b| a.x.total_cmp(&b.x));
            } else {
                points.sort_by(|a, b| a.y.total_cmp(&b.y));
            }
            points
        };
        let mut line = first.clone();
        line.extend(inner);
        line.extend(hollows[1].1.iter().rev());
        let stroke = match flat {
            Some(colour) => PathStroke::new(width, colour),
            None => PathStroke::new_uv(width, gradient),
        };
        painter.add(PathShape::line(line, stroke));
    }

    /// The marker of the open page, at `at` (which may be on its way from another pill).
    pub fn marker(&self, layout: &NavLayout, at: Rect, strength: f32) {
        let (painter, tokens, style) = (self.painter, self.tokens, self.style);
        let p = &tokens.p;
        let r = self.pill_round(at);
        let line = self.inks().line.gamma_multiply(strength);
        let side = style.side;
        match style.marker {
            Marker::Pill if self.on_accent() => {
                painter.rect_filled(at, r, p.on_primary.gamma_multiply(strength));
            }
            Marker::Pill => paint::fill(painter, at, r, tokens, Role::Primary, strength),
            Marker::Tint => {
                painter.rect_filled(at, r, line.gamma_multiply(0.18));
            }
            Marker::Outline => {
                painter.rect_stroke(at, r, Stroke::new(1.5, line), StrokeKind::Inside);
            }
            Marker::Underline => {
                let inset = 6.0_f32.min(at.width() / 4.0);
                let under = match side {
                    Side::Top | Side::Bottom => {
                        Rect::from_x_y_ranges(at.min.x + inset..=at.max.x - inset, at.max.y - 2.0..=at.max.y)
                    }
                    Side::Left => Rect::from_x_y_ranges(at.max.x - 2.0..=at.max.x, at.y_range().shrink(6.0)),
                    Side::Right => Rect::from_x_y_ranges(at.min.x..=at.min.x + 2.0, at.y_range().shrink(6.0)),
                };
                painter.rect_filled(under, 1.0, line);
            }
            Marker::EdgeLine => {
                painter.rect_filled(at, r, line.gamma_multiply(0.14));
                let (w, bar) = (style.accent_width.max(2.0), layout.bar);
                let edge = match side {
                    Side::Top => Rect::from_x_y_ranges(at.x_range().shrink(4.0), bar.min.y..=bar.min.y + w),
                    Side::Bottom => {
                        Rect::from_x_y_ranges(at.x_range().shrink(4.0), bar.max.y - w..=bar.max.y)
                    }
                    Side::Left => Rect::from_x_y_ranges(bar.min.x..=bar.min.x + w, at.y_range().shrink(4.0)),
                    Side::Right => Rect::from_x_y_ranges(bar.max.x - w..=bar.max.x, at.y_range().shrink(4.0)),
                };
                painter.rect_filled(edge, w / 2.0, line);
            }
            Marker::Dot => {
                let k = self.scale();
                let c = match side {
                    Side::Top | Side::Bottom => pos2(at.center().x, at.max.y - 2.5 * k),
                    Side::Left => pos2(at.max.x - 3.5 * k, at.center().y),
                    Side::Right => pos2(at.min.x + 3.5 * k, at.center().y),
                };
                painter.circle_filled(c, (2.6 * k).max(1.2), line);
            }
            Marker::Glow => {
                if !tokens.performance {
                    let color = line.gamma_multiply(0.6);
                    painter.add(Shadow { offset: [0, 0], blur: 20, spread: 1, color }.as_shape(at, r));
                }
                paint::fill(painter, at, r, tokens, Role::Primary, strength);
            }
            Marker::Card => {
                let color = Color32::from_black_alpha((70.0 * strength) as u8);
                painter.add(Shadow { offset: [0, 2], blur: 8, spread: 0, color }.as_shape(at, r));
                let lifted = mix(p.bg_card_hover, p.text_primary, 0.06).gamma_multiply(strength);
                let stroke = Stroke::new(1.0, mix(p.border, p.text_muted, 0.4).gamma_multiply(strength));
                painter.rect(at, r, lifted, stroke, StrokeKind::Inside);
            }
            Marker::Brackets => {
                let font = tokens.font(style.text_size, Weight::Medium, true);
                let inset = style.pad.0 * 0.3;
                for (x, align, bracket) in [
                    (at.min.x + inset, egui::Align2::LEFT_CENTER, "["),
                    (at.max.x - inset, egui::Align2::RIGHT_CENTER, "]"),
                ] {
                    painter.text(pos2(x, at.center().y), align, bracket, font.clone(), line);
                }
            }
            Marker::Text => {}
        }
    }

    /// What lies behind a page under the mouse.
    pub fn hovered(&self, pill: Rect, strength: f32) {
        // a filled shape would only be in the way of a style without any
        if matches!(self.style.marker, Marker::Brackets | Marker::Underline | Marker::Text) || self.style.grow
        {
            return;
        }
        let colour = self.inks().hovered.gamma_multiply(strength);
        self.painter.rect_filled(pill, self.pill_round(pill), colour);
    }

    /// One page: its icon, its name, or both.
    pub fn page(&self, pill: Rect, key: &str, name: &Arc<Galley>, shows: Shows, state: PillState) {
        let inks = self.inks();
        let colour = if state.open {
            inks.open
        } else if state.hovered {
            inks.hover
        } else {
            inks.idle
        }
        .gamma_multiply(state.strength);
        let icon = icon_size(self.tokens, self.style);
        let named = match shows {
            Shows::Names | Shows::Both => true,
            Shows::Icons => false,
            Shows::Open => state.open,
        };
        let wide = match (shows == Shows::Names, named) {
            (true, _) => name.size().x,
            (_, true) => icon + ICON_GAP + name.size().x,
            _ => icon,
        };
        let c = pill.center();
        // a column of names reads better from one left edge
        let left =
            if self.style.side.lies() || !named { c.x - wide / 2.0 } else { pill.min.x + self.style.pad.0 };
        let mut x = left;
        if shows != Shows::Names {
            let size = icon * (1.0 + 0.22 * state.grown);
            let centre = pos2(left + icon / 2.0, c.y);
            IconShape::of_page(key).paint_line(
                self.painter,
                Rect::from_center_size(centre, Vec2::splat(size)),
                colour,
            );
            x += icon + ICON_GAP;
        }
        if named {
            self.painter.galley(pos2(x, c.y - name.size().y / 2.0), name.clone(), colour);
        }
        if state.focused {
            let ring = Stroke::new(1.5, inks.line);
            self.painter.rect_stroke(pill, self.pill_round(pill), ring, StrokeKind::Inside);
        }
        if let Some(n) = state.number {
            let font = self.tokens.font(9.0, Weight::SemiBold, true);
            let at = pill.right_top() + vec2(-9.0, 7.0);
            self.painter.circle_filled(at, 7.0, self.tokens.p.bg_card);
            self.painter.circle_stroke(at, 7.0, Stroke::new(1.0, self.tokens.p.border));
            self.painter.text(at, egui::Align2::CENTER_CENTER, n, font, self.tokens.p.text_primary);
        }
    }

    /// An icon button at one of the ends, or the ⋯ of the pages that did not fit.
    pub fn button(&self, rect: Rect, icon: IconShape, hovered: bool) {
        let inks = self.inks();
        if hovered {
            let side = rect.width().min(rect.height());
            self.painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::splat(side)),
                side / 2.0,
                inks.hovered,
            );
        }
        let side = icon_size(self.tokens, self.style).min(rect.height()).min(rect.width());
        let colour = if hovered { inks.hover } else { inks.idle };
        icon.paint_line(self.painter, Rect::from_center_size(rect.center(), Vec2::splat(side)), colour);
    }

    pub fn extra_words(&self, rect: Rect, text: &Arc<Galley>) {
        let at = rect.center() - text.size() / 2.0;
        self.painter.galley(at, text.clone(), self.inks().hover);
    }

    pub fn logo(&self, rect: Rect) {
        let colour = if self.on_accent() { self.tokens.p.on_primary } else { self.tokens.p.primary };
        paint::sparkle(self.painter, rect.center(), rect.height().min(rect.width()), colour);
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PillState {
    pub open: bool,
    pub hovered: bool,
    pub focused: bool,
    /// How far the icon has grown under the mouse, 0 to 1.
    pub grown: f32,
    pub number: Option<usize>,
    pub strength: f32,
}

impl PillState {
    pub fn plain(open: bool) -> PillState {
        PillState { open, hovered: false, focused: false, grown: 0.0, number: None, strength: 1.0 }
    }
}

/// Whether the pages' numbers show now.
pub fn numbered(style: &NavStyle, ctrl_held: bool) -> bool {
    match style.numbers {
        Numbers::Always => true,
        Numbers::WithCtrl => ctrl_held,
        Numbers::Never => false,
    }
}
