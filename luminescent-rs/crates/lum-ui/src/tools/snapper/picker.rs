//! The snapper's picker: small pictures of the layouts on the screen the window is on. Pointing at a part shows where
//! the window would go, a click puts it there. It is drawn over the frozen screens, like the colour picker.

use std::time::Instant;

use egui::{
    Color32, Context, CursorIcon, Id, Key, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use lum_platform::snap::{Area, Window};
use lum_screen::snap::{self, Fractions, Gaps};

use crate::fonts::Weight;
use crate::theme::{Tokens, alpha};
use crate::tools::frozen::{self, FrozenScreens, Grabbed, ScreenCx};
use crate::tools::hint_bar;

const THUMB: egui::Vec2 = vec2(148.0, 84.0);
const SPACE: f32 = 16.0;
const COLUMNS: usize = 4;
const PAD: f32 = 20.0;

/// A part of a layout a window can go to.
struct Zone {
    /// Which picture it is in.
    layout: usize,
    label: String,
    at: Fractions,
}

pub enum Outcome {
    Open,
    Chosen(Area),
    Cancelled,
}

pub struct Picker {
    screens: FrozenScreens,
    window: Window,
    gaps: Gaps,
    zones: Vec<Zone>,
    layouts: usize,
    /// The part the mouse or the arrow keys are on.
    chosen: Option<usize>,
}

impl Picker {
    pub fn new(
        ctx: &Context,
        got: &Grabbed,
        window: Window,
        gaps: Gaps,
        custom: &[(String, Fractions)],
    ) -> Picker {
        let mut zones = Vec::new();
        for (layout, spots) in snap::LAYOUTS.iter().enumerate() {
            for spot in *spots {
                let (Some(label), Some(at)) = (snap::label(spot), snap::fractions(spot)) else { continue };
                zones.push(Zone { layout, label: label.to_owned(), at });
            }
        }
        for (n, (name, at)) in custom.iter().enumerate() {
            zones.push(Zone { layout: snap::LAYOUTS.len() + n, label: name.clone(), at: *at });
        }
        let screens = FrozenScreens::new(ctx, frozen::SNAPPER, got, Instant::now());
        let layouts = snap::LAYOUTS.len() + custom.len();
        Picker { screens, window, gaps, zones, layouts, chosen: None }
    }

    pub fn window(&self) -> &Window {
        &self.window
    }

    /// The screen the window is on, among the frozen ones.
    fn home(&self) -> usize {
        let (x, y, w, h) = self.window.area;
        let middle = pos2((x + w / 2) as f32, (y + h / 2) as f32);
        self.screens.shots().iter().position(|s| s.screen.rect.contains(middle)).unwrap_or(0)
    }

    pub fn show(&mut self, ctx: &Context) -> Outcome {
        if self.screens.superseded(ctx) {
            return Outcome::Cancelled;
        }
        let home = self.home();
        let mut outcome = Outcome::Open;
        let Picker { screens, window, gaps, zones, layouts, chosen } = self;
        screens.show(ctx, |ui, cx, _response| {
            ui.painter().rect_filled(cx.area, 0.0, Color32::from_black_alpha(90));
            if ui.input(|i| i.pointer.secondary_pressed())
                || (cx.has_keys && ui.input(|i| i.key_pressed(Key::Escape)))
            {
                outcome = Outcome::Cancelled;
            }
            if cx.has_keys {
                *chosen = moved(ui, *chosen, zones.len());
                if let Some(n) = chosen.filter(|_| ui.input(|i| i.key_pressed(Key::Enter))) {
                    outcome = Outcome::Chosen(snap::rect_in(window.area, zones[n].at, *gaps));
                }
            }
            if cx.index != home {
                return;
            }
            if let Some(zone) = chosen.and_then(|n| zones.get(n)) {
                paint_preview(ui, cx, snap::rect_in(window.area, zone.at, *gaps));
            }
            if let Some(n) = card(ui, cx, zones, *layouts, chosen) {
                outcome = Outcome::Chosen(snap::rect_in(window.area, zones[n].at, *gaps));
            }
            let keys = [
                ("Click", "puts the window there"),
                ("Arrows", "choose"),
                ("Enter", "takes it"),
                ("Esc", "closes"),
            ];
            hint_bar::show(ui, cx.area, cx.area.min.y + hint_bar::TOP, &keys);
        });
        outcome
    }
}

/// The arrow keys walk through the parts in the order they are drawn.
fn moved(ui: &Ui, chosen: Option<usize>, all: usize) -> Option<usize> {
    let (on, back) = ui.input(|i| {
        let pressed = |keys: [Key; 2]| keys.iter().any(|k| i.key_pressed(*k));
        (pressed([Key::ArrowRight, Key::ArrowDown]), pressed([Key::ArrowLeft, Key::ArrowUp]))
    });
    match chosen {
        _ if all == 0 => None,
        None if on || back => Some(0),
        Some(n) if on => Some((n + 1) % all),
        Some(n) if back => Some((n + all - 1) % all),
        _ => chosen,
    }
}

/// Where the window would go, on the screen itself.
fn paint_preview(ui: &Ui, cx: &ScreenCx<'_>, (x, y, w, h): Area) {
    let tokens = Tokens::of(ui.ctx());
    let origin = cx.shot.screen.rect.min;
    let k = cx.area.width() / cx.shot.screen.rect.width().max(1.0);
    let at = cx.area.min + (vec2(x as f32, y as f32) - origin.to_vec2()) * k;
    let rect = Rect::from_min_size(at, vec2(w as f32, h as f32) * k);
    let line = Stroke::new(2.0, tokens.p.primary);
    ui.painter().rect(rect, tokens.r(), alpha(tokens.p.primary, 0.22), line, StrokeKind::Inside);
}

/// The card with the layouts; gives back the part that was clicked.
fn card(
    ui: &Ui,
    cx: &ScreenCx<'_>,
    zones: &[Zone],
    layouts: usize,
    chosen: &mut Option<usize>,
) -> Option<usize> {
    let tokens = Tokens::of(ui.ctx());
    let p = &tokens.p;
    let rows = layouts.div_ceil(COLUMNS);
    let foot = 30.0;
    let size = vec2(
        COLUMNS as f32 * (THUMB.x + SPACE) - SPACE + PAD * 2.0,
        rows as f32 * (THUMB.y + SPACE) - SPACE + PAD * 2.0 + foot,
    );
    let card = Rect::from_center_size(cx.area.center().round(), size);
    let edge = Stroke::new(1.0, p.border);
    ui.painter().rect(card, tokens.r(), p.bg_base, edge, StrokeKind::Inside);
    let mut clicked = None;
    for (n, zone) in zones.iter().enumerate() {
        let place = vec2((zone.layout % COLUMNS) as f32, (zone.layout / COLUMNS) as f32);
        let thumb =
            Rect::from_min_size(card.min + vec2(PAD, PAD) + place * (THUMB + vec2(SPACE, SPACE)), THUMB);
        let (x, y, w, h) = zone.at;
        let part = Rect::from_min_size(
            thumb.min + vec2(x as f32, y as f32) * THUMB,
            vec2(w as f32, h as f32) * THUMB,
        );
        let alone = zones.iter().filter(|z| z.layout == zone.layout).count() == 1;
        if alone && w * h < 1.0 {
            // one that does not fill its picture shows the screen it is on
            ui.painter().rect_stroke(thumb, 6.0, edge, StrokeKind::Inside);
        }
        let response = ui.interact(part, Id::unique(("lum-snap-zone", n)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &zone.label));
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            // a mouse that rests on a part does not hold on to it when the arrows are used
            if chosen.is_none() || ui.input(|i| i.pointer.is_moving()) {
                *chosen = Some(n);
            }
        }
        if response.clicked() {
            clicked = Some(n);
        }
        let on = *chosen == Some(n);
        let (fill, line) = if on { (p.primary, p.primary) } else { (p.bg_card, p.border) };
        ui.painter().rect(part.shrink(2.0), 5.0, fill, Stroke::new(1.0, line), StrokeKind::Inside);
    }
    let said = chosen.and_then(|n| zones.get(n)).map_or("Where should the window go?", |z| z.label.as_str());
    ui.painter().text(
        pos2(card.center().x, card.max.y - PAD - 4.0),
        egui::Align2::CENTER_CENTER,
        said,
        tokens.font(13.0, Weight::Medium, false),
        p.text_primary,
    );
    clicked
}
