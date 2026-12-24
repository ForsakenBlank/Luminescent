//! Ghost Vault (Python's `modules/vault.py`): encrypted file storage with a real password, a decoy password and
//! a recovery key. The storage and crypto are lum-vault's, on a thread of its own; this is the flow around it
//! (create, unlock, forgot password) and the window.
//!
//! The vault runs as your normal user: an elevated Luminescent refuses to open it, and a folder that can not be
//! written to gets a clear message pointing at Settings → Ghost Vault.

mod viewer;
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
    /// The computer goes to sleep, or a lock screen came up.
    Lock(&'static str),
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
    /// Waiting for the vault thread to save it.
    Resetting(PasswordDialog),
    Open,
}

/// What comes after a message or the recovery key.
#[derive(Debug)]
enum Then {
    Close,
    Window,
    Unlock(u32),
    /// Ask for the recovery key.
    Recover,
    /// Ask for the new password (again).
    NewPassword,
    /// Show this recovery key, then the window.
    Key(Box<RecoveryKeyDialog>),
}

/// Vaults of a module that was switched off, still finishing an operation or wiping their copies.
static CLOSING: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(Vec::new());

/// Waits until every vault is locked and its copies are gone (the app is quitting).
pub fn wait_for_closing() {
    let all = CLOSING.lock().map(|mut all| std::mem::take(&mut *all)).unwrap_or_default();
    for closing in all {
        let _ = closing.join();
    }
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
    /// `vault.view` and `vault.sort`.
    as_list: bool,
    sort: window::Sort,
    folder: PathBuf,
    out: PathBuf,
    passes: u32,
    options: Options,
    /// The thread that wipes the copies of a vault that was just closed.
    closing: Vec<std::thread::JoinHandle<()>>,
    /// Runs while the vault is open and asks the desktop about its lock screen; dropping this ends it.
    watching: Option<std::sync::mpsc::Sender<()>>,
}

/// The vault's switches in Settings.
#[derive(Debug, Clone, Copy, Default)]
struct Options {
    save_edits: bool,
    save_recovery_copy: bool,
    lock_on_sleep: bool,
    lock_on_screen_lock: bool,
    dim: bool,
    dim_click_locks: bool,
}

/// How often the lock screen is asked after. Hyprland's do not announce themselves anywhere.
const LOOK_AT_LOCK: std::time::Duration = std::time::Duration::from_secs(3);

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

fn recovery_question(screen: Option<crate::window::Screen>) -> DialogWindow {
    let ask = AskDialog::ask_text(
        Id::unique("vault-recovery-key"),
        "Recovery",
        "Enter your recovery key (XXXX-XXXX-…):",
        "",
    );
    DialogWindow::new(ask, screen)
}

fn new_password(screen: Option<crate::window::Screen>) -> PasswordDialog {
    PasswordDialog::new("Set a new password", "New password:").confirm().on_screen(screen)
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
            as_list: false,
            sort: window::Sort::Name,
            folder: PathBuf::new(),
            out: PathBuf::new(),
            passes: 3,
            options: Options::default(),
            closing: Vec::new(),
            watching: None,
        }
    }

    fn journal(&self) -> PathBuf {
        self.services.data_file("vault-copies.json")
    }

    /// Asks after the lock screen for as long as the vault is unlocked, off the UI thread.
    fn watch_lock_screen(&mut self) {
        if !(self.live && self.options.lock_on_screen_lock) {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let inbox = self.inbox.clone();
        let spawned = std::thread::Builder::new().name("vault-lock-screen".into()).spawn(move || {
            // ends when the vault closes and drops the other end
            while rx.recv_timeout(LOOK_AT_LOCK) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                match lum_platform::power::screen_locked() {
                    Some(true) => return inbox.push(Cmd::Lock("the screen was locked")),
                    Some(false) => {}
                    None => return,
                }
            }
        });
        match spawned {
            Ok(_) => self.watching = Some(tx),
            Err(e) => tracing::warn!("can not watch for the lock screen: {e}"),
        }
    }

    fn lock_now(&mut self, why: &str) {
        if !self.is_open() {
            return;
        }
        tracing::info!("locking the vault: {why}");
        let busy = self.vault.as_ref().is_some_and(|v| v.snapshot().busy.is_some());
        match &mut self.window {
            Some(w) if busy => w.close_pending = true,
            _ => self.close(),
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
        let mut store = VaultStore::new(&self.folder, &self.out, self.passes).with_journal(self.journal());
        store.save_edits = self.options.save_edits;
        store.save_recovery_copy = self.options.save_recovery_copy;
        if CLOSING.lock().is_ok_and(|mut all| {
            all.retain(|t| !t.is_finished());
            !all.is_empty()
        }) {
            let text = "The vault is still finishing what it was doing. Try again in a moment.";
            self.stage =
                Stage::Message(message("Ghost Vault", text, Icon::None, self.screen.clone()), Then::Close);
            return;
        }
        // the last vault may still be wiping its copies, and both would write the same list
        for closing in self.closing.drain(..) {
            let _ = closing.join();
        }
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
        self.watching = None;
        if let Some(mut window) = self.window.take() {
            window.forget_pictures();
        }
        if let Some(vault) = self.vault.take() {
            let ended = std::thread::Builder::new().name("vault-close".into()).spawn(move || vault.finish());
            match ended {
                Ok(thread) => self.closing.push(thread),
                Err(e) => tracing::warn!("could not hand the vault's locking to a thread: {e}"),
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
        let mut window = VaultWindow::new(mode, screen.work, self.lock_minutes, self.thumbnails);
        window.arrange(self.as_list, self.sort);
        if let Some(copy) = self.vault.as_ref().and_then(|v| v.snapshot().recovery_copy.clone()) {
            window.warn_of_recovery_copy(&copy);
        }
        self.window = Some(window);
        self.stage = Stage::Open;
        self.watch_lock_screen();
    }

    fn after(&mut self, ctx: &Context, then: Then) {
        let snap = self.vault.as_ref().map(|v| v.snapshot().clone()).unwrap_or_default();
        match then {
            Then::Close => self.close(),
            Then::Window => match snap.mode {
                Some(mode) => self.open_window(ctx, mode),
                None => self.close(),
            },
            Then::NewPassword => self.stage = Stage::NewPassword(new_password(self.screen.clone())),
            Then::Recover => self.stage = Stage::AskRecovery(recovery_question(self.screen.clone())),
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
                None if snap.parts_left => {
                    let mut text = format!(
                        "This folder has parts of a vault, but its key file (.master) is missing:\n{}\n\nPut .master \
                         back from a backup of the folder.",
                        self.folder.display()
                    );
                    if snap.has_recovery {
                        text.push_str(" Or press OK and open it with your recovery key.");
                    }
                    let then = if snap.has_recovery { Then::Recover } else { Then::Close };
                    Stage::Message(message("Ghost Vault", &text, Icon::Critical, screen), then)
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
                Answer::Ok(decoy) if decoy == password => {
                    d.set_error(&lum_vault::VaultError::SamePassword.to_string());
                    Stage::Decoy(d, password)
                }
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
                            Stage::AskRecovery(recovery_question(screen))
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
                    Some(Event::Recovered) => Stage::NewPassword(new_password(screen)),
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
                    d.set_busy(Some("Saving the password…"));
                    Stage::Resetting(d)
                }
                // as in Python, the vault is unlocked by the key whether or not a new password is set
                _ => {
                    self.after(ctx, Then::Window);
                    return;
                }
            },
            Stage::Resetting(mut d) => {
                d.show(ctx);
                match events.into_iter().find(|e| matches!(e, Event::PasswordChanged | Event::Failed(_))) {
                    Some(Event::PasswordChanged) => Stage::Message(
                        message("Ghost Vault", "Password reset. The vault is unlocked.", Icon::Information, screen),
                        Then::Window,
                    ),
                    Some(Event::Failed(e)) => Stage::Message(
                        message("Ghost Vault", &format!("The password was not changed:\n{e}"), Icon::Critical, screen),
                        Then::NewPassword,
                    ),
                    _ => Stage::Resetting(d),
                }
            }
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
                    window.note = if temp { copies_note(self.options.save_edits) } else { String::new() };
                    window.opened = true;
                }
                Event::Done(Finished::Added { left_alone }) if left_alone > 0 => {
                    let s = if left_alone == 1 { "" } else { "s" };
                    window.note =
                        format!("{left_alone} link{s} or special file{s} were left where they are.");
                }
                Event::Done(_) => window.note.clear(),
                Event::Warning(text) => window.show_message("Vault", &text, true),
                Event::Checked(0) => {
                    window.show_message("Check vault", "Nothing is lost: every file has a name.", false);
                }
                Event::Checked(n) => {
                    let text = format!(
                        "{n} file{} had lost their names and are back in the folder “Recovered”.",
                        if n == 1 { "" } else { "s" }
                    );
                    window.show_message("Check vault", &text, false);
                }
                Event::Opened(path) => {
                    window.opened = true;
                    window.note = copies_note(self.options.save_edits);
                    if let Err(e) = lum_platform::runner::open_path(&path.to_string_lossy()) {
                        let name =
                            path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        window.show_message("Vault", &format!("Could not open {name}:\n{e}"), true);
                    }
                }
                Event::Failed(e) => window.show_message("Vault", &format!("Operation failed:\n{e}"), true),
                Event::Viewed(view) => window.viewed(ctx, view),
                Event::PasswordChanged => window.show_message("Vault", "Password changed.", false),
                Event::DecoySet => window.show_message("Vault", "Decoy password set.", false),
                Event::RecoveryKey { key, saved_to } => window.show_recovery_key(&key, &saved_to),
                _ => {}
            }
        }
        // The dim behind the window, as Python's DimOverlay: a click on it locks. Not once a file is open in another
        // app, which it would be in front of, and not behind a vault that is a normal window: the desktop puts a
        // layer above every window, so the dim lay over the vault and a click on a file locked it.
        let behind = ctx.embed_viewports() || !crate::window::layers_on(ctx) || window.panel.is_layer();
        if self.options.dim && !window.opened && behind {
            let dim = DimOverlay { opacity: 0.35, click_through: !self.options.dim_click_locks };
            let screens: Vec<_> = self.screen.iter().cloned().collect();
            if dim.show(ctx, &screens) && !window.has_dialog() {
                acts.push(Act::Close);
            }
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
                Act::Arrange { as_list, sort } => {
                    (self.as_list, self.sort) = (as_list, sort);
                    let view = if as_list { "list" } else { "grid" };
                    for (key, value) in [("vault.view", view), ("vault.sort", sort.key())] {
                        self.services.send(Request::SetSetting { key: key.into(), value: value.into() });
                    }
                }
                Act::WarnOfLock => {
                    let text = if self.options.save_edits {
                        "Save what you opened from it: your changes go back into the vault, and the copies are wiped."
                    } else {
                        "Files you opened from it are wiped then, with any changes in them."
                    };
                    self.services.send(Request::Notify {
                        title: "Ghost Vault locks in 30 seconds".into(),
                        text: text.into(),
                        ms: 12_000,
                    });
                }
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

fn copies_note(save_edits: bool) -> String {
    if save_edits {
        "When the vault locks, your changes go back into it and the temporary copies are wiped.".into()
    } else {
        "Temporary copies are wiped when the vault locks.".into()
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
        // copies a crash or a power cut left behind
        let (journal, passes) = (self.journal(), self.passes);
        if journal.exists() {
            let wipe = std::thread::Builder::new().name("vault-wipe".into());
            match wipe.spawn(move || lum_vault::wipe_left_behind(&journal, passes)) {
                Ok(thread) => self.closing.push(thread),
                Err(e) => tracing::warn!("could not wipe the vault's old copies: {e}"),
            }
        }
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        // the launcher quitting: let a running operation finish, then lock
        // (switched off in Settings it is the same, and the window thread must not wait for a big file: the app does
        // that when it quits)
        self.close();
        if let Ok(mut all) = CLOSING.lock() {
            all.append(&mut self.closing);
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
        self.as_list = s.get_str("vault.view") == Some("list");
        self.sort = window::Sort::from_key(s.get_str("vault.sort").unwrap_or_default());
        self.passes = s.get_i64("vault.secure_delete_passes").unwrap_or(3).clamp(1, 10) as u32;
        self.options = Options {
            save_edits: s.get_bool("vault.save_edits_on_lock", true),
            save_recovery_copy: s.get_bool("vault.save_recovery_copy", false),
            lock_on_sleep: s.get_bool("vault.lock_on_sleep", true),
            lock_on_screen_lock: s.get_bool("vault.lock_on_screen_lock", true),
            dim: s.get_bool("vault.dim", true),
            dim_click_locks: s.get_bool("vault.dim_click_locks", true),
        };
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
    fn desktop_event(&mut self, event: &lum_platform::desktop::DesktopEvent) {
        use lum_platform::desktop::DesktopEvent;
        match event {
            // on waking as well: the computer may have been asleep before the first one was heard
            DesktopEvent::Sleeping | DesktopEvent::Woke if self.options.lock_on_sleep => {
                self.lock_now("the computer goes to sleep");
            }
            DesktopEvent::Locked if self.options.lock_on_screen_lock => {
                self.lock_now("the screen was locked");
            }
            _ => {}
        }
    }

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
                Cmd::Lock(why) => self.lock_now(why),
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
