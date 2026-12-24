//! How a timer looks: the panel's body (the big time with its ring, the buttons, the laps and the bar along the
//! bottom) and the larger card the overlay's Timers page shows.

use std::time::Instant;

use egui::{Align, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use lum_calc::timer::{Mode, TimerState, fmt_clock};

use crate::fonts::Weight;
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, IconButton, IconShape, TextInput, menu};

pub const RUN_GREEN: egui::Color32 = egui::Color32::from_rgb(0x3F, 0xBF, 0x74);

/// How a countdown shows its progress (Settings → Timer → Countdown progress).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Ring,
    Bar,
}

impl Progress {
    pub fn from_setting(value: Option<&str>) -> Progress {
        if value == Some("bar") { Progress::Bar } else { Progress::Ring }
    }
}

/// What the person did to a timer this frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    PlayPause,
    Reset,
    SwitchMode,
    Lap,
    /// Open the box to type a new time into.
    AskTime,
    /// The box was answered with this text.
    Submit(String),
    /// Esc in the box.
    CloseEntry,
    /// This many minutes more.
    Add(i64),
    /// From the start again, after it ran out.
    Restart,
    /// It ran out and has been seen: its panel goes.
    Dismiss,
    Repeat(bool),
    Compact(bool),
    CopyLaps,
}

/// The settings the drawing needs, and the time it is.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub now: Instant,
    pub progress: Progress,
    pub card: CardProgress,
    /// Buttons for more time.
    pub add_buttons: bool,
    /// Minutes the first of them adds; the second adds five times that.
    pub step: i64,
    pub compact: bool,
}

fn more(minutes: i64) -> String {
    if minutes == 1 { "1 more minute".to_owned() } else { format!("{minutes} more minutes") }
}

/// The typing box of one panel.
#[derive(Debug, Default)]
pub struct Entry {
    pub text: String,
    pub invalid: bool,
    focus: bool,
}

impl Entry {
    pub fn open() -> Entry {
        Entry { focus: true, ..Entry::default() }
    }

    pub fn with(text: String) -> Entry {
        Entry { text, ..Entry::open() }
    }
}

/// The size of the big time for a panel of this size (`resizeEvent`).
pub fn time_px(width: f32, height: f32, show_ms: bool, ring: bool) -> f32 {
    let px = (width / if show_ms { 5.6 } else { 4.4 }).floor().min((height / 4.0).floor()).clamp(18.0, 72.0);
    if ring { (px * 0.72).floor().max(14.0) } else { px }
}

fn play_text(state: &TimerState, now: Instant) -> &'static str {
    if state.is_running() {
        "❚❚  Pause"
    } else if state.elapsed_ms(now) <= 0.0 || state.finished {
        "▶  Start"
    } else {
        "▶  Resume"
    }
}

/// A ring of `d` across that shows the part that is left.
fn ring(painter: &egui::Painter, c: egui::Pos2, d: f32, left: f32, colour: egui::Color32, tokens: &Tokens) {
    let width = (d / 9.0).max(2.5);
    painter.circle_stroke(c, d / 2.0, Stroke::new(width, tokens.p.bg_frame));
    if left <= 0.0 {
        return;
    }
    // it runs down clockwise from the top
    let steps = ((left * 72.0).ceil() as usize).max(2);
    let points: Vec<_> = (0..=steps)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 / steps as f32 * left * std::f32::consts::TAU;
            pos2(c.x + d / 2.0 * a.cos(), c.y + d / 2.0 * a.sin())
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(width, colour)));
}

/// The box for a new time. Gives back what was typed on Enter.
fn entry_box(ui: &mut Ui, id: egui::Id, typing: &mut Entry) -> Option<String> {
    let response = ui.add(
        TextInput::new(&mut typing.text)
            .hint("5m, 1h30, 5m tea, at 17:30…  (empty: stopwatch)")
            .invalid(typing.invalid)
            .id(id),
    );
    if std::mem::take(&mut typing.focus) {
        response.request_focus();
    }
    if typing.invalid {
        response.clone().on_hover_text("Could not read a time. Try 5m, 1h30, 90s, 2:30 or at 17:30.");
    }
    let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    entered.then(|| {
        typing.focus = true;
        typing.text.clone()
    })
}

/// The big time, centred in `rect`, with the countdown's ring just left of it.
#[allow(clippy::too_many_arguments)]
fn big_time(
    ui: &mut Ui,
    salt: egui::Id,
    rect: Rect,
    state: &TimerState,
    now: Instant,
    progress: Progress,
    tokens: &Tokens,
    panel: egui::Vec2,
) -> bool {
    let ring = state.mode == Mode::Timer && progress == Progress::Ring && state.duration_ms > 0;
    let px = time_px(panel.x, panel.y, state.show_ms, ring).min(rect.height() * 0.9).max(14.0);
    let (main, frac) = fmt_clock(state.display_ms(now), state.show_ms);
    let colour = if state.finished { tokens.p.primary } else { tokens.p.text_primary };
    let font = tokens.font(px, Weight::Medium, true);
    let painter = ui.painter();
    let main_galley = painter.layout_no_wrap(main, font, colour);
    let frac_galley = (!frac.is_empty()).then(|| {
        painter.layout_no_wrap(
            frac,
            tokens.font((px * 0.6).max(10.0), Weight::Medium, true),
            tokens.p.text_muted,
        )
    });
    let text_w = main_galley.size().x + frac_galley.as_ref().map_or(0.0, |g| g.size().x);
    let d = px * 0.8;
    let ring_w = if ring { d * 1.45 } else { 0.0 };
    let left = rect.center().x - (text_w + ring_w) / 2.0;
    let y = rect.center().y;
    if ring {
        self::ring(painter, pos2(left + d / 2.0, y), d, 1.0 - state.progress(now) as f32, colour, tokens);
    }
    let text_left = left + ring_w;
    let hit = Rect::from_min_size(pos2(left, y - px * 0.7), vec2(text_w + ring_w, px * 1.4));
    painter.galley(pos2(text_left, y - main_galley.size().y / 2.0), main_galley.clone(), colour);
    if let Some(g) = frac_galley {
        painter.galley(
            pos2(text_left + main_galley.size().x, y - g.size().y / 2.0 + px * 0.15),
            g,
            tokens.p.text_muted,
        );
    }
    let response = ui.interact(hit, salt.with("time"), Sense::click());
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Start or pause"));
    response.clicked()
}

/// The right-click menu of a panel.
fn panel_menu(ui: &mut Ui, state: &TimerState, opts: &Options, acts: &mut Vec<Act>) {
    if state.mode == Mode::Timer {
        let mut repeat = state.repeat;
        if menu::check_item(ui, "Start again when it finishes", &mut repeat).clicked() {
            acts.push(Act::Repeat(repeat));
        }
    }
    let mut compact = state.compact.unwrap_or(opts.compact);
    if menu::check_item(ui, "Just the digits", &mut compact).clicked() {
        acts.push(Act::Compact(compact));
    }
    menu::separator(ui);
    if !state.laps.is_empty() && menu::item(ui, "Copy laps").clicked() {
        acts.push(Act::CopyLaps);
    }
    if menu::item(ui, "Type a new time…").clicked() {
        acts.push(Act::AskTime);
    }
    if menu::item(ui, "Reset").clicked() {
        acts.push(Act::Reset);
    }
}

/// Only the time, on a soft patch so it can be read over anything.
fn bare_body(ui: &mut Ui, salt: egui::Id, state: &TimerState, opts: &Options, tokens: &Tokens) {
    let rect = ui.max_rect();
    let time = Rect::from_center_size(rect.center(), vec2(rect.width(), rect.height().min(90.0)));
    let px = time_px(rect.width(), rect.height(), state.show_ms, false);
    let patch = Rect::from_center_size(time.center(), vec2(rect.width() * 0.96, px * 1.5));
    ui.painter().rect_filled(patch, px * 0.4, tokens.p.bg_base.gamma_multiply(0.6));
    big_time(ui, salt, time, state, opts.now, opts.progress, tokens, rect.size());
}

/// Draws a panel's body into `ui` (its `max_rect`).
pub fn panel_body(
    ui: &mut Ui,
    salt: egui::Id,
    state: &TimerState,
    entry: &mut Option<Entry>,
    edit_mode: bool,
    opts: &Options,
    tokens: &Tokens,
) -> Vec<Act> {
    let mut acts = Vec::new();
    if crate::panel::is_bare(ui) {
        bare_body(ui, salt, state, opts, tokens);
        return acts;
    }
    let (now, progress) = (opts.now, opts.progress);
    let rect = ui.max_rect();
    ui.interact(rect, salt.with("menu"), Sense::click())
        .context_menu(|ui| panel_menu(ui, state, opts, &mut acts));
    let hovered = ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| rect.contains(p));
    let stopwatch = state.mode == Mode::Stopwatch;
    let bar = !stopwatch && progress == Progress::Bar;
    let lap_rows = if stopwatch { state.laps.len() } else { 0 };
    let laps_h = if lap_rows > 0 { 20.0 + (lap_rows as f32 * 28.0).min(96.0) } else { 0.0 };
    let bar_h = if bar { 2.0 } else { 0.0 };
    let top = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - laps_h - bar_h));
    // the row of edit mode takes the room of the margins in a short panel, not that of the time
    let tight = edit_mode && top.height() < 170.0;
    let (margin, gap) = if tight { (8.0, 4.0) } else { (16.0, 10.0) };
    let inner = Rect::from_min_max(top.min + vec2(18.0, margin), top.max - vec2(18.0, margin));

    // from the bottom up: buttons, edit controls, caption; the time takes what is left
    let mut y = inner.max.y;
    let buttons = Rect::from_min_max(pos2(inner.min.x, y - 34.0), pos2(inner.max.x, y));
    y -= 34.0 + gap;
    let edit_row = edit_mode.then(|| {
        let r = Rect::from_min_max(pos2(inner.min.x, y - 28.0), pos2(inner.max.x, y));
        y -= 28.0 + gap;
        r
    });
    // a short panel in edit mode has no room for the caption as well
    let room_for_caption = y - inner.min.y > 70.0;
    let caption = (!stopwatch && room_for_caption).then(|| {
        let r = Rect::from_min_max(pos2(inner.min.x, y - 16.0), pos2(inner.max.x, y));
        y -= 16.0 + 6.0;
        r
    });
    let time = Rect::from_min_max(inner.min, pos2(inner.max.x, y.max(inner.min.y + 20.0)));

    if let Some(typing) = entry.as_mut() {
        let mut row = ui.new_child(
            UiBuilder::new().max_rect(Rect::from_center_size(time.center(), vec2(time.width(), 36.0))),
        );
        acts.extend(entry_box(&mut row, salt.with("entry"), typing).map(Act::Submit));
    } else if big_time(ui, salt, time, state, now, progress, tokens, vec2(rect.width(), rect.height() + 36.0))
    {
        acts.push(Act::PlayPause);
    }

    if let Some(caption) = caption {
        let of = format!("of {}", fmt_clock(state.duration_ms as f64, false).0);
        let text = if state.label.is_empty() { of } else { format!("{of} · {}", state.label) };
        ui.put(caption, Text::new(text).px(12.0).tone(Tone::Muted));
    }

    let mut row =
        ui.new_child(UiBuilder::new().max_rect(buttons).layout(Layout::left_to_right(Align::Center)));
    row.spacing_mut().item_spacing.x = 8.0;
    if !stopwatch && state.finished {
        done_buttons(&mut row, buttons.width(), opts, &mut acts);
    } else {
        // more time on both sides, so Start stays where it is when they come
        let more_time = !stopwatch && opts.add_buttons && hovered && state.elapsed_ms(now) > 0.0;
        let sides = if more_time { 2.0 * (44.0 + 8.0) } else { 0.0 };
        let play = (buttons.width() - 2.0 * (44.0 + 8.0)).clamp(70.0, 118.0);
        let widths = play + sides + if stopwatch { 8.0 + 64.0 } else { 0.0 };
        row.add_space(((buttons.width() - widths) / 2.0).max(0.0));
        let mut add = |row: &mut Ui, minutes: i64| {
            let button = Button::ghost(format!("+{minutes}")).min_width(44.0);
            if more_time && row.add(button).on_hover_text(more(minutes)).clicked() {
                acts.push(Act::Add(minutes));
            }
        };
        add(&mut row, opts.step);
        let played = row.add(Button::primary(play_text(state, now)).min_width(play)).clicked();
        add(&mut row, opts.step * 5);
        if played {
            acts.push(Act::PlayPause);
        }
        if stopwatch && row.add(Button::ghost("Lap").min_width(64.0)).clicked() {
            acts.push(Act::Lap);
        }
    }

    if let Some(r) = edit_row {
        let mut row = ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));
        row.spacing_mut().item_spacing.x = 6.0;
        let switch = if stopwatch { "→ Timer" } else { "→ Stopwatch" };
        // centred on what the two took last time: that depends on the text size
        let width_id = salt.with(("edit-row", stopwatch));
        let known = row.data(|d| d.get_temp::<f32>(width_id));
        row.add_space(((r.width() - known.unwrap_or(174.0)) / 2.0).max(0.0));
        let reset = row.add(Button::ghost("Reset"));
        if reset.clicked() {
            acts.push(Act::Reset);
        }
        let other = row.add(Button::ghost(switch));
        if other.clicked() {
            acts.push(Act::SwitchMode);
        }
        let width = other.rect.max.x - reset.rect.min.x;
        if known.is_none_or(|w| (w - width).abs() > 0.5) {
            row.data_mut(|d| d.insert_temp(width_id, width));
            row.ctx().request_repaint();
        }
    }

    if laps_h > 0.0 {
        let area = Rect::from_min_max(pos2(rect.min.x, top.max.y), pos2(rect.max.x, top.max.y + laps_h));
        laps_box(ui, area, state, tokens);
    }
    if bar {
        let line = Rect::from_min_max(
            pos2(rect.min.x + 1.0, rect.max.y - 3.0),
            pos2(rect.max.x - 1.0, rect.max.y - 1.0),
        );
        ui.painter().rect_filled(line, 0.0, tokens.p.bg_frame);
        // what is left, like the ring
        let left = line.width() * (1.0 - state.progress(now) as f32);
        ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(left, 2.0)), 0.0, tokens.p.primary);
    }
    acts
}

/// Restart, a bit more and Dismiss, for a countdown that has run out.
fn done_buttons(row: &mut Ui, width: f32, opts: &Options, acts: &mut Vec<Act>) {
    let long = format!("+{} min", opts.step);
    let made = |more: &str| {
        let mut out = vec![(Button::primary("Restart"), Act::Restart)];
        if opts.add_buttons {
            out.push((Button::new(more), Act::Add(opts.step)));
        }
        out.push((Button::ghost("Dismiss"), Act::Dismiss));
        out
    };
    row.spacing_mut().item_spacing.x = 6.0;
    let taken = |row: &Ui, all: &[(Button, Act)]| {
        all.iter().map(|(b, _)| b.size(row).x).sum::<f32>() + 6.0 * all.len().saturating_sub(1) as f32
    };
    let mut all = made(&long);
    if taken(row, &all) > width {
        all = made(&format!("+{}", opts.step));
    }
    row.add_space(((width - taken(row, &all)) / 2.0).max(0.0));
    for (button, act) in all {
        if row.add(button).clicked() {
            acts.push(act);
        }
    }
}

fn laps_box(ui: &mut Ui, area: Rect, state: &TimerState, tokens: &Tokens) {
    ui.painter().hline(area.x_range(), area.min.y + 0.5, Stroke::new(1.0, tokens.p.border));
    let inner = Rect::from_min_max(area.min + vec2(18.0, 8.0), area.max - vec2(18.0, 12.0));
    let mut list = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
    list.set_clip_rect(inner.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt("laps").auto_shrink([false, false]).show(&mut list, |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let mut previous = 0.0;
        let mut rows = Vec::new();
        for (i, total) in state.laps.iter().enumerate() {
            rows.push((format!("{:02}", i + 1), fmt_clock(total - previous, true), fmt_clock(*total, true)));
            previous = *total;
        }
        // newest on top
        for (n, lap, total) in rows.into_iter().rev() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_sized([44.0, 16.0], Text::new(n).px(12.0).mono().tone(Tone::Muted));
                ui.add(Text::new(format!("{}{}", lap.0, lap.1)).px(12.0).mono());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Text::new(format!("{}{}", total.0, total.1)).px(12.0).mono().tone(Tone::Muted));
                });
            });
        }
    });
}

/// How a card on the Timers page shows what is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardProgress {
    Ring,
    Bar,
    Fill,
}

impl CardProgress {
    pub fn from_setting(value: Option<&str>) -> CardProgress {
        match value {
            Some("bar") => CardProgress::Bar,
            Some("fill") => CardProgress::Fill,
            _ => CardProgress::Ring,
        }
    }
}

pub const CARD_H: f32 = 178.0;

/// What was clicked on a card, besides what a panel can do.
#[derive(Debug, Default)]
pub struct CardDid {
    pub acts: Vec<Act>,
    pub close: bool,
    pub show_panel: bool,
    pub edit: bool,
}

/// One timer as a card on the Timers page. With `entry` it asks for a new time and label.
pub fn card(
    ui: &mut Ui,
    rect: Rect,
    state: &TimerState,
    entry: Option<&mut Entry>,
    opts: &Options,
    tokens: &Tokens,
) -> CardDid {
    let mut did = CardDid::default();
    let now = opts.now;
    let counts_down = state.mode == Mode::Timer && state.duration_ms > 0;
    let left = 1.0 - state.progress(now) as f32;
    let painter = ui.painter().clone();
    painter.rect_filled(rect, tokens.r(), tokens.p.bg_card);
    if counts_down && opts.card == CardProgress::Fill {
        let filled = Rect::from_min_size(rect.min, vec2(rect.width() * left, rect.height()));
        painter.with_clip_rect(filled.intersect(ui.clip_rect())).rect_filled(
            rect,
            tokens.r(),
            tokens.p.primary_muted,
        );
    }
    let edge = if state.finished { tokens.p.primary } else { tokens.p.border };
    painter.rect_stroke(rect, tokens.r(), Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let inner = rect.shrink2(vec2(18.0, 14.0));
    let part = |top: f32, height: f32| {
        Rect::from_min_size(pos2(inner.min.x, inner.min.y + top), vec2(inner.width(), height))
    };

    let mut head =
        ui.new_child(UiBuilder::new().max_rect(part(0.0, 24.0)).layout(Layout::right_to_left(Align::Center)));
    head.spacing_mut().item_spacing.x = 2.0;
    let close =
        crate::widgets::IconButton::new("✕").size(24.0).font_px(10.0).ghost().tooltip("Close this timer");
    did.close = head.add(close).clicked();
    let edit = IconButton::shape(IconShape::Edit).size(24.0).ghost().tooltip("Change the time and the label");
    did.edit = head.add(edit).clicked();
    head.with_layout(Layout::left_to_right(Align::Center), |ui| {
        let mut kind = state.mode.title().to_uppercase();
        if !state.label.is_empty() {
            kind = format!("{kind}  ·  {}", state.label.to_uppercase());
        }
        if state.finished {
            kind = format!("DONE  ·  {kind}");
        } else if state.repeat && counts_down {
            kind = format!("{kind}  ·  REPEATS");
        }
        ui.add(crate::text::caps(kind).px(10.5).semibold().spacing(0.12).tone(Tone::Muted).elide());
    });

    let time = part(32.0, 52.0);
    if let Some(entry) = entry {
        let mut row = ui.new_child(
            UiBuilder::new().max_rect(Rect::from_center_size(time.center(), vec2(time.width(), 36.0))),
        );
        if let Some(text) = entry_box(&mut row, ui.scope_id().with("card-entry"), entry) {
            did.acts.push(Act::Submit(text));
        }
    } else {
        let colour = if state.finished { tokens.p.primary } else { tokens.p.text_primary };
        let text = fmt_clock(state.display_ms(now), false).0;
        let digits = painter.layout_no_wrap(text, tokens.font(40.0, Weight::Medium, true), colour);
        painter.galley(pos2(time.min.x, time.center().y - digits.size().y / 2.0), digits, colour);
        if counts_down && opts.card == CardProgress::Ring {
            ring(&painter, pos2(time.max.x - 20.0, time.center().y), 36.0, left, colour, tokens);
        }
    }
    if counts_down && opts.card == CardProgress::Bar {
        let line = part(92.0, 3.0);
        painter.rect_filled(line, 1.0, tokens.p.bg_frame);
        let rest = Rect::from_min_size(line.min, vec2(line.width() * left, 3.0));
        painter.rect_filled(rest, 1.0, tokens.p.primary);
    }

    let mut row = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(inner.min.x, inner.max.y - 34.0), inner.max))
            .layout(Layout::right_to_left(Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 4.0;
    let icon = |shape, tip: &str| IconButton::shape(shape).size(30.0).ghost().tooltip(tip);
    did.show_panel = row.add(icon(IconShape::Window, "Show its floating panel")).clicked();
    if state.mode == Mode::Stopwatch && row.add(icon(IconShape::Flag, "Lap")).clicked() {
        did.acts.push(Act::Lap);
    }
    if row.add(icon(IconShape::Undo, "Reset")).clicked() {
        did.acts.push(Act::Reset);
    }
    if counts_down && opts.add_buttons {
        for minutes in [opts.step * 5, opts.step] {
            if row.add(Button::ghost(format!("+{minutes}"))).on_hover_text(more(minutes)).clicked() {
                did.acts.push(Act::Add(minutes));
            }
        }
    }
    row.add_space(4.0);
    let play = if state.is_running() {
        "Pause"
    } else if state.elapsed_ms(now) <= 0.0 || state.finished {
        "Start"
    } else {
        "Resume"
    };
    let room = row.available_width().max(60.0);
    if row.add(Button::primary(play).min_width(room)).clicked() {
        did.acts.push(Act::PlayPause);
    }
    did
}
