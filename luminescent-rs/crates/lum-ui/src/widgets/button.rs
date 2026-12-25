//! Buttons in the stylesheet's variants (`QPushButton[variant=...]`) and the round icon button.

use egui::{Color32, Response, Sense, Stroke, StrokeKind, Ui, Vec2, Widget, pos2, vec2};

use super::choice::chevron;
use super::focus;
use super::icons::IconShape;
use crate::fonts::Weight;
use crate::paint;
use crate::theme::{Role, Tokens, alpha};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Variant {
    /// A card-coloured button with a border.
    #[default]
    Normal,
    /// The accent fill: the main action of a dialog or page.
    Primary,
    /// No fill until hovered; secondary text.
    Ghost,
    /// A border and no fill.
    Outline,
    /// Red text, a red wash when hovered.
    Danger,
    /// Round ends, a little bigger: the overlay's dock and toolbars.
    Pill,
    /// A pill in the accent colour.
    PillAccent,
}

#[derive(Debug, Clone)]
#[must_use = "add it with ui.add(...)"]
pub struct Button {
    text: String,
    variant: Variant,
    checked: bool,
    min_width: f32,
    menu: bool,
    name: Option<String>,
}

/// The room of a menu button's arrow, with the gap before it.
const ARROW: f32 = 16.0;

impl Button {
    pub fn new(text: impl Into<String>) -> Button {
        Button {
            text: text.into(),
            variant: Variant::Normal,
            checked: false,
            min_width: 0.0,
            menu: false,
            name: None,
        }
    }

    pub fn primary(text: impl Into<String>) -> Button {
        Button::new(text).variant(Variant::Primary)
    }

    pub fn ghost(text: impl Into<String>) -> Button {
        Button::new(text).variant(Variant::Ghost)
    }

    pub fn danger(text: impl Into<String>) -> Button {
        Button::new(text).variant(Variant::Danger)
    }

    pub fn variant(mut self, variant: Variant) -> Button {
        self.variant = variant;
        self
    }

    /// Shown pressed in, like a checkable QPushButton that is on.
    pub fn checked(mut self, checked: bool) -> Button {
        self.checked = checked;
        self
    }

    pub fn min_width(mut self, width: f32) -> Button {
        self.min_width = width;
        self
    }

    /// A button that opens a menu: the arrow of a drop-down box after its text.
    pub fn menu(mut self) -> Button {
        self.menu = true;
        self
    }

    /// What a screen reader calls a button with only an arrow.
    pub fn name(mut self, name: impl Into<String>) -> Button {
        self.name = Some(name.into());
        self
    }

    fn padding(&self) -> Vec2 {
        match self.variant {
            Variant::Pill | Variant::PillAccent => vec2(18.0, 7.0),
            Variant::Primary => vec2(14.0, 6.0),
            _ => vec2(12.0, 6.0),
        }
    }

    fn size_around(&self, text: Vec2, density: f32) -> Vec2 {
        let least = if matches!(self.variant, Variant::Pill | Variant::PillAccent) { 32.0 } else { 30.0 };
        let least = (least * density).round();
        let padding = self.padding() * vec2(1.0, density);
        // without a word there is only the arrow
        let arrow = match (self.menu, self.text.is_empty()) {
            (false, _) => 0.0,
            (true, true) => 8.0,
            (true, false) => ARROW,
        };
        vec2(
            (text.x + arrow + 2.0 * padding.x + 2.0).max(self.min_width),
            (text.y + 2.0 * padding.y + 2.0).max(least),
        )
    }

    /// How big it will be, for placing it by hand.
    pub fn size(&self, ui: &Ui) -> Vec2 {
        let tokens = Tokens::of(ui.ctx());
        let font = tokens.font(13.0, Weight::Medium, false);
        let words = ui.painter().layout_no_wrap(self.text.clone(), font, Color32::PLACEHOLDER).size();
        self.size_around(words, tokens.density)
    }
}

enum Fill {
    None,
    Role(Role, f32),
    Colour(Color32),
}

/// Background, border and text colour of a button in one state, as the stylesheet gives them.
fn look(
    t: &Tokens,
    variant: Variant,
    checked: bool,
    enabled: bool,
    hovered: bool,
) -> (Fill, Color32, Color32) {
    let p = &t.p;
    let clear = Color32::TRANSPARENT;
    if !enabled {
        return match variant {
            Variant::Primary | Variant::PillAccent => {
                (Fill::Colour(alpha(p.primary, 0.28)), clear, alpha(p.on_primary, 0.55))
            }
            Variant::Ghost | Variant::Outline => (
                Fill::None,
                if variant == Variant::Outline { p.border } else { clear },
                alpha(p.text_muted, 0.7),
            ),
            Variant::Danger => (Fill::None, clear, alpha(p.danger, 0.4)),
            Variant::Normal | Variant::Pill => (Fill::Role(Role::BgFrame, 1.0), p.border, p.text_muted),
        };
    }
    match variant {
        Variant::Primary | Variant::PillAccent => {
            if hovered {
                (Fill::Role(Role::PrimaryHover, 1.0), p.primary_hover, p.on_primary)
            } else {
                (Fill::Role(Role::Primary, 1.0), p.primary, p.on_primary)
            }
        }
        Variant::Ghost if checked => (Fill::Role(Role::PrimaryMuted, 1.0), clear, p.primary_text),
        Variant::Ghost if hovered => (Fill::Role(Role::BgCardHover, 1.0), clear, p.text_primary),
        Variant::Ghost => (Fill::None, clear, p.text_secondary),
        Variant::Outline if hovered => (Fill::Role(Role::BgCardHover, 1.0), p.border, p.text_primary),
        Variant::Outline => (Fill::None, p.border, p.text_primary),
        Variant::Danger if hovered => (Fill::Colour(alpha(p.danger, 0.12)), clear, p.danger),
        Variant::Danger => (Fill::None, clear, p.danger),
        Variant::Normal | Variant::Pill if checked => {
            (Fill::Role(Role::PrimaryMuted, 1.0), p.primary, p.text_primary)
        }
        Variant::Normal | Variant::Pill if hovered => {
            (Fill::Role(Role::BgCardHover, 1.0), p.border, p.text_primary)
        }
        Variant::Normal | Variant::Pill => (Fill::Role(Role::BgCard, 1.0), p.border, p.text_primary),
    }
}

/// The line round a button is as thick as the theme says, unless it says something: that one is on.
fn paint_body(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    fill: Fill,
    border: Color32,
    tokens: &Tokens,
) {
    match fill {
        Fill::None => {}
        Fill::Role(role, a) => paint::fill(painter, rect, radius, tokens, role, a),
        Fill::Colour(c) => {
            painter.rect_filled(rect, radius, c);
        }
    }
    if border.a() > 0 {
        let width = if border == tokens.p.border { tokens.p.style.border_width } else { 1.0 };
        painter.rect_stroke(rect, radius, Stroke::new(width, border), StrokeKind::Inside);
    }
}

/// The body of a button on its way between how it is and how it is under the mouse, a little darker while it is
/// pressed. Gives back the colour of what is written on it and how far that moves down.
fn paint_state(
    ui: &Ui,
    response: &Response,
    rect: egui::Rect,
    radius: f32,
    of: impl Fn(bool) -> (Fill, Color32, Color32),
    tokens: &Tokens,
) -> (Color32, f32) {
    let enabled = ui.is_enabled();
    let t = crate::anim::hover(ui.ctx(), response.id, response.hovered() && enabled);
    let (idle, over) = (of(false), of(true));
    if t < 1.0 {
        paint_body(ui.painter(), rect, radius, idle.0, idle.1, tokens);
    }
    if t > 0.0 {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(t);
        paint_body(&painter, rect, radius, over.0, over.1, tokens);
    }
    let pressed = enabled && response.is_pointer_button_down_on();
    if pressed {
        ui.painter().rect_filled(rect, radius, Color32::from_black_alpha(26));
    }
    let ink = match t {
        0.0 => idle.2,
        1.0 => over.2,
        t => crate::theme::mix(idle.2, over.2, t),
    };
    (ink, if pressed { 1.0 } else { 0.0 })
}

impl Widget for Button {
    fn ui(self, ui: &mut Ui) -> Response {
        let tokens = Tokens::of(ui.ctx());
        let pill = matches!(self.variant, Variant::Pill | Variant::PillAccent);
        let font = tokens.font(13.0, Weight::Medium, false);
        let galley = ui.painter().layout_no_wrap(self.text.clone(), font, Color32::PLACEHOLDER);
        let (rect, response) =
            ui.allocate_exact_size(self.size_around(galley.size(), tokens.density), Sense::click());
        if ui.is_rect_visible(rect) {
            let enabled = ui.is_enabled();
            let height = rect.height();
            let radius = if pill { tokens.p.pill(height / 2.0) } else { tokens.button_radius(height) };
            let of = |over| look(&tokens, self.variant, self.checked, enabled, over);
            let (text, down) = paint_state(ui, &response, rect, radius, of, &tokens);
            let words = galley.size().x;
            let arrow = if self.menu && words > 0.0 { ARROW } else { 0.0 };
            let at = rect.center() - vec2(words + arrow, galley.size().y) / 2.0 + vec2(0.0, down);
            ui.painter().galley(at, galley, text);
            if self.menu {
                let x = if words > 0.0 { at.x + words + ARROW - 4.0 } else { rect.center().x };
                chevron(ui.painter(), pos2(x, rect.center().y + 0.5 + down), vec2(8.0, 5.0), false, text);
            }
            focus::ring(ui, &response, rect, radius, &tokens);
        }
        if response.hovered() && ui.is_enabled() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let (enabled, checked, text) = (ui.is_enabled(), self.checked, self.name.unwrap_or(self.text));
        response.widget_info(|| {
            if checked {
                egui::WidgetInfo::selected(egui::Role::Button, enabled, true, &text)
            } else {
                egui::WidgetInfo::labeled(egui::Role::Button, enabled, &text)
            }
        });
        response
    }
}

/// A button with a second half that opens a menu: one outline around both and a line between them.
#[derive(Debug, Clone)]
#[must_use = "draw it with show(ui)"]
pub struct SplitButton {
    text: String,
    variant: Variant,
    min_width: f32,
    /// What a screen reader calls the half with the arrow.
    more: String,
}

impl SplitButton {
    pub fn new(text: impl Into<String>, more: impl Into<String>) -> SplitButton {
        SplitButton { text: text.into(), variant: Variant::Normal, min_width: 0.0, more: more.into() }
    }

    pub fn variant(mut self, variant: Variant) -> SplitButton {
        self.variant = variant;
        self
    }

    /// Of both halves together.
    pub fn min_width(mut self, width: f32) -> SplitButton {
        self.min_width = width;
        self
    }

    /// Gives back the main half and the one with the arrow.
    pub fn show(self, ui: &mut Ui) -> (Response, Response) {
        const HALF: f32 = 26.0;
        let tokens = Tokens::of(ui.ctx());
        let main = Button::new(&self.text).variant(self.variant).min_width(self.min_width - HALF);
        let first = main.size(ui);
        let (rect, whole) = ui.allocate_exact_size(first + vec2(HALF, 0.0), Sense::hover());
        let left = egui::Rect::from_min_size(rect.min, first);
        let right = egui::Rect::from_min_max(left.right_top(), rect.max);
        let run = ui.interact(left, whole.id.with("run"), Sense::click());
        let open = ui.interact(right, whole.id.with("open"), Sense::click());
        let enabled = ui.is_enabled();
        if ui.is_rect_visible(rect) {
            let radius = tokens.button_radius(rect.height());
            let (fill, border, text) = look(&tokens, self.variant, false, enabled, false);
            // a ghost has no outline of its own, and without one nothing holds the halves together
            let border = if border.a() > 0 { border } else { tokens.p.border };
            paint_body(ui.painter(), rect, radius, fill, border, &tokens);
            for (half, response) in [(left, &run), (right, &open)] {
                if response.hovered() && enabled {
                    let (fill, _, _) = look(&tokens, self.variant, false, true, true);
                    let clipped = ui.painter().with_clip_rect(half.intersect(ui.clip_rect()));
                    match fill {
                        Fill::Role(role, a) => {
                            paint::fill(&clipped, rect.shrink(1.0), radius, &tokens, role, a)
                        }
                        Fill::Colour(c) => {
                            clipped.rect_filled(rect.shrink(1.0), radius, c);
                        }
                        Fill::None => {}
                    }
                }
            }
            let painter = ui.painter();
            painter.vline(right.min.x, rect.y_range().shrink(1.0), Stroke::new(1.0, border));
            let font = tokens.font(13.0, Weight::Medium, false);
            painter.text(left.center(), egui::Align2::CENTER_CENTER, &self.text, font, text);
            chevron(painter, right.center() + vec2(0.0, 0.5), vec2(8.0, 5.0), false, text);
            focus::ring(ui, &run, left, radius, &tokens);
            focus::ring(ui, &open, right, radius, &tokens);
        }
        if (run.hovered() || open.hovered()) && enabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        run.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &self.text));
        open.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &self.more));
        (run, open)
    }
}

/// A round button with a glyph (✕, ⋯, ↻), like `icon_button`: round, so the hover highlight is a circle and
/// not a box poking into a rounded corner.
#[derive(Debug, Clone)]
#[must_use = "add it with ui.add(...)"]
pub struct IconButton {
    glyph: String,
    size: f32,
    font_px: f32,
    ghost: bool,
    checked: bool,
    tooltip: Option<String>,
    shape: Option<IconShape>,
}

impl IconButton {
    pub fn new(glyph: impl Into<String>) -> IconButton {
        IconButton {
            glyph: glyph.into(),
            size: 26.0,
            font_px: 13.0,
            ghost: false,
            checked: false,
            tooltip: None,
            shape: None,
        }
        .drawn()
    }

    /// Symbols are painted as icons, exactly in the middle of the button.
    fn drawn(mut self) -> IconButton {
        self.shape = IconShape::of_symbol(&self.glyph);
        self
    }

    /// A button with a drawn icon, for the glyphs no font has. Give it a tooltip: that is its name.
    pub fn shape(shape: IconShape) -> IconButton {
        IconButton { shape: Some(shape), ..IconButton::new("") }
    }

    /// The ✕ in panel and dialog headers.
    pub fn close() -> IconButton {
        IconButton::new("✕").font_px(11.0).ghost().tooltip("Close")
    }

    pub fn size(mut self, size: f32) -> IconButton {
        self.size = size;
        self
    }

    pub fn font_px(mut self, px: f32) -> IconButton {
        self.font_px = px;
        self
    }

    /// Drawn as chosen.
    pub fn checked(mut self, on: bool) -> IconButton {
        self.checked = on;
        self
    }

    pub fn ghost(mut self) -> IconButton {
        self.ghost = true;
        self
    }

    pub fn tooltip(mut self, text: impl Into<String>) -> IconButton {
        self.tooltip = Some(text.into());
        self
    }
}

impl Widget for IconButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let tokens = Tokens::of(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(self.size), Sense::click());
        if ui.is_rect_visible(rect) {
            let variant = if self.ghost { Variant::Ghost } else { Variant::Normal };
            let of = |over| look(&tokens, variant, self.checked, ui.is_enabled(), over);
            let (text, down) = paint_state(ui, &response, rect, tokens.p.pill(self.size / 2.0), of, &tokens);
            let body = rect;
            let rect = rect.translate(vec2(0.0, down));
            if let (Some(shape), true) = (self.shape, self.glyph.is_empty()) {
                shape.paint(ui.painter(), rect, text);
            } else if let Some(shape) = self.shape {
                let side = Vec2::splat(self.font_px * crate::icon_font::SIZE);
                shape.paint_line(ui.painter(), egui::Rect::from_center_size(rect.center(), side), text);
            } else {
                let font = tokens.font(self.font_px, Weight::Regular, false);
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, &self.glyph, font, text);
            }
            focus::ring(ui, &response, body, self.size / 2.0, &tokens);
        }
        if response.hovered() && ui.is_enabled() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let enabled = ui.is_enabled();
        let name = self.tooltip.clone().unwrap_or_else(|| self.glyph.clone());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
        match self.tooltip {
            Some(tip) => response.on_hover_text(tip),
            None => response,
        }
    }
}
