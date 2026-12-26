//! A big warning in the middle of the screen, above everything (`ui/alert.py`): the Automation "Warning on
//! screen" node, and "Show a notification" set to "A warning in the middle". Unlike a card it stays until you
//! click "Got it" (or press Enter, Esc or Space), unless it was given a time to close by itself.
//!
//! A new warning with the same title replaces the old one, so a node that fires every few seconds does not pile
//! them up.

use egui::{
    Align, Area, Color32, Context, Id, Key, Layout, Order, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, ViewportBuilder, ViewportId, pos2, vec2,
};
use lum_platform::desktop::APP_ID;

use crate::anim::{self, Ease, Kind};
use crate::fonts::Weight;
use crate::paint;
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::IconShape;
use crate::window::{Input, Keyboard, Layer, LayerSpec, Screen};

pub const LEVELS: &[(&str, &str)] = &[
    ("warning", "Warning (amber)"),
    ("danger", "Danger (red)"),
    ("info", "Info (theme colour)"),
    ("ok", "Good news (green)"),
];

/// A warning's layer where it is a layer of the desktop (D83): above everything, full-screen apps included, as
/// the warning is meant to be seen.
pub const LAYER: Layer = Layer::Overlay;

/// What a warning asks of the layer-shell host: its box, the mouse on all of it, and the keys once it is clicked
/// or opens (Enter, Esc and Space close it, as they do in its window).
pub fn layer_spec(screen: &Screen, rect: Rect) -> LayerSpec {
    LayerSpec::at(screen, rect, LAYER).keyboard(Keyboard::OnDemand).input(Input::Whole)
}

fn colour(level: &str, tokens: &Tokens) -> Color32 {
    match level {
        "warning" => tokens.p.alarm,
        "danger" => tokens.p.danger,
        "ok" => tokens.p.ok,
        _ => tokens.p.primary,
    }
}

fn icon(level: &str) -> IconShape {
    match level {
        "danger" => IconShape::Stop,
        "info" => IconShape::Info,
        "ok" => IconShape::Done,
        _ => IconShape::Warning,
    }
}

#[derive(Debug, Clone)]
struct Alert {
    serial: u64,
    title: String,
    message: String,
    level: String,
    /// When it closes by itself (`ctx` time), set on its first frame from `seconds`.
    closes_at: Option<f64>,
    seconds: f64,
    /// When it came up (`ctx` time): keys close it only a moment after that.
    since: Option<f64>,
}

#[derive(Debug)]
pub struct Alerts {
    open: Vec<Alert>,
    serial: u64,
    /// The screen they open on (the one with the mouse), in desktop coordinates.
    screen: Option<Rect>,
    /// `general.alert_keys_delay` in seconds: a warning that came up while you were typing took the next space
    /// as "Got it" and was gone before it was read.
    pub keys_after: f64,
}

impl Default for Alerts {
    fn default() -> Alerts {
        Alerts { open: Vec::new(), serial: 0, screen: None, keys_after: 0.8 }
    }
}

fn base_id() -> Id {
    Id::unique("lum-alerts")
}

impl Alerts {
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Shows a warning; one with the same title goes first. `seconds` 0 keeps it until Got it.
    pub fn show_alert(
        &mut self,
        title: &str,
        message: &str,
        level: &str,
        seconds: f64,
        screen: Option<Rect>,
    ) {
        self.open.retain(|a| a.title != title);
        self.serial += 1;
        self.screen = screen.or(self.screen);
        self.open.push(Alert {
            serial: self.serial,
            title: title.to_owned(),
            message: message.chars().take(20_000).collect(),
            level: level.to_owned(),
            closes_at: None,
            seconds,
            since: None,
        });
    }

    /// Takes a warning away without anyone having read it: what put it up is gone.
    pub fn dismiss(&mut self, title: &str) {
        self.open.retain(|a| a.title != title);
    }

    /// Draws the warnings for this frame. Gives back the titles of the ones that closed.
    pub fn show(&mut self, ctx: &Context) -> Vec<String> {
        let mut closed = Vec::new();
        if self.open.is_empty() {
            return closed;
        }
        let base = Tokens::of(ctx);
        // Themes → Settings… → Warnings on screen
        let tokens = base.for_section("alerts").unwrap_or_else(|| (*base).clone());
        let screen = self.screen.unwrap_or_else(|| crate::window::fallback_screen(ctx).rect);
        let now = ctx.input(|i| i.time);
        let width = 640.0_f32.min((screen.width() / 3.0).max(420.0)).floor();
        let keys_after = self.keys_after;
        for alert in &mut self.open {
            let keys = now - *alert.since.get_or_insert(now) >= keys_after;
            if alert.closes_at.is_none() && alert.seconds > 0.0 {
                alert.closes_at = Some(now + alert.seconds);
            }
            let id = base_id().with(alert.serial);
            let last_height = ctx.data(|d| d.get_temp::<f32>(id.with("height")));
            let height = last_height.unwrap_or(260.0);
            let at =
                pos2((screen.center().x - width / 2.0).round(), (screen.center().y - height / 2.0).round());
            let mut done = false;
            let mut measured = height;
            if ctx.embed_viewports() {
                let origin = ctx.content_rect().min + (at - screen.min);
                Area::new(id).order(Order::Foreground).fixed_pos(origin).show(ctx, |ui| {
                    let mut child = ui.new_child(
                        UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min, vec2(width, 4000.0))),
                    );
                    (done, measured) = draw(&mut child, alert, &tokens, now, screen.height(), keys);
                    ui.allocate_rect(
                        Rect::from_min_size(ui.cursor().min, vec2(width, measured)),
                        Sense::hover(),
                    );
                });
            } else {
                let title = format!("Luminescent warning {}", alert.serial);
                let builder = ViewportBuilder::default()
                    .with_title(title.clone())
                    .with_app_id(APP_ID)
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_always_on_top()
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_active(true)
                    .with_position(at)
                    .with_inner_size(vec2(width, height));
                let viewport = ViewportId::from_hash_of(id);
                let rect = Rect::from_min_size(at, vec2(width, height));
                let layered = crate::window::layer_with(ctx, viewport, || {
                    let glass = crate::glass::on(ctx, "warnings");
                    crate::window::layer_screen(rect.center()).map(|s| layer_spec(&s, rect).blur(glass))
                });
                ctx.show_viewport_immediate(viewport, builder, |ui, _| {
                    let rect = ui.max_rect();
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                    (done, measured) = draw(&mut child, alert, &tokens, now, screen.height(), keys);
                });
                if layered {
                    if last_height.is_none() {
                        crate::window::focus_layer(ctx, viewport);
                    }
                    // a layer is resized by asking for a new rect, which the next pass does
                    if (measured - height).abs() > 0.5 {
                        ctx.request_repaint();
                    }
                } else {
                    crate::window::shown(ctx, &title, Some(at), true);
                }
                if !layered && (measured - height).abs() > 0.5 {
                    ctx.send_viewport_cmd_to(
                        ViewportId::from_hash_of(id),
                        egui::ViewportCommand::InnerSize(vec2(width, measured)),
                    );
                }
            }
            ctx.data_mut(|d| d.insert_temp(id.with("height"), measured));
            if done {
                closed.push(alert.title.clone());
            } else if let Some(at) = alert.closes_at {
                // the count down shows whole seconds
                let left = at - now;
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.fract().max(0.05)));
            }
        }
        if !closed.is_empty() {
            self.open.retain(|a| !closed.contains(&a.title));
            ctx.request_repaint();
        }
        closed
    }
}

/// The warning's box; gives back whether it was closed and how tall it is.
fn draw(ui: &mut Ui, alert: &Alert, tokens: &Tokens, now: f64, screen_h: f32, keys: bool) -> (bool, f32) {
    let c = colour(&alert.level, tokens);
    let fade = anim::value_from(
        ui.ctx(),
        base_id().with(("in", alert.serial)),
        0.0,
        1.0,
        Kind::Panels,
        160.0,
        Ease::Out,
    );
    ui.multiply_opacity(fade);
    let outer = ui.max_rect();
    let width = outer.width();
    let background = ui.painter().add(egui::Shape::Noop);
    let inner = Rect::from_min_max(outer.min + vec2(34.0, 28.0), pos2(outer.max.x - 34.0, outer.max.y));
    let mut body = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
    body.spacing_mut().item_spacing.y = 12.0;
    body.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let mut job = Text::new(crate::text::without_sign(&alert.title)).px(24.0).semibold().job(tokens);
        let line = ui.fonts_mut(|f| f.row_height(&job.sections[0].format.font_id));
        let size = tokens.fs(34.0);
        let (at, _) = ui.allocate_exact_size(vec2(size, line), Sense::hover());
        icon(&alert.level).paint_line(
            ui.painter(),
            Rect::from_center_size(at.center(), Vec2::splat(size)),
            c,
        );
        job.wrap.max_width = ui.available_width();
        ui.add(egui::Label::new(job).wrap());
    });
    if !alert.message.is_empty() {
        // the whole message, however long: it scrolls once it would be taller than about half the screen
        let job = Text::new(&alert.message).px(16.0).tone(Tone::Secondary).job(tokens);
        ScrollArea::vertical().max_height(screen_h * 0.5).auto_shrink([false, true]).show(&mut body, |ui| {
            ui.add(egui::Label::new(job).wrap().selectable(true));
        });
    }
    let mut close = false;
    body.horizontal(|ui| {
        if let Some(at) = alert.closes_at {
            let left = (at - now).ceil().max(0.0);
            if left <= 0.0 {
                close = true;
            }
            ui.add(Text::new(format!("closes in {left:.0} s")).px(12.0).tone(Tone::Muted));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let text = egui::RichText::new("Got it")
                .font(tokens.font(14.0, Weight::SemiBold, false))
                .color(Color32::from_rgb(0x11, 0x11, 0x11));
            let button = egui::Button::new(text)
                .fill(c)
                .stroke(Stroke::NONE)
                .corner_radius(tokens.rs())
                .min_size(vec2(120.0, 36.0));
            if ui.add(button).clicked() {
                close = true;
            }
        });
    });
    let height = (body.min_rect().max.y - outer.min.y + 24.0).ceil();
    let frame = Rect::from_min_size(outer.min, vec2(width, height));
    let radius = tokens.r() + 4.0;
    ui.painter().set(
        background,
        egui::Shape::Vec(vec![
            paint::fill_shape(
                ui.ctx(),
                frame,
                radius,
                tokens,
                Role::BgBase,
                crate::glass::alpha(ui.ctx(), "warnings", 1.0),
            ),
            egui::Shape::rect_stroke(frame.shrink(1.0), radius, Stroke::new(2.0, c), StrokeKind::Inside),
        ]),
    );
    // a key held down since before the warning does not count
    let pressed = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::Key {
                    key: Key::Enter | Key::Escape | Key::Space,
                    pressed: true,
                    repeat: false,
                    ..
                }
            )
        })
    });
    (close || (keys && pressed), height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_as_a_layer_is_above_everything_and_takes_its_keys() {
        let screen = Screen::new("DP-1", egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(2560.0, 1440.0)));
        let rect = egui::Rect::from_min_size(pos2(960.0, 590.0), vec2(640.0, 260.0));
        let spec = layer_spec(&screen, rect);
        assert_eq!((spec.layer, spec.zone, spec.keyboard), (Layer::Overlay, -1, Keyboard::OnDemand));
        assert_eq!((spec.place, spec.input), (crate::window::Place::At(rect), Input::Whole));
    }

    #[test]
    fn a_warning_with_the_same_title_replaces_the_old_one() {
        let mut alerts = Alerts::default();
        alerts.show_alert("CPU is hot", "92 °C", "warning", 0.0, None);
        alerts.show_alert("Disk", "", "info", 0.0, None);
        alerts.show_alert("CPU is hot", "95 °C", "danger", 0.0, None);
        assert_eq!(alerts.open.len(), 2);
        assert_eq!(alerts.open[1].message, "95 °C");
        assert_eq!(icon("danger"), IconShape::Stop);
        let mut own = lum_theme::Palette::dark();
        assert_eq!(colour("ok", &Tokens::dark()), crate::theme::OK);
        own.status[1] = Some(lum_theme::Rgb::from_u32(0x2F6BFF));
        let blue = Tokens::new(crate::theme::Palette::from(&own), 1.0);
        assert_eq!(colour("warning", &blue), Color32::from_rgb(0x2F, 0x6B, 0xFF), "the theme's own");
    }
}
