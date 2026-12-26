//! The overlay's Timers page: every timer as a card, as many beside each other as fit.

use std::time::{Duration, Instant};

use egui::{Rect, Ui, vec2};
use jiff::ZonedDateTime;
use lum_calc::timer::{Mode, TimerState, parse_entry};

use super::view::{self, Act, CARD_H, Entry};
use super::{OFFER_FOR, TimerModule};
use crate::UiCx;
use crate::overlay::PageFrame;
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, EmptyState, IconShape, TextInput};

const GAP: f32 = 16.0;
const NARROWEST: f32 = 260.0;

pub(super) fn show(m: &mut TimerModule, ui: &mut Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
    let inner = rect.shrink2(vec2(if rect.width() < 600.0 { 12.0 } else { 24.0 }, 0.0));
    let mut page =
        ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
    page.add_space(16.0);
    let mut changed = head(m, &mut page, cx);
    offer(m, &mut page, cx);
    page.add_space(12.0);
    let editing = m.page.editing.is_some();
    let (acts, touched) = cards(m, &mut page, cx);
    changed |= touched;
    for (id, act) in acts {
        let Some(i) = m.panels.iter().position(|p| p.id == id) else { continue };
        if let Act::Submit(text) = &act {
            changed |= submit(m, i, text);
        } else {
            changed |= m.act(i, act);
        }
    }
    if editing && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        m.page.editing = None;
    }
    if changed {
        m.save();
        m.status_changed();
    }
    if m.panels.iter().any(|p| p.state.is_running()) {
        cx.ctx.request_repaint_after(Duration::from_millis(250));
    }
    PageFrame { busy: editing }
}

/// The title, the box for a new timer and the stopwatch button.
fn head(m: &mut TimerModule, page: &mut Ui, cx: &mut UiCx<'_>) -> bool {
    let mut typed = std::mem::take(&mut m.page.typed);
    let (mut submit, mut stopwatch) = (false, false);
    page.horizontal(|ui| {
        ui.set_min_height(crate::widgets::header::ROW);
        if !crate::panel::is_named(ui) {
            ui.add(crate::widgets::page_title("Timers"));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            stopwatch = ui.add(Button::ghost("New stopwatch")).clicked();
            let response = ui.add(
                TextInput::new(&mut typed)
                    .hint("New timer: 5m, 1h30, 25m focus, at 17:30…   (Enter)")
                    .width((ui.available_width() - 8.0).clamp(80.0, 380.0)),
            );
            submit = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if submit {
                response.request_focus();
            }
        });
    });
    let mut changed = false;
    if submit {
        match parse_entry(&typed, ZonedDateTime::now().datetime()) {
            None => m.page.hint = "Could not read a time. Try 5m, 1h30, 90s, 2:30 or at 17:30.".to_owned(),
            Some((ms, label)) => {
                typed.clear();
                m.page.hint.clear();
                m.add_panel(TimerModule::made(ms, &label, cx.settings), None, cx.settings);
                let last = m.panels.len() - 1;
                m.act(last, Act::PlayPause);
                changed = true;
            }
        }
    }
    if stopwatch {
        m.add_panel(TimerState::new(Mode::Stopwatch, 0, ""), None, cx.settings);
        changed = true;
    }
    m.page.typed = typed;
    if !m.page.hint.is_empty() {
        page.add(Text::new(m.page.hint.clone()).px(12.0).tone(Tone::Muted));
    }
    if m.cards().next().is_none() {
        let empty = EmptyState::new(IconShape::of_page("timers"), "No timers yet")
            .text("Type a time above, such as 25m focus, or start one here.")
            .button(Button::primary("5 minutes"))
            .button(Button::new("Stopwatch"));
        let mut room = page.new_child(egui::UiBuilder::new().max_rect(page.available_rect_before_wrap()));
        match empty.show(&mut room) {
            Some(0) => m.add_panel(TimerState::new(Mode::Timer, 5 * 60, ""), None, cx.settings),
            Some(_) => m.add_panel(TimerState::new(Mode::Stopwatch, 0, ""), None, cx.settings),
            None => return changed,
        }
        changed = true;
    }
    changed
}

/// "Closed Tea" with a button that brings it back, for a few seconds.
fn offer(m: &mut TimerModule, page: &mut Ui, cx: &mut UiCx<'_>) {
    let Some(closed) = &m.closed else { return };
    let gone = Instant::now().saturating_duration_since(closed.at);
    if gone >= OFFER_FOR {
        return;
    }
    cx.ctx.request_repaint_after(OFFER_FOR - gone + Duration::from_millis(20));
    page.add_space(6.0);
    let text = format!("Closed {}.", closed.state.name());
    let undo = page.horizontal(|ui| {
        ui.add(Text::new(text).px(12.0).tone(Tone::Muted));
        ui.add(Button::ghost("Undo")).clicked()
    });
    if undo.inner {
        m.reopen(cx.settings);
    }
}

fn cards(m: &mut TimerModule, page: &mut Ui, cx: &mut UiCx<'_>) -> (Vec<(u64, Act)>, bool) {
    let tokens = Tokens::of(cx.ctx);
    let opts = m.options(cx.settings);
    let items: Vec<(u64, TimerState)> = m.cards().map(|p| (p.id, p.state.clone())).collect();
    let mut acts = Vec::new();
    let mut changed = false;
    egui::ScrollArea::vertical().id_salt("timer-cards").auto_shrink([false, false]).show(page, |ui| {
        // clear of the scroll bar
        let room = ui.available_width() - 10.0;
        let columns = (((room + GAP) / (NARROWEST + GAP)) as usize).max(1);
        // a few cards do not get wider than they were with three beside each other
        let width = ((room + GAP) / columns as f32 - GAP).min(400.0);
        let rows = items.len().div_ceil(columns);
        let height = rows as f32 * (CARD_H + GAP);
        let (all, _) = ui.allocate_exact_size(vec2(room, height), egui::Sense::hover());
        for (n, (id, state)) in items.iter().enumerate() {
            let at = vec2((n % columns) as f32 * (width + GAP), (n / columns) as f32 * (CARD_H + GAP));
            let card = Rect::from_min_size(all.min + at, vec2(width, CARD_H));
            if !ui.is_rect_visible(card) {
                continue;
            }
            let entry = m.page.editing.as_mut().filter(|(e, _)| e == id).map(|(_, entry)| entry);
            let was_open = entry.is_some();
            let did = ui.push_id(id, |ui| view::card(ui, card, state, entry, &opts, &tokens)).inner;
            acts.extend(did.acts.into_iter().map(|a| (*id, a)));
            if did.edit {
                let text = if state.mode == Mode::Timer { state.entry_text() } else { state.label.clone() };
                m.page.editing = (!was_open).then(|| (*id, Entry::with(text)));
            }
            let Some(p) = m.panels.iter_mut().find(|p| p.id == *id) else { continue };
            if did.show_panel {
                p.panel.open();
            }
            if did.close {
                p.panel.close();
                changed = true;
            }
        }
    });
    (acts, changed)
}

/// What was typed into a card. The same time again only changes the label, without starting over.
fn submit(m: &mut TimerModule, index: usize, text: &str) -> bool {
    let p = &mut m.panels[index];
    let parsed = parse_entry(text, ZonedDateTime::now().datetime());
    let same = match (&parsed, p.state.mode) {
        (Some((ms, _)), Mode::Timer) => {
            let now = parse_entry(&p.state.entry_text(), ZonedDateTime::now().datetime());
            now.is_some_and(|(was, _)| was == *ms)
        }
        // a stopwatch has no time to type: what does not read as one is its name
        (None, Mode::Stopwatch) => true,
        (Some((ms, _)), Mode::Stopwatch) => *ms <= 0.0,
        (None, Mode::Timer) => false,
    };
    if same {
        let label = match (p.state.mode, parsed) {
            (Mode::Timer, Some((_, label))) => label,
            _ => text.trim().to_owned(),
        };
        p.state.label = label;
        m.page.editing = None;
        return true;
    }
    if parsed.is_none() {
        if let Some((_, entry)) = &mut m.page.editing {
            entry.invalid = true;
        }
        return false;
    }
    m.page.editing = None;
    m.act(index, Act::Submit(text.to_owned()))
}
