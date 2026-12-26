//! Performance: a window of widgets for everything the computer is doing, every running app with its CPU,
//! memory, GPU and VRAM, and the settings that make it faster; plus the gaming HUD. The numbers come from
//! `lum_perf::Perf`, which measures only while this module (or something else) asks for them.

pub mod alerts;
pub mod apps;
pub mod boost;
pub mod data;
pub mod game;
pub mod hud;
pub mod options;
pub mod overview;
pub mod processes;
pub mod startup;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align, Layout, Rect, Ui, UiBuilder, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::pyjson::{self, Style};
use lum_core::store::Writer;
use lum_perf::format::bytes;
use lum_perf::root::Write;
use lum_perf::startup::StartupApp;
use lum_perf::tweaks::{Tweak, Val};
use lum_perf::watch::{Alerts, Rules};
use lum_perf::{Perf, Priority, Sample, Want};
use serde_json::{Value, json};

use crate::dialog::{AskDialog, DialogWindow, Outcome};
use crate::overlay::PageFrame;
use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::system::graph::pct;
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::tools::{dialog_id, dialog_window};
use crate::widgets::sidebar::{Row, SideBar};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};
use apps::{App, Icons, group_apps};
use data::History;

/// The pages down the side: key and label.
pub const PAGES: &[(&str, &str)] = &[
    ("overview", "▦  Overview"),
    ("processes", "☰  Processes"),
    ("boost", "⚡  Boost"),
    ("game", "🎮  Game mode"),
    ("alerts", "🔔  Alerts & rules"),
    ("startup", "▶  Startup apps"),
];
const OPTIONS_PAGE: (&str, &str) = ("options", "⚙  Options & HUD");

#[derive(Debug)]
enum Cmd {
    Toggle,
    Open(&'static str),
    ToggleHud,
    ToggleGame,
    /// What the worker threads found or did.
    Tweaks(Vec<Tweak>),
    TweakDone {
        key: String,
        label: String,
        result: Result<(), String>,
        now: Option<Val>,
    },
    /// A profile is set: its name, how many settings changed and what did not work.
    Profiled {
        name: String,
        changed: Vec<(String, Val)>,
        failed: Vec<String>,
        quiet: bool,
    },
    /// What is set now, to keep under this name.
    Keep(String, lum_perf::tweaks::Values),
    Size(PathBuf, u64),
    Startup(Vec<StartupApp>),
    StartupFailed(String, String),
    /// What Game mode changed, to put back later.
    GameStarted(Value),
    /// The slow rest of it is done: these apps were closed.
    GameReady {
        closed: Vec<String>,
        quiet: bool,
        why: String,
    },
    Notify(&'static str, String),
}

#[derive(Debug)]
enum Ask {
    Reset,
    End { pids: Vec<u32>, force: bool },
    EndAsRoot { pids: Vec<u32>, force: bool },
    Empty { name: &'static str, path: PathBuf },
    TypeName(&'static str),
}

/// One place the pages are drawn: the floating window or the overlay's page. Each keeps its own page and
/// scroll, as two Python `PerformancePanel`s did.
#[derive(Debug)]
struct View {
    page: &'static str,
    overview: overview::State,
    processes: processes::State,
    game: game::State,
    alerts: alerts::State,
}

impl View {
    fn new() -> View {
        View::as_left(&Value::Null)
    }

    /// On the page and sorted as it was left, where `data` says that (`last_page`, `proc_sort`).
    fn as_left(data: &Value) -> View {
        let last = data["last_page"].as_str().unwrap_or_default();
        let page = PAGES.iter().chain([&OPTIONS_PAGE]).map(|p| p.0).find(|key| *key == last);
        View {
            page: page.unwrap_or("overview"),
            overview: overview::State::default(),
            processes: processes::State::sorted_as(&data["proc_sort"]),
            game: game::State::default(),
            alerts: alerts::State::default(),
        }
    }

    fn wants_processes(&self, data: &Value) -> bool {
        match self.page {
            // "+ Running app" is on the Game mode page
            "processes" | "game" => true,
            "overview" => overview::wants_processes(data),
            _ => false,
        }
    }
}

/// The sample they are from, whether CPU counts per core, and the apps.
type Grouped = (u64, bool, Arc<Vec<App>>);

pub struct PerformanceModule {
    services: Services,
    inbox: Inbox<Cmd>,
    perf: Perf,
    running: bool,
    data: Value,
    writer: Writer,
    panel: FloatingPanel,
    panel_view: View,
    page_view: View,
    /// The pass the overlay page was last drawn in.
    page_pass: u64,
    history: History,
    last: Option<Arc<Sample>>,
    seq: u64,
    icons: Icons,
    hud_on: bool,
    /// The screen the mouse was on when the HUD was switched on.
    hud_screen: Option<String>,
    /// `performance.remember_page`: it opens on the page it was left on.
    remembers: bool,
    /// The HUD was on before Game mode turned it on.
    hud_before: bool,
    wanted: Option<Want>,
    dialog: Option<(DialogWindow, Ask)>,
    boost: boost::State,
    boost_asked: bool,
    startup: startup::State,
    startup_asked: bool,
    alerts: Alerts,
    rules: Rules,
    game_on: bool,
    /// Stopped by hand while a listed game runs: it does not start by itself until that game has closed.
    auto_held: bool,
    /// Game mode started by itself because a game from the list runs.
    game_auto: bool,
    /// Processes Game mode lowered, with the priority each had.
    lowered: HashMap<u32, Option<Priority>>,
    /// "+ Running app" asked for the list of processes until then.
    procs_until: Option<Instant>,
    /// The grouped apps of the newest sample, which more than one page asks for on every frame.
    grouped: std::cell::RefCell<Option<Grouped>>,
    /// Rules whose priority the system refused, told once.
    refused_rules: std::collections::HashSet<String>,
    /// The page shown in the window and in the overlay last, and in which pass.
    shown: [(&'static str, u64); 2],
}

impl std::fmt::Debug for PerformanceModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PerformanceModule").field("running", &self.running).finish_non_exhaustive()
    }
}

impl PerformanceModule {
    pub fn new(services: &Services, perf: Perf) -> PerformanceModule {
        let geometry = Geometry { x: 0.0, y: 0.0, w: 1080.0, h: 720.0 };
        PerformanceModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            perf,
            running: false,
            data: data::defaults(),
            writer: Writer::new("performance-save"),
            panel: FloatingPanel::new("performance", "Performance", geometry)
                .min_size(vec2(860.0, 580.0))
                .drag_needs_edit_mode(false),
            panel_view: View::new(),
            page_view: View::new(),
            page_pass: 0,
            history: History::default(),
            last: None,
            seq: 0,
            icons: Icons::default(),
            hud_on: false,
            hud_screen: None,
            remembers: true,
            hud_before: false,
            wanted: None,
            dialog: None,
            boost: boost::State::default(),
            boost_asked: false,
            startup: startup::State::default(),
            startup_asked: false,
            alerts: Alerts::default(),
            rules: Rules::default(),
            game_on: false,
            auto_held: false,
            game_auto: false,
            lowered: HashMap::new(),
            procs_until: None,
            grouped: Default::default(),
            refused_rules: Default::default(),
            shown: [("", 0); 2],
        }
    }

    pub fn game_on(&self) -> bool {
        self.game_on
    }

    /// The newest sample, for tests and the dashboard.
    pub fn last_sample(&self) -> Option<&Sample> {
        self.last.as_deref()
    }

    pub fn hud_on(&self) -> bool {
        self.hud_on
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_open()
    }

    pub fn data(&self) -> &Value {
        &self.data
    }

    fn view(&self) -> View {
        if self.remembers { View::as_left(&self.data) } else { View::new() }
    }

    fn path(&self) -> std::path::PathBuf {
        self.services.data_file("performance.json")
    }

    fn save(&self) {
        self.writer.save(&self.path(), pyjson::to_string(&self.data, Style::COMPACT));
    }

    fn notify(&self, text: impl Into<String>) {
        self.notify_as("Performance", text);
    }

    fn notify_as(&self, title: &str, text: impl Into<String>) {
        self.services.send(Request::Notify { title: title.into(), text: text.into(), ms: 4000 });
    }

    /// Runs `job` on a thread of its own; what it gives back comes in through the inbox.
    fn work(&self, name: &str, job: impl FnOnce() -> Option<Cmd> + Send + 'static) {
        let inbox = self.inbox.clone();
        let started = std::thread::Builder::new().name(format!("perf-{name}")).spawn(move || {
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
                Cmd::Open(page) => {
                    self.open_panel();
                    self.panel_view.page = page;
                }
                Cmd::ToggleHud => self.toggle_hud(),
                Cmd::ToggleGame => self.toggle_game(),
                Cmd::Tweaks(list) => self.boost.tweaks = Some(list),
                Cmd::TweakDone { key, label, result, now } => {
                    match result {
                        Ok(()) => {
                            if let Some(value) = &now {
                                self.keep_hypr(&key, value);
                            }
                            self.notify_as("Boost", format!("{label}: done."));
                        }
                        Err(e) => {
                            self.notify_as("Boost", format!("{label}: {e}"));
                            self.boost.put(&key, now);
                        }
                    }
                    // one can move others: the power mode sets the governor and the energy preference
                    self.work("boost", || Some(Cmd::Tweaks(lum_perf::tweaks::read_all())));
                }
                Cmd::Profiled { name, changed, failed, quiet } => {
                    for (key, value) in &changed {
                        self.keep_hypr(key, value);
                    }
                    if !failed.is_empty() {
                        self.notify_as("Boost", format!("{name}: {}", failed.join("\n")));
                    } else if !quiet {
                        let text = match changed.len() {
                            0 => format!("{name}: everything was so already."),
                            1 => format!("{name}: 1 setting changed."),
                            n => format!("{name}: {n} settings changed."),
                        };
                        self.notify_as("Boost", text);
                    }
                    self.work("boost", || Some(Cmd::Tweaks(lum_perf::tweaks::read_all())));
                }
                Cmd::Keep(name, values) => {
                    if !self.data["boost_profiles"].is_object() {
                        self.data["boost_profiles"] = json!({});
                    }
                    self.data["boost_profiles"][&name] = Value::Object(values);
                    self.data["boost_last"] = json!(name);
                    self.boost_names();
                    self.save();
                }
                Cmd::Size(path, size) => {
                    if let Some(place) = self.boost.places.iter_mut().find(|p| p.1 == path) {
                        place.2 = Some(size);
                    }
                }
                Cmd::Startup(apps) => self.startup.apps = Some(apps),
                Cmd::StartupFailed(name, e) => {
                    self.notify_as("Startup apps", format!("{name}: {e}"));
                    self.load_startup();
                }
                Cmd::GameStarted(saved) => self.game_started(saved),
                Cmd::GameReady { closed, quiet, why } => self.game_ready(&closed, quiet, &why),
                Cmd::Notify(title, text) => self.notify_as(title, text),
            }
        }
    }

    fn load_boost(&mut self) {
        self.boost_asked = true;
        self.work("boost", || Some(Cmd::Tweaks(lum_perf::tweaks::read_all())));
        self.boost.places = lum_perf::clean::temp_places().into_iter().map(|(n, p)| (n, p, None)).collect();
        for (_, path, _) in &self.boost.places {
            let path = path.clone();
            self.work("size", move || {
                let size = lum_perf::clean::folder_size(&path);
                Some(Cmd::Size(path, size))
            });
        }
    }

    fn load_startup(&mut self) {
        self.startup_asked = true;
        self.work("startup", || Some(Cmd::Startup(lum_perf::startup::list())));
    }

    /// Alerts, rules and Game mode look at every new sample, whatever is on screen.
    fn watch(&mut self, s: &Sample) {
        let per_core = self.data["cpu_mode"] == "core";
        for alert in self.alerts.check(s, &self.data["alerts"], per_core, Instant::now()) {
            self.services.send(Request::Toast { title: alert.title, text: alert.text, ms: 8000 });
        }
        let Some(procs) = &s.procs else { return };
        for rule in self.rules.due(procs, &self.data["rules"]) {
            if let Some(level) = rule.priority
                && let Err(e) = lum_perf::actions::set_priority(rule.pid, level)
            {
                tracing::info!("rule {}: priority of {}: {e}", rule.rule, rule.pid);
                if self.refused_rules.insert(rule.rule.clone()) {
                    self.notify(format!(
                        "The rule for {} could not set {} priority: {e}. Linux needs root to raise a priority.",
                        rule.rule,
                        level.label()
                    ));
                }
            }
            if !rule.cores.is_empty()
                && let Err(e) = lum_perf::actions::set_affinity(rule.pid, &rule.cores)
            {
                tracing::info!("rule {}: cores of {}: {e}", rule.rule, rule.pid);
            }
        }
        let auto = lum_perf::watch::names(&self.data["game"]["auto"]);
        if auto.is_empty() {
            self.auto_held = false;
        } else {
            let running = lum_perf::watch::running_game(procs, &auto).map(|p| p.name().to_owned());
            if running.is_none() {
                self.auto_held = false;
            }
            match running {
                Some(name) if !self.game_on && !self.auto_held => {
                    self.set_game(true, false, name);
                    self.game_auto = true;
                }
                None if self.game_on && self.game_auto => self.set_game(false, false, String::new()),
                _ => {}
            }
        }
        if self.game_on {
            let lower = lum_perf::watch::names(&self.data["game"]["lower"]);
            for (pid, was) in lum_perf::watch::to_lower(procs, &lower, &self.lowered) {
                self.lowered.insert(pid, was);
                let _ = lum_perf::actions::set_priority(pid, Priority::Low);
            }
        }
    }

    fn show_hud(&mut self) {
        if !self.hud_on {
            let screens = crate::window::screens();
            self.hud_screen = crate::window::cursor_screen(&screens).map(|i| screens[i].name.clone());
        }
        self.hud_on = true;
    }

    /// Switched by hand: it is like that after a restart too (`hud.remember`).
    fn toggle_hud(&mut self) {
        if self.hud_on {
            self.hud_on = false;
        } else {
            self.show_hud();
        }
        self.data["hud"]["on"] = json!(self.hud_on);
        self.save();
    }

    /// The person's own switch. Stopping it while a listed game runs holds until that game has closed.
    fn toggle_game(&mut self) {
        let on = !self.game_on;
        let auto = lum_perf::watch::names(&self.data["game"]["auto"]);
        let procs = self.last.as_ref().and_then(|s| s.procs.as_ref());
        self.auto_held = !on
            && (self.game_auto || procs.is_some_and(|p| lum_perf::watch::running_game(p, &auto).is_some()));
        self.set_game(on, false, String::new());
    }

    /// Game mode on or off. Turning it on changes things on a worker thread; what it changed comes back as
    /// `Cmd::GameStarted` and is kept in `game_saved` until it is put back.
    fn set_game(&mut self, on: bool, quiet: bool, why: String) {
        if on == self.game_on {
            return;
        }
        self.game_on = on;
        self.game_auto = false;
        self.services.send(Request::GameMode(on));
        let hud = self.data["game"]["hud"].as_bool().unwrap_or(false);
        if on {
            let choices = lum_perf::game::Choices::from_json(&self.data["game"]);
            let inbox = self.inbox.clone();
            self.work("game", move || {
                // what it changed is kept first: freeing memory can wait at a password for as long as it likes
                inbox.push(Cmd::GameStarted(lum_perf::game::start(&choices)));
                Some(Cmd::GameReady { closed: lum_perf::game::finish(&choices), quiet, why })
            });
            self.hud_before = self.hud_on;
            if hud {
                self.show_hud();
            }
            return;
        }
        let saved = std::mem::take(&mut self.data["game_saved"]);
        self.save();
        self.work("game-off", move || {
            lum_perf::game::restore(&saved);
            None
        });
        let stay = self.put_back_priorities();
        if hud {
            self.hud_on = self.hud_before;
        }
        if stay > 0 {
            let apps = if stay == 1 { "One app stays".to_owned() } else { format!("{stay} apps stay") };
            self.notify_as(
                "Game mode off",
                format!(
                    "{apps} at low priority until you restart them: raising a priority again needs root here."
                ),
            );
        } else if !quiet {
            self.notify_as("Game mode off", "Everything is back as it was.");
        }
    }

    /// Gives back how many could not be raised again.
    fn put_back_priorities(&mut self) -> usize {
        std::mem::take(&mut self.lowered)
            .into_iter()
            .filter(|(pid, was)| {
                was.is_some_and(|was| {
                    let done = lum_perf::actions::set_priority(*pid, was);
                    matches!(done, Err(lum_perf::actions::ActionError::Denied))
                })
            })
            .count()
    }

    fn game_started(&mut self, saved: Value) {
        if !self.game_on {
            // stopped again before the changes were made: put them straight back
            self.work("game-off", move || {
                lum_perf::game::restore(&saved);
                None
            });
            return;
        }
        self.data["game_saved"] = saved;
        self.save();
    }

    fn game_ready(&mut self, closed: &[String], quiet: bool, why: &str) {
        if self.game_on && !quiet {
            let mut text = "Fastest settings on".to_owned();
            if !why.is_empty() {
                text.push_str(&format!(" for {why}"));
            }
            text.push('.');
            if !closed.is_empty() {
                text.push_str(&format!(" Closed {}.", closed.join(", ")));
            }
            self.notify_as("Game mode on", text);
        }
    }

    fn add_name(&mut self, list: &'static str, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let names = &mut self.data["game"][list];
        if !names.is_array() {
            *names = json!([]);
        }
        if let Some(names) = names.as_array_mut()
            && !names.iter().any(|n| n.as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)))
        {
            names.push(json!(name));
            self.save();
        }
    }

    /// Takes the newest sample into the history.
    fn take_sample(&mut self) {
        let seq = self.perf.seq();
        if seq == self.seq {
            return;
        }
        self.seq = seq;
        if let Some(s) = self.perf.latest() {
            self.history.take(&s);
            self.watch(&s);
            self.last = Some(s);
        }
    }

    /// (measure in the background, with processes) for alerts, rules and Game mode, as Python's
    /// `_background_needs`.
    fn background_needs(&self) -> (bool, bool) {
        let a = &self.data["alerts"];
        let alerts = a["on"].as_bool().unwrap_or(false);
        let rules = self.data["rules"].as_array().is_some_and(|r| !r.is_empty());
        let has = |k: &str| self.data["game"][k].as_array().is_some_and(|l| !l.is_empty());
        let auto = has("auto");
        let app_cpu = alerts && a["app_cpu"]["on"].as_bool().unwrap_or(false);
        (alerts || rules || auto || self.game_on, rules || auto || app_cpu || (self.game_on && has("lower")))
    }

    /// Tells the sampler what is needed now: numbers while a page or the HUD is on screen.
    fn refresh_wants(&mut self, pass: u64) {
        let page_shown = self.page_pass + 2 >= pass && self.page_pass > 0;
        let panel = self.running && self.panel.is_open();
        let views = panel || page_shown;
        let procs = (panel && self.panel_view.wants_processes(&self.data))
            || (page_shown && self.page_view.wants_processes(&self.data));
        let (bg, bg_procs) = self.background_needs();
        let asked = self.procs_until.is_some_and(|t| Instant::now() < t);
        let interval = data::interval(&self.data);
        let want = if !self.running {
            None
        } else if views || self.hud_on || asked {
            Some(
                Want::every(if asked { interval.min(1.0) } else { interval })
                    .with_procs(procs || bg_procs || asked),
            )
        } else if bg {
            Some(Want::every(interval.max(2.0)).with_procs(bg_procs))
        } else {
            None
        };
        if want != self.wanted {
            self.wanted = want;
            let services = self.services.clone();
            self.perf.want("performance", want, Some(Arc::new(move || services.wake())));
        }
    }

    fn apps(&self) -> Arc<Vec<App>> {
        let Some(s) = &self.last else { return Arc::default() };
        let per_core = self.data["cpu_mode"] == "core";
        let mut kept = self.grouped.borrow_mut();
        if let Some((seq, core, apps)) = &*kept
            && (*seq, *core) == (self.seq, per_core)
        {
            return apps.clone();
        }
        let apps: Arc<Vec<App>> =
            Arc::new(s.procs.as_ref().map(|p| group_apps(p, per_core, s.cpu.logical)).unwrap_or_default());
        *kept = Some((self.seq, per_core, apps.clone()));
        apps
    }

    /// A page that was just opened reads again what others can have changed meanwhile.
    fn page_opened(&mut self, page: &'static str, embedded: bool, pass: u64) {
        let (was, at) = std::mem::replace(&mut self.shown[usize::from(embedded)], (page, pass));
        if was == page && at + 2 >= pass {
            return;
        }
        match page {
            "boost" => self.boost_asked = false,
            "startup" => self.startup_asked = false,
            _ => {}
        }
    }

    fn handle_overview(&mut self, act: overview::Act) {
        if act == overview::Act::Reset {
            let dialog = AskDialog::confirm(
                dialog_id("perf-reset"),
                "Performance",
                "Put the standard widgets back? Yours are removed.",
                "Reset",
                "Cancel",
                false,
            );
            self.dialog = Some((dialog_window(dialog), Ask::Reset));
            return;
        }
        if matches!(act, overview::Act::Edit(_)) {
            return;
        }
        if overview::apply(&mut self.data, &act) {
            self.save();
        }
    }

    fn handle_processes(&mut self, act: processes::Act) {
        use processes::Act as P;
        match act {
            P::End { pids, names, force } => {
                let what = if names.len() == 1 { names[0].clone() } else { format!("{} apps", names.len()) };
                let count =
                    if pids.len() > 1 { format!(" ({} processes)", pids.len()) } else { String::new() };
                let verb = if force { "Force quit" } else { "End" };
                let button = if force { "Force quit" } else { "End task" };
                let warning = processes::warning_for(&names).map(|w| format!("\n\n{w}")).unwrap_or_default();
                let text = format!("{verb} {what}{count}? Anything unsaved in it is lost.{warning}");
                let dialog = AskDialog::confirm(dialog_id("perf-end"), button, &text, button, "Cancel", true);
                self.dialog = Some((dialog_window(dialog), Ask::End { pids, force }));
            }
            P::Priority(targets, level) => {
                let mut as_root = Vec::new();
                for (pid, name) in targets {
                    match lum_perf::actions::set_priority(pid, level) {
                        Ok(()) => {}
                        // raising a priority, or changing another user's app, needs root on Linux
                        Err(lum_perf::actions::ActionError::Denied) if cfg!(target_os = "linux") => {
                            as_root.push(Write::Renice { pid, nice: level.nice() });
                        }
                        Err(e) => {
                            self.notify(format!("Priority of {name}: {e}"));
                            break;
                        }
                    }
                }
                self.as_root(as_root, "Priority");
            }
            P::Cores(targets, cores) => {
                let mut as_root = Vec::new();
                for (pid, name) in targets {
                    match lum_perf::actions::set_affinity(pid, &cores) {
                        Ok(()) => {}
                        Err(lum_perf::actions::ActionError::Denied) if cfg!(target_os = "linux") => {
                            as_root.push(Write::Taskset { pid, cores: cores.clone() });
                        }
                        Err(e) => {
                            self.notify(format!("Cores of {name}: {e}"));
                            break;
                        }
                    }
                }
                self.as_root(as_root, "Cores");
            }
            P::Rule(name, level) => self.add_rule(&name, level),
            P::Game(name, key) => {
                let list = &mut self.data["game"][key];
                if !list.is_array() {
                    *list = json!([]);
                }
                if let Some(names) = list.as_array_mut()
                    && !names.iter().any(|n| n.as_str().is_some_and(|n| n.eq_ignore_ascii_case(&name)))
                {
                    names.push(json!(name));
                    self.save();
                }
            }
            P::Reveal(exe) => {
                let services = self.services.clone();
                lum_platform::apps::reveal_soon(exe, move |text| {
                    services.send(Request::Notify { title: "Performance".into(), text, ms: 4000 });
                });
            }
            P::Copy(text) => {
                if let Err(e) = lum_platform::clipboard::set_text(&text) {
                    self.notify(e);
                }
            }
            P::Sort(key, down) => {
                if self.remembers {
                    self.data["proc_sort"] = json!([key, down]);
                    self.save();
                }
            }
            P::Columns(cols) => {
                self.data["proc_columns"] = json!(cols);
                self.save();
            }
            P::Width(key, width) => {
                if !self.data["proc_widths"].is_object() {
                    self.data["proc_widths"] = json!({});
                }
                self.data["proc_widths"][key] = json!(width.round() as i64);
                self.save();
            }
            P::Group(on) => {
                self.data["group_apps"] = json!(on);
                self.save();
            }
        }
    }

    fn add_rule(&mut self, name: &str, level: Priority) {
        if !self.data["rules"].is_array() {
            self.data["rules"] = json!([]);
        }
        if let Some(rules) = self.data["rules"].as_array_mut() {
            let same = |r: &&mut Value| r["match"].as_str().unwrap_or("").eq_ignore_ascii_case(name);
            match rules.iter_mut().find(same) {
                // the cores picked for it stay
                Some(rule) => rule["priority"] = json!(level.key()),
                None => rules.push(json!({"match": name, "priority": level.key(), "cores": []})),
            }
        }
        self.refused_rules.remove(name);
        // also for the app that runs now
        self.rules.forget();
        self.save();
        self.notify(format!("{name} now always starts with {} priority (Alerts & rules).", level.label()));
    }

    /// Makes these changes through the helper (one password prompt for all of them).
    fn as_root(&self, writes: Vec<Write>, what: &'static str) {
        if writes.is_empty() {
            return;
        }
        self.work("root", move || {
            let e = lum_perf::root::run(&writes).err()?;
            Some(Cmd::Notify("Performance", format!("{what}: {e}")))
        });
    }

    fn end(&mut self, pids: &[u32], force: bool) {
        let mut denied = Vec::new();
        for pid in pids {
            match lum_perf::actions::end_process(*pid, force) {
                Ok(()) => {}
                Err(lum_perf::actions::ActionError::Denied) => denied.push(*pid),
                Err(e) => {
                    self.notify(format!("Could not end {pid}: {e}"));
                    return;
                }
            }
        }
        if denied.is_empty() {
            return;
        }
        if cfg!(windows) {
            self.notify(
                "Windows did not let Luminescent end that. Run it as administrator to end system processes.",
            );
            return;
        }
        let text = format!(
            "{} of them belong to the system or another user. End them as administrator (asks for your password)?",
            denied.len()
        );
        let dialog = AskDialog::confirm(
            dialog_id("perf-end-root"),
            "End task",
            &text,
            "End as administrator",
            "Cancel",
            true,
        );
        self.dialog = Some((dialog_window(dialog), Ask::EndAsRoot { pids: denied, force }));
    }

    fn end_as_root(&self, pids: Vec<u32>, force: bool) {
        self.work("end", move || {
            let first = *pids.first()?;
            let writes: Vec<Write> = pids.into_iter().map(|pid| Write::Kill { pid, force }).collect();
            let e = lum_perf::root::run(&writes).err()?;
            Some(Cmd::Notify("Performance", format!("Could not end {first}: {e}")))
        });
    }

    /// The profiles as the page lists them.
    fn boost_names(&mut self) {
        let own = self.data["boost_profiles"].as_object();
        self.boost.profiles = own.map(|m| m.keys().cloned().collect()).unwrap_or_default();
        self.boost.last = self.data["boost_last"].as_str().unwrap_or_default().to_owned();
    }

    /// Hyprland forgets what is changed in it when its config reloads: System Settings puts its options back then, and
    /// had an older value of these.
    fn keep_hypr(&self, key: &str, value: &Val) {
        if key.starts_with("hypr:") {
            self.services.send(Request::KeepOption { key: key.to_owned(), value: value.to_json() });
        }
    }

    /// Sets a profile after `delay`. `quiet`: it says something only when that did not work.
    fn boost_profile(&mut self, name: String, delay: Duration, quiet: bool) {
        let own = self.data["boost_profiles"][&name].as_object().cloned();
        let ready = boost::PRESETS.iter().find(|(n, _)| *n == name).map(|(_, id)| *id);
        if own.is_none() && ready.is_none() {
            return;
        }
        if self.boost.last != name {
            self.data["boost_last"] = json!(name);
            self.boost_names();
            self.save();
        }
        self.work("boost-profile", move || {
            std::thread::sleep(delay);
            let now = lum_perf::tweaks::read_all();
            let values = own.unwrap_or_else(|| lum_perf::tweaks::preset(ready.unwrap_or_default(), &now));
            let changed = lum_perf::tweaks::differing(&values, &now);
            let failed = lum_perf::tweaks::set_many(&changed);
            Some(Cmd::Profiled { name, changed, failed, quiet })
        });
    }

    fn handle_boost(&mut self, act: boost::Act) {
        match act {
            boost::Act::Set { key, label, value } => self.work("tweak", move || {
                let result = lum_perf::tweaks::set(&key, &value);
                // show what it really is again when it did not work
                let now = if result.is_err() { lum_perf::tweaks::read(&key) } else { Some(value) };
                Some(Cmd::TweakDone { key, label, result, now })
            }),
            boost::Act::Apply(name) => self.boost_profile(name, Duration::ZERO, false),
            boost::Act::Keep(name) => self.work("boost-keep", move || {
                let now = lum_perf::tweaks::read_all().into_iter();
                let values = now.filter_map(|t| Some((t.key, t.value?.to_json()))).collect();
                Some(Cmd::Keep(name, values))
            }),
            boost::Act::Forget(name) => {
                if let Some(all) = self.data["boost_profiles"].as_object_mut() {
                    all.shift_remove(&name);
                }
                if self.data["boost_last"] == name.as_str() {
                    self.data["boost_last"] = Value::Null;
                }
                self.boost_names();
                self.save();
            }
            boost::Act::Restore(on) => {
                let key = "performance.boost_restore".to_owned();
                self.services.send(Request::SetSetting { key, value: json!(on) });
            }
            boost::Act::FreeMemory => self.work("drop-caches", || {
                let text = match lum_perf::clean::drop_caches() {
                    Ok(()) => "Cached memory freed.".to_owned(),
                    Err(e) => e,
                };
                Some(Cmd::Notify("Boost", text))
            }),
            boost::Act::Empty { name, path } => {
                let text =
                    format!("Delete everything in {}? Files that are in use are skipped.", path.display());
                let dialog =
                    AskDialog::confirm(dialog_id("perf-empty"), name, &text, "Empty", "Cancel", true);
                self.dialog = Some((dialog_window(dialog), Ask::Empty { name, path }));
            }
            boost::Act::AddUltimate => {
                let inbox = self.inbox.clone();
                self.work("ultimate", move || {
                    let text = match lum_perf::tweaks::add_ultimate_plan() {
                        Ok(()) => {
                            inbox.push(Cmd::Tweaks(lum_perf::tweaks::read_all()));
                            "Added. Pick it in Power plan above.".to_owned()
                        }
                        Err(e) => e,
                    };
                    Some(Cmd::Notify("Boost", text))
                });
            }
        }
    }

    fn empty(&self, name: &'static str, path: PathBuf) {
        self.work("empty", move || {
            let (freed, skipped) = lum_perf::clean::empty_folder(&path);
            let mut text = format!("{name}: freed {}", bytes(freed));
            if skipped > 0 {
                text.push_str(&format!(", {skipped} files in use were left."));
            } else {
                text.push('.');
            }
            Some(Cmd::Notify("Boost", text))
        });
        let path_again = self.boost.places.iter().find(|p| p.0 == name).map(|p| p.1.clone());
        if let Some(path) = path_again {
            self.work("size", move || {
                // after the emptying above has had its go
                std::thread::sleep(Duration::from_millis(500));
                let size = lum_perf::clean::folder_size(&path);
                Some(Cmd::Size(path, size))
            });
        }
    }

    fn handle_game(&mut self, act: game::Act) {
        match act {
            game::Act::Toggle => self.toggle_game(),
            game::Act::Choice(key, on) => {
                self.data["game"][key] = json!(on);
                self.save();
            }
            game::Act::Add(list, name) => self.add_name(list, &name),
            game::Act::Remove(list, name) => {
                if let Some(names) = self.data["game"][list].as_array_mut() {
                    names.retain(|n| n.as_str() != Some(name.as_str()));
                    self.save();
                }
            }
            game::Act::NeedApps => {
                self.procs_until = Some(Instant::now() + Duration::from_secs(10));
            }
            game::Act::Type(list) => {
                let dialog = AskDialog::ask_text(
                    dialog_id("perf-game-name"),
                    "Add an app",
                    "Its name or program (e.g. steam, cs2, minecraft):",
                    "",
                );
                self.dialog = Some((dialog_window(dialog), Ask::TypeName(list)));
            }
        }
    }

    fn handle_alerts(&mut self, act: alerts::Act) {
        match act {
            alerts::Act::Master(on) => self.data["alerts"]["on"] = json!(on),
            alerts::Act::Set(key, field, value) => self.data["alerts"][key][field] = value,
            alerts::Act::Rule(i, field, value) => {
                if let Some(rule) = self.data["rules"].get_mut(i) {
                    rule[field] = value;
                    // apply them again with the new settings
                    self.rules.forget();
                }
            }
            alerts::Act::RemoveRule(i) => {
                if let Some(rules) = self.data["rules"].as_array_mut()
                    && i < rules.len()
                {
                    rules.remove(i);
                    // the ones after it have other numbers now
                    self.rules.forget();
                }
            }
            alerts::Act::AddRule => {
                if !self.data["rules"].is_array() {
                    self.data["rules"] = json!([]);
                }
                if let Some(rules) = self.data["rules"].as_array_mut() {
                    rules.push(json!({"match": "", "priority": "below", "cores": []}));
                }
            }
        }
        self.save();
    }

    fn handle_startup(&mut self, act: startup::Act) {
        match act {
            startup::Act::Refresh => self.load_startup(),
            startup::Act::Toggle(app, on) => self.work("startup-set", move || {
                let e = lum_perf::startup::set(&app, on).err()?;
                Some(Cmd::StartupFailed(app.name, e))
            }),
        }
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some((window, _)) = self.dialog.as_mut() else { return };
        let outcome = window.show(ctx);
        if outcome == Outcome::Open {
            return;
        }
        let Some((window, ask)) = self.dialog.take() else { return };
        let typed = window.dialog.text().to_owned();
        if let Outcome::Accepted(_) = outcome {
            match ask {
                Ask::Reset => {
                    overview::apply(&mut self.data, &overview::Act::Reset);
                    self.save();
                }
                Ask::End { pids, force } => self.end(&pids, force),
                Ask::EndAsRoot { pids, force } => self.end_as_root(pids, force),
                Ask::Empty { name, path } => self.empty(name, path),
                Ask::TypeName(list) => self.add_name(list, &typed),
            }
        }
    }

    fn hud_act(&mut self, act: options::Act) {
        match act {
            options::Act::Put(key, value) => self.data[key] = value,
            options::Act::Hud(key, value) => self.data["hud"][key] = value,
            options::Act::HudPreset(values) => data::merge(&mut self.data["hud"], &values),
            options::Act::ToggleHud => {
                self.toggle_hud();
                return;
            }
            options::Act::RetryReads => {
                self.work("retry-reads", || {
                    lum_perf::reads::retry();
                    Some(Cmd::Notify("Performance", "Everything is read again.".to_owned()))
                });
                return;
            }
        }
        self.save();
    }

    /// The sidebar and the current page, into `rect`. `embedded`: the overlay's page, not the window.
    fn body(&mut self, ui: &mut Ui, rect: Rect, embedded: bool, tokens: &Tokens) {
        let side = Rect::from_min_size(rect.min, vec2(tokens.side.width_on(rect.width()), rect.height()));
        let content = Rect::from_min_max(pos2(side.right(), rect.top()), rect.max);
        // the page sits in the overlay's rounded panel: the sidebar keeps its corners round
        let corners = crate::paint::Corners::inside(side, rect, (tokens.r() - 1.0).max(0.0));
        crate::paint::fill(ui.painter(), side, corners, tokens, crate::theme::Role::BgFrame, 1.0);
        let mut bar = ui.new_child(
            UiBuilder::new().max_rect(side.shrink2(vec2(10.0, 12.0))).layout(Layout::top_down(Align::Min)),
        );
        let current = if embedded { self.page_view.page } else { self.panel_view.page };
        let mut chosen = None;
        let id = egui::Id::unique(("lum-perf-side", embedded));
        let mut list = SideBar::begin(&mut bar, id);
        for (key, label) in PAGES {
            let row = Row { label, selected: current == *key, ..Default::default() };
            if list.row(&mut bar, &row).chosen {
                chosen = Some(*key);
            }
        }
        list.end(&bar);
        let foot =
            Rect::from_min_max(pos2(side.left() + 10.0, side.bottom() - 120.0), side.max - vec2(10.0, 12.0));
        let mut low = ui.new_child(UiBuilder::new().max_rect(foot).layout(Layout::bottom_up(Align::Min)));
        let mut list = SideBar::begin(&mut low, id.with("foot"));
        let row = Row { label: OPTIONS_PAGE.1, selected: current == OPTIONS_PAGE.0, ..Default::default() };
        if list.row(&mut low, &row).chosen {
            chosen = Some(OPTIONS_PAGE.0);
        }
        list.end(&low);
        low.add_space(6.0);
        if let Some(s) = self.last.as_ref().filter(|_| side.width() > 100.0) {
            low.add(Text::new(mini(s)).px(10.5).mono().tone(Tone::Muted));
        }
        let view = if embedded { &mut self.page_view } else { &mut self.panel_view };
        if let Some(page) = chosen {
            view.page = page;
        }
        let page = view.page;
        if chosen.is_some() && self.remembers {
            self.data["last_page"] = json!(page);
            self.save();
        }
        self.page_opened(page, embedded, crate::window::root_pass(ui.ctx()));
        match page {
            "overview" => {
                let apps = self.apps();
                let env = overview::Env {
                    sample: self.last.as_deref(),
                    history: &self.history,
                    apps: &apps,
                    interval: data::interval(&self.data),
                    tokens,
                    view: overview::View::of(&self.data),
                };
                let view = if embedded { &mut self.page_view } else { &mut self.panel_view };
                let acts = overview::page(ui, content, &self.data, &env, &mut view.overview, &mut self.icons);
                for a in acts {
                    self.handle_overview(a);
                }
            }
            "processes" => {
                let view = if embedded { &mut self.page_view } else { &mut self.panel_view };
                let acts = processes::page(
                    ui,
                    content,
                    &self.data,
                    self.last.as_deref(),
                    &mut view.processes,
                    &mut self.icons,
                    tokens,
                );
                for a in acts {
                    self.handle_processes(a);
                }
            }
            "options" => {
                for a in options::page(ui, content, &self.data) {
                    self.hud_act(a);
                }
            }
            "boost" => {
                if !self.boost_asked {
                    self.load_boost();
                }
                for a in boost::page(ui, content, &mut self.boost) {
                    self.handle_boost(a);
                }
            }
            "game" => {
                let apps = self.last.as_ref().is_some_and(|s| s.procs.is_some()).then(|| self.apps());
                let status = game::Status { on: self.game_on, auto: self.game_auto, held: self.auto_held };
                let view = if embedded { &mut self.page_view } else { &mut self.panel_view };
                let acts = game::page(
                    ui,
                    content,
                    &self.data["game"],
                    status,
                    apps.as_ref().map(|a| a.as_slice()),
                    &mut view.game,
                    &mut self.icons,
                    tokens,
                );
                for a in acts {
                    self.handle_game(a);
                }
            }
            "alerts" => {
                let cores = self.last.as_ref().map_or(0, |s| s.cpu.logical);
                let cores = if cores > 0 {
                    cores
                } else {
                    std::thread::available_parallelism().map_or(1, usize::from)
                };
                let view = if embedded { &mut self.page_view } else { &mut self.panel_view };
                let drives: Vec<String> =
                    self.last.iter().flat_map(|s| s.disk.drives.iter().map(|d| d.mount.clone())).collect();
                for a in alerts::page(ui, content, &self.data, cores, &drives, &mut view.alerts) {
                    self.handle_alerts(a);
                }
            }
            "startup" => {
                if !self.startup_asked {
                    self.load_startup();
                }
                for a in startup::page(ui, content, &mut self.startup, &mut self.icons, tokens) {
                    self.handle_startup(a);
                }
            }
            _ => {}
        }
    }
}

/// The small summary under the side buttons.
fn mini(s: &Sample) -> String {
    let mut parts = vec![format!("CPU {:.0}%", s.cpu.usage), format!("RAM {:.0}%", s.mem.percent)];
    if let Some(g) = s.main_gpu() {
        parts.push(format!("GPU {}", pct(g.load).replace(' ', "")));
        if g.vram_total.is_some() {
            parts.push(format!("VRAM {}", g.vram_used.map_or("–".into(), bytes)));
        }
    }
    parts.join("\n")
}

impl Module for PerformanceModule {
    fn key(&self) -> &'static str {
        "performance"
    }

    fn title(&self) -> &'static str {
        "Performance"
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.data = data::load(&self.path());
        self.remembers = cx.settings.get_bool("performance.remember_page", true);
        (self.panel_view, self.page_view) = (self.view(), self.view());
        self.panel.opacity = cx.settings.get_f64("performance.bg_opacity").unwrap_or(0.95) as f32;
        self.running = true;
        if !self.data["game_saved"].is_null() {
            // it stopped while Game mode was on: put things back
            let saved = std::mem::take(&mut self.data["game_saved"]);
            self.save();
            self.work("game-restore", move || {
                std::thread::sleep(Duration::from_secs(3));
                lum_perf::game::restore(&saved);
                None
            });
        }
        self.boost.restore = cx.settings.get_bool("performance.boost_restore", false);
        self.boost_names();
        if self.boost.restore && !self.boost.last.is_empty() {
            // the desktop and the power daemon have to be there first
            self.boost_profile(self.boost.last.clone(), Duration::from_secs(8), true);
        }
        if self.data["hud"]["on"] == true && self.data["hud"]["remember"].as_bool().unwrap_or(true) {
            self.show_hud();
        }
        if cx.shows_on_start("performance") {
            self.open_panel();
        }
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        if self.game_on {
            self.game_on = false;
            self.game_auto = false;
            self.services.send(Request::GameMode(false));
            let saved = self.data["game_saved"].clone();
            let (done, wait) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                lum_perf::game::restore(&saved);
                let _ = done.send(());
            });
            // it asks the desktop, which can take its time: when it is not done by then, what is saved stays and the
            // next start puts it back once more
            if wait.recv_timeout(Duration::from_secs(2)).is_ok() {
                self.data["game_saved"] = Value::Null;
                self.save();
            }
            self.put_back_priorities();
        }
        self.writer.flush();
        self.panel.close();
        self.hud_on = false;
        self.running = false;
        self.wanted = None;
        self.perf.want("performance", None, None);
        self.icons.clear();
        self.dialog = None;
        self.boost_asked = false;
        self.startup_asked = false;
        self.alerts = Alerts::default();
        self.rules = Rules::default();
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.remembers = cx.settings.get_bool("performance.remember_page", true);
        self.panel.opacity = cx.settings.get_f64("performance.bg_opacity").unwrap_or(0.95) as f32;
        self.boost.restore = cx.settings.get_bool("performance.boost_restore", false);
        // whether the graphics card may be read decides what Boost lists
        self.boost_asked = false;
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("toggle", "Performance (CPU, GPU, VRAM, processes, boost)", || Cmd::Toggle),
            self.inbox.action("processes", "Performance: processes", || Cmd::Open("processes")),
            self.inbox.action("game", "Game mode on / off", || Cmd::ToggleGame),
            self.inbox.action("hud", "Gaming HUD on / off", || Cmd::ToggleHud),
            self.inbox.action("boost", "Performance: boost settings", || Cmd::Open("boost")),
        ]
    }
}

impl UiModule for PerformanceModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "hotkey", id: "toggle", label: "performance" },
            Bind { setting: "game_hotkey", id: "game", label: "game mode" },
            Bind { setting: "hud_hotkey", id: "hud", label: "gaming HUD" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        match id {
            "toggle" => self.inbox.push(Cmd::Toggle),
            "game" => self.inbox.push(Cmd::ToggleGame),
            "hud" => self.inbox.push(Cmd::ToggleHud),
            _ => {}
        }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("performance")
    }

    fn reset_page(&mut self) {
        self.page_view = self.view();
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![
            ("toggle".into(), "Performance".into()),
            ("game".into(), "Game mode on / off".into()),
            ("hud".into(), "Gaming HUD".into()),
        ]
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        self.take_commands();
        if !self.running {
            return;
        }
        self.take_sample();
        self.refresh_wants(crate::window::root_pass(cx.ctx));
        let now = Instant::now();
        for act in self.boost.settled(now) {
            self.handle_boost(act);
        }
        if let Some(wait) = self.boost.next_settle(now) {
            cx.ctx.request_repaint_after(wait);
        }
        self.show_dialog(cx.ctx);
        if self.panel.is_open() {
            let tokens = cx.tokens.clone();
            let mut panel = self.panel.clone();
            panel.show(cx.ctx, |ui| {
                let rect = ui.max_rect();
                self.body(ui, rect, false, &tokens);
            });
            self.panel = panel;
        }
        if self.hud_on {
            let hud = &self.data["hud"];
            let mut lines = match &self.last {
                Some(s) => hud::lines(s, hud, &cx.tokens),
                None => hud::waiting(),
            };
            if let Some(s) = self.last.as_ref().filter(|_| hud["graphs"].as_bool().unwrap_or(false)) {
                for line in &mut lines {
                    if let Some(series) = hud::series_of(line.key, s) {
                        line.graph = self.history.series(&series, 60.0, hud::GRAPH_POINTS);
                    }
                }
            }
            hud::show(cx.ctx, &lines, hud, &cx.tokens, self.hud_screen.as_deref());
        }
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        self.take_commands();
        if !self.running {
            return PageFrame::default();
        }
        self.page_pass = crate::window::root_pass(cx.ctx);
        self.take_sample();
        self.refresh_wants(self.page_pass);
        let tokens = cx.tokens.clone();
        self.body(ui, rect, true, &tokens);
        self.show_dialog(cx.ctx);
        let typing = cx.ctx.egui_wants_keyboard_input();
        PageFrame { busy: typing || self.dialog.is_some() || self.page_view.overview.editor.is_some() }
    }
}
