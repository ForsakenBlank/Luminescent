//! System Settings: the computer's own settings in one panel, on Linux and Windows (`modules/syscontrol.py`).
//!
//!   * Displays: every monitor drawn where it is. Drag one to move it (it snaps against the others), pick its
//!     resolution, refresh rate, scale, rotation, main screen and variable refresh, switch it off, show a big
//!     number on each screen. Changes ask "keep these?" and go back by themselves after 15 seconds, in case a
//!     screen goes black.
//!   * Brightness (DDC/CI for monitors, the backlight for laptops) and night light.
//!   * Mouse, touchpad, keyboard, windows & desktop (Hyprland), appearance, Explorer & taskbar (Windows), power &
//!     sleep, date & time, network & system.
//!   * Sound devices and volume, workspace sets on Hyprland, and what this computer is.
//!
//! The talking to the system is in `lum_perf::settings` and `lum_platform::sound`, always on worker threads.
//! Hyprland forgets runtime changes when its config reloads, so with Keep my changes on, what you changed here
//! goes back on after a reload and when Luminescent starts.

pub mod displays;
#[cfg(unix)]
mod motion;
pub mod mouse;
pub mod pages;
pub mod workspaces;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Align, Layout, Rect, Ui, UiBuilder, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_perf::settings::brightness::Screen;
use lum_perf::settings::displays::Monitor;
use lum_perf::settings::night::NightLight;
use lum_perf::settings::{self as sys, Desk, GROUPS};
use lum_perf::tweaks::{Tweak, Val};
use lum_platform::desktop::DesktopEvent;
use lum_platform::sound::Flow;
use serde_json::{Value, json};

use crate::dialog::{AskDialog, DialogWindow, Outcome};
use crate::overlay::PageFrame;
use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::system::pages::{hint, scroll_page};
use crate::system::rows::{Pending, slider_value};
use crate::theme::Tokens;
use crate::tools::{dialog_id, dialog_window};
use crate::widgets::sidebar::{Row, SideBar};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};
use displays::{Edit, Keep, MapState};
use pages::Devices;

/// The pages that are always there: key and label. ☀ and ♪ are Python's icons; its ⓘ is not in the fonts, so This computer has ℹ.
const FIXED: &[(&str, &str)] =
    &[("displays", "▭  Displays"), ("screen", "☀  Brightness & night"), ("sound", "♪  Sound")];
const WORKSPACES: (&str, &str) = ("workspaces", "▦  Workspaces");
#[cfg(unix)]
const MOTION: (&str, &str) = ("motion", "≈  Animations");
const ABOUT: (&str, &str) = ("about", "ℹ  This computer");

/// The numbers Identify shows until when: number, connector, the screen's rectangle.
/// The Identify numbers' layer where they are layers of the desktop (D83): above everything, full-screen apps
/// included, so every screen shows its number.
pub const IDENTIFY_LAYER: crate::window::Layer = crate::window::Layer::Overlay;

/// What an Identify number asks of the layer-shell host: its box in the middle of its screen, never the mouse or
/// the keys.
pub fn identify_spec(screen: &crate::window::Screen, rect: Rect) -> crate::window::LayerSpec {
    use crate::window::{Input, Keyboard, LayerSpec};
    LayerSpec::at(screen, rect, IDENTIFY_LAYER).keyboard(Keyboard::None).input(Input::Through)
}

type Shown = (Instant, Vec<(usize, String, crate::window::Screen)>);
type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

#[derive(Debug)]
enum Cmd {
    Toggle,
    OpenDisplays,
    Identify,
    ToggleNight,
    /// The brightness keys: so much up or down.
    Brighter(i32),
    Power(String),
    /// What the workers found or did.
    Options(Vec<Tweak>),
    OptionFailed {
        key: String,
        label: String,
        error: String,
        now: Option<Val>,
    },
    OptionKept {
        key: String,
        value: Val,
    },
    Monitors(Vec<Monitor>),
    Applied {
        before: Vec<Monitor>,
        want: Vec<Monitor>,
    },
    IdentifyThese(Vec<Monitor>),
    Screens(Vec<Screen>),
    Sound(Box<Devices>),
    Volume(Option<(f64, bool)>),
    About(Vec<(String, String)>),
    Profiles(Vec<(String, String)>),
    Workspaces {
        available: bool,
        order: Vec<String>,
    },
    /// What Caelestia's bar had before the workspace sets changed it.
    #[cfg_attr(not(unix), allow(dead_code))]
    BarBefore(Value),
    /// What came of asking for this warmth, and whether to say so.
    Night {
        kelvin: u32,
        result: Result<(), String>,
        tell: bool,
    },
    OpenMouse,
    Mice(sys::mouse::Found),
    /// How Hyprland animates each thing now.
    #[cfg(unix)]
    Motion(lum_hypr::animations::Set),
    /// A mouse was written to: what was asked (`None` after Restore), how it went and what it is now.
    MouseDone {
        model: String,
        want: Option<sys::mouse::Want>,
        result: Result<bool, String>,
        now: sys::mouse::Found,
    },
    Notify(&'static str, String),
}

#[derive(Debug)]
enum Ask {
    Keep,
}

/// One place the pages are drawn: the floating window or the overlay's page. Each keeps its own page and drag.
#[derive(Debug)]
struct View {
    page: String,
    map: MapState,
}

impl View {
    fn new() -> View {
        View { page: "displays".into(), map: MapState::default() }
    }
}

/// The module's settings, as last read or written.
#[derive(Debug, Clone, Default)]
struct Saved {
    keep: bool,
    /// Options changed here that Hyprland forgets: key → value.
    options: serde_json::Map<String, Value>,
    monitors: Vec<Value>,
    /// `syscontrol.animations`: how each kind of Hyprland's animations was set here.
    animations: Value,
    night_on: bool,
    night_kelvin: u32,
    workspaces: Value,
    /// `syscontrol.mouse_card`, `mouse_keep`, and what was applied to each mouse by its model.
    mouse_card: bool,
    mouse_keep: bool,
    mice: serde_json::Map<String, Value>,
    /// `syscontrol.refresh_on_open`
    refresh_on_open: bool,
    /// `syscontrol.mark_changed`
    mark_changed: bool,
    /// `syscontrol.brightness_link`, `brightness_step`
    brightness_link: bool,
    brightness_step: i32,
    schedule: pages::Schedule,
}

/// "9:5", "21.30" or "2130" as "21:30"; `None` when it is no time.
pub fn clock_time(text: &str) -> Option<String> {
    let text = text.trim().replace(['.', ' ', 'h'], ":");
    let (h, m) = match text.split_once(':') {
        Some((h, m)) => (h.to_owned(), if m.is_empty() { "0".to_owned() } else { m.to_owned() }),
        None if text.len() == 4 && text.is_ascii() => (text[..2].to_owned(), text[2..].to_owned()),
        None => (text, "0".to_owned()),
    };
    let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// Whether night light is on at `now` (minutes since midnight) between two times, and the minutes until that changes.
fn night_at(from: &str, to: &str, now: i32) -> Option<(bool, i32)> {
    const DAY: i32 = 24 * 60;
    let minutes = |text: &str| -> Option<i32> {
        let time = clock_time(text)?;
        Some(time[..2].parse::<i32>().ok()? * 60 + time[3..].parse::<i32>().ok()?)
    };
    let (from, to) = (minutes(from)?, minutes(to)?);
    if from == to {
        return None;
    }
    let until = |t: i32| (t - now - 1).rem_euclid(DAY) + 1;
    let on = until(to) < until(from);
    Some((on, until(if on { to } else { from })))
}

/// The outputs and inputs there are, each with the default one.
fn sound_devices() -> Devices {
    (lum_platform::sound::devices(Flow::Output), lum_platform::sound::devices(Flow::Input))
}

pub struct SystemModule {
    services: Services,
    inbox: Inbox<Cmd>,
    desk: Desk,
    running: bool,
    clock: Clock,
    panel: FloatingPanel,
    panel_view: View,
    page_view: View,
    saved: Saved,
    options: Option<Vec<Tweak>>,
    options_asked: bool,
    pending: Pending,
    edit: Edit,
    monitors_asked: bool,
    keep: Option<Keep>,
    dialog: Option<(DialogWindow, Ask)>,
    identify: Option<Shown>,
    screens: Option<Vec<Screen>>,
    screens_asked: bool,
    brightness: Pending,
    night: Arc<Mutex<NightLight>>,
    night_tool: &'static str,
    /// Where the night light slider is (the warmth it switches on with).
    night_slider: u32,
    night_moving: Pending,
    /// What the schedule last asked for: a switch by hand holds until its next turn.
    scheduled: Option<bool>,
    schedule_due: Option<Instant>,
    /// Steps of the brightness keys that wait for the screens to be read.
    steps: i32,
    screens_at: Option<Instant>,
    /// What is typed over the pages.
    search: String,
    devices: Option<Box<Devices>>,
    volume: Option<(f64, bool)>,
    sound_asked: bool,
    volume_moving: Pending,
    about: Option<Vec<(String, String)>>,
    about_asked: bool,
    profiles: Vec<(String, String)>,
    ws_state: Option<(bool, Vec<String>)>,
    ws_asked: bool,
    ws_due: Option<Instant>,
    mouse: mouse::Card,
    #[cfg(unix)]
    motion: motion::Page,
    /// A change of an animation goes to Hyprland once the mouse has rested on it.
    #[cfg(unix)]
    motion_due: Option<Instant>,
    /// The page shown in the window and in the overlay last, and in which pass.
    shown: [(String, u64); 2],
}

impl std::fmt::Debug for SystemModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemModule").field("running", &self.running).finish_non_exhaustive()
    }
}

impl SystemModule {
    pub fn new(services: &Services) -> SystemModule {
        SystemModule::with_desk(services, Desk::detect())
    }

    /// With a desktop of the caller's choosing (tests hand in a pretend Hyprland).
    pub fn with_desk(services: &Services, desk: Desk) -> SystemModule {
        let geometry = Geometry { x: 0.0, y: 0.0, w: 940.0, h: 680.0 };
        SystemModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            desk,
            running: false,
            clock: Arc::new(Instant::now),
            panel: FloatingPanel::new("syscontrol", "System Settings", geometry)
                .min_size(vec2(820.0, 560.0))
                .drag_needs_edit_mode(false),
            panel_view: View::new(),
            page_view: View::new(),
            saved: Saved::default(),
            options: None,
            options_asked: false,
            pending: Pending::new(Duration::from_millis(250)),
            edit: Edit::default(),
            monitors_asked: false,
            keep: None,
            dialog: None,
            identify: None,
            screens: None,
            screens_asked: false,
            brightness: Pending::new(Duration::from_millis(350)),
            night: Arc::new(Mutex::new(NightLight::default())),
            night_tool: "",
            night_slider: 4000,
            night_moving: Pending::new(Duration::from_millis(300)),
            scheduled: None,
            schedule_due: None,
            steps: 0,
            screens_at: None,
            search: String::new(),
            devices: None,
            volume: None,
            sound_asked: false,
            volume_moving: Pending::new(Duration::from_millis(120)),
            about: None,
            about_asked: false,
            profiles: Vec::new(),
            ws_state: None,
            ws_asked: false,
            ws_due: None,
            mouse: mouse::Card::default(),
            #[cfg(unix)]
            motion: motion::Page::default(),
            #[cfg(unix)]
            motion_due: None,
            shown: Default::default(),
        }
    }

    /// What ratbagd would answer (tests have no such service).
    pub fn set_mice(&mut self, found: sys::mouse::Found) {
        self.mouse.asked = true;
        self.mouse.found = Some(found);
    }

    /// The time the 15 s of "keep these?" are counted in (tests pass a made-up clock).
    pub fn set_clock(&mut self, clock: impl Fn() -> Instant + Send + Sync + 'static) {
        self.clock = Arc::new(clock);
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_open()
    }

    /// The monitors as edited on the Displays page.
    pub fn monitors(&self) -> Option<&[Monitor]> {
        self.edit.mons.as_deref()
    }

    pub fn monitors_mut(&mut self) -> Option<&mut Vec<Monitor>> {
        self.edit.dirty = true;
        self.edit.mons.as_mut()
    }

    /// New display settings are waiting for "Keep them".
    pub fn keep_pending(&self) -> bool {
        self.keep.is_some()
    }

    pub fn options(&self) -> Option<&[Tweak]> {
        self.options.as_deref()
    }

    /// Shows a page in the window (`displays`, `mouse`, `about`...).
    pub fn open_page(&mut self, page: &str) {
        self.open_panel();
        self.panel_view.page = page.to_owned();
    }

    fn now(&self) -> Instant {
        (self.clock)()
    }

    fn notify(&self, title: &str, text: impl Into<String>) {
        self.services.send(Request::Notify { title: title.into(), text: text.into(), ms: 4000 });
    }

    fn set_setting(&self, key: &str, value: Value) {
        self.services.send(Request::SetSetting { key: format!("syscontrol.{key}"), value });
    }

    /// Runs `job` on a thread of its own; what it gives back comes in through the inbox.
    fn work(&self, name: &str, job: impl FnOnce() -> Option<Cmd> + Send + 'static) {
        let inbox = self.inbox.clone();
        let started = std::thread::Builder::new().name(format!("syscontrol-{name}")).spawn(move || {
            if let Some(cmd) = job() {
                inbox.push(cmd);
            }
        });
        if let Err(e) = started {
            tracing::warn!("could not start a thread for {name}: {e}");
        }
    }

    fn open_panel(&mut self) {
        if !self.panel.is_open() {
            let screens = crate::window::screens();
            if let Some(i) = crate::window::cursor_screen(&screens).or((!screens.is_empty()).then_some(0)) {
                let at = centred_on(vec2(self.panel.geometry.w, self.panel.geometry.h), screens[i].rect);
                self.panel.geometry.x = at.x;
                self.panel.geometry.y = at.y;
            }
        }
        self.panel.open();
    }

    fn read_settings(&mut self, settings: &lum_core::settings::Settings) {
        self.saved = Saved {
            keep: settings.get_bool("syscontrol.keep", true),
            options: settings.get("syscontrol.saved").and_then(Value::as_object).cloned().unwrap_or_default(),
            monitors: settings
                .get("syscontrol.monitors")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            animations: settings.get("syscontrol.animations").cloned().unwrap_or_else(|| json!({})),
            night_on: settings.get_bool("syscontrol.night_on", false),
            night_kelvin: settings.get_i64("syscontrol.night_kelvin").unwrap_or(4000).clamp(1500, 6500)
                as u32,
            workspaces: settings.get("syscontrol.workspaces").cloned().unwrap_or_else(|| json!({})),
            mouse_card: settings.get_bool("syscontrol.mouse_card", true),
            mouse_keep: settings.get_bool("syscontrol.mouse_keep", true),
            mice: settings.get("syscontrol.mouse").and_then(Value::as_object).cloned().unwrap_or_default(),
            refresh_on_open: settings.get_bool("syscontrol.refresh_on_open", true),
            mark_changed: settings.get_bool("syscontrol.mark_changed", true),
            brightness_link: settings.get_bool("syscontrol.brightness_link", false),
            brightness_step: settings.get_i64("syscontrol.brightness_step").unwrap_or(10).clamp(1, 50) as i32,
            schedule: pages::Schedule {
                on: settings.get_bool("syscontrol.night_schedule", false),
                from: settings.get_str("syscontrol.night_from").unwrap_or("21:00").to_owned(),
                to: settings.get_str("syscontrol.night_to").unwrap_or("07:00").to_owned(),
            },
        };
        self.schedule_due = None;
        self.panel.opacity = settings.get_f64("syscontrol.bg_opacity").unwrap_or(0.96) as f32;
    }

    fn take_commands(&mut self) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Toggle => {
                    if self.panel.is_open() {
                        self.panel.close();
                    } else {
                        self.open_panel();
                    }
                }
                Cmd::OpenDisplays => self.open_page("displays"),
                Cmd::OpenMouse => self.open_page("mouse"),
                Cmd::Mice(found) => {
                    self.mouse.busy = false;
                    self.mouse.found = Some(found);
                }
                Cmd::MouseDone { model, want, result, now } => self.mouse_done(model, want, result, now),
                Cmd::Identify => {
                    let desk = self.desk.clone();
                    self.work("identify", move || Some(Cmd::IdentifyThese(sys::displays::monitors(&desk))));
                }
                Cmd::IdentifyThese(mons) => self.identify(&mons),
                Cmd::ToggleNight => self.toggle_night(),
                Cmd::Brighter(way) => self.step_brightness(way),
                Cmd::Power(id) => {
                    let name = self.profiles.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone());
                    self.work("power", move || {
                        let text = match lum_perf::power::set_active(&id) {
                            Ok(()) => format!("Power mode: {}", name.unwrap_or(id)),
                            Err(e) => e,
                        };
                        Some(Cmd::Notify("Power", text))
                    });
                }
                Cmd::Options(list) => self.options = Some(list),
                Cmd::OptionFailed { key, label, error, now } => {
                    self.notify("System Settings", format!("{label}: {error}"));
                    if let Some(t) = self.options.iter_mut().flatten().find(|t| t.key == key) {
                        t.value = now;
                    }
                }
                Cmd::OptionKept { key, value } => self.remember(&key, &value),
                Cmd::Monitors(mons) => self.edit.set(mons),
                Cmd::Applied { before, want } => {
                    let keep = Keep::new(self.now(), before, want);
                    let dialog = AskDialog::confirm(
                        dialog_id("displays-keep"),
                        "Displays",
                        &keep.message(self.now()),
                        "Keep them",
                        "Go back",
                        false,
                    );
                    let window = dialog_window(dialog);
                    self.dialog = Some((window, Ask::Keep));
                    self.keep = Some(keep);
                }
                Cmd::Screens(list) => {
                    self.screens = Some(list);
                    self.screens_at = Some(Instant::now());
                    let steps = std::mem::take(&mut self.steps);
                    if steps != 0 {
                        self.step_brightness(steps);
                    }
                }
                Cmd::Sound(devices) => self.devices = Some(devices),
                Cmd::Volume(v) => self.volume = v,
                Cmd::About(info) => self.about = Some(info),
                Cmd::Profiles(list) => self.profiles = list,
                Cmd::Workspaces { available, order } => self.ws_state = Some((available, order)),
                Cmd::BarBefore(value) => {
                    if self.saved.workspaces.is_object() {
                        self.saved.workspaces[lum_hypr::workspaces::BAR_BEFORE] = value;
                        self.set_setting("workspaces", self.saved.workspaces.clone());
                    }
                }
                #[cfg(unix)]
                Cmd::Motion(now) => self.motion.now = Some(now),
                Cmd::Night { kelvin, result, tell } => self.night_done(kelvin, result, tell),
                Cmd::Notify(title, text) => self.notify(title, text),
            }
        }
    }

    // ── reading ────────────────────────────────────────────────────────────

    fn load_options(&mut self, delay: Duration) {
        self.options_asked = true;
        let desk = self.desk.clone();
        self.work("options", move || {
            std::thread::sleep(delay);
            Some(Cmd::Options(sys::read_all(&desk)))
        });
    }

    fn load_monitors(&mut self, delay: Duration) {
        self.monitors_asked = true;
        let desk = self.desk.clone();
        self.work("monitors", move || {
            std::thread::sleep(delay);
            Some(Cmd::Monitors(sys::displays::monitors(&desk)))
        });
    }

    /// The page has to read again when it is shown next: others change these things too (the media keys, a headset
    /// that is plugged in, a config reload). What it shows stays until the new values are here.
    fn read_again(&mut self, page: &str) {
        match page {
            "displays" => {
                // not under your hands: edits that are not applied yet stay
                if !self.edit.dirty && self.keep.is_none() {
                    self.monitors_asked = false;
                }
            }
            "screen" => {
                self.screens_asked = false;
                // it may have been installed since
                self.night_tool = sys::night::tool();
            }
            "sound" => self.sound_asked = false,
            "about" => self.about_asked = false,
            "workspaces" => self.ws_asked = false,
            #[cfg(unix)]
            "motion" => self.motion.asked = false,
            _ => self.options_asked = false,
        }
    }

    /// Reads a page again when it was just opened (`syscontrol.refresh_on_open`).
    fn page_opened(&mut self, page: &str, embedded: bool, pass: u64) {
        let shown = &mut self.shown[usize::from(embedded)];
        let before = std::mem::replace(shown, (page.to_owned(), pass));
        let first = before.0.is_empty();
        if self.saved.refresh_on_open && !first && (before.0 != page || before.1 + 2 < pass) {
            self.read_again(page);
        }
    }

    /// Reads what the page needs the first time it is shown.
    fn load_page(&mut self, page: &str) {
        match page {
            "displays" if !self.monitors_asked => {
                // a screen that was just plugged in takes a moment to be there
                let again = self.edit.mons.is_some();
                self.load_monitors(Duration::from_millis(if again { 300 } else { 0 }));
            }
            "screen" if !self.screens_asked => {
                self.screens_asked = true;
                self.work("brightness", || Some(Cmd::Screens(sys::brightness::list())));
            }
            "sound" if !self.sound_asked => {
                self.sound_asked = true;
                let inbox = self.inbox.clone();
                self.work("sound", move || {
                    inbox.push(Cmd::Volume(lum_platform::control::volume()));
                    Some(Cmd::Sound(Box::new(sound_devices())))
                });
            }
            "mouse" if !self.mouse.asked && self.saved.mouse_card && self.desk.system => self.look_for_mice(),
            #[cfg(unix)]
            "motion" if !self.motion.asked => {
                self.motion.asked = true;
                self.load_motion(Duration::ZERO);
            }
            "about" if !self.about_asked => {
                self.about_asked = true;
                let desk = self.desk.clone();
                self.work("about", move || Some(Cmd::About(sys::about::about(&desk))));
            }
            "workspaces" if !self.ws_asked => {
                self.ws_asked = true;
                self.load_workspaces();
            }
            _ => {}
        }
    }

    /// What Hyprland has for each animation.
    #[cfg(unix)]
    fn load_motion(&self, delay: Duration) {
        let hypr = self.desk.hypr.clone();
        self.work("animations", move || {
            std::thread::sleep(delay);
            let reply = hypr.and_then(|h| h.query("animations")).unwrap_or(Value::Null);
            Some(Cmd::Motion(lum_hypr::animations::now(&reply)))
        });
    }

    /// Gives Hyprland the animations that were set here.
    #[cfg(unix)]
    fn send_motion(&self, delay: Duration) {
        let set = lum_hypr::animations::read_set(&self.saved.animations);
        let Some(hypr) = self.desk.hypr.clone().filter(|_| !set.is_empty()) else { return };
        self.work("animations-set", move || {
            std::thread::sleep(delay);
            let e = hypr.lua(&lum_hypr::animations::lua(&set)).err()?;
            Some(Cmd::Notify("Animations", format!("Hyprland did not take them: {e}")))
        });
    }

    #[cfg(unix)]
    fn handle_motion(&mut self, act: motion::Act, mut set: lum_hypr::animations::Set) {
        match act {
            motion::Act::Preset(_, all) => set = all,
            motion::Act::One(leaf, m) => {
                set.insert(leaf, m);
            }
            motion::Act::Own => {
                self.saved.animations = json!({});
                self.motion_due = None;
                self.set_setting("animations", json!({}));
                if let Some(hypr) = self.desk.hypr.clone() {
                    // the config says how they were; the other options go back on after the reload
                    self.work("reload", move || {
                        let _ = hypr.request("reload");
                        None
                    });
                }
                self.load_motion(Duration::from_millis(1200));
                return;
            }
        }
        self.saved.animations = lum_hypr::animations::write_set(&set);
        self.motion_due = Some(self.now() + Duration::from_millis(250));
    }

    /// The last change has settled: Hyprland and the settings get it.
    #[cfg(unix)]
    fn settle_motion(&mut self, ctx: &egui::Context) {
        let Some(due) = self.motion_due else { return };
        let left = due.saturating_duration_since(self.now());
        if left.is_zero() {
            self.motion_due = None;
            self.send_motion(Duration::ZERO);
            if self.saved.keep {
                self.set_setting("animations", self.saved.animations.clone());
            }
        } else {
            ctx.request_repaint_after(left);
        }
    }

    #[cfg(unix)]
    fn load_workspaces(&self) {
        let (hypr, first) =
            (self.desk.hypr.clone(), self.saved.workspaces["first"].as_str().unwrap_or("").to_owned());
        self.work("workspaces", move || {
            let Some(hypr) = hypr else {
                return Some(Cmd::Workspaces { available: false, order: Vec::new() });
            };
            let available = lum_hypr::workspaces::available(&hypr);
            let order = lum_hypr::workspaces::monitor_order(
                &hypr.query("monitors").unwrap_or(Value::Null),
                &hypr.query("workspacerules").unwrap_or(Value::Null),
                &first,
            );
            Some(Cmd::Workspaces { available, order })
        });
    }

    #[cfg(not(unix))]
    fn load_workspaces(&self) {
        self.inbox.push(Cmd::Workspaces { available: false, order: Vec::new() });
    }

    // ── keeping changes (Hyprland forgets them on a reload) ───────────────

    fn remember(&mut self, key: &str, value: &Val) {
        self.saved.options.insert(key.to_owned(), value.to_json());
        self.set_setting("saved", Value::Object(self.saved.options.clone()));
    }

    fn forget_options(&mut self) {
        self.saved.options.clear();
        self.set_setting("saved", json!({}));
    }

    /// `None` forgets them. Windows keeps them itself.
    fn remember_monitors(&mut self, mons: Option<&[Monitor]>) {
        if cfg!(windows) {
            return;
        }
        self.saved.monitors = mons.map(|m| m.iter().map(Monitor::saved).collect()).unwrap_or_default();
        self.set_setting("monitors", Value::Array(self.saved.monitors.clone()));
    }

    /// Puts back what was changed here, after `delay` (Hyprland only forgets; Windows and gsettings keep their own).
    fn restore(&self, delay: Duration) {
        #[cfg(unix)]
        if self.saved.keep {
            self.send_motion(delay);
        }
        if !self.saved.keep || (self.saved.options.is_empty() && self.saved.monitors.is_empty()) {
            return;
        }
        let (desk, options, mons) =
            (self.desk.clone(), self.saved.options.clone(), self.saved.monitors.clone());
        self.work("restore", move || {
            std::thread::sleep(delay);
            for (key, value) in &options {
                // only what Hyprland forgets; the rest keeps itself
                if !(key.starts_with("hypr:") || key.starts_with("cursor:")) {
                    continue;
                }
                if let Some(v) = Val::from_json(value)
                    && let Err(e) = sys::set(&desk, key, &v)
                {
                    tracing::warn!("restoring {key}: {e}");
                }
            }
            if !mons.is_empty() && desk.is_hyprland() {
                let plugged = sys::displays::monitors(&desk);
                let find = |name: &str| plugged.iter().find(|p| p.name == name);
                // only the same set of screens
                if mons.iter().all(|m| m["name"].as_str().is_some_and(|n| find(n).is_some())) {
                    let want: Vec<Monitor> =
                        mons.iter().filter_map(|m| Some(find(m["name"].as_str()?)?.with_saved(m))).collect();
                    if let Err(e) = sys::displays::apply(&desk, &want) {
                        tracing::warn!("restoring the displays: {e}");
                    }
                }
            }
            None
        });
    }

    /// Workspace sets back into Hyprland after a start or a config reload.
    #[cfg(unix)]
    fn apply_workspaces(&self, delay: Duration) {
        let cfg = self.saved.workspaces.clone();
        let Some(hypr) = self.desk.hypr.clone() else { return };
        if !cfg["on"].as_bool().unwrap_or(false) {
            return;
        }
        self.work("workspaces", move || {
            std::thread::sleep(delay);
            match lum_hypr::workspaces::apply(&hypr, &cfg) {
                Ok(before) => before.map(Cmd::BarBefore),
                Err(e) => Some(Cmd::Notify("Workspaces", e)),
            }
        });
    }

    #[cfg(not(unix))]
    fn apply_workspaces(&self, _delay: Duration) {}

    fn put_workspaces(&mut self, puts: Vec<workspaces::Put>, now: Instant) {
        if puts.is_empty() {
            return;
        }
        let was = self.saved.workspaces.clone();
        let was_on = was["on"].as_bool().unwrap_or(false);
        if !self.saved.workspaces.is_object() {
            self.saved.workspaces = json!({});
        }
        for (key, value) in puts {
            self.saved.workspaces[key] = value;
            if key == "first" {
                self.ws_asked = false;
            }
        }
        let cfg = lum_hypr::workspaces::config(&self.saved.workspaces);
        if was_on && !(cfg.on && cfg.bar) {
            if was.get(lum_hypr::workspaces::BAR_BEFORE).is_some()
                && let Some(d) = self.saved.workspaces.as_object_mut()
            {
                d.shift_remove(lum_hypr::workspaces::BAR_BEFORE);
            }
            #[cfg(unix)]
            if self.desk.hypr.is_some() {
                let was = was.clone();
                self.work("workspaces-bar", move || {
                    let e = lum_hypr::workspaces::restore_caelestia_shown(&was).err()?;
                    Some(Cmd::Notify("Workspaces", e))
                });
            }
        }
        self.set_setting("workspaces", self.saved.workspaces.clone());
        let on = self.saved.workspaces["on"].as_bool().unwrap_or(false);
        if was_on && !on {
            self.ws_due = None;
            #[cfg(unix)]
            if let Some(hypr) = self.desk.hypr.clone() {
                self.work("workspaces-off", move || {
                    lum_hypr::workspaces::turn_off(&hypr);
                    None
                });
            }
            return;
        }
        #[cfg(unix)]
        if lum_hypr::workspaces::frees_keys(&was, &self.saved.workspaces)
            && let Some(hypr) = self.desk.hypr.clone()
        {
            // your own binds for those keys come back with the config; the app then puts the sets on again
            self.work("workspaces-reload", move || {
                let _ = hypr.request("reload");
                None
            });
        }
        self.ws_due = Some(now + Duration::from_millis(450));
    }

    // ── displays ───────────────────────────────────────────────────────────

    /// Applies the edited monitors. If Windows or Hyprland refuses, the old ones go straight back.
    pub fn apply_displays(&mut self) {
        let Some(want) = self.edit.mons.clone() else { return };
        let desk = self.desk.clone();
        self.work("apply", move || {
            let before = sys::displays::monitors(&desk);
            match sys::displays::apply(&desk, &want) {
                Ok(()) => Some(Cmd::Applied { before, want }),
                Err(e) => {
                    let _ = sys::displays::apply(&desk, &before);
                    std::thread::sleep(Duration::from_millis(400));
                    Some(Cmd::Notify("Displays", format!("The displays could not be changed: {e}")))
                }
            }
        });
    }

    /// "Keep them" (`true`) or "Go back".
    pub fn answer_keep(&mut self, keep: bool) {
        self.dialog = None;
        let Some(k) = self.keep.take() else { return };
        if keep {
            self.remember_monitors(Some(&k.want));
            self.notify("Displays", "Display settings kept.");
            self.load_monitors(Duration::from_millis(400));
        } else {
            self.revert(k);
        }
    }

    fn revert(&mut self, k: Keep) {
        self.dialog = None;
        let desk = self.desk.clone();
        self.monitors_asked = true;
        self.work("revert", move || {
            if let Err(e) = sys::displays::apply(&desk, &k.before) {
                tracing::warn!("putting the displays back: {e}");
            }
            std::thread::sleep(Duration::from_millis(400));
            Some(Cmd::Monitors(sys::displays::monitors(&desk)))
        });
    }

    /// Counts the 15 s down and goes back when they run out, whatever is on screen.
    fn tick_keep(&mut self, ctx: &egui::Context) {
        let now = self.now();
        let Some(keep) = &self.keep else { return };
        if keep.expired(now) {
            if let Some(k) = self.keep.take() {
                self.revert(k);
            }
            return;
        }
        let message = keep.message(now);
        let to_next = keep.until.saturating_duration_since(now).subsec_millis();
        if let Some((window, Ask::Keep)) = &mut self.dialog {
            window.dialog.set_message(&message);
        }
        ctx.request_repaint_after(Duration::from_millis(u64::from(to_next.max(50))));
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some((window, _)) = self.dialog.as_mut() else { return };
        match window.show(ctx) {
            Outcome::Open => {}
            Outcome::Accepted(_) => self.answer_keep(true),
            _ => self.answer_keep(false),
        }
    }

    fn handle_displays(&mut self, act: displays::Act) {
        match act {
            displays::Act::Identify => {
                let mons = self.edit.mons.clone().unwrap_or_default();
                self.identify(&mons);
            }
            displays::Act::Copy => {
                let text = sys::displays::config_text(
                    self.edit.mons.as_deref().unwrap_or_default(),
                    self.desk.backend,
                );
                match lum_platform::clipboard::set_text(&text) {
                    Ok(()) => self.notify("Displays", "Copied. Paste it into your config to keep it."),
                    Err(e) => self.notify("Displays", e),
                }
            }
            displays::Act::Undo => self.load_monitors(Duration::ZERO),
            displays::Act::Apply => self.apply_displays(),
            displays::Act::Forget => {
                self.remember_monitors(None);
                self.notify(
                    "Displays",
                    "Your display changes won't be put back any more. Hyprland's config decides after its next reload.",
                );
            }
            displays::Act::Notify(text) => self.notify("Displays", text),
        }
    }

    /// A big number on each screen for three seconds.
    fn identify(&mut self, mons: &[Monitor]) {
        let screens = crate::window::screens();
        let mut shown = Vec::new();
        for (i, m) in mons.iter().enumerate().filter(|(_, m)| m.enabled) {
            let screen = screens
                .iter()
                .find(|s| s.name == m.name)
                .or_else(|| screens.iter().find(|s| s.rect.min == pos2(m.x as f32, m.y as f32)));
            if let Some(s) = screen {
                shown.push((i + 1, m.short(), s.clone()));
            }
        }
        self.identify = (!shown.is_empty()).then(|| (Instant::now() + Duration::from_secs(3), shown));
    }

    fn show_identify(&mut self, ctx: &egui::Context, tokens: &Tokens) {
        let Some((until, list)) = &self.identify else { return };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.identify = None;
            return;
        }
        ctx.request_repaint_after(left);
        for (number, name, screen) in list {
            let size = vec2(260.0, 220.0);
            let at = screen.rect.center() - size / 2.0;
            let draw = |ui: &mut Ui| paint_identify(ui, *number, name, tokens);
            if ctx.embed_viewports() {
                egui::Area::new(egui::Id::unique(("lum-identify", *number)))
                    .order(egui::Order::Foreground)
                    .fixed_pos(at)
                    .show(ctx, |ui| {
                        ui.set_min_size(size);
                        draw(ui);
                    });
                continue;
            }
            let builder = egui::ViewportBuilder::default()
                .with_title("Luminescent identify")
                .with_app_id(lum_platform::desktop::APP_ID)
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_active(false)
                .with_position(at)
                .with_inner_size(size);
            let viewport = egui::ViewportId::from_hash_of(("lum-identify", *number));
            crate::window::layer(ctx, viewport, identify_spec(screen, Rect::from_min_size(at, size)));
            ctx.show_viewport_immediate(viewport, builder, |ui, _| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, draw);
            });
        }
    }

    // ── options ────────────────────────────────────────────────────────────

    fn set_option(&self, key: String, label: String, value: Val, keep: bool) {
        let desk = self.desk.clone();
        self.work("option", move || match sys::set(&desk, &key, &value) {
            Ok(()) => keep.then_some(Cmd::OptionKept { key, value }),
            // show what it really is again
            Err(error) => {
                let now = sys::read(&desk, &key);
                Some(Cmd::OptionFailed { key, label, error, now })
            }
        });
    }

    fn settle(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        for (key, value) in self.pending.settled(now) {
            let Some(t) = self.options.iter_mut().flatten().find(|t| t.key == key) else { continue };
            let value = slider_value(&t.kind, value);
            t.value = Some(value.clone());
            let (label, keep) = (t.label.clone(), t.keep);
            self.set_option(key, label, value, keep);
        }
        for (id, value) in self.brightness.settled(now) {
            if let Some(s) = self.screens.iter_mut().flatten().find(|s| s.id == id) {
                s.value = Some(value as u8);
            }
            let inbox = self.inbox.clone();
            self.work("brightness-set", move || {
                let e = sys::brightness::set(&id, value as u8).err()?;
                // the slider goes back to what it really is
                inbox.push(Cmd::Screens(sys::brightness::list()));
                Some(Cmd::Notify("Brightness", e))
            });
        }
        for (_, value) in self.night_moving.settled(now) {
            if self.saved.night_on {
                self.set_night(value as u32, false);
            }
        }
        for (_, value) in self.volume_moving.settled(now) {
            if let Some(v) = &mut self.volume {
                v.0 = value;
            }
            let inbox = self.inbox.clone();
            self.work("volume", move || {
                let e = lum_platform::control::set_volume("set", value).err()?;
                inbox.push(Cmd::Volume(lum_platform::control::volume()));
                Some(Cmd::Notify("Sound", e))
            });
        }
        if let Some(due) = self.ws_due {
            if now >= due {
                self.ws_due = None;
                self.apply_workspaces(Duration::ZERO);
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
        let next = [&self.pending, &self.brightness, &self.night_moving, &self.volume_moving]
            .iter()
            .filter_map(|p| p.next_settle(now))
            .min();
        if let Some(wait) = next {
            ctx.request_repaint_after(wait);
        }
    }

    // ── night light, sound ─────────────────────────────────────────────────

    /// `tell`: say On or Off once it is (from the palette or a hotkey, where nothing else shows it).
    fn set_night(&mut self, kelvin: u32, tell: bool) {
        let night = self.night.clone();
        self.work("night", move || {
            let result = night.lock().map_err(|e| e.to_string()).and_then(|mut n| n.set(kelvin));
            Some(Cmd::Night { kelvin, result, tell })
        });
    }

    /// Kept only once it worked: it said On, and stayed ticked, with none of the tools it needs installed.
    fn night_done(&mut self, kelvin: u32, result: Result<(), String>, tell: bool) {
        let on = kelvin < 6500 && result.is_ok();
        if on {
            self.saved.night_kelvin = kelvin;
            self.set_setting("night_kelvin", json!(kelvin));
        }
        if on != self.saved.night_on {
            self.saved.night_on = on;
            self.set_setting("night_on", json!(on));
        }
        match result {
            Err(e) => self.notify("Night light", e),
            Ok(()) if tell => self.notify("Night light", if on { "On" } else { "Off" }),
            Ok(()) => {}
        }
    }

    fn toggle_night(&mut self) {
        let on = self.saved.night_on;
        let k = if self.saved.night_kelvin >= 6500 { 4000 } else { self.saved.night_kelvin };
        self.set_night(if on { 6500 } else { k }, true);
    }

    /// The brightness keys. Asking the monitors takes a second, so what they said within the last minute counts.
    fn step_brightness(&mut self, way: i32) {
        let fresh = self.screens_at.is_some_and(|at| at.elapsed() < Duration::from_secs(60));
        let Some(screens) = self.screens.as_ref().filter(|_| fresh || !self.brightness.values().is_empty())
        else {
            let first = self.steps == 0;
            self.steps += way;
            if first {
                self.work("brightness", || Some(Cmd::Screens(sys::brightness::list())));
            }
            return;
        };
        let by = f64::from(way * self.saved.brightness_step);
        let now = Instant::now();
        let mut highest: Option<f64> = None;
        for s in screens {
            let Some(value) = self.brightness.waiting(&s.id).or(s.value.map(f64::from)) else { continue };
            let value = (value + by).clamp(0.0, 100.0);
            self.brightness.moved(&s.id, value, now);
            highest = Some(highest.map_or(value, |h| h.max(value)));
        }
        match highest {
            Some(value) => self.services.send(Request::Level {
                key: "brightness",
                title: "Brightness".into(),
                text: format!("{value:.0} %"),
                level: (value / 100.0) as f32,
            }),
            None => self.notify("Brightness", "No screen here lets its brightness be changed."),
        }
    }

    /// Night light by the clock. It only acts when a turn of the schedule comes, so one switched by hand stays until
    /// then; and it wakes for that turn, not to look.
    fn keep_schedule(&mut self, ctx: &egui::Context) {
        let s = &self.saved.schedule;
        if !s.on {
            self.scheduled = None;
            self.schedule_due = None;
            return;
        }
        let now = Instant::now();
        if let Some(due) = self.schedule_due.filter(|due| *due > now) {
            ctx.request_repaint_after(due - now);
            return;
        }
        let time = jiff::ZonedDateTime::now();
        let minutes = i32::from(time.hour()) * 60 + i32::from(time.minute());
        let Some((on, until)) = night_at(&s.from, &s.to, minutes) else { return };
        let wait = Duration::from_secs((until * 60 - i32::from(time.second())).max(1) as u64);
        self.schedule_due = Some(now + wait);
        ctx.request_repaint_after(wait);
        if self.scheduled.replace(on) != Some(on) && on != self.saved.night_on {
            self.toggle_night();
        }
    }

    fn handle_page(&mut self, act: pages::Act) {
        let now = Instant::now();
        match act {
            pages::Act::Reset(key) => {
                self.saved.options.remove(&key);
                self.set_setting("saved", Value::Object(self.saved.options.clone()));
                #[cfg(unix)]
                if let Some(hypr) = self.desk.hypr.clone() {
                    // the config says what it was; the others go back on after the reload
                    self.work("reload", move || {
                        let _ = hypr.request("reload");
                        None
                    });
                }
                self.load_options(Duration::from_millis(1200));
            }
            pages::Act::Preset(i) => {
                let Some((name, _, values)) = sys::desktop::PRESETS.get(i) else { return };
                for (path, value) in *values {
                    let key = format!("hypr:{path}");
                    let found = self.options.iter_mut().flatten().find(|t| t.key == key);
                    let value = serde_json::from_str(value).ok().and_then(|v| Val::from_json(&v));
                    if let (Some(t), Some(value)) = (found, value) {
                        t.value = Some(value.clone());
                        let (label, keep) = (t.label.clone(), t.keep);
                        self.set_option(key, label, value, keep);
                    }
                }
                self.notify("System Settings", format!("{name}. Reset on a row takes one of them back."));
            }
            pages::Act::AllBrightness(v) => {
                let ids: Vec<String> = self
                    .screens
                    .iter()
                    .flatten()
                    .filter(|s| s.value.is_some())
                    .map(|s| s.id.clone())
                    .collect();
                for id in ids {
                    self.brightness.moved(&id, f64::from(v), now);
                }
            }
            pages::Act::Link(on) => {
                self.saved.brightness_link = on;
                self.set_setting("brightness_link", json!(on));
            }
            pages::Act::Schedule(key, value) => {
                match (key, value.as_str()) {
                    ("night_from", Some(time)) => self.saved.schedule.from = time.to_owned(),
                    ("night_to", Some(time)) => self.saved.schedule.to = time.to_owned(),
                    _ => self.saved.schedule.on = value == true,
                }
                (self.scheduled, self.schedule_due) = (None, None);
                self.set_setting(key, value);
            }
            pages::Act::Set { key, label, value, keep } => self.set_option(key, label, value, keep),
            pages::Act::BackToHyprland => {
                self.forget_options();
                self.saved.animations = json!({});
                self.set_setting("animations", json!({}));
                #[cfg(unix)]
                if let Some(hypr) = self.desk.hypr.clone() {
                    self.work("reload", move || {
                        let _ = hypr.request("reload");
                        None
                    });
                }
                self.notify("System Settings", "Hyprland reloaded its config.");
                self.load_options(Duration::from_millis(800));
            }
            pages::Act::Brightness(id, v) => self.brightness.moved(&id, f64::from(v), now),
            pages::Act::Night(k) => self.set_night(k.unwrap_or(6500), false),
            pages::Act::NightPreset(k) => {
                self.night_slider = k;
                self.set_night(k, false);
            }
            pages::Act::NightSlider(k) => {
                self.night_slider = k;
                self.night_moving.moved("night", f64::from(k), now);
            }
            pages::Act::Device { output, id } => {
                if let Some(d) = &mut self.devices {
                    if output { d.0.1 = id.clone() } else { d.1.1 = id.clone() }
                }
                let flow = if output { Flow::Output } else { Flow::Input };
                let inbox = self.inbox.clone();
                self.work("sound-device", move || {
                    let e = lum_platform::sound::set_default(flow, &id).err()?;
                    inbox.push(Cmd::Sound(Box::new(sound_devices())));
                    Some(Cmd::Notify("Sound", e))
                });
            }
            pages::Act::Volume(v) => self.volume_moving.moved("volume", f64::from(v), now),
            pages::Act::Mute(on) => {
                if let Some(v) = &mut self.volume {
                    v.1 = on;
                }
                let inbox = self.inbox.clone();
                self.work("mute", move || {
                    let e =
                        lum_platform::control::set_volume(if on { "mute" } else { "unmute" }, 0.0).err()?;
                    inbox.push(Cmd::Volume(lum_platform::control::volume()));
                    Some(Cmd::Notify("Sound", e))
                });
            }
            pages::Act::WindowsSound => {
                if let Err(e) = lum_platform::runner::open_path("ms-settings:sound") {
                    self.notify("Sound", e);
                }
            }
            pages::Act::CopyAbout => {
                let text = sys::about::as_text(self.about.as_deref().unwrap_or_default());
                match lum_platform::clipboard::set_text(&text) {
                    Ok(()) => self.notify("System Settings", "Copied."),
                    Err(e) => self.notify("System Settings", e),
                }
            }
        }
    }

    // ── the mouse's own memory ─────────────────────────────────────────────

    fn look_for_mice(&mut self) {
        self.mouse.asked = true;
        self.work("mice", || Some(Cmd::Mice(sys::mouse::look())));
    }

    fn handle_mouse(&mut self, act: mouse::Act) {
        let backup = self.services.data_file("mouse-backup.json");
        match act {
            mouse::Act::Look => {
                self.mouse.found = None;
                self.look_for_mice();
            }
            mouse::Act::Copy(command) => match lum_platform::clipboard::set_text(command) {
                Ok(()) => self.notify("System Settings", "Copied. Paste it into a terminal."),
                Err(e) => self.notify("System Settings", e),
            },
            mouse::Act::Apply(model, want) => {
                self.mouse.busy = true;
                self.work("mouse-apply", move || {
                    let result = sys::mouse::apply(&model, &want, &backup);
                    Some(Cmd::MouseDone { model, want: Some(want), result, now: sys::mouse::look() })
                });
            }
            mouse::Act::Restore(model) => {
                self.mouse.busy = true;
                self.work("mouse-restore", move || {
                    let result = sys::mouse::restore(&model, &backup);
                    Some(Cmd::MouseDone { model, want: None, result, now: sys::mouse::look() })
                });
            }
        }
    }

    fn mouse_done(
        &mut self,
        model: String,
        want: Option<sys::mouse::Want>,
        result: Result<bool, String>,
        now: sys::mouse::Found,
    ) {
        self.mouse.busy = false;
        self.mouse.found = Some(now);
        let said = match (&result, &want) {
            (Err(e), _) => (e.clone(), false),
            (Ok(true), Some(_)) => ("The mouse has it now.".to_owned(), true),
            (Ok(false), Some(_)) => ("The mouse was like that already.".to_owned(), true),
            (Ok(_), None) => ("The mouse is as it was before.".to_owned(), true),
        };
        self.mouse.said.insert(model.clone(), said);
        if result.is_err() {
            return;
        }
        match want {
            Some(want) => {
                self.saved.mice.insert(model, want.to_json());
            }
            None => {
                self.saved.mice.remove(&model);
                self.mouse.edits.remove(&model);
            }
        }
        self.set_setting("mouse", Value::Object(self.saved.mice.clone()));
    }

    /// Another program, or another computer the mouse was plugged into, may have changed it: what was applied goes
    /// back, and is only written when it is different.
    fn keep_mice(&self) {
        if !(self.saved.mouse_card && self.saved.mouse_keep && self.desk.system) || self.saved.mice.is_empty()
        {
            return;
        }
        let (mice, backup) = (self.saved.mice.clone(), self.services.data_file("mouse-backup.json"));
        self.work("mouse-keep", move || {
            std::thread::sleep(Duration::from_secs(4));
            for (model, want) in mice {
                let Some(want) = sys::mouse::Want::from_json(&want) else { continue };
                match sys::mouse::apply(&model, &want, &backup) {
                    Ok(true) => tracing::info!("put the settings of the mouse {model} back"),
                    Ok(false) => {}
                    Err(e) => tracing::info!("the mouse {model} was left alone: {e}"),
                }
            }
            None
        });
    }

    // ── drawing ────────────────────────────────────────────────────────────

    /// The pages down the side, in order, with the options' groups once they are read.
    fn side_pages(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> =
            FIXED.iter().map(|(k, l)| ((*k).to_owned(), (*l).to_owned())).collect();
        if self.desk.is_hyprland() {
            out.push((WORKSPACES.0.into(), WORKSPACES.1.into()));
            #[cfg(unix)]
            out.push((MOTION.0.into(), MOTION.1.into()));
        }
        for (gid, title, icon) in GROUPS {
            if self.options.iter().flatten().any(|t| t.group == *gid) {
                out.push(((*gid).to_owned(), format!("{icon}  {title}")));
            }
        }
        out
    }

    fn body(&mut self, ui: &mut Ui, rect: Rect, embedded: bool, tokens: &Tokens) {
        let side = Rect::from_min_size(rect.min, vec2(tokens.side.width_on(rect.width()), rect.height()));
        let content = Rect::from_min_max(pos2(side.right(), rect.top()), rect.max);
        // the page sits in the overlay's rounded panel: the sidebar keeps its corners round
        let corners = crate::paint::Corners::inside(side, rect, (tokens.r() - 1.0).max(0.0));
        crate::paint::fill(ui.painter(), side, corners, tokens, crate::theme::Role::BgFrame, 1.0);
        let mut bar = ui.new_child(
            UiBuilder::new().max_rect(side.shrink2(vec2(10.0, 12.0))).layout(Layout::top_down(Align::Min)),
        );
        let current = if embedded { self.page_view.page.clone() } else { self.panel_view.page.clone() };
        let width = side.width() - 20.0;
        let mut chosen = None;
        let only_icons = width < 60.0;
        if !only_icons {
            let find = crate::widgets::TextInput::new(&mut self.search).search().hint("Search…").width(width);
            let find = bar.add(find.name("Search system settings"));
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
                find.request_focus();
            }
            bar.add_space(6.0);
        }
        let searching = !self.search.trim().is_empty();
        let id = egui::Id::unique(("lum-sys-side", embedded));
        let mut list = SideBar::begin(&mut bar, id);
        for (key, label) in self.side_pages() {
            let row = Row { label: &label, selected: current == key && !searching, ..Default::default() };
            if list.row(&mut bar, &row).chosen {
                chosen = Some(key);
            }
        }
        list.end(&bar);
        if self.options.is_none() && !only_icons {
            hint(&mut bar, "  Reading settings…");
        }
        let foot =
            Rect::from_min_max(pos2(side.left() + 10.0, side.bottom() - 50.0), side.max - vec2(10.0, 12.0));
        let mut low = ui.new_child(UiBuilder::new().max_rect(foot).layout(Layout::bottom_up(Align::Min)));
        let mut list = SideBar::begin(&mut low, id.with("foot"));
        let row = Row { label: ABOUT.1, selected: current == ABOUT.0 && !searching, ..Default::default() };
        if list.row(&mut low, &row).chosen {
            chosen = Some(ABOUT.0.to_owned());
        }
        list.end(&low);
        if let Some(page) = chosen {
            self.search.clear();
            if embedded {
                self.page_view.page = page;
            } else {
                self.panel_view.page = page;
            }
        }
        if !self.search.trim().is_empty() {
            self.draw_found(ui, content, embedded);
            return;
        }
        let page = if embedded { self.page_view.page.clone() } else { self.panel_view.page.clone() };
        self.page_opened(&page, embedded, crate::window::root_pass(ui.ctx()));
        self.load_page(&page);
        self.draw_page(ui, content, &page, embedded, tokens);
    }

    /// What the search finds, from every page of options.
    fn draw_found(&mut self, ui: &mut Ui, rect: Rect, embedded: bool) {
        let salt = format!("syscontrol-found-{embedded}");
        let title = format!("“{}”", self.search.trim());
        let Some(mut list) = self.options.take() else {
            scroll_page(ui, rect, &salt, &title, "", |ui| hint(ui, "Reading settings…"));
            return;
        };
        let mut acts = Vec::new();
        let changed = pages::Changed { saved: &self.saved.options, mark: self.saved.mark_changed };
        let (pending, query) = (&mut self.pending, &self.search);
        scroll_page(ui, rect, &salt, &title, "", |ui| {
            pages::found(ui, &mut list, query, pending, changed, &mut acts)
        });
        self.options = Some(list);
        for act in acts {
            self.handle_page(act);
        }
    }

    fn draw_page(&mut self, ui: &mut Ui, rect: Rect, page: &str, embedded: bool, tokens: &Tokens) {
        let salt = format!("syscontrol-{page}-{embedded}");
        let mut acts = Vec::new();
        match page {
            "displays" => {
                let sub = "Drag a screen to move it; it snaps against the others. Changes show after Apply, and go back by themselves unless you keep them.";
                let view = if embedded { &mut self.page_view } else { &mut self.panel_view };
                let (edit, desk) = (&mut self.edit, &self.desk);
                let list = scroll_page(ui, rect, &salt, "Displays", sub, |ui| {
                    displays::page(ui, edit, &mut view.map, desk, tokens)
                });
                for act in list {
                    self.handle_displays(act);
                }
                return;
            }
            "screen" => {
                let moving = self.brightness.values();
                let data = pages::ScreenData {
                    screens: self.screens.as_deref(),
                    moving: &moving,
                    tool: self.night_tool,
                    night_on: self.saved.night_on,
                    kelvin: self.night_moving.waiting("night").map_or(self.night_slider, |k| k as u32),
                    linked: self.saved.brightness_link,
                    schedule: self.saved.schedule.clone(),
                };
                scroll_page(ui, rect, &salt, "Brightness & night light", "", |ui| {
                    pages::screen(ui, &data, &mut acts)
                });
            }
            "sound" => {
                let mut volume = self.volume;
                if let (Some(v), Some(moving)) = (&mut volume, self.volume_moving.waiting("volume")) {
                    v.0 = moving;
                }
                let data = pages::SoundData { devices: self.devices.as_deref(), volume };
                scroll_page(ui, rect, &salt, "Sound", "", |ui| pages::sound(ui, &data, &mut acts));
            }
            #[cfg(unix)]
            "motion" => {
                let changed = lum_hypr::animations::read_set(&self.saved.animations);
                let sub = "How Hyprland moves windows and workspaces. Everything you change shows at once.";
                let motion = &mut self.motion;
                let acts =
                    scroll_page(ui, rect, &salt, "Animations", sub, |ui| motion.show(ui, &changed, tokens));
                for act in acts {
                    self.handle_motion(act, changed.clone());
                }
            }
            "about" => {
                let info = self.about.as_deref();
                scroll_page(ui, rect, &salt, "This computer", "", |ui| pages::about(ui, info, &mut acts));
            }
            "workspaces" => {
                let state = self.ws_state.clone();
                let saved = self.saved.workspaces.clone();
                let sub = "Group your workspaces into sets (rows). The arrow keys move along a row and between rows, and the screen always slides the way you pressed.";
                let puts = scroll_page(ui, rect, &salt, "Workspaces", sub, |ui| {
                    workspaces::page(
                        ui,
                        &saved,
                        state.as_ref().map(|s| s.0),
                        state.as_ref().map_or(&[][..], |s| &s.1),
                    )
                });
                self.put_workspaces(puts, Instant::now());
            }
            group => {
                let title = GROUPS.iter().find(|g| g.0 == group).map_or("", |g| g.1);
                let Some(mut list) = self.options.take() else {
                    scroll_page(ui, rect, &salt, title, "", |ui| hint(ui, "Reading settings…"));
                    return;
                };
                let mut mouse_acts = Vec::new();
                let mut card = std::mem::take(&mut self.mouse);
                let with_card = group == "mouse" && self.saved.mouse_card && card.asked;
                let mice = &self.saved.mice;
                let saved = |model: &str| sys::mouse::Want::from_json(mice.get(model)?);
                let pending = &mut self.pending;
                let changed = pages::Changed { saved: &self.saved.options, mark: self.saved.mark_changed };
                scroll_page(ui, rect, &salt, title, pages::group_sub(group), |ui| {
                    pages::options(ui, &mut list, group, pending, changed, &mut acts);
                    if with_card {
                        card.show(ui, saved, &mut mouse_acts);
                    }
                });
                self.mouse = card;
                self.options = Some(list);
                for act in mouse_acts {
                    self.handle_mouse(act);
                }
            }
        }
        for act in acts {
            self.handle_page(act);
        }
    }
}

fn paint_identify(ui: &mut Ui, number: usize, name: &str, tokens: &Tokens) {
    let rect = Rect::from_min_size(ui.min_rect().min, vec2(260.0, 220.0));
    let p = &tokens.p;
    let painter = ui.painter();
    painter.rect(
        rect.shrink(2.0),
        24.0,
        p.bg_base,
        egui::Stroke::new(3.0, p.primary),
        egui::StrokeKind::Inside,
    );
    painter.text(
        pos2(rect.center().x, rect.top() + 85.0),
        egui::Align2::CENTER_CENTER,
        number.to_string(),
        tokens.font(96.0, crate::fonts::Weight::SemiBold, false),
        p.text_primary,
    );
    painter.text(
        pos2(rect.center().x, rect.bottom() - 40.0),
        egui::Align2::CENTER_CENTER,
        name,
        tokens.font(13.0, crate::fonts::Weight::Medium, false),
        p.text_secondary,
    );
    ui.allocate_rect(rect, egui::Sense::hover()).widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Monitor {number} {name}"))
    });
}

impl Module for SystemModule {
    fn key(&self) -> &'static str {
        "syscontrol"
    }

    fn title(&self) -> &'static str {
        "System Settings"
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx.settings);
        self.running = true;
        self.night_tool = sys::night::tool();
        self.night_slider = self.saved.night_kelvin;
        self.restore(Duration::from_millis(1500));
        self.apply_workspaces(Duration::from_millis(1800));
        self.keep_mice();
        let k = self.saved.night_kelvin;
        if self.saved.night_on && k < 6500 {
            let night = self.night.clone();
            self.work("night-start", move || {
                std::thread::sleep(Duration::from_secs(2));
                let e = night.lock().ok()?.set(k).err()?;
                // still wanted: it is only that the tool did not start this time
                Some(Cmd::Notify("Night light", e))
            });
        }
        if cfg!(not(windows)) {
            // the power modes for the palette, read once (D-Bus can take a moment)
            self.work("profiles", || Some(Cmd::Profiles(lum_perf::power::profiles())));
        }
        if cx.shows_on_start("syscontrol") {
            self.open_panel();
        }
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        if let Some(k) = self.keep.take() {
            // never leave untested display settings behind: put them back now
            if let Err(e) = sys::displays::apply(&self.desk, &k.before) {
                tracing::warn!("putting the displays back: {e}");
            }
        }
        if let Ok(mut night) = self.night.lock() {
            night.stop_proc();
        }
        self.panel.close();
        self.running = false;
        self.dialog = None;
        self.identify = None;
        self.options = None;
        self.options_asked = false;
        self.edit = Edit::default();
        self.monitors_asked = false;
        self.screens_asked = false;
        self.sound_asked = false;
        self.about_asked = false;
        self.ws_asked = false;
        self.ws_due = None;
        self.mouse = mouse::Card::default();
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx.settings);
        let unused = cx.settings.get_bool("syscontrol.show_unused_pages", false);
        if std::mem::replace(&mut self.desk.unused, unused) != unused && self.options_asked {
            self.load_options(Duration::ZERO);
        }
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        let mut out = vec![
            self.inbox
                .action("toggle", "System settings (displays, mouse, keyboard, power…)", || Cmd::Toggle),
            self.inbox.action("displays", "Display settings", || Cmd::OpenDisplays),
            self.inbox.action("mouse", "Mouse DPI and speed buttons", || Cmd::OpenMouse),
            self.inbox.action("identify", "Identify monitors (show their numbers)", || Cmd::Identify),
            self.inbox.action("night", "Night light on / off", || Cmd::ToggleNight),
            self.inbox.action("brightness_up", "Brightness up", || Cmd::Brighter(1)),
            self.inbox.action("brightness_down", "Brightness down", || Cmd::Brighter(-1)),
        ];
        for (id, name) in &self.profiles {
            let id = id.clone();
            out.push(self.inbox.action(&format!("power_{id}"), &format!("Power mode: {name}"), move || {
                Cmd::Power(id.clone())
            }));
        }
        out
    }
}

impl UiModule for SystemModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "hotkey", id: "toggle", label: "system settings" },
            Bind { setting: "displays_hotkey", id: "displays", label: "display settings" },
            Bind { setting: "night_hotkey", id: "night", label: "night light" },
            Bind { setting: "brightness_up_hotkey", id: "brightness_up", label: "brightness up" },
            Bind { setting: "brightness_down_hotkey", id: "brightness_down", label: "brightness down" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        match id {
            "toggle" => self.inbox.push(Cmd::Toggle),
            "displays" => self.inbox.push(Cmd::OpenDisplays),
            "night" => self.inbox.push(Cmd::ToggleNight),
            "brightness_up" => self.inbox.push(Cmd::Brighter(1)),
            "brightness_down" => self.inbox.push(Cmd::Brighter(-1)),
            _ => {}
        }
    }

    fn desktop_event(&mut self, event: &DesktopEvent) {
        if !self.running {
            return;
        }
        match event {
            DesktopEvent::Reloaded => {
                self.restore(Duration::from_millis(400));
                self.apply_workspaces(Duration::from_millis(600));
                if self.options.is_some() {
                    self.load_options(Duration::from_millis(900));
                }
            }
            // the wait for the next turn of the schedule stood still meanwhile
            DesktopEvent::Woke => self.schedule_due = None,
            // a monitor plugged in or pulled out: the blocks of workspaces are worked out again
            DesktopEvent::MonitorsChanged => {
                self.apply_workspaces(Duration::from_millis(1200));
                for page in ["displays", "workspaces", "screen"] {
                    self.read_again(page);
                }
            }
            _ => {}
        }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("syscontrol")
    }

    fn reset_page(&mut self) {
        self.page_view = View::new();
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("toggle".into(), "System settings".into()), ("displays".into(), "Display settings".into())]
    }

    fn keep_option(&mut self, key: &str, value: &Value) {
        if self.saved.keep
            && let Some(value) = Val::from_json(value)
        {
            self.remember(key, &value);
        }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        self.take_commands();
        if !self.running {
            return;
        }
        self.tick_keep(cx.ctx);
        self.keep_schedule(cx.ctx);
        self.settle(cx.ctx);
        #[cfg(unix)]
        self.settle_motion(cx.ctx);
        self.show_dialog(cx.ctx);
        self.show_identify(cx.ctx, &cx.tokens.clone());
        if self.panel.is_open() {
            if !self.options_asked {
                self.load_options(Duration::ZERO);
            }
            let tokens = cx.tokens.clone();
            let mut panel = self.panel.clone();
            panel.show(cx.ctx, |ui| {
                let rect = ui.max_rect();
                self.body(ui, rect, false, &tokens);
            });
            self.panel = panel;
        }
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        self.take_commands();
        if !self.running {
            return PageFrame::default();
        }
        if !self.options_asked {
            self.load_options(Duration::ZERO);
        }
        self.tick_keep(cx.ctx);
        let tokens = cx.tokens.clone();
        self.body(ui, rect, true, &tokens);
        self.show_dialog(cx.ctx);
        let typing = cx.ctx.egui_wants_keyboard_input();
        PageFrame { busy: typing || self.dialog.is_some() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_as_people_type_them() {
        for (typed, time) in
            [("21:00", "21:00"), ("7", "07:00"), ("9.5", "09:05"), ("2130", "21:30"), ("0:00", "00:00")]
        {
            assert_eq!(clock_time(typed).as_deref(), Some(time), "{typed}");
        }
        for wrong in ["", "25:00", "12:60", "noon", "-1"] {
            assert_eq!(clock_time(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn night_goes_over_midnight_and_says_when_it_turns() {
        let at = |h: i32, m: i32| night_at("21:00", "07:00", h * 60 + m);
        assert_eq!(at(20, 59), Some((false, 1)));
        assert_eq!(at(21, 0), Some((true, 600)));
        assert_eq!(at(3, 0), Some((true, 240)));
        assert_eq!(at(7, 0), Some((false, 840)));
        assert_eq!(night_at("13:00", "14:00", 13 * 60 + 30), Some((true, 30)));
        assert_eq!(night_at("13:00", "13:00", 5), None);
        assert_eq!(night_at("soon", "13:00", 5), None);
    }

    use crate::window::{Input, Keyboard, Layer, Place, Screen};

    #[test]
    fn identify_numbers_as_layers_take_nothing() {
        let screen = Screen::new("DP-2", Rect::from_min_size(egui::pos2(2560.0, 0.0), vec2(1920.0, 1080.0)));
        let rect = Rect::from_center_size(screen.rect.center(), vec2(260.0, 220.0));
        let spec = identify_spec(&screen, rect);
        assert_eq!((spec.layer, spec.keyboard, spec.input), (Layer::Overlay, Keyboard::None, Input::Through));
        assert_eq!(
            spec.place,
            Place::At(Rect::from_center_size(egui::pos2(960.0, 540.0), vec2(260.0, 220.0)))
        );
    }
}
