//! The calibration dialog (Python's `CalibrateDialog`): play music, measure it with a phone held at the ear,
//! type the phone's average, and the difference becomes this output device's calibration.

use egui::{Align, Context, Id, Layout};
use lum_audio::service::Snapshot;

use crate::dialog::{self, AskDialog, Outcome};
use crate::text::{Text, label};
use crate::theme::Tone;
use crate::widgets::{Button, SpinBox};

const INFO: &str = "1. Play music at the volume you normally use.\n\
2. Open a sound-meter app on your phone set to dB(A) (e.g. NIOSH SLM, Decibel X) and hold its microphone where \
your ear is. For headphones, press one ear cup against the phone.\n\
3. Reset the app's average (LAeq / AVG) and press Restart here at the same moment.\n\
4. After 20-30 seconds, type the app's average below and press Apply.\n\n\
This sets an offset for this output device only. It is a rough calibration, not a lab measurement.";

/// The dialog's layer where it is a layer of the desktop: the same as every dialog window, above everything
/// (it is opened from a panel that may itself be in the top layer).
pub const LAYER: crate::window::Layer = dialog::LAYER;

/// What the dialog asks of the layer-shell host: as a dialog window, the whole screen, the mouse everywhere
/// and the keys while it is open (the phone's average is typed into it).
pub fn layer_spec(screen: &crate::window::Screen) -> crate::window::LayerSpec {
    dialog::layer_spec(screen)
}

/// What the person did in the dialog this frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// Start measuring again.
    Restart,
    /// A measured calibration for this device.
    Apply(f64),
    /// Back to the default.
    Reset,
    Close,
}

/// A button: Apply needs checks against the measurement before it becomes an [`Act`].
enum Pressed {
    Apply,
    Act(Act),
}

#[derive(Debug)]
enum Ask {
    TooShort(AskDialog),
    Unusual(AskDialog, f64),
}

#[derive(Debug)]
pub struct Calibrate {
    id: Id,
    reading: f64,
    screen: Option<crate::window::Screen>,
    fresh: bool,
    ask: Option<Ask>,
}

impl Calibrate {
    /// `level`: the level showing now, the phone's likely reading.
    pub fn new(level: Option<f64>, screen: Option<crate::window::Screen>) -> Calibrate {
        Calibrate {
            id: Id::unique("hearing-calibrate"),
            reading: level.unwrap_or(75.0).clamp(30.0, 130.0),
            screen,
            fresh: true,
            ask: None,
        }
    }

    /// The device line and the live line.
    pub fn status(s: &Snapshot) -> (String, String) {
        let Some(device) = &s.device else { return ("No output device.".into(), String::new()) };
        let (cal, custom) = s.calibration;
        let line = format!(
            "Device: {} (currently {cal:.1} dB, {})",
            device.name,
            if custom { "calibrated" } else { "default" }
        );
        let cal = cal + s.headset_db;
        let (raw, secs) = s.calibration_measure;
        let live = match (raw, s.display_level) {
            (None, _) => "No sound yet. Play some audio.".to_owned(),
            (Some(raw), Some(now)) => {
                format!("Now {now:.0} dB · PC average since Restart {:.1} dB over {secs:.0} s", raw + cal)
            }
            (Some(raw), None) => format!("PC average since Restart {:.1} dB over {secs:.0} s", raw + cal),
        };
        (line, live)
    }

    /// Apply: what to do with the phone's reading, or a question first.
    fn apply(&mut self, s: &Snapshot) -> Option<Act> {
        let (raw, secs) = s.calibration_measure;
        let Some(raw) = raw.filter(|_| secs >= 5.0) else {
            self.ask = Some(Ask::TooShort(AskDialog::error(
                self.id.with("short"),
                "Calibrate",
                "Let it measure at least 5 seconds of audio first.",
            )));
            return None;
        };
        let value = ((self.reading - raw) * 10.0).round() / 10.0;
        if !(80.0..=135.0).contains(&value) {
            let text = format!(
                "That means {value:.0} dB at full volume, which is unusual (headphones are typically 100-120). \
                 Use it anyway?"
            );
            let ask = AskDialog::confirm(self.id.with("unusual"), "Calibrate", &text, "Yes", "No", false);
            self.ask = Some(Ask::Unusual(ask, value));
            return None;
        }
        Some(Act::Apply(value))
    }

    fn body(&mut self, ctx: &Context, s: &Snapshot) -> Option<Act> {
        if let Some(ask) = &mut self.ask {
            let (dialog, value) = match ask {
                Ask::TooShort(d) => (d, None),
                Ask::Unusual(d, v) => (d, Some(*v)),
            };
            match dialog.show(ctx) {
                Outcome::Open => return None,
                Outcome::Accepted(_) if value.is_some() => {
                    self.ask = None;
                    return value.map(Act::Apply);
                }
                _ => {
                    self.ask = None;
                    return None;
                }
            }
        }
        let (device, live) = Calibrate::status(s);
        let mut pressed = None;
        let reading = &mut self.reading;
        let (_, closed) = dialog::rounded(ctx, self.id, "Calibrate Hearing Guard", 480.0, |ui| {
            ui.add(Text::new(INFO).wrap());
            ui.add(label(device).tone(Tone::Secondary).wrap());
            ui.add(label(live).tone(Tone::Secondary));
            ui.horizontal(|ui| {
                ui.add(label("Phone average:"));
                ui.add(
                    SpinBox::new(reading, 30.0..=130.0)
                        .decimals(1)
                        .step(0.5)
                        .suffix(" dB")
                        .name("Phone average"),
                );
            });
            ui.horizontal(|ui| {
                if ui.add(Button::new("Use the default for this device")).clicked() {
                    pressed = Some(Pressed::Act(Act::Reset));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Button::primary("Apply")).clicked() {
                        pressed = Some(Pressed::Apply);
                    }
                    if ui.add(Button::ghost("Cancel")).clicked() {
                        pressed = Some(Pressed::Act(Act::Close));
                    }
                    if ui.add(Button::new("Restart")).clicked() {
                        pressed = Some(Pressed::Act(Act::Restart));
                    }
                });
            });
        });
        if pressed.is_none() && dialog::enter_saves(ctx) {
            pressed = Some(Pressed::Apply);
        }
        if closed {
            return Some(Act::Close);
        }
        match pressed? {
            Pressed::Apply => self.apply(s),
            Pressed::Act(act) => Some(act),
        }
    }

    /// Draws the dialog for this frame, in a window of its own over the screen with the mouse.
    pub fn show(&mut self, ctx: &Context, s: &Snapshot) -> Option<Act> {
        if ctx.embed_viewports() {
            return self.body(ctx, s);
        }
        let screen = self.screen.clone().unwrap_or_else(|| crate::window::fallback_screen(ctx));
        let title = lum_platform::desktop::cover_title(dialog::COVER_PREFIX, &screen.name);
        let builder = egui::ViewportBuilder::default()
            .with_title(title.clone())
            .with_app_id(lum_platform::desktop::APP_ID)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(true)
            .with_position(screen.rect.min)
            .with_inner_size(screen.rect.size());
        let viewport = egui::ViewportId::from_hash_of(self.id);
        let layered = crate::window::layer(ctx, viewport, layer_spec(&screen));
        let mut act = None;
        ctx.show_viewport_immediate(viewport, builder, |ui, _| {
            act = self.body(ui.ctx(), s);
        });
        let fresh = std::mem::take(&mut self.fresh);
        if !layered {
            crate::window::shown(ctx, &title, None, true);
            if fresh {
                crate::window::placer(ctx).focus(&title);
            }
        } else if fresh {
            crate::window::focus_layer(ctx, viewport);
        }
        act
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lum_audio::output::Device;

    #[test]
    fn the_dialog_is_a_dialog_window_layer() {
        let screen = crate::window::Screen {
            name: "DP-1".into(),
            rect: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1920.0, 1080.0)),
            work: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1920.0, 1080.0)),
            scale: 1.0,
        };
        assert_eq!(layer_spec(&screen), dialog::layer_spec(&screen));
        assert_eq!(LAYER, crate::window::Layer::Overlay);
    }

    #[test]
    fn the_lines_say_what_python_said() {
        let mut s = Snapshot::default();
        assert_eq!(Calibrate::status(&s).0, "No output device.");
        s.device = Some(Device { id: "x".into(), name: "Headphones".into(), ..Device::default() });
        s.calibration = (105.0, false);
        let (device, live) = Calibrate::status(&s);
        assert_eq!(device, "Device: Headphones (currently 105.0 dB, default)");
        assert_eq!(live, "No sound yet. Play some audio.");
        s.calibration_measure = (Some(-30.0), 12.4);
        s.display_level = Some(74.6);
        assert_eq!(Calibrate::status(&s).1, "Now 75 dB · PC average since Restart 75.0 dB over 12 s");
    }

    #[test]
    fn apply_checks_the_measurement() {
        let mut c = Calibrate::new(Some(80.0), None);
        let mut s = Snapshot { calibration_measure: (Some(-30.0), 3.0), ..Snapshot::default() };
        assert_eq!(c.apply(&s), None);
        assert!(matches!(c.ask, Some(Ask::TooShort(_))));
        s.calibration_measure = (Some(-30.0), 10.0);
        c.ask = None;
        assert_eq!(c.apply(&s), Some(Act::Apply(110.0)));
        c.reading = 40.0;
        assert_eq!(c.apply(&s), None, "70 dB at full volume is asked about");
        assert!(matches!(c.ask, Some(Ask::Unusual(_, v)) if v == 70.0));
    }
}
