//! Starting, running and stopping the app: the Rust side of `Launcher.py`.
//!
//! The main thread owns the app state and answers requests; with a display it is eframe's UI thread (see
//! `shell.rs`), without one it waits on the channels itself. Everything that waits (the ctl socket, signals,
//! timers, backups) runs on a small tokio runtime, sends a message and wakes the main thread.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::Context;
use crossbeam_channel::{Receiver, Sender, select};
use jiff::ZonedDateTime;
use lum_core::actions::ActionRegistry;
use lum_core::clock::{Clock, SystemClock};
use lum_core::events::EventBus;
use lum_core::guard::{self, StartGuard};
use lum_core::module::{ModuleCx, ModuleHost, Notifier};
use lum_core::settings::Settings;
use lum_core::usage::{self, Usage};
use lum_core::{APP_NAME, Paths, VERSION, backup, logging};
use lum_platform::desktop::{Desktop, DesktopEvent};
use lum_platform::hotkeys::{self, HotkeyEvent, HotkeyManager};
use lum_platform::instance;
use lum_platform::ipc::{self, CtlEndpoint, CtlRequest};
use lum_platform::keepawake::KeepAwake;
use lum_platform::tray::{self, MenuItem, Tray, TrayEvent};
use lum_theme::{ThemeEvent, ThemeStore};
use lum_ui::overlay::pages::Asked;
use lum_ui::overlay::{Config as OverlayConfig, MainOverlay, PageFrame, PageSlot};
use lum_ui::{Services, Tokens, UiModule};
use serde_json::json;
use tokio::runtime::Runtime;

mod atlas;
mod automation;
mod dashboard;
mod daylight;
mod desktop;
mod health;
mod looks;
mod settings;
mod tools;
pub(crate) mod updates;
mod welcome;

pub use updates::Updates;
pub use welcome::first_2_0_text as welcome_text;

use crate::ctl::{self, CtlCommand};
use crate::{idle, shell, smoke};

pub struct Options {
    pub smoke: bool,
    pub bench: bool,
    pub safe_mode: bool,
    /// Run without windows even when there is a display.
    pub headless: bool,
    /// Measure idle CPU, wake-ups and memory for this many seconds, print them and quit.
    pub idle_check: Option<u64>,
    pub renderer: shell::Renderer,
}

/// What services tell the main thread.
#[derive(Debug)]
pub enum AppMsg {
    Quit(&'static str),
    Emit {
        name: String,
        text: String,
    },
    /// `--idle-check` is done.
    IdleReport(idle::Numbers),
    /// `--idle-check` opens the overlay (true) and hides it again before it measures.
    IdleOverlay(bool),
    /// A few seconds after the start: get the overlay's textures and glyphs ready.
    Prewarm,
    Desktop(DesktopEvent),
    Tray(TrayEvent),
    /// Keep awake changed (or could not), with the error text.
    KeepAwake(bool, Option<String>),
    /// A file dialog the Themes window asked for was answered (`None` when it was cancelled).
    ThemeFile(lum_ui::themes::page::FileJob, Option<std::path::PathBuf>),
    /// A file dialog the Settings page asked for was answered.
    SettingsFile(lum_ui::settings::FileJob, Option<std::path::PathBuf>),
    /// The windows that are open, for the palette that has just been opened.
    #[cfg(target_os = "linux")]
    PaletteWindows(Vec<lum_ui::palette::Entry>),
    /// The desktop was read for a look that is saved, or changed for one that is put on.
    Look(lum_ui::themes::looks::LookAsk, looks::Found),
    /// A backup was written, looked at or restored.
    Backup(settings::BackupDone),
    /// An automation node asks for something only the app can do.
    Automation(lum_automation::Out),
    /// The file dialog of an automation node's field was answered.
    AutomationFile(lum_ui::automation::Browse, Option<std::path::PathBuf>),
    /// A `.lumflow` file was read for Import from a file… (or why it could not be).
    AutomationImport(Result<serde_json::Value, String>),
    /// The desktop thread tells the app something (a notice, or what to remember in the settings).
    ThemeDesktop(lum_desktop::Output),
    /// The folder a source-run Python app kept its setup in was picked (`None`: cancelled).
    SourceFolder(Option<std::path::PathBuf>),
    /// The setup from that folder was copied in (how many files), or why not.
    SourceCopied(Result<usize, String>),
    /// Time for the daily update check.
    CheckUpdates,
    /// GitHub's latest release when it is newer (`true`: someone asked, so "you have the latest" is said too).
    UpdateFound(Result<Option<lum_update::Release>, String>, bool),
    /// What "Check my setup" found.
    SetupChecked(Vec<lum_ui::settings::Check>),
    /// The list of releases for Settings → Updates.
    Releases(Result<Vec<lum_update::Release>, String>),
    /// How far a download got, for a notification.
    UpdateProgress(lum_update::Step),
    /// An update was downloaded and unpacked (or why not), with the program folder it went into.
    UpdateInstalled(Result<lum_update::Installed, String>, lum_update::Program),
}

/// Notifications go to the log, and once windows run, to Luminescent's own cards or to the desktop, as Settings
/// → General says. Cards wait in `cards` until the UI thread draws its next frame.
#[derive(Debug, Default)]
struct AppNotifier {
    /// The app runs with windows, so there is a desktop to show them on.
    running: bool,
    /// Settings → General → Show notifications.
    shown: bool,
    /// Settings → General → Notification style is "Luminescent" (cards) rather than the desktop's.
    cards_style: bool,
    /// Settings → Caelestia & Glass → notices as Caelestia's toasts.
    caelestia_toasts: bool,
    /// Do not disturb, or a full-screen app is up and that counts as one.
    quiet: bool,
    /// Reminders and what else has to be told show all the same.
    quiet_allows: bool,
    /// Settings → General → Keep the last notifications.
    keeps: bool,
    /// Title, text and whether nothing showed it: on their way to the Notifications page.
    said: Mutex<Vec<(String, String, bool)>>,
    cards: Mutex<Vec<CardAsk>>,
    waker: Waker,
}

/// A card on its way to the screen.
#[derive(Debug)]
struct CardAsk {
    title: String,
    message: String,
    ms: u32,
    /// The key of a card that is written over, and how far along it is.
    progress: Option<(&'static str, Option<f32>)>,
    /// The card with that key goes away instead.
    finish: bool,
    /// Its buttons, each with what it asks for ([`App::card_action`]).
    actions: Vec<(String, String)>,
}

/// In the data folder while the app restarts with keep awake on.
const KEPT_AWAKE: &str = "keep-awake";

impl AppNotifier {
    /// Kept for the Notifications page. Says whether it should stay quiet: errors and warnings never do.
    fn keep(&self, title: &str, message: &str, always: bool) -> bool {
        let level = lum_ui::toast::level_of(title);
        let quiet = self.quiet && level == lum_ui::toast::Level::Info && !(always && self.quiet_allows);
        if self.running
            && self.keeps
            && let Ok(mut said) = self.said.lock()
        {
            said.push((title.to_owned(), message.to_owned(), quiet || !(self.shown || always)));
            drop(said);
            self.waker.wake();
        }
        quiet
    }

    /// A notice with buttons. Where the desktop shows them it is only the text; `always` as in `toast`.
    fn offer(&self, always: bool, title: &str, message: &str, ms: u32, actions: &[(&str, &str)]) {
        if !self.cards_style || self.caelestia_toasts {
            return if always { self.toast(title, message, ms) } else { self.notify(title, message, ms) };
        }
        tracing::info!("offer: {title} - {message}");
        let quiet = self.keep(title, message, always);
        if self.running && !quiet && (self.shown || always) {
            let actions = actions.iter().map(|(w, a)| ((*w).to_owned(), (*a).to_owned())).collect();
            self.card(title, message, ms, actions);
            if always {
                // as every `toast`: the desktop keeps it as well
                lum_platform::notify::show(title, message, ms, None);
            }
        }
    }

    fn card(&self, title: &str, message: &str, ms: u32, mut actions: Vec<(String, String)>) {
        if actions.is_empty() && lum_ui::toast::level_of(title) == lum_ui::toast::Level::Error {
            actions.push(("Open the log".to_owned(), "app:log".to_owned()));
        }
        self.put(CardAsk {
            title: title.to_owned(),
            message: message.to_owned(),
            ms,
            progress: None,
            finish: false,
            actions,
        });
    }

    fn put(&self, card: CardAsk) {
        if let Ok(mut cards) = self.cards.lock() {
            cards.push(card);
        }
        self.waker.wake();
    }

    /// Something that takes a while: one card, or one desktop notification, that counts up.
    fn progress(&self, key: &'static str, title: &str, message: &str, done: Option<f32>) {
        self.keyed(key, title, message, done, 4000);
    }

    fn keyed(&self, key: &'static str, title: &str, message: &str, done: Option<f32>, ms: u32) {
        tracing::info!("progress: {title} - {message}");
        if !self.running || !self.shown {
            return;
        }
        if self.cards_style {
            let progress = Some((key, done));
            self.put(CardAsk {
                title: title.to_owned(),
                message: message.to_owned(),
                ms,
                progress,
                finish: false,
                actions: Vec::new(),
            });
        } else {
            lum_platform::notify::replace(key, title, message, ms);
        }
    }

    /// Takes the card or notification with this key away.
    fn finish(&self, key: &'static str) {
        if !self.running || !self.shown {
            return;
        }
        if self.cards_style {
            let (title, message, progress) = (String::new(), String::new(), Some((key, None)));
            self.put(CardAsk { title, message, ms: 0, progress, finish: true, actions: Vec::new() });
        } else {
            lum_platform::notify::close(key);
        }
    }

    fn take_cards(&self) -> Vec<CardAsk> {
        self.cards.lock().map(|mut c| std::mem::take(&mut *c)).unwrap_or_default()
    }
}

impl Notifier for AppNotifier {
    fn notify(&self, title: &str, message: &str, ms: u32) {
        tracing::info!("notify: {title} - {message}");
        let quiet = self.keep(title, message, false);
        if !self.running || !self.shown || quiet {
            return;
        }
        if self.caelestia_toasts {
            // its command takes a moment, and where it does not answer the desktop shows it
            let (title, message) = (title.to_owned(), message.to_owned());
            std::thread::spawn(move || {
                let tools = lum_desktop::Tools::system();
                if lum_desktop::caelestia::shell::toast(&tools, &title, &message).is_err() {
                    lum_platform::notify::show(&title, &message, ms, None);
                }
            });
        } else if self.cards_style {
            self.card(title, message, ms, Vec::new());
        } else {
            lum_platform::notify::show(title, message, ms, None);
        }
    }

    /// Always shows (reminders, dose warnings): a desktop notification, so it stays in your notification
    /// history, and a card as well when that is the notification style.
    fn toast(&self, title: &str, message: &str, ms: u32) {
        tracing::info!("toast: {title} - {message}");
        let quiet = self.keep(title, message, true);
        if !self.running || quiet {
            return;
        }
        if self.cards_style {
            self.card(title, message, ms, Vec::new());
        }
        lum_platform::notify::show(title, message, ms, None);
    }
}

/// Wakes the UI thread from any thread. Until eframe has made its context there is nothing to wake: the first
/// frame drains whatever arrived before it.
#[derive(Clone, Default)]
pub struct Waker(Arc<OnceLock<egui::Context>>);

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waker")
    }
}

impl Waker {
    pub fn set(&self, ctx: &egui::Context) {
        let _ = self.0.set(ctx.clone());
    }

    pub fn wake(&self) {
        if let Some(ctx) = self.0.get() {
            ctx.request_repaint();
        }
    }
}

/// Where services post messages: the channel plus a wake-up for the UI thread.
#[derive(Clone)]
pub struct Mailbox {
    tx: Sender<AppMsg>,
    waker: Waker,
}

impl Mailbox {
    pub fn send(&self, message: AppMsg) {
        if self.tx.send(message).is_ok() {
            self.waker.wake();
        }
    }
}

/// How often the UI thread has run, for `--idle-check`: logic passes (woken up) and ui passes (painted).
#[derive(Debug, Default)]
pub struct Passes {
    pub logic: AtomicU64,
    pub ui: AtomicU64,
}

impl Passes {
    pub fn read(&self) -> (u64, u64) {
        (self.logic.load(Ordering::Relaxed), self.ui.load(Ordering::Relaxed))
    }
}

/// The modules, in the order `modules/__init__.py` lists them. Each phase adds the ones it ports.
// `live` is false for --smoke and --bench-startup: Hearing Guard then never listens to the real
// output or dips its volume, Media never asks or tells this computer's players, and the vault works in a stand-in
// folder inside the data folder, never the real vault
fn modules(
    services: &Services,
    perf: &lum_perf::Perf,
    live: bool,
    places: lum_desktop::Places,
) -> Vec<Box<dyn UiModule>> {
    vec![
        Box::new(lum_ui::tools::snippets::SnippetsModule::new(services)),
        Box::new(lum_ui::tools::notes::NotesModule::new(services)),
        Box::new(lum_ui::tools::doodle::DoodleModule::new(services)),
        Box::new(lum_ui::tools::timer::TimerModule::new(services)),
        Box::new(lum_ui::vault::VaultModule::new(services, live)),
        Box::new(lum_ui::metadata::MetadataModule::new(services, live)),
        Box::new(lum_ui::tools::reminders::RemindersModule::new(services)),
        Box::new(lum_ui::audio::hearing::HearingModule::new(services, live)),
        Box::new(lum_ui::tools::calculator::CalculatorModule::new(services)),
        Box::new(lum_ui::tools::colorpicker::ColorPickerModule::new(services)),
        Box::new(lum_ui::tools::textgrab::TextGrabModule::new(services)),
        Box::new(lum_ui::tools::screenshot::ScreenshotModule::new(services)),
        Box::new(lum_ui::wallpapers::WallpapersModule::new(services)),
        Box::new(lum_ui::tools::ring::RingModule::new(services)),
        Box::new(lum_ui::promptlog::PromptLogModule::new(services, live)),
        Box::new(lum_ui::keybinds::KeybindsModule::new(services, live)),
        Box::new(lum_ui::caelestia::CaelestiaModule::new(services, places, live)),
        Box::new(lum_ui::tools::snapper::SnapperModule::new(services)),
        Box::new(lum_ui::tools::ruler::RulerModule::new(services)),
        Box::new(lum_ui::audio::media::MediaModule::new(services, live)),
        Box::new(lum_ui::tools::qr::QrModule::new(services)),
        Box::new(lum_ui::system::sysmon::SysmonModule::new(services, perf.clone())),
        Box::new(lum_ui::atlas::AtlasModule::new(services)),
        Box::new(lum_ui::system::settings::SystemModule::new(services)),
        Box::new(lum_ui::system::perf::PerformanceModule::new(services, perf.clone())),
    ]
}

pub fn run(options: Options, started: Instant) -> anyhow::Result<u8> {
    // --smoke and --bench-startup use a throw-away data folder unless LUMINESCENT_HOME picks one
    let throwaway = if (options.smoke || options.bench) && std::env::var_os("LUMINESCENT_HOME").is_none() {
        Some(tempfile::tempdir().context("could not make a temporary data folder")?)
    } else {
        None
    };
    let paths = match &throwaway {
        Some(dir) => Paths::custom(dir.path()),
        None => Paths::from_env(),
    };
    paths.create_dirs().with_context(|| format!("could not make {}", paths.data.display()))?;

    let lock_path = paths.data_file("instance.lock");
    let lock = match instance::acquire(&lock_path, Duration::ZERO)
        .context("could not lock the data folder")?
    {
        Some(lock) => lock,
        None if options.smoke => {
            println!("SMOKE skipped: already running");
            return Ok(2);
        }
        // A copy is running: hand it the request at once. Waiting for the lock first made every start from
        // the app launcher take 3 s. Only a copy that does not answer (quitting for a restart or an update,
        // which lets go within a second or two) is waited for.
        None => match ask_running_copy(&paths) {
            Ok(()) => {
                if options.safe_mode {
                    eprintln!(
                        "--safe-mode does nothing to a copy that runs: quit it first (luminescent ctl quit)."
                    );
                    return Ok(1);
                }
                return Ok(0);
            }
            Err(e) => {
                match instance::acquire(&lock_path, Duration::from_secs(3))
                    .context("could not lock the data folder")?
                {
                    Some(lock) => lock,
                    None => {
                        eprintln!("{APP_NAME} is already running but did not answer ({e}).");
                        return Ok(1);
                    }
                }
            }
        },
    };
    #[cfg(unix)]
    if !(options.smoke || options.bench || options.safe_mode)
        && let Some(exe) = updates::roll_back_a_broken_update(&paths)
    {
        drop(lock);
        instance::relaunch_from(&exe, false).context("could not start the version before the update")?;
        return Ok(0);
    }
    // before anything is written: the safety backup of a setup from before 2.0, and the load check
    let first_run = if options.bench {
        lum_core::migrate::FirstRun::default()
    } else {
        lum_core::migrate::first_run(&paths, SystemClock.now().date())
    };
    let mut app = App::start(paths, &options, first_run)?;
    let code = if options.bench {
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        tracing::info!("start to ready: {ms:.1} ms");
        println!("ready in {ms:.1} ms");
        0
    } else if options.smoke {
        smoke::run(&mut app)
    } else if options.headless || !lum_platform::desktop::has_display() {
        if !options.headless {
            tracing::info!("no display: running without windows");
        }
        app.run_headless();
        app.exit_code
    } else {
        app.start_desktop();
        let (back, code) = shell::run(app, options.renderer);
        app = back;
        code
    };
    app.shutdown();
    drop(lock);
    if let Some(safe) = app.restart {
        tracing::info!("restarting{}", if safe { " in safe mode" } else { "" });
        let started = match &app.restart_into {
            Some(exe) => instance::relaunch_from(exe, safe),
            None => instance::relaunch(safe),
        };
        if let Err(e) = started {
            eprintln!("Luminescent could not start again: {e}");
            return Ok(1);
        }
    }
    Ok(code)
}

/// A second start hands its request to the first copy and goes away.
fn ask_running_copy(paths: &Paths) -> Result<(), String> {
    let answer =
        CtlEndpoint::for_home(paths).request("overlay", Duration::from_secs(5)).map_err(|e| e.to_string())?;
    understood(&answer)?;
    println!("{APP_NAME} is already running, so it was asked to open.");
    Ok(())
}

/// The running copy has to have said "ok". One that is shutting down answers too, and then nothing was left running.
fn understood(answer: &str) -> Result<(), String> {
    if answer.trim() == "ok" { Ok(()) } else { Err(answer.trim().to_owned()) }
}

pub struct App {
    pub paths: Paths,
    pub settings: Settings,
    pub events: EventBus,
    pub actions: ActionRegistry,
    pub usage: Usage,
    pub host: ModuleHost<dyn UiModule>,
    pub endpoint: CtlEndpoint,
    pub ctl_requests: Receiver<CtlRequest>,
    pub safe_mode: bool,
    pub waker: Waker,
    pub passes: Arc<Passes>,
    /// What the process exits with (`--idle-check` sets 1 when over budget).
    pub exit_code: u8,
    /// Something asked to quit; the loop that runs the app stops.
    pub quitting: bool,
    /// How it runs, for reports: "no windows" or the renderer of the hidden main window.
    pub mode: String,
    /// The pixels are drawn by the CPU, whose driver memory then shows up in ours.
    pub software_renderer: bool,
    /// The layer-shell host is running (the shell says so on every pass).
    pub layers_up: bool,
    /// Hotkeys that could not be registered and why, for "Check my setup".
    refused_keys: std::cell::RefCell<Vec<(String, String)>>,
    /// Settings → Overlay & Interface → "Draw the overlay as a desktop layer" (the shell makes the host from it).
    pub layer_surfaces: bool,
    /// The screens that show a full-screen window, as the desktop last said.
    fullscreen: Vec<String>,
    /// The font picker's favourites file is installed and the theme's font followed.
    fonts_ready: bool,
    notifier: AppNotifier,
    /// How the everyday tools reach the app: what they ask for, and a way to wake the UI.
    services: Services,
    /// When the tray's tooltip is made again, while a timer runs.
    tooltip_at: Option<Instant>,
    clock: Arc<dyn Clock>,
    start_guard: Option<Arc<StartGuard>>,
    runtime: Option<Runtime>,
    /// Where the window rules, the placer and desktop events come from. Nothing until windows start.
    pub desktop: Desktop,
    pub hotkeys: HotkeyManager,
    pub themes: ThemeStore,
    /// What Caelestia draws with, once the desktop thread has said it (`Some(None)`: it is not there).
    scheme: Option<Option<lum_theme::follow::Scheme>>,
    pub themes_ui: lum_ui::themes::ThemesUi,
    pub settings_ui: lum_ui::settings::SettingsUi,
    /// Which dashboard item uses which hotkey, as of the last time they were registered.
    dashboard_keys: std::collections::HashMap<String, String>,
    /// The card on screen shows what the Settings page holds, not what is saved (the notification test).
    toast_preview: bool,
    pub dashboard: lum_core::dashboard::DashboardStore,
    pub dashboard_ui: lum_ui::dashboard::DashboardUi,
    /// The Today, Usage and Calendar pages.
    overview: lum_ui::tools::overview::Overview,
    /// The processes items started and the runs that wait for their turn.
    dash: dashboard::Running,
    /// The dialog of an item that asks for its arguments each time it runs.
    ask_args: Option<(String, lum_ui::dialog::DialogWindow)>,
    /// More items that ask for their arguments (a group can have several): id, name and the arguments they have.
    ask_next: std::collections::VecDeque<(String, String, String)>,
    /// Other programs' windows put on top of the overlay while it is up.
    floated: Vec<String>,
    /// The app the overlay made way for: it gets the keyboard once the overlay is gone.
    made_way_for: Option<String>,
    /// New tokens a theme switch made, for the UI thread to install into egui's context.
    restyle: Option<Tokens>,
    /// The theme being edited, while Luminescent is shown in it ("Try it live"). Nothing of it is saved.
    live_theme: Option<lum_theme::Theme>,
    pub overlay: MainOverlay,
    /// What the overlay takes from the settings, made again when they change.
    pub overlay_config: OverlayConfig,
    /// When the overlay was asked to open, until its first frame is drawn.
    open_asked: Option<Instant>,
    /// How long the last opens took from the request to the first frame, in ms (newest last).
    pub open_times: Vec<f64>,
    /// When the overlay was last rebuilt after a page failed (at most every few seconds).
    last_repair: Option<Instant>,
    /// "Run 12 times, last Tue 14:30" for each dashboard item, made as the overlay opens.
    run_stats: std::collections::HashMap<String, String>,
    /// When the wheel over the tray icon last switched the theme.
    tray_scrolled_at: Option<Instant>,
    /// Game mode paused the hotkeys, so they come back when it ends.
    keys_paused_by_game: bool,
    /// The Settings page was on screen on the last frame.
    on_settings: bool,
    pub palette: lum_ui::palette::Palette,
    /// The installed programs, for the palette: their names and `.desktop` files.
    apps: std::sync::Arc<std::sync::Mutex<Vec<(String, std::path::PathBuf)>>>,
    pub cheatsheet: lum_ui::cheatsheet::CheatSheet,
    /// The module waiting for its keys to be let go (`Request::WatchRelease`); none means the cheat sheet.
    release_watcher: Option<&'static str>,
    pub toasts: lum_ui::toast::Toasts,
    /// The monitor the cards that are up are on, `None`: the first one.
    toast_screen: Option<String>,
    pub(crate) notices: lum_core::notices::Notices,
    /// The Notifications page was on the last pass.
    notices_open: bool,
    toast_look: lum_ui::toast::Look,
    pub alerts: lum_ui::alert::Alerts,
    quit_dialog: Option<lum_ui::dialog::DialogWindow>,
    /// The question "Colour your kitty windows" while it is on screen.
    own_terminal_dialog: Option<lum_ui::dialog::DialogWindow>,
    prewarm_due: bool,
    /// When the day and night themes are looked at next, and whether they are used at all.
    daylight_at: Option<Instant>,
    daylight_on: bool,
    /// Start again once this copy has shut down (`Some(true)`: in safe mode).
    pub restart: Option<bool>,
    /// The program to start again, when it is not this one (an update put a new version in its place).
    pub restart_into: Option<std::path::PathBuf>,
    /// `general.auto_backup`, for the thread that makes them.
    auto_backup: Arc<std::sync::atomic::AtomicBool>,
    /// The update check and the one-click update.
    pub updates: updates::Updates,
    tray: Option<Tray>,
    keep_awake: Option<KeepAwake>,
    mailbox: Mailbox,
    messages: Receiver<AppMsg>,
    flush_at: Option<Instant>,
    shut_down: bool,
    /// The engine behind the Automation page, on a thread of its own.
    automation: Option<lum_automation::Automation>,
    /// The performance sampler, running only while something wants its numbers.
    pub perf: lum_perf::Perf,
    /// The overlay shows CPU and memory, so the sampler runs for it.
    overlay_measures: bool,
    /// Whether keep awake is on, for the Keep awake node's value port.
    auto_keep_awake: Arc<std::sync::atomic::AtomicBool>,
    /// `automation.idle_respects_inhibit`, for the engine's thread.
    auto_idle_respects: Arc<std::sync::atomic::AtomicBool>,
    /// Settings → Dashboard & Scripts → Terminal, for commands an automation shows in a terminal.
    auto_terminal: Arc<Mutex<String>>,
    /// Boxes automations put up, waiting for an answer.
    auto_dialogs: Vec<automation::AutoDialog>,
    /// Warnings automations put up, by title, and who hears when each closes.
    auto_alerts: Vec<(String, lum_automation::Reply)>,
    /// The Automation page.
    pub automation_ui: lum_ui::automation::AutomationUi,
    /// What themes change outside Luminescent (wallpaper, terminal, Caelestia, borders), on a thread of its own.
    theme_desktop: Option<lum_desktop::ThemeDesktop>,
    /// What the theme editor's desktop pages show (Caelestia's colours and look, the borders, the terminal), read
    /// once while the editor is open; `desktop_now_asked` says a read is on its way.
    desktop_now: Option<lum_desktop::DesktopNow>,
    desktop_now_asked: bool,
    /// The first start of 2.0 or of a new version: what to say once windows are up.
    welcome: welcome::Welcome,
}

impl App {
    fn start(paths: Paths, options: &Options, first_run: lum_core::migrate::FirstRun) -> anyhow::Result<App> {
        let settings = Settings::load(&paths);
        // the file is there either way, so the setting can be switched while it runs
        logging::set_to_file(settings.get_bool("general.log_to_file", true));
        if let Err(e) = logging::init(Some(&paths.log_file())) {
            eprintln!("could not open the log file: {e}");
        }
        let kind = if cfg!(debug_assertions) { "dev build" } else { "release" };
        tracing::info!(
            "=== starting {VERSION} (pid {}, {kind}, data in {}) ===",
            std::process::id(),
            paths.home.display()
        );
        welcome::log_first_run(&first_run);
        guard::install_panic_hook(paths.crash_log());
        let now = ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S").to_string();
        guard::mark_start_in_crash_log(&paths.crash_log(), VERSION, &now);

        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let forced =
            options.safe_mode || std::env::var_os("LUMINESCENT_SAFE_MODE").is_some_and(|v| !v.is_empty());
        let start_guard = (!options.smoke)
            .then(|| Arc::new(StartGuard::begin(&paths.start_file(), clock.timestamp(), forced)));
        let safe_mode = start_guard.as_ref().map_or(forced, |g| g.safe_mode());
        if safe_mode {
            match &start_guard {
                Some(g) if g.failed_starts >= 2 => {
                    tracing::warn!("safe mode: the last {} starts did not get going", g.failed_starts)
                }
                _ => tracing::warn!("safe mode: asked for"),
            }
        }

        let (messages_tx, messages) = crossbeam_channel::unbounded();
        let (ctl_tx, ctl_requests) = crossbeam_channel::unbounded();
        let endpoint = CtlEndpoint::for_home(&paths);
        let waker = Waker::default();
        let mailbox = Mailbox { tx: messages_tx, waker: waker.clone() };
        let services = {
            let waker = waker.clone();
            Services::new(paths.data.clone(), move || waker.wake())
        };
        let perf = lum_perf::Perf::new();
        let live = !(options.smoke || options.bench);
        let froze_in = if live { lum_perf::reads::open(&paths.data) } else { Vec::new() };
        configure_reads(&settings);
        let mut app = App {
            usage: Usage::new(&paths, clock.clone()),
            host: ModuleHost::new(modules(&services, &perf, live, desktop::places(&paths, live))),
            events: EventBus::new(),
            actions: ActionRegistry::new(),
            notifier: AppNotifier { waker: waker.clone(), ..AppNotifier::default() },
            services,
            tooltip_at: None,
            endpoint,
            ctl_requests,
            safe_mode,
            waker,
            passes: Arc::new(Passes::default()),
            exit_code: 0,
            quitting: false,
            mode: "no windows".to_owned(),
            software_renderer: false,
            layers_up: false,
            refused_keys: std::cell::RefCell::default(),
            layer_surfaces: true,
            fullscreen: Vec::new(),
            fonts_ready: false,
            clock,
            start_guard,
            runtime: None,
            desktop: Desktop::none(),
            hotkeys: HotkeyManager::dry(),
            themes: ThemeStore::load(&paths, settings.raw_saved()),
            scheme: None,
            settings_ui: lum_ui::settings::SettingsUi::new(
                paths.data_file("picker.json"),
                paths.data_file("colours.json"),
            ),
            toast_preview: false,
            dashboard_keys: std::collections::HashMap::new(),
            themes_ui: lum_ui::themes::ThemesUi::new(
                paths.data_file("picker.json"),
                paths.data_file("colours.json"),
            ),
            dashboard: lum_core::dashboard::DashboardStore::load(
                &paths.data_file("dashboard.json"),
                &[],
                settings.raw_saved(),
            ),
            dashboard_ui: lum_ui::dashboard::DashboardUi::default(),
            overview: lum_ui::tools::overview::Overview::new(),
            dash: dashboard::Running::default(),
            ask_args: None,
            ask_next: Default::default(),
            floated: Vec::new(),
            made_way_for: None,
            restyle: None,
            live_theme: None,
            overlay: MainOverlay::default(),
            overlay_config: OverlayConfig::from_settings(&settings, safe_mode),
            open_asked: None,
            open_times: Vec::new(),
            last_repair: None,
            run_stats: Default::default(),
            tray_scrolled_at: None,
            keys_paused_by_game: false,
            on_settings: false,
            palette: lum_ui::palette::Palette::new(paths.data_file("palette.json")),
            apps: Default::default(),
            cheatsheet: lum_ui::cheatsheet::CheatSheet::default(),
            release_watcher: None,
            toasts: lum_ui::toast::Toasts::default(),
            toast_screen: None,
            notices: lum_core::notices::Notices::load(&paths.data_file("notifications.json")),
            notices_open: false,
            toast_look: lum_ui::toast::Look::from_settings(&settings),
            alerts: lum_ui::alert::Alerts::default(),
            quit_dialog: None,
            own_terminal_dialog: None,
            prewarm_due: false,
            daylight_at: None,
            daylight_on: false,
            restart: None,
            restart_into: None,
            auto_backup: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            updates: updates::Updates::new(live),
            tray: None,
            keep_awake: None,
            mailbox: mailbox.clone(),
            messages,
            flush_at: None,
            shut_down: false,
            automation: None,
            perf,
            overlay_measures: false,
            auto_keep_awake: Arc::default(),
            auto_idle_respects: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            auto_terminal: Arc::default(),
            auto_dialogs: Vec::new(),
            auto_alerts: Vec::new(),
            automation_ui: lum_ui::automation::AutomationUi::new(),
            theme_desktop: None,
            desktop_now: None,
            desktop_now_asked: false,
            welcome: welcome::Welcome::new(first_run),
            settings,
            paths,
        };
        if !options.bench {
            app.greet(options.smoke);
        }
        app.welcome.froze_in(&froze_in);
        app.with_modules(|host, cx, actions| host.start_enabled(cx, actions));
        app.start_automation(mailbox.clone());
        app.start_theme_desktop(&mailbox, !(options.smoke || options.bench));
        app.refresh_edge(!(options.smoke || options.bench));
        app.start_services(mailbox, ctl_tx, options)?;
        if !(options.smoke || options.bench) {
            app.sync_desktop_entries();
        }
        let running = app.host.running();
        let running = if running.is_empty() { "no modules running".to_owned() } else { running.join(", ") };
        tracing::info!("ready: {running}");
        Ok(app)
    }

    fn start_services(
        &mut self,
        messages: Mailbox,
        ctl: Sender<CtlRequest>,
        options: &Options,
    ) -> anyhow::Result<()> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("luminescent-service")
            .enable_all()
            .build()
            .context("could not start the service threads")?;
        {
            let _inside = runtime.enter();
            match self.endpoint.listen() {
                Ok(listener) => {
                    let waker = self.waker.clone();
                    runtime.spawn(ipc::serve(listener, ctl, Arc::new(move || waker.wake())));
                }
                Err(e) => tracing::error!("could not open the ctl socket {}: {e}", self.endpoint.describe()),
            }
        }
        let quit = messages.clone();
        runtime.spawn(async move {
            lum_platform::signals::quit_requested().await;
            quit.send(AppMsg::Quit("asked to by the system"));
        });

        if let Some(secs) = options.idle_check {
            runtime.spawn(idle::check(Duration::from_secs(secs), self.passes.clone(), messages.clone()));
        }
        if !options.smoke && !options.bench {
            let prewarm = messages.clone();
            runtime.spawn(async move {
                // the first open of the overlay without the wait, as Python's prewarm
                tokio::time::sleep(Duration::from_secs(3)).await;
                prewarm.send(AppMsg::Prewarm);
            });
            let started = messages.clone();
            runtime.spawn(async move {
                tokio::time::sleep(Duration::from_millis(1500)).await;
                started.send(AppMsg::Emit { name: "luminescent.started".into(), text: VERSION.into() });
            });
            if let Some(start_guard) = self.start_guard.clone() {
                let program = self.updates.program().cloned();
                runtime.spawn(async move {
                    // 20 s in without a crash: the start is fine
                    tokio::time::sleep(Duration::from_secs(20)).await;
                    start_guard.ok();
                    // and only now can the version before an update go
                    if let Some(program) = program {
                        let _ = tokio::task::spawn_blocking(move || lum_update::clean_old(&program)).await;
                    }
                });
            }
            let check = messages.clone();
            // `--idle-check` measures what goes on all the time, and would catch this one in the act
            let measuring = options.idle_check.is_some();
            runtime.spawn(async move {
                if measuring {
                    return;
                }
                // the first check half a minute in, then once a day for a copy that runs for days
                tokio::time::sleep(Duration::from_secs(30)).await;
                loop {
                    check.send(AppMsg::CheckUpdates);
                    tokio::time::sleep(Duration::from_secs(86_400)).await;
                }
            });
            // a test copy with its own LUMINESCENT_HOME makes no weekly backups, as in Python
            if !self.paths.custom_home {
                runtime.spawn(weekly_backups(
                    self.paths.clone(),
                    self.clock.clone(),
                    self.auto_backup.clone(),
                ));
            }
        }
        self.runtime = Some(runtime);
        Ok(())
    }

    /// Sets the desktop up for our windows (Hyprland's rules and the placer) and starts listening to it.
    /// Call it before the first window opens.
    pub fn start_desktop(&mut self) {
        let mut covers = vec![
            lum_ui::widgets::dim::COVER_PREFIX,
            lum_ui::overlay::COVER_PREFIX,
            lum_ui::cheatsheet::COVER_PREFIX,
            lum_ui::dialog::COVER_PREFIX,
        ];
        covers.extend(lum_ui::tools::frozen::PREFIXES);
        covers.push(lum_ui::tools::doodle::COVER_PREFIX);
        self.desktop = Desktop::start(&covers);
        tracing::info!("windows placed by {}", self.desktop.describe());
        let waker = self.waker.clone();
        self.hotkeys = HotkeyManager::start(&self.desktop, Arc::new(move || waker.wake()));
        if let Some(runtime) = &self.runtime {
            let mailbox = self.mailbox.clone();
            self.desktop.listen(runtime.handle(), move |event| mailbox.send(AppMsg::Desktop(event)));
        }
        let mailbox = self.mailbox.clone();
        lum_platform::power::watch(move |event| {
            use lum_platform::power::PowerEvent;
            mailbox.send(AppMsg::Desktop(match event {
                PowerEvent::Sleeping => DesktopEvent::Sleeping,
                PowerEvent::Woke => DesktopEvent::Woke,
                PowerEvent::Locked => DesktopEvent::Locked,
            }));
        });
        self.notifier.running = true;
        // a full disk was only in the log, which could not be written either
        let services = self.services.clone();
        let told = Mutex::new(std::collections::HashSet::new());
        lum_core::store::on_failed_save(move |path, why| {
            let new = told.lock().is_ok_and(|mut t: std::sync::MutexGuard<'_, _>| t.insert(path.to_owned()));
            if new {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let text = format!("{name} could not be saved, so changes in it will be lost: {why}");
                services.send(lum_ui::Request::Toast { title: "Luminescent".into(), text, ms: 10_000 });
            }
        });
        lum_ui::panel_places::load(self.paths.data_file("panel-places.json"));
        self.settings_changed();
        self.overlay_config = OverlayConfig::from_settings(&self.settings, self.safe_mode);
        self.register_all_hotkeys();
        self.settings.write_on_a_thread();
        self.usage.write_on_a_thread();
        self.desktop_started();
        self.refresh_apps();
        let mailbox = self.mailbox.clone();
        self.keep_awake =
            Some(KeepAwake::start(Arc::new(move |on, err| mailbox.send(AppMsg::KeepAwake(on, err)))));
        self.keep_awake_again();
        let mailbox = self.mailbox.clone();
        let sink: tray::Sink = Arc::new(move |event| mailbox.send(AppMsg::Tray(event)));
        match Tray::start(self.tooltip(), tray::sparkle_icons(self.accent()), self.tray_menu(), sink) {
            Ok(t) => self.tray = Some(t),
            // the palette, the hotkeys and `luminescent ctl` still work without a tray (R16)
            Err(e) => tracing::warn!("no tray icon: {e}"),
        }
    }

    /// What follows the settings (on start and after a profile switch): the overlay, the cards, notifications.
    fn settings_changed(&mut self) {
        self.daylight_again();
        self.overlay_config = OverlayConfig::from_settings(&self.settings, self.safe_mode);
        self.toast_look = self.toast_style();
        self.alerts.keys_after = self.settings.get_f64("general.alert_keys_delay").unwrap_or(800.0) / 1000.0;
        self.palette.look = lum_ui::palette::Look::from_settings(&self.settings);
        self.palette.click_outside = self.settings.get_bool("ui.palette_click_outside", true);
        self.notifier.shown = self.settings.get_bool("general.tray_messages", true);
        self.notifier.caelestia_toasts = self.settings.get_bool("caelestia.toasts", false)
            && self.settings.get_bool("caelestia.enabled", true)
            && cfg!(target_os = "linux");
        self.notifier.cards_style =
            self.settings.get_str("general.notify_style").unwrap_or("luminescent") == "luminescent";
        self.themes.set_keep_shades(self.settings.get_bool("appearance.keep_shades", true));
        self.follow_caelestia();
        self.refresh_quiet();
        self.layer_surfaces = self.settings.get_bool("ui.layer_surfaces", true);
        lum_ui::window::set_panels_as_windows(self.settings.get_bool("ui.panels_as_windows", true));
        lum_ui::window::set_clear_of_side_bars(self.settings.get_bool("ui.clear_of_side_bars", true));
        let fit = self.settings.get_bool("ui.fit_caelestia_edge", true)
            && self.settings.get_bool("caelestia.enabled", true);
        let overlap = self.settings.get_f64("ui.edge_overlap").unwrap_or(2.0) as f32;
        lum_ui::window::set_border_fit(fit.then_some(overlap));
        let size = self.settings.get_str("performance.units").unwrap_or_default();
        lum_perf::format::set_units(lum_perf::format::Units::from_key(size));
        lum_ui::system::graph::set_limits(
            self.settings.get_bool("performance.theme_colours", true),
            self.settings.get_f64("performance.warm_at").unwrap_or(65.0),
            self.settings.get_f64("performance.hot_at").unwrap_or(82.0),
        );
        let rules = lum_ui::panel_places::Rules {
            on_open: lum_ui::panel_places::OnOpen::from_key(
                self.settings.get_str("ui.panel_place").unwrap_or("centre"),
            ),
            on_cursor_screen: self.settings.get_str("ui.overlay_screen").unwrap_or("cursor") == "cursor",
        };
        lum_ui::panel_places::set_rules(rules, self.settings.get_bool("ui.panel_snap", true));
        hotkeys::set_pass_keys(self.settings.get_bool("general.pass_keys", true));
        lum_ui::window::set_panels_above_overlay(self.settings.get_bool("ui.apps_over_overlay", true));
        self.follow_fullscreen();
        // a layer has no title for the blur marker: Hyprland blurs behind it by a layer rule instead
        self.desktop.set_layer_blur(self.layer_surfaces && self.overlay_config.blur);
        configure_reads(&self.settings);
        self.auto_backup
            .store(self.settings.get_bool("general.auto_backup", true), std::sync::atomic::Ordering::Relaxed);
        logging::set_to_file(self.settings.get_bool("general.log_to_file", true));
        crate::watchdog::set_on(self.settings.get_bool("general.restart_when_stuck", true));
    }

    /// The overlay, the blackboard and the cheat sheet go over full-screen apps, unless that is switched off.
    fn follow_fullscreen(&self) {
        let on = self.settings.get_bool("ui.overlay_over_fullscreen", true);
        lum_ui::window::set_fullscreen(if on { self.fullscreen.clone() } else { Vec::new() });
    }

    /// Every hotkey anew. All are let go first: keys that moved from Notes to the overlay in one Save were refused,
    /// because Notes still had them.
    pub(crate) fn register_all_hotkeys(&mut self) {
        self.hotkeys.unregister_everyone();
        self.register_hotkeys();
        self.register_theme_hotkeys();
        self.register_dashboard_hotkeys();
        self.register_module_hotkeys();
        self.register_automation_hotkeys();
        // each of them by itself is a debug line: forty with every Save & Apply pushed the rest out of the log
        tracing::info!("registered {} hotkeys", self.hotkeys.listing().len());
    }

    /// The launcher's own hotkeys, with the Python labels.
    fn register_hotkeys(&mut self) {
        let mut binds: Vec<(String, String)> = [
            ("general.force_quit_hotkey", "quit all"),
            ("general.settings_hotkey", "settings"),
            ("ui.overlay_hotkey", "overlay"),
            ("ui.palette_hotkey", "command palette"),
            ("ui.cheatsheet_hotkey", "cheat sheet"),
            ("ui.theme_cycle_hotkey", "next theme"),
            ("ui.theme_prev_hotkey", "previous theme"),
            ("general.keep_awake_hotkey", "keep awake"),
            ("general.pause_hotkeys_hotkey", hotkeys::PAUSE_ID),
            ("ui.panel_screen_hotkey", "move panel to the other screen"),
            ("general.dnd_hotkey", "do not disturb"),
        ]
        .into_iter()
        .map(|(key, label)| (key.to_owned(), label.to_owned()))
        .collect();
        for (page, _) in lum_ui::overlay::pages::NAV_SECTIONS {
            binds.push((lum_ui::overlay::pages::hotkey_setting(page), format!("overlay {page}")));
        }
        for (key, label) in binds {
            let combo = self.settings.get_str(&key).unwrap_or_default().to_owned();
            if let Err(e) =
                self.hotkeys.register("launcher", &combo, &label, &label, hotkeys::Options::default())
                && !combo.is_empty()
            {
                self.hotkey_refused(&label, &e);
            }
        }
    }

    /// The keys themes have of their own (theme editor → General).
    fn register_theme_hotkeys(&mut self) {
        self.hotkeys.unregister_all("themes");
        for (id, name, combo) in self.themes.hotkeys() {
            let label = format!("theme {name}");
            if let Err(e) = self.hotkeys.register("themes", &combo, &id, &label, hotkeys::Options::default())
            {
                self.notifier.notify(
                    APP_NAME,
                    &format!("The key for the theme {name} is not registered: {e}"),
                    4000,
                );
            }
        }
    }

    /// The tokens of the active theme, with Text size, Hover effects and Performance mode from the settings.
    pub fn tokens(&self) -> Tokens {
        let (palette, sections) = match &self.live_theme {
            Some(theme) => (theme.palette(), theme.sections()),
            None => self.themes.active_look(),
        };
        let mut tokens = Tokens::of_theme(&palette, &sections, &self.settings);
        tokens.nav = self.themes_own_bar();
        tokens
    }

    /// The navigation bar the active theme brings, if it does.
    pub(crate) fn themes_own_bar(
        &self,
    ) -> Option<std::sync::Arc<serde_json::Map<String, serde_json::Value>>> {
        let theme = self.live_theme.as_ref().unwrap_or_else(|| self.themes.active());
        let nav = theme.0.get("nav")?.as_object().filter(|nav| !nav.is_empty())?;
        Some(std::sync::Arc::new(nav.clone()))
    }

    /// Glass on Luminescent's own windows: the active theme's choice, else the settings (`_apply_glass`).
    pub fn glass(&self) -> lum_ui::glass::Glass {
        let defaults = desktop::editor_settings(&self.settings);
        let defaults = lum_ui::glass::Defaults {
            on: defaults.panel_glass,
            parts: defaults.glass_parts,
            amount: defaults.glass_amount,
            performance: defaults.performance_mode,
        };
        let active = self.themes.active();
        lum_ui::glass::Glass::choose(active.0.get("glass").and_then(serde_json::Value::as_object), &defaults)
    }

    fn accent(&self) -> [u8; 3] {
        let c = self.themes.active().palette().get(lum_theme::Role::Primary);
        [c.r, c.g, c.b]
    }

    /// The theme's accent, greyed while the hotkeys are paused.
    fn tray_colour(&self) -> [u8; 3] {
        let accent = self.accent();
        if !self.hotkeys.is_paused() {
            return accent;
        }
        let grey = accent.iter().map(|c| u32::from(*c)).sum::<u32>() / 3;
        accent.map(|c| ((u32::from(c) + 3 * grey) / 4 * 7 / 10) as u8)
    }

    /// Every hotkey but the one for this goes, or comes back. It is not remembered: a start is always with them.
    pub(crate) fn pause_hotkeys(&mut self, on: bool) {
        if on == self.hotkeys.is_paused() {
            return;
        }
        self.keys_paused_by_game = false;
        self.hotkeys.set_paused(on);
        let text = if on {
            match self.settings.get_str("general.pause_hotkeys_hotkey").unwrap_or_default() {
                "" => "The tray menu brings them back.".to_owned(),
                combo => {
                    let key = hotkeys::pretty(combo, hotkeys::Os::current());
                    format!("{key} or the tray menu brings them back.")
                }
            }
        } else {
            self.register_all_hotkeys();
            "They work again.".to_owned()
        };
        let title = if on { "Hotkeys paused" } else { "Hotkeys resumed" };
        self.notifier.notify(title, &text, 3000);
        if let Some(tray) = &self.tray {
            tray.set_icons(tray::sparkle_icons(self.tray_colour()));
        }
        self.refresh_tray();
    }

    /// Game mode takes the hotkeys with it when the settings say so. Ones paused by hand stay paused after it.
    pub(crate) fn game_mode_changed(&mut self, on: bool) {
        let wanted = on && self.settings.get_bool("general.pause_hotkeys_in_game", false);
        if wanted && !self.hotkeys.is_paused() {
            self.pause_hotkeys(true);
            self.keys_paused_by_game = true;
        } else if !on && self.keys_paused_by_game {
            self.pause_hotkeys(false);
        }
    }

    /// Makes the active theme's look the one on screen: new tokens for egui (the UI thread installs them before
    /// the next frame is drawn, so everything changes in one frame) and the tray icon in the new accent.
    pub fn restyle(&mut self) {
        self.restyle = Some(self.tokens());
        self.toast_look = self.toast_style();
        if let Some(tray) = &self.tray {
            tray.set_icons(tray::sparkle_icons(self.tray_colour()));
        }
        self.waker.wake();
    }

    /// How things move: Settings → Animations, and what the theme says about it.
    pub fn motion(&self, tokens: &Tokens) -> lum_ui::Motion {
        lum_ui::Motion::from_settings(&self.settings).in_style(&tokens.p.style)
    }

    /// The notification cards, in the style the theme brings if it does.
    pub(crate) fn toast_style(&self) -> lum_ui::toast::Look {
        lum_ui::toast::Look::from_settings(&self.settings).in_style(&self.tokens().p.style)
    }

    /// What the UI thread installs, once, after a theme or a look setting changed.
    pub fn take_restyle(&mut self) -> Option<Tokens> {
        self.restyle.take()
    }

    /// Switches to a theme. The restyling, the settings profile and the events follow from what the store says.
    pub fn apply_theme(&mut self, id: &str) {
        if self.themes.apply(id) {
            self.theme_events();
        }
    }

    fn theme_events(&mut self) {
        for event in self.themes.take_events() {
            match event {
                ThemeEvent::Applied(id) => self.theme_applied(&id),
                ThemeEvent::Changed => self.register_theme_hotkeys(),
            }
        }
    }

    fn theme_applied(&mut self, id: &str) {
        let Some(t) = self.themes.get(id) else { return };
        let (name, profile) = (t.name().to_owned(), t.profile().to_owned());
        tracing::info!("theme applied: {name}");
        self.emit("theme.changed", &name);
        // a theme picks its settings profile; none picked means the default profile
        let want = if profile.is_empty() { "default" } else { profile.as_str() };
        if self.settings.active_profile() != want {
            match self.settings.switch_profile(want, true) {
                Ok(_) => {
                    // a profile has its own hotkeys and module settings, as when it is picked in Settings
                    if self.notifier.running {
                        let all: Vec<String> =
                            self.settings.schema().sections.iter().map(|s| s.key.clone()).collect();
                        self.settings_saved(&all);
                    } else {
                        self.settings_changed();
                    }
                    let shown = self.settings.profile_name(&self.settings.active_profile());
                    self.notifier.notify(APP_NAME, &format!("Settings profile: {shown}"), 2500);
                }
                Err(e) => tracing::warn!("could not switch to the settings profile {want}: {e}"),
            }
        }
        self.restyle();
        self.desktop_follows(id);
    }

    /// The theme after the active one (`step` -1: before it) in its folder.
    pub fn next_theme(&mut self, step: i64) {
        let Some(t) = self.themes.next_theme(step) else { return };
        let (id, name) = (t.id().to_owned(), t.name().to_owned());
        self.apply_theme(&id);
        self.notifier.notify(APP_NAME, &format!("Theme: {name}"), 1500);
    }

    /// Back to the theme that was on before this one (press again to swap back).
    pub fn last_theme(&mut self) {
        let Some(t) = self.themes.previous().filter(|t| t.id() != self.themes.active_id()) else {
            self.notifier.notify(APP_NAME, "There is no theme to go back to yet.", 2500);
            return;
        };
        let (id, name) = (t.id().to_owned(), t.name().to_owned());
        self.apply_theme(&id);
        self.notifier.notify(APP_NAME, &format!("Theme: {name}"), 1500);
    }

    fn theme_key(&mut self, id: &str) {
        let Some(t) = self.themes.get(id).filter(|t| t.id() != self.themes.active_id()) else { return };
        let name = t.name().to_owned();
        self.apply_theme(id);
        self.notifier.notify(APP_NAME, &format!("Theme: {name}"), 1500);
    }

    fn hotkey_refused(&self, label: &str, error: &str) {
        let mut chars = label.chars();
        let label: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
        self.notifier.notify(APP_NAME, &format!("{label} hotkey not registered: {error}"), 4000);
        self.note_refused(&label, error);
    }

    fn tooltip(&self) -> String {
        let mut lines = vec![APP_NAME.to_owned()];
        if self.keep_awake.as_ref().is_some_and(KeepAwake::is_on) {
            lines.push("Keep awake is on".to_owned());
        }
        if self.hotkeys.is_paused() {
            lines.push("Hotkeys are paused".to_owned());
        }
        lines.extend(self.tooltip_lines());
        tray::tooltip_text(&lines)
    }

    /// The tray menu, from Settings → General → Tray menu. Entries for parts that come in later phases are
    /// left out until then.
    pub(crate) fn tray_menu(&self) -> Vec<MenuItem> {
        let shown = self.settings.get_str_list("general.tray_items");
        let has = |item: &str| shown.iter().any(|s| s == item);
        // nothing for a key that is not set: the menu said "Open Luminescent ((none))"
        let hint = |key: &str| match self.settings.get_str(key).unwrap_or_default() {
            "" => String::new(),
            combo => format!("   ({})", hotkeys::pretty(combo, hotkeys::Os::current())),
        };
        let safe = if self.safe_mode { "   (safe mode)" } else { "" };
        let mut menu = vec![MenuItem::Label(format!("{APP_NAME} {VERSION}{safe}"))];
        if has("updates") && self.updates.latest.is_none() {
            menu.push(MenuItem::action("update-check", "⬆  Check for updates"));
        }
        if let Some(release) = &self.updates.latest {
            menu.push(MenuItem::action("update", format!("⬆  Update now to {}", release.tag)));
            menu.push(MenuItem::action("update-page", "    What changed (release page)"));
        }
        if has("open") {
            menu.push(MenuItem::action("open", format!("✦  Open {APP_NAME}{}", hint("ui.overlay_hotkey"))));
        }
        if has("palette") {
            menu.push(MenuItem::action(
                "palette",
                format!("⌕  Command palette{}", hint("ui.palette_hotkey")),
            ));
        }
        if has("pages") {
            let pages = lum_ui::overlay::pages::all_pages();
            let items = pages.map(|(key, name)| MenuItem::action(&format!("page:{key}"), *name)).collect();
            menu.push(MenuItem::Sub { text: "▤  Open a page".to_owned(), items });
        }
        if has("themes") {
            menu.push(self.themes_tray_menu());
        }
        menu.push(MenuItem::Separator);
        if let Some(sub) = self.dashboard_tray_menu() {
            menu.push(sub);
        }
        if has("automation") {
            menu.push(self.automation_tray_menu());
        }
        if has("modules") {
            menu.push(self.modules_tray_menu());
        }
        menu.extend(self.module_tray_items(has("actions"), has("colours")));
        menu.push(MenuItem::Separator);
        if has("keepawake") {
            let checked = self.keep_awake.as_ref().is_some_and(KeepAwake::is_on);
            menu.push(MenuItem::Check {
                id: "keepawake".into(),
                text: format!("☕  Keep awake{}", hint("general.keep_awake_hotkey")),
                checked,
            });
        }
        if has("keepawake") || self.is_quiet_set() {
            menu.push(MenuItem::Check {
                id: "quiet".into(),
                text: format!("🌙  Do not disturb{}", hint("general.dnd_hotkey")),
                checked: self.is_quiet_set(),
            });
        }
        if has("reset") {
            menu.push(MenuItem::action("reset", "⌨  Reset stuck keys"));
        }
        // never without the way back
        if has("reset") || self.hotkeys.is_paused() {
            menu.push(MenuItem::Check {
                id: "pause-keys".into(),
                text: format!("⏸  Pause hotkeys{}", hint("general.pause_hotkeys_hotkey")),
                checked: self.hotkeys.is_paused(),
            });
        }
        if has("settings") || shown.is_empty() {
            menu.push(MenuItem::action("settings", "⚙  Settings…"));
        }
        if has("log") {
            menu.push(MenuItem::action("log", "📄  Open log file"));
        }
        if self.safe_mode {
            menu.push(MenuItem::action("restart", "🛟  Safe mode: restart normally"));
        } else if has("restart") {
            menu.push(MenuItem::action("restart", "🔄  Restart"));
        }
        if has("quit") || shown.is_empty() {
            menu.push(MenuItem::Separator);
            menu.push(MenuItem::action(
                "quit",
                format!("⏻  Quit everything{}", hint("general.force_quit_hotkey")),
            ));
        }
        menu
    }

    /// Every theme under its folder, the active one ticked.
    fn themes_tray_menu(&self) -> MenuItem {
        let active = self.themes.active_id();
        let entry = |id: &String| {
            let theme = self.themes.get(id)?;
            Some(MenuItem::Check {
                id: format!("theme:{id}"),
                text: theme.name().to_owned(),
                checked: id == active,
            })
        };
        let groups = self.themes.groups();
        let mut items: Vec<MenuItem> = Vec::new();
        for group in groups.iter().filter(|g| !g.themes.is_empty()) {
            let themes: Vec<MenuItem> = group.themes.iter().filter_map(entry).collect();
            if group.folder.is_some() {
                items.push(MenuItem::Sub { text: group.name.clone(), items: themes });
            } else {
                items.extend(themes);
            }
        }
        MenuItem::Sub { text: "◐  Themes".to_owned(), items }
    }

    fn refresh_tray(&self) {
        if let Some(t) = &self.tray {
            t.set_menu(self.tray_menu());
            t.set_tooltip(self.tooltip());
        }
    }

    /// Opens the overlay on the page it starts on, or hides it when it is open (the overlay hotkey and a tray
    /// click toggle it).
    pub fn toggle_overlay(&mut self) {
        if self.overlay.is_open() {
            self.hide_overlay();
        } else {
            let page = self.overlay_config.start_page();
            self.open_overlay(&page);
        }
    }

    /// Shows the overlay on `page`, or switches to it when the overlay is up already.
    pub fn open_overlay(&mut self, page: &str) {
        self.made_way_for = None;
        if self.overlay.is_open() {
            self.overlay.show_page(page);
        } else {
            self.open_asked = Some(Instant::now());
            let screens = lum_ui::window::screens();
            // a bar can take or give back its room without any event: if it did, the overlay follows at once
            let waker = self.waker.clone();
            lum_ui::window::refresh_screens_after(Duration::ZERO, move || waker.wake());
            let host = MainOverlay::host_for(&screens, self.overlay_config.on_cursor_screen);
            self.overlay.open(page, screens, host);
            if self.settings.get_bool("general.welcome_tour", false) {
                self.start_tour();
            }
            self.count_runs();
            let current = self.overlay.current().to_owned();
            self.emit("overlay.opened", &current);
        }
        self.waker.wake();
    }

    /// Opens the command palette (with text typed on the overlay), or closes it when it is open and nothing
    /// was typed.
    pub fn open_palette(&mut self, text: &str) {
        if self.palette.is_open() && text.is_empty() {
            self.palette.close();
        } else {
            let screens = lum_ui::window::screens();
            let screen = lum_ui::window::cursor_screen(&screens).or((!screens.is_empty()).then_some(0));
            let entries = self.palette_entries();
            self.palette.open(entries, text, screen.map(|i| screens[i].rect));
            self.find_windows();
        }
        self.waker.wake();
    }

    /// Everything the palette can find, in the order the Python app lists it. Dashboard items, notes, colours,
    /// calculator pins and automations join as their phases bring them.
    pub fn palette_entries(&self) -> Vec<lum_ui::palette::Entry> {
        use lum_ui::palette::Entry;
        let mut out = Vec::new();
        let keys = self.action_keys();
        for (key, name, _) in &self.overlay_config.nav {
            let hint = with_keys(APP_NAME, &self.keys_of(&lum_ui::overlay::pages::hotkey_setting(key)));
            out.push(Entry::new(format!("page:{key}"), format!("Open {name}"), hint, "page"));
        }
        for registered in self.actions.all() {
            if !self.host.is_running(&registered.owner) {
                continue;
            }
            let title = self.host.title(&registered.owner).unwrap_or(&registered.owner);
            let id = registered.full_id();
            let key = keys.get(&id).map(String::as_str).unwrap_or_default();
            out.push(Entry::new(
                format!("act:{id}"),
                &registered.action.label,
                with_keys(title, key),
                "action",
            ));
        }
        out.extend(self.dashboard_palette_entries());
        out.extend(self.module_palette_entries());
        out.extend(self.automation_palette_entries());
        let active = self.themes.active_id();
        for t in self.themes.themes() {
            let hint = if t.id() == active { "active" } else { "theme" };
            out.push(Entry::new(format!("theme:{}", t.id()), format!("Theme: {}", t.name()), hint, "theme"));
        }
        for s in &self.settings.schema().sections {
            out.push(Entry::new(
                format!("settings:{}", s.key),
                format!("Settings › {}", s.title),
                "settings",
                "settings",
            ));
        }
        for label in LUMINESCENT_ENTRIES {
            let key = LUMINESCENT_KEYS.iter().find(|(l, _)| l == label).map(|(_, key)| self.keys_of(key));
            let hint = with_keys(APP_NAME, &key.unwrap_or_default());
            out.push(Entry::new(format!("lum:{label}"), *label, hint, "luminescent"));
        }
        out.extend(self.settings_palette_entries());
        out.extend(self.app_palette_entries());
        out
    }

    /// A hotkey of the settings as it is shown in the palette, empty when there is none or they are not to be shown.
    fn keys_of(&self, setting: &str) -> String {
        let combo = self.settings.get_str(setting).unwrap_or_default();
        if combo.is_empty() || !self.settings.get_bool("ui.palette_hotkeys", true) {
            return String::new();
        }
        hotkeys::pretty(combo, hotkeys::Os::current())
    }

    /// The hotkeys of the modules' actions, by the action's full id. A module's hotkeys and actions mostly have the
    /// same names.
    fn action_keys(&self) -> std::collections::HashMap<String, String> {
        let mut out = std::collections::HashMap::new();
        for m in self.host.running_refs() {
            for bind in m.binds() {
                let keys = self.keys_of(&format!("{}.{}", m.key(), bind.setting));
                if keys.is_empty() {
                    continue;
                }
                let action = match (m.key(), bind.id) {
                    ("timer", "new") => "new_timer".to_owned(),
                    ("snapper", id) if !matches!(id, "tile" | "picker" | "other_screen") => {
                        format!("snap_{id}")
                    }
                    (_, id) => id.to_owned(),
                };
                out.insert(format!("{}:{action}", m.key()), keys);
            }
        }
        out
    }

    /// Every option of Settings by its name, and the switches also as something to do.
    fn settings_palette_entries(&self) -> Vec<lum_ui::palette::Entry> {
        use lum_core::settings::FieldType;
        use lum_ui::palette::Entry;
        if !self.settings.get_bool("ui.palette_settings", true) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for s in &self.settings.schema().sections {
            for f in s.fields.iter().filter(|f| lum_ui::settings::model::is_shown(f) && !f.label.is_empty()) {
                let id = format!("{}:{}", s.key, f.key);
                let label = format!("Settings \u{203a} {} \u{203a} {}", s.title, f.label);
                out.push(Entry::new(format!("set:{id}"), label, "settings", "settings"));
                if f.kind != FieldType::Bool {
                    continue;
                }
                let on = self.settings.get_bool(&format!("{}.{}", s.key, f.key), f.default == json!(true));
                let to = if on { "off" } else { "on" };
                let label = if f.key == "enabled" {
                    format!("Switch {} {to}", s.title)
                } else {
                    format!("Turn {to}: {}", f.label)
                };
                out.push(Entry::new(format!("flip:{id}"), label, s.title.clone(), "settings"));
            }
        }
        out
    }

    /// Switches one option over, as ticking it and Save & Apply would.
    fn flip_setting(&mut self, id: &str) {
        let Some((section, key)) = id.split_once(':') else { return };
        let schema = self.settings.schema();
        let field = schema
            .sections
            .iter()
            .find(|s| s.key == section)
            .and_then(|s| s.fields.iter().find(|f| f.key == key));
        let Some(field) = field else { return };
        let full = format!("{section}.{key}");
        let on = !self.settings.get_bool(&full, field.default == json!(true));
        self.services.send(lum_ui::Request::SaveSetting { key: full, value: json!(on) });
        let text = format!("{}: {}", field.label, if on { "on" } else { "off" });
        self.notifier.notify("Settings", &text, 2500);
    }

    /// The open windows for the palette. Hyprland is asked on a thread, and they come into the list when it has answered.
    fn find_windows(&self) {
        #[cfg(target_os = "linux")]
        if self.settings.get_bool("ui.palette_windows", true) && self.notifier.running {
            let mailbox = self.mailbox.clone();
            let spawned = std::thread::Builder::new().name("lum-windows".into()).spawn(move || {
                let Some(hypr) = lum_hypr::Hypr::from_env() else { return };
                mailbox.send(AppMsg::PaletteWindows(window_entries(hypr.clients())));
            });
            if let Err(e) = spawned {
                tracing::warn!("could not look for the open windows: {e}");
            }
        }
    }

    /// Goes to a window, brings it here or closes it. It may be gone by now, which is said.
    fn do_to_window(&self, address: &str, what: &str) {
        #[cfg(target_os = "linux")]
        {
            use lum_hypr::act::{Do, to_window};
            let (address, services) = (address.to_owned(), self.services.clone());
            let what = match what {
                "winhere" => Do::Bring,
                "close" => Do::Close,
                _ => Do::Focus,
            };
            std::thread::spawn(move || {
                let Some(hypr) = lum_hypr::Hypr::from_env() else { return };
                if let Err(text) = to_window(&hypr, Some(&address), what) {
                    services.send(lum_ui::Request::Notify { title: APP_NAME.into(), text, ms: 3000 });
                }
            });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (address, what);
    }

    /// The installed programs, as they were when the palette was last closed.
    fn app_palette_entries(&self) -> Vec<lum_ui::palette::Entry> {
        if !self.settings.get_bool("ui.palette_apps", true) {
            return Vec::new();
        }
        let Ok(apps) = self.apps.lock() else { return Vec::new() };
        let row = |(name, file): &(String, std::path::PathBuf)| {
            lum_ui::palette::Entry::new(format!("app:{}", file.display()), name, "app", "app")
        };
        apps.iter().map(row).collect()
    }

    /// Reads which programs are installed, on a thread.
    pub(crate) fn refresh_apps(&self) {
        #[cfg(target_os = "linux")]
        if self.settings.get_bool("ui.palette_apps", true) {
            let apps = self.apps.clone();
            let spawned = std::thread::Builder::new().name("lum-apps".into()).spawn(move || {
                let found = lum_platform::apps::apps();
                if let Ok(mut apps) = apps.lock() {
                    *apps = found;
                }
            });
            if let Err(e) = spawned {
                tracing::warn!("could not look for the installed programs: {e}");
            }
        }
    }

    fn start_app(&mut self, file: &str) {
        let options = lum_platform::runner::Options::default();
        let log = self.paths.data_file("command_log.txt");
        match lum_platform::runner::launch(file, "", "", &options, &log) {
            // it goes on by itself; only what is left of it has to be cleared away
            Ok(Some(child)) => lum_platform::runner::reap(child),
            Ok(None) => {}
            Err(e) => self.notifier.notify(APP_NAME, &e, 4000),
        }
    }

    pub(crate) fn run_palette_entry(&mut self, entry: &lum_ui::palette::Entry) {
        if !entry.id.starts_with("calc:") && !entry.id.starts_with("remind:") {
            let group = entry.id.split(':').next().unwrap_or_default();
            self.usage.record("tools", &format!("palette:{group}"), "Command palette");
        }
        let (kind, rest) = entry.id.split_once(':').unwrap_or((entry.id.as_str(), ""));
        match kind {
            "page" => self.open_overlay(rest),
            "act" => {
                let answer = self.run_action(rest);
                if let Some(e) = answer.strip_prefix("error: ") {
                    self.notifier.notify(APP_NAME, e, 4000);
                }
            }
            "theme" => self.apply_theme(rest),
            "item" => self.run_dashboard_item(rest, None),
            "settings" => self.open_settings(rest),
            "set" => {
                if let Some((section, key)) = rest.split_once(':') {
                    self.settings_ui.open_field(section, key);
                    self.open_overlay("settings");
                }
            }
            "flip" => self.flip_setting(rest),
            "app" => self.start_app(rest),
            "win" | "winhere" => self.do_to_window(rest, kind),
            "lum" => self.run_luminescent(rest),
            "calc" | "remind" | "note" | "snip" => self.run_module_row(&entry.id),
            "auto" => self.run_automation_row(rest),
            other => tracing::warn!("the palette has no way to run {other} entries yet"),
        }
    }

    fn run_luminescent(&mut self, label: &str) {
        match label {
            "Next theme" => self.next_theme(1),
            "Previous theme" => self.next_theme(-1),
            "Back to the theme before (undo a theme switch)" => self.last_theme(),
            "Reset stuck keys" => self.reset_keys(),
            "Pause or resume every hotkey" => self.pause_hotkeys(!self.hotkeys.is_paused()),
            "Check for updates" => self.check_updates(true),
            "Update Luminescent now" => self.install_update(),
            "Keep awake on / off" => self.toggle_keep_awake(),
            "Do not disturb on / off" => self.set_quiet(!self.is_quiet_set()),
            // from the palette there is no key to hold
            "Show the hotkey cheat sheet" => self.cheat_sheet("", true),
            "Show the welcome tour" => {
                self.open_overlay("dashboard");
                self.start_tour();
            }
            "Open the log file" => self.open_log(),
            "Open the data folder" => {
                let folder = self.paths.data.clone();
                std::thread::spawn(move || {
                    if let Err(e) = lum_platform::runner::open_path(&folder.to_string_lossy()) {
                        tracing::warn!("could not open {}: {e}", folder.display());
                    }
                });
            }
            "Check my setup" => {
                self.settings_ui.open_field("general", "setup_check");
                self.open_overlay("settings");
                self.check_setup();
            }
            "Export a backup\u{2026}" => {
                self.settings_ui.open_field("general", "backup");
                self.open_overlay("settings");
            }
            "Restart Luminescent" => self.restart_app(false),
            "Restart in safe mode (no modules, automations paused)" => self.restart_app(true),
            "Quit Luminescent…" => self.confirm_quit(),
            other => tracing::warn!("palette: {other} is not built yet"),
        }
    }

    /// The cheat sheet's hotkey was pressed (or the palette asked for it, `toggle` then).
    pub(crate) fn cheat_sheet(&mut self, combo: &str, toggle: bool) {
        if self.cheatsheet.is_open() {
            if self.cheatsheet.toggle_mode {
                self.cheatsheet.close();
                self.hotkeys.watch_release(None);
            }
            return;
        }
        let toggle = toggle || self.settings.get_bool("ui.cheatsheet_toggle", false) || combo.is_empty();
        let groups = self.cheat_sheet_groups();
        let screens = lum_ui::window::screens();
        self.cheatsheet.open(groups, screens, toggle);
        if !toggle {
            self.release_watcher = None;
            self.hotkeys.watch_release(Some(combo));
        }
        self.waker.wake();
    }

    /// Every hotkey in the settings, by section, in the order of Settings; switched-off modules are greyed.
    fn cheat_sheet_groups(&self) -> Vec<lum_ui::cheatsheet::Group> {
        let mut out = Vec::new();
        for s in &self.settings.schema().sections {
            let Some(values) = self.settings.section(&s.key) else { continue };
            let hold = s.key == "doodle"
                && values.get("mode").and_then(serde_json::Value::as_str).unwrap_or("hold") == "hold";
            let rows: Vec<(String, String)> = s
                .fields
                .iter()
                .filter(|f| f.kind == lum_core::settings::schema::FieldType::Hotkey)
                .filter_map(|f| {
                    let combo = values.get(&f.key)?.as_str().filter(|c| !c.is_empty())?;
                    let label =
                        if hold && f.label == "Draw hotkey" { "Hold to draw" } else { f.label.as_str() };
                    Some((label.to_owned(), combo.to_owned()))
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            let enabled = values.get("enabled").and_then(serde_json::Value::as_bool).unwrap_or(true);
            let on = enabled && (!self.host.keys().contains(&s.key.as_str()) || self.host.is_running(&s.key));
            out.push(lum_ui::cheatsheet::Group { name: s.title.clone(), on, rows });
        }
        out.extend(self.own_hotkey_groups());
        out
    }

    /// The hotkeys you gave things yourself, which are the ones easiest to forget: dashboard items, automations,
    /// themes and your own keybinds.
    fn own_hotkey_groups(&self) -> Vec<lum_ui::cheatsheet::Group> {
        use lum_ui::cheatsheet::Group;
        let mut out = Vec::new();
        let items: Vec<_> =
            dashboard_key_list(&self.dashboard_keys).into_iter().map(|(combo, what)| (what, combo)).collect();
        out.push(Group { name: "Dashboard items".into(), on: true, rows: items });
        if let Some(auto) = &self.automation {
            let (works, off): (Vec<_>, Vec<_>) =
                auto.read(|e| e.hotkeys_and_off()).into_iter().partition(|(_, _, works)| *works);
            let rows = |list: Vec<(String, String, bool)>| {
                list.into_iter().map(|(name, combo, _)| (name, combo)).collect()
            };
            out.push(Group { name: "Automation hotkeys".into(), on: true, rows: rows(works) });
            out.push(Group { name: "Automation hotkeys".into(), on: false, rows: rows(off) });
        }
        let themes = self.themes.themes().iter().filter(|t| !t.hotkey().is_empty());
        let rows = themes.map(|t| (t.name().to_owned(), t.hotkey().to_owned())).collect();
        out.push(Group { name: "Themes".into(), on: true, rows });
        let binds = self.host.running_refs().flat_map(|m| m.custom_binds());
        let rows = binds.filter(|b| !b.combo.is_empty()).map(|b| (b.name, b.combo)).collect();
        out.push(Group { name: "My keybinds".into(), on: true, rows });
        out.retain(|g| !g.rows.is_empty());
        out
    }

    fn reset_keys(&mut self) {
        self.hotkeys.reset_keys();
        self.notifier.notify(APP_NAME, "Keyboard state reset.", 2000);
    }

    fn open_log(&self) {
        if !self.paths.log_file().exists() {
            let text = "There is no log file: writing one is switched off (Settings → General).";
            self.notifier.toast(APP_NAME, text, 5000);
            return;
        }
        if let Err(e) = lum_platform::runner::open_path(&self.paths.log_file().to_string_lossy()) {
            tracing::warn!("could not open the log: {e}");
        }
    }

    pub fn hide_overlay(&mut self) {
        self.overlay.hide();
        self.waker.wake();
    }

    /// The overlay finished going away: it remembers the page it was on.
    fn overlay_closed(&mut self) {
        self.emit("overlay.closed", "");
        self.automation_ui.hidden();
        let recording = self.dashboard_ui.hidden();
        if self.settings.try_out(serde_json::Map::new()) {
            self.overlay_config = OverlayConfig::from_settings(&self.settings, self.safe_mode);
            self.restyle();
        }
        if self.settings_ui.on_hide() || recording {
            self.hotkeys.set_suspended(false);
        }
        self.unfloat_foreign();
        if let Some(addr) = self.made_way_for.take() {
            // it asks the compositor, so not here
            std::thread::spawn(move || lum_platform::desktop::focus_app(&addr));
        }
        let page = self.overlay.current().to_owned();
        if self.settings.get_str("ui.last_page") != Some(page.as_str()) {
            self.settings.set("ui.last_page", json!(page));
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not save the page the overlay was on: {e}");
            }
            self.overlay_config.last_page = page;
        }
    }

    fn opened_in(&mut self, asked: Instant) {
        let ms = asked.elapsed().as_secs_f64() * 1000.0;
        tracing::info!("overlay open: first frame {ms:.1} ms after asking");
        self.open_times.push(ms);
        if self.open_times.len() > 50 {
            self.open_times.remove(0);
        }
    }

    /// Says so once when the Settings page is left with changes that are not saved.
    fn unsaved_settings(&mut self) {
        let on = self.overlay.is_open() && self.overlay.current() == "settings";
        if !std::mem::replace(&mut self.on_settings, on) || on {
            return;
        }
        let n = self.settings_ui.unsaved();
        if n > 0 {
            let what = if n == 1 { "1 setting is".to_owned() } else { format!("{n} settings are") };
            let text = format!("{what} changed but not saved. They wait on the Settings page.");
            self.notifier.notify("Settings", &text, 5000);
        }
    }

    /// A page failed while drawing: its state goes and is built again, at most every few seconds.
    fn repair_page(&mut self, key: &str) {
        if self.last_repair.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
            return;
        }
        self.last_repair = Some(Instant::now());
        tracing::warn!("repairing the overlay (was on {key})");
        match key {
            "themes" => self.themes_ui.reset_page(),
            "settings" => {
                if self.settings_ui.on_hide() {
                    self.hotkeys.set_suspended(false);
                }
                self.settings_ui.reset_page();
            }
            "dashboard" => self.dashboard_repair(),
            "today" | "stats" | "calendar" => self.overview.reset(key),
            "automation" => self.automation_ui.reset(),
            other => self.reset_module_page(other),
        }
        self.notifier.toast("Luminescent error", "The overlay was rebuilt to recover.", 6000);
    }

    fn tray_event(&mut self, event: TrayEvent) {
        match event {
            TrayEvent::Activated => self.toggle_overlay(),
            TrayEvent::Middle => {
                match self.settings.get_str("general.tray_middle_click").unwrap_or("palette") {
                    "palette" => self.open_palette(""),
                    "keepawake" => self.toggle_keep_awake(),
                    "blackboard" => drop(self.run_action("doodle:blackboard")),
                    "hotkeys" => self.pause_hotkeys(!self.hotkeys.is_paused()),
                    _ => {}
                }
            }
            TrayEvent::Scroll(up) => self.tray_scrolled(up),
            TrayEvent::Menu(id) => match id.as_str() {
                "open" => {
                    let page = self.overlay_config.start_page();
                    self.open_overlay(&page);
                }
                "palette" => self.open_palette(""),
                "keepawake" => self.toggle_keep_awake(),
                "reset" => self.reset_keys(),
                "update-check" => self.check_updates(true),
                "pause-keys" => self.pause_hotkeys(!self.hotkeys.is_paused()),
                "quiet" => self.set_quiet(!self.is_quiet_set()),
                "log" => self.open_log(),
                "settings" => self.open_settings(""),
                "restart" => self.restart_app(false),
                "quit" => self.confirm_quit(),
                "update" => self.install_update(),
                "update-page" => self.open_update_page(),
                "dash-edit" => self.open_overlay("dashboard"),
                other => {
                    if let Some(id) = other.strip_prefix("dash:") {
                        self.run_dashboard_item(id, None);
                    } else if let Some(id) = other.strip_prefix("theme:") {
                        self.apply_theme(id);
                    } else if let Some(page) = other.strip_prefix("page:") {
                        self.open_overlay(page);
                    } else if let Some(action) = other.strip_prefix("act:") {
                        self.run_action(action);
                    } else if let Some(row) = other.strip_prefix("row:") {
                        self.run_module_row(row);
                    } else if let Some(what) = other.strip_prefix("auto:") {
                        self.automation_tray(what);
                    } else if let Some(key) = other.strip_prefix("mod-on:") {
                        let on = !self.host.is_running(key);
                        self.set_module_on(key, on);
                    } else if let Some(key) = other.strip_prefix("mod-settings:") {
                        self.open_settings(key);
                    } else {
                        tracing::debug!("tray: {other}");
                    }
                }
            },
        }
    }

    /// The wheel over the tray icon.
    fn tray_scrolled(&mut self, up: bool) {
        match self.settings.get_str("general.tray_scroll").unwrap_or("nothing") {
            "theme" => {
                // one notch of some wheels is several events
                let now = Instant::now();
                if self.tray_scrolled_at.is_some_and(|at| now - at < Duration::from_millis(350)) {
                    return;
                }
                self.tray_scrolled_at = Some(now);
                self.next_theme(if up { -1 } else { 1 });
            }
            "volume" => {
                std::thread::spawn(move || {
                    let way = if up { "up" } else { "down" };
                    if let Err(e) = lum_platform::control::set_volume(way, 5.0) {
                        tracing::warn!("could not change the volume from the tray: {e}");
                    }
                });
            }
            _ => {}
        }
    }

    /// Keep awake is on again when it was on before a restart (an update too), or always when
    /// `general.keep_awake_remember` says so.
    fn keep_awake_again(&mut self) {
        let flag = self.paths.data_file(KEPT_AWAKE);
        let restarted = std::fs::remove_file(&flag).is_ok();
        let remembered = self.settings.get_bool("general.keep_awake_remember", false)
            && self.settings.get_bool("general.keep_awake_on", false);
        if (restarted || remembered)
            && let Some(k) = &mut self.keep_awake
        {
            k.set(true, "");
        }
    }

    /// Before a restart: a note for [`App::keep_awake_again`].
    fn note_keep_awake(&self) {
        if self.keep_awake.as_ref().is_some_and(KeepAwake::is_on)
            && let Err(e) = std::fs::write(self.paths.data_file(KEPT_AWAKE), "on")
        {
            tracing::warn!("could not note that keep awake was on: {e}");
        }
    }

    fn toggle_keep_awake(&mut self) {
        if let Some(k) = &mut self.keep_awake {
            k.toggle("");
        }
    }

    pub fn with_modules<T>(
        &mut self,
        f: impl FnOnce(&mut ModuleHost<dyn UiModule>, &mut ModuleCx<'_>, &mut ActionRegistry) -> T,
    ) -> T {
        let mut cx = ModuleCx {
            settings: &mut self.settings,
            events: &self.events,
            notifier: &self.notifier,
            safe_mode: self.safe_mode,
        };
        f(&mut self.host, &mut cx, &mut self.actions)
    }

    /// The loop without windows: waits on the channels until something asks to quit.
    pub fn run_headless(&mut self) {
        while !self.quitting {
            let flush = match self.next_flush() {
                Some(at) => crossbeam_channel::at(at),
                None => crossbeam_channel::never(),
            };
            select! {
                recv(self.ctl_requests) -> request => match request {
                    Ok(request) => self.answer(request),
                    Err(_) => break,
                },
                recv(self.messages) -> message => match message {
                    Ok(message) => self.handle(message),
                    Err(_) => break,
                },
                recv(flush) -> _ => {}
            }
            self.flush_if_due();
        }
    }

    /// Answers every request and message waiting, without blocking, and flushes usage when it is due. The UI
    /// thread calls it once each time it wakes. Gives back when it wants to run again (the next usage flush).
    pub fn poll(&mut self) -> Option<Instant> {
        while !self.quitting {
            if let Ok(request) = self.ctl_requests.try_recv() {
                self.answer(request);
            } else if let Ok(message) = self.messages.try_recv() {
                self.handle(message);
            } else {
                break;
            }
        }
        for event in self.hotkeys.poll() {
            self.hotkey(event);
        }
        self.theme_events();
        self.dashboard_tick();
        self.handle_requests();
        self.flush_if_due();
        let next = match (self.next_flush(), self.dash.deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match (next, self.tooltip_deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn hotkey(&mut self, event: HotkeyEvent) {
        match event {
            // a tool picked while drawing is part of drawing, not a hotkey for the statistics
            HotkeyEvent::Fired { owner, id, .. } if hotkeys::in_use_of(&owner).is_some() => {
                self.module_hotkey(hotkeys::in_use_of(&owner).unwrap_or(&owner), &id);
            }
            HotkeyEvent::Fired { owner, id, label, combo } => {
                if combo != "esc" && !combo.ends_with("+esc") {
                    let what = if label.is_empty() { owner.clone() } else { format!("{owner}: {label}") };
                    self.usage.record("hotkeys", &combo, &what);
                }
                tracing::debug!("hotkey {combo}: {owner} {id}");
                if owner == "launcher" {
                    match id.as_str() {
                        "overlay" => self.toggle_overlay(),
                        "quit all" => self.confirm_quit(),
                        "settings" => self.open_settings(""),
                        "keep awake" => self.toggle_keep_awake(),
                        hotkeys::PAUSE_ID => self.pause_hotkeys(!self.hotkeys.is_paused()),
                        "command palette" => self.open_palette(""),
                        "cheat sheet" => self.cheat_sheet(&combo, false),
                        "do not disturb" => self.set_quiet(!self.is_quiet_set()),
                        "next theme" => self.next_theme(1),
                        "previous theme" => self.next_theme(-1),
                        "move panel to the other screen" => {
                            lum_ui::panel_places::ask_to_move();
                            self.waker.wake();
                        }
                        other => {
                            if let Some(page) = other.strip_prefix("overlay ") {
                                self.open_overlay(page);
                            }
                        }
                    }
                } else if owner == "themes" {
                    self.theme_key(&id);
                } else if owner == "dashboard" {
                    self.run_dashboard_item(&id, None);
                } else if owner == "automation" {
                    self.automation_hotkey(&id);
                } else if owner == lum_ui::MY_KEYS {
                    self.module_hotkey(lum_ui::keybinds::KEY, &id);
                } else if self.host.keys().contains(&owner.as_str()) {
                    self.module_hotkey(&owner, &id);
                }
            }
            HotkeyEvent::HoldDown { owner, .. } => self.module_hold(&owner, lum_ui::HoldEvent::Down),
            HotkeyEvent::HoldUp { owner, .. } => self.module_hold(&owner, lum_ui::HoldEvent::Up),
            HotkeyEvent::Interrupted { owner, key } => {
                self.module_hold(&owner, lum_ui::HoldEvent::Interrupted(key))
            }
            HotkeyEvent::Released { combo } => {
                match self.release_watcher.take() {
                    Some(owner) => self.module_released(owner, &combo, true),
                    None => self.cheatsheet.close(),
                }
                self.waker.wake();
            }
            HotkeyEvent::ReleaseUnknown { combo } => {
                match self.release_watcher.take() {
                    Some(owner) => self.module_released(owner, &combo, false),
                    None => self.cheatsheet.switch_to_toggle(),
                }
                self.waker.wake();
            }
            HotkeyEvent::NotBack { combos, reason } => {
                let names: Vec<String> =
                    combos.iter().map(|c| hotkeys::pretty(c, hotkeys::Os::current())).collect();
                for name in &names {
                    self.note_refused(name, &reason);
                }
                let more = names.len().saturating_sub(4);
                let mut list = names[..names.len() - more].join(", ");
                if more > 0 {
                    list += &format!(" and {more} more");
                }
                self.notifier.notify(
                    "Some hotkeys could not be set after the config reload",
                    &format!("{list}\nHyprland says: {reason}"),
                    8000,
                );
            }
            HotkeyEvent::Refused { owner, combo, reason } if hotkeys::in_use_of(&owner).is_some() => {
                tracing::debug!("{owner}: {combo} was refused: {reason}");
            }
            HotkeyEvent::Refused { owner, combo, reason } => {
                tracing::warn!("{owner}: {combo} was refused: {reason}");
                self.note_refused(&hotkeys::pretty(&combo, hotkeys::Os::current()), &reason);
                if owner == "launcher" {
                    self.hotkey_refused(&combo, &reason);
                } else if owner == "automation" {
                    self.automation_key_refused(&combo, &reason);
                } else if owner == lum_ui::MY_KEYS {
                    self.notifier.notify(
                        lum_ui::keybinds::TITLE,
                        &format!("{}: {reason}", hotkeys::pretty(&combo, hotkeys::Os::current())),
                        4000,
                    );
                } else if owner == "dashboard" {
                    self.notifier.notify(
                        "Dashboard hotkeys",
                        &format!("{}: {reason}", hotkeys::pretty(&combo, hotkeys::Os::current())),
                        4000,
                    );
                } else if let Some(title) = self.host.title(&owner) {
                    self.notifier.notify(
                        title,
                        &format!("{}: {reason}", hotkeys::pretty(&combo, hotkeys::Os::current())),
                        4000,
                    );
                } else if owner == "themes" {
                    let name =
                        self.themes.hotkeys().into_iter().find(|(_, _, c)| hotkeys::normalize(c) == combo);
                    let name = name.map_or(combo.clone(), |(_, name, _)| name);
                    self.notifier.notify(
                        APP_NAME,
                        &format!("The key for the theme {name} is not registered: {reason}"),
                        4000,
                    );
                }
            }
        }
    }

    fn next_flush(&mut self) -> Option<Instant> {
        if self.usage.needs_flush() && self.flush_at.is_none() {
            self.flush_at = Some(Instant::now() + Duration::from_millis(usage::FLUSH_AFTER_MS));
        }
        self.flush_at
    }

    fn flush_if_due(&mut self) {
        if self.flush_at.is_some_and(|at| Instant::now() >= at) {
            self.flush_at = None;
            self.usage.flush();
        }
    }

    /// Handles messages as they come until `done` says so or `timeout` passes (how `--smoke` waits for a
    /// service's answer). Returns whether `done` came true.
    pub(crate) fn pump_until(&mut self, timeout: Duration, done: impl Fn(&App) -> bool) -> bool {
        let end = Instant::now() + timeout;
        while !done(self) {
            let left = end.saturating_duration_since(Instant::now());
            match self.messages.recv_timeout(left) {
                Ok(message) => self.handle(message),
                Err(_) => return done(self),
            }
        }
        true
    }

    fn answer(&mut self, request: CtlRequest) {
        let (answer, quit) = self.handle_ctl(&request.line);
        let _ = request.reply.send(answer);
        if quit {
            tracing::info!("quitting: asked to with ctl quit");
            self.quitting = true;
        }
    }

    pub(crate) fn handle(&mut self, message: AppMsg) {
        match message {
            AppMsg::Quit(why) => {
                tracing::info!("quitting: {why}");
                self.quitting = true;
            }
            AppMsg::Emit { name, text } => self.emit(&name, &text),
            AppMsg::IdleReport(mut numbers) => {
                numbers.software_renderer = self.software_renderer;
                numbers.overlay_ms = self.open_times.last().copied();
                let text = numbers.report(&self.mode);
                println!("{text}");
                tracing::info!("{}", text.lines().next().unwrap_or_default());
                self.exit_code = u8::from(!numbers.ok());
                self.quitting = true;
            }
            AppMsg::Prewarm => {
                self.prewarm_due = true;
                self.waker.wake();
            }
            AppMsg::IdleOverlay(open) => {
                // only with windows: without them nothing would draw it, so it could not go away again
                if self.notifier.running {
                    if open { self.open_overlay("themes") } else { self.hide_overlay() }
                }
            }
            AppMsg::Desktop(event) => {
                tracing::debug!("desktop: {event:?}");
                if matches!(event, DesktopEvent::Woke) {
                    self.daylight_again();
                }
                if matches!(event, DesktopEvent::MonitorsChanged | DesktopEvent::Reloaded) {
                    // the overlay or the cheat sheet may be open: they follow the screens
                    let waker = self.waker.clone();
                    lum_ui::window::refresh_screens_after(Duration::ZERO, move || waker.wake());
                }
                if matches!(event, DesktopEvent::BarsChanged) {
                    let waker = self.waker.clone();
                    lum_ui::window::refresh_screens_after(Duration::from_millis(200), move || waker.wake());
                }
                if let DesktopEvent::Fullscreen(screens) = &event {
                    let before = std::mem::replace(&mut self.fullscreen, screens.clone());
                    self.automation_fullscreen(&before);
                    self.follow_fullscreen();
                    self.refresh_quiet();
                    self.waker.wake();
                }
                self.automation_news(&event);
                if let DesktopEvent::ForeignWindow { addr, .. } = &event {
                    self.foreign_opened(addr);
                }
                self.hotkeys.desktop_event(&event);
                if matches!(event, DesktopEvent::Reloaded)
                    && let Some(desktop) = &self.theme_desktop
                {
                    desktop.config_reloaded();
                }
                if !matches!(event, DesktopEvent::Bind { .. }) {
                    for module in self.host.running_mut() {
                        module.desktop_event(&event);
                    }
                }
            }
            AppMsg::Tray(event) => self.tray_event(event),
            #[cfg(target_os = "linux")]
            AppMsg::PaletteWindows(entries) => self.palette.add(entries),
            AppMsg::Look(ask, found) => self.look_found(ask, found),
            AppMsg::ThemeFile(job, path) => {
                let out = self.with_themes_ui(|ui, store, env| ui.file_chosen(&job, path, store, env));
                self.themes_out(out);
            }
            AppMsg::SettingsFile(job, path) => self.settings_file_chosen(&job, path),
            AppMsg::Backup(done) => self.backup_done(done),
            AppMsg::Automation(out) => self.automation_out(out),
            AppMsg::ThemeDesktop(out) => self.desktop_output(out),
            AppMsg::SourceFolder(path) => self.source_folder(path),
            AppMsg::SourceCopied(result) => self.source_copied(result),
            AppMsg::CheckUpdates => self.check_updates(false),
            AppMsg::UpdateFound(found, force) => self.update_found(found, force),
            AppMsg::SetupChecked(found) => {
                self.settings_ui.setup_checked(found);
                self.waker.wake();
            }
            AppMsg::Releases(got) => {
                self.settings_ui.releases_got(got);
                self.waker.wake();
            }
            AppMsg::UpdateProgress(step) => {
                self.notifier.progress("update", &format!("Updating {APP_NAME}"), &step.text, step.done);
                self.settings_ui.install_step(step);
            }
            AppMsg::UpdateInstalled(done, program) => self.update_installed(done, program),
            AppMsg::AutomationFile(browse, path) => self.automation_ui.file_chosen(&browse, path),
            AppMsg::AutomationImport(file) => self.automation_imported(file),
            AppMsg::KeepAwake(on, error) => {
                if let Some(k) = &mut self.keep_awake {
                    k.reported(on);
                }
                // the event triggers hear it, as the Python app's keep-awake signal told them
                if self.auto_keep_awake.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
                    self.emit("keepawake.changed", if on { "on" } else { "off" });
                    if self.settings.get_bool("general.keep_awake_remember", false) {
                        self.settings.set("general.keep_awake_on", on.into());
                        if let Err(e) = self.settings.save_quiet() {
                            tracing::warn!("could not remember keep awake: {e}");
                        }
                    }
                    if error.is_none() && self.settings.get_bool("general.keep_awake_notice", true) {
                        let text = if on {
                            "Keep awake is on: the PC will not sleep."
                        } else {
                            "Keep awake is off."
                        };
                        self.notifier.notify("Keep awake", text, 2500);
                    }
                }
                if let Some(e) = error {
                    self.notifier.notify("Keep awake", &format!("Could not keep the PC awake: {e}"), 4000);
                }
                self.refresh_tray();
            }
        }
    }

    /// Draws the overlay, the Themes windows and every running module's windows for this frame. A module that
    /// panics while drawing counts a fault, and one that keeps failing is switched off for the session.
    pub fn show_modules(&mut self, ctx: &egui::Context) {
        lum_ui::overlay::set_shown(self.overlay.is_visible() || self.palette.is_open());
        self.follow_daylight(ctx);
        if !self.fonts_ready {
            self.fonts_ready = true;
            lum_ui::widgets::font_picker::install_prefs(ctx, self.paths.data_file("fonts.json"));
        }
        // the theme's own font, when it has one that is installed (a thread reads it; nothing while unchanged)
        let style = self.settings.get_str("appearance.icons").unwrap_or_default();
        let weight = self.settings.get_i64("appearance.icon_weight").unwrap_or(17) as f64 / 10.0;
        lum_ui::fonts::follow_icons(ctx, lum_ui::widgets::icons::IconLook::new(style, weight));
        let tokens = lum_ui::Tokens::of(ctx);
        lum_ui::fonts::follow_theme(ctx, &tokens.p.font_family, &tokens.p.style.mono_font);
        if self.overlay.is_visible() {
            let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.show_overlay(ctx)));
            if drawn.is_err() {
                // something on the overlay broke: throw all of it away; the next frame builds it again
                tracing::error!("the overlay failed while drawing: building it again");
                self.overlay = MainOverlay::default();
                lum_ui::overlay::gone();
                self.themes_ui.reset_page();
                self.dashboard_repair();
                // what a closing overlay does, or hotkeys stayed off after a recording and floated windows stayed up
                let closed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.overlay_closed()));
                if closed.is_err() {
                    tracing::error!("closing the broken overlay failed too");
                    self.hotkeys.set_suspended(false);
                }
                self.settings_ui.reset_page();
                let text = "The overlay hit an error and was closed. Open it again.";
                self.notifier.toast("Luminescent error", text, 6000);
            }
        } else if std::mem::take(&mut self.prewarm_due) {
            let screens = lum_ui::window::screens();
            self.overlay.prewarm(ctx, &screens, &self.overlay_config);
        }
        if self.cheatsheet.is_open() && self.cheatsheet.show(ctx) {
            self.hotkeys.watch_release(None);
        }
        self.show_messages(ctx);
        if self.palette.is_open() {
            let host = &self.host;
            let live = |text: &str| host.running_refs().flat_map(|m| m.palette_live(text)).collect();
            if let Some(entry) = self.palette.show(ctx, &live) {
                self.run_palette_entry(&entry);
            }
            for window in self.palette.take_closed() {
                self.do_to_window(window.id.trim_start_matches("win:"), "close");
            }
            if !self.palette.is_open() {
                // for the next time: something may have been installed since
                self.refresh_apps();
            }
        }
        if self.themes_ui.has_windows() {
            self.read_desktop_for_editor();
            let out = self.with_themes_ui(|ui, store, env| ui.show_windows(ctx, store, env));
            self.themes_out(out);
        }
        let App { host, settings, .. } = self;
        let mut cx = lum_ui::UiCx::new(ctx, settings);
        let base = lum_ui::Tokens::of(ctx);
        let failed = host.each_running("drawing", |module| {
            // a module the theme gives colours of its own draws its panels in them
            let own = base.for_section(module.key());
            let restore = own.is_some();
            if let Some(tokens) = own {
                tokens.install(ctx);
            }
            module.show(&mut cx);
            if restore {
                (*base).clone().install(ctx);
            }
        });
        for key in failed {
            if let Some(text) = self.with_modules(|host, cx, actions| host.report_fault(key, cx, actions)) {
                self.notifier.toast("Luminescent error", &text, 6000);
            }
        }
    }

    /// Cards, warnings and the quit question, wherever they come from.
    /// What a card's button asks for: something of the app's own, or an action of a module.
    fn card_action(&mut self, action: &str) {
        match action {
            "app:log" => self.open_log(),
            "app:restart" => self.restart_app(false),
            "app:update" => self.install_update(),
            "app:changes" => self.open_update_page(),
            "app:skip" => self.skip_update(),
            other => {
                let answer = self.run_action(other);
                if let Some(e) = answer.strip_prefix("error: ") {
                    self.notifier.notify(APP_NAME, e, 4000);
                }
            }
        }
    }

    /// The monitor the next cards go on (`general.toast_screen`), `None` for the first one. It is asked when a stack
    /// begins: cards that are up do not jump about with the mouse.
    fn screen_for_cards(&self) -> Option<String> {
        match self.settings.get_str("general.toast_screen").unwrap_or("primary").trim() {
            "" | "primary" => None,
            "mouse" | "cursor" => {
                let screens = lum_ui::window::screens();
                lum_ui::window::cursor_screen(&screens).map(|i| screens[i].name.clone())
            }
            name => Some(name.to_owned()),
        }
    }

    /// Whether cards stay away now, from the settings and what is on the screens.
    pub(crate) fn refresh_quiet(&mut self) {
        let on = |key: &str, default| self.settings.get_bool(key, default);
        let full = on("general.dnd_in_fullscreen", false) && !self.fullscreen.is_empty();
        self.notifier.quiet = on("general.dnd", false) || full;
        self.notifier.quiet_allows = on("general.dnd_allow_reminders", true);
        self.notifier.keeps = on("general.notify_history", true);
    }

    pub(crate) fn set_quiet(&mut self, on: bool) {
        self.settings.set("general.dnd", json!(on));
        if let Err(e) = self.settings.save_quiet() {
            tracing::warn!("could not save Do not disturb: {e}");
        }
        self.refresh_quiet();
        self.refresh_tray();
        if self.notifier.running && self.notifier.cards_style {
            // the answer to a key, so it shows in either case
            let text = if on { "Do not disturb is on" } else { "Do not disturb is off" };
            let more = if on { "What comes is kept on the Notifications page." } else { "" };
            self.notifier.card(text, more, 2000, Vec::new());
        }
        self.waker.wake();
    }

    pub(crate) fn is_quiet_set(&self) -> bool {
        self.settings.get_bool("general.dnd", false)
    }

    /// What was said since the last pass goes on the Notifications page.
    fn keep_notices(&mut self) {
        let said = self.notifier.said.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default();
        for (title, text, quiet) in said {
            self.notices.add(&title, &text, quiet, jiff::Timestamp::now().as_millisecond());
        }
    }

    fn show_messages(&mut self, ctx: &egui::Context) {
        self.keep_notices();
        for card in self.notifier.take_cards() {
            let CardAsk { title, message, ms, progress, finish, actions } = card;
            if self.toasts.is_empty() && !finish {
                self.toast_screen = self.screen_for_cards();
            }
            match progress {
                Some((key, _)) if finish => self.toasts.finish(key),
                Some((key, done)) => {
                    self.toasts.upsert(key, &title, &message, done, ms, &self.toast_look);
                }
                None => self.toasts.push_with(&title, &message, ms, &actions, &self.toast_look),
            }
        }
        if !self.toasts.is_empty() {
            let screens = lum_ui::window::screens();
            let on = self.toast_screen.as_ref().and_then(|name| screens.iter().find(|s| s.name == *name));
            let primary =
                on.or(screens.first()).map_or_else(|| lum_ui::window::fallback_screen(ctx).rect, |s| s.work);
            let keep = if self.settings.get_bool("general.toast_avoid_overlay", true) {
                self.overlay.keep_clear()
            } else {
                &[]
            };
            let out = self.toasts.show(ctx, &self.toast_look, primary, keep);
            if let Some(text) = out.copy {
                copy_notice(text);
            }
            if let Some(action) = out.action {
                self.card_action(&action);
            }
        }
        self.restore_toast_look();
        if !self.alerts.is_empty() {
            for title in self.alerts.show(ctx) {
                self.emit("alert.closed", &title);
                self.automation_alert_closed(&title);
            }
        }
        self.show_automation_dialogs(ctx);
        self.show_ask_args(ctx);
        self.show_own_terminal_dialog(ctx);
        self.show_welcome(ctx);
        if let Some(dialog) = &mut self.quit_dialog {
            match dialog.show(ctx) {
                lum_ui::dialog::Outcome::Open => {}
                lum_ui::dialog::Outcome::Accepted(_) => {
                    tracing::info!("quitting: confirmed");
                    self.quit_dialog = None;
                    self.quitting = true;
                }
                lum_ui::dialog::Outcome::Cancelled => self.quit_dialog = None,
            }
        }
    }

    /// Cards on, as with windows and the default settings, so `--smoke` can draw them without a desktop.
    pub(crate) fn cards_on(&mut self) {
        self.notifier.running = true;
        self.notifier.shown = true;
        self.notifier.cards_style = true;
    }

    /// The big warning in the middle of the screen with the mouse (automation and performance alerts).
    pub fn alert(&mut self, title: &str, message: &str, level: &str, seconds: f64) {
        let screens = lum_ui::window::screens();
        let screen = lum_ui::window::cursor_screen(&screens).map(|i| screens[i].rect);
        self.alerts.show_alert(title, message, level, seconds, screen);
        self.waker.wake();
    }

    /// Tray → Quit everything, the "Quit all" hotkey and the palette ask first.
    pub fn confirm_quit(&mut self) {
        if self.quit_dialog.is_some() {
            return;
        }
        let dialog = lum_ui::dialog::AskDialog::confirm(
            egui::Id::unique("lum-quit"),
            &format!("Quit {APP_NAME}"),
            "Close Luminescent and every module?",
            "Quit",
            "Cancel",
            false,
        );
        let screens = lum_ui::window::screens();
        let screen = lum_ui::window::cursor_screen(&screens)
            .or((!screens.is_empty()).then_some(0))
            .map(|i| screens[i].clone());
        self.quit_dialog = Some(lum_ui::dialog::DialogWindow::new(dialog, screen));
        self.waker.wake();
    }

    /// Shuts down and starts again (in safe mode: no modules, automations paused).
    pub fn restart_app(&mut self, safe: bool) {
        // the line "restarting" is written once, when the new copy is started after shutting down
        tracing::debug!("asked to restart{}", if safe { " in safe mode" } else { "" });
        self.restart = Some(safe);
        self.note_keep_awake();
        self.quitting = true;
        self.waker.wake();
    }

    /// The chips under the clock: a new version, running timers and what the modules say.
    fn status_chips(&self, timers_apart: bool) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let skipped = self.settings.get_str("general.skip_version").unwrap_or_default();
        if let Some(release) = &self.updates.latest
            && self.settings.get_bool("general.update_badge", true)
            && !lum_core::version::same(&release.tag, skipped)
        {
            out.push(("↑".to_owned(), format!("Update {}", release.tag)));
        }
        if self.hotkeys.is_paused() {
            out.push(("⏸".to_owned(), "Hotkeys are paused".to_owned()));
        }
        if self.is_quiet_set() {
            out.push(("🌙".to_owned(), "Do not disturb".to_owned()));
        }
        match self.notices.unread() {
            0 => {}
            1 => out.push(("🔔".to_owned(), "1 new notification".to_owned())),
            n => out.push(("🔔".to_owned(), format!("{n} new notifications"))),
        }
        if !timers_apart {
            out.extend(self.status_lines().into_iter().take(4).map(|line| ("⏱".to_owned(), line)));
        }
        out.extend(self.host.running_refs().flat_map(|m| m.chips()));
        out
    }

    /// "CPU 12 %   RAM 8.1 / 31.2 GB" for the overlay's element, measured only while that is there to see.
    fn system_line(&mut self, ctx: &egui::Context, wanted: bool) -> Vec<(String, String)> {
        if wanted != self.overlay_measures {
            self.overlay_measures = wanted;
            let ctx = ctx.clone();
            let waker: lum_perf::Waker = Arc::new(move || ctx.request_repaint());
            self.perf.want("overlay", wanted.then(|| lum_perf::Want::every(2.0)), wanted.then_some(waker));
        }
        let Some(sample) = self.perf.latest().filter(|_| wanted) else { return Vec::new() };
        let ram = lum_perf::format::used_of(sample.mem.used, sample.mem.total);
        let line = format!("CPU {:.0} %   RAM {ram}", sample.cpu.usage);
        vec![("▤".to_owned(), line)]
    }

    fn show_overlay(&mut self, ctx: &egui::Context) {
        let now = ZonedDateTime::now();
        let tokens = Tokens::of(ctx);
        let open = self.overlay.is_open();
        let wants = |kind: &str| MainOverlay::wants(&self.overlay_config, &tokens, kind);
        let (media, timers, system) = (wants("media"), wants("timers"), wants("system"));
        let seconds = self.settings.get_bool("ui.clock_seconds", false);
        let full_day = self.settings.get_bool("ui.clock_24h", true);
        let time = lum_ui::overlay::chrome::time_text(now.datetime(), full_day, seconds);
        let widget = |kind: &str| open && self.dashboard.shows_widget(kind);
        let (rings, soon) = (widget("system"), widget("upcoming"));
        let upcoming = (wants("upcoming") || wants("next")) && open;
        let line = self.system_line(ctx, (system && open) || rings);
        let coming = self.upcoming_lines(upcoming || soon, now.datetime());
        let widget_data = lum_ui::dashboard::WidgetData {
            time: time.clone(),
            date: now.strftime("%A %d %B").to_string().to_uppercase().replace(" 0", " "),
            today: now.date(),
            timers: self.status_lines().into_iter().map(|line| ("⏱".to_owned(), line)).collect(),
            upcoming: coming.clone(),
            system: self.perf.latest().filter(|_| rings).map_or_else(Vec::new, |s| {
                let gpu = s.main_gpu().and_then(|g| g.load).map(|load| ("GPU", load));
                [Some(("CPU", s.cpu.usage)), gpu, Some(("RAM", s.mem.percent))]
                    .into_iter()
                    .flatten()
                    .collect()
            }),
        };
        let system = if system { line } else { Vec::new() };
        let data = lum_ui::overlay::ChromeData {
            time,
            now: Some(now.datetime()),
            seconds: seconds || lum_ui::overlay::chrome::wants_seconds(&self.overlay_config.chrome_items),
            date: now.strftime("%A %d %B").to_string().to_uppercase().replace(" 0", " "),
            hour: now.hour().clamp(0, 23) as u8,
            status: self.status_chips(timers),
            timers: self.status_lines().into_iter().take(6).map(|line| ("⏱".to_owned(), line)).collect(),
            media: if media {
                self.host.running_refs().flat_map(|m| m.overlay_lines(ctx, "media")).collect()
            } else {
                Vec::new()
            },
            system,
            upcoming: if upcoming { coming } else { Vec::new() },
            battery: self.battery_line(),
        };
        let mut themes_out = lum_ui::themes::Out::default();
        let mut settings_result = lum_ui::settings::Out::default();
        let tools = self.tool_sources();
        let (snap, tidy_style, tidy_order, show_icons) = self.dashboard_env_values();
        let today = now.strftime("%Y-%m-%d").to_string();
        let can_update = self.updates.can_install();
        // a module's page needs the module for itself, so what Settings shows about modules is made first
        let infos: std::collections::HashMap<&str, lum_ui::settings::ModuleInfo> = self
            .host
            .keys()
            .into_iter()
            .filter_map(|key| Some((key, module_info(&self.host, &self.actions, key)?)))
            .collect();
        let theme_names: Vec<(String, String)> =
            self.themes.themes().iter().map(|t| (t.id().to_owned(), t.name().to_owned())).collect();
        let auto_choices = if self.overlay.current() == "automation" {
            self.automation_choices()
        } else {
            Default::default()
        };
        // for the reminders in Settings, which can also be a box on the dashboard
        let (item_names, note_names) = if self.overlay.is_open() {
            (self.item_choices(), self.host.running_refs().flat_map(|m| m.note_choices()).collect())
        } else {
            (Vec::new(), Vec::new())
        };
        let module_looks = self.settings.get_bool("appearance.module_looks_on_pages", true);
        let guides = self.settings.get_bool("dashboard.align_guides", true);
        let lock_screen =
            self.host.is_running("caelestia") && self.settings.get_bool("dashboard.lock_screen_button", true);
        let single_click = self.settings.get_bool("dashboard.single_click_run", false);
        let undo_steps = self.settings.get_f64("dashboard.undo_steps").unwrap_or(50.0).max(0.0) as usize;
        let app_picker = self.settings.get_bool("dashboard.app_picker", true);
        let box_look = lum_ui::dashboard::BoxLook::from_settings(&self.settings);
        let toolbar = lum_ui::dashboard::Toolbar {
            side: lum_ui::overlay::nav::Side::from_key(
                self.settings.get_str("dashboard.toolbar_position").unwrap_or("bottom"),
            ),
            hides: self.settings.get_bool("dashboard.toolbar_autohide", false),
        };
        let run_stats = std::mem::take(&mut self.run_stats);
        let (dashboard_hints, automation_hints) =
            (self.dock_hints("dashboard"), self.dock_hints("automation"));
        let auto_minimap = self.settings.get_bool("automation.minimap", true);
        let auto_snap = self.settings.get_f64("automation.snap").unwrap_or(8.0).max(0.0) as f32;
        let auto_tooltips = self.settings.get_bool("automation.tooltips", true);
        let auto_history = self.settings.get_bool("automation.history", true);
        let auto_style = lum_ui::automation::Style::from_settings(&self.settings);
        let auto_recent = self.settings.get_str_list("automation.recent_nodes");
        let map_corner = match self.settings.get_str("automation.minimap_corner").unwrap_or_default() {
            "bottom_left" => egui::Align2::LEFT_BOTTOM,
            "top_right" => egui::Align2::RIGHT_TOP,
            "top_left" => egui::Align2::LEFT_TOP,
            _ => egui::Align2::RIGHT_BOTTOM,
        };
        let mut turn_on: Option<String> = None;
        let mut settings_of: Option<String> = None;
        let (mut quiet_to, mut notices_seen) = (None, false);
        let out = {
            let App {
                notices,
                overlay,
                overlay_config,
                themes_ui,
                themes,
                settings,
                settings_ui,
                hotkeys,
                dashboard,
                dashboard_ui,
                dashboard_keys,
                dash,
                host,
                safe_mode,
                overview,
                usage,
                paths,
                automation_ui,
                ..
            } = self;
            EnvData::of(settings).with(hotkeys, None, |env| {
                let is_running = |id: &str| dash.is_running(id);
                let key_owner = |combo: &str| hotkeys.owner_of(combo).map(str::to_owned);
                let key_user = |combo: &str| other_key_user(dashboard_keys, hotkeys, combo);
                let key_list = || dashboard_key_list(dashboard_keys);
                let module = |key: &str| infos.get(key).cloned();
                let theme_list = || theme_names.clone();
                let settings_env = lum_ui::settings::Env {
                    key_user: &key_user,
                    dashboard_keys: &key_list,
                    module: &module,
                    themes: &theme_list,
                    items: &|| item_names.clone(),
                    notes: &|| note_names.clone(),
                    version: VERSION,
                    today: &today,
                    now: now.datetime(),
                    can_update,
                };
                let dashboard_env = lum_ui::dashboard::Env {
                    snap,
                    tidy_style: &tidy_style,
                    tidy_order: &tidy_order,
                    show_icons,
                    safe_mode: *safe_mode,
                    is_running: &is_running,
                    key_owner: &key_owner,
                    tools: &tools,
                    guides,
                    single_click,
                    run_stats: &|id| run_stats.get(id).cloned(),
                    hints: dashboard_hints,
                    toolbar,
                    undo_steps,
                    app_picker,
                    look: box_look,
                    widgets: &widget_data,
                    lock_screen,
                };
                let mut page = |ui: &mut egui::Ui, slot: &PageSlot<'_>| -> PageFrame {
                    // `near` is the page's place on the desktop, only for placing the dialogs Themes and
                    // Settings open. Pages draw into their own `Ui`, whose rect is in window coordinates:
                    // on a screen that does not start at x 0 the desktop rect lies off the surface (R1).
                    let mut sub = |ui: &mut egui::Ui, key: &str, near: egui::Rect| -> PageFrame {
                        let rect = ui.max_rect();
                        match key {
                            "themes" => {
                                let out = themes_ui.page_ui(ui, near, themes, env);
                                themes_out.merge(out);
                                PageFrame { busy: themes_ui.busy() }
                            }
                            "settings" => {
                                let page_out = settings_ui.page_ui(ui, near, settings, &settings_env);
                                settings_result.merge(page_out);
                                PageFrame { busy: settings_ui.busy() }
                            }
                            "automation" => {
                                let choices =
                                    |name: &str| auto_choices.get(name).cloned().unwrap_or_default();
                                let env = lum_ui::automation::Env {
                                    choices: &choices,
                                    snap: auto_snap,
                                    minimap: auto_minimap,
                                    map_corner,
                                    tooltips: auto_tooltips,
                                    history: auto_history,
                                    style: auto_style,
                                    recent: &auto_recent,
                                    hints: automation_hints,
                                };
                                automation_ui.page(ui, rect, &env)
                            }
                            "notifications" => {
                                let quiet = settings.get_bool("general.dnd", false);
                                let kept = settings.get_bool("general.notify_history", true);
                                let out = lum_ui::notices::page(ui, rect, notices, quiet, kept, now.date());
                                notices_seen = true;
                                quiet_to = quiet_to.or(out.quiet);
                                if let Some(text) = out.copy {
                                    copy_notice(text);
                                }
                                PageFrame::default()
                            }
                            other if lum_ui::tools::overview::Overview::handles(other) => {
                                let reminders = host.is_running("reminders").then(|| {
                                    settings
                                        .get("reminders.items")
                                        .and_then(|v| v.as_array())
                                        .cloned()
                                        .unwrap_or_default()
                                });
                                let mut page_env = lum_ui::tools::overview::Env {
                                    usage,
                                    today: now.date(),
                                    now: now.datetime(),
                                    reminders: reminders.as_deref(),
                                    atlas_on: settings.get_bool("atlas_sync.enabled", false),
                                    atlas_file: paths.data_file("atlas_sync.json"),
                                    remember_day: settings.get_bool("ui.calendar_remember_day", false),
                                    daily_dots: settings.get_bool("ui.calendar_daily_dots", false),
                                    week_view: settings.get_str("ui.calendar_view") == Some("week"),
                                    week_numbers: settings.get_bool("ui.calendar_week_numbers", false),
                                    range: settings
                                        .get_str("ui.usage_range")
                                        .and_then(|r| r.parse().ok())
                                        .unwrap_or(30),
                                };
                                overview.show(other, ui, rect, &mut page_env)
                            }
                            other if other.starts_with("widget:") => {
                                let kind = other.trim_start_matches("widget:");
                                let keys: Vec<&str> = host.running_refs().map(|m| m.key()).collect();
                                let mut cx = lum_ui::UiCx::new(ctx, settings);
                                let drawn = keys.into_iter().any(|key| {
                                    host.running_module(key)
                                        .is_some_and(|m| m.widget(ui, rect, kind, &mut cx))
                                });
                                if !drawn {
                                    let words = "Its module is turned off (Settings).";
                                    ui.centered_and_justified(|ui| {
                                        ui.add(lum_ui::text::hint(words).px(12.0).wrap());
                                    });
                                }
                                PageFrame::default()
                            }
                            other => {
                                let owner = host
                                    .running_refs()
                                    .find(|m| m.page_key() == Some(other))
                                    .map(|m| m.key());
                                match owner.and_then(|key| host.running_module(key)) {
                                    Some(module) => {
                                        let base = Tokens::of(ctx);
                                        let own =
                                            module_looks.then(|| base.for_section(module.key())).flatten();
                                        if let Some(own) = &own {
                                            // the page is drawn on the theme's own background: this module's first
                                            lum_ui::paint::fill(
                                                ui.painter(),
                                                rect,
                                                own.r(),
                                                own,
                                                lum_theme::Role::BgBase,
                                                1.0,
                                            );
                                            ui.set_style(std::sync::Arc::new(own.style()));
                                            own.clone().install(ctx);
                                        }
                                        let mut cx = lum_ui::UiCx::new(ctx, settings);
                                        cx.choices = lum_ui::Choices {
                                            themes: &theme_names,
                                            items: &item_names,
                                            notes: &note_names,
                                        };
                                        let frame = module.page(ui, rect, &mut cx);
                                        if own.is_some() {
                                            (*base).clone().install(ctx);
                                        }
                                        frame
                                    }
                                    None => {
                                        let module_key = lum_ui::overlay::pages::page_module(other);
                                        match lum_ui::overlay::pages::placeholder(ui, other) {
                                            Some(Asked::TurnOn) => turn_on = Some(module_key.to_owned()),
                                            Some(Asked::Settings) => {
                                                settings_of = Some(module_key.to_owned());
                                            }
                                            None => {}
                                        }
                                        PageFrame::default()
                                    }
                                }
                            }
                        }
                    };
                    match slot.key {
                        "dashboard" => dashboard_ui.show(ui, slot, dashboard, &dashboard_env, &mut sub),
                        _ if slot.extra_screen.is_some() => PageFrame::default(),
                        key => sub(ui, key, slot.on_desktop),
                    }
                };
                overlay.show(ctx, overlay_config, &data, &mut page)
            })
        };
        if let Some(key) = turn_on {
            self.set_module_on(&key, true);
        }
        if let Some(on) = quiet_to {
            self.set_quiet(on);
        }
        if notices_seen {
            // the marks of the new ones stay for as long as the page is open
            self.notices_open = true;
        } else if std::mem::take(&mut self.notices_open) {
            self.notices.read_all();
        }
        if let Some(section) = settings_of {
            self.open_settings(&section);
        }
        self.run_stats = run_stats;
        let dashboard_out = self.dashboard_ui.take_out();
        self.dashboard_out(dashboard_out);
        self.automation_page_out();
        self.settings_out(settings_result);
        if self.settings_ui.recording_left() {
            self.hotkeys.set_suspended(false);
        }
        self.unsaved_settings();
        self.themes_out(themes_out);
        let overview_out = self.overview.take_out();
        if let Some((key, value)) = overview_out.save {
            self.settings.set(key, serde_json::json!(value));
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not store {key}: {e}");
            }
        }
        if let Some(day) = overview_out.new_reminder {
            self.host.each_running("making a reminder", |m| {
                m.new_reminder_on(day);
            });
            self.open_overlay("reminders");
        }
        if overview_out.open_today {
            self.open_overlay("today");
        }
        if let Some(section) = overview_out.open_settings {
            // the Calendar's Sync with Atlas starts hosting when Atlas Sync runs, as Python's page does
            if section == "atlas_sync" && self.host.is_running("atlas_sync") {
                self.run_action("atlas_sync:host");
            } else {
                self.open_settings(&section);
            }
        }
        if out.first_frame
            && let Some(asked) = self.open_asked.take()
        {
            self.opened_in(asked);
        }
        if let Some(text) = out.palette {
            self.open_palette(&text);
        }
        if let Some(key) = out.repair {
            self.repair_page(&key);
        }
        if let Some(list) = out.chrome {
            self.settings.set("ui.chrome_items", serde_json::Value::Array(list.clone()));
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not save the overlay's layout: {e}");
            }
            self.overlay_config.chrome_items = list;
        }
        for act in out.nav {
            self.bar_asked(act);
        }
        if out.tour == Some(lum_ui::overlay::TourAct::AddItem) {
            self.overlay.show_page("dashboard");
            self.dashboard_ui.add_first_item(&self.dashboard);
        }
        if out.closed {
            self.overlay_closed();
            // a bar may have been shown or hidden meanwhile (Hyprland sends no event for that): the next open
            // gets fresh reserved space and border without asking on the UI thread
            lum_ui::window::refresh_screens_soon();
            self.refresh_edge(self.notifier.running);
        } else if self.overlay.is_open() {
            // the clock changes once a minute; running timers in the chips every second
            let secs = if data.ticks_every_second() { 1 } else { 60 - now.second().clamp(0, 59) as u64 };
            ctx.request_repaint_after(Duration::from_secs(secs));
        }
    }

    fn with_themes_ui<R>(
        &mut self,
        f: impl FnOnce(&mut lum_ui::themes::ThemesUi, &mut ThemeStore, &lum_ui::themes::Env<'_>) -> R,
    ) -> R {
        let App { themes_ui, themes, settings, hotkeys, desktop_now, .. } = self;
        EnvData::of(settings).with(hotkeys, desktop_now.as_ref(), |env| f(themes_ui, themes, env))
    }

    /// File dialogs the Themes window wants (they answer through the mailbox) and its desktop notices.
    fn themes_out(&mut self, out: lum_ui::themes::Out) {
        for ask in out.files {
            let mailbox = self.mailbox.clone();
            let job = ask.job.clone();
            let answered = job.clone();
            let done = move |path| mailbox.send(AppMsg::ThemeFile(answered, path));
            if matches!(job, lum_ui::themes::page::FileJob::ExportFolder(_)) {
                lum_platform::dialogs::pick_folder(ask.request, done);
            } else if ask.save {
                lum_platform::dialogs::save_file(ask.request, done);
            } else {
                lum_platform::dialogs::open_file(ask.request, done);
            }
        }
        for (title, text) in out.notify {
            self.notifier.notify(&title, &text, 4000);
        }
        if let Some(suspended) = out.suspend_keys {
            self.hotkeys.set_suspended(suspended);
        }
        for ask in out.asks {
            self.editor_ask(ask);
        }
        for ask in out.looks {
            self.look_asked(ask);
        }
        if let Some(live) = out.live {
            self.live_theme = live;
            self.restyle();
        }
    }

    pub fn emit(&mut self, name: &str, text: &str) {
        self.events.emit(name, text);
        let event = lum_core::events::Event { name: name.to_owned(), text: text.to_owned() };
        self.with_modules(|host, cx, actions| host.dispatch(&event, cx, actions));
    }

    /// Answers one ctl line. The flag says whether the app should quit.
    pub fn handle_ctl(&mut self, line: &str) -> (String, bool) {
        let command = match ctl::parse(line) {
            Ok(command) => command,
            Err(e) => return (format!("error: {e}"), false),
        };
        let answer = match command {
            CtlCommand::Ping => "pong".to_owned(),
            CtlCommand::Status => self.status(),
            CtlCommand::Overlay(page) => {
                tracing::info!("asked to open: {line}");
                let page = page.map(|p| p.to_lowercase()).unwrap_or_else(|| self.overlay_config.start_page());
                if lum_ui::overlay::pages::title(&page).is_none() {
                    return (format!("error: there is no page called {page}"), false);
                }
                self.open_overlay(&page);
                "ok".to_owned()
            }
            CtlCommand::Settings(section) => {
                tracing::info!("asked to open: {line}");
                self.open_settings(section.as_deref().unwrap_or_default());
                "ok".to_owned()
            }
            CtlCommand::Palette => {
                tracing::info!("asked to open: {line}");
                self.open_palette("");
                "ok".to_owned()
            }
            CtlCommand::Action(id) => self.run_action(&id),
            CtlCommand::Theme(which) => self.ctl_theme(&which),
            CtlCommand::Notify(title, text) => {
                self.notifier.notify(&title, &text, 4000);
                "ok".to_owned()
            }
            CtlCommand::Alert(title, text) => {
                self.alert(&title, &text, "warning", 0.0);
                "ok".to_owned()
            }
            CtlCommand::Toggle(page) => {
                let page = page.map(|p| p.to_lowercase());
                if let Some(page) = &page
                    && lum_ui::overlay::pages::title(page).is_none()
                {
                    return (format!("error: there is no page called {page}"), false);
                }
                // on another page than the one asked for it goes there instead of away
                match page {
                    Some(page) if !self.overlay.is_open() || self.overlay.current() != page => {
                        self.open_overlay(&page);
                    }
                    _ => self.toggle_overlay(),
                }
                "ok".to_owned()
            }
            CtlCommand::Hide => {
                self.hide_overlay();
                "ok".to_owned()
            }
            CtlCommand::KeepAwake(how) => {
                let Some(keep) = &mut self.keep_awake else {
                    return ("error: keep awake is not there".to_owned(), false);
                };
                let on = how.from(keep.is_on());
                if on != keep.is_on() {
                    keep.set(on, "");
                }
                on_off(on)
            }
            CtlCommand::Hotkeys(how) => {
                let on = how.from(!self.hotkeys.is_paused());
                self.pause_hotkeys(!on);
                on_off(on)
            }
            CtlCommand::Restart(safe) => {
                self.restart_app(safe);
                "ok".to_owned()
            }
            CtlCommand::Update(install) => {
                if install {
                    self.install_update()
                } else {
                    self.check_updates(true)
                }
                "ok".to_owned()
            }
            CtlCommand::Module(key, how) => {
                if !self.host.keys().contains(&key.as_str()) {
                    let known = self.host.keys().join(", ");
                    return (format!("error: there is no module called {key} (there are {known})"), false);
                }
                let on = how.from(self.host.is_running(&key));
                self.set_module_on(&key, on);
                on_off(self.host.is_running(&key))
            }
            CtlCommand::Automation(pause) => {
                if pause == self.settings.get_bool("automation.enabled", true) {
                    self.toggle_automation_pause();
                }
                "ok".to_owned()
            }
            CtlCommand::Get(key) => match self.settings.get(&key) {
                Some(value) => value.to_string(),
                None => format!("error: there is no setting called {key}"),
            },
            CtlCommand::Set(key, value) => self.ctl_set(&key, value),
            CtlCommand::Help => ctl::HELP.to_owned(),
            CtlCommand::Quit => return ("bye".to_owned(), true),
        };
        (answer, false)
    }

    /// A script changes a setting. Off until Settings says so: any program of yours could do it.
    fn ctl_set(&mut self, key: &str, value: serde_json::Value) -> String {
        if !self.settings.get_bool("general.ctl_set", false) || key == "general.ctl_set" {
            return "error: Settings → General → Scripts may change settings is off".to_owned();
        }
        let Some((section, name)) = key.split_once('.') else {
            return format!("error: there is no setting called {key}");
        };
        let field = self
            .settings
            .schema()
            .section(section)
            .and_then(|s| s.fields.iter().find(|f| f.key == name))
            .filter(|f| f.is_stored());
        let Some(field) = field else { return format!("error: there is no setting called {key}") };
        let kind = |v: &serde_json::Value| std::mem::discriminant(v);
        if !field.default.is_null() && kind(&field.default) != kind(&value) {
            return format!("error: {key} is like {}, not like {value}", field.default);
        }
        if !field.choices.is_empty() && !field.choices.iter().any(|(v, _)| *v == value) {
            let known: Vec<String> = field.choices.iter().map(|(v, _)| v.to_string()).collect();
            return format!("error: {key} can be {}", known.join(", "));
        }
        self.settings.set(key, value);
        if let Err(e) = self.settings.save_quiet() {
            return format!("error: {e}");
        }
        self.settings_saved(&[section.to_owned()]);
        "ok".to_owned()
    }

    fn ctl_theme(&mut self, which: &str) -> String {
        match which.to_lowercase().as_str() {
            "next" => self.next_theme(1),
            "previous" | "prev" => self.next_theme(-1),
            "back" => self.last_theme(),
            _ => {
                let found = self
                    .themes
                    .themes()
                    .iter()
                    .find(|t| t.id() == which || t.name().eq_ignore_ascii_case(which));
                let Some(id) = found.map(|t| t.id().to_owned()) else {
                    return format!("error: there is no theme called {which}");
                };
                self.apply_theme(&id);
            }
        }
        format!("ok: {}", self.themes.active().name())
    }

    fn status(&self) -> String {
        let errors: serde_json::Map<String, serde_json::Value> =
            self.host.errors().into_iter().map(|(k, e)| (k.to_owned(), e.into())).collect();
        json!({
            "version": VERSION,
            "pid": std::process::id(),
            "home": self.paths.home.display().to_string(),
            "safe_mode": self.safe_mode,
            "theme": self.themes.active().name(),
            "modules": self.host.running(),
            "module_errors": errors,
            "hotkey_latency_p99_ms": self.hotkeys.latency_p99_ms(),
            "overlay_open_ms": open_times(&self.open_times),
        })
        .to_string()
    }

    /// Runs `"<owner>:<action>"` (Dashboard Tools tab, command palette, ctl), with the Python wording.
    pub fn run_action(&mut self, id: &str) -> String {
        let (owner, _) = id.split_once(':').unwrap_or((id, ""));
        let title = self.host.title(owner).unwrap_or(owner);
        if self.actions.find(id).is_err() && self.host.keys().contains(&owner) && !self.host.is_running(owner)
        {
            return format!("error: {title} is turned off. Turn it on in Settings → {title}.");
        }
        match self.actions.run(id) {
            Ok(done) => {
                let label = done.action.label.clone();
                self.usage.record("tools", id, &format!("{title}: {label}"));
                self.usage.activity("tool", &label, None, None);
                "ok".to_owned()
            }
            Err(e) => format!("error: {e}"),
        }
    }

    /// Writes what is waiting to be saved now.
    fn flush_stores(&mut self) {
        self.settings.flush();
        self.usage.flush();
        self.usage.written();
        self.themes.flush();
        self.dashboard_flush();
        self.palette.flush();
    }

    pub fn shutdown(&mut self) {
        if std::mem::replace(&mut self.shut_down, true) {
            return;
        }
        tracing::info!("shutting down");
        self.stop_automation();
        self.perf.shutdown();
        lum_perf::reads::close();
        lum_ui::panel_places::flush();
        self.flush_stores();
        self.toasts.clear();
        self.with_modules(|host, cx, actions| host.stop_all(cx, actions));
        // a vault that was switched off in the middle of something finishes it first
        lum_ui::vault::wait_for_closing();
        if let Some(start_guard) = &self.start_guard {
            start_guard.ok();
        }
        self.hotkeys.shutdown();
        if let Some(d) = &self.theme_desktop {
            d.quit();
        }
        if let Some(k) = &self.keep_awake {
            k.shutdown();
        }
        if let Some(t) = &self.tray {
            t.stop();
        }
        self.desktop.shutdown();
        // dropping the runtime drops the listener, which removes the socket file
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(1));
        }
    }
}

/// Which hardware readings Settings → Performance allows. It counts for everything that measures, also while the
/// Performance module is off.
fn configure_reads(settings: &Settings) {
    lum_perf::reads::configure(
        settings.get_bool("performance.gpu_details", true),
        settings.get_bool("performance.gpu_apps", true),
        settings.get_bool("performance.read_notes", false),
    );
}

/// The palette's own entries (`lum:` ids), with the Python labels.
/// The clipboard can wait on whoever owns it, so not on this thread.
fn copy_notice(text: String) {
    std::thread::spawn(move || {
        if let Err(e) = lum_platform::clipboard::set_text(&text) {
            tracing::warn!("could not copy the notification: {e}");
        }
    });
}

/// The setting with the hotkey of some of them.
const LUMINESCENT_KEYS: &[(&str, &str)] = &[
    ("Next theme", "ui.theme_cycle_hotkey"),
    ("Previous theme", "ui.theme_prev_hotkey"),
    ("Pause or resume every hotkey", "general.pause_hotkeys_hotkey"),
    ("Keep awake on / off", "general.keep_awake_hotkey"),
    ("Do not disturb on / off", "general.dnd_hotkey"),
    ("Show the hotkey cheat sheet", "ui.cheatsheet_hotkey"),
    ("Quit Luminescent\u{2026}", "general.force_quit_hotkey"),
];

/// "Timer", with its key behind it when it has one.
fn with_keys(title: &str, keys: &str) -> String {
    if keys.is_empty() { title.to_owned() } else { format!("{title} \u{b7} {keys}") }
}

const LUMINESCENT_ENTRIES: &[&str] = &[
    "Next theme",
    "Previous theme",
    "Back to the theme before (undo a theme switch)",
    "Reset stuck keys",
    "Pause or resume every hotkey",
    "Check for updates",
    "Update Luminescent now",
    "Keep awake on / off",
    "Do not disturb on / off",
    "Show the hotkey cheat sheet",
    "Show the welcome tour",
    "Open the log file",
    "Open the data folder",
    "Check my setup",
    "Export a backup\u{2026}",
    "Restart Luminescent",
    "Restart in safe mode (no modules, automations paused)",
    "Quit Luminescent…",
];

/// A row of the palette for each window, the ones used last first.
#[cfg(target_os = "linux")]
fn window_entries(mut clients: Vec<lum_hypr::socket::Client>) -> Vec<lum_ui::palette::Entry> {
    clients
        .retain(|c| !c.address.is_empty() && c.class != lum_platform::desktop::APP_ID && !c.title.is_empty());
    clients.sort_by_key(|c| c.focus_history_id);
    // the one you are in is where you are already
    if clients.first().is_some_and(|c| c.focus_history_id == 0) {
        clients.rotate_left(1);
    }
    let place = |c: &lum_hypr::socket::Client| match c.workspace.name.strip_prefix("special") {
        Some("") => "scratchpad".to_owned(),
        Some(name) => name.trim_start_matches(':').to_owned(),
        None => format!("workspace {}", c.workspace.name),
    };
    let row = |c: &lum_hypr::socket::Client| {
        let hint = format!("{} \u{b7} {}", c.class, place(c));
        lum_ui::palette::Entry::new(format!("win:{}", c.address), &c.title, hint, "window")
    };
    clients.iter().map(row).collect()
}

fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.to_owned()
}

/// What the Themes page and its windows need to know about the rest of the app.
/// What the Themes and Settings windows read about the settings, taken in one go so the page can then hold
/// the settings mutably.
struct EnvData {
    profiles: Vec<lum_core::settings::Profile>,
    toast_style: String,
    hyprland: bool,
    markers: bool,
    previews_all: bool,
    live: bool,
    contrast: bool,
    reorder: bool,
    looks: bool,
    desktop: lum_ui::themes::DesktopSettings,
}

impl EnvData {
    fn of(settings: &Settings) -> EnvData {
        EnvData {
            profiles: settings.profiles(),
            toast_style: settings.get_str("general.toast_style").unwrap_or("glow").to_owned(),
            hyprland: lum_platform::desktop::places_windows_by_rule(),
            markers: settings.get_bool("appearance.editor_markers", true),
            previews_all: settings.get_bool("appearance.editor_preview_all", true),
            live: settings.get_bool("appearance.editor_live", false),
            contrast: settings.get_bool("appearance.contrast_warnings", true),
            reorder: settings.get_bool("appearance.drag_reorder", true),
            looks: settings.get_bool("appearance.looks", true),
            desktop: desktop::editor_settings(settings),
        }
    }

    /// `now` is what the theme editor's desktop pages read from the desktop, once it has been read.
    fn with<R>(
        &self,
        hotkeys: &HotkeyManager,
        now: Option<&lum_desktop::DesktopNow>,
        f: impl FnOnce(&lum_ui::themes::Env<'_>) -> R,
    ) -> R {
        // the same answer as Settings::profile_name
        let profile_name = |id: &str| match self.profiles.iter().find(|p| p.id == id) {
            Some(p) if !p.name.is_empty() => p.name.clone(),
            Some(p) => p.id.clone(),
            None => "Default".to_owned(),
        };
        let key_owner =
            |combo: &str| hotkeys.owner_of(combo).filter(|owner| *owner != "themes").map(str::to_owned);
        let env = lum_ui::themes::Env {
            profile_name: &profile_name,
            profiles: self
                .profiles
                .iter()
                .filter(|p| p.id != "default")
                .map(|p| (p.id.clone(), p.name.clone()))
                .collect(),
            key_owner: &key_owner,
            toast_style: self.toast_style.clone(),
            hyprland: self.hyprland,
            // Caelestia is a Linux shell; Windows has no pages for it
            caelestia: !cfg!(windows),
            markers: self.markers,
            previews_all: self.previews_all,
            live: self.live,
            contrast: self.contrast,
            reorder: self.reorder,
            looks: self.looks,
            desktop: self.desktop.clone(),
            now,
        };
        f(&env)
    }
}

/// What other than the Settings page's own fields uses a hotkey: a dashboard item or a theme's key.
fn other_key_user(
    dashboard_keys: &std::collections::HashMap<String, String>,
    hotkeys: &HotkeyManager,
    combo: &str,
) -> Option<String> {
    let normal = hotkeys::keys::normalize(combo);
    if let Some(what) = dashboard_keys.get(&normal) {
        return Some(what.clone());
    }
    (hotkeys.owner_of(&normal) == Some("themes")).then(|| "a theme's own key (Themes)".to_owned())
}

fn dashboard_key_list(dashboard_keys: &std::collections::HashMap<String, String>) -> Vec<(String, String)> {
    let mut keys: Vec<(String, String)> =
        dashboard_keys.iter().map(|(c, w)| (c.clone(), w.clone())).collect();
    keys.sort();
    keys
}

/// A module's section on the Settings page: its buttons while it runs, "Turn it on" while it does not.
fn module_info(
    host: &ModuleHost<dyn UiModule>,
    actions: &ActionRegistry,
    key: &str,
) -> Option<lum_ui::settings::ModuleInfo> {
    if !host.keys().contains(&key) {
        return None;
    }
    Some(lum_ui::settings::ModuleInfo {
        title: host.title(key).unwrap_or(key).to_owned(),
        running: host.is_running(key),
        actions: actions
            .all()
            .iter()
            .filter(|r| r.owner == key)
            .map(|r| (r.full_id(), r.action.label.clone()))
            .collect(),
        error: host.errors().into_iter().find(|(k, _)| *k == key).map(|(_, e)| e),
    })
}

/// The overlay's open times for `ctl status`: the last one, the middle one and the slowest, in ms.
fn open_times(times: &[f64]) -> serde_json::Value {
    if times.is_empty() {
        return serde_json::Value::Null;
    }
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    let round = |ms: f64| (ms * 10.0).round() / 10.0;
    json!({
        "count": times.len(),
        "last": round(times[times.len() - 1]),
        "median": round(sorted[sorted.len() / 2]),
        "max": round(sorted[sorted.len() - 1]),
    })
}

/// Once a week: zip the setup into data/backups and keep the newest five. Checked 20 s after the start and
/// every 6 hours after that.
async fn weekly_backups(paths: Paths, clock: Arc<dyn Clock>, on: Arc<std::sync::atomic::AtomicBool>) {
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        // switched on or off while it runs
        if !on.load(std::sync::atomic::Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_secs(60)).await;
            continue;
        }
        let (paths, clock) = (paths.clone(), clock.clone());
        let made =
            tokio::task::spawn_blocking(move || backup::weekly(&paths, clock.now(), clock.timestamp())).await;
        match made {
            Ok(Err(e)) => tracing::error!("weekly backup failed: {e}"),
            Err(e) => tracing::error!("weekly backup failed: {e}"),
            Ok(Ok(_)) => {}
        }
        tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_is_shutting_down_was_not_asked() {
        assert_eq!(understood("ok\n"), Ok(()));
        assert_eq!(
            understood("Luminescent is shutting down."),
            Err("Luminescent is shutting down.".to_owned())
        );
        assert!(understood("error: 'overlay' did not answer in time").is_err());
    }
}
