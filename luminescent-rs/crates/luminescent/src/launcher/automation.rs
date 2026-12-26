//! The automation engine inside the app: started with `data/automation.json`, Settings → Automation as its
//! `Config`, the event bus for the event triggers, and a `Host` that hands what nodes ask for to the main thread.
//! What waits on the system (speech, volume, power, the clipboard) goes to a short thread of its own, which
//! answers the node through the engine's handle.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lum_automation::{
    Answer, Automation, Config, Engine, Handle, Host, Level, Out, Playing, Reply, SystemClock,
};
use lum_core::module::Notifier;
use lum_platform::{clipboard, control, hotkeys, runner, sounds};
use lum_ui::Request;
use lum_ui::dialog::{AskDialog, DialogWindow, Icon, Outcome};
use serde_json::json;

use super::{App, AppMsg, Mailbox};

/// How long a "the internet is there" answer is trusted (the trigger's help says every 10 seconds).
const ONLINE_EVERY: Duration = Duration::from_secs(10);

/// The threshold trigger reads every two seconds; its lease on the sampler outlives a round or two, so the
/// sampler stops soon after the last threshold trigger does.
const LEVELS_LEASE: Duration = Duration::from_secs(6);

/// The engine's way into the app and the desktop. `send` only posts to the main thread; the readings run on the
/// engine's worker threads, never the UI thread.
pub(super) struct AppHost {
    mailbox: Mailbox,
    idle: Mutex<lum_platform::system::IdleClock>,
    perf: lum_perf::Perf,
    online: Mutex<(Option<bool>, Option<Instant>)>,
    keep_awake: Arc<AtomicBool>,
    idle_respects_inhibit: Arc<AtomicBool>,
    /// Settings → Dashboard & Scripts → Terminal, for commands shown in a terminal.
    terminal: Arc<Mutex<String>>,
    /// Asked for what plays, once something wants to know.
    player: Mutex<Option<lum_audio::media::NowPlaying>>,
    /// How many triggers want Hyprland's events, and how many other programs' notifications.
    wants_desktop: Arc<AtomicUsize>,
    wants_notices: Arc<AtomicUsize>,
    notice_round: Arc<AtomicUsize>,
}

impl Host for AppHost {
    fn send(&self, out: Out) {
        self.mailbox.send(AppMsg::Automation(out));
    }

    fn clipboard_text(&self) -> String {
        clipboard::text().unwrap_or_default()
    }

    fn shell_command(&self, shell: &str, line: &str) -> std::process::Command {
        control::shell_command(shell, line)
    }

    fn run_in_terminal(
        &self,
        cwd: &Path,
        lines: &[String],
        shell: &str,
        stop_on_error: bool,
        marker: &Path,
    ) -> Result<std::path::PathBuf, String> {
        let terminal = self.terminal.lock().map(|t| t.clone()).unwrap_or_default();
        control::script_in_terminal(cwd, lines, shell, stop_on_error, marker, "", &terminal)
    }

    fn trash(&self, path: &Path) -> Result<(), String> {
        lum_platform::trash::move_to_trash(path)
    }

    fn close_program(&self, name: &str, force: bool) -> bool {
        control::close_program(name, force)
    }

    fn process_names(&self) -> std::collections::BTreeSet<String> {
        lum_platform::system::process_names()
    }

    fn idle_seconds(&self) -> f64 {
        self.idle
            .lock()
            .map(|mut c| {
                c.respect_inhibitors = self.idle_respects_inhibit.load(Ordering::Relaxed);
                c.seconds()
            })
            .unwrap_or(0.0)
    }

    fn focused_window(&self) -> (String, String) {
        control::focused_window()
    }

    fn online(&self) -> Option<bool> {
        let mut known = self.online.lock().ok()?;
        if known.1.is_none_or(|at| at.elapsed() >= ONLINE_EVERY) {
            *known = (Some(control::online()), Some(Instant::now()));
        }
        known.0
    }

    fn level(&self, metric: &str) -> Level {
        self.perf.lease("automation", lum_perf::Want::every(2.0), LEVELS_LEASE);
        let Some(s) = self.perf.fresh(Duration::from_secs(3), Duration::from_millis(2500)) else {
            return Level::Missing;
        };
        let read = match metric {
            "cpu" => Some(s.cpu.usage),
            "ram" => Some(s.mem.percent),
            "battery" => s.battery.map(|b| b.percent),
            "cpu_temp" => s.cpu.temp,
            "gpu" => s.main_gpu().and_then(|g| g.load),
            "gpu_temp" => s.main_gpu().and_then(|g| g.temp),
            _ => None,
        };
        read.map_or(Level::Missing, Level::Value)
    }

    fn keep_awake_on(&self) -> bool {
        self.keep_awake.load(Ordering::Relaxed)
    }

    fn volume(&self) -> Option<(f64, bool)> {
        control::volume()
    }

    fn now_playing(&self) -> Option<Playing> {
        let mut player = self.player.lock().ok()?;
        let p = player.get_or_insert_default().ask()?;
        Some(Playing {
            player: p.name.clone(),
            title: p.title.clone(),
            artist: p.artist.clone(),
            playing: p.status == "Playing",
        })
    }

    fn usb_devices(&self) -> std::collections::BTreeSet<String> {
        lum_platform::devices::usb()
    }

    fn screen_locked(&self) -> Option<bool> {
        lum_platform::power::screen_locked()
    }

    fn listen(&self, type_id: &str, on: bool) {
        let count = if type_id == "notice" { &self.wants_notices } else { &self.wants_desktop };
        let before = if on {
            count.fetch_add(1, Ordering::SeqCst)
        } else {
            count.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).unwrap_or(0)
        };
        if type_id != "notice" {
            lum_platform::desktop::listen_for(count.load(Ordering::SeqCst) > 0);
        } else if on && before == 0 {
            let (wanted, mailbox) = (count.clone(), self.mailbox.clone());
            // one that is stopping and starts again would hear everything twice
            let round = self.notice_round.fetch_add(1, Ordering::SeqCst) + 1;
            let rounds = self.notice_round.clone();
            let still = move || wanted.load(Ordering::SeqCst) > 0 && rounds.load(Ordering::SeqCst) == round;
            lum_platform::heard::listen(still, move |heard| {
                let values = [("app", heard.app), ("title", heard.title), ("text", heard.text)];
                let values = values.into_iter().map(|(k, v)| (k.to_owned(), json!(v))).collect();
                let news =
                    lum_platform::desktop::DesktopEvent::News { what: "notice", port: "arrived", values };
                mailbox.send(AppMsg::Desktop(news));
            });
        }
    }

    fn missing(&self, type_id: &str) -> Option<String> {
        let lacks = |program: &str| lum_platform::terminal::which(program).is_none();
        match type_id {
            "cael_drawer" | "cael_scheme" if lacks("caelestia") => Some("needs Caelestia".to_owned()),
            "sound_output" if lacks("pactl") => Some("needs pactl".to_owned()),
            id if id.starts_with("hypr_") && !lum_platform::desktop::is_hyprland() => {
                Some("needs Hyprland".to_owned())
            }
            _ => None,
        }
    }
}

const CLOSE_ALL: &str = "Close all from this workspace";

/// A box an automation put up, and where its answer goes.
pub(super) struct AutoDialog {
    reply: Reply,
    kind: DialogKind,
    window: DialogWindow,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DialogKind {
    Message,
    Ask,
    Confirm,
}

/// Settings → Automation, as the engine reads it. Safe mode pauses every automation.
pub(super) fn config(settings: &lum_core::settings::Settings, safe_mode: bool) -> Config {
    Config {
        enabled: settings.get_bool("automation.enabled", true) && !safe_mode,
        max_rate: settings.get_f64("automation.max_rate").unwrap_or(200.0).max(1.0) as u32,
        shell: settings.get_str("automation.shell").unwrap_or(control::default_shell()).to_owned(),
        delete_to_bin: settings.get_bool("automation.delete_to_bin", true),
        escape_json: settings.get_bool("automation.escape_json", true),
        notify_failures: settings.get_bool("automation.notify_failures", true),
        history: settings.get_bool("automation.history", true),
        command_timeout: settings.get_f64("automation.command_timeout").unwrap_or(0.0).max(0.0) as u64,
    }
}

fn done_if(ok: bool, why: &str) -> Answer {
    if ok { Answer::Done(String::new()) } else { Answer::Failed(why.to_owned()) }
}

impl App {
    /// Starts the engine on its thread. With no workspace on, it sleeps until something changes.
    pub(super) fn start_automation(&mut self, mailbox: Mailbox) {
        let path = self.paths.data_file("automation.json");
        let saved = lum_core::store::load_json(&path);
        self.follow_idle_setting();
        *self.auto_terminal.lock().unwrap_or_else(|e| e.into_inner()) =
            self.settings.get_str("dashboard.terminal").unwrap_or_default().to_owned();
        let host = Arc::new(AppHost {
            mailbox,
            idle: Mutex::new(lum_platform::system::IdleClock::new()),
            idle_respects_inhibit: self.auto_idle_respects.clone(),
            perf: self.perf.clone(),
            online: Mutex::new((None, None)),
            keep_awake: self.auto_keep_awake.clone(),
            terminal: self.auto_terminal.clone(),
            player: Mutex::default(),
            wants_desktop: Arc::default(),
            wants_notices: Arc::default(),
            notice_round: Arc::default(),
        });
        let config = config(&self.settings, self.safe_mode);
        let engine = Engine::new(saved, Arc::new(SystemClock::default()), host, config);
        let waker = self.waker.clone();
        let events = self.events.subscribe();
        let auto = Automation::start_with_events(engine, path, move || waker.wake(), events);
        self.automation_ui.set_engine(auto.handle());
        self.automation = Some(auto);
    }

    /// Every dashboard item that runs something: id and where it is.
    pub(super) fn item_choices(&self) -> Vec<(String, String)> {
        let several = self.dashboard.board_count() > 1;
        let mut items = Vec::new();
        for board in self.dashboard.boards() {
            for tab in board.tabs() {
                for item in tab.items().filter(|i| matches!(i.kind(), "item" | "group")) {
                    let head = if several { format!("{} › ", board.name()) } else { String::new() };
                    items.push((item.id().to_owned(), format!("{head}{} › {}", tab.title(), item.name())));
                }
            }
        }
        items
    }

    /// The lists the page's choice fields show that only the app knows, by the Python function's name.
    pub(super) fn automation_choices(
        &self,
    ) -> std::collections::HashMap<&'static str, Vec<(String, String)>> {
        let mut out = std::collections::HashMap::new();
        let actions = self
            .actions
            .all()
            .iter()
            .map(|r| {
                let title = self.host.title(&r.owner).unwrap_or(&r.owner);
                (r.full_id(), format!("{title}: {}", r.action.label))
            })
            .collect();
        out.insert("_lum_actions", actions);
        out.insert(
            "_pages",
            lum_ui::overlay::pages::all_pages().map(|(k, t)| ((*k).to_owned(), (*t).to_owned())).collect(),
        );
        out.insert("_items", self.item_choices());
        out.insert(
            "_boards",
            self.dashboard.boards().map(|b| (b.id().to_owned(), b.name().to_owned())).collect(),
        );
        let mut themes = vec![
            ("next".to_owned(), "The next theme".to_owned()),
            ("previous".to_owned(), "The previous theme".to_owned()),
        ];
        themes.extend(self.themes.themes().iter().map(|t| (t.id().to_owned(), t.name().to_owned())));
        out.insert("_themes", themes);
        out.insert("_notes", self.host.running_refs().flat_map(|m| m.note_choices()).collect());
        out
    }

    /// What the Automation page asked for after a frame.
    pub(super) fn automation_page_out(&mut self) {
        if self.overlay.current() != "automation" {
            self.automation_ui.hidden();
        }
        let out = self.automation_ui.take_out();
        if let Some(text) = out.copy {
            self.services.copy("Automation", text);
        }
        if let Some(recent) = out.recent {
            self.settings.set("automation.recent_nodes", serde_json::json!(recent));
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not store the nodes used last: {e}");
            }
        }
        if out.hint_used {
            self.hint_used("automation");
        }
        if out.start && self.automation.is_none() {
            self.start_automation(self.mailbox.clone());
        }
        if let Some(on) = out.suspend_keys {
            self.hotkeys.set_suspended(on);
        }
        if out.resume {
            self.toggle_automation_pause();
        }
        if let Some((name, file)) = out.export {
            let request = lum_platform::dialogs::Request::new("Export workspace")
                .folder(std::env::home_dir())
                .file_name(&format!("{name}.lumflow"))
                .filter("Luminescent automation", &["lumflow"])
                .filter("JSON", &["json"]);
            let mailbox = self.mailbox.clone();
            lum_platform::dialogs::save_file(request, move |path| {
                let Some(path) = path else { return };
                // on the dialog's own thread: the file is small, but the UI never waits on the disk
                let text = lum_core::pyjson::to_string(&file, lum_core::pyjson::Style::indented(2));
                if let Err(e) = lum_core::store::save_text(&path, &text) {
                    let text = e.to_string();
                    mailbox.send(AppMsg::Automation(Out::Notify { title: "Export".into(), text, ms: 6000 }));
                }
            });
        }
        if out.import {
            let request = lum_platform::dialogs::Request::new("Import workspace")
                .folder(std::env::home_dir())
                .filter("Luminescent automation", &["lumflow", "json"])
                .filter("All files", &["*"]);
            let mailbox = self.mailbox.clone();
            lum_platform::dialogs::open_file(request, move |path| {
                let Some(path) = path else { return };
                let read = std::fs::read_to_string(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()));
                mailbox.send(AppMsg::AutomationImport(read));
            });
        }
        if let Some(browse) = out.browse {
            let mailbox = self.mailbox.clone();
            let start = std::path::PathBuf::from(runner::expand(&browse.start));
            let folder =
                if start.is_dir() { Some(start) } else { start.parent().map(std::path::Path::to_path_buf) };
            let request = lum_platform::dialogs::Request::new(&browse.title).folder(folder);
            let pick_folder = browse.folder;
            let done = move |path| mailbox.send(AppMsg::AutomationFile(browse, path));
            if pick_folder {
                lum_platform::dialogs::pick_folder(request, done);
            } else {
                lum_platform::dialogs::open_file(request, done);
            }
        }
    }

    pub fn automation(&self) -> Option<&Automation> {
        self.automation.as_ref()
    }

    /// Settings were saved: the engine follows (pause, the safety stop, the shell) and the keys are registered
    /// again.
    pub(super) fn automation_settings(&mut self) {
        *self.auto_terminal.lock().unwrap_or_else(|e| e.into_inner()) =
            self.settings.get_str("dashboard.terminal").unwrap_or_default().to_owned();
        self.follow_idle_setting();
        let config = config(&self.settings, self.safe_mode);
        if let Some(auto) = &self.automation {
            auto.with(|e| {
                if *e.config() != config {
                    e.set_config(config);
                }
            });
        }
        self.register_automation_hotkeys();
    }

    fn follow_idle_setting(&self) {
        let on = self.settings.get_bool("automation.idle_respects_inhibit", true);
        self.auto_idle_respects.store(on, Ordering::Relaxed);
    }

    /// Pause all automations / Resume automations (palette, tray, the pause hotkey).
    pub(super) fn toggle_automation_pause(&mut self) {
        let paused = !self.settings.get_bool("automation.enabled", true);
        self.settings.set("automation.enabled", json!(paused));
        if let Err(e) = self.settings.save_quiet() {
            tracing::warn!("could not store the automation pause: {e}");
        }
        self.automation_settings();
        let text = if paused { "Automations running again." } else { "Automations paused." };
        self.notifier.notify("Automation", text, 2000);
        self.refresh_tray();
    }

    /// The pause hotkey and every running Hotkey trigger's key.
    pub(super) fn register_automation_hotkeys(&mut self) {
        self.hotkeys.unregister_all("automation");
        let combo = self.settings.get_str("automation.pause_hotkey").unwrap_or_default().to_owned();
        if !combo.is_empty()
            && let Err(e) = self.hotkeys.register(
                "automation",
                &combo,
                "pause",
                "pause automations",
                hotkeys::Options::default(),
            )
        {
            self.notifier.notify("Automation", &format!("Pause hotkey not registered: {e}"), 4000);
        }
        let Some(auto) = &self.automation else { return };
        let mut problems = Vec::new();
        let mut taken = std::collections::HashMap::new();
        if !combo.is_empty() {
            taken.insert(hotkeys::normalize(&combo), "Pause automations".to_owned());
        }
        for n in auto.read(|e| e.hotkey_nodes()) {
            let id = format!("{}/{}", n.workspace, n.node);
            let label = format!("automation {}", n.label);
            // the later one would take the key from the earlier without a word
            if let Some(by) = taken.get(&hotkeys::normalize(&n.combo)) {
                let status = format!("⚠ Also used by {by}");
                auto.with(|e| e.set_status(&n.workspace, &n.node, &status));
                continue;
            }
            taken.insert(hotkeys::normalize(&n.combo), n.label.clone());
            let status =
                match self.hotkeys.register("automation", &n.combo, &id, &label, hotkeys::Options::default())
                {
                    Ok(()) => String::new(),
                    Err(e) => {
                        problems.push(format!("{}: {e}", n.label));
                        format!("⚠ {e}")
                    }
                };
            auto.with(|e| e.set_status(&n.workspace, &n.node, &status));
        }
        if !problems.is_empty() {
            self.notifier.notify("Automation hotkeys", &problems.join("\n"), 4000);
        }
    }

    pub(super) fn automation_hotkey(&mut self, id: &str) {
        if id == "pause" {
            self.toggle_automation_pause();
        } else if let (Some((wid, nid)), Some(auto)) = (id.split_once('/'), &self.automation) {
            auto.with(|e| e.hotkey_pressed(wid, nid));
        }
    }

    /// Hyprland refused a key a moment after it was registered.
    pub(super) fn automation_key_refused(&mut self, combo: &str, reason: &str) {
        let pretty = hotkeys::pretty(combo, hotkeys::Os::current());
        self.notifier.notify("Automation hotkeys", &format!("{pretty}: {reason}"), 4000);
        let Some(auto) = &self.automation else { return };
        let normal = hotkeys::normalize(combo);
        for n in auto.read(|e| e.hotkey_nodes()) {
            if hotkeys::normalize(&n.combo) == normal {
                auto.with(|e| e.set_status(&n.workspace, &n.node, &format!("⚠ {reason}")));
            }
        }
    }

    pub(super) fn answer_node(&self, reply: &Reply, answer: Answer) {
        if let Some(auto) = &self.automation {
            auto.handle().answer(reply, answer);
        }
    }

    /// Something for a worker thread that answers the node when it is done.
    pub(super) fn answer_later(&self, reply: Reply, work: impl FnOnce() -> Answer + Send + 'static) {
        let Some(handle) = self.automation.as_ref().map(Automation::handle) else { return };
        let spawned = std::thread::Builder::new().name("automation-ask".into()).spawn(move || {
            let answer = work();
            Handle::answer(&handle, &reply, answer);
        });
        if let Err(e) = spawned {
            tracing::warn!("automation: could not start a thread: {e}");
        }
    }

    /// Does what a node asked for.
    pub(super) fn automation_out(&mut self, out: Out) {
        match out {
            Out::Notify { title, text, ms } => self.notifier.notify(&title, &text, ms),
            Out::Card { title, text, ms } => {
                tracing::info!("card: {title} - {text}");
                // a card, whatever the notification style is
                if !self.notifier.keep(&title, &text, false) && self.notifier.running {
                    self.notifier.card(&title, &text, ms, Vec::new());
                }
            }
            Out::Toast { title, text, ms } => self.notifier.toast(&title, &text, ms),
            Out::Alert { title, text, level, seconds, sound, reply } => {
                if !sound.is_empty() && sound != "none" {
                    sounds::play(&sound, "", 1.0);
                }
                if let Some(reply) = reply {
                    self.drop_auto_alerts(&reply.workspace, &reply.node);
                    self.alert(&title, &text, &level, seconds);
                    self.auto_alerts.push((title, reply));
                } else {
                    self.alert(&title, &text, &level, seconds);
                }
            }
            Out::Message { title, text, reply } => {
                let dialog = AskDialog::message(
                    egui::Id::unique(("auto-msg", &reply)),
                    &title,
                    &text,
                    Icon::Information,
                );
                self.auto_dialog(reply, DialogKind::Message, dialog);
            }
            Out::Ask { title, question, default, reply } => {
                let dialog =
                    AskDialog::ask_text(egui::Id::unique(("auto-ask", &reply)), &title, &question, &default);
                self.auto_dialog(reply, DialogKind::Ask, dialog);
            }
            Out::Confirm { title, text, yes, reply } => {
                let dialog = AskDialog::confirm(
                    egui::Id::unique(("auto-yes", &reply)),
                    &title,
                    &text,
                    &yes,
                    "Cancel",
                    true,
                );
                self.auto_dialog(reply, DialogKind::Confirm, dialog);
            }
            Out::Failed { node, workspace, why } => {
                tracing::warn!("automation: {workspace}: {node}: {why}");
                self.notifier.notify(
                    &format!("{node} did not work"),
                    &format!("{why}\nIn {workspace}."),
                    8000,
                );
            }
            Out::RunAction { id, reply } => {
                let answer = match self.run_action(&id).strip_prefix("error: ") {
                    Some(e) => Answer::Failed(e.to_owned()),
                    None => Answer::Done(String::new()),
                };
                self.answer_node(&reply, answer);
            }
            Out::Overlay { mode, page } => match mode.as_str() {
                "close" => self.hide_overlay(),
                "toggle" if self.overlay.is_open() => self.hide_overlay(),
                _ => self.open_overlay(&page),
            },
            Out::Theme { id, reply } => {
                let there = matches!(id.as_str(), "next" | "previous") || self.themes.get(&id).is_some();
                match id.as_str() {
                    "next" => self.next_theme(1),
                    "previous" => self.next_theme(-1),
                    _ => self.apply_theme(&id),
                }
                self.answer_node(&reply, done_if(there, "that theme is gone"));
            }
            Out::RunItem { id, reply } => {
                let answer = match self.try_dashboard_item(&id, None) {
                    Ok(()) => Answer::Done(String::new()),
                    Err((_, why)) => Answer::Failed(why),
                };
                self.answer_node(&reply, answer);
            }
            Out::SwitchBoard { id, reply } => {
                let there = self.dashboard.boards().any(|b| b.id() == id);
                if self.dashboard.switch_board(&id) {
                    let name = self.dashboard.active_board().name().to_owned();
                    self.emit("dashboard.switched", &name);
                    self.waker.wake();
                }
                self.answer_node(&reply, done_if(there, "that dashboard is gone"));
            }
            Out::StartTimer { ms, label, reply } => {
                let mut started = false;
                self.host.each_running("starting a timer", |m| started |= m.start_timer(ms, &label));
                let answer = if started {
                    Answer::Done(label)
                } else {
                    Answer::Failed("the Timer module is off".into())
                };
                self.answer_node(&reply, answer);
            }
            Out::OpenNote { id, reply } => {
                let mut shown = false;
                self.host.each_running("opening a note", |m| shown |= m.show_note(&id));
                let answer =
                    if shown { Answer::Done(id) } else { Answer::Failed("the Notes module is off".into()) };
                self.answer_node(&reply, answer);
            }
            Out::Open { target, args, name, outside, reply } => {
                let answer = match self.open_for_automation(&target, &args, &name, outside) {
                    Ok(()) => Answer::Done(target),
                    Err(e) => Answer::Failed(e),
                };
                self.answer_node(&reply, answer);
            }
            Out::Emit { name, text } => self.emit(&name, &text),
            Out::Sound { kind, file } => sounds::play(&kind, &file, 1.0),
            Out::Speak { text, reply } => self.answer_later(reply, move || match control::say(&text) {
                Ok(()) => Answer::Done(String::new()),
                Err(e) => Answer::Failed(e),
            }),
            Out::Wallpaper { path, reply } => self.automation_wallpaper(path, reply),
            Out::TypeText { text, reply } => {
                let services = self.services.clone();
                self.answer_later(reply, move || match control::type_text(&text) {
                    Ok(true) => Answer::Done(String::new()),
                    // nothing here can type: paste it instead
                    Ok(false) => {
                        if let Err(e) = clipboard::set_text(&text) {
                            return Answer::Failed(format!("could not copy the text to type: {e}"));
                        }
                        std::thread::sleep(Duration::from_millis(120));
                        services.send(Request::SendKeys { combo: "ctrl+v".into(), release_modifiers: false });
                        // the window needs a moment to take it in
                        std::thread::sleep(Duration::from_millis(120));
                        Answer::Done(String::new())
                    }
                    Err(e) => Answer::Failed(e),
                });
            }
            Out::PressKeys(combo) => self.hotkeys.send(&combo),
            Out::SetClipboard { text, reply } => {
                self.answer_later(reply, move || match clipboard::set_text(&text) {
                    Ok(()) => Answer::Done(String::new()),
                    Err(e) => Answer::Failed(format!("could not copy: {e}")),
                });
            }
            Out::Dismiss { workspace, node } => {
                self.auto_dialogs.retain(|d| d.reply.workspace != workspace || d.reply.node != node);
                self.drop_auto_alerts(&workspace, &node);
                self.waker.wake();
            }
            Out::KeepAwake { on, why, reply } => {
                let answer = match &mut self.keep_awake {
                    Some(k) => {
                        let want = on.unwrap_or(!k.is_on());
                        k.set(want, &why);
                        Answer::Done(if want { "keeping awake" } else { "off" }.into())
                    }
                    None => Answer::Failed("keep awake needs the desktop".into()),
                };
                self.answer_node(&reply, answer);
            }
            Out::Volume { mode, amount, reply } => {
                self.answer_later(reply, move || match control::set_volume(&mode, amount) {
                    Err(e) => Answer::Failed(e),
                    Ok(()) => Answer::Done(match control::volume() {
                        Some((v, muted)) => format!("{v:.0} %{}", if muted { " (muted)" } else { "" }),
                        None => String::new(),
                    }),
                })
            }
            Out::Desk { what, fields, reply } => self.do_on_desktop(&what, fields, reply),
            Out::Power { action, reply } => self.answer_later(reply, move || match control::power(&action) {
                Ok(()) => Answer::Done(String::new()),
                Err(e) => Answer::Failed(e),
            }),
            Out::HotkeysChanged => self.register_automation_hotkeys(),
            Out::WorkspacesChanged => self.refresh_tray(),
        }
    }

    /// The desktop's own actions: windows, players, Caelestia, the sound.
    fn do_on_desktop(
        &mut self,
        what: &str,
        fields: serde_json::Map<String, serde_json::Value>,
        reply: Reply,
    ) {
        let text = |key: &str| {
            fields.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().trim().to_owned()
        };
        // these are the modules' own actions
        let action = match what {
            "screen_light" => Some(format!("syscontrol:{}", text("action"))),
            "screenshot" => Some(format!("screenshot:{}", text("what"))),
            _ => None,
        };
        if let Some(action) = action {
            let answer = match self.run_action(&action).strip_prefix("error: ") {
                Some(e) => Answer::Failed(e.to_owned()),
                None => Answer::Done(String::new()),
            };
            return self.answer_node(&reply, answer);
        }
        let answer = |done: Result<String, String>| done.map_or_else(Answer::Failed, Answer::Done);
        let nothing = |done: Result<(), String>| done.map(|()| String::new());
        match what {
            "media_control" => {
                let to = match text("action").as_str() {
                    "next" => lum_audio::media::Control::Next,
                    "previous" => lum_audio::media::Control::Previous,
                    _ => lum_audio::media::Control::PlayPause,
                };
                self.answer_later(reply, move || {
                    answer(nothing(lum_audio::media::NowPlaying::default().control(to)))
                });
            }
            "sound_output" => {
                let name = text("name");
                self.answer_later(reply, move || answer(lum_platform::devices::switch_output(&name)));
            }
            "cael_drawer" => {
                let drawer = text("drawer");
                self.answer_later(reply, move || {
                    use lum_desktop::caelestia::shell;
                    let tool = shell::TOOLS.iter().find(|t| t.id == drawer);
                    let done = tool.ok_or_else(|| format!("{drawer} is not a part of Caelestia"));
                    answer(nothing(done.and_then(|t| shell::run(&lum_desktop::Tools::system(), t))))
                });
            }
            "cael_scheme" => {
                let [name, flavour, mode, variant] = ["name", "flavour", "mode", "variant"].map(text);
                self.answer_later(reply, move || {
                    let tools = lum_desktop::Tools::system();
                    let done =
                        lum_desktop::caelestia::shell::set_scheme(&tools, &name, &flavour, &mode, &variant);
                    answer(nothing(done))
                });
            }
            _ => {
                let what = what.to_owned();
                self.answer_later(reply, move || answer(nothing(lum_platform::desktop::act(&what, &fields))));
            }
        }
    }

    /// What Hyprland said goes to the triggers that wait for it.
    pub(super) fn automation_news(&self, event: &lum_platform::desktop::DesktopEvent) {
        use lum_platform::desktop::DesktopEvent;
        let Some(auto) = &self.automation else { return };
        match event {
            DesktopEvent::News { what, port, values } => auto.with(|e| e.news(what, port, values)),
            DesktopEvent::Focused { app, title } => auto.with(|e| e.window_focused(app, title)),
            _ => {}
        }
    }

    /// The monitors that show a full-screen window changed from `before` to what they are now.
    pub(super) fn automation_fullscreen(&self, before: &[String]) {
        let Some(auto) = &self.automation else { return };
        let now = &self.fullscreen;
        let gone = before.iter().filter(|m| !now.contains(m)).map(|m| ("normal", m));
        let come = now.iter().filter(|m| !before.contains(m)).map(|m| ("full", m));
        for (port, monitor) in gone.chain(come) {
            let values = serde_json::Map::from_iter([("monitor".to_owned(), json!(monitor))]);
            auto.with(|e| e.news("hypr_fullscreen", port, &values));
        }
    }

    /// Open a program, file or URL: started as a dashboard item would be, with the Dashboard's settings.
    fn open_for_automation(&self, target: &str, args: &str, name: &str, outside: bool) -> Result<(), String> {
        let options = runner::Options {
            use_terminal: self.settings.get_bool("dashboard.use_terminal", true),
            keep_open: self.settings.get_bool("dashboard.keep_open", true),
            python: self.settings.get_str("dashboard.python_path").unwrap_or_default().to_owned(),
            terminal: String::new(),
            preferred_terminal: self.settings.get_str("dashboard.terminal").unwrap_or_default().to_owned(),
            cwd: String::new(),
            admin: false,
            no_shell: outside,
        };
        runner::launch(target, args, name, &options, &self.paths.data_file("command_log.txt")).map(|_| ())
    }

    fn auto_dialog(&mut self, reply: Reply, kind: DialogKind, dialog: AskDialog) {
        if !self.notifier.running {
            // no windows to ask in: a message counts as read, a question as not answered
            let answer =
                if kind == DialogKind::Message { Answer::Done(String::new()) } else { Answer::Cancelled };
            self.answer_node(&reply, answer);
            return;
        }
        // one box for each node: a flow that runs every second put up a new one every second
        let same = |d: &&mut AutoDialog| {
            d.kind == kind && d.reply.workspace == reply.workspace && d.reply.node == reply.node
        };
        if let Some(open) = self.auto_dialogs.iter_mut().find(same) {
            open.window.dialog.replace(dialog);
            open.reply = reply;
            self.waker.wake();
            return;
        }
        let screens = lum_ui::window::screens();
        let screen = lum_ui::window::cursor_screen(&screens)
            .or((!screens.is_empty()).then_some(0))
            .map(|i| screens[i].clone());
        self.auto_dialogs.push(AutoDialog { reply, kind, window: DialogWindow::new(dialog, screen) });
        self.waker.wake();
    }

    /// The boxes automations put up, drawn with the other messages.
    pub(super) fn show_automation_dialogs(&mut self, ctx: &egui::Context) {
        let mut answered = Vec::new();
        let mut close_all = None;
        let from: Vec<String> = self.auto_dialogs.iter().map(|d| d.reply.workspace.clone()).collect();
        for (i, d) in self.auto_dialogs.iter_mut().enumerate() {
            let several = from.iter().filter(|w| **w == d.reply.workspace).count() > 1;
            d.window.dialog.set_also(several.then_some(CLOSE_ALL));
            let answer = match d.window.show(ctx) {
                Outcome::Open => continue,
                Outcome::Accepted(label) if label == CLOSE_ALL => {
                    close_all = Some(d.reply.workspace.clone());
                    continue;
                }
                Outcome::Accepted(_) if d.kind == DialogKind::Ask => {
                    Answer::Done(d.window.dialog.text().to_owned())
                }
                Outcome::Accepted(_) => Answer::Done(String::new()),
                // closing a message box is all it asks for
                Outcome::Cancelled if d.kind == DialogKind::Message => Answer::Done(String::new()),
                Outcome::Cancelled => Answer::Cancelled,
            };
            answered.push((i, answer));
        }
        for (i, answer) in answered.into_iter().rev() {
            let d = self.auto_dialogs.remove(i);
            self.answer_node(&d.reply, answer);
        }
        if let Some(wid) = close_all {
            let (gone, kept): (Vec<_>, Vec<_>) =
                std::mem::take(&mut self.auto_dialogs).into_iter().partition(|d| d.reply.workspace == wid);
            self.auto_dialogs = kept;
            for d in gone {
                let read = d.kind == DialogKind::Message;
                let answer = if read { Answer::Done(String::new()) } else { Answer::Cancelled };
                self.answer_node(&d.reply, answer);
            }
        }
    }

    /// The warnings a node put up go, and nobody answers for them.
    fn drop_auto_alerts(&mut self, workspace: &str, node: &str) {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.auto_alerts)
            .into_iter()
            .partition(|(_, r)| r.workspace == workspace && r.node == node);
        self.auto_alerts = kept;
        for (title, _) in gone {
            // another node may have put the same one up
            if !self.auto_alerts.iter().any(|(t, _)| *t == title) {
                self.alerts.dismiss(&title);
            }
        }
    }

    /// A warning closed: the nodes that put one up with this title carry on.
    pub(super) fn automation_alert_closed(&mut self, title: &str) {
        let (done, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.auto_alerts).into_iter().partition(|(t, _)| t == title);
        self.auto_alerts = kept;
        for (_, reply) in done {
            self.answer_node(&reply, Answer::Done(String::new()));
        }
    }

    /// A `.lumflow` was read: it becomes a new workspace, switched off until you look at it.
    pub(super) fn automation_imported(&mut self, file: Result<serde_json::Value, String>) {
        let Some(auto) = &self.automation else { return };
        let wid = file.and_then(|f| {
            auto.with(|e| e.import_workspace(&f)).ok_or_else(|| "it holds no workspace".to_owned())
        });
        match wid {
            Ok(wid) => {
                let unknown = auto.read(|e| e.workspace(&wid).map_or(0, lum_automation::doc::unknown_nodes));
                self.automation_ui.show_workspace(&wid);
                let mut text = "Imported. It is switched off until you turn it on.".to_owned();
                if unknown > 0 {
                    text += &format!(" Nodes this version does not know: {unknown}. They do nothing here.");
                }
                self.notifier.notify("Automation", &text, 4000 + 3000 * u32::from(unknown > 0));
            }
            Err(e) => self.notifier.notify("Import", &format!("Could not read that file: {e}"), 6000),
        }
    }

    /// ▶ for every Button trigger, and Pause all automations / Resume automations.
    pub(super) fn automation_palette_entries(&self) -> Vec<lum_ui::palette::Entry> {
        use lum_ui::palette::Entry;
        let Some(auto) = &self.automation else { return Vec::new() };
        let (buttons, paused) = auto.read(|e| (e.buttons(), e.paused()));
        let mut out: Vec<Entry> = buttons
            .into_iter()
            .map(|b| {
                let off = if b.running { "" } else { " (off)" };
                let hint = format!("Automation · {}{off}", b.workspace_name);
                Entry::new(
                    format!("auto:{}/{}", b.workspace, b.node),
                    format!("▶ {}", b.label),
                    hint,
                    "automation",
                )
            })
            .collect();
        let label = if paused { "Resume automations" } else { "Pause all automations" };
        out.push(Entry::new("auto:pause", label, "Automation", "automation"));
        out
    }

    pub(super) fn run_automation_row(&mut self, what: &str) {
        if what == "pause" {
            self.toggle_automation_pause();
        } else if let (Some((wid, nid)), Some(auto)) = (what.split_once('/'), &self.automation) {
            auto.with(|e| e.run_node(wid, nid, ""));
        }
    }

    /// The tray's ⚡ Automation submenu: pause, the buttons, each workspace on or off, and the page.
    pub(super) fn automation_tray_menu(&self) -> lum_platform::tray::MenuItem {
        use lum_platform::tray::MenuItem;
        let (buttons, workspaces, paused) = self.automation.as_ref().map_or_else(Default::default, |auto| {
            auto.read(|e| {
                let workspaces: Vec<(String, String, bool)> = lum_automation::doc::workspaces(e.doc())
                    .iter()
                    .map(|w| {
                        let id = lum_automation::doc::str_of(w, "id").to_owned();
                        (id, lum_automation::doc::str_of(w, "name").to_owned(), w["enabled"] == true)
                    })
                    .collect();
                (e.buttons(), workspaces, e.paused())
            })
        });
        let label = if paused { "Resume automations" } else { "Pause all automations" };
        let mut items = vec![MenuItem::action("auto:pause", label)];
        if !buttons.is_empty() {
            items.push(MenuItem::Separator);
            for b in buttons {
                items.push(MenuItem::Action {
                    id: format!("auto:run:{}/{}", b.workspace, b.node),
                    text: format!("▶  {}   ({})", b.label, b.workspace_name),
                    enabled: b.running,
                });
            }
        }
        items.push(MenuItem::Separator);
        for (id, name, on) in workspaces {
            items.push(MenuItem::Check { id: format!("auto:ws:{id}"), text: name, checked: on });
        }
        items.push(MenuItem::Separator);
        items.push(MenuItem::action("auto:page", "Open the Automation page"));
        MenuItem::Sub { text: "⚡  Automation".into(), items }
    }

    pub(super) fn automation_tray(&mut self, what: &str) {
        if what == "pause" {
            self.toggle_automation_pause();
        } else if what == "page" {
            self.open_overlay("automation");
        } else if let Some(row) = what.strip_prefix("run:") {
            self.run_automation_row(row);
        } else if let (Some(wid), Some(auto)) = (what.strip_prefix("ws:"), &self.automation) {
            auto.with(|e| {
                let on = e.workspace(wid).is_some_and(|w| w["enabled"] == true);
                e.set_enabled(wid, !on);
            });
        }
    }

    pub(super) fn stop_automation(&mut self) {
        if let Some(mut auto) = self.automation.take() {
            auto.shutdown();
        }
    }
}
