//! Ghost Vault (Python's `modules/vault.py`): encrypted file storage with a real password, a decoy password and
//! a recovery key. The storage and crypto are lum-vault's, on a thread of its own; this is the flow around it
//! (create, unlock, forgot password) and the window.
//!
//! The vault runs as your normal user: an elevated Luminescent refuses to open it, and a folder that can not be
//! written to gets a clear message pointing at Settings → Ghost Vault.

pub mod window;

use std::path::PathBuf;

use egui::{Context, Id};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_vault::VaultStore;
use lum_vault::service::{Event, Finished, Job, Vault};

use crate::dialog::{AskDialog, DialogWindow, Icon, Outcome};
use crate::password::{Answer, PasswordDialog, RecoveryKeyDialog, Secret};
use crate::widgets::DimOverlay;
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};
use window::{Act, VaultWindow};

/// How many wrong passwords in a row before the unlock dialog gives up, as Python's five tries.
const TRIES: u32 = 5;

#[derive(Debug)]
enum Cmd {
    Open,
    Add(Vec<PathBuf>),
}

/// Where opening the vault has got to.
#[derive(Debug, Default)]
enum Stage {
    #[default]
    Closed,
    /// The vault thread is looking at the folder.
    Starting,
    Message(DialogWindow, Then),
    Create(PasswordDialog),
    Decoy(PasswordDialog, Secret),
    Creating(PasswordDialog),
    Recovery(RecoveryKeyDialog, Then),
    Unlock(PasswordDialog, u32),
    AskRecovery(DialogWindow),
    Recovering(DialogWindow),
    NewPassword(PasswordDialog),
    Open,
}

/// What comes after a message or the recovery key.
#[derive(Debug)]
enum Then {
    Close,
    Window,
    Unlock(u32),
    /// Show this recovery key, then the window.
    Key(Box<RecoveryKeyDialog>),
}

pub struct VaultModule {
    services: Services,
    inbox: Inbox<Cmd>,
    live: bool,
    vault: Option<Vault>,
    stage: Stage,
    window: Option<VaultWindow>,
    screen: Option<crate::window::Screen>,
    lock_minutes: i64,
    thumbnails: bool,
    folder: PathBuf,
    out: PathBuf,
    passes: u32,
}

impl std::fmt::Debug for VaultModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultModule").field("stage", &self.stage).finish_non_exhaustive()
    }
}

fn message(title: &str, text: &str, icon: Icon, screen: Option<crate::window::Screen>) -> DialogWindow {
    let id = Id::unique(("vault-message", title, text));
    let dialog = if icon == Icon::Critical {
        AskDialog::error(id, title, text)
    } else {
        AskDialog::message(id, title, text, icon)
    };
    DialogWindow::new(dialog, screen)
}

impl VaultModule {
    /// `live` is false for --smoke and --bench-startup: the vault folder is then a stand-in inside the data
    /// folder, so a real vault is never opened, written or deleted.
    pub fn new(services: &Services, live: bool) -> VaultModule {
        VaultModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            live,
            vault: None,
            stage: Stage::Closed,
            window: None,
            screen: None,
            lock_minutes: 5,
            thumbnails: true,
            folder: PathBuf::new(),
            out: PathBuf::new(),
            passes: 3,
        }
    }

    /// Anything of the vault on screen: a dialog or the window.
    pub fn is_open(&self) -> bool {
        !matches!(self.stage, Stage::Closed)
    }

    pub fn window_open(&self) -> bool {
        self.window.is_some()
    }

    fn open(&mut self) {
        match self.stage {
            Stage::Open => {
                if let Some(w) = &mut self.window {
                    w.panel.open();
                }
                return;
            }
            Stage::Closed => {}
            // a dialog of ours is already up
            _ => return,
        }
        let screens = crate::window::screens();
        self.screen = crate::window::cursor_screen(&screens).and_then(|i| screens.get(i).cloned());
        if self.live && lum_platform::system::elevated() {
            let text = "Luminescent is running as an administrator. The vault only opens as your normal user, \
                        so its files stay yours: start Luminescent normally to use it.";
            self.stage = Stage::Message(
                message("Ghost Vault", text, Icon::Critical, self.screen.clone()),
                Then::Close,
            );
            return;
        }
        if self.folder.as_os_str().is_empty() {
            let text = "No vault folder is set. Pick one in Settings → Ghost Vault.";
            self.stage = Stage::Message(
                message("Ghost Vault", text, Icon::Critical, self.screen.clone()),
                Then::Close,
            );
            return;
        }
        let store = VaultStore::new(&self.folder, &self.out, self.passes);
        let services = self.services.clone();
        match Vault::start(store, Box::new(move || services.wake())) {
            Ok(vault) => {
                self.vault = Some(vault);
                self.stage = Stage::Starting;
            }
            Err(e) => {
                let text = format!("Could not start the vault: {e}");
                self.stage = Stage::Message(
                    message("Ghost Vault", &text, Icon::Critical, self.screen.clone()),
                    Then::Close,
                );
            }
        }
    }

    fn send(&self, job: Job) {
        if let Some(vault) = &self.vault {
            vault.send(job);
        }
    }

    /// Locks and lets the vault thread end. Away from the UI thread: wiping temporary copies takes as long as
    /// their size.
    fn close(&mut self) {
        self.stage = Stage::Closed;
        if let Some(mut window) = self.window.take() {
            window.forget_pictures();
        }
        if let Some(vault) = self.vault.take() {
            let ended = std::thread::Builder::new().name("vault-close".into()).spawn(move || vault.finish());
            if let Err(e) = ended {
                tracing::warn!("could not hand the vault's locking to a thread: {e}");
            }
        }
    }

    fn unlock_dialog(&self, tries: u32, snap: &lum_vault::service::Snapshot) -> Stage {
        let forgot = snap.has_recovery || snap.old_format;
        Stage::Unlock(
            PasswordDialog::new("Unlock Ghost Vault", "Password:")
                .forgot(forgot)
                .on_screen(self.screen.clone()),
            tries,
        )
    }

    fn open_window(&mut self, ctx: &Context, mode: lum_vault::Mode) {
        let screen = self.screen.clone().unwrap_or_else(|| crate::window::fallback_screen(ctx));
        self.window = Some(VaultWindow::new(mode, screen.work, self.lock_minutes, self.thumbnails));
        self.stage = Stage::Open;
    }

    fn after(&mut self, ctx: &Context, then: Then) {
        let snap = self.vault.as_ref().map(|v| v.snapshot().clone()).unwrap_or_default();
        match then {
            Then::Close => self.close(),
            Then::Window => match snap.mode {
                Some(mode) => self.open_window(ctx, mode),
                None => self.close(),
            },
            Then::Unlock(tries) => self.stage = self.unlock_dialog(tries, &snap),
            Then::Key(dialog) => self.stage = Stage::Recovery(*dialog, Then::Window),
        }
    }

    /// One frame of the opening flow: the dialog showing, and the vault thread's answers.
    fn flow(&mut self, ctx: &Context) {
        let Some(vault) = &self.vault else {
            if let Stage::Message(d, _) = &mut self.stage
                && d.show(ctx) != Outcome::Open
            {
                self.stage = Stage::Closed;
            }
            return;
        };
        let snap = vault.snapshot().clone();
        let events = vault.take_events();
        let screen = self.screen.clone();
        let stage = std::mem::take(&mut self.stage);
        self.stage = match stage {
            Stage::Starting if !snap.ready => Stage::Starting,
            Stage::Starting => match &snap.not_writable {
                Some(err) => {
                    let text = format!(
                        "The vault folder cannot be written to:\n{}\n\n{err}\n\nPick a folder that does not need admin \
                         rights in Settings → Ghost Vault.",
                        self.folder.display()
                    );
                    Stage::Message(message("Ghost Vault", &text, Icon::Critical, screen), Then::Close)
                }
                None if !snap.exists => Stage::Create(
                    PasswordDialog::new("Create vault password", "Choose a strong password:")
                        .confirm()
                        .on_screen(screen),
                ),
                None => self.unlock_dialog(0, &snap),
            },
            Stage::Message(mut d, then) => {
                if d.show(ctx) == Outcome::Open {
                    Stage::Message(d, then)
                } else {
                    self.after(ctx, then);
                    return;
                }
            }
            Stage::Create(mut d) => match d.show(ctx) {
                Answer::Ok(password) => Stage::Decoy(
                    PasswordDialog::new(
                        "Decoy password (optional)",
                        "Optional: a second password that opens a separate, innocent-looking vault.\nLeave empty to skip.",
                    )
                    .confirm()
                    .allow_empty()
                    .on_screen(screen),
                    password,
                ),
                Answer::Open => Stage::Create(d),
                _ => {
                    self.close();
                    return;
                }
            },
            Stage::Decoy(mut d, password) => match d.show(ctx) {
                Answer::Open => Stage::Decoy(d, password),
                answer => {
                    let decoy = match answer {
                        Answer::Ok(decoy) if !decoy.is_empty() => Some(decoy),
                        _ => None,
                    };
                    self.send(Job::Create { password, decoy });
                    d.set_busy(Some("Creating the vault…"));
                    Stage::Creating(d)
                }
            },
            Stage::Creating(mut d) => {
                d.show(ctx);
                match events.into_iter().find(|e| matches!(e, Event::Created { .. } | Event::Failed(_))) {
                    Some(Event::Created { recovery_key, saved_to }) => {
                        Stage::Recovery(RecoveryKeyDialog::new(&recovery_key, &saved_to, screen), Then::Window)
                    }
                    Some(Event::Failed(e)) => Stage::Message(
                        message("Ghost Vault", &format!("Could not create the vault:\n{e}"), Icon::Critical, screen),
                        Then::Close,
                    ),
                    _ => Stage::Creating(d),
                }
            }
            Stage::Recovery(mut d, then) => {
                if d.show(ctx) == Outcome::Open {
                    Stage::Recovery(d, then)
                } else {
                    self.after(ctx, then);
                    return;
                }
            }
            Stage::Unlock(mut d, tries) => {
                let answer = d.show(ctx);
                let event = events.into_iter().find(|e| {
                    matches!(e, Event::Unlocked { .. } | Event::WrongPassword | Event::Failed(_))
                });
                match (answer, event) {
                    (_, Some(Event::Unlocked { mode, upgraded })) => match upgraded {
                        Some((key, saved_to)) => {
                            let text = "Your vault was upgraded to the new format. A recovery key has been created; \
                                        keep it somewhere safe.";
                            let note = message("Vault upgraded", text, Icon::Information, screen.clone());
                            let key = RecoveryKeyDialog::new(&key, &saved_to, screen);
                            Stage::Message(note, Then::Key(Box::new(key)))
                        }
                        None => {
                            self.open_window(ctx, mode);
                            return;
                        }
                    },
                    (_, Some(Event::WrongPassword)) => {
                        let tries = tries + 1;
                        let then = if tries >= TRIES { Then::Close } else { Then::Unlock(tries) };
                        Stage::Message(message("Ghost Vault", "Incorrect password.", Icon::Critical, screen), then)
                    }
                    (_, Some(Event::Failed(e))) => Stage::Message(
                        message("Ghost Vault", &format!("Could not unlock the vault:\n{e}"), Icon::Critical, screen),
                        Then::Close,
                    ),
                    (Answer::Ok(password), _) => {
                        self.send(Job::Unlock(password));
                        d.set_busy(Some("Unlocking…"));
                        Stage::Unlock(d, tries)
                    }
                    (Answer::Forgot, _) => {
                        if snap.has_recovery {
                            let ask = AskDialog::ask_text(
                                Id::unique("vault-recovery-key"),
                                "Recovery",
                                "Enter your recovery key (XXXX-XXXX-…):",
                                "",
                            );
                            Stage::AskRecovery(DialogWindow::new(ask, screen))
                        } else {
                            let text = "This vault has no recovery key file (.recovery). It was created before \
                                        recovery keys worked; the password is the only way in.";
                            Stage::Message(message("Ghost Vault", text, Icon::Critical, screen), Then::Close)
                        }
                    }
                    (Answer::Cancelled, _) => {
                        self.close();
                        return;
                    }
                    (Answer::Open, _) => Stage::Unlock(d, tries),
                }
            }
            Stage::AskRecovery(mut d) => match d.show(ctx) {
                Outcome::Open => Stage::AskRecovery(d),
                Outcome::Accepted(_) if !d.dialog.text().trim().is_empty() => {
                    self.send(Job::Recover(Secret::new(d.dialog.text().to_owned())));
                    d.dialog.set_message("Checking the recovery key…");
                    Stage::Recovering(d)
                }
                _ => {
                    self.close();
                    return;
                }
            },
            Stage::Recovering(d) => {
                match events.into_iter().find(|e| matches!(e, Event::Recovered | Event::RecoveryRefused | Event::Failed(_)))
                {
                    Some(Event::Recovered) => Stage::NewPassword(
                        PasswordDialog::new("Set a new password", "New password:").confirm().on_screen(screen),
                    ),
                    Some(Event::RecoveryRefused) => Stage::Message(
                        message("Ghost Vault", "That recovery key is not valid for this vault.", Icon::Critical, screen),
                        Then::Close,
                    ),
                    Some(Event::Failed(e)) => {
                        Stage::Message(message("Ghost Vault", &e, Icon::Critical, screen), Then::Close)
                    }
                    _ => Stage::Recovering(d),
                }
            }
            Stage::NewPassword(mut d) => match d.show(ctx) {
                Answer::Open => Stage::NewPassword(d),
                Answer::Ok(password) => {
                    self.send(Job::SetPassword(password));
                    Stage::Message(
                        message("Ghost Vault", "Password reset. The vault is unlocked.", Icon::Information, screen),
                        Then::Window,
                    )
                }
                // as in Python, the vault is unlocked by the key whether or not a new password is set
                _ => {
                    self.after(ctx, Then::Window);
                    return;
                }
            },
            Stage::Open => Stage::Open,
            Stage::Closed => Stage::Closed,
        };
    }

    fn window(&mut self, ctx: &Context) {
        let Some(vault) = &self.vault else { return };
        let snap = vault.snapshot().clone();
        let events = vault.take_events();
        let Some(window) = &mut self.window else { return };
        let mut acts = Vec::new();
        for event in events {
            match event {
                Event::Done(Finished::Decrypted { folder, temp }) => {
                    open_path(&folder);
                    window.note = if temp {
                        "Temporary copies are wiped when the vault locks.".into()
                    } else {
                        String::new()
                    };
                }
                Event::Done(_) => window.note.clear(),
                Event::Opened(path) => {
                    if let Err(e) = lum_platform::runner::open_path(&path.to_string_lossy()) {
                        let name =
                            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        window.show_message("Vault", &format!("Could not open {name}:\n{e}"), true);
                    }
                }
                Event::Failed(e) => window.show_message("Vault", &format!("Operation failed:\n{e}"), true),
                Event::PasswordChanged => window.show_message("Vault", "Password changed.", false),
                Event::DecoySet => window.show_message("Vault", "Decoy password set.", false),
                Event::RecoveryKey(key) => window.show_recovery_key(&key),
                _ => {}
            }
        }
        // the dim behind the window, as Python's DimOverlay: a click on it locks
        let screens: Vec<_> = self.screen.iter().cloned().collect();
        if (DimOverlay { opacity: 0.35, click_through: false }).show(ctx, &screens) && !window.has_dialog() {
            acts.push(Act::Close);
        }
        window.show(ctx, &snap, &mut acts);
        if !window.panel.is_open() {
            acts.push(Act::Close);
        }
        for act in acts {
            match act {
                Act::Job(job) => self.send(job),
                Act::Browse => {
                    let inbox = self.inbox.clone();
                    let request = lum_platform::dialogs::Request::new("Add files to the vault");
                    lum_platform::dialogs::open_files(request, move |paths| {
                        if !paths.is_empty() {
                            inbox.push(Cmd::Add(paths));
                        }
                    });
                }
                Act::OpenFolder(path) => open_path(&path),
                Act::OpenSettings => self.services.send(Request::OpenSettings("vault".into())),
                Act::Close => {
                    // locking wipes the key: a job still encrypting would fail half-way, after it may already have
                    // securely deleted originals, so the vault locks as soon as it finishes instead
                    if snap.busy.is_some() {
                        if let Some(w) = &mut self.window {
                            w.close_pending = true;
                            w.panel.open();
                        }
                    } else {
                        self.close();
                        return;
                    }
                }
            }
        }
        if let Some(w) = &self.window
            && w.close_pending
            && snap.busy.is_none()
        {
            self.close();
        }
    }
}

fn open_path(path: &std::path::Path) {
    if let Err(e) = lum_platform::runner::open_path(&path.to_string_lossy()) {
        tracing::warn!("could not open {}: {e}", path.display());
    }
}

impl Module for VaultModule {
    fn key(&self) -> &'static str {
        "vault"
    }

    fn title(&self) -> &'static str {
        "Ghost Vault"
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx);
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        // the launcher quitting: let a running operation finish, then lock
        self.stage = Stage::Closed;
        self.window = None;
        if let Some(vault) = self.vault.take() {
            vault.finish();
        }
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx);
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![self.inbox.action("open", "Open Ghost Vault", || Cmd::Open)]
    }
}

impl VaultModule {
    fn read_settings(&mut self, cx: &ModuleCx<'_>) {
        let s = &cx.settings;
        self.lock_minutes = s.get_i64("vault.lock_minutes").unwrap_or(5);
        self.thumbnails = s.get_bool("vault.thumbnails", true);
        self.passes = s.get_i64("vault.secure_delete_passes").unwrap_or(3).clamp(1, 10) as u32;
        if self.live {
            self.folder = PathBuf::from(s.get_str("vault.storage_path").unwrap_or_default());
            self.out = PathBuf::from(s.get_str("vault.decrypt_output").unwrap_or_default());
        } else {
            self.folder = self.services.data_file("smoke-vault");
            self.out = self.services.data_file("smoke-vault-out");
        }
    }
}

impl UiModule for VaultModule {
    fn binds(&self) -> Vec<Bind> {
        vec![Bind { setting: "hotkey", id: "open", label: "open vault" }]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "open" {
            self.inbox.push(Cmd::Open);
        }
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("open".into(), "Open Ghost Vault".into())]
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Open => self.open(),
                Cmd::Add(paths) => {
                    if let Some(w) = &mut self.window {
                        w.ask_add(paths);
                    }
                }
            }
        }
        if matches!(self.stage, Stage::Open) {
            self.window(cx.ctx);
        } else if self.is_open() {
            self.flow(cx.ctx);
        }
    }
}
