//! Drawing the boxes: a box of items, a page, a picture. Their headers, rows, resize edges and drags.

use egui::{
    Align, Color32, CursorIcon, Image, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    pos2, vec2,
};
use lum_core::dashboard::{
    DashboardStore, GRID, HEADER_H, ItemView, PAGE_MIN, ROW_H, TabView, badge_for, snap_to,
};
use lum_platform::hotkeys::{self, Os};
use lum_platform::runner::Kind;
use lum_theme::Role;
use serde_json::json;

use super::look::{Header, Look, View, index_at, places};
use super::{Act, BoxDrag, Cx, DashboardUi, Drawn, Origin, RowDrag, SubPage, base_id};
use crate::anim::{self, Ease, Kind as Anim};
use crate::fonts::Weight;
use crate::overlay::PageFrame;
use crate::overlay::nav::Side;
use crate::paint;
use crate::text::caps;
use crate::theme::{Tokens, Tone, alpha, mix};
use crate::widgets::{IconButton, tip};
use crate::window::Screen;

const RUNNING: Color32 = Color32::from_rgb(0x3F, 0xBF, 0x74);
/// Rows sit this far inside a box, away from its rounded corners.
const PAD: f32 = 4.0;
const GRIP: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    Right,
    Bottom,
    Corner,
}

#[derive(Debug, Clone)]
pub(super) struct Resize {
    id: String,
    w0: i64,
    h0: i64,
    total: Vec2,
}

fn target_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Url => "url",
        Kind::Folder => "folder",
        Kind::Python => "python",
        Kind::Program => "program",
        Kind::File => "file",
        Kind::Command => "command",
        Kind::None => "none",
    }
}

pub(super) fn row_id(item: &str) -> egui::Id {
    base_id().with(("row", item))
}

/// The smallest a widget can be made.
const WIDGET_MIN: (i64, i64) = (120, 56);

impl DashboardUi {
    pub(super) fn draw_box(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &mut Cx<'_>,
        sub: &mut SubPage<'_>,
        id: &str,
    ) {
        let Some(tab) = store.tab(id) else { return };
        let opacity = ui.opacity();
        ui.set_opacity(opacity * self.fade_in(ui.ctx(), id, cx.slot.screen));
        match tab.kind() {
            "page" | "widget" => self.page_box(ui, store, cx, sub, tab),
            "picture" => self.picture_box(ui, store, cx, tab),
            _ => self.tab_box(ui, store, cx, tab),
        }
        ui.set_opacity(opacity);
    }

    /// How far a box that is new here has faded in: one that was just made, or was sent to another screen. The ones
    /// that are there when the overlay opens, and those a drag carries over, do not fade.
    fn fade_in(&mut self, ctx: &egui::Context, id: &str, screen: &str) -> f32 {
        let motion = anim::Motion::of(ctx);
        let now = ctx.input(|i| i.time);
        let before = self.known.insert(id.to_owned(), screen.to_owned());
        let came = self.frames > 1 && before.as_deref() != Some(screen) && !self.drag_pos.contains_key(id);
        if came && motion.on(Anim::Boxes) {
            self.appeared.insert(id.to_owned(), now);
        }
        let Some(since) = self.appeared.get(id) else { return 1.0 };
        let t = ((now - since) as f32 / motion.secs(220.0)).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.appeared.remove(id);
            return 1.0;
        }
        ctx.request_repaint();
        1.0 - (1.0 - t).powi(3)
    }

    /// Where a box is now on this screen: its saved place, or where a drag has it, plus the glide of a tidy up.
    fn box_origin(&self, ui: &Ui, cx: &Cx<'_>, tab: &TabView<'_>, w: i64) -> Pos2 {
        let (x, y) = self.drag_pos.get(tab.id()).copied().unwrap_or((tab.x(), tab.y()));
        let (x, y) = Self::clamp(cx.slot.canvas, x, y, w);
        let glide = self.glide_offset(ui.ctx(), tab.id());
        cx.slot.canvas.min + vec2(x as f32, y as f32) + glide
    }

    /// A box that moved (a tidy up) arrives from where it was.
    fn glide_offset(&self, ctx: &egui::Context, id: &str) -> Vec2 {
        let Some((from, started)) = self.glides.get(id) else { return Vec2::ZERO };
        let motion = anim::Motion::of(ctx);
        if !motion.on(Anim::Boxes) {
            return Vec2::ZERO;
        }
        let t = ((ctx.input(|i| i.time) - started) as f32 / motion.secs(260.0)).clamp(0.0, 1.0);
        if t < 1.0 {
            ctx.request_repaint();
        }
        let eased = 1.0 - (1.0 - t).powi(3);
        *from * (1.0 - eased)
    }

    /// The width a box has now (a resize in progress shows at once).
    fn width_of(&self, tab: &TabView<'_>, cx: &Cx<'_>) -> i64 {
        match &self.resize {
            Some(r) if r.id == tab.id() => self.resized(tab, r, cx).0,
            _ => tab.w(),
        }
    }

    fn resized(&self, tab: &TabView<'_>, r: &Resize, cx: &Cx<'_>) -> (i64, i64) {
        let canvas = cx.slot.canvas;
        // from where it is drawn: a place saved on a larger screen can be past the edge of this one
        let (x, y) = Self::clamp(canvas, tab.x(), tab.y(), r.w0);
        let grid = cx.env.snap;
        let (w, h) = (
            snap_to(r.w0 as f64 + f64::from(r.total.x), grid),
            snap_to(r.h0 as f64 + f64::from(r.total.y), grid),
        );
        let room_w = canvas.width() as i64 - x;
        let w = match tab.kind() {
            "page" => w.min(room_w).max(PAGE_MIN.0),
            "widget" => w.min(room_w).max(WIDGET_MIN.0),
            "picture" => w.min(room_w).max(80),
            _ => w.min(room_w).clamp(184, 720),
        };
        let bar =
            if tab.kind() == "page" || (tab.kind() == "picture" && tab.title_bar()) { HEADER_H } else { 0 };
        let room_h = canvas.height() as i64 - y - bar;
        let h = match tab.kind() {
            "page" => h.min(room_h).max(PAGE_MIN.1),
            "widget" => h.min(room_h).max(WIDGET_MIN.1),
            "picture" => h.min(room_h).max(60),
            _ => tab.h(),
        };
        (w, h)
    }

    fn height_of(&self, tab: &TabView<'_>, cx: &Cx<'_>) -> i64 {
        match &self.resize {
            Some(r) if r.id == tab.id() => self.resized(tab, r, cx).1,
            _ => tab.h(),
        }
    }

    /// How far down a box may reach: above the toolbar if it would run into it, else the screen's edge.
    fn bottom_limit(&self, cx: &Cx<'_>, x: f32, w: f32, y: f32) -> f32 {
        let mut bottom = cx.slot.canvas.height() - GRID as f32;
        if cx.host
            && self.dock_side == Some(Side::Bottom)
            && let Some(d) = self.dock
            && x < d.right()
            && x + w > d.left()
            && y < d.top()
        {
            bottom = d.top() - 12.0;
        }
        bottom
    }

    // ── a box of items ────────────────────────────────────────────────────

    fn tab_box(&mut self, ui: &mut Ui, store: &DashboardStore, cx: &mut Cx<'_>, tab: TabView<'_>) {
        let tokens = cx.tokens.clone();
        let id = tab.id().to_owned();
        let w = self.width_of(&tab, cx) as f32;
        let origin = self.box_origin(ui, cx, &tab, w as i64);
        let rel = origin - cx.slot.canvas.min;
        let hits = !cx.q.is_empty() && tab.items().any(|i| i.runnable() && i.search_text().contains(&cx.q));
        let folded = tab.collapsed() && !hits;
        let look = Look::of(&tab, &cx.env.look, &tokens);
        let body: f32 = if tab.item_count() == 0 {
            ROW_H as f32 + 26.0
        } else {
            places(tab.items(), &look.base, w - 2.0 * PAD).1 + 2.0 * PAD + 1.0
        };
        let closed = look.head_h() + 2.0;
        let room = (self.bottom_limit(cx, rel.x, w, rel.y) - rel.y).max((HEADER_H + ROW_H + 12) as f32);
        let open = (closed + body).min(room);
        let fold = anim::value(
            ui.ctx(),
            base_id().with(("fold", &id)),
            if folded { 0.0 } else { 1.0 },
            Anim::Boxes,
            200.0,
            Ease::Out,
        );
        let h = closed + (open - closed) * fold;
        let rect = Rect::from_min_size(origin, vec2(w, h));
        self.record(ui, cx, &id, rect, true, tab.collapsed());
        self.box_frame(ui, &tokens, rect, &id, &look);
        let header = Rect::from_min_size(rect.min, vec2(w, look.head_h()));
        let count = look.base.counts.then(|| format!("{:02}", tab.runnable_count()));
        let head = self.header(ui, cx, &tab, header, tab.title(), count.as_deref(), true, folded, &[]);
        head.resp.context_menu(|ui| self.tab_menu(ui, store, cx, &tab));
        if fold > 0.02 {
            let body_rect =
                Rect::from_min_max(pos2(rect.min.x, header.max.y + 1.0), rect.max - vec2(1.0, 1.0));
            self.rows(ui, store, cx, &tab, body_rect);
        }
        self.grips(ui, cx, &tab, rect, &[Edge::Right]);
        self.file_hover(ui, cx, rect);
    }

    fn box_frame(&self, ui: &Ui, tokens: &Tokens, rect: Rect, id: &str, look: &Look) {
        let selected = self.is_selected(id);
        let active = self.drag.as_ref().is_some_and(|d| d.boxes.iter().any(|b| b.id == id));
        let radius = tokens.r() + 2.0;
        let solid = look.base.solid;
        if solid > 0.0 {
            paint::fill(ui.painter(), rect, radius, tokens, Role::BgCard, solid);
        }
        // only the top one of two that overlap: the last one drawn there on the frame before
        let under = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
        let hovered = tokens.hover
            && under
                .is_some_and(|p| self.drawn.iter().rfind(|d| d.rect.contains(p)).is_some_and(|d| d.id == id));
        let border = if selected {
            tokens.p.primary
        } else if active {
            mix(tokens.p.border, look.accent, 0.6)
        } else if hovered && look.accent == tokens.p.primary {
            tokens.hover_border(0.5)
        } else if hovered {
            mix(tokens.p.border, look.accent, 0.5)
        } else {
            // a clear box has no edge either
            tokens.p.border.gamma_multiply((solid * 2.0).min(1.0))
        };
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    }

    /// The header strip: accent bar, title in mono caps, a count, the fold chevron. Dragging it moves the box,
    /// a click folds it; Ctrl or Shift and a click select it.
    #[allow(clippy::too_many_arguments)]
    fn header(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        tab: &TabView<'_>,
        rect: Rect,
        title: &str,
        count: Option<&str>,
        chevron: bool,
        folded: bool,
        buttons: &[(&str, &str)],
    ) -> HeaderOut {
        let tokens = cx.tokens.clone();
        let id = tab.id();
        let resp = ui.interact(rect, base_id().with(("head", id)), Sense::click_and_drag());
        let radius = tokens.r() + 2.0;
        let look = Look::of(tab, &cx.env.look, &tokens);
        let style = look.base.header;
        if style == Header::None {
            if resp.hovered() || resp.dragged() {
                let grip = Rect::from_center_size(rect.center(), vec2(28.0, 3.0));
                ui.painter().rect_filled(grip, 1.5, tokens.p.text_muted);
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
            crate::widgets::focus::inner_ring(ui, &resp, rect.shrink(2.0), tokens.rs(), &tokens);
            self.header_input(ui, cx, tab, &resp, rect);
            return HeaderOut { resp, clicked: vec![false; buttons.len()] };
        }
        let filled = style == Header::Filled;
        let behind = match style {
            Header::Filled => look.accent,
            Header::Bar if !folded => alpha(tokens.p.bg_header, 0.6 * look.base.solid),
            _ => Color32::TRANSPARENT,
        };
        let below = if filled && folded { radius as u8 } else { 0 };
        let corners = egui::CornerRadius { nw: radius as u8, ne: radius as u8, sw: below, se: below };
        ui.painter().add(egui::epaint::RectShape::filled(rect.shrink(1.0), corners, behind));
        let ink = if filled { crate::theme::readable_on(look.accent) } else { tokens.p.text_primary };
        let quiet = if filled { alpha(ink, 0.75) } else { tokens.p.text_muted };
        let painter = ui.painter();
        if style == Header::Bar && !folded {
            painter.hline(rect.x_range().shrink(1.0), rect.max.y + 0.5, tokens.p.line());
        }
        let mut left = rect.min.x + 24.0;
        if let Some(icon) = look.icon {
            let at = Rect::from_center_size(pos2(rect.min.x + 17.0, rect.center().y), vec2(15.0, 15.0));
            icon.paint_line(painter, at, if filled { ink } else { look.accent });
            left += 8.0;
        } else if filled {
            left = rect.min.x + 12.0;
        } else {
            painter.rect_filled(
                Rect::from_center_size(pos2(rect.min.x + 12.5, rect.center().y), vec2(3.0, 12.0)),
                1.5,
                look.accent,
            );
        }
        // the right end: chevron, buttons, count
        let mut right = rect.max.x - 9.0;
        if chevron {
            let glyph = if folded { "▸" } else { "▾" };
            let galley =
                painter.layout_no_wrap(glyph.into(), tokens.font(10.0, Weight::Regular, false), quiet);
            right -= galley.size().x;
            painter.galley(pos2(right, rect.center().y - galley.size().y / 2.0), galley, quiet);
            right -= 9.0;
        }
        let mut clicked = vec![false; buttons.len()];
        for (n, (glyph, hint)) in buttons.iter().enumerate().rev() {
            let button = Rect::from_center_size(pos2(right - 11.0, rect.center().y), vec2(22.0, 22.0));
            clicked[n] = ui
                .put(button, IconButton::new(*glyph).size(22.0).font_px(11.0).ghost().tooltip(*hint))
                .clicked();
            right -= 28.0;
        }
        if let Some(count) = count {
            let galley =
                ui.painter().layout_no_wrap(count.into(), tokens.font(10.0, Weight::Medium, true), quiet);
            right -= galley.size().x;
            ui.painter().galley(pos2(right, rect.center().y - galley.size().y / 2.0), galley, quiet);
            right -= 9.0;
        }
        let max = (right - left).max(10.0);
        let mut job = caps(title).px(11.0).spacing(0.14).colour(ink).job(&tokens);
        job.wrap.max_width = max;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(pos2(left, rect.center().y - galley.size().y / 2.0), galley, ink);
        crate::widgets::focus::inner_ring(ui, &resp, rect.shrink(2.0), tokens.rs(), &tokens);
        self.header_input(ui, cx, tab, &resp, rect);
        HeaderOut { resp, clicked }
    }

    fn header_input(
        &mut self,
        ui: &mut Ui,
        cx: &Cx<'_>,
        tab: &TabView<'_>,
        resp: &egui::Response,
        rect: Rect,
    ) {
        let id = tab.id().to_owned();
        let mods = ui.input(|i| i.modifiers);
        let picture_bar_free = tab.kind() == "picture" && !tab.title_bar();
        let dragging = self.drag.as_ref().is_some_and(|d| d.lead == id);
        if resp.hovered() || dragging {
            let icon = if dragging {
                CursorIcon::Grabbing
            } else if cx.locked {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Grab
            };
            ui.ctx().set_cursor_icon(icon);
        }
        if resp.clicked() {
            self.top = Some(id.clone());
            if mods.ctrl || mods.shift {
                self.toggle_selected(&id);
            } else {
                if !self.is_selected(&id) {
                    self.selected.clear();
                }
                if !picture_bar_free {
                    self.acts.push(Act::Fold(vec![id.clone()], !tab.collapsed()));
                }
            }
        }
        if resp.drag_started() && !cx.locked && !mods.ctrl && !mods.shift {
            self.top = Some(id.clone());
            if !self.is_selected(&id) {
                self.selected.clear();
            }
            self.out.hint_used = true;
            self.start_drag(ui, cx, tab, rect);
        }
    }

    fn start_drag(&mut self, ui: &Ui, cx: &Cx<'_>, tab: &TabView<'_>, rect: Rect) {
        let Some(press) = ui.input(|i| i.pointer.press_origin()) else { return };
        // from where the box is drawn: a saved place outside the canvas is drawn clamped, and starting from the
        // saved value left the box still until the mouse had covered the difference
        let w = rect.width() as i64;
        let (x, y) = Self::clamp(cx.slot.canvas, tab.x(), tab.y(), w);
        let mut boxes = vec![Origin { id: tab.id().to_owned(), x, y, w }];
        for other in self
            .drawn
            .iter()
            .filter(|d| d.screen == cx.slot.screen && d.id != tab.id() && self.selected.contains(&d.id))
        {
            let rel = other.rect.min - cx.slot.canvas.min;
            boxes.push(Origin {
                id: other.id.clone(),
                x: rel.x as i64,
                y: rel.y as i64,
                w: other.rect.width() as i64,
            });
        }
        self.drag = Some(BoxDrag {
            lead: tab.id().to_owned(),
            boxes,
            start: press + cx.slot.to_desktop,
            grab: press - rect.min,
            screen: cx.slot.screen.to_owned(),
            moved: false,
        });
    }

    /// Moves what is being dragged with the mouse, on the snap grid, onto whichever screen the mouse is over,
    /// and lets go when the button is up. What it saves is exactly what the last frame drew.
    pub(super) fn drag_boxes(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let Some(drag) = self.drag.clone() else { return };
        if drag.screen != cx.slot.screen {
            return;
        }
        let Some(pointer) = self.pointer else { return };
        let released = !ui.input(|i| i.pointer.any_down());
        self.guide_lines.clear();
        let target = self.screen_at(cx.slot, pointer).filter(|s| s.name != drag.screen).cloned();
        let moved = (pointer - drag.start).length() >= 4.0 || target.is_some();
        if let Some(d) = &mut self.drag {
            d.moved |= moved;
        }
        self.drag_on = target.as_ref().map(|s| s.name.clone());
        match &target {
            Some(screen) => self.carry_to(screen, &drag, pointer, cx),
            None => self.move_here(ui, &drag, pointer, released, cx),
        }
        if !released {
            return;
        }
        if let Some(screen) = target {
            let boxes = self.drag_pos.iter().map(|(id, (x, y))| (id.clone(), *x, *y)).collect();
            self.acts.push(Act::PlaceBoxes { boxes, screen: screen.name });
        } else if drag.moved || moved {
            for (id, (x, y)) in &self.drag_pos {
                self.acts.push(Act::Geometry(id.clone(), vec![("x", json!(x)), ("y", json!(y))]));
            }
        }
        self.guide_lines.clear();
        self.drag = None;
    }

    /// The boxes on the screen the drag began on.
    fn move_here(&mut self, ui: &Ui, drag: &BoxDrag, pointer: Pos2, released: bool, cx: &Cx<'_>) {
        let Some(lead) = drag.boxes.first() else { return };
        let mods = ui.input(|i| i.modifiers);
        let mut total = pointer - drag.start;
        if cx.env.guides && mods.shift {
            // Shift keeps the move on the axis it mostly went along
            if total.x.abs() >= total.y.abs() {
                total.y = 0.0;
            } else {
                total.x = 0.0;
            }
        }
        let canvas = cx.slot.canvas;
        let g = cx.env.snap;
        let (mut lx, mut ly) = Self::clamp(
            canvas,
            snap_to(lead.x as f64 + f64::from(total.x), g),
            snap_to(lead.y as f64 + f64::from(total.y), g),
            lead.w,
        );
        // with the grid off, soft guides line the box up with the others; Alt places it freely
        if cx.env.guides && g <= 1 {
            let mut pull = Vec2::ZERO;
            if !mods.alt {
                let h = self.sizes.get(&lead.id).map_or(HEADER_H as f32, |s| s.1);
                let at = Rect::from_min_size(canvas.min + vec2(lx as f32, ly as f32), vec2(lead.w as f32, h));
                let others: Vec<Rect> = self
                    .drawn
                    .iter()
                    .filter(|d| d.screen == cx.slot.screen && !drag.boxes.iter().any(|b| b.id == d.id))
                    .map(|d| d.rect)
                    .collect();
                // a box on its way past others must not catch on every edge it crosses
                let speed = ui.input(|i| i.pointer.velocity().length());
                if speed <= GUIDE_SPEED {
                    (pull, self.guide_lines) = align(at, &others, GUIDE_PULL);
                }
            }
            self.guide_pull = if released {
                // it stays where it was drawn: no last tug as the button comes up
                self.guide_pull
            } else {
                let dt = ui.input(|i| i.stable_dt).min(0.1);
                let next = self.guide_pull + (pull - self.guide_pull) * (1.0 - (-dt / GUIDE_EASE).exp());
                if (pull - next).length() < 0.5 { pull } else { next }
            };
            let by = self.guide_pull.round();
            (lx, ly) = Self::clamp(canvas, lx + by.x as i64, ly + by.y as i64, lead.w);
        }
        self.drag_pos = drag
            .boxes
            .iter()
            .map(|b| {
                let at = if b.id == lead.id {
                    (lx, ly)
                } else {
                    Self::clamp(canvas, b.x + (lx - lead.x), b.y + (ly - lead.y), b.w)
                };
                (b.id.clone(), at)
            })
            .collect();
    }

    /// The boxes on another screen, held by the same point.
    fn carry_to(&mut self, screen: &Screen, drag: &BoxDrag, pointer: Pos2, cx: &Cx<'_>) {
        let Some(lead) = drag.boxes.first() else { return };
        self.guide_pull = Vec2::ZERO;
        // the part of that screen its page is laid out in, on the desktop: a side bar is not part of it
        let canvas = crate::overlay::layout_rect(screen.rect, screen);
        let at = pointer - drag.grab - canvas.min;
        let g = cx.env.snap;
        let (x, y) = (snap_to(f64::from(at.x), g), snap_to(f64::from(at.y), g));
        self.drag_pos = drag
            .boxes
            .iter()
            .map(|b| (b.id.clone(), Self::clamp(canvas, x + b.x - lead.x, y + b.y - lead.y, b.w)))
            .collect();
    }

    /// The guides the dragged box lines up with, over the boxes.
    pub(super) fn paint_guides(&self, ui: &Ui, cx: &Cx<'_>) {
        if self.drag.as_ref().is_none_or(|d| d.screen != cx.slot.screen) {
            return;
        }
        let stroke = egui::Stroke::new(1.0, alpha(cx.tokens.p.primary, 0.8));
        for [a, b] in &self.guide_lines {
            ui.painter().line_segment([*a, *b], stroke);
        }
    }

    fn record(&mut self, ui: &Ui, cx: &Cx<'_>, id: &str, rect: Rect, items: bool, collapsed: bool) {
        self.sizes.insert(id.to_owned(), (rect.width(), rect.height()));
        self.drawn_now.push(Drawn {
            id: id.to_owned(),
            screen: cx.slot.screen.to_owned(),
            rect,
            desktop: rect.translate(cx.slot.to_desktop),
            items,
            collapsed,
            rows: Vec::new(),
        });
        let _ = ui;
    }

    // ── rows ──────────────────────────────────────────────────────────────

    fn rows(&mut self, ui: &mut Ui, store: &DashboardStore, cx: &mut Cx<'_>, tab: &TabView<'_>, body: Rect) {
        let tokens = cx.tokens.clone();
        let mut child = ui.new_child(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        child.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let mut rows: Vec<Rect> = Vec::new();
        let look = Look::of(tab, &cx.env.look, &tokens);
        let tab_id = tab.id().to_owned();
        egui::ScrollArea::vertical().id_salt(("dash-body", &tab_id)).auto_shrink([false, false]).show(
            &mut child,
            |ui| {
                ui.add_space(PAD + 1.0);
                if tab.item_count() == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(body.width(), ROW_H as f32 + 18.0), Sense::hover());
                    // a layer of the desktop is given no files, and it covers the file manager
                    let drops = !crate::window::layers_on(ui.ctx());
                    let text = if drops {
                        "Right-click the header → Add item,\nor drop files here"
                    } else {
                        "Right-click the header → Add item"
                    };
                    let galley = ui.painter().layout(
                        text.into(),
                        tokens.font(12.0, Weight::Regular, false),
                        tokens.p.text_muted,
                        rect.width(),
                    );
                    let up = if drops { 0.0 } else { 14.0 };
                    let at = pos2(
                        rect.center().x - galley.size().x / 2.0,
                        rect.center().y - galley.size().y / 2.0 - up,
                    );
                    ui.painter().galley(at, galley, tokens.p.text_muted);
                    if !drops && !cx.locked {
                        let button =
                            Rect::from_center_size(rect.center() + vec2(0.0, 12.0), vec2(96.0, 24.0));
                        let add = crate::widgets::Button::ghost("Add files…");
                        if ui.put(button, add).clicked() {
                            self.acts.push(Act::AddFiles(tab.id().to_owned()));
                        }
                    }
                }
                let width = ui.available_width() - 2.0 * PAD;
                let (at, height) = places(tab.items(), &look.base, width);
                let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let from = area.min.to_vec2() + vec2(PAD, 0.0);
                for (item, at) in tab.items().zip(at) {
                    let rect = at.translate(from);
                    rows.push(rect);
                    self.row(ui, store, cx, tab, &item, rect, &look);
                }
            },
        );
        self.drop_line(ui, cx, tab, body, &rows);
        if let Some(d) = self.drawn_now.iter_mut().rev().find(|d| d.id == tab_id) {
            d.rows = rows.iter().map(|r| r.translate(cx.slot.to_desktop)).collect();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &mut Cx<'_>,
        tab: &TabView<'_>,
        item: &ItemView<'_>,
        rect: Rect,
        look: &Look,
    ) {
        let tokens = cx.tokens.clone();
        let kind = item.kind();
        let resp = ui.interact(rect, row_id(item.id()), Sense::click_and_drag());
        if kind != "separator" {
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, item.name()));
        }
        let painter = ui.painter_at(rect.expand2(vec2(PAD, 0.0)));
        if kind == "separator" {
            painter.hline(rect.x_range().shrink(8.0), rect.center().y, tokens.p.line());
            tip(resp.clone(), "Separator · drag to move · right-click to delete");
            self.row_input(ui, store, cx, tab, item, &resp);
            return;
        }
        let hit = !cx.q.is_empty() && item.runnable() && item.search_text().contains(&cx.q);
        let dim = !cx.q.is_empty() && !hit;
        let fade = if dim { 0.35 } else { 1.0 };
        if kind == "heading" {
            let galley = painter.layout_no_wrap(
                item.name().to_uppercase(),
                tokens.font(9.5, Weight::SemiBold, true),
                alpha(tokens.p.text_secondary, fade),
            );
            painter.galley(pos2(rect.min.x + 8.0, rect.min.y + 6.0), galley, tokens.p.text_secondary);
            tip(resp.clone(), "Heading · drag to move · right-click to rename");
            self.row_input(ui, store, cx, tab, item, &resp);
            return;
        }
        if hit {
            painter.rect_filled(rect, tokens.rs(), alpha(tokens.p.primary, 0.22));
            if cx.pick.as_deref() == Some(item.id()) {
                painter.rect_stroke(
                    rect,
                    tokens.rs(),
                    Stroke::new(1.5, tokens.p.primary),
                    StrokeKind::Inside,
                );
            }
        } else if resp.hovered() && !dim {
            painter.rect_filled(rect, tokens.rs(), tokens.p.bg_card_hover);
        }
        crate::widgets::focus::inner_ring(ui, &resp, rect, tokens.rs(), &tokens);
        if resp.gained_focus() {
            resp.scroll_to_me(None);
        }
        if look.base.view != View::List {
            self.tile(ui, cx, item, rect, look, fade);
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            tip(resp.clone(), self.row_tip(store, cx, item));
            self.row_input(ui, store, cx, tab, item, &resp);
            return;
        }
        // the icon, or the type badge, in a 30 px column
        let column = Rect::from_min_size(pos2(rect.min.x + 8.0, rect.center().y - 9.0), vec2(30.0, 18.0));
        let icon =
            (cx.env.show_icons && !item.path().is_empty() && item.action().is_empty() && kind != "group")
                .then(|| self.icons.get(ui.ctx(), item.path()).map(|t| (t.id(), t.size_vec2())))
                .flatten();
        if let Some((tex, _)) = icon {
            let at = Rect::from_center_size(column.center(), vec2(18.0, 18.0));
            Image::from_texture((tex, vec2(18.0, 18.0)))
                .tint(Color32::WHITE.gamma_multiply(fade))
                .paint_at(ui, at);
        } else if look.base.badges {
            let badge =
                badge_for(kind, item.action(), target_kind(self.icons.facts(item.path()).kind), item.path());
            let b = Rect::from_center_size(column.center(), vec2(30.0, 17.0));
            painter.rect_stroke(
                b,
                crate::theme::Tokens::of(ui.ctx()).p.chip(4.0),
                Stroke::new(1.0, alpha(tokens.p.border, fade)),
                StrokeKind::Inside,
            );
            let galley = painter.layout_job(
                crate::text::Text::new(badge)
                    .px(8.5)
                    .medium()
                    .mono()
                    .spacing(0.06)
                    .colour(alpha(tokens.p.text_muted, fade))
                    .job(&tokens),
            );
            // the mono face sits high in its line
            let at = b.center() - galley.size() / 2.0 + vec2(0.0, 1.0);
            painter.galley(at, galley, tokens.p.text_muted);
        }
        // the right end: hotkey, running dot, ROOT
        let mut right = rect.max.x - 8.0;
        if !item.hotkey().is_empty() && look.base.hotkeys {
            let text = hotkeys::pretty(item.hotkey(), Os::current());
            let galley = painter.layout_no_wrap(
                text,
                tokens.font(11.0, Weight::Regular, true),
                alpha(tokens.p.text_muted, fade),
            );
            right -= galley.size().x;
            painter.galley(pos2(right, rect.center().y - galley.size().y / 2.0), galley, tokens.p.text_muted);
            right -= 10.0;
        }
        let running = (cx.env.is_running)(item.id());
        if running {
            painter.circle_filled(pos2(right - 3.5, rect.center().y), 3.5, RUNNING);
            right -= 17.0;
        }
        if item.admin() {
            let red = alpha(tokens.tone(Tone::Danger), fade);
            let galley = painter.layout_no_wrap("ROOT".into(), tokens.font(8.5, Weight::SemiBold, true), red);
            let pill = Rect::from_min_size(
                pos2(right - galley.size().x - 10.0, rect.center().y - 8.0),
                vec2(galley.size().x + 10.0, 16.0),
            );
            painter.rect_stroke(
                pill,
                crate::theme::Tokens::of(ui.ctx()).p.chip(4.0),
                Stroke::new(1.0, alpha(red, 0.6 * fade)),
                StrokeKind::Inside,
            );
            painter.galley(pill.center() - galley.size() / 2.0 + vec2(0.0, 0.5), galley, red);
            right = pill.min.x - 8.0;
        }
        let left = if icon.is_some() || look.base.badges { column.max.x + 10.0 } else { rect.min.x + 10.0 };
        let name = if item.name().is_empty() { "(unnamed)" } else { item.name() };
        let mut job = egui::text::LayoutJob::single_section(
            name.to_owned(),
            egui::TextFormat {
                font_id: tokens.font(13.0, Weight::Regular, false),
                color: alpha(tokens.p.text_primary, fade),
                ..Default::default()
            },
        );
        job.wrap.max_width = (right - left).max(10.0);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        job.wrap.overflow_character = Some('…');
        let galley = painter.layout_job(job);
        painter.galley(pos2(left, rect.center().y - galley.size().y / 2.0), galley, tokens.p.text_primary);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let tooltip = self.row_tip(store, cx, item);
        tip(resp.clone(), tooltip);
        self.row_input(ui, store, cx, tab, item, &resp);
    }

    /// An item as a small icon with its name under it, or as a wide tile with the name beside the icon.
    fn tile(&mut self, ui: &Ui, cx: &Cx<'_>, item: &ItemView<'_>, rect: Rect, look: &Look, fade: f32) {
        let tokens = &cx.tokens;
        let wide = look.base.view == View::Tiles;
        let painter = ui.painter_at(rect);
        if wide {
            painter.rect_filled(rect, tokens.rs(), alpha(tokens.p.bg_frame, 0.7 * fade));
        }
        let side = if wide { 30.0 } else { 32.0 };
        let at = if wide {
            Rect::from_center_size(pos2(rect.min.x + 26.0, rect.center().y), Vec2::splat(side))
        } else {
            Rect::from_center_size(pos2(rect.center().x, rect.min.y + 26.0), Vec2::splat(side))
        };
        let plain = !item.path().is_empty() && item.action().is_empty() && item.kind() != "group";
        let icon = (cx.env.show_icons && plain)
            .then(|| self.icons.get(ui.ctx(), item.path()).map(egui::TextureHandle::id))
            .flatten();
        if let Some(texture) = icon {
            Image::from_texture((texture, at.size()))
                .tint(Color32::WHITE.gamma_multiply(fade))
                .paint_at(ui, at);
        } else {
            // the first letter on the box's colour, as phones do it
            painter.rect_filled(at, tokens.p.chip(8.0), alpha(look.accent, 0.18 * fade));
            let first = item.name().chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase();
            let font = tokens.font(15.0, Weight::SemiBold, false);
            let colour = alpha(look.accent, fade);
            painter.text(at.center(), egui::Align2::CENTER_CENTER, first.to_string(), font, colour);
        }
        if (cx.env.is_running)(item.id()) {
            painter.circle_filled(at.right_top() + vec2(1.0, 0.0), 4.0, RUNNING);
        }
        let name = if item.name().is_empty() { "(unnamed)" } else { item.name() };
        let (left, width) = if wide {
            (at.max.x + 9.0, rect.max.x - at.max.x - 15.0)
        } else {
            (rect.min.x + 3.0, rect.width() - 6.0)
        };
        let px = if wide { 12.5 } else { 11.0 };
        let mut job = egui::text::LayoutJob::simple(
            name.to_owned(),
            tokens.font(px, Weight::Regular, false),
            alpha(tokens.p.text_primary, fade),
            width.max(10.0),
        );
        job.wrap.max_rows = if wide { 2 } else { 1 };
        job.wrap.break_anywhere = !wide;
        let galley = painter.layout_job(job);
        let place = if wide {
            pos2(left, rect.center().y - galley.size().y / 2.0)
        } else {
            pos2(rect.center().x - galley.size().x / 2.0, at.max.y + 7.0)
        };
        painter.galley(place, galley, tokens.p.text_primary);
    }

    fn row_tip(&self, store: &DashboardStore, cx: &Cx<'_>, item: &ItemView<'_>) -> String {
        let about = if item.kind() == "group" {
            let members: Vec<String> = item
                .group()
                .iter()
                .filter_map(|id| store.find_item(id))
                .enumerate()
                .map(|(n, (_, m))| format!("  {}. {}", n + 1, m.name()))
                .collect();
            format!("Runs, in order:\n{}", members.join("\n"))
        } else {
            let mut tip =
                if item.action().is_empty() { item.path().to_owned() } else { item.action().to_owned() };
            if !item.args().is_empty() {
                tip.push_str("  ");
                tip.push_str(item.args());
            }
            if !item.cwd().is_empty() {
                tip.push_str(&format!("\nin {}", item.cwd()));
            }
            if item.ask_args() {
                tip.push_str("\nAsks for arguments");
            }
            tip
        };
        // the name first: a long one is cut off in its row
        let mut lines: Vec<String> = Vec::new();
        lines.extend(Some(item.name().to_owned()).filter(|n| !n.is_empty() && *n != about));
        lines.extend((cx.env.run_stats)(item.id()));
        lines.extend(Some(about).filter(|a| !a.is_empty()));
        let click = if cx.env.single_click { "Click" } else { "Double-click" };
        lines.push(format!("{click} to run · drag to move · right-click for options"));
        lines.join("\n")
    }

    fn row_input(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &Cx<'_>,
        tab: &TabView<'_>,
        item: &ItemView<'_>,
        resp: &egui::Response,
    ) {
        // Enter and Space press the row that has the focus; a click of the mouse runs it only when wanted
        let by_key = resp.has_focus()
            && resp.clicked()
            && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
        let plain = ui.input(|i| i.modifiers.is_none());
        let by_mouse = if cx.env.single_click {
            resp.clicked() && !resp.double_clicked() && plain
        } else {
            resp.double_clicked()
        };
        if (by_key || by_mouse) && item.runnable() {
            self.acts.push(Act::Run(item.id().to_owned(), None));
            self.out.hide_overlay = true;
        }
        if resp.drag_started() && !cx.locked {
            self.row_drag = Some(RowDrag {
                id: item.id().to_owned(),
                name: item.name().to_owned(),
                screen: cx.slot.screen.to_owned(),
            });
        }
        if self.row_drag.as_ref().is_some_and(|d| d.id == item.id()) {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        self.out.hint_used |= resp.secondary_clicked();
        let asked = resp.has_focus()
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Menu)
                    || i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10)
            });
        let mut popup = egui::Popup::context_menu(resp);
        if asked {
            self.key_menu = Some(item.id().to_owned());
            popup = popup.open_memory(Some(egui::SetOpenCommand::Bool(true)));
        }
        if self.key_menu.as_deref() == Some(item.id()) {
            if asked || popup.is_open() {
                popup = popup.at_position(resp.rect.left_bottom() + vec2(24.0, 0.0));
            } else {
                self.key_menu = None;
            }
        }
        popup.show(|ui| {
            let mut acts = Vec::new();
            self.item_menu(ui, store, cx, tab, item, &mut acts);
            self.acts.extend(acts);
        });
    }

    /// A line where a dragged row would land, in the box under the mouse.
    fn drop_line(&mut self, ui: &mut Ui, cx: &Cx<'_>, tab: &TabView<'_>, body: Rect, rows: &[Rect]) {
        let Some(pointer) = self.pointer else { return };
        if self.row_drag.is_none() || !body.translate(cx.slot.to_desktop).contains(pointer) || tab.collapsed()
        {
            return;
        }
        let index = index_at(rows, pointer - cx.slot.to_desktop);
        let tokens = &cx.tokens;
        let near = rows.get(index.saturating_sub(1)).copied();
        if let Some(near) = near.filter(|r| r.width() < body.width() * 0.75) {
            // between two tiles
            let x = if index == 0 { near.min.x } else { near.max.x + 1.0 };
            let line = Rect::from_min_max(pos2(x, near.min.y), pos2(x + 2.0, near.max.y));
            ui.painter().rect_filled(line, 1.0, tokens.p.primary);
            return;
        }
        let line_y = near.map_or(body.min.y + 6.0, |r| if index == 0 { r.min.y } else { r.max.y });
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(body.min.x + 8.0, line_y - 1.0), vec2(body.width() - 16.0, 2.0)),
            1.0,
            tokens.p.primary,
        );
    }

    /// While files are dragged over a box of items it lights up.
    fn file_hover(&self, ui: &Ui, cx: &Cx<'_>, rect: Rect) {
        let hovering = ui.input(|i| !i.raw.hovered_files.is_empty());
        let over = ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| rect.contains(p));
        if hovering && over && !cx.locked {
            ui.painter().rect_stroke(
                rect,
                cx.tokens.r() + 2.0,
                Stroke::new(2.0, cx.tokens.p.primary),
                StrokeKind::Inside,
            );
        }
    }

    /// Files dropped from the file manager become items of the box they are dropped on.
    pub(super) fn drop_files(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let files: Vec<String> = ui
            .input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().into_owned()).collect());
        if files.is_empty() || cx.locked {
            return;
        }
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let Some(target) = self
            .drawn
            .iter()
            .rev()
            .find(|d| d.screen == cx.slot.screen && d.items && d.rect.contains(at))
            .cloned()
        else {
            return;
        };
        let index =
            if target.collapsed { -1 } else { index_at(&target.rows, at + cx.slot.to_desktop) as i64 };
        self.acts.push(Act::AddPaths { tab: target.id, paths: files, index });
    }

    /// The row being dragged follows the mouse on whichever screen it is over, and drops where the button goes up.
    pub(super) fn row_ghost(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let (Some(drag), Some(pointer)) = (self.row_drag.clone(), self.pointer) else { return };
        let released = drag.screen == cx.slot.screen && !ui.input(|i| i.pointer.any_down());
        if cx.slot.screen_rect().contains(pointer) {
            let tokens = &cx.tokens;
            let layer = egui::LayerId::new(egui::Order::Tooltip, base_id().with("ghost"));
            let painter = ui.ctx().layer_painter(layer);
            let at = pointer - cx.slot.to_desktop + vec2(10.0, -14.0);
            let galley = painter.layout_no_wrap(
                drag.name.clone(),
                tokens.font(13.0, Weight::Regular, false),
                tokens.p.text_primary,
            );
            let rect = Rect::from_min_size(at, galley.size() + vec2(24.0, 12.0));
            painter.rect_filled(rect, tokens.rs(), alpha(tokens.p.bg_card_hover, 0.95));
            painter.rect_stroke(rect, tokens.rs(), Stroke::new(1.0, tokens.p.primary), StrokeKind::Inside);
            painter.galley(rect.min + vec2(12.0, 6.0), galley, tokens.p.text_primary);
        }
        if !released {
            return;
        }
        self.row_drag = None;
        let Some(target) = self.drawn.iter().rev().find(|d| d.items && d.desktop.contains(pointer)).cloned()
        else {
            return;
        };
        let index = if target.collapsed { -1 } else { index_at(&target.rows, pointer) as i64 };
        self.acts.push(Act::MoveItem { id: drag.id, to_tab: target.id, delta: 0, index });
    }

    // ── resize edges ──────────────────────────────────────────────────────

    fn grips(&mut self, ui: &mut Ui, cx: &Cx<'_>, tab: &TabView<'_>, rect: Rect, edges: &[Edge]) {
        if cx.locked {
            return;
        }
        let folded = tab.collapsed();
        let bar = match tab.kind() {
            "page" | "widget" => Look::of(tab, &cx.env.look, &cx.tokens).head_h() as i64 + 2,
            "picture" if tab.title_bar() => HEADER_H,
            _ => 0,
        };
        for edge in edges {
            if *edge != Edge::Right && folded {
                continue;
            }
            let t = GRIP;
            let strip = match edge {
                Edge::Right => Rect::from_min_max(
                    pos2(rect.max.x - t, rect.min.y + HEADER_H as f32),
                    pos2(rect.max.x, (rect.max.y - 2.0 * t).max(rect.min.y + HEADER_H as f32)),
                ),
                Edge::Bottom => Rect::from_min_max(
                    pos2(rect.min.x, rect.max.y - t),
                    pos2((rect.max.x - 2.0 * t).max(rect.min.x), rect.max.y),
                ),
                Edge::Corner => Rect::from_min_max(rect.max - vec2(2.0 * t, 2.0 * t), rect.max),
            };
            let resp = ui.interact(strip, base_id().with(("grip", tab.id(), *edge as u8)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(match edge {
                    Edge::Right => CursorIcon::ResizeHorizontal,
                    Edge::Bottom => CursorIcon::ResizeVertical,
                    Edge::Corner => CursorIcon::ResizeNwSe,
                });
            }
            if resp.drag_started() {
                self.resize = Some(Resize {
                    id: tab.id().to_owned(),
                    w0: rect.width() as i64,
                    // as tall as it is drawn: cut short by the toolbar, the first part of a drag did nothing
                    h0: if folded { tab.h() } else { tab.h().min(rect.height() as i64 - bar) },
                    total: Vec2::ZERO,
                });
            }
            if resp.dragged()
                && let Some(r) = &mut self.resize
                && r.id == tab.id()
            {
                let d = resp.drag_delta();
                if *edge != Edge::Bottom {
                    r.total.x += d.x;
                }
                if *edge != Edge::Right {
                    r.total.y += d.y;
                }
            }
            if resp.drag_stopped()
                && let Some(r) = self.resize.take()
                && r.id == tab.id()
            {
                let (w, h) = self.resized(tab, &r, cx);
                let mut changes = vec![("w", json!(w))];
                if tab.kind() != "items" {
                    changes.push(("h", json!(h)));
                }
                self.acts.push(Act::Geometry(r.id, changes));
            }
        }
    }

    // ── a page ──────────────────────────────────────────────────────────

    fn page_box(
        &mut self,
        ui: &mut Ui,
        store: &DashboardStore,
        cx: &mut Cx<'_>,
        sub: &mut SubPage<'_>,
        tab: TabView<'_>,
    ) {
        let tokens = cx.tokens.clone();
        let id = tab.id().to_owned();
        let w = self.width_of(&tab, cx) as f32;
        let origin = self.box_origin(ui, cx, &tab, w as i64);
        let rel = origin - cx.slot.canvas.min;
        let look = Look::of(&tab, &cx.env.look, &tokens);
        let is_widget = tab.kind() == "widget";
        let closed = look.head_h() + 2.0;
        let least = if is_widget { WIDGET_MIN.1 } else { PAGE_MIN.1 };
        let room = (self.bottom_limit(cx, rel.x, w, rel.y) - rel.y).max((HEADER_H + least) as f32);
        let open = (closed + self.height_of(&tab, cx) as f32).min(room);
        let fold = anim::value(
            ui.ctx(),
            base_id().with(("fold", &id)),
            if tab.collapsed() { 0.0 } else { 1.0 },
            Anim::Boxes,
            200.0,
            Ease::Out,
        );
        let rect = Rect::from_min_size(origin, vec2(w, closed + (open - closed) * fold));
        self.record(ui, cx, &id, rect, false, tab.collapsed());
        self.box_frame(ui, &tokens, rect, &id, &look);
        let header = Rect::from_min_size(rect.min, vec2(w, look.head_h()));
        let name = if is_widget {
            super::widget::name_of(tab.widget())
        } else {
            crate::overlay::pages::title(tab.page()).unwrap_or(tab.page())
        };
        let title = if tab.title().is_empty() { name } else { tab.title() };
        let buttons: &[(&str, &str)] = if is_widget {
            &[("✕", "Take it off the dashboard")]
        } else {
            &[("↗", "Open it as the full page"), ("✕", "Take it off the dashboard")]
        };
        let head = self.header(ui, cx, &tab, header, title, None, true, tab.collapsed(), buttons);
        if !is_widget && head.clicked[0] {
            self.out.open_page = Some(tab.page().to_owned());
        }
        if head.clicked[buttons.len() - 1] {
            self.acts.push(Act::Remove(vec![id.clone()]));
        }
        head.resp.context_menu(|ui| self.tab_menu(ui, store, cx, &tab));
        if fold > 0.02 {
            let body =
                Rect::from_min_max(pos2(rect.min.x, rect.min.y + look.head_h()), rect.max - vec2(1.0, 1.0));
            let mut child =
                ui.new_child(crate::panel::named_space().max_rect(body).layout(Layout::top_down(Align::Min)));
            child.set_clip_rect(body.intersect(ui.clip_rect()));
            if cx.env.safe_mode {
                child.add(
                    crate::text::Text::new(
                        "Safe mode: page boxes are not loaded.\nRestart normally from the tray.",
                    )
                    .px(12.0)
                    .tone(Tone::Muted),
                );
            } else if is_widget {
                self.widget(&mut child, cx, sub, tab.widget(), body);
            } else {
                let frame: PageFrame = sub(&mut child, tab.page(), body.translate(cx.slot.to_desktop));
                if frame.busy {
                    self.page_busy = true;
                }
            }
        }
        self.grips(ui, cx, &tab, rect, &[Edge::Right, Edge::Bottom, Edge::Corner]);
    }

    // ── a picture ───────────────────────────────────────────────────────

    fn picture_box(&mut self, ui: &mut Ui, store: &DashboardStore, cx: &mut Cx<'_>, tab: TabView<'_>) {
        let tokens = cx.tokens.clone();
        let id = tab.id().to_owned();
        let w = self.width_of(&tab, cx).max(80) as f32;
        let origin = self.box_origin(ui, cx, &tab, w as i64);
        let bar = if tab.title_bar() { HEADER_H as f32 } else { 0.0 };
        let h = (self.height_of(&tab, cx) as f32).max(60.0) + bar;
        let rect = Rect::from_min_size(origin, vec2(w, h));
        self.record(ui, cx, &id, rect, false, false);
        let frame = tab.frame();
        let radius = tab.radius() as f32 + if frame == "panel" { 8.0 } else { 0.0 };
        let radius = radius.min(rect.width().min(rect.height()) / 2.0);
        let selected = self.is_selected(&id);
        if frame == "panel" {
            paint::fill(ui.painter(), rect, radius, &tokens, Role::BgCard, 1.0);
        }
        if selected {
            ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, tokens.p.primary), StrokeKind::Inside);
        } else if frame == "panel" {
            ui.painter().rect_stroke(rect, radius, tokens.p.line(), StrokeKind::Inside);
        } else if frame == "border" {
            let stroke =
                if tab.border_accent() { Stroke::new(2.0, tokens.p.primary) } else { tokens.p.line() };
            ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        }
        let area = Rect::from_min_max(rect.min + vec2(0.0, bar), rect.max);
        self.picture(ui, &tab, area, &tokens);
        // the whole picture is the handle when there is no title bar
        let handle =
            if tab.title_bar() { Rect::from_min_size(rect.min, vec2(w, HEADER_H as f32)) } else { rect };
        let head = if tab.title_bar() {
            let title = if tab.title().is_empty() { "Picture" } else { tab.title() };
            let head = self.header(
                ui,
                cx,
                &tab,
                handle,
                title,
                None,
                false,
                false,
                &[("✕", "Take it off the dashboard")],
            );
            if head.clicked[0] {
                self.acts.push(Act::Remove(vec![id.clone()]));
            }
            head.resp
        } else {
            let resp = ui.interact(handle, base_id().with(("head", &id)), Sense::click_and_drag());
            self.header_input(ui, cx, &tab, &resp, rect);
            resp
        };
        head.context_menu(|ui| self.tab_menu(ui, store, cx, &tab));
        self.grips(ui, cx, &tab, rect, &[Edge::Right, Edge::Bottom, Edge::Corner]);
    }

    fn picture(&mut self, ui: &mut Ui, tab: &TabView<'_>, area: Rect, tokens: &Tokens) {
        let pad = if tab.frame() == "panel" { 8.0 } else { 0.0 };
        let r = area.shrink(pad);
        let path = lum_platform::runner::expand(tab.picture_path());
        let ctx = ui.ctx().clone();
        let speed = tab.gif_speed().map_or(tokens.gif_speed, crate::gif::clean_speed);
        let playing =
            if path.to_lowercase().ends_with(".gif") { self.gifs.frame(&ctx, &path, speed) } else { None };
        let texture = playing.or_else(|| self.pictures().get(&ctx, &path).map(|t| (t.id(), t.size_vec2())));
        let Some((tex, size)) = texture else {
            let text = if path.is_empty() || !self.icons.facts(&path).exists {
                "Right-click → Choose a picture…"
            } else {
                ""
            };
            let galley = ui.painter().layout_no_wrap(
                text.into(),
                tokens.font(12.0, Weight::Regular, false),
                tokens.p.text_muted,
            );
            ui.painter().galley(r.center() - galley.size() / 2.0, galley, tokens.p.text_muted);
            return;
        };
        let fit = tab.fit();
        let (target, uv) = match fit {
            "stretch" => (r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))),
            "fill" => {
                let scale = (r.width() / size.x).max(r.height() / size.y);
                let (fw, fh) = (r.width() / (size.x * scale), r.height() / (size.y * scale));
                (
                    r,
                    Rect::from_min_max(
                        pos2(0.5 - fw / 2.0, 0.5 - fh / 2.0),
                        pos2(0.5 + fw / 2.0, 0.5 + fh / 2.0),
                    ),
                )
            }
            _ => {
                let scale = (r.width() / size.x).min(r.height() / size.y);
                (
                    Rect::from_center_size(r.center(), size * scale),
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                )
            }
        };
        let radius = (tab.radius() as f32).min(target.width().min(target.height()) / 2.0);
        let tint = Color32::WHITE.gamma_multiply((tab.opacity() as f32).clamp(0.05, 1.0));
        Image::from_texture((tex, target.size()))
            .uv(uv)
            .corner_radius(radius)
            .tint(tint)
            .paint_at(ui, target);
    }
}

pub(super) struct HeaderOut {
    pub resp: egui::Response,
    pub clicked: Vec<bool>,
}

trait ScreenRect {
    fn screen_rect(&self) -> Rect;
}

impl ScreenRect for crate::overlay::PageSlot<'_> {
    /// This screen on the desktop.
    fn screen_rect(&self) -> Rect {
        self.canvas.translate(self.to_desktop)
    }
}

/// How close an edge or centre has to come before a guide pulls it in.
const GUIDE_PULL: f32 = 6.0;
/// The guides only pull a box moved slower than this (points a second): one being lined up, not carried past.
const GUIDE_SPEED: f32 = 160.0;
/// How long a guide's pull takes to build up or let go (the time constant, in seconds).
const GUIDE_EASE: f32 = 0.04;

/// How far `at` should move so one of its edges or its centre meets another box's, on each axis, within `pull`;
/// and the lines to show for what it met.
pub(super) fn align(at: Rect, others: &[Rect], pull: f32) -> (Vec2, Vec<[Pos2; 2]>) {
    fn best(mine: [f32; 3], theirs: &[[f32; 3]], pull: f32) -> Option<(f32, f32, usize)> {
        let mut found: Option<(f32, f32, usize)> = None;
        for (i, other) in theirs.iter().enumerate() {
            for a in mine {
                for b in other {
                    let d = b - a;
                    if d.abs() <= pull && found.is_none_or(|(best, _, _)| d.abs() < best.abs()) {
                        found = Some((d, *b, i));
                    }
                }
            }
        }
        found
    }
    let xs: Vec<[f32; 3]> = others.iter().map(|r| [r.min.x, r.center().x, r.max.x]).collect();
    let ys: Vec<[f32; 3]> = others.iter().map(|r| [r.min.y, r.center().y, r.max.y]).collect();
    let mut pull_by = Vec2::ZERO;
    let mut lines = Vec::new();
    if let Some((d, x, i)) = best([at.min.x, at.center().x, at.max.x], &xs, pull) {
        pull_by.x = d;
        let (top, bottom) = (at.min.y.min(others[i].min.y), at.max.y.max(others[i].max.y));
        lines.push([pos2(x, top), pos2(x, bottom)]);
    }
    if let Some((d, y, i)) = best([at.min.y, at.center().y, at.max.y], &ys, pull) {
        pull_by.y = d;
        let (left, right) = (at.min.x.min(others[i].min.x), at.max.x.max(others[i].max.x));
        lines.push([pos2(left, y), pos2(right, y)]);
    }
    (pull_by, lines)
}

#[cfg(test)]
mod guide_tests {
    use super::*;

    #[test]
    fn a_box_near_another_lines_up_with_its_edge() {
        let other = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 150.0));
        let at = Rect::from_min_size(pos2(104.0, 400.0), vec2(180.0, 120.0));
        let (pull, lines) = align(at, &[other], 6.0);
        assert_eq!(pull, vec2(-4.0, 0.0));
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn a_box_far_from_the_others_is_left_alone() {
        let other = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 150.0));
        let at = Rect::from_min_size(pos2(500.0, 500.0), vec2(180.0, 120.0));
        assert_eq!(align(at, &[other], 6.0), (Vec2::ZERO, Vec::new()));
    }
}
