//! Where the keyboard is: the ring around the control that has the focus, and keeping the arrow keys for controls
//! that use them.

use egui::{Context, Event, EventFilter, Id, Key, Rect, Response, Stroke, StrokeKind, Ui};

use crate::theme::Tokens;

fn by_keys_id() -> Id {
    Id::unique("lum-focus-by-keys")
}

/// Notes on every pass whether the last thing used was the keyboard or the mouse. Call it once for a context.
pub fn watch(ctx: &Context) {
    let set_up = by_keys_id().with("watching");
    if ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or(set_up, false), true)) {
        return;
    }
    ctx.on_begin_pass(
        "lum-focus",
        std::sync::Arc::new(|ui: &mut Ui| {
            let ctx = ui.ctx();
            let now = ctx.input(|i| {
                i.events.iter().rev().find_map(|e| match e {
                    Event::PointerButton { pressed: true, .. } => Some(false),
                    Event::Key { key, pressed: true, .. } => moves_focus(*key).then_some(true),
                    _ => None,
                })
            });
            if let Some(now) = now {
                ctx.data_mut(|d| d.insert_temp(by_keys_id(), now));
            }
        }),
    );
}

fn moves_focus(key: Key) -> bool {
    matches!(key, Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight)
}

/// A ring around a control the keyboard is on (`ui.focus_ring`). A click with the mouse leaves none.
pub fn ring(ui: &Ui, response: &Response, rect: Rect, radius: f32, tokens: &Tokens) {
    if shown(ui, response, tokens) {
        let ring = Stroke::new(2.0, tokens.p.primary);
        ui.painter().rect_stroke(rect.expand(4.0), radius + 4.0, ring, StrokeKind::Inside);
    }
}

/// The same inside the edge, for rows that fill the width of their list: outside it would be cut off.
pub fn inner_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32, tokens: &Tokens) {
    if shown(ui, response, tokens) {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.5, tokens.p.primary), StrokeKind::Inside);
    }
}

fn shown(ui: &Ui, response: &Response, tokens: &Tokens) -> bool {
    tokens.focus_ring
        && response.has_focus()
        && ui.ctx().data(|d| d.get_temp::<bool>(by_keys_id())).unwrap_or(false)
}

/// Keeps the arrow keys for a control that has the focus. egui moves the focus on by them otherwise, so a slider
/// took one step and then lost it.
pub fn keep_arrows(ui: &Ui, response: &Response, vertical: bool) {
    if response.has_focus() {
        let filter = EventFilter { horizontal_arrows: true, vertical_arrows: vertical, ..Default::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, filter));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::{Button, Slider};
    use egui::{Modifiers, RawInput};

    fn key(key: Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
    }

    #[test]
    fn a_slider_keeps_the_arrows_while_it_has_the_focus() {
        let ctx = Context::default();
        let mut value = 5.0;
        let mut focused = false;
        for events in
            [vec![], vec![key(Key::ArrowRight)], vec![key(Key::ArrowRight)], vec![key(Key::ArrowUp)]]
        {
            let first = events.is_empty();
            crate::headless_pass(&ctx, RawInput { events, ..RawInput::default() }, |ui| {
                Tokens::dark().install(ui.ctx());
                ui.add(Button::new("Before"));
                let slider = ui.add(Slider::new(&mut value, 0.0..=10.0).step(1.0));
                ui.add(Button::new("After"));
                if first {
                    slider.request_focus();
                }
                focused = slider.has_focus() || first;
            });
        }
        assert_eq!((value, focused), (8.0, true));
    }

    #[test]
    fn the_ring_comes_with_the_keyboard_and_goes_with_the_mouse() {
        let ctx = Context::default();
        watch(&ctx);
        watch(&ctx);
        let mut seen = Vec::new();
        let click = Event::PointerButton {
            pos: egui::pos2(700.0, 500.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        for events in [vec![], vec![key(Key::Tab)], vec![click]] {
            crate::headless_pass(&ctx, RawInput { events, ..RawInput::default() }, |ui| {
                let tokens = Tokens::dark();
                tokens.clone().install(ui.ctx());
                let button = ui.add(Button::new("One"));
                button.request_focus();
                seen.push(shown(ui, &button, &tokens));
            });
        }
        assert_eq!(seen.len(), 3);
        assert_eq!((seen[1], seen[2]), (true, false));
    }
}
