//! Displays: every monitor drawn where it is (drag one to move it; it snaps against the others), its
//! resolution, refresh rate, scale, rotation, main display, variable refresh and mirroring, Identify, Copy as
//! config, and Apply with "keep these?" that goes back by itself after 15 seconds, in case a screen goes black.

use std::time::{Duration, Instant};

use egui::{Align2, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use lum_perf::settings::Desk;
use lum_perf::settings::displays::{
    self as dsp, Monitor, ROTATIONS, SCALES, layout_size, normalise, place, rates, rates_of, resize, sizes,
};

use crate::fonts::Weight;
use crate::system::pages::{fixed_label, hint, split_row};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, Checkbox, Combo, tip};

/// How long new display settings stay before they go back by themselves.
pub const KEEP_FOR: Duration = Duration::from_secs(15);

/// The monitors as edited on the page, shared by the window and the overlay page.
#[derive(Debug, Default)]
pub struct Edit {
    /// `None` until they have been read.
    pub mons: Option<Vec<Monitor>>,
    pub current: usize,
    /// Changed since they were read (Undo is on).
    pub dirty: bool,
}

impl Edit {
    pub fn set(&mut self, mons: Vec<Monitor>) {
        self.current = mons.iter().position(|m| m.focused || m.primary).unwrap_or(0);
        self.mons = Some(mons);
        self.dirty = false;
    }
}

/// New settings waiting for "Keep them": what to go back to, and when that happens by itself.
#[derive(Debug, Clone)]
pub struct Keep {
    pub until: Instant,
    pub before: Vec<Monitor>,
    pub want: Vec<Monitor>,
}

impl Keep {
    pub fn new(now: Instant, before: Vec<Monitor>, want: Vec<Monitor>) -> Keep {
        Keep { until: now + KEEP_FOR, before, want }
    }

    /// Whole seconds left, as the dialog counts them down.
    pub fn left(&self, now: Instant) -> u64 {
        let d = self.until.saturating_duration_since(now);
        d.as_secs() + u64::from(d.subsec_nanos() > 0)
    }

    pub fn expired(&self, now: Instant) -> bool {
        now >= self.until
    }

    pub fn message(&self, now: Instant) -> String {
        format!("Keep these display settings?\n\nGoing back to how they were in {} s.", self.left(now))
    }
}

/// A drag on the map: the monitor, where it was grabbed (layout pixels), and the view frozen at its start so
/// the boxes do not jump around under the mouse.
#[derive(Debug, Clone, Copy)]
struct Drag {
    index: usize,
    grab: (f64, f64),
    view: View,
}

#[derive(Debug, Clone, Copy)]
struct View {
    ox: f32,
    oy: f32,
    scale: f32,
    off_row: f32,
}

/// Each place the page is drawn keeps its own drag.
#[derive(Debug, Default)]
pub struct MapState {
    drag: Option<Drag>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Identify,
    Copy,
    Undo,
    Apply,
    Forget,
    Notify(String),
}

const VRR: [(i8, &str); 4] = [(-1, "As Hyprland is set"), (0, "Off"), (1, "On"), (2, "Fullscreen only")];

pub fn page(ui: &mut Ui, edit: &mut Edit, map: &mut MapState, desk: &Desk, tokens: &Tokens) -> Vec<Act> {
    let mut acts = Vec::new();
    let Some(mons) = edit.mons.as_mut() else {
        hint(ui, "Reading the monitors…");
        return acts;
    };
    let scale = desk.can_scale();
    if map_widget(ui, mons, &mut edit.current, map, scale, tokens) {
        edit.dirty = true;
    }
    if mons.is_empty() {
        ui.add(Text::new("No monitors").px(14.0).semibold());
    } else {
        edit.current = edit.current.min(mons.len() - 1);
        if form(ui, mons, edit.current, desk, &mut acts) {
            edit.dirty = true;
        }
    }
    buttons(ui, edit, desk, &mut acts);
    if !desk.can_change_monitors() {
        hint(
            ui,
            "Changing monitors needs Hyprland, an X11 session or Windows. They are shown here as they are.",
        );
    } else if desk.is_hyprland() {
        hint(
            ui,
            "Hyprland's config decides at login. With Settings → System Settings → Keep my changes on, Luminescent puts these back after a reload or a restart. For good: Copy as config and paste it into monitors.lua.",
        );
        split_row(
            ui,
            |_| {},
            |ui| {
                let r = ui.add(Button::new("Forget my display changes"));
                if r.clicked() {
                    acts.push(Act::Forget);
                }
                tip(r, "Stop putting them back after a restart; Hyprland's config decides again");
            },
        );
    }
    acts
}

fn view_of(mons: &[Monitor], rect: Rect, scale: bool) -> View {
    let off_row = if mons.iter().any(|m| !m.enabled) { 54.0 } else { 0.0 };
    let rects: Vec<(i32, i32, i32, i32)> = mons
        .iter()
        .filter(|m| m.enabled)
        .map(|m| {
            let (w, h) = layout_size(m, scale);
            (m.x, m.y, w, h)
        })
        .collect();
    if rects.is_empty() {
        return View { ox: 0.0, oy: 0.0, scale: 1.0, off_row };
    }
    let x0 = rects.iter().map(|r| r.0).min().unwrap_or(0) as f32;
    let y0 = rects.iter().map(|r| r.1).min().unwrap_or(0) as f32;
    let x1 = rects.iter().map(|r| r.0 + r.2).max().unwrap_or(1) as f32;
    let y1 = rects.iter().map(|r| r.1 + r.3).max().unwrap_or(1) as f32;
    let pad = 24.0;
    let avail_w = (rect.width() - 2.0 * pad).max(10.0);
    let avail_h = (rect.height() - 2.0 * pad - off_row).max(10.0);
    let s = (avail_w / (x1 - x0).max(1.0)).min(avail_h / (y1 - y0).max(1.0));
    View {
        ox: rect.left() + pad + (avail_w - (x1 - x0) * s) / 2.0 - x0 * s,
        oy: rect.top() + pad + (avail_h - (y1 - y0) * s) / 2.0 - y0 * s,
        scale: s,
        off_row,
    }
}

fn box_of(mons: &[Monitor], i: usize, rect: Rect, view: View, scale: bool) -> Rect {
    let m = &mons[i];
    if !m.enabled {
        // switched off: a small box in the row at the bottom
        let k = mons[..i].iter().filter(|m| !m.enabled).count() as f32;
        return Rect::from_min_size(
            pos2(rect.left() + 24.0 + k * 128.0, rect.bottom() - view.off_row + 4.0),
            vec2(118.0, 40.0),
        );
    }
    let (w, h) = layout_size(m, scale);
    Rect::from_min_size(
        pos2(view.ox + m.x as f32 * view.scale, view.oy + m.y as f32 * view.scale),
        vec2(w as f32 * view.scale, h as f32 * view.scale),
    )
    .shrink(2.0)
}

fn hit(mons: &[Monitor], at: Pos2, rect: Rect, view: View, scale: bool) -> Option<usize> {
    (0..mons.len()).rev().find(|&i| box_of(mons, i, rect, view, scale).contains(at))
}

/// The map; `true` when a monitor was moved.
fn map_widget(
    ui: &mut Ui,
    mons: &mut [Monitor],
    current: &mut usize,
    state: &mut MapState,
    scale: bool,
    tokens: &Tokens,
) -> bool {
    let size = vec2(ui.available_width(), 260.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Monitor map"));
    let live = view_of(mons, rect, scale);
    let view = state.drag.map_or(live, |d| d.view);
    let mut moved = false;
    if let Some(at) = response.interact_pointer_pos() {
        if response.drag_started() || response.clicked() {
            if let Some(i) = hit(mons, at, rect, view, scale) {
                *current = i;
                if response.drag_started() && mons[i].enabled {
                    let lx = f64::from((at.x - view.ox) / view.scale);
                    let ly = f64::from((at.y - view.oy) / view.scale);
                    state.drag = Some(Drag {
                        index: i,
                        grab: (lx - f64::from(mons[i].x), ly - f64::from(mons[i].y)),
                        view,
                    });
                }
            }
        } else if let Some(d) = state.drag
            && response.dragged()
        {
            let v = d.view;
            mons[d.index].x = (f64::from((at.x - v.ox) / v.scale) - d.grab.0).round() as i32;
            mons[d.index].y = (f64::from((at.y - v.oy) / v.scale) - d.grab.1).round() as i32;
        }
    }
    if response.drag_stopped()
        && let Some(d) = state.drag.take()
    {
        place(mons, d.index, scale);
        moved = true;
    }
    if response.hovered() {
        let over = ui.ctx().pointer_hover_pos().and_then(|p| hit(mons, p, rect, view, scale)).is_some();
        let icon = if state.drag.is_some() {
            egui::CursorIcon::Grabbing
        } else if over {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::Default
        };
        ui.ctx().set_cursor_icon(icon);
    }
    paint(ui, mons, *current, rect, view, scale, tokens);
    moved
}

fn paint(ui: &Ui, mons: &[Monitor], current: usize, rect: Rect, view: View, scale: bool, tokens: &Tokens) {
    let p = &tokens.p;
    let painter = ui.painter_at(rect);
    painter.rect(
        rect.shrink(0.5),
        tokens.r(),
        p.bg_frame,
        Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
    if mons.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No monitors could be read here.",
            tokens.font(13.0, Weight::Regular, false),
            p.text_muted,
        );
        return;
    }
    if mons.iter().any(|m| !m.enabled) {
        painter.text(
            pos2(rect.left() + 24.0, rect.bottom() - view.off_row - 6.0),
            Align2::LEFT_BOTTOM,
            "SWITCHED OFF",
            tokens.font(10.5, Weight::SemiBold, true),
            p.text_muted,
        );
    }
    for (i, m) in mons.iter().enumerate() {
        let b = box_of(mons, i, rect, view, scale);
        let selected = i == current;
        let mut fill = if selected { p.primary_muted } else { p.bg_card };
        if !m.enabled {
            fill = fill.gamma_multiply(0.55);
        }
        let stroke =
            Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { p.primary } else { p.border });
        painter.rect(b, 8.0, fill, stroke, egui::StrokeKind::Inside);
        let text_colour = if m.enabled { p.text_primary } else { p.text_muted };
        if m.enabled && b.height() > 50.0 {
            let big = (b.height() * 0.28).clamp(14.0, 40.0);
            painter.text(
                pos2(b.center().x, b.top() + b.height() * 0.36),
                Align2::CENTER_CENTER,
                (i + 1).to_string(),
                tokens.font(big, Weight::SemiBold, false),
                text_colour,
            );
            let mut sub = format!("{}  ·  {}×{}", m.short(), m.width, m.height);
            if m.primary {
                sub = format!("★ {sub}");
            }
            let galley = painter.layout(
                sub,
                tokens.font(10.0, Weight::Medium, false),
                p.text_secondary,
                b.width() - 12.0,
            );
            let at = pos2(b.center().x - galley.size().x / 2.0, b.top() + b.height() * 0.62);
            painter.galley(at, galley, p.text_secondary);
        } else {
            painter.text(
                b.center(),
                Align2::CENTER_CENTER,
                format!("{}  {}", i + 1, m.short()),
                tokens.font(10.0, Weight::SemiBold, false),
                text_colour,
            );
        }
    }
}

/// The selected monitor's controls; `true` when something changed.
fn form(ui: &mut Ui, mons: &mut [Monitor], i: usize, desk: &Desk, acts: &mut Vec<Act>) -> bool {
    let scale_on = desk.can_scale();
    let mut changed = false;
    {
        let m = &mons[i];
        let label = if m.label.is_empty() { m.short() } else { m.label.clone() };
        ui.add(Text::new(format!("{}.  {label}", i + 1)).px(14.0).semibold());
        ui.add(
            Text::new(format!(
                "{}  ·  at {}, {}  ·  {}×{} @ {} Hz",
                m.short(),
                m.x,
                m.y,
                m.width,
                m.height,
                dsp::g(m.refresh)
            ))
            .px(11.5)
            .tone(Tone::Muted),
        );
    }
    let on = mons[i].enabled;
    let id = ui.scope_id().with(("displays-form", &mons[i].name));
    let list = sizes(&mons[i]);
    let size_labels: Vec<String> = list.iter().map(|(w, h)| format!("{w} × {h}")).collect();
    let mut size_at = list.iter().position(|s| *s == (mons[i].width, mons[i].height)).unwrap_or(0);
    let hz = rates(&mons[i]);
    let hz_labels: Vec<String> = hz.iter().map(|r| format!("{} Hz", dsp::g(*r))).collect();
    let mut hz_at = hz.iter().position(|r| (r - mons[i].refresh).abs() < 0.005).unwrap_or(0);
    let scale_labels: Vec<String> = SCALES.iter().map(|s| format!("{} %", (s * 100.0).round())).collect();
    let mut scale_at = (0..SCALES.len())
        .min_by(|&a, &b| (SCALES[a] - mons[i].scale).abs().total_cmp(&(SCALES[b] - mons[i].scale).abs()))
        .unwrap_or(0);
    let rot_labels: Vec<&str> = ROTATIONS.iter().map(|r| r.1).collect();
    let mut rot_at = usize::from(mons[i].transform % 4);
    let vrr_labels: Vec<&str> = VRR.iter().map(|v| v.1).collect();
    let mut vrr_at = VRR.iter().position(|v| v.0 == mons[i].vrr.map_or(-1, |v| v as i8)).unwrap_or(0);
    let mut mirror_names: Vec<String> = vec![String::new()];
    let mut mirror_labels: Vec<String> = vec!["Nothing (its own desktop)".into()];
    for (j, o) in mons.iter().enumerate() {
        if j != i {
            mirror_names.push(o.name.clone());
            mirror_labels.push(format!("Same as {}", o.short()));
        }
    }
    let mut mirror_at = mirror_names.iter().position(|n| *n == mons[i].mirror).unwrap_or(0);

    // the rows are drawn two to a line, as Python's grid
    let mut grid: Vec<(&str, u8)> = vec![("Resolution", 0), ("Refresh rate", 1)];
    if scale_on {
        grid.push(("Scale", 2));
    }
    grid.push(("Rotation", 3));
    if desk.has_vrr() {
        grid.push(("Variable refresh", 4));
    }
    if desk.is_hyprland() {
        grid.push(("Mirror", 5));
    }
    let mut picked = [false; 6];
    let cell = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0).max(320.0);
    for pair in grid.chunks(2) {
        ui.horizontal(|ui| {
            for (label, which) in pair {
                ui.add_enabled_ui(on, |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(cell, 30.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(cell);
                            fixed_label(ui, label, 110.0, Tone::Secondary);
                            let w = 190.0;
                            picked[usize::from(*which)] = match which {
                                0 => ui
                                    .add(Combo::new(id.with("res"), &mut size_at, &size_labels).width(w))
                                    .changed(),
                                1 => ui
                                    .add(Combo::new(id.with("rate"), &mut hz_at, &hz_labels).width(w))
                                    .changed(),
                                2 => ui
                                    .add(Combo::new(id.with("scale"), &mut scale_at, &scale_labels).width(w))
                                    .changed(),
                                3 => ui
                                    .add(Combo::new(id.with("rot"), &mut rot_at, &rot_labels).width(w))
                                    .changed(),
                                4 => ui
                                    .add(Combo::new(id.with("vrr"), &mut vrr_at, &vrr_labels).width(w))
                                    .changed(),
                                _ => ui
                                    .add(
                                        Combo::new(id.with("mirror"), &mut mirror_at, &mirror_labels)
                                            .width(w),
                                    )
                                    .changed(),
                            };
                        },
                    );
                });
            }
        });
    }
    let mut enabled = on;
    let mut primary = mons[i].primary;
    let mut on_changed = false;
    let mut primary_changed = false;
    ui.horizontal(|ui| {
        on_changed = ui.add(Checkbox::new(&mut enabled, "On")).changed();
        if desk.has_primary() {
            let r = ui.add_enabled(on, Checkbox::new(&mut primary, "Main display"));
            primary_changed = r.changed();
            tip(r, "Where the taskbar and new windows go.");
        }
    });

    if picked[0] {
        let (w, h) = list[size_at];
        let first = rates_of(&mons[i], w, h).first().copied();
        resize(mons, i, scale_on, |m| {
            m.width = w;
            m.height = h;
            m.refresh = first.unwrap_or(m.refresh);
        });
        changed = true;
    }
    if picked[1] {
        mons[i].refresh = hz[hz_at];
        changed = true;
    }
    if picked[2] || picked[3] {
        let (s, t) = (SCALES[scale_at], ROTATIONS[rot_at].0);
        resize(mons, i, scale_on, |m| {
            m.scale = s;
            m.transform = t;
        });
        changed = true;
    }
    if picked[4] {
        mons[i].vrr = u8::try_from(VRR[vrr_at].0).ok();
        changed = true;
    }
    if picked[5] {
        mons[i].mirror = mirror_names[mirror_at].clone();
        changed = true;
    }
    if primary_changed {
        if primary {
            for (j, o) in mons.iter_mut().enumerate() {
                o.primary = j == i;
            }
        } else {
            mons[i].primary = false;
        }
        changed = true;
    }
    if on_changed {
        if !enabled && !mons.iter().enumerate().any(|(j, o)| j != i && o.enabled) {
            acts.push(Act::Notify("At least one screen has to stay on.".into()));
        } else {
            mons[i].enabled = enabled;
            if enabled {
                // switched back on: put it next to the others
                place(mons, i, scale_on);
            }
            normalise(mons);
            changed = true;
        }
    }
    changed
}

fn buttons(ui: &mut Ui, edit: &mut Edit, desk: &Desk, acts: &mut Vec<Act>) {
    let can_apply = desk.can_change_monitors() && edit.mons.as_ref().is_some_and(|m| !m.is_empty());
    let (mut identify, mut line_up, mut copy, mut apply, mut undo) = (false, false, false, false, false);
    split_row(
        ui,
        |ui| {
            let r = ui.add(Button::new("Identify"));
            identify = r.clicked();
            tip(r, "Show each screen's number on the screen itself");
            let r = ui.add(Button::new("Side by side"));
            line_up = r.clicked();
            tip(r, "Put every screen in a row, in the order they are now");
            let r = ui.add(Button::new("Copy as config"));
            copy = r.clicked();
            tip(r, "These monitors as lines for your config file, to keep them for good");
        },
        |ui| {
            apply = ui.add_enabled(can_apply, Button::primary("Apply")).clicked();
            let r = ui.add_enabled(edit.dirty, Button::new("Undo"));
            undo = r.clicked();
            tip(r, "Forget the changes you haven't applied");
        },
    );
    if line_up && let Some(mons) = edit.mons.as_mut() {
        dsp::side_by_side(mons, desk.can_scale());
        edit.dirty = true;
    }
    for (clicked, act) in
        [(identify, Act::Identify), (copy, Act::Copy), (apply, Act::Apply), (undo, Act::Undo)]
    {
        if clicked {
            acts.push(act);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_counts_down_and_runs_out() {
        let now = Instant::now();
        let keep = Keep::new(now, Vec::new(), Vec::new());
        assert_eq!(keep.left(now), 15);
        assert!(keep.message(now).ends_with("in 15 s."));
        assert_eq!(keep.left(now + Duration::from_millis(14_100)), 1);
        assert!(!keep.expired(now + Duration::from_millis(14_999)));
        assert!(keep.expired(now + KEEP_FOR));
    }
}
