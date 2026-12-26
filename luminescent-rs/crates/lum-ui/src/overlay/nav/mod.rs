//! The navigation bar: the row (or column) of pages on an edge of the screen. How it looks is a [`NavStyle`], where
//! everything goes is worked out by [`layout`], and this draws it and answers the mouse and the keyboard.

mod layout;
mod paint;
mod style;

use std::sync::Arc;

use egui::{
    CursorIcon, Galley, Id, Key, Modifiers, PointerButton, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use serde_json::{Map, Value, json};

pub use self::layout::{NavLayout, Sizes, layout};
pub use self::paint::{Brush, PillState, set_caelestia_colour};
pub use self::style::{
    Along, Extra, Hides, KEYS, Marker, Motion, NavStyle, Shape, Shows, Side, preset, preset_of, presets,
};
use super::backdrop::{PAGE_SIZES, PageSize};
use super::chrome::ChromeData;
use super::pages;
use crate::anim::{self, Ease, Kind};
use crate::theme::Tokens;
use crate::widgets::{IconShape, menu};

/// How near the edge the mouse has to be to fetch a bar that hides.
const FETCH: f32 = 10.0;
/// A touchpad scrolls in small steps: this much is one page.
const WHEEL_STEP: f32 = 40.0;

/// What the person did with the bar, for the overlay and the app to act on.
#[derive(Debug, Clone, PartialEq)]
pub enum NavAct {
    Go(String),
    /// The pages in their new order (`ui.nav_order`).
    Order(Vec<String>),
    /// Options of the bar's style that changed.
    Style(Map<String, Value>),
    Edit,
    Close,
    Search,
    /// The bar's own page in the settings.
    Settings,
    /// The page the overlay opens on (`ui.start_page`).
    StartOn(String),
    /// How large this page is (`ui.page_sizes`), or nothing for the size of the others.
    PageSize(String, Option<&'static str>),
    /// A module's page as a panel of its own.
    Panel(String),
}

/// What the bar is drawn from besides its style.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a> {
    /// Key, name and tooltip.
    pub pages: &'a [(String, String, String)],
    pub current: &'a str,
    /// Give a page that is not on the bar a pill while it is open.
    pub temporary: bool,
    /// The wheel over the bar changes the page.
    pub wheel: bool,
    pub data: &'a ChromeData,
    /// The page fills the screen, for a bar that hides on those.
    pub full_page: bool,
    /// The ✎ edit mode: the bar can be dragged to another edge.
    pub editing: bool,
    /// Something of the bar's or the page's is open, so a bar that hides stays.
    pub menu_open: bool,
    /// The page the overlay opens on.
    pub start_page: &'a str,
    /// The size the open page has of its own.
    pub page_size: Option<PageSize>,
}

/// A frame's bar, measured but not drawn yet: the page makes room for it first.
pub struct Measured {
    pub style: NavStyle,
    pub layout: NavLayout,
    pages: Vec<(String, String, String)>,
    /// The last of `pages` is only there while it is open.
    temporary: bool,
    names: Vec<Arc<Galley>>,
    start: Vec<Piece>,
    end: Vec<Piece>,
    /// The bar takes room from the page.
    takes_room: bool,
    area: Rect,
}

struct Piece {
    extra: Extra,
    words: Option<Arc<Galley>>,
    size: Vec2,
}

/// How much of each side of the screen the bar takes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Room {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

impl Room {
    /// `area` without it.
    pub fn leave(&self, area: Rect) -> Rect {
        Rect::from_min_max(area.min + vec2(self.left, self.top), area.max - vec2(self.right, self.bottom))
    }
}

impl Measured {
    pub fn room(&self) -> Room {
        let mut room = Room::default();
        if self.takes_room {
            let extent = self.layout.extent;
            match self.style.side {
                Side::Top => room.top = extent,
                Side::Bottom => room.bottom = extent,
                Side::Left => room.left = extent,
                Side::Right => room.right = extent,
            }
        }
        room
    }

    /// The bar has this at one of its ends, so it need not be in the corner of the screen too.
    pub fn has(&self, extra: Extra) -> bool {
        self.takes_room && self.start.iter().chain(&self.end).any(|p| p.extra == extra)
    }
}

#[derive(Debug, Default)]
pub struct NavBar {
    /// The page being dragged to another place, by its number.
    drag: Option<usize>,
    /// The whole bar is being dragged to another edge.
    moving: bool,
    fetched: bool,
    opened: bool,
    wheel: f32,
}

fn marker_ids(base: Id) -> [Id; 5] {
    ["min-x", "min-y", "max-x", "max-y", "fade"].map(|k| base.with(("marker", k)))
}

/// Makes the marker jump to its place on the next frame instead of sliding there (the overlay just opened).
pub fn snap(ctx: &egui::Context, base: Id) {
    for id in marker_ids(base) {
        anim::forget(ctx, id);
    }
}

fn piece(
    painter: &egui::Painter,
    tokens: &Tokens,
    style: &NavStyle,
    extra: Extra,
    data: &ChromeData,
) -> Option<Piece> {
    let icon = paint::icon_size(tokens, style);
    let text = match extra {
        Extra::Logo => return Some(Piece { extra, words: None, size: Vec2::splat(icon * 1.3) }),
        Extra::Search | Extra::Edit | Extra::Close => {
            return Some(Piece { extra, words: None, size: Vec2::splat((icon * 1.5).round()) });
        }
        Extra::Clock => data.time.clone(),
        // long lines have no place on a bar that stands
        Extra::Date | Extra::Playing | Extra::Timers if !style.side.lies() => return None,
        Extra::Date => data.date.clone(),
        Extra::Battery => data.battery.clone(),
        Extra::Playing => data.media.first().map(|(icon, line)| format!("{icon} {}", cut(line, 32)))?,
        Extra::Timers => data.timers.first().map(|(icon, line)| format!("{icon} {}", cut(line, 28)))?,
    };
    if text.is_empty() {
        return None;
    }
    let words = paint::words(
        painter,
        tokens,
        &NavStyle { text_size: style.text_size.min(14.0) - 1.0, ..style.clone() },
        &text,
    );
    Some(Piece { extra, size: words.size(), words: Some(words) })
}

fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    text.chars().take(most - 1).chain(['…']).collect()
}

#[allow(clippy::too_many_arguments)]
impl NavBar {
    /// `kept` is what other things need of the two ends of the edge the bar is on.
    pub fn measure(
        &mut self,
        ui: &Ui,
        base: Id,
        area: Rect,
        style: &NavStyle,
        shown: &Shown<'_>,
        kept: (f32, f32),
    ) -> Measured {
        let tokens = Tokens::of(ui.ctx());
        let mut pages = shown.pages.to_vec();
        let on_bar = pages.iter().any(|(key, _, _)| key == shown.current);
        let temporary = !on_bar && shown.temporary;
        if temporary && let Some(title) = pages::title(shown.current) {
            let tip = "Only here while it is open. Settings → Navigation bar keeps it.".to_owned();
            pages.push((shown.current.to_owned(), title.to_owned(), tip));
        }
        let ctrl = ui.input(|i| i.modifiers.ctrl);
        if style.island && !(self.opened || ctrl || shown.editing || self.drag.is_some()) {
            let open = pages.iter().position(|(key, _, _)| key == shown.current).unwrap_or(0);
            pages = pages.into_iter().skip(open).take(1).collect();
        }
        let names: Vec<_> =
            pages.iter().map(|(_, name, _)| paint::words(ui.painter(), &tokens, style, name)).collect();
        let pieces = |list: &[Extra]| -> Vec<Piece> {
            list.iter().filter_map(|e| piece(ui.painter(), &tokens, style, *e, shown.data)).collect()
        };
        let (start, end) = (pieces(&style.start), pieces(&style.end));
        let sizes = Sizes {
            names: names.iter().map(|g| g.size()).collect(),
            icon: paint::icon_size(&tokens, style),
            start: start.iter().map(|p| p.size).collect(),
            end: end.iter().map(|p| p.size).collect(),
        };
        let open = pages.iter().position(|(key, _, _)| key == shown.current);
        let laid = layout(style, area, &sizes, open, kept);

        let hides = match style.hides {
            Hides::Never => false,
            Hides::OnFullPages => shown.full_page,
            Hides::Always => true,
        };
        let out = if hides {
            let busy = shown.menu_open || shown.editing || ctrl || self.drag.is_some();
            self.fetched = busy || self.near_edge(ui, area, &laid);
            anim::value(
                ui.ctx(),
                base.with("fetched"),
                f32::from(u8::from(self.fetched)),
                Kind::Nav,
                190.0,
                Ease::Out,
            )
        } else {
            1.0
        };
        let away = (laid.extent + 12.0) * (1.0 - out);
        let by = match style.side {
            Side::Top => vec2(0.0, -away),
            Side::Bottom => vec2(0.0, away),
            Side::Left => vec2(-away, 0.0),
            Side::Right => vec2(away, 0.0),
        };
        Measured {
            style: style.clone(),
            layout: laid.moved(by),
            pages,
            temporary,
            names,
            start,
            end,
            takes_room: !hides,
            area,
        }
    }

    /// The mouse is at the bar's edge, or still on the bar it fetched.
    fn near_edge(&self, ui: &Ui, area: Rect, laid: &NavLayout) -> bool {
        // a mouse pushed on into Caelestia's bar has left this surface, and still wants the bar
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return false };
        let inward = match laid.side {
            Side::Top => at.y - area.min.y,
            Side::Bottom => area.max.y - at.y,
            Side::Left => at.x - area.min.x,
            Side::Right => area.max.x - at.x,
        };
        let mouse_here = ui.rect_contains_pointer(area.expand(200.0));
        mouse_here && (inward <= FETCH || (self.fetched && laid.dock.expand(16.0).contains(at)))
    }

    /// Draws the bar and gives back what was done with it.
    pub fn show(&mut self, ui: &mut Ui, base: Id, bar: &Measured, shown: &Shown<'_>) -> Vec<NavAct> {
        let mut acts = Vec::new();
        let tokens = Tokens::of(ui.ctx());
        let mut layout = bar.layout.clone();
        if bar.style.island {
            self.grow_island(ui, base, &mut layout);
        }
        // the island's pages come into view as it opens
        let clip = if bar.style.island { layout.bar.expand(60.0) } else { ui.clip_rect() };
        let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        let brush = Brush {
            painter: &painter,
            tokens: &tokens,
            style: &bar.style,
            border_round: crate::window::border_round(),
        };
        brush.bar(&layout);
        // a click between the pills is not a click on the dimmed screen
        let dock = ui.interact(layout.dock, base.with("dock"), Sense::click());
        let inside = if bar.style.island { painter.with_clip_rect(layout.bar) } else { painter.clone() };
        let brush = Brush { painter: &inside, ..brush };

        self.marker(ui, base, bar, &layout, &brush, shown.current);
        self.pages(ui, base, bar, &layout, &brush, shown, &mut acts);
        self.ends(ui, base, bar, &layout, &brush, &mut acts);
        if let Some(rect) = layout.more {
            let response = ui.interact(rect, base.with("more"), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "More pages"));
            brush.button(rect, IconShape::More, response.hovered());
            egui::Popup::menu(&response).show(|ui| {
                for (i, (key, name, _)) in bar.pages.iter().enumerate() {
                    if layout.pill(i).is_none() && menu::item(ui, name).clicked() {
                        acts.push(NavAct::Go(key.clone()));
                    }
                }
            });
        }
        dock.context_menu(|ui| bar_menu(ui, &bar.style, None, shown, &mut acts));

        let over = ui.rect_contains_pointer(layout.dock.expand(if self.opened { 14.0 } else { 0.0 }));
        if bar.style.island && self.opened != (over || shown.menu_open) {
            self.opened = over || shown.menu_open;
            ui.ctx().request_repaint();
        }
        if over && shown.wheel && !shown.menu_open {
            self.wheel(ui, shown, &mut acts);
        }
        if shown.editing {
            self.move_bar(ui, base, bar, &layout, shown, &mut acts);
        } else {
            self.moving = false;
        }
        acts
    }

    fn grow_island(&self, ui: &Ui, base: Id, layout: &mut NavLayout) {
        let glide = |k: &str, to: f32| {
            anim::value(ui.ctx(), base.with(("island", k)), to, Kind::Nav, 240.0, Ease::Move)
        };
        let (min, max) = (layout.bar.min, layout.bar.max);
        layout.bar = if layout.side.lies() {
            Rect::from_min_max(pos2(glide("from", min.x), min.y), pos2(glide("to", max.x), max.y))
        } else {
            Rect::from_min_max(pos2(min.x, glide("from", min.y)), pos2(max.x, glide("to", max.y)))
        };
        layout.dock = layout.dock.union(layout.bar);
    }

    fn marker(
        &self,
        ui: &Ui,
        base: Id,
        bar: &Measured,
        layout: &NavLayout,
        brush: &Brush<'_>,
        current: &str,
    ) {
        let Some(open) = bar.pages.iter().position(|(key, _, _)| key == current) else { return };
        let Some(target) = layout.pill(open) else { return };
        let ids = marker_ids(base);
        let ctx = ui.ctx();
        // it is remembered from the bar's corner, so a bar that slides in brings its marker along
        let origin = layout.bar.min.to_vec2();
        let to = target.translate(-origin);
        let at = match bar.style.motion {
            Motion::Slide | Motion::Stretch => {
                let stretch = bar.style.motion == Motion::Stretch;
                // the end in front leads and the other one catches up
                let glide = |id: Id, to: f32, leads: fn(f32, f32) -> bool| {
                    let was = ctx.data(|d| d.get_temp::<f32>(id.with("to"))).unwrap_or(to);
                    let slow = ctx.data(|d| d.get_temp::<bool>(id.with("slow"))).unwrap_or(false);
                    let slow = if was == to { slow } else { !leads(was, to) };
                    ctx.data_mut(|d| {
                        d.insert_temp(id.with("to"), to);
                        d.insert_temp(id.with("slow"), slow);
                    });
                    let ms = match (stretch, slow) {
                        (false, _) => 230.0,
                        (true, false) => 170.0,
                        (true, true) => 340.0,
                    };
                    anim::value(ctx, id, to, Kind::Nav, ms, Ease::Move)
                };
                let (back, on) = (|was: f32, to: f32| to < was, |was: f32, to: f32| to > was);
                Rect::from_min_max(
                    pos2(glide(ids[0], to.min.x, back), glide(ids[1], to.min.y, back)),
                    pos2(glide(ids[2], to.max.x, on), glide(ids[3], to.max.y, on)),
                )
            }
            Motion::Fade | Motion::None => to,
        };
        let strength = if bar.style.motion == Motion::Fade {
            anim::value_from(ctx, ids[4].with(current), 0.0, 1.0, Kind::Nav, 200.0, Ease::Out)
        } else {
            1.0
        };
        if at.is_positive() {
            brush.marker(layout, at.translate(origin), strength);
        }
        if bar.style.motion == Motion::Fade {
            for (key, _, _) in bar.pages.iter().filter(|(key, _, _)| key != current) {
                anim::forget(ctx, ids[4].with(key.as_str()));
            }
        }
    }

    fn pages(
        &mut self,
        ui: &mut Ui,
        base: Id,
        bar: &Measured,
        layout: &NavLayout,
        brush: &Brush<'_>,
        shown: &Shown<'_>,
        acts: &mut Vec<NavAct>,
    ) {
        let numbers = paint::numbered(&bar.style, ui.input(|i| i.modifiers.ctrl));
        let mut dragged = None;
        for (i, rect) in &layout.pills {
            let (key, name, tip) = &bar.pages[*i];
            let response = ui.interact(*rect, base.with(("page", key)), Sense::click_and_drag());
            let open = key == shown.current;
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, open, name));
            let hovered = response.hovered() && !shown.editing;
            if hovered && !open {
                brush.hovered(*rect, 1.0);
            }
            let grown = if bar.style.grow {
                let to = f32::from(u8::from(hovered));
                anim::value(ui.ctx(), base.with(("grown", key)), to, Kind::Nav, 120.0, Ease::Out)
            } else {
                0.0
            };
            let last = bar.temporary && *i + 1 == bar.pages.len();
            let number = shown.pages.iter().position(|(k, _, _)| k == key).map(|n| n + 1).filter(|n| *n <= 9);
            let state = PillState {
                open,
                hovered,
                focused: response.has_focus(),
                grown,
                number: number.filter(|_| numbers),
                strength: if self.drag == Some(*i) { 0.35 } else { 1.0 },
            };
            brush.page(*rect, key, &bar.names[*i], layout.shows, state);

            let named = match layout.shows {
                Shows::Names | Shows::Both => true,
                Shows::Icons => false,
                Shows::Open => open,
            };
            let tip = match (named, tip.is_empty()) {
                (true, _) => tip.clone(),
                (false, true) => name.clone(),
                (false, false) => format!("{name}   ·   {tip}"),
            };
            let response = if tip.is_empty() { response } else { response.on_hover_text(tip) };
            if hovered {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if shown.editing {
                continue;
            }
            if response.clicked() {
                acts.push(NavAct::Go(key.clone()));
            }
            if response.clicked_by(PointerButton::Middle) {
                acts.push(NavAct::Panel(key.clone()));
            }
            if response.drag_started_by(PointerButton::Primary) && !last && !bar.style.island {
                self.drag = Some(*i);
            }
            if self.drag == Some(*i) {
                dragged = Some((response.clone(), *i));
            }
            response.context_menu(|ui| bar_menu(ui, &bar.style, Some(key), shown, acts));
        }
        match dragged {
            Some((response, i)) => self.drop_page(ui, bar, layout, brush, &response, i, acts),
            None => self.drag = None,
        }
    }

    /// A page follows the mouse, a line shows where it goes, and letting go puts it there.
    fn drop_page(
        &mut self,
        ui: &Ui,
        bar: &Measured,
        layout: &NavLayout,
        brush: &Brush<'_>,
        response: &egui::Response,
        from: usize,
        acts: &mut Vec<NavAct>,
    ) {
        let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let lies = layout.side.lies();
        let before = |r: &Rect| if lies { at.x > r.center().x } else { at.y > r.center().y };
        let real: Vec<&(usize, Rect)> =
            layout.pills.iter().filter(|(i, _)| !(bar.temporary && *i + 1 == bar.pages.len())).collect();
        let place = real.iter().filter(|(_, r)| before(r)).count();
        if response.dragged() {
            if let Some(rect) = layout.pill(from) {
                let by =
                    if lies { vec2(at.x - rect.center().x, 0.0) } else { vec2(0.0, at.y - rect.center().y) };
                let (key, _, _) = &bar.pages[from];
                brush.hovered(rect.translate(by), 1.0);
                brush.page(rect.translate(by), key, &bar.names[from], layout.shows, PillState::plain(false));
            }
            let half = bar.style.spacing / 2.0;
            let line = match (real.get(place), real.last()) {
                (Some((_, r)), _) if lies => {
                    [r.left_top() - vec2(half, 0.0), r.left_bottom() - vec2(half, 0.0)]
                }
                (Some((_, r)), _) => [r.left_top() - vec2(0.0, half), r.right_top() - vec2(0.0, half)],
                (None, Some((_, r))) if lies => {
                    [r.right_top() + vec2(half, 0.0), r.right_bottom() + vec2(half, 0.0)]
                }
                (None, Some((_, r))) => {
                    [r.left_bottom() + vec2(0.0, half), r.right_bottom() + vec2(0.0, half)]
                }
                (None, None) => return,
            };
            brush.painter.line_segment(line, Stroke::new(2.0, brush.tokens.p.primary));
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if response.drag_stopped() {
            self.drag = None;
            // the pages behind ⋯ stay where they are: only the order of the ones on the bar is known
            let target = real.get(place).map(|(i, _)| *i);
            let count = bar.pages.len() - usize::from(bar.temporary);
            let mut order: Vec<String> = bar.pages[..count].iter().map(|(k, _, _)| k.clone()).collect();
            let moved = order.remove(from);
            let to = match target {
                Some(t) if t > from => t - 1,
                Some(t) => t,
                None => real.last().map_or(order.len(), |(i, _)| if *i >= from { *i } else { i + 1 }),
            };
            order.insert(to.min(order.len()), moved);
            if to != from {
                acts.push(NavAct::Order(order));
            }
        }
    }

    fn ends(
        &self,
        ui: &mut Ui,
        base: Id,
        bar: &Measured,
        layout: &NavLayout,
        brush: &Brush<'_>,
        acts: &mut Vec<NavAct>,
    ) {
        let pieces = bar.start.iter().zip(&layout.start).chain(bar.end.iter().zip(&layout.end));
        for (piece, rect) in pieces {
            let (icon, name, act) = match piece.extra {
                Extra::Search => (IconShape::Search, "Search everything", NavAct::Search),
                Extra::Edit => (IconShape::Edit, "Edit the layout", NavAct::Edit),
                Extra::Close => (IconShape::Close, "Hide (Esc)", NavAct::Close),
                Extra::Logo => {
                    brush.logo(*rect);
                    continue;
                }
                _ => {
                    if let Some(words) = &piece.words {
                        brush.extra_words(*rect, words);
                    }
                    continue;
                }
            };
            let response = ui.interact(*rect, base.with(("extra", piece.extra.key())), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            brush.button(*rect, icon, response.hovered());
            if response.on_hover_text(name).clicked() {
                acts.push(act);
            }
        }
    }

    /// The wheel over the bar goes from page to page.
    fn wheel(&mut self, ui: &Ui, shown: &Shown<'_>, acts: &mut Vec<NavAct>) {
        let turned: f32 = ui.input(|i| {
            let steps = i.events.iter().filter_map(|e| match e {
                egui::Event::MouseWheel { unit, delta, modifiers, .. } if !modifiers.ctrl => {
                    let d = if delta.y == 0.0 { delta.x } else { delta.y };
                    Some(if *unit == egui::MouseWheelUnit::Point { d } else { d.signum() * WHEEL_STEP })
                }
                _ => None,
            });
            steps.sum()
        });
        if turned == 0.0 {
            return;
        }
        if turned.signum() != self.wheel.signum() {
            self.wheel = 0.0;
        }
        self.wheel += turned;
        if self.wheel.abs() >= WHEEL_STEP {
            let by = if self.wheel < 0.0 { 1 } else { -1 };
            self.wheel = 0.0;
            // a wheel stops at the ends, or a quick turn would run in circles
            let at = shown.pages.iter().position(|(key, _, _)| key == shown.current);
            let next = at.and_then(|i| i.checked_add_signed(by)).and_then(|i| shown.pages.get(i));
            if let Some((key, _, _)) = next {
                acts.push(NavAct::Go(key.clone()));
            }
        }
    }

    /// In edit mode the bar can be dragged to another edge.
    fn move_bar(
        &mut self,
        ui: &mut Ui,
        base: Id,
        bar: &Measured,
        layout: &NavLayout,
        shown: &Shown<'_>,
        acts: &mut Vec<NavAct>,
    ) {
        let tokens = Tokens::of(ui.ctx());
        let response = ui.interact(layout.dock, base.with("move"), Sense::click_and_drag());
        response.context_menu(|ui| bar_menu(ui, &bar.style, None, shown, acts));
        let dash = Stroke::new(1.0, tokens.p.primary);
        ui.painter().rect_stroke(
            layout.dock.expand(3.0),
            tokens.p.chip(6.0),
            dash,
            egui::StrokeKind::Outside,
        );
        let response = response.on_hover_text("Drag it to another edge · right-click for more");
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        self.moving = response.dragged();
        if (response.dragged() || response.drag_stopped())
            && let Some(at) = response.interact_pointer_pos()
        {
            let area = bar.area;
            let far = [
                (Side::Top, (at.y - area.min.y) / area.height()),
                (Side::Bottom, (area.max.y - at.y) / area.height()),
                (Side::Left, (at.x - area.min.x) / area.width()),
                (Side::Right, (area.max.x - at.x) / area.width()),
            ];
            let (side, _) = far.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or(far[0]);
            let strip = match side {
                Side::Top => Rect::from_min_max(area.min, pos2(area.max.x, area.min.y + 56.0)),
                Side::Bottom => Rect::from_min_max(pos2(area.min.x, area.max.y - 56.0), area.max),
                Side::Left => Rect::from_min_max(area.min, pos2(area.min.x + 56.0, area.max.y)),
                Side::Right => Rect::from_min_max(pos2(area.max.x - 56.0, area.min.y), area.max),
            };
            if response.dragged() {
                ui.painter().rect_filled(strip, 0.0, crate::theme::alpha(tokens.p.primary, 0.22));
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else if side != bar.style.side {
                acts.push(NavAct::Style(Map::from_iter([("edge".to_owned(), json!(side.key()))])));
            }
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some() || self.moving
    }
}

/// Ctrl+Tab and Ctrl+Shift+Tab: the page after or before `current`, around the ends.
pub fn stepped(ui: &Ui, pages: &[(String, String, String)], current: &str) -> Option<String> {
    let by: isize = ui.input_mut(|i| {
        if i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) {
            -1
        } else if i.consume_key(Modifiers::CTRL, Key::Tab) {
            1
        } else {
            0
        }
    });
    if by == 0 || pages.is_empty() {
        return None;
    }
    let count = pages.len() as isize;
    let next = match pages.iter().position(|(key, _, _)| key == current) {
        Some(i) => (i as isize + by).rem_euclid(count),
        None if by > 0 => 0,
        None => count - 1,
    };
    Some(pages[next as usize].0.clone())
}

/// The right-click menu of the bar, and of `page` when that is what was clicked.
fn bar_menu(ui: &mut Ui, style: &NavStyle, page: Option<&String>, shown: &Shown<'_>, acts: &mut Vec<NavAct>) {
    let set = |key: &str, value: &str| {
        NavAct::Style(Map::from_iter([(key.to_owned(), Value::String(value.to_owned()))]))
    };
    let now = preset_of(style);
    menu::submenu(ui, "Style", |ui| {
        for (key, name) in presets() {
            let mut on = now == Some(key);
            if menu::check_item(ui, name, &mut on).clicked()
                && let Some(style) = preset(key)
            {
                acts.push(NavAct::Style(style.to_map()));
            }
        }
    });
    menu::submenu(ui, "Show", |ui| {
        for (shows, name) in [
            (Shows::Names, "Names"),
            (Shows::Icons, "Icons"),
            (Shows::Both, "Icons and names"),
            (Shows::Open, "Icons, and the open page's name"),
        ] {
            let mut on = style.shows == shows;
            if menu::check_item(ui, name, &mut on).clicked() {
                acts.push(set("shows", shows.key()));
            }
        }
    });
    menu::submenu(ui, "Move to", |ui| {
        for (side, name) in
            [(Side::Top, "Top"), (Side::Bottom, "Bottom"), (Side::Left, "Left"), (Side::Right, "Right")]
        {
            let mut on = style.side == side;
            if menu::check_item(ui, name, &mut on).clicked() {
                acts.push(set("edge", side.key()));
            }
        }
    });
    if let Some(key) = page {
        menu::separator(ui);
        let listed = shown.pages.iter().any(|(k, _, _)| k == key);
        let mut starts = shown.start_page == key.as_str();
        if menu::check_item(ui, "Open Luminescent on this page", &mut starts).clicked() {
            acts.push(NavAct::StartOn(if starts { key.clone() } else { "dashboard".to_owned() }));
        }
        if key == shown.current && !pages::is_full(key) {
            menu::submenu(ui, "Size of this page", |ui| {
                let mut same = shown.page_size.is_none();
                if menu::check_item(ui, "Like the setting", &mut same).clicked() {
                    acts.push(NavAct::PageSize(key.clone(), None));
                }
                for (size, name, label) in PAGE_SIZES {
                    let mut on = shown.page_size == Some(*size);
                    if menu::check_item(ui, label, &mut on).clicked() {
                        acts.push(NavAct::PageSize(key.clone(), Some(name)));
                    }
                }
            });
        }
        let order = || shown.pages.iter().map(|(k, _, _)| k.clone());
        if !listed && menu::item(ui, "Keep it on the bar").clicked() {
            acts.push(NavAct::Order(order().chain([key.clone()]).collect()));
        }
        if listed
            && !pages::REQUIRED_PAGES.contains(&key.as_str())
            && menu::item(ui, "Hide this page").clicked()
        {
            acts.push(NavAct::Order(order().filter(|k| k != key).collect()));
        }
    }
    menu::separator(ui);
    if menu::item(ui, "Edit the bar…").clicked() {
        acts.push(NavAct::Settings);
    }
}

/// A picture of a bar in `area`, for the settings and the ready-made styles: it takes no clicks.
pub fn picture(
    painter: &egui::Painter,
    area: Rect,
    style: &NavStyle,
    tokens: &Tokens,
    page_keys: &[String],
    open: usize,
    data: &ChromeData,
) {
    let painter = painter.with_clip_rect(area.intersect(painter.clip_rect()));
    let only = [page_keys.get(open).cloned().unwrap_or_default()];
    let (page_keys, open) = if style.island { (only.as_slice(), 0) } else { (page_keys, open) };
    let names: Vec<_> = page_keys
        .iter()
        .map(|key| paint::words(&painter, tokens, style, pages::title(key).unwrap_or(key)))
        .collect();
    let pieces = |list: &[Extra]| -> Vec<Piece> {
        list.iter().filter_map(|e| piece(&painter, tokens, style, *e, data)).collect()
    };
    let (start, end) = (pieces(&style.start), pieces(&style.end));
    let sizes = Sizes {
        names: names.iter().map(|g| g.size()).collect(),
        icon: paint::icon_size(tokens, style),
        start: start.iter().map(|p| p.size).collect(),
        end: end.iter().map(|p| p.size).collect(),
    };
    let laid = layout(style, area, &sizes, Some(open), (0.0, 0.0));
    let brush = Brush { painter: &painter, tokens, style, border_round: None };
    brush.bar(&laid);
    if let Some(rect) = laid.pill(open) {
        brush.marker(&laid, rect, 1.0);
    }
    for (i, rect) in &laid.pills {
        let state = PillState {
            number: (paint::numbered(style, false) && *i < 9).then_some(i + 1),
            ..PillState::plain(*i == open)
        };
        brush.page(*rect, &page_keys[*i], &names[*i], laid.shows, state);
    }
    for (piece, rect) in start.iter().zip(&laid.start).chain(end.iter().zip(&laid.end)) {
        match (piece.extra, &piece.words) {
            (Extra::Logo, _) => brush.logo(*rect),
            (_, Some(words)) => brush.extra_words(*rect, words),
            (Extra::Search, _) => brush.button(*rect, IconShape::Search, false),
            (Extra::Edit, _) => brush.button(*rect, IconShape::Edit, false),
            _ => brush.button(*rect, IconShape::Close, false),
        }
    }
    if let Some(rect) = laid.more {
        brush.button(rect, IconShape::More, false);
    }
}
