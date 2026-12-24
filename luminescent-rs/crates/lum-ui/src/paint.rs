//! Painting by hand: gradient fills, the accent glow, the dot grid and the sparkle mark.
//!
//! Gradients are meshes, not textures, so they stay sharp at any size and on any scale. Each one is cut into
//! cells along which the colour only changes linearly (bands between stops, rings, wedges), each cell is
//! clipped to the rounded rectangle, and the rim gets a one-pixel fringe so the corners are as smooth as egui's
//! own shapes. A finished mesh is cached by its rect and gradient, so a panel background costs nothing to
//! repaint. The glow and the dot grid are textures made once per colour and size, the same "paint it once"
//! rule the Python `_Backdrop` follows.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::epaint::{CubicBezierShape, Mesh};
use egui::{
    Color32, ColorImage, Context, Id, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, TextureHandle,
    TextureOptions, TextureWrapMode, Vec2, pos2, vec2,
};

use lum_theme::style::Dots;

use crate::theme::{Gradient, GradientKind, Role, Tokens, alpha as with_alpha};

/// Fills `rect` with a colour role: its gradient when the theme has one, else its colour. Like
/// `theme.qbrush(role, rect, alpha)`.
pub fn fill(
    painter: &Painter,
    rect: Rect,
    radius: impl Into<Corners>,
    tokens: &Tokens,
    role: Role,
    alpha: f32,
) {
    painter.add(fill_shape(painter.ctx(), rect, radius, tokens, role, alpha));
}

/// The rounding of each corner of a rectangle: north-west, north-east, south-east, south-west.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Corners(pub [f32; 4]);

impl From<f32> for Corners {
    fn from(r: f32) -> Corners {
        Corners([r; 4])
    }
}

impl Corners {
    /// Rounds the corners of `part` that sit on a corner of `outer` by `r`, and leaves the others square. A bar
    /// or sidebar filled up to the edge of a rounded panel would otherwise paint square corners over the panel's
    /// round ones.
    pub fn inside(part: Rect, outer: Rect, r: f32) -> Corners {
        let near = |a: Pos2, b: Pos2| (a - b).length() <= 1.5;
        let round = |a: Pos2, b: Pos2| if near(a, b) { r.max(0.0) } else { 0.0 };
        Corners([
            round(part.left_top(), outer.left_top()),
            round(part.right_top(), outer.right_top()),
            round(part.right_bottom(), outer.right_bottom()),
            round(part.left_bottom(), outer.left_bottom()),
        ])
    }

    fn uniform(self) -> Option<f32> {
        let [a, b, c, d] = self.0;
        (a == b && b == c && c == d).then_some(a)
    }

    fn egui(self) -> egui::CornerRadius {
        let at = |r: f32| r.round().clamp(0.0, 255.0) as u8;
        let [nw, ne, se, sw] = self.0;
        egui::CornerRadius { nw: at(nw), ne: at(ne), se: at(se), sw: at(sw) }
    }

    fn hash_into(self, hasher: &mut impl Hasher) {
        for r in self.0 {
            r.to_bits().hash(hasher);
        }
    }
}

/// The shape [`fill`] paints, for putting behind content that is laid out first.
pub fn fill_shape(
    ctx: &Context,
    rect: Rect,
    radius: impl Into<Corners>,
    tokens: &Tokens,
    role: Role,
    alpha: f32,
) -> Shape {
    let radius = radius.into();
    match tokens.p.gradient(role) {
        Some(g) if rect.is_positive() => {
            let feather = 1.0 / ctx.pixels_per_point();
            Shape::Mesh(cached_mesh(ctx, rect, radius, g, alpha, feather))
        }
        Some(_) => Shape::Noop,
        None => {
            let colour = tokens.p.colour(role).gamma_multiply(alpha.clamp(0.0, 1.0));
            match radius.uniform() {
                Some(r) => Shape::rect_filled(rect, r, colour),
                None => Shape::rect_filled(rect, radius.egui(), colour),
            }
        }
    }
}

/// Fills a rounded rectangle with a gradient. `alpha` fades the whole fill.
pub fn gradient(painter: &Painter, rect: Rect, radius: f32, g: &Gradient, alpha: f32) {
    if !rect.is_positive() {
        return;
    }
    let feather = 1.0 / painter.ctx().pixels_per_point();
    let mesh = cached_mesh(painter.ctx(), rect, radius.into(), g, alpha, feather);
    painter.add(Shape::Mesh(mesh));
}

fn cached_mesh(
    ctx: &Context,
    rect: Rect,
    radius: Corners,
    g: &Gradient,
    alpha: f32,
    feather: f32,
) -> Arc<Mesh> {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for f in [rect.width(), rect.height(), alpha, feather, g.angle] {
        f.to_bits().hash(&mut hasher);
    }
    radius.hash_into(&mut hasher);
    (g.kind as u8).hash(&mut hasher);
    for (pos, colour) in &g.stops {
        pos.to_bits().hash(&mut hasher);
        colour.to_array().hash(&mut hasher);
    }
    let shape = hasher.finish();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (shape, rect.min.x.to_bits(), rect.min.y.to_bits()).hash(&mut hasher);
    let place = hasher.finish();
    let id = Id::unique("lum-gradient-meshes");
    let found = ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<MeshCache>(id);
        cache.get(place).map(Ok).or_else(|| cache.get(shape).map(Err))
    });
    let at_corner = match found {
        Some(Ok(mesh)) => return mesh,
        Some(Err(mesh)) => mesh,
        None => {
            #[cfg(test)]
            MESHES_MADE.with(|n| n.set(n.get() + 1));
            let at_corner = rect.translate(-rect.min.to_vec2());
            Arc::new(gradient_mesh(at_corner, radius, g, alpha, feather))
        }
    };
    // a list that scrolls moves its cards every frame: moving a mesh is far cheaper than cutting a new one
    let mut mesh = (*at_corner).clone();
    mesh.translate(rect.min.to_vec2());
    let mesh = Arc::new(mesh);
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<MeshCache>(id);
        cache.insert(shape, at_corner);
        cache.insert(place, mesh.clone());
    });
    mesh
}

#[cfg(test)]
thread_local! {
    static MESHES_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Meshes by their shape (at the corner of the screen) and by their shape and place, with when each was last used.
#[derive(Clone, Default)]
struct MeshCache {
    meshes: HashMap<u64, (Arc<Mesh>, u64)>,
    uses: u64,
}

impl MeshCache {
    const MOST: usize = 512;

    fn get(&mut self, key: u64) -> Option<Arc<Mesh>> {
        self.uses += 1;
        let (mesh, used) = self.meshes.get_mut(&key)?;
        *used = self.uses;
        Some(mesh.clone())
    }

    /// Full, the half that was not used for the longest goes.
    fn insert(&mut self, key: u64, mesh: Arc<Mesh>) {
        self.uses += 1;
        if self.meshes.len() >= Self::MOST {
            let mut used: Vec<u64> = self.meshes.values().map(|(_, u)| *u).collect();
            used.sort_unstable();
            let old = used[used.len() / 2];
            self.meshes.retain(|_, (_, u)| *u > old);
        }
        self.meshes.insert(key, (mesh, self.uses));
    }
}

/// The mesh for a gradient-filled rounded rectangle, with a fringe `feather` wide around it.
pub fn gradient_mesh(rect: Rect, radius: impl Into<Corners>, g: &Gradient, alpha: f32, feather: f32) -> Mesh {
    let outline = soft_outline(rect, radius.into(), feather);
    let alpha = alpha.clamp(0.0, 1.0);
    let colour = |t: f32| g.at(t).gamma_multiply(alpha);
    // inside a band that starts at `from`: where two stops share a place the colour jumps, and the band after it
    // starts with the second one's
    let banded = |t: f32, from: f32, to: f32| {
        // a corner cut at the end of the band can come out a hair past it, which is the next band's colour
        let t = t.min(to);
        let start = g.stops.iter().rev().find(|s| s.0 == from).filter(|_| t <= from + 1e-4);
        start.map_or_else(|| g.at(t), |s| s.1).gamma_multiply(alpha)
    };
    let mut mesh = Mesh::default();
    match g.kind {
        GradientKind::Linear => {
            let (start, end) = linear_line(rect, g.angle);
            let dir = end - start;
            let len2 = dir.length_sq().max(1e-6);
            let t_of = |p: Pos2| (p - start).dot(dir) / len2;
            // one band between each pair of stops, plus the flat colour before the first and after the last
            let mut cuts: Vec<f32> = g.stops.iter().map(|s| s.0).collect();
            cuts.dedup();
            let mut bounds = vec![f32::NEG_INFINITY];
            bounds.extend(cuts);
            bounds.push(f32::INFINITY);
            for pair in bounds.windows(2) {
                let mut band = outline.clone();
                if pair[0].is_finite() {
                    band = clip_half_plane(&band, dir, pair[0] * len2 + start.to_vec2().dot(dir));
                }
                if pair[1].is_finite() {
                    band = clip_half_plane(&band, -dir, -(pair[1] * len2 + start.to_vec2().dot(dir)));
                }
                fan(&mut mesh, &band, |p| banded(t_of(p), pair[0], pair[1]));
            }
            fringe(&mut mesh, &outline, feather, |p| colour(t_of(p)));
        }
        GradientKind::Radial => {
            let centre = rect.center();
            let r = 0.75 * rect.width().max(rect.height());
            let t_of = |p: Pos2| (p - centre).length() / r;
            let mut rings: Vec<f32> = (0..=12).map(|i| i as f32 / 12.0).collect();
            rings.extend(g.stops.iter().map(|s| s.0));
            rings.push(2.0);
            rings.sort_by(f32::total_cmp);
            rings.dedup();
            const SLICES: usize = 64;
            for slice in 0..SLICES {
                let a0 = slice as f32 / SLICES as f32 * std::f32::consts::TAU;
                let a1 = (slice + 1) as f32 / SLICES as f32 * std::f32::consts::TAU;
                let (d0, d1) = (vec2(a0.cos(), a0.sin()), vec2(a1.cos(), a1.sin()));
                for pair in rings.windows(2) {
                    let (r0, r1) = (pair[0] * r, pair[1] * r);
                    let cell = if r0 <= 0.0 {
                        vec![centre, centre + d0 * r1, centre + d1 * r1]
                    } else {
                        vec![centre + d0 * r0, centre + d0 * r1, centre + d1 * r1, centre + d1 * r0]
                    };
                    fan(&mut mesh, &clip_convex(&cell, &outline), |p| banded(t_of(p), pair[0], pair[1]));
                }
            }
            fringe(&mut mesh, &outline, feather, |p| colour(t_of(p)));
        }
        GradientKind::Sweep => {
            let centre = rect.center();
            // Qt's QConicalGradient, as qbrush makes it: starts at (90 - angle) degrees and runs
            // anticlockwise on screen
            let start = (90.0 - g.angle).rem_euclid(360.0);
            let t_of = |p: Pos2| {
                let d = p - centre;
                let theta = (-d.y).atan2(d.x).to_degrees();
                (theta - start).rem_euclid(360.0) / 360.0
            };
            let mut cuts: Vec<f32> = (0..=96).map(|i| i as f32 / 96.0).collect();
            cuts.extend(g.stops.iter().map(|s| s.0));
            cuts.sort_by(f32::total_cmp);
            cuts.dedup();
            let far = rect.size().length() + 2.0;
            let dir = |t: f32| {
                let a = (start + t * 360.0).to_radians();
                vec2(a.cos(), -a.sin())
            };
            for pair in cuts.windows(2) {
                let (ta, tb) = (pair[0], pair[1]);
                if tb - ta < 1e-6 {
                    continue;
                }
                let wedge = [centre, centre + dir(ta) * far, centre + dir(tb) * far];
                // the colour jumps where the sweep starts again, so each wedge keeps to its own range
                let shade = |p: Pos2| {
                    if (p - centre).length_sq() < 1e-6 {
                        return colour((ta + tb) / 2.0);
                    }
                    let mut t = t_of(p);
                    if t > tb + 0.5 {
                        t -= 1.0;
                    } else if t < ta - 0.5 {
                        t += 1.0;
                    }
                    banded(t.clamp(ta, tb), ta, tb)
                };
                fan(&mut mesh, &clip_convex(&wedge, &outline), shade);
            }
            fringe(&mut mesh, &outline, feather, |p| colour(t_of(p)));
        }
    }
    mesh
}

/// Start and end of a linear gradient across `rect`, long enough that the first and last colours reach the
/// corners. `angle` works like CSS: the direction it runs in, 0 = upwards, 90 = to the right (`_line`).
fn linear_line(rect: Rect, angle: f32) -> (Pos2, Pos2) {
    let a = angle.to_radians();
    let (dx, dy) = (a.sin(), -a.cos());
    let span = (dx.abs() + dy.abs()) / 2.0;
    let at = |fx: f32, fy: f32| pos2(rect.min.x + fx * rect.width(), rect.min.y + fy * rect.height());
    (at(0.5 - dx * span, 0.5 - dy * span), at(0.5 + dx * span, 0.5 + dy * span))
}

/// The outline of a rounded rectangle, clockwise on screen, with enough points per corner to look round.
pub fn rounded_outline(rect: Rect, radius: impl Into<Corners>) -> Vec<Pos2> {
    let most = rect.width().min(rect.height()) / 2.0;
    let [nw, ne, se, sw] = radius.into().0.map(|r| r.clamp(0.0, most));
    if nw.max(ne).max(se).max(sw) < 0.5 {
        return vec![rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    }
    let corners = [
        (ne, pos2(rect.max.x - ne, rect.min.y + ne), -90.0f32, rect.right_top()),
        (se, pos2(rect.max.x - se, rect.max.y - se), 0.0, rect.right_bottom()),
        (sw, pos2(rect.min.x + sw, rect.max.y - sw), 90.0, rect.left_bottom()),
        (nw, pos2(rect.min.x + nw, rect.min.y + nw), 180.0, rect.left_top()),
    ];
    let mut points = Vec::with_capacity(4 * 17);
    for (r, centre, from, square) in corners {
        if r < 0.5 {
            points.push(square);
            continue;
        }
        let steps = ((r * 0.75).ceil() as usize).clamp(3, 16);
        for i in 0..=steps {
            let a = (from + 90.0 * i as f32 / steps as f32).to_radians();
            points.push(centre + vec2(a.cos(), a.sin()) * r);
        }
    }
    points
}

/// The outline to fill when a fringe `feather` wide goes around it. The edge has to be in the middle of the
/// fringe, as it is for egui's own shapes: with all of it outside, a fill showed past the border drawn on it.
fn soft_outline(rect: Rect, radius: Corners, feather: f32) -> Vec<Pos2> {
    let half = feather / 2.0;
    if rect.width().min(rect.height()) <= 2.0 * feather {
        return rounded_outline(rect, radius);
    }
    rounded_outline(rect.shrink(half), Corners(radius.0.map(|r| (r - half).max(0.0))))
}

/// Twice the signed area: positive for points that run clockwise on screen (y grows downwards).
fn area2(poly: &[Pos2]) -> f32 {
    poly.iter().zip(poly.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum()
}

/// The part of a convex polygon where `p · normal >= offset`.
fn clip_half_plane(poly: &[Pos2], normal: Vec2, offset: f32) -> Vec<Pos2> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    let side = |p: Pos2| p.to_vec2().dot(normal) - offset;
    for (i, &a) in poly.iter().enumerate() {
        let b = poly[(i + 1) % poly.len()];
        let (sa, sb) = (side(a), side(b));
        if sa >= 0.0 {
            out.push(a);
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            out.push(a + (b - a) * (sa / (sa - sb)));
        }
    }
    out
}

/// A convex polygon clipped to a convex outline (Sutherland and Hodgman).
fn clip_convex(poly: &[Pos2], outline: &[Pos2]) -> Vec<Pos2> {
    let sign = area2(outline).signum();
    let mut out = poly.to_vec();
    for (i, &a) in outline.iter().enumerate() {
        if out.len() < 3 {
            break;
        }
        let b = outline[(i + 1) % outline.len()];
        let edge = b - a;
        // inside is to the right of each edge for a clockwise outline
        let normal = vec2(-edge.y, edge.x) * sign;
        out = clip_half_plane(&out, normal, a.to_vec2().dot(normal));
    }
    out
}

/// A convex polygon as a fan of triangles, each corner coloured by `shade`.
fn fan(mesh: &mut Mesh, poly: &[Pos2], shade: impl Fn(Pos2) -> Color32) {
    if poly.len() < 3 {
        return;
    }
    let first = mesh.vertices.len() as u32;
    for &p in poly {
        mesh.colored_vertex(p, shade(p));
    }
    for i in 1..poly.len() as u32 - 1 {
        mesh.add_triangle(first, first + i, first + i + 1);
    }
}

/// A soft edge around a closed outline: the colour at the rim fading to nothing `width` further out.
fn fringe(mesh: &mut Mesh, outline: &[Pos2], width: f32, shade: impl Fn(Pos2) -> Color32) {
    let n = outline.len();
    if n < 3 {
        return;
    }
    let sign = area2(outline).signum();
    let first = mesh.vertices.len() as u32;
    for i in 0..n {
        let (prev, here, next) = (outline[(i + n - 1) % n], outline[i], outline[(i + 1) % n]);
        let out_of = |e: Vec2| vec2(e.y, -e.x).normalized() * sign;
        let normal = (out_of(here - prev) + out_of(next - here)).normalized();
        mesh.colored_vertex(here, shade(here));
        mesh.colored_vertex(here + normal * width, Color32::TRANSPARENT);
    }
    for i in 0..n as u32 {
        let j = (i + 1) % n as u32;
        let (a, a_out, b, b_out) = (first + 2 * i, first + 2 * i + 1, first + 2 * j, first + 2 * j + 1);
        mesh.add_triangle(a, a_out, b_out);
        mesh.add_triangle(a, b_out, b);
    }
}

/// A soft radial glow from `centre`, fading from `colour` to nothing `reach` away, kept inside the rounded
/// rectangle (`QRadialGradient` on a clipped card). A fan from the centre to the outline, with a ring where the
/// glow ends, so it fades by distance and leaves the rounded corners alone.
pub fn radial_glow(painter: &Painter, rect: Rect, radius: f32, centre: Pos2, reach: f32, colour: Color32) {
    if !rect.contains(centre) || reach <= 0.0 {
        return;
    }
    let feather = 1.0 / painter.ctx().pixels_per_point();
    let outline = soft_outline(rect, radius.into(), feather);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(centre, colour);
    let at = |d: f32| colour.gamma_multiply((1.0 - d / reach).clamp(0.0, 1.0));
    // per outline point: the point on the ring (or the outline itself when it is nearer) and the outline point
    for &p in &outline {
        let d = p.distance(centre);
        let ring = if d > reach { centre + (p - centre) * (reach / d) } else { p };
        mesh.colored_vertex(ring, at(ring.distance(centre)));
        mesh.colored_vertex(p, at(d));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        let j = (i + 1) % n;
        let (ring_i, edge_i, ring_j, edge_j) = (1 + 2 * i, 2 + 2 * i, 1 + 2 * j, 2 + 2 * j);
        mesh.add_triangle(0, ring_i, ring_j);
        mesh.add_triangle(ring_i, edge_i, edge_j);
        mesh.add_triangle(ring_i, edge_j, ring_j);
    }
    fringe(&mut mesh, &outline, feather, |p| at(p.distance(centre)));
    painter.add(Shape::mesh(mesh));
}

/// The Luminescent mark: a four-pointed sparkle with curved sides, `size` across, centred on `centre`.
pub fn sparkle(painter: &Painter, centre: Pos2, size: f32, colour: Color32) {
    let pixel = 1.0 / painter.ctx().pixels_per_point();
    // the points of a small one are a pixel wide: between two pixels they would be two soft ones
    let snap = |v: f32| ((v / pixel).floor() + 0.5) * pixel;
    let centre = if size < 40.0 { pos2(snap(centre.x), snap(centre.y)) } else { centre };
    let origin = centre - vec2(size, size) / 2.0;
    let s = size / 100.0;
    let pt = |a: f32, b: f32| origin + vec2(a * s, b * s);
    let curves = [
        [pt(50.0, 0.0), pt(54.0, 34.0), pt(66.0, 46.0), pt(100.0, 50.0)],
        [pt(100.0, 50.0), pt(66.0, 54.0), pt(54.0, 66.0), pt(50.0, 100.0)],
        [pt(50.0, 100.0), pt(46.0, 66.0), pt(34.0, 54.0), pt(0.0, 50.0)],
        [pt(0.0, 50.0), pt(34.0, 46.0), pt(46.0, 34.0), pt(50.0, 0.0)],
    ];
    let mut outline: Vec<Pos2> = Vec::new();
    for points in curves {
        let curve = CubicBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, Stroke::NONE);
        let mut flat = curve.flatten(Some(0.1));
        flat.pop();
        outline.extend(flat);
    }
    // half a pixel in, for the fringe to have the edge in its middle
    for p in &mut outline {
        *p = centre + (*p - centre) * (1.0 - pixel / size.max(1.0));
    }
    // the shape is star-shaped around its centre, so a fan from there covers it exactly
    let mut mesh = Mesh::default();
    let hub = mesh.vertices.len() as u32;
    mesh.colored_vertex(centre, colour);
    for &p in &outline {
        mesh.colored_vertex(p, colour);
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(hub, hub + 1 + i, hub + 1 + (i + 1) % n);
    }
    fringe(&mut mesh, &outline, pixel, |_| colour);
    painter.add(Shape::mesh(mesh));
}

/// How far the panel glow reaches past the panel's edge, in points.
pub const GLOW_REACH: f32 = 160.0;

/// Points per texel of the glow textures: the glow is soft, so a quarter of the resolution looks the same and
/// costs a sixteenth of the memory.
const GLOW_STEP: f32 = 4.0;

/// The soft accent halo around a panel on the overlay, plus its thin ring, like `_render_panel`. The halo is a
/// texture made once per panel size and colour.
pub fn panel_glow(painter: &Painter, rect: Rect, tokens: &Tokens) {
    let radius = tokens.r();
    if tokens.glow() {
        let texture = glow_texture(
            painter.ctx(),
            GlowShape::Panel {
                w: rect.width().round() as u32,
                h: rect.height().round() as u32,
                radius: radius as u32,
            },
            tokens.p.primary,
            tokens.glow_alpha(),
        );
        let area = rect.expand(GLOW_REACH);
        painter.image(texture.id(), area, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    painter.rect_stroke(
        rect.expand(1.5),
        radius + 1.5,
        Stroke::new(1.0, with_alpha(tokens.p.primary, 0.16)),
        StrokeKind::Middle,
    );
}

/// A soft glow around `rect` made of rings, for a box whose size or colour changes all the time: the textures of
/// [`panel_glow`] are kept, one for each. It fades out `reach` pixels away.
pub fn glow_rings(painter: &Painter, rect: Rect, radius: f32, colour: Color32, strength: f32, reach: f32) {
    let step = reach / 12.0;
    for i in 1..12 {
        let a = strength * (1.0 - i as f32 / 12.0).powi(2);
        let d = i as f32 * step;
        let ring = Stroke::new(step, with_alpha(colour, a));
        painter.rect_stroke(rect.expand(d), radius + d, ring, StrokeKind::Middle);
    }
}

/// The halo hanging from the top-centre edge of the primary screen, behind the page switcher.
pub fn top_halo(painter: &Painter, screen: Rect, tokens: &Tokens) {
    if !tokens.glow() {
        return;
    }
    let texture = glow_texture(painter.ctx(), GlowShape::Halo, tokens.p.primary, tokens.glow_alpha());
    let area = Rect::from_min_size(pos2(screen.center().x - 450.0, screen.min.y), vec2(900.0, 180.0));
    painter.image(texture.id(), area, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum GlowShape {
    Panel { w: u32, h: u32, radius: u32 },
    Halo,
}

/// A glow's shape, colour and strength (as bits).
type GlowKey = (GlowShape, [u8; 4], u32);

#[derive(Clone, Default)]
struct GlowCache(Vec<(GlowKey, TextureHandle)>);

fn glow_texture(ctx: &Context, shape: GlowShape, colour: Color32, strength: f32) -> TextureHandle {
    let key = (shape, colour.to_array(), strength.to_bits());
    let id = Id::unique("lum-glow-textures");
    let found = ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<GlowCache>(id);
        cache.0.iter().find(|(k, _)| *k == key).map(|(_, t)| t.clone())
    });
    if let Some(found) = found {
        return found;
    }
    let image = match shape {
        GlowShape::Panel { w, h, radius } => {
            panel_glow_image(w as f32, h as f32, radius as f32, colour, strength)
        }
        GlowShape::Halo => halo_image(colour, strength),
    };
    let texture = ctx.load_texture("lum-glow", image, TextureOptions::LINEAR);
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<GlowCache>(id);
        // old sizes from a resize go; a few stay for panels that come and go
        if cache.0.len() >= 6 {
            drop(cache.0.remove(0));
        }
        cache.0.push((key, texture.clone()));
    });
    texture
}

/// How far a point is outside a rounded rectangle of size `w` x `h` with its corner at the origin (negative
/// inside).
fn rounded_distance(x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let r = radius.min(w / 2.0).min(h / 2.0);
    let qx = (x - w / 2.0).abs() - (w / 2.0 - r);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - r);
    let outside = vec2(qx.max(0.0), qy.max(0.0)).length();
    outside + qx.max(qy).min(0.0) - r
}

/// The glow as `_render_panel` paints it: 26 rings 6 px apart, each fainter, here as one smooth falloff.
pub(crate) fn glow_strength(distance: f32, strength: f32) -> f32 {
    if distance <= 0.5 {
        return 0.0;
    }
    let ring = ((distance + 2.0) / 6.0).max(1.0);
    if ring > 26.5 {
        return 0.0;
    }
    strength * 0.16 * (1.0 - ring / 27.0).powi(2)
}

fn panel_glow_image(w: f32, h: f32, radius: f32, colour: Color32, strength: f32) -> ColorImage {
    let full = vec2(w + 2.0 * GLOW_REACH, h + 2.0 * GLOW_REACH);
    let (tw, th) = ((full.x / GLOW_STEP).ceil() as usize, (full.y / GLOW_STEP).ceil() as usize);
    let [r, g, b, _] = colour.to_srgba_unmultiplied();
    let mut pixels = Vec::with_capacity(tw * th);
    for ty in 0..th {
        for tx in 0..tw {
            let x = (tx as f32 + 0.5) * full.x / tw as f32 - GLOW_REACH;
            let y = (ty as f32 + 0.5) * full.y / th as f32 - GLOW_REACH;
            let a = glow_strength(rounded_distance(x, y, w, h, radius), strength);
            pixels.push(Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8));
        }
    }
    ColorImage::new([tw, th], pixels)
}

/// The top halo: a radial gradient squashed to 40 % of its height, strongest at the top edge.
fn halo_image(colour: Color32, strength: f32) -> ColorImage {
    let (tw, th) = ((900.0 / GLOW_STEP) as usize, (180.0 / GLOW_STEP) as usize);
    let [r, g, b, _] = colour.to_srgba_unmultiplied();
    let mut pixels = Vec::with_capacity(tw * th);
    for ty in 0..th {
        for tx in 0..tw {
            let x = ((tx as f32 + 0.5) / tw as f32 - 0.5) * 2.0;
            let y = (ty as f32 + 0.5) / th as f32;
            let d = (x * x + y * y).sqrt();
            let a = if d < 0.5 {
                strength + (strength * 0.45 - strength) * d / 0.5
            } else if d < 1.0 {
                strength * 0.45 * (1.0 - (d - 0.5) / 0.5)
            } else {
                0.0
            };
            pixels.push(Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0).round() as u8));
        }
    }
    ColorImage::new([tw, th], pixels)
}

/// The overlay's dot grid over `rect`: one repeating texture instead of thousands of little circles.
pub fn dot_grid(painter: &Painter, rect: Rect, tokens: &Tokens) {
    dot_grid_within(painter, rect, None, tokens, None);
}

/// Darker towards the corners, stretched from a small texture.
pub fn vignette(painter: &Painter, rect: Rect, within: Option<(Rect, f32)>) {
    const SIDE: usize = 96;
    let id = Id::unique("lum-vignette");
    let texture = painter.ctx().data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
        let at = |i: usize| (i as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
        let pixels = (0..SIDE * SIDE)
            .map(|i| {
                let far = (at(i % SIDE).powi(2) + at(i / SIDE).powi(2)).sqrt();
                let t = ((far - 0.55) / 0.85).clamp(0.0, 1.0);
                Color32::from_black_alpha((t * t * (3.0 - 2.0 * t) * 150.0) as u8)
            })
            .collect();
        let image = egui::ColorImage::new([SIDE, SIDE], pixels);
        let made = painter.ctx().load_texture("lum-vignette", image, TextureOptions::LINEAR);
        painter.ctx().data_mut(|d| d.insert_temp(id, made.clone()));
        made
    });
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
    match within {
        Some((clip, round)) => image_rounded(painter, texture.id(), rect, uv, Color32::WHITE, clip, round),
        None => {
            painter.image(texture.id(), rect, uv, Color32::WHITE);
        }
    }
}

/// [`dot_grid`], cut to a rounded rect when `within` gives one. `kind` is a pattern in place of the theme's.
pub fn dot_grid_within(
    painter: &Painter,
    rect: Rect,
    within: Option<(Rect, f32)>,
    tokens: &Tokens,
    kind: Option<Dots>,
) {
    let style = &tokens.p.style;
    let kind = kind.unwrap_or(style.dots);
    let strength = style.dot_opacity * if tokens.p.is_light() { 0.12 } else { 0.085 };
    if kind == Dots::None || strength <= 0.0 {
        return;
    }
    let dot = with_alpha(tokens.p.text_primary, strength.min(1.0));
    // whole pixels, or the lines of the pattern are soft in some places and sharp in others
    let step = style.dot_step.round();
    let look = (dot, kind, step);
    let id = Id::unique("lum-dot-tile");
    let cached = painter.ctx().data(|d| d.get_temp::<((Color32, Dots, f32), TextureHandle)>(id));
    let texture = match cached {
        Some((of, texture)) if of == look => texture,
        _ => {
            let texture = painter.ctx().load_texture(
                "lum-dots",
                dot_tile(dot, kind, step),
                TextureOptions { wrap_mode: TextureWrapMode::Repeat, ..TextureOptions::LINEAR },
            );
            painter.ctx().data_mut(|d| d.insert_temp(id, (look, texture.clone())));
            texture
        }
    };
    let uv = Rect::from_min_max((rect.min.to_vec2() / step).to_pos2(), (rect.max.to_vec2() / step).to_pos2());
    match within {
        Some((clip, round)) => image_rounded(painter, texture.id(), rect, uv, Color32::WHITE, clip, round),
        None => {
            painter.image(texture.id(), rect, uv, Color32::WHITE);
        }
    }
}

/// An image over `rect` (with `uv`), only the part inside `clip` and with its corners rounded by `round`. The
/// texture coordinates are cut down with it, so the picture stays where it was.
pub fn image_rounded(
    painter: &Painter,
    texture: egui::TextureId,
    rect: Rect,
    uv: Rect,
    tint: Color32,
    clip: Rect,
    round: f32,
) {
    let shown = rect.intersect(clip);
    if !shown.is_positive() || !rect.is_positive() {
        return;
    }
    let at = |p: egui::Pos2| {
        let t = (p - rect.min) / rect.size();
        uv.min + t * uv.size()
    };
    let cut = Rect::from_min_max(at(shown.min), at(shown.max));
    painter.add(egui::epaint::RectShape::filled(shown, round, tint).with_texture(texture, cut));
}

/// One cell of the grid at four texels a point: a dot of radius 1.1 in the middle, a small cross, or two edges that
/// make lines.
fn dot_tile(colour: Color32, dots: Dots, step: f32) -> ColorImage {
    const SCALE: f32 = 4.0;
    let size = (step * SCALE) as usize;
    let [r, g, b, a] = colour.to_srgba_unmultiplied();
    let centre = step / 2.0;
    let pixels = (0..size * size)
        .map(|i| {
            let (x, y) = ((i % size) as f32 + 0.5, (i / size) as f32 + 0.5);
            let from = vec2(x / SCALE - centre, y / SCALE - centre).abs();
            let cover = match dots {
                Dots::Lines => {
                    if from.min_elem() < 0.5 {
                        0.6
                    } else {
                        0.0
                    }
                }
                Dots::Cross => {
                    if from.min_elem() < 0.5 && from.max_elem() < 3.0 {
                        1.0
                    } else {
                        0.0
                    }
                }
                _ => (1.1 - from.length() + 0.5).clamp(0.0, 1.0),
            };
            Color32::from_rgba_unmultiplied(r, g, b, (f32::from(a) * cover).round() as u8)
        })
        .collect();
    ColorImage::new([size, size], pixels)
}

/// Draws the text already on `layer` again at the size the layer's `zoom` will show it. egui makes the letters at
/// the size they are laid out in and stretches those pictures with the layer, so text on a zoomed canvas was
/// blurred or jagged at every zoom but 100 %. Call it once everything is on the layer.
pub fn sharpen_text(ctx: &egui::Context, layer: egui::LayerId, zoom: f32) {
    if (zoom - 1.0).abs() < 0.001 || zoom <= 0.0 {
        return;
    }
    fn texts(shape: &mut egui::Shape, each: &mut dyn FnMut(&mut egui::epaint::TextShape)) {
        match shape {
            egui::Shape::Text(text) => each(text),
            egui::Shape::Vec(list) => list.iter_mut().for_each(|s| texts(s, each)),
            _ => {}
        }
    }
    // the shapes come out of the context while the text is laid out, which needs it too
    let taken = ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let mut out = Vec::new();
        for n in 0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(n), |s| {
                if matches!(s.shape, egui::Shape::Text(_) | egui::Shape::Vec(_)) {
                    out.push((n, std::mem::replace(&mut s.shape, egui::Shape::Noop)));
                }
            });
        }
        out
    });
    let mut done = Vec::with_capacity(taken.len());
    for (n, mut shape) in taken {
        texts(&mut shape, &mut |text| {
            let mut job = (*text.galley.job).clone();
            for section in &mut job.sections {
                section.format.font_id.size *= zoom;
                section.format.extra_letter_spacing *= zoom;
                section.format.line_height = section.format.line_height.map(|h| h * zoom);
                section.leading_space *= zoom;
            }
            job.first_row_min_height *= zoom;
            // a hair of room, so a line that just fitted still does
            job.wrap.max_width = job.wrap.max_width * zoom + 1.0;
            let galley = ctx.fonts_mut(|f| f.layout_job(job));
            let same = galley.rows.len() == text.galley.rows.len()
                && galley
                    .rows
                    .iter()
                    .zip(&text.galley.rows)
                    .all(|(new, old)| new.visuals.mesh.vertices.len() == old.visuals.mesh.vertices.len());
            if !same {
                // its lines would break elsewhere, or part of it is selected (the highlight is drawn into the
                // old one): soft letters are better than text that jumps
                return;
            }
            let at = text.pos;
            text.galley = galley;
            text.transform(egui::emath::TSTransform::from_scaling(1.0 / zoom));
            text.underline.width *= zoom;
            text.pos = at;
        });
        done.push((n, shape));
    }
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        for (n, shape) in done {
            list.mutate_shape(egui::layers::ShapeIdx(n), |s| s.shape = shape);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_corners_on_the_panels_corners_are_rounded() {
        let panel = Rect::from_min_size(pos2(10.0, 10.0), vec2(800.0, 600.0));
        let top_bar = Rect::from_min_size(panel.min, vec2(800.0, 48.0));
        assert_eq!(Corners::inside(top_bar, panel, 9.0), Corners([9.0, 9.0, 0.0, 0.0]));
        let sidebar = Rect::from_min_max(pos2(10.0, 58.0), pos2(220.0, 610.0));
        assert_eq!(Corners::inside(sidebar, panel, 9.0), Corners([0.0, 0.0, 0.0, 9.0]));
        // one round corner adds its arc; the square ones stay single points
        assert_eq!(rounded_outline(sidebar, Corners([0.0, 0.0, 0.0, 9.0])).len(), 3 + 8);
    }

    fn hex(rgb: u32) -> Color32 {
        Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
    }

    fn triangles_area(mesh: &Mesh) -> f32 {
        mesh.indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize].pos);
                ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
            })
            .sum()
    }

    /// The colour of the mesh at a point: the first triangle that holds it, interpolated.
    fn colour_at(mesh: &Mesh, p: Pos2) -> Option<Color32> {
        for t in mesh.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
            let d = (b.pos - a.pos).x * (c.pos - a.pos).y - (b.pos - a.pos).y * (c.pos - a.pos).x;
            if d.abs() < 1e-6 {
                continue;
            }
            let u = ((p - a.pos).x * (c.pos - a.pos).y - (p - a.pos).y * (c.pos - a.pos).x) / d;
            let v = ((b.pos - a.pos).x * (p - a.pos).y - (b.pos - a.pos).y * (p - a.pos).x) / d;
            if u >= -1e-4 && v >= -1e-4 && u + v <= 1.0 + 1e-4 {
                let w = 1.0 - u - v;
                let mix = |f: fn(&Color32) -> u8| {
                    (w * f32::from(f(&a.color)) + u * f32::from(f(&b.color)) + v * f32::from(f(&c.color)))
                        .round() as u8
                };
                return Some(Color32::from_rgba_premultiplied(
                    mix(Color32::r),
                    mix(Color32::g),
                    mix(Color32::b),
                    mix(Color32::a),
                ));
            }
        }
        None
    }

    fn close(a: Color32, b: Color32) -> bool {
        a.to_array().iter().zip(b.to_array()).all(|(x, y)| x.abs_diff(y) <= 3)
    }

    #[test]
    fn a_linear_gradient_runs_the_way_its_angle_says() {
        let g = Gradient::new(GradientKind::Linear, 90.0, vec![(0.0, hex(0x000000)), (1.0, hex(0xFFFFFF))])
            .unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(200.0, 100.0));
        let mesh = gradient_mesh(rect, 0.0, &g, 1.0, 0.0);
        // left to right at 90 degrees, the full rect covered
        assert!((triangles_area(&mesh) - 200.0 * 100.0).abs() < 1.0);
        assert!(close(colour_at(&mesh, pos2(1.0, 50.0)).unwrap(), hex(0x010101)));
        assert!(close(colour_at(&mesh, pos2(100.0, 20.0)).unwrap(), hex(0x808080)));
        assert!(close(colour_at(&mesh, pos2(199.0, 80.0)).unwrap(), hex(0xFEFEFE)));
    }

    #[test]
    fn stops_in_between_are_exact() {
        let g = Gradient::new(
            GradientKind::Linear,
            180.0,
            vec![(0.0, hex(0xFF0000)), (0.25, hex(0x00FF00)), (1.0, hex(0x0000FF))],
        )
        .unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        let mesh = gradient_mesh(rect, 12.0, &g, 1.0, 0.0);
        assert!(
            close(colour_at(&mesh, pos2(50.0, 25.0)).unwrap(), hex(0x00FF00)),
            "the middle stop, top to bottom"
        );
        let corner_cut = 4.0 * 12.0 * 12.0 * (1.0 - std::f32::consts::FRAC_PI_4);
        assert!(
            (triangles_area(&mesh) - (10_000.0 - corner_cut)).abs() < 8.0,
            "rounded corners are left out"
        );
        assert!(colour_at(&mesh, pos2(0.5, 0.5)).is_none());
    }

    #[test]
    fn radial_and_sweep_cover_the_shape_and_shade_like_qt() {
        let g = Gradient::new(GradientKind::Radial, 0.0, vec![(0.0, hex(0xFFFFFF)), (1.0, hex(0x000000))])
            .unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        let mesh = gradient_mesh(rect, 10.0, &g, 1.0, 0.0);
        assert!(close(colour_at(&mesh, pos2(50.0, 50.0)).unwrap(), hex(0xFFFFFF)));
        // the radius is 0.75 of the longer side, so the edge middle is a third of the way to black
        let edge = colour_at(&mesh, pos2(99.0, 50.0)).unwrap();
        assert!(close(edge, g.at(49.0 / 75.0)), "{edge:?}");

        let sweep = Gradient::new(GradientKind::Sweep, 0.0, vec![(0.0, hex(0xFF0000)), (1.0, hex(0x0000FF))])
            .unwrap();
        let mesh = gradient_mesh(rect, 10.0, &sweep, 1.0, 0.0);
        let corner_cut = 4.0 * 100.0 * (1.0 - std::f32::consts::FRAC_PI_4);
        assert!((triangles_area(&mesh) - (10_000.0 - corner_cut)).abs() < 8.0);
        // angle 0 starts straight up and runs anticlockwise: a quarter turn later is the left side
        let left = colour_at(&mesh, pos2(5.0, 50.0)).unwrap();
        assert!(close(left, sweep.at(0.25)), "{left:?}");
    }

    #[test]
    fn the_glow_fades_out_like_the_rings() {
        assert_eq!(glow_strength(-3.0, 0.26), 0.0);
        let near = glow_strength(4.0, 0.26);
        let far = glow_strength(100.0, 0.26);
        assert!(near > far && far > 0.0);
        assert!((near - 0.26 * 0.16 * (1.0f32 - 1.0 / 27.0).powi(2)).abs() < 1e-4);
        assert_eq!(glow_strength(170.0, 0.26), 0.0);
        assert!(rounded_distance(50.0, 50.0, 100.0, 100.0, 10.0) < 0.0);
        assert!((rounded_distance(110.0, 50.0, 100.0, 100.0, 10.0) - 10.0).abs() < 1e-4);
    }

    #[test]
    fn text_on_a_zoomed_layer_is_laid_out_at_the_size_it_is_seen() {
        let ctx = Context::default();
        crate::setup(&ctx, Tokens::dark());
        let layer = egui::LayerId::new(egui::Order::Middle, Id::unique("zoomed"));
        let mut seen = Vec::new();
        for zoom in [1.0, 0.82, 1.43] {
            let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
                let painter = ui.ctx().layer_painter(layer);
                let font = Tokens::dark().font(13.0, crate::fonts::Weight::Regular, false);
                let galley = painter.layout("Drag from a port".into(), font, Color32::WHITE, 60.0);
                painter.galley(pos2(20.0, 30.0), galley, Color32::WHITE);
                sharpen_text(ui.ctx(), layer, zoom);
                let shape =
                    ui.ctx().graphics(|g| g.get(layer).unwrap().all_entries().last().unwrap().clone());
                let Shape::Text(text) = shape.shape else { panic!("still text") };
                seen.push((text.galley.job.sections[0].format.font_id.size, text.pos, text.galley.size()));
            });
        }
        assert_eq!(seen[0].0, 13.0);
        assert!((seen[1].0 - 13.0 * 0.82).abs() < 0.01 && (seen[2].0 - 13.0 * 1.43).abs() < 0.01);
        for (_, pos, size) in &seen {
            assert_eq!(*pos, pos2(20.0, 30.0), "it stays put");
            assert!((*size - seen[0].2).length() < 3.0, "and takes the same room: {size} and {}", seen[0].2);
        }
    }

    #[test]
    fn a_soft_edge_is_centred_on_the_rectangle() {
        let g = Gradient::new(GradientKind::Linear, 90.0, vec![(0.0, Color32::RED), (1.0, Color32::BLUE)]);
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 40.0));
        let mesh = gradient_mesh(rect, 8.0, &g.unwrap(), 1.0, 1.0);
        let most = mesh.vertices.iter().map(|v| v.pos.x).fold(f32::MIN, f32::max);
        assert!((most - 110.5).abs() < 0.05, "half a pixel out, not a whole one: {most}");
    }

    #[test]
    fn a_hard_stop_is_a_hard_edge() {
        let (a, b) = (hex(0xFF0000), hex(0x0000FF));
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 40.0));
        for kind in [GradientKind::Linear, GradientKind::Radial, GradientKind::Sweep] {
            let g = Gradient::new(kind, 90.0, vec![(0.0, a), (0.5, a), (0.5, b), (1.0, b)]).unwrap();
            let mesh = gradient_mesh(rect, 0.0, &g, 1.0, 0.0);
            // the soft edge around it fades to nothing
            let solid = |i: u32| mesh.vertices[i as usize].color.a() == 255;
            let mixed =
                mesh.vertices.iter().filter(|v| v.color.a() == 255 && v.color != a && v.color != b).count();
            assert_eq!(mixed, 0, "{kind:?}: every corner is one of the two");
            // no triangle has both, so nothing in between is drawn
            for t in mesh.indices.chunks(3).filter(|t| t.iter().all(|i| solid(*i))) {
                let first = mesh.vertices[t[0] as usize].color;
                assert!(t.iter().all(|i| mesh.vertices[*i as usize].color == first), "{kind:?}");
            }
        }
    }

    #[test]
    fn many_gradient_cards_are_cut_once_also_while_they_scroll() {
        let ctx = Context::default();
        let g = Gradient::new(GradientKind::Radial, 0.0, vec![(0.0, hex(0xFF0000)), (1.0, hex(0x0000FF))])
            .unwrap();
        let made = || MESHES_MADE.with(std::cell::Cell::get);
        let before = made();
        for scroll in 0..3 {
            for card in 0..200 {
                let at = pos2(10.0, card as f32 * 50.0 - scroll as f32 * 7.0);
                let rect = Rect::from_min_size(at, vec2(300.0, 40.0));
                let mesh = cached_mesh(&ctx, rect, 8.0.into(), &g, 1.0, 1.0);
                assert!((mesh.calc_bounds().center() - rect.center()).length() < 0.01);
            }
        }
        assert_eq!(made() - before, 1);
    }
}
