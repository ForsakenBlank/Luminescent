//! The update check and the one-click update (`UpdateChecker`, `Updater` and their slots in `Launcher.py`).
//! GitHub is asked on the service threads; the answers come back through the mailbox.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lum_core::module::Notifier;
use lum_core::{APP_NAME, VERSION};
use lum_update::{Installed, Net, Program, Release};

use super::{App, AppMsg};

const DAY: Duration = Duration::from_secs(86_400);
const HOUR: Duration = Duration::from_secs(3600);
/// After a check that did not get through.
const AGAIN_AFTER: Duration = Duration::from_secs(600);

/// What the app knows about updates, and how it reaches GitHub and its own program folder.
pub struct Updates {
    net: Arc<dyn Net>,
    /// The folder this copy runs from, when it is a download that can replace itself.
    program: Option<Program>,
    /// Whether the folder around it may be written to, looked at once at the start.
    writable: bool,
    /// Where the Windows swap script is written.
    scripts: PathBuf,
    /// The newer release, once one was found.
    pub latest: Option<Release>,
    busy: bool,
    last_check: Option<Instant>,
    /// Checks in a row that did not reach GitHub.
    failed: u32,
}

impl Updates {
    /// The real network and the running program. A build from source, `--smoke` and `--bench-startup` get no
    /// program folder, and the last two no network either.
    pub fn new(live: bool) -> Updates {
        let net: Arc<dyn Net> = if live { Arc::new(lum_update::Web) } else { Arc::new(lum_update::Offline) };
        let program = if live { Program::current() } else { None };
        Updates::with(net, program, std::env::temp_dir())
    }

    pub fn with(net: Arc<dyn Net>, program: Option<Program>, scripts: PathBuf) -> Updates {
        let writable = program.as_ref().is_some_and(|p| lum_platform::instance::can_write(&p.container()));
        Updates { net, program, writable, scripts, latest: None, busy: false, last_check: None, failed: 0 }
    }

    /// A download in a folder this copy may write to (Python's `can_install`).
    pub fn can_install(&self) -> bool {
        self.program.is_some() && self.writable
    }

    pub fn program(&self) -> Option<&Program> {
        self.program.as_ref()
    }
}

/// The version before this one, when this one failed to start twice right after an update: the folders are swapped back,
/// and what to start is given back. It runs before anything else of the app, or it would fail like the rest.
#[cfg(unix)]
pub fn roll_back_a_broken_update(paths: &lum_core::Paths) -> Option<PathBuf> {
    let program = Program::current().filter(|p| p.old().is_dir())?;
    if !lum_core::guard::StartGuard::failing(&paths.start_file()) {
        return None;
    }
    let file = paths.settings_file();
    let mut saved = lum_core::store::load_json(&file)?;
    if saved["general"]["update_rollback"] == false {
        return None;
    }
    if let Err(e) = lum_update::roll_back(&program) {
        eprintln!("could not go back to the version before: {e}");
        return None;
    }
    let _ = std::fs::remove_file(paths.start_file());
    // it is not offered again
    if saved["general"].is_object() {
        saved["general"]["skip_version"] = format!("v{VERSION}").into();
        let _ = lum_core::store::save_json(&file, &saved, lum_core::pyjson::Style::indented(2));
    }
    lum_platform::notify::show_now(
        &format!("{APP_NAME} went back to the version before"),
        &format!(
            "{VERSION} did not start twice in a row. Settings → General → Updates has it if you want to try again."
        ),
        12_000,
        None,
    );
    Some(program.exe())
}

impl App {
    /// Once a day (and the first time half a minute after the start), unless Settings says not to or this is a
    /// test copy with its own data folder.
    pub(crate) fn check_updates(&mut self, force: bool) {
        if !force {
            let wanted = self.settings.get_bool("general.check_updates", true) && !self.paths.custom_home;
            // the timer goes off once a day: a few seconds early must not count as "already looked today"
            let recent = self.updates.last_check.is_some_and(|at| at.elapsed() < DAY - HOUR);
            if !wanted || recent {
                return;
            }
        }
        self.updates.last_check = Some(Instant::now());
        let net = self.updates.net.clone();
        self.background(move || {
            let found = lum_update::latest(net.as_ref(), VERSION).map_err(|e| e.to_string());
            AppMsg::UpdateFound(found, force)
        });
    }

    /// Settings → Updates asked for the list of releases.
    pub(crate) fn list_releases(&mut self) {
        let net = self.updates.net.clone();
        self.background(move || AppMsg::Releases(lum_update::list(net.as_ref()).map_err(|e| e.to_string())));
    }

    /// The answer to something you clicked shows even with notifications switched off.
    fn answer_to(&self, asked: bool, title: &str, text: &str, ms: u32) {
        if asked { self.notifier.toast(title, text, ms) } else { self.notifier.notify(title, text, ms) }
    }

    pub(super) fn update_found(&mut self, found: Result<Option<Release>, String>, force: bool) {
        match &found {
            Ok(_) => self.updates.failed = 0,
            // the network is often not up yet half a minute after logging in: a few more tries, not one a day
            Err(_) if !force => {
                self.updates.failed += 1;
                self.updates.last_check = None;
                if self.updates.failed <= 3
                    && let Some(runtime) = &self.runtime
                {
                    let mailbox = self.mailbox.clone();
                    runtime.spawn(async move {
                        tokio::time::sleep(AGAIN_AFTER).await;
                        mailbox.send(AppMsg::CheckUpdates);
                    });
                }
            }
            Err(_) => {}
        }
        match found {
            Ok(Some(release)) => {
                tracing::info!("update available: {}", release.tag);
                let skipped = self.settings.get_str("general.skip_version").unwrap_or_default();
                if !force && lum_core::version::same(&release.tag, skipped) {
                    // "Skip this version": the tray still offers it, but no reminder pops up
                    self.updates.latest = Some(release);
                    self.refresh_tray();
                    return;
                }
                self.notifier.offer(
                    force,
                    &format!("{APP_NAME} {} is out", release.tag),
                    &format!(
                        "You have {VERSION}. Settings → General → Updates (or tray → Update now) installs it and \
                         restarts. Your notes and settings are kept."
                    ),
                    15_000,
                    &[("Update now", "app:update"), ("What changed", "app:changes"), ("Skip", "app:skip")],
                );
                self.updates.latest = Some(release);
                self.refresh_tray();
            }
            Ok(None) if force => {
                self.answer_to(true, APP_NAME, &format!("You have the latest version ({VERSION})."), 3000)
            }
            Ok(None) => {}
            Err(e) => {
                tracing::info!("update check failed: {e}");
                if force {
                    self.answer_to(true, APP_NAME, &format!("Could not reach GitHub: {e}"), 5000);
                }
            }
        }
    }

    /// "Skip" on the card: this version is not offered again, the tray still has it.
    pub(super) fn skip_update(&mut self) {
        let Some(tag) = self.updates.latest.as_ref().map(|r| r.tag.clone()) else { return };
        self.settings.set("general.skip_version", serde_json::json!(tag));
        if let Err(e) = self.settings.save_quiet() {
            tracing::warn!("could not store the skipped version: {e}");
        }
    }

    /// The release page of the newer version, or of the latest one.
    pub(super) fn open_update_page(&self) {
        let url =
            self.updates.latest.as_ref().map(|r| r.url.clone()).unwrap_or_else(lum_update::release_page);
        if let Err(e) = lum_platform::runner::open_path(&url) {
            tracing::warn!("could not open {url}: {e}");
        }
    }

    /// Tray → Update now: download and install the newer version, then restart into it.
    pub(super) fn install_update(&mut self) {
        if self.updates.busy {
            self.notifier.notify(APP_NAME, "The update is already on its way.", 2500);
            return;
        }
        let Some(release) = self.updates.latest.clone() else {
            self.answer_to(true, APP_NAME, "Checking for a new version…", 2500);
            self.check_updates(true);
            return;
        };
        self.install_release(release);
    }

    /// Settings → Updates: install one release from the list (newer or older).
    pub(super) fn install_release(&mut self, release: Release) {
        if self.updates.busy {
            self.notifier.notify(APP_NAME, "An update is already on its way.", 2500);
            return;
        }
        let Some(program) = self.updates.program.clone().filter(|_| self.updates.can_install()) else {
            self.cannot_update(&release);
            return;
        };
        if release.asset.is_empty() {
            self.cannot_update(&release);
            return;
        }
        self.notifier.notify(&format!("Updating {APP_NAME}"), &format!("Getting {}…", release.tag), 3000);
        self.updates.busy = true;
        let net = self.updates.net.clone();
        let scripts = self.updates.scripts.clone();
        let mailbox = self.mailbox.clone();
        self.background(move || {
            let mut progress = |step| mailbox.send(AppMsg::UpdateProgress(step));
            let pid = std::process::id();
            let done = lum_update::install(&program, &release, net.as_ref(), &scripts, pid, &mut progress);
            if let Err(e) = &done {
                tracing::warn!("update failed: {e}");
            }
            AppMsg::UpdateInstalled(done.map_err(|e| e.to_string()), program)
        });
    }

    fn cannot_update(&mut self, release: &Release) {
        self.answer_to(
            true,
            APP_NAME,
            "This copy can not update itself (the folder is read-only or not a download); opening the release \
             page instead.",
            5000,
        );
        self.settings_ui.install_ended();
        let url = if release.url.is_empty() { lum_update::releases_page() } else { release.url.clone() };
        if let Err(e) = lum_platform::runner::open_path(&url) {
            tracing::warn!("could not open {url}: {e}");
        }
    }

    pub(super) fn update_installed(&mut self, done: Result<Installed, String>, program: Program) {
        self.updates.busy = false;
        match done {
            Err(e) => {
                let text = format!("{e}\nYou can download it from the release page instead.");
                self.settings_ui.install_failed(&text);
                self.answer_to(true, "Update failed", &text, 8000);
            }
            Ok(Installed::Swapped) => {
                tracing::info!("update installed, restarting");
                // /proc/self/exe follows the renamed folder, so the restart names the new program itself
                self.restart_into = Some(program.exe());
                self.restart_app(false);
            }
            Ok(Installed::Script(script)) => {
                tracing::info!("update unpacked, the swap script takes over");
                // the script waits for this process to end, swaps the folders and starts the new one
                if let Err(e) = lum_platform::instance::start_swap_script(&script) {
                    let text = format!("The swap could not start: {e}");
                    self.settings_ui.install_failed(&text);
                    self.answer_to(true, "Update failed", &text, 8000);
                    return;
                }
                self.note_keep_awake();
                self.quitting = true;
                self.waker.wake();
            }
        }
    }

    /// Runs `job` on a service thread (or here, before they exist) and hands its answer to the main thread.
    pub(super) fn background(&self, job: impl FnOnce() -> AppMsg + Send + 'static) {
        let mailbox = self.mailbox.clone();
        let run = move || mailbox.send(job());
        match &self.runtime {
            Some(runtime) => drop(runtime.spawn_blocking(run)),
            None => run(),
        }
    }
}
