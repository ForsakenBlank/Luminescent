//! The hotkey field from Settings (`HotkeyEdit`): the combo as key caps, a Record button and a clear ✕. Only
//! the look for now; recording keys and checking clashes arrive with the hotkey manager in phase 3.

use egui::{Event, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};
use lum_platform::hotkeys::{self, keys};

use crate::fonts::Weight;
use crate::paint;
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::button::IconButton;
use crate::window;

/// What the field shows. `combo` is the stored form, such as `ctrl+shift+space`.
#[derive(Debug, Clone, Copy)]
pub struct HotkeyField<'a> {
    combo: &'a str,
    recording: bool,
    warning: Option<&'a str>,
}

/// Which part was clicked.
#[derive(Debug)]
pub struct HotkeyResponse {
    /// The caps (click to type a combo).
    pub field: Response,
    pub record: Response,
    pub clear: Response,
}

impl<'a> HotkeyField<'a> {
    pub fn new(combo: &'a str) -> HotkeyField<'a> {
        HotkeyField { combo, recording: false, warning: None }
    }

    /// Waiting for keys: the Record button is pressed in and the box has the accent border.
    pub fn recording(mut self, recording: bool) -> HotkeyField<'a> {
        self.recording = recording;
        self
    }

    /// Why the combo does not work, or what else uses it. Turns the box red and shows the reason.
    pub fn warning(mut self, warning: Option<&'a str>) -> HotkeyField<'a> {
        self.warning = warning.filter(|w| !w.is_empty());
        self
    }

    pub fn show(self, ui: &mut Ui) -> HotkeyResponse {
        let tokens = Tokens::of(ui.ctx());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let field = self.caps_box(ui, &tokens);
            let record = record_button(ui, self.recording);
            let clear = ui.add(IconButton::close().tooltip("Clear (no hotkey)"));
            if let Some(warning) = self.warning {
                // cut to the room there is: a long one made the whole page wider, with the switches off its side
                ui.add(Text::new(format!("⚠ {warning}")).px(12.0).tone(Tone::Danger).elide())
                    .on_hover_text(warning);
            }
            HotkeyResponse { field, record, clear }
        })
        .inner
    }

    fn caps_box(&self, ui: &mut Ui, tokens: &Tokens) -> Response {
        let parts = pretty_parts(self.combo);
        let cap_font = tokens.font(11.0, Weight::Medium, true);
        let plus_font = tokens.font(11.0, Weight::Regular, false);
        let p = &tokens.p;
        let galleys: Vec<_> = parts
            .iter()
            .map(|part| ui.painter().layout_no_wrap(part.clone(), cap_font.clone(), p.text_primary))
            .collect();
        let plus = ui.painter().layout_no_wrap("+".to_owned(), plus_font, p.text_muted);
        let empty = ui.painter().layout_no_wrap(
            "Not set".to_owned(),
            tokens.font(12.0, Weight::Regular, false),
            p.text_muted,
        );
        let caps_width: f32 = if galleys.is_empty() {
            empty.size().x
        } else {
            galleys.iter().map(|g| g.size().x + 12.0).sum::<f32>()
                + (galleys.len() - 1) as f32 * (plus.size().x + 8.0)
        };
        let (rect, response) = ui.allocate_exact_size(
            vec2((caps_width + 16.0).max(200.0), tokens.control_h(32.0)),
            Sense::click(),
        );
        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            let radius = tokens.rs();
            paint::fill(painter, rect, radius, tokens, Role::BgFrame, 1.0);
            let border = if self.warning.is_some() {
                p.danger
            } else if self.recording {
                p.primary
            } else if response.hovered() {
                p.text_muted
            } else {
                p.border
            };
            painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
            let mut x = rect.min.x + 8.0;
            if galleys.is_empty() {
                painter.galley(pos2(x, rect.center().y - empty.size().y / 2.0), empty, p.text_muted);
            }
            for (i, galley) in galleys.into_iter().enumerate() {
                if i > 0 {
                    x += 4.0;
                    painter.galley(
                        pos2(x, rect.center().y - plus.size().y / 2.0),
                        plus.clone(),
                        p.text_muted,
                    );
                    x += plus.size().x + 4.0;
                }
                let cap = Rect::from_min_size(
                    pos2(x, rect.center().y - galley.size().y / 2.0 - 2.0),
                    galley.size() + vec2(12.0, 4.0),
                );
                paint::fill(painter, cap, tokens.p.chip(4.0), tokens, Role::BgCard, 1.0);
                painter.rect_stroke(cap, tokens.p.chip(4.0), p.line(), StrokeKind::Inside);
                painter.galley(cap.min + vec2(6.0, 2.0), galley.clone(), p.text_primary);
                x = cap.max.x;
            }
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        let name = if self.combo.is_empty() { "Not set".to_owned() } else { self.combo.to_owned() };
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Hotkey: {name}")));
        response.on_hover_text("Click to type a combo, e.g. ctrl+shift+m")
    }
}

/// The Record button on its own, for a field that shows its keys some other way.
pub fn record_button(ui: &mut Ui, recording: bool) -> Response {
    let tokens = &*Tokens::of(ui.ctx());
    let p = &tokens.p;
    let label = if recording { "Press keys…" } else { "Record" };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        tokens.font(13.0, Weight::Medium, false),
        p.text_secondary,
    );
    let size = vec2(12.0 + 7.0 + 7.0 + galley.size().x + 12.0, tokens.control_h(32.0));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = tokens.rs();
        if recording {
            paint::fill(painter, rect, radius, tokens, Role::PrimaryMuted, 1.0);
        } else if response.hovered() {
            paint::fill(painter, rect, radius, tokens, Role::BgCardHover, 1.0);
        }
        painter.circle_filled(pos2(rect.min.x + 15.5, rect.center().y), 3.5, tokens.p.danger);
        let colour = if recording {
            p.primary_text
        } else if response.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        };
        painter.galley(pos2(rect.min.x + 26.0, rect.center().y - galley.size().y / 2.0), galley, colour);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, recording, label));
    response
}

/// `ctrl+shift+space` as the caps show it: Ctrl, Shift, Space (Win or Super, as the system calls it).
pub fn pretty_parts(combo: &str) -> Vec<String> {
    hotkeys::pretty_parts(combo, hotkeys::Os::current())
}

/// Lays out what a key cap looks like at the given place, for pages that list hotkeys (the cheat sheet,
/// palette hints) without the field around it. Returns the cap's rect.
pub fn key_cap(ui: &Ui, at: egui::Pos2, text: &str) -> Rect {
    let tokens = Tokens::of(ui.ctx());
    let p = &tokens.p;
    let galley =
        ui.painter().layout_no_wrap(text.to_owned(), tokens.font(11.0, Weight::Medium, true), p.text_primary);
    let cap = Rect::from_min_size(at, galley.size() + Vec2::new(12.0, 4.0));
    let painter = ui.painter();
    paint::fill(painter, cap, tokens.p.chip(4.0), &tokens, Role::BgCard, 1.0);
    painter.rect_stroke(cap, tokens.p.chip(4.0), p.line(), StrokeKind::Inside);
    painter.galley(cap.min + vec2(6.0, 2.0), galley, p.text_primary);
    cap
}

pub fn key_cap_size(ui: &Ui, text: &str) -> Vec2 {
    let font = Tokens::of(ui.ctx()).font(11.0, Weight::Medium, true);
    ui.painter().layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE).size() + Vec2::new(12.0, 4.0)
}

/// The stored name of a key, `None` for one that only changes others (Ctrl on its own is not a hotkey yet). In
/// a window egui sends the modifier keys as keys too, so the first key pressed of Ctrl+M is Ctrl.
fn key_name(key: Key) -> Option<String> {
    let name = match key {
        Key::ShiftLeft
        | Key::ShiftRight
        | Key::ControlLeft
        | Key::ControlRight
        | Key::AltLeft
        | Key::AltRight
        | Key::SuperLeft
        | Key::SuperRight => return None,
        Key::PageUp => "page up",
        Key::PageDown => "page down",
        Key::ArrowUp => "up",
        Key::ArrowDown => "down",
        Key::ArrowLeft => "left",
        Key::ArrowRight => "right",
        Key::Minus => "-",
        Key::Equals => "=",
        Key::Plus => "+",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Slash => "/",
        Key::Semicolon => ";",
        Key::Colon => ":",
        Key::Backslash => "\\",
        Key::Pipe => "|",
        Key::Questionmark => "?",
        Key::Exclamationmark => "!",
        Key::OpenBracket | Key::OpenCurlyBracket => "[",
        Key::CloseBracket | Key::CloseCurlyBracket => "]",
        Key::Backtick => "`",
        Key::Quote => "'",
        Key::CapsLock => "caps lock",
        Key::NumLock => "num lock",
        Key::ScrollLock => "scroll lock",
        Key::PrintScreen => "print",
        Key::MediaPlayPause => "xf86audioplay",
        Key::MediaTrackNext => "xf86audionext",
        Key::MediaTrackPrevious => "xf86audioprev",
        Key::MediaStop => "xf86audiostop",
        Key::AudioVolumeMute => "xf86audiomute",
        Key::AudioVolumeDown => "xf86audiolowervolume",
        Key::AudioVolumeUp => "xf86audioraisevolume",
        other => return Some(other.name().trim_start_matches("Num").to_lowercase()),
    };
    Some(name.to_owned())
}

/// The modifiers of a combo in the stored form. egui has no place for Super on Linux, so it comes apart.
fn modifier_names(modifiers: Modifiers, logo: bool) -> Vec<&'static str> {
    let held =
        [(logo, "windows"), (modifiers.ctrl, "ctrl"), (modifiers.alt, "alt"), (modifiers.shift, "shift")];
    held.into_iter().filter(|(on, _)| *on).map(|(_, name)| name).collect()
}

/// The combo a key press makes while a hotkey is being recorded, in the stored form (`ctrl+shift+space`).
/// `logo` says whether Super is held.
pub fn combo_of(modifiers: Modifiers, logo: bool, key: Key) -> Option<String> {
    if key == Key::Escape {
        return None;
    }
    let mut parts = modifier_names(modifiers, logo);
    let name = key_name(key)?;
    parts.push(&name);
    Some(keys::normalize(&parts.join("+")))
}

/// With Shift held `1` types `!`, but a bind names the key and not what it types (Hyprland looks keys up without
/// their Shift), so a symbol that needs Shift goes back to the key it is on where the system says which.
fn without_shift(key: Key, physical: Option<Key>, modifiers: Modifiers) -> Key {
    let shifted = matches!(
        key,
        Key::Plus
            | Key::Colon
            | Key::Pipe
            | Key::Questionmark
            | Key::Exclamationmark
            | Key::OpenCurlyBracket
            | Key::CloseCurlyBracket
    );
    if shifted && modifiers.shift { physical.unwrap_or(key) } else { key }
}

/// What the recorder remembers from one frame to the next.
#[derive(Debug, Clone, Copy, Default)]
struct Recorder {
    pass: u64,
    /// The modifiers held since the last time none was, and whether a key was pressed with them.
    held: Modifiers,
    logo: bool,
    used: bool,
}

fn recorder_id() -> egui::Id {
    egui::Id::unique("lum-hotkey-recorder")
}

/// What a recording hotkey field reads from this frame's input: nothing yet, or the first key or extra mouse
/// button pressed. Escape gives up and answers `Some(None)`. What was pressed is used up, so the Esc that ends a
/// recording does not close the dialog or the overlay around it as well.
pub fn recorded_key(ui: &Ui) -> Option<Option<String>> {
    recorded(ui, false)
}

/// [`recorded_key`] for a hotkey that may be a modifier on its own (Screen Doodle's Alt): it counts once it is let
/// go without another key.
pub fn recorded_key_or_modifier(ui: &Ui) -> Option<Option<String>> {
    recorded(ui, true)
}

fn recorded(ui: &Ui, bare_modifier: bool) -> Option<Option<String>> {
    let pass = window::root_pass(ui.ctx());
    let mut memory = ui.ctx().data(|d| d.get_temp::<Recorder>(recorder_id())).filter(|r| r.pass + 1 >= pass);
    let buttons = window::take_raw_buttons();
    // presses from before the recording started are not part of it
    let button = memory.and_then(|_| buttons.iter().rev().find(|b| b.code >= 0x112).copied());
    let logo = window::logo_held();
    let memory = memory.get_or_insert_default();
    memory.pass = pass;

    let mut answer = None;
    ui.input_mut(|i| {
        let mut events = std::mem::take(&mut i.events);
        for event in &events {
            match event {
                Event::Key { key: Key::Escape, pressed: true, repeat: false, .. } => answer = Some(None),
                Event::Key { key, physical_key, pressed: true, repeat: false, modifiers } => {
                    let key = without_shift(*key, *physical_key, *modifiers);
                    let combo = combo_of(*modifiers, logo, key);
                    memory.used |= combo.is_some();
                    answer = combo.map(Some);
                }
                // the system hands these over as what they do, not as keys
                Event::Copy => answer = Some(combo_of(i.modifiers | Modifiers::CTRL, logo, Key::C)),
                Event::Cut => answer = Some(combo_of(i.modifiers | Modifiers::CTRL, logo, Key::X)),
                Event::Paste(_) => answer = Some(combo_of(Modifiers::CTRL, logo, Key::V)),
                Event::ModifiersChanged(now) => memory.held |= *now,
                _ => {}
            }
            if answer.is_some() {
                break;
            }
        }
        events.retain(|e| {
            !matches!(e, Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_))
        });
        i.events = events;
        memory.logo |= logo;
        if answer.is_none()
            && let Some(button) = button
        {
            let mut parts: Vec<String> =
                modifier_names(i.modifiers, button.logo).into_iter().map(str::to_owned).collect();
            parts.push(format!("mouse:{}", button.code));
            answer = Some(Some(keys::normalize(&parts.join("+"))));
        }
        if answer.is_none() && !logo && !i.modifiers.any() {
            let names = modifier_names(memory.held, memory.logo);
            if bare_modifier && !memory.used && names.len() == 1 {
                answer = Some(Some(names[0].to_owned()));
            }
            *memory = Recorder { pass, ..Recorder::default() };
        }
    });
    let memory = *memory;
    ui.ctx().data_mut(|d| {
        if answer.is_some() {
            d.remove::<Recorder>(recorder_id());
        } else {
            d.insert_temp(recorder_id(), memory);
        }
    });
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps() {
        assert_eq!(pretty_parts("ctrl+shift+space"), ["Ctrl", "Shift", "Space"]);
        let win = if cfg!(windows) { "Win" } else { "Super" };
        assert_eq!(pretty_parts("super + m"), [win, "M"]);
        assert_eq!(pretty_parts("ctrl+page up"), ["Ctrl", "PgUp"]);
        assert!(pretty_parts("").is_empty());
    }

    fn press(key: Key, physical_key: Option<Key>, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key, pressed: true, repeat: false, modifiers }
    }

    /// Records through `frames` of events, one after the other, until there is an answer.
    fn record(frames: Vec<Vec<Event>>, bare: bool) -> Option<Option<String>> {
        let ctx = egui::Context::default();
        for events in std::iter::once(Vec::new()).chain(frames) {
            let mut answer = None;
            let input = egui::RawInput { events, ..Default::default() };
            let _ = crate::headless_pass(&ctx, input, |ui| {
                answer = recorded(ui, bare);
                let left = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { .. })));
                assert!(!left, "the recorder uses the keys up");
            });
            if answer.is_some() {
                return answer;
            }
        }
        None
    }

    #[test]
    fn a_combo_waits_for_its_key() {
        let ctrl = Modifiers::CTRL;
        // in a window Ctrl arrives as a key of its own first
        let first = press(Key::ControlLeft, Some(Key::ControlLeft), Modifiers::NONE);
        assert_eq!(record(vec![vec![first.clone(), Event::ModifiersChanged(ctrl)]], false), None);
        let frames = vec![vec![first, Event::ModifiersChanged(ctrl)], vec![press(Key::M, None, ctrl)]];
        assert_eq!(record(frames, false), Some(Some("ctrl+m".into())));
        assert_eq!(record(vec![vec![press(Key::Escape, None, Modifiers::NONE)]], false), Some(None));
        assert_eq!(
            record(vec![vec![Event::ModifiersChanged(ctrl), Event::Copy]], false).flatten().as_deref(),
            Some("ctrl+c")
        );
    }

    #[test]
    fn super_is_part_of_the_combo() {
        assert_eq!(combo_of(Modifiers::NONE, true, Key::K).as_deref(), Some("windows+k"));
        assert_eq!(combo_of(Modifiers::ALT, true, Key::ArrowLeft).as_deref(), Some("windows+alt+left"));
        let win = if cfg!(windows) { "Win" } else { "Super" };
        assert_eq!(pretty_parts("windows+k"), [win, "K"]);
    }

    #[test]
    fn every_symbol_egui_knows_is_a_key_that_can_be_bound() {
        for key in [Key::Plus, Key::Colon, Key::Pipe, Key::Questionmark, Key::Exclamationmark] {
            let combo = combo_of(Modifiers::CTRL, false, key).expect("a combo");
            assert_eq!(keys::validate(&combo, hotkeys::Os::Linux), "", "{combo}");
        }
        let shift = Modifiers::SHIFT;
        let frames = vec![vec![press(Key::Exclamationmark, Some(Key::Num1), shift)]];
        assert_eq!(record(frames, false), Some(Some("shift+1".into())), "Shift+1, not Shift+!");
    }

    #[test]
    fn a_modifier_alone_counts_only_where_it_may_and_once_let_go() {
        let alt = vec![Event::ModifiersChanged(Modifiers::ALT)];
        let up = vec![Event::ModifiersChanged(Modifiers::NONE)];
        assert_eq!(record(vec![alt.clone()], true), None, "still held");
        assert_eq!(record(vec![alt.clone(), up.clone()], true), Some(Some("alt".into())));
        assert_eq!(record(vec![alt, up], false), None);
    }
}
