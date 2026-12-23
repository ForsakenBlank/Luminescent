//! Password dialogs (Python's `PasswordDialog` and `RecoveryKeyDialog` in `modules/vault.py`): a password
//! with an optional confirm box, Show password, "Forgot password? Use recovery key", and the recovery key shown
//! once with Copy and Save to file.
//!
//! What was typed is wiped from memory when the dialog goes, egui's copy in the text box's state included.

use egui::{Align, Context, Id, Layout};
use zeroize::{Zeroize, Zeroizing};

use crate::dialog::{self, Outcome};
use crate::text::{Text, label};
use crate::theme::{DANGER, Tone};
use crate::widgets::{Button, Checkbox, TextInput};

pub type Secret = Zeroizing<String>;

/// What the person did in a password dialog this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Open,
    Ok(Secret),
    Cancelled,
    Forgot,
}

#[derive(Debug)]
pub struct PasswordDialog {
    id: Id,
    title: String,
    prompt: String,
    confirm: bool,
    allow_empty: bool,
    forgot: bool,
    password: Secret,
    again: Secret,
    show: bool,
    error: String,
    busy: Option<String>,
    screen: Option<crate::window::Screen>,
    fresh: bool,
}

impl PasswordDialog {
    pub fn new(title: &str, prompt: &str) -> PasswordDialog {
        PasswordDialog {
            id: Id::unique(("password-dialog", title)),
            title: title.to_owned(),
            prompt: prompt.to_owned(),
            confirm: false,
            allow_empty: false,
            forgot: false,
            password: Secret::default(),
            again: Secret::default(),
            show: false,
            error: String::new(),
            busy: None,
            screen: None,
            fresh: true,
        }
    }

    /// A second box that must match the first ("Confirm:").
    pub fn confirm(mut self) -> PasswordDialog {
        self.confirm = true;
        self
    }

    pub fn allow_empty(mut self) -> PasswordDialog {
        self.allow_empty = true;
        self
    }

    /// The "Forgot password? Use recovery key" button.
    pub fn forgot(mut self, forgot: bool) -> PasswordDialog {
        self.forgot = forgot;
        self
    }

    pub fn on_screen(mut self, screen: Option<crate::window::Screen>) -> PasswordDialog {
        self.screen = screen;
        self
    }

    /// While something works with the password (480 000 rounds take a moment), the dialog says so and its
    /// buttons wait.
    pub fn set_busy(&mut self, busy: Option<&str>) {
        self.busy = busy.map(str::to_owned);
    }

    pub fn set_error(&mut self, error: &str) {
        self.error = error.to_owned();
    }

    /// Empties the boxes for another try.
    pub fn clear(&mut self, ctx: &Context) {
        self.password.zeroize();
        self.again.zeroize();
        self.forget_boxes(ctx);
    }

    fn box_id(&self, n: u8) -> Id {
        self.id.with(("box", n))
    }

    /// egui keeps the text box's undo history; it holds what was typed, so it goes too.
    fn forget_boxes(&self, ctx: &Context) {
        ctx.data_mut(|d| {
            d.remove::<egui::text_edit::TextEditState>(self.box_id(1));
            d.remove::<egui::text_edit::TextEditState>(self.box_id(2));
        });
    }

    fn check(&mut self) -> Option<Secret> {
        if self.password.is_empty() && !self.allow_empty {
            self.error = "Password cannot be empty.".into();
            return None;
        }
        if self.confirm && *self.password != *self.again {
            self.error = "Passwords do not match.".into();
            return None;
        }
        Some(Zeroizing::new(std::mem::take(&mut *self.password)))
    }

    /// Draws the dialog inside the window being drawn (the vault window's own questions).
    pub fn show_here(&mut self, ctx: &Context) -> Answer {
        let mut pressed = None;
        let busy = self.busy.clone();
        // once: asked every frame, the first box took the keys back from "Confirm"
        let (ids, fresh) = ((self.box_id(1), self.box_id(2)), std::mem::take(&mut self.fresh));
        let (prompt, confirm, forgot) = (self.prompt.clone(), self.confirm, self.forgot);
        let (password, again, show, error) =
            (&mut self.password, &mut self.again, &mut self.show, &self.error);
        let (_, closed) = dialog::rounded(ctx, self.id, &self.title, 380.0, |ui| {
            ui.add_enabled_ui(busy.is_none(), |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.add(label(prompt).wrap());
                let mut field = TextInput::new(password).id(ids.0).name("Password");
                if !*show {
                    field = field.password();
                }
                let first = ui.add(field);
                if fresh {
                    first.request_focus();
                }
                let mut entered = first.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if confirm {
                    ui.add(label("Confirm:"));
                    let mut field = TextInput::new(again).id(ids.1).name("Confirm");
                    if !*show {
                        field = field.password();
                    }
                    let second = ui.add(field);
                    entered |= second.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                }
                ui.add(Checkbox::new(show, "Show password"));
                if entered {
                    pressed = Some(Answer::Open);
                }
            });
            match &busy {
                Some(text) => ui.add(Text::new(text.as_str()).px(11.0).tone(Tone::Secondary)),
                None => ui.add(Text::new(error.as_str()).px(11.0).colour(DANGER)),
            };
            ui.horizontal(|ui| {
                ui.add_enabled_ui(busy.is_none(), |ui| {
                    if forgot && ui.add(Button::ghost("Forgot password? Use recovery key")).clicked() {
                        pressed = Some(Answer::Forgot);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(Button::primary("OK")).clicked() {
                            pressed = Some(Answer::Open);
                        }
                        if ui.add(Button::ghost("Cancel")).clicked() {
                            pressed = Some(Answer::Cancelled);
                        }
                    });
                });
            });
        });
        if self.busy.is_some() {
            return Answer::Open;
        }
        let answer = match (closed, pressed) {
            (true, _) => Answer::Cancelled,
            // Enter or OK: `Open` stands for "check what was typed" here
            (false, Some(Answer::Open)) => match self.check() {
                Some(secret) => Answer::Ok(secret),
                None => Answer::Open,
            },
            (false, Some(other)) => other,
            (false, None) => Answer::Open,
        };
        if answer != Answer::Open {
            self.again.zeroize();
            self.forget_boxes(ctx);
            self.error.clear();
        }
        answer
    }

    /// Draws the dialog for this frame, in a window of its own over the screen with the mouse.
    pub fn show(&mut self, ctx: &Context) -> Answer {
        let (id, screen) = (self.id, self.screen.clone());
        let mut fresh = self.fresh;
        let answer = dialog::in_window(ctx, id, screen.as_ref(), &mut fresh, |ctx| self.show_here(ctx));
        self.fresh = fresh;
        answer
    }
}

impl Drop for PasswordDialog {
    fn drop(&mut self) {
        self.password.zeroize();
        self.again.zeroize();
    }
}

pub const RECOVERY_INFO: &str = "This key unlocks the vault if you forget the password. Store it somewhere safe \
(password manager, printed, another drive). Anyone with it can open the vault.";

/// What a recovery key file holds, as the Python app writes it.
pub fn recovery_file_text(key: &str) -> String {
    format!("GHOST VAULT RECOVERY KEY\n{key}\n")
}

/// The recovery key, shown once: Copy, Save to file… and I have saved it.
#[derive(Debug)]
pub struct RecoveryKeyDialog {
    id: Id,
    key: Secret,
    saved_to: String,
    screen: Option<crate::window::Screen>,
    fresh: bool,
}

impl RecoveryKeyDialog {
    /// `saved_to`: where a copy was written, when one was.
    pub fn new(key: &str, saved_to: &str, screen: Option<crate::window::Screen>) -> RecoveryKeyDialog {
        RecoveryKeyDialog {
            id: Id::unique(("recovery-key", saved_to)),
            key: Zeroizing::new(key.to_owned()),
            saved_to: saved_to.to_owned(),
            screen,
            fresh: true,
        }
    }

    /// Draws the dialog inside the window being drawn.
    pub fn show_here(&mut self, ctx: &Context) -> Outcome {
        let mut done = false;
        let (key, saved_to) = (self.key.as_str(), self.saved_to.as_str());
        let (_, closed) = dialog::rounded(ctx, self.id, "Vault recovery key", 460.0, |ui| {
            ui.add(Text::new(RECOVERY_INFO).wrap());
            ui.vertical_centered(|ui| {
                ui.add(Text::new(key).px(15.0).mono().spacing(0.06).sense(egui::Sense::click()))
                    .on_hover_text("The recovery key");
            });
            if !saved_to.is_empty() {
                ui.add(
                    Text::new(format!("A copy was written to:\n{saved_to}\nMove it somewhere safe."))
                        .px(11.0)
                        .tone(Tone::Secondary)
                        .wrap(),
                );
            }
            ui.horizontal(|ui| {
                let copied = Id::unique("lum-recovery-copied");
                let now = ui.input(|i| i.time);
                let left = ui.data(|d| d.get_temp::<f64>(copied)).map_or(0.0, |at| at + 2.0 - now);
                if left > 0.0 {
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
                }
                if ui.add(Button::new(if left > 0.0 { "Copied" } else { "Copy" })).clicked() {
                    ui.data_mut(|d| d.insert_temp(copied, now));
                    // the clipboard can wait on whoever owns it, so not on this thread
                    let text = Zeroizing::new(key.to_owned());
                    std::thread::spawn(move || {
                        if let Err(e) = lum_platform::clipboard::set_text(&text) {
                            tracing::warn!("could not copy the recovery key: {e}");
                        }
                    });
                }
                if ui.add(Button::new("Save to file…")).clicked() {
                    let text = Zeroizing::new(recovery_file_text(key));
                    let request = lum_platform::dialogs::Request::new("Save recovery key")
                        .file_name("vault_recovery.key")
                        .filter("Key file", &["key"]);
                    lum_platform::dialogs::save_file(request, move |path| {
                        if let Some(path) = path
                            && let Err(e) = std::fs::write(&path, text.as_bytes())
                        {
                            tracing::warn!("could not save the recovery key to {}: {e}", path.display());
                        }
                    });
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(Button::primary("I have saved it")).clicked() {
                        done = true;
                    }
                });
            });
        });
        if done || dialog::enter_saves(ctx) {
            Outcome::Accepted("I have saved it".into())
        } else if closed {
            Outcome::Cancelled
        } else {
            Outcome::Open
        }
    }

    pub fn show(&mut self, ctx: &Context) -> Outcome {
        let (id, screen) = (self.id, self.screen.clone());
        let mut fresh = self.fresh;
        let outcome = dialog::in_window(ctx, id, screen.as_ref(), &mut fresh, |ctx| self.show_here(ctx));
        self.fresh = fresh;
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn ready(ctx: &Context) {
        crate::fonts::install(ctx);
        crate::Tokens::dark().install(ctx);
    }

    #[test]
    fn empty_and_different_passwords_are_refused_and_a_match_is_given_back() {
        let mut dialog = PasswordDialog::new("Create vault password", "Choose a strong password:").confirm();
        let mut answers = Vec::new();
        let mut harness = Harness::new_ui(|ui| {
            let ctx = ui.ctx().clone();
            ready(&ctx);
            answers.push(dialog.show(&ctx));
        });
        harness.step();
        harness.get_by_label("OK").click();
        harness.step();
        harness.step();
        assert!(harness.query_by_label("Password cannot be empty.").is_some());
        harness.get_by_label("Password").focus();
        harness.step();
        harness.get_by_label("Password").type_text("one");
        harness.get_by_label("Confirm").focus();
        harness.step();
        harness.get_by_label("Confirm").type_text("two");
        harness.step();
        harness.get_by_label("OK").click();
        harness.step();
        harness.step();
        assert!(harness.query_by_label("Passwords do not match.").is_some());
        harness.get_by_label("Confirm").focus();
        harness.step();
        harness.key_press(egui::Key::Backspace);
        harness.key_press(egui::Key::Backspace);
        harness.key_press(egui::Key::Backspace);
        harness.get_by_label("Confirm").type_text("one");
        harness.step();
        harness.get_by_label("OK").click();
        harness.step();
        drop(harness);
        assert!(answers.contains(&Answer::Ok(Zeroizing::new("one".into()))));
    }

    #[test]
    fn forgot_and_cancel_answer_and_busy_waits() {
        let mut dialog = PasswordDialog::new("Unlock Ghost Vault", "Password:").forgot(true);
        let mut answers = Vec::new();
        let mut harness = Harness::new_ui(|ui| {
            let ctx = ui.ctx().clone();
            ready(&ctx);
            answers.push(dialog.show(&ctx));
        });
        harness.step();
        harness.get_by_label("Forgot password? Use recovery key").click();
        harness.step();
        drop(harness);
        assert!(answers.contains(&Answer::Forgot));

        let mut dialog = PasswordDialog::new("Unlock Ghost Vault", "Password:");
        dialog.set_busy(Some("Unlocking…"));
        let mut answers = Vec::new();
        let mut harness = Harness::new_ui(|ui| {
            let ctx = ui.ctx().clone();
            ready(&ctx);
            answers.push(dialog.show(&ctx));
        });
        harness.step();
        assert!(harness.query_by_label("Unlocking…").is_some());
        harness.get_by_label("Cancel").click();
        harness.step();
        drop(harness);
        assert!(answers.iter().all(|a| *a == Answer::Open), "nothing is answered while it works");
    }

    #[test]
    fn the_recovery_file_reads_like_pythons() {
        assert_eq!(recovery_file_text("AB12-CD34"), "GHOST VAULT RECOVERY KEY\nAB12-CD34\n");
    }

    #[test]
    fn the_second_box_can_be_typed_in_inside_another_window() {
        let ctx = Context::default();
        crate::setup(&ctx, crate::theme::Tokens::dark());
        let mut dialog = PasswordDialog::new("Change password", "New password:").confirm();
        let run = |dialog: &mut PasswordDialog, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut answer = Answer::Open;
            let _ = crate::headless_pass(&ctx, input, |ui| answer = dialog.show_here(ui.ctx()));
            answer
        };
        let text = |t: &str| vec![egui::Event::Text(t.to_owned())];
        run(&mut dialog, Vec::new());
        run(&mut dialog, text("pw"));
        ctx.memory_mut(|m| m.request_focus(dialog.box_id(2)));
        run(&mut dialog, Vec::new());
        run(&mut dialog, text("p"));
        run(&mut dialog, text("w"));
        assert_eq!((dialog.password.as_str(), dialog.again.as_str()), ("pw", "pw"));
    }
}
