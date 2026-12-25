//! Small boxes that show one thing at a glance: the time, a month, what is coming up, how busy the computer is.
//! Those of a module (`media`, `note`) are drawn by the module itself.

use std::sync::mpsc;

use egui::{Align, Align2, Layout, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use jiff::civil::Date;
use lum_core::dashboard::TabView;

use super::{Cx, DashboardUi, SubPage};
use crate::fonts::Weight;
use crate::text::{Text, caps};
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, IconButton, IconShape};

/// Key, the name in the menu, and the size a new one gets.
pub(super) const KINDS: &[(&str, &str, [i64; 2])] = &[
    ("clock", "Clock", [296, 120]),
    ("month", "Month", [296, 232]),
    ("upcoming", "Coming up", [296, 168]),
    ("media", "Now playing", [380, 160]),
    ("system", "Processor, graphics and memory", [296, 128]),
    ("volume", "Volume", [296, 72]),
    ("timers", "Running timers", [296, 136]),
    ("note", "Pinned note", [296, 200]),
    ("power", "Lock, sleep and power", [296, 72]),
    ("script", "Output of a script\u{2026}", [296, 120]),
];

pub(super) fn name_of(kind: &str) -> &'static str {
    KINDS.iter().find(|k| k.0 == kind).map_or("Widget", |k| k.1.trim_end_matches('\u{2026}'))
}

pub(super) fn size_of(kind: &str) -> Vec2 {
    KINDS.iter().find(|k| k.0 == kind).map_or(vec2(296.0, 160.0), |k| vec2(k.2[0] as f32, k.2[1] as f32))
}

/// What the widgets show, from the rest of the app.
#[derive(Debug, Clone, Default)]
pub struct WidgetData {
    /// `14:30`
    pub time: String,
    /// `MONDAY 23 NOVEMBER`
    pub date: String,
    pub today: Date,
    /// Lines as (icon, text), the first one first.
    pub timers: Vec<(String, String)>,
    pub upcoming: Vec<(String, String)>,
    /// `CPU`, and how busy it is in percent.
    pub system: Vec<(&'static str, f64)>,
}

/// The volume as it was read last. The sound server is asked on a thread.
#[derive(Debug, Default)]
pub(super) struct Volume {
    now: Option<(f64, bool)>,
    asked: Option<f64>,
    answer: Option<mpsc::Receiver<Option<(f64, bool)>>>,
}

impl Volume {
    fn ask(&mut self, ctx: &egui::Context, change: Option<(&'static str, f64)>) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.answer = Some(rx);
        std::thread::spawn(move || {
            if let Some((mode, amount)) = change
                && let Err(e) = lum_platform::control::set_volume(mode, amount)
            {
                tracing::warn!("could not change the volume: {e}");
            }
            let _ = tx.send(lum_platform::control::volume());
            ctx.request_repaint();
        });
    }

    fn follow(&mut self, ctx: &egui::Context) {
        const EVERY: f64 = 2.0;
        if let Some(answer) = &self.answer
            && let Ok(now) = answer.try_recv()
        {
            self.now = now;
            self.answer = None;
        }
        let time = ctx.input(|i| i.time);
        if self.answer.is_none() && self.asked.is_none_or(|at| time - at >= EVERY) {
            self.asked = Some(time);
            self.ask(ctx, None);
        }
        ctx.request_repaint_after_secs(EVERY as f32);
    }
}

const POWER: &[(&str, &str, IconShape)] = &[
    ("lock", "Lock", IconShape::Lock),
    ("sleep", "Sleep", IconShape::Moon),
    ("restart", "Restart", IconShape::Restart),
    ("shutdown", "Shut down", IconShape::Power),
];
/// How long it asks before the buttons come back.
const SURE_FOR: f64 = 6.0;

impl DashboardUi {
    pub(super) fn widget(
        &mut self,
        ui: &mut Ui,
        cx: &Cx<'_>,
        sub: &mut SubPage<'_>,
        tab: &TabView<'_>,
        rect: Rect,
    ) {
        let kind = tab.widget();
        let tokens = cx.tokens.clone();
        let data = cx.env.widgets;
        let inner = rect.shrink2(vec2(14.0, 8.0));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        match kind {
            "clock" => clock(&ui, inner, data, &tokens),
            "month" => month(&ui, inner, data.today, &tokens),
            "upcoming" => lines(&mut ui, &data.upcoming, "Nothing is coming up"),
            "timers" => {
                if !data.timers.is_empty() {
                    ui.ctx().request_repaint_after_secs(1.0);
                }
                lines(&mut ui, &data.timers, "No timer is running");
            }
            "system" => rings(&ui, inner, &data.system, &tokens),
            "volume" => self.volume_row(&mut ui, inner, &tokens),
            "power" => self.power_row(&mut ui, inner),
            "script" => self.script_box(&mut ui, tab, inner, &tokens),
            _ => {
                let desktop = rect.translate(cx.slot.to_desktop);
                let mut child =
                    ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
                if sub(&mut child, &format!("widget:{kind}"), desktop).busy {
                    self.page_busy = true;
                }
            }
        }
    }

    fn volume_row(&mut self, ui: &mut Ui, rect: Rect, tokens: &Tokens) {
        self.volume.follow(ui.ctx());
        let now = self.volume.now;
        let mut change = None;
        let mut row =
            ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        row.spacing_mut().item_spacing.x = 8.0;
        let muted = now.is_some_and(|(_, m)| m);
        let icon = if muted { "🔇" } else { "🔊" };
        let hint = if muted { "Sound on" } else { "Mute" };
        if row.add(IconButton::new(icon).size(32.0).ghost().tooltip(hint)).clicked() {
            change = Some(("toggle_mute", 0.0));
        }
        let mut value = now.map_or(0.0, |(v, _)| v / 100.0) as f32;
        let slider = row.add_enabled_ui(now.is_some(), |ui| {
            ui.set_width(ui.available_width());
            ui.add(crate::widgets::OpacitySlider::new(&mut value))
        });
        if slider.inner.changed() {
            self.volume.now = Some((f64::from(value) * 100.0, muted));
            self.volume_wanted = Some(f64::from(value) * 100.0);
        }
        // a drag sends the last place only, and never waits for the answer before
        if self.volume.answer.is_none()
            && let Some(to) = self.volume_wanted.take()
        {
            change = Some(("set", to));
        }
        if let Some(change) = change {
            self.volume.ask(ui.ctx(), Some(change));
        }
        let _ = tokens;
    }

    /// Lock at once; the others want a second click, since nothing brings an unsaved document back.
    fn power_row(&mut self, ui: &mut Ui, rect: Rect) {
        let now = ui.input(|i| i.time);
        let mut row =
            ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        self.power_asked = self.power_asked.filter(|(_, at)| now - at < SURE_FOR);
        if let Some((action, _)) = self.power_asked {
            let name = POWER.iter().find(|p| p.0 == action).map_or("", |p| p.1);
            row.spacing_mut().item_spacing.x = 8.0;
            if row.add(Button::primary(format!("{name} now"))).clicked() {
                self.power_asked = None;
                self.out.power = Some(action);
                self.out.hide_overlay = true;
            }
            if row.add(Button::ghost("Cancel")).clicked() {
                self.power_asked = None;
            }
            row.ctx().request_repaint_after_secs(0.5);
            return;
        }
        let n = POWER.len() as f32;
        row.spacing_mut().item_spacing.x = ((rect.width() - 38.0 * n) / (n - 1.0)).clamp(4.0, 40.0);
        for (action, name, icon) in POWER {
            if !row.add(IconButton::shape(*icon).size(38.0).tooltip(*name)).clicked() {
                continue;
            }
            if *action == "lock" {
                self.out.power = Some(*action);
                self.out.hide_overlay = true;
            } else {
                self.power_asked = Some((*action, now));
            }
        }
    }
}

fn clock(ui: &Ui, rect: Rect, data: &WidgetData, tokens: &Tokens) {
    let px = (rect.width() * 0.26).min(rect.height() * 0.62).clamp(18.0, 120.0);
    let time =
        ui.painter().layout_job(Text::new(&data.time).px(px).medium().mono().spacing(-0.02).job(tokens));
    let small = (px * 0.2).clamp(9.5, 20.0);
    let date = ui.painter().layout_job(
        Text::new(&data.date).px(small).medium().mono().spacing(0.12).tone(Tone::Muted).job(tokens),
    );
    let all = time.size().y + date.size().y;
    let top = rect.center().y - all / 2.0;
    let below = top + time.size().y;
    ui.painter().galley(pos2(rect.center().x - time.size().x / 2.0, top), time, tokens.p.text_primary);
    ui.painter().galley(pos2(rect.center().x - date.size().x / 2.0, below), date, tokens.p.text_muted);
}

fn month(ui: &Ui, rect: Rect, today: Date, tokens: &Tokens) {
    let p = ui.painter();
    let title = today.strftime("%B %Y").to_string();
    let head = p.layout_job(caps(&title).px(11.0).spacing(0.12).job(tokens));
    p.galley(rect.min + vec2(4.0, 4.0), head, tokens.p.text_primary);
    let grid = Rect::from_min_max(rect.min + vec2(0.0, 26.0), rect.max);
    let days = crate::widgets::when::grid(today.first_of_month());
    // the last week is often all of the next month
    let weeks = days.chunks(7).filter(|w| w.iter().any(|d| d.month() == today.month())).count();
    let cell = vec2(grid.width() / 7.0, grid.height() / (weeks + 1) as f32);
    let px = (cell.y * 0.5).clamp(9.0, 14.0);
    let font = tokens.font(px, Weight::Regular, true);
    for (i, name) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
        let at = grid.min + vec2((i as f32 + 0.5) * cell.x, cell.y / 2.0);
        p.text(
            at,
            Align2::CENTER_CENTER,
            name,
            tokens.font(px * 0.85, Weight::Medium, true),
            tokens.p.text_muted,
        );
    }
    for (i, day) in days.iter().take(weeks * 7).enumerate() {
        let at = grid.min + vec2((i % 7) as f32 + 0.5, (i / 7) as f32 + 1.5) * cell;
        let colour = if *day == today {
            let r = (cell.x.min(cell.y) * 0.5).min(px + 2.0);
            p.circle_filled(at, r, tokens.p.primary);
            tokens.p.on_primary
        } else if day.month() == today.month() {
            tokens.p.text_primary
        } else {
            tokens.p.text_muted.gamma_multiply(0.6)
        };
        p.text(at, Align2::CENTER_CENTER, day.day().to_string(), font.clone(), colour);
    }
}

fn lines(ui: &mut Ui, lines: &[(String, String)], none: &str) {
    if lines.is_empty() {
        ui.add(Text::new(none).px(12.5).tone(Tone::Muted));
        return;
    }
    ui.spacing_mut().item_spacing.y = 7.0;
    ui.spacing_mut().interact_size.y = 16.0;
    for (icon, text) in lines {
        if ui.available_height() < 16.0 {
            break;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add(Text::new(icon).px(12.0));
            ui.add(Text::new(text).px(12.5).elide());
        });
    }
}

fn rings(ui: &Ui, rect: Rect, parts: &[(&'static str, f64)], tokens: &Tokens) {
    if parts.is_empty() {
        let font = tokens.font(12.5, Weight::Regular, false);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Measuring…", font, tokens.p.text_muted);
        return;
    }
    let step = rect.width() / parts.len() as f32;
    let side = step.min(rect.height());
    for (i, (name, value)) in parts.iter().enumerate() {
        let at = pos2(rect.min.x + step * (i as f32 + 0.5), rect.center().y);
        let ring = Rect::from_center_size(at, Vec2::splat(side));
        let text = format!("{value:.0}%");
        crate::system::graph::ring(ui.painter(), ring, Some(*value), tokens.p.primary, &text, name, tokens);
        let spoken = format!("{name} {text}");
        ui.interact(ring, ui.scope_id().with(("ring", i)), Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &spoken));
    }
}
