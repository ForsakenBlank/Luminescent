//! Timers and stopwatches: as many floating panels as you like, kept in `timers.json` and brought back still
//! running after a restart, plus the overlay's Timers page that shows them as cards.

mod page;
mod view;

use std::time::{Duration, Instant};

use egui::{Rect, Ui, vec2};
use jiff::ZonedDateTime;
use lum_calc::timer::{Logged, Mode, TimerState, parse_entry, wall_seconds};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::pyjson::{self, Style};
use lum_core::settings::Settings;
use lum_core::store::{self, Writer};
use serde_json::Value;

use crate::overlay::PageFrame;
use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::tools::edit;
use crate::widgets::{IconButton, IconShape};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};
use view::{Act, CardProgress, Entry, Options, Progress, RUN_GREEN};

const SAVE_GEOMETRY_AFTER: Duration = Duration::from_millis(500);
/// The alarm of a timer that ran out comes again this often, and gives up after this long.
const ALARM_EVERY: Duration = Duration::from_secs(3);
const ALARM_FOR: Duration = Duration::from_secs(120);
/// How long the page offers to bring a closed timer back.
const OFFER_FOR: Duration = Duration::from_secs(12);

#[derive(Debug)]
enum Cmd {
    /// "ask": a new panel with a box for the time; false: a stopwatch ready to start.
    New {
        ask: bool,
    },
    ToggleEdit,
    Lap,
    /// An automation asked for a running timer (`ms` 0: a stopwatch).
    Start {
        ms: f64,
        label: String,
    },
    /// More minutes for the countdown started last.
    AddTime(i64),
    PauseAll,
    ResumeAll,
    /// Pause what runs, or start what that paused.
    PauseOrResume,
    /// The timer closed last comes back.
    Reopen,
    /// Whatever rings stops, the timers stay as they are.
    Silence,
}

/// The sound of a timer that ran out, until someone reacts.
#[derive(Debug)]
struct Alarm {
    panels: Vec<u64>,
    next: Instant,
    until: Instant,
}

#[derive(Debug)]
struct Closed {
    state: TimerState,
    geometry: [f32; 4],
    at: Instant,
}

#[derive(Debug)]
struct Panel {
    id: u64,
    state: TimerState,
    panel: FloatingPanel,
    entry: Option<Entry>,
}

impl Panel {
    /// "Timer", "Stopwatch", or "Timer  ·  DONE", with the label after it.
    fn retitle(&mut self) {
        let done = if self.state.finished { "  ·  DONE" } else { "" };
        self.panel.set_title(&format!("{}{done}", self.state.mode.title()), &self.state.label);
    }
}

#[derive(Debug, Default)]
struct PageState {
    typed: String,
    hint: String,
    /// The card whose time and label are being changed.
    editing: Option<(u64, Entry)>,
}

pub struct TimerModule {
    services: Services,
    inbox: Inbox<Cmd>,
    running: bool,
    panels: Vec<Panel>,
    next_id: u64,
    last_started: Option<u64>,
    edit: bool,
    writer: Writer,
    /// When a moved or resized panel is written to the file.
    geometry_due: Option<Instant>,
    page: PageState,
    /// `timer.count_sleep`, as it was when the module started: the two clocks do not mix.
    count_sleep: bool,
    alarm: Option<Alarm>,
    closed: Option<Closed>,
}

impl std::fmt::Debug for TimerModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimerModule").field("panels", &self.panels.len()).finish_non_exhaustive()
    }
}

fn finish_sound(settings: &Settings) {
    let kind = settings.get_str("timer.finish_sound").unwrap_or("alarm");
    let file = settings.get_str("timer.finish_sound_file").unwrap_or_default();
    lum_platform::sounds::play(kind, file, 1.0);
}

fn number(settings: &Settings, key: &str, default: f32) -> f32 {
    settings.get_f64(&format!("timer.{key}")).map_or(default, |v| v as f32)
}

impl TimerModule {
    pub fn new(services: &Services) -> TimerModule {
        TimerModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            running: false,
            panels: Vec::new(),
            next_id: 1,
            last_started: None,
            edit: false,
            writer: Writer::new("timers-save"),
            geometry_due: None,
            page: PageState::default(),
            count_sleep: true,
            alarm: None,
            closed: None,
        }
    }

    fn options(&self, settings: &Settings) -> Options {
        Options {
            now: self.now(),
            progress: Progress::from_setting(settings.get_str("timer.progress")),
            card: CardProgress::from_setting(settings.get_str("timer.card_progress")),
            add_buttons: settings.get_bool("timer.add_buttons", true),
            step: settings.get_i64("timer.add_step_minutes").unwrap_or(1).clamp(1, 60),
            compact: settings.get_bool("timer.compact", false),
        }
    }

    /// A new countdown, or a stopwatch for no time at all.
    fn made(ms: f64, label: &str, settings: &Settings) -> TimerState {
        if ms <= 0.0 {
            return TimerState::new(Mode::Stopwatch, 0, label);
        }
        let mut state = TimerState::new(Mode::Timer, ms as i64, label);
        state.repeat = settings.get_bool("timer.repeat_default", false);
        state
    }

    /// The clock the timers run on: it goes on while the computer sleeps, unless that is switched off.
    fn now(&self) -> Instant {
        if self.count_sleep { lum_platform::power::now() } else { Instant::now() }
    }

    fn path(&self) -> std::path::PathBuf {
        self.services.data_file("timers.json")
    }

    fn status_changed(&self) {
        self.services.send(Request::StatusChanged);
    }

    /// Writes every open panel that has a time (a panel still asking for one is not kept).
    fn save(&mut self) {
        self.geometry_due = None;
        let now = self.now();
        let wall = wall_seconds();
        let list: Vec<Value> = self
            .panels
            .iter()
            .filter(|p| !p.state.fresh)
            .map(|p| {
                let g = p.panel.geometry;
                p.state.to_json(
                    [g.x.round() as i64, g.y.round() as i64, g.w.round() as i64, g.h.round() as i64],
                    wall,
                    now,
                )
            })
            .collect();
        self.writer.save(&self.path(), pyjson::to_string(&Value::Array(list), Style::indented(2)));
    }

    fn add_panel(&mut self, state: TimerState, geometry: Option<[f32; 4]>, settings: &Settings) {
        let (w, h) = (number(settings, "default_width", 260.0), number(settings, "default_height", 160.0));
        let min = vec2(number(settings, "min_width", 180.0), number(settings, "min_height", 120.0));
        let g = match geometry {
            Some([x, y, w, h]) => Geometry { x, y, w, h },
            None => {
                let screen = edit::cursor_screen_rect()
                    .unwrap_or(Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(1280.0, 800.0)));
                let at = centred_on(vec2(w, h), screen);
                Geometry { x: at.x, y: at.y, w, h }
            }
        };
        let id = self.next_id;
        self.next_id += 1;
        let mut panel = FloatingPanel::new(&format!("timer-{id}"), state.mode.title(), g)
            .min_size(min)
            .drag_needs_edit_mode(false)
            .activate_on_show(state.fresh);
        panel.opacity = number(settings, "bg_opacity", 0.85);
        panel.set_title(state.mode.title(), &state.label);
        panel.edit_mode = self.edit;
        panel.open();
        let entry = state.fresh.then(Entry::open);
        if state.is_running() {
            self.last_started = Some(id);
        }
        self.panels.push(Panel { id, state, panel, entry });
    }

    fn restore(&mut self, settings: &Settings) {
        let saved = store::load_json(&self.path());
        let now = self.now();
        let wall = wall_seconds();
        for cfg in saved.as_ref().and_then(Value::as_array).into_iter().flatten() {
            let Some(cfg) = cfg.as_object() else { continue };
            let geometry = ["x", "y", "w", "h"].map(|k| cfg.get(k).and_then(Value::as_f64).map(|v| v as f32));
            let geometry = match geometry {
                [Some(x), Some(y), Some(w), Some(h)] => Some([x, y, w, h]),
                _ => None,
            };
            let mut state = TimerState::from_json(cfg, wall, now);
            state.fresh = false;
            self.add_panel(state, geometry, settings);
        }
    }

    fn new_timer(&mut self, ask: bool, settings: &Settings) {
        if ask && let Some(panel) = self.panels.iter_mut().find(|p| p.state.fresh) {
            // the hotkey again while one is waiting for a time
            panel.entry = Some(Entry::open());
            return;
        }
        let mut state = if ask { TimerState::asking() } else { TimerState::new(Mode::Stopwatch, 0, "") };
        state.repeat = ask && settings.get_bool("timer.repeat_default", false);
        self.add_panel(state, None, settings);
        self.save();
        self.status_changed();
    }

    /// The stopwatch started last, or else the newest running one.
    fn lap_target(&self) -> Option<usize> {
        let stopwatch = |p: &Panel| p.state.mode == Mode::Stopwatch;
        let last =
            self.last_started.and_then(|id| self.panels.iter().position(|p| p.id == id && stopwatch(p)));
        last.or_else(|| self.panels.iter().rposition(|p| stopwatch(p) && p.state.is_running()))
    }

    fn take_commands(&mut self, settings: &Settings) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::New { ask } => self.new_timer(ask, settings),
                Cmd::ToggleEdit => {
                    self.edit = !self.edit;
                    for p in &mut self.panels {
                        p.panel.edit_mode = self.edit;
                    }
                }
                Cmd::Lap => {
                    let now = self.now();
                    if let Some(i) = self.lap_target()
                        && self.panels[i].state.lap(now)
                    {
                        self.save();
                    }
                }
                Cmd::Start { ms, label } => {
                    self.add_panel(TimerModule::made(ms, &label, settings), None, settings);
                    let last = self.panels.len() - 1;
                    self.act(last, Act::PlayPause);
                    self.save();
                    self.status_changed();
                }
                Cmd::AddTime(minutes) => {
                    if let Some(i) = self.countdown_target() {
                        self.act(i, Act::Add(minutes));
                        self.panels[i].panel.open();
                        self.save();
                        self.status_changed();
                    }
                }
                Cmd::PauseAll => self.pause_all(),
                Cmd::ResumeAll => self.resume_all(),
                Cmd::PauseOrResume => {
                    if self.panels.iter().any(|p| p.state.is_running()) {
                        self.pause_all();
                    } else {
                        self.resume_all();
                    }
                }
                Cmd::Reopen => self.reopen(settings),
                Cmd::Silence => self.alarm = None,
            }
        }
    }

    /// The countdown started last, or else the newest one that runs or has just run out.
    fn countdown_target(&self) -> Option<usize> {
        let counts = |p: &Panel| p.state.mode == Mode::Timer && p.state.duration_ms > 0;
        let last = self.last_started.and_then(|id| self.panels.iter().position(|p| p.id == id && counts(p)));
        last.or_else(|| {
            self.panels.iter().rposition(|p| counts(p) && (p.state.is_running() || p.state.finished))
        })
    }

    fn pause_all(&mut self) {
        let now = self.now();
        let mut logged = Vec::new();
        for p in self.panels.iter_mut().filter(|p| p.state.is_running()) {
            logged.push((p.state.name(), p.state.play_pause(now)));
            p.state.held = true;
        }
        self.all_changed(logged);
    }

    /// Starts what [`TimerModule::pause_all`] paused, and nothing that was paused before.
    fn resume_all(&mut self) {
        let now = self.now();
        for p in self.panels.iter_mut().filter(|p| p.state.held) {
            p.state.play_pause(now);
        }
        self.all_changed(Vec::new());
    }

    fn all_changed(&mut self, logged: Vec<(String, Logged)>) {
        for (name, l) in logged {
            self.log(name, l);
        }
        self.save();
        self.status_changed();
    }

    /// The timer closed last, as if it had never gone: a running one ran on.
    fn reopen(&mut self, settings: &Settings) {
        let Some(closed) = self.closed.take() else { return };
        self.add_panel(closed.state, Some(closed.geometry), settings);
        self.save();
        self.status_changed();
    }

    /// Someone reacted to a timer: its alarm is over.
    fn silence(&mut self, id: u64) {
        if let Some(alarm) = &mut self.alarm {
            alarm.panels.retain(|p| *p != id);
        }
        self.alarm.take_if(|a| a.panels.is_empty());
    }

    /// The next round of the alarm, and when to look again.
    fn ring_on(&mut self, settings: &Settings, ctx: &egui::Context) {
        let now = Instant::now();
        self.alarm.take_if(|a| now >= a.until);
        let Some(alarm) = &mut self.alarm else { return };
        if now >= alarm.next {
            alarm.next = now + ALARM_EVERY;
            finish_sound(settings);
        }
        ctx.request_repaint_after(alarm.next.saturating_duration_since(now) + Duration::from_millis(10));
    }

    fn log(&self, name: String, logged: lum_calc::timer::Logged) {
        if let Some(secs) = logged.0 {
            self.services.send(Request::Activity { kind: "timer".into(), label: name, secs: Some(secs) });
        }
    }

    /// Does what a click on a timer asked for. Gives back whether anything changed that is kept or shown in
    /// the tray.
    fn act(&mut self, index: usize, act: Act) -> bool {
        let now = self.now();
        self.silence(self.panels[index].id);
        let p = &mut self.panels[index];
        let name = p.state.name();
        match act {
            Act::Add(minutes) => return p.state.add_ms(minutes * 60_000, now),
            Act::Restart => {
                let logged = p.state.restart(now);
                self.last_started = Some(p.id);
                self.log(name, logged);
            }
            Act::Dismiss => p.panel.close(),
            Act::Repeat(on) => p.state.repeat = on,
            Act::Compact(on) => p.state.compact = Some(on),
            Act::CopyLaps => {
                crate::tools::clip::copy(p.state.laps_text());
                return false;
            }
            Act::PlayPause => {
                let logged = p.state.play_pause(now);
                if p.state.is_running() {
                    self.last_started = Some(p.id);
                }
                self.log(name, logged);
            }
            Act::Reset => {
                let logged = p.state.reset(now);
                self.log(name, logged);
            }
            Act::SwitchMode => {
                let logged = p.state.switch_mode(now);
                p.panel.set_title(p.state.mode.title(), &p.state.label);
                self.log(name, logged);
            }
            Act::Lap => {
                p.state.lap(now);
            }
            Act::AskTime => p.entry = Some(Entry::open()),
            Act::CloseEntry => {
                if p.state.fresh {
                    // Esc on a brand new panel: never mind
                    p.panel.close();
                }
                p.entry = None;
            }
            Act::Submit(text) => {
                let zoned = ZonedDateTime::now();
                match parse_entry(&text, zoned.datetime()) {
                    None => {
                        if let Some(entry) = p.entry.as_mut() {
                            entry.invalid = true;
                        }
                        return false;
                    }
                    Some((ms, label)) => {
                        let Some(logged) = p.state.set_time(ms, &label, now) else {
                            p.entry = None;
                            return false;
                        };
                        p.entry = None;
                        p.panel.set_title(p.state.mode.title(), &p.state.label);
                        self.last_started = Some(p.id);
                        self.log(name, logged);
                    }
                }
            }
        }
        true
    }

    fn finish(&mut self, index: usize, finish: lum_calc::timer::Finish, settings: &Settings) {
        let p = &mut self.panels[index];
        let name = p.state.name();
        let called = if p.state.label.is_empty() { format!("{name} {}", finish.text) } else { name.clone() };
        let now = if self.count_sleep { lum_platform::power::now() } else { Instant::now() };
        self.services.send(Request::Emit { name: "timer.finished".into(), text: finish.text });
        if let Some(secs) = finish.logged.0 {
            self.services.send(Request::Activity { kind: "timer".into(), label: name, secs: Some(secs) });
        }
        // it comes to the front without taking the keyboard from whatever is being typed in
        p.panel.open();
        if settings.get_bool("timer.flash_on_finish", true) {
            p.panel.flash(8);
        }
        let again = p.state.repeat;
        if again {
            p.state.restart(now);
        }
        let id = p.id;
        finish_sound(settings);
        // one that goes on by itself needs nobody to react
        if !again && settings.get_bool("timer.sound_until_dismissed", false) {
            let from = Instant::now();
            let alarm = self.alarm.get_or_insert(Alarm {
                panels: Vec::new(),
                next: from + ALARM_EVERY,
                until: from + ALARM_FOR,
            });
            alarm.panels.push(id);
            alarm.until = from + ALARM_FOR;
        }
        if settings.get_bool("timer.finish_notify", true) {
            let text = if again { "Time is up. It has started again." } else { "Time is up." };
            let ringing = self.alarm.is_some();
            let actions = ringing.then(|| ("Stop the sound".to_owned(), "timer:silence".to_owned()));
            let actions = actions.into_iter().collect();
            self.services.send(Request::ToastWith { title: called, text: text.into(), ms: 8000, actions });
        }
        self.save();
        self.status_changed();
    }

    /// The timers the panels hold, for the page.
    fn cards(&self) -> impl Iterator<Item = &Panel> {
        self.panels.iter().filter(|p| !p.state.fresh)
    }

    fn next_wake(&self, now: Instant) -> Option<Duration> {
        let mut soonest: Option<Duration> = None;
        for p in &self.panels {
            let wait = if p.state.is_running() {
                if p.state.show_ms {
                    Duration::from_millis(31)
                } else {
                    // the moment the seconds digit changes
                    let ms = p.state.display_ms(now) as u64 % 1000;
                    let left = if p.state.mode == Mode::Timer { ms } else { 1000 - ms };
                    Duration::from_millis(left.max(1) + 5)
                }
            } else if let Some(at) = p.state.wake_at() {
                at.saturating_duration_since(now)
            } else {
                continue;
            };
            soonest = Some(soonest.map_or(wait, |s| s.min(wait)));
        }
        soonest
    }
}

impl Module for TimerModule {
    fn key(&self) -> &'static str {
        "timer"
    }

    fn title(&self) -> &'static str {
        "Timer / Stopwatch"
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.running = true;
        self.count_sleep = cx.settings.get_bool("timer.count_sleep", true);
        if cx.settings.get_bool("timer.restore_on_start", true) {
            self.restore(cx.settings);
        }
        self.status_changed();
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.save();
        self.writer.flush();
        // stopping is not a pause: the timers keep their time in the file and carry on at the next start
        for p in &mut self.panels {
            p.panel.close();
        }
        self.panels.clear();
        self.edit = false;
        self.alarm = None;
        self.closed = None;
        self.last_started = None;
        self.running = false;
        self.status_changed();
    }

    /// Only hotkeys and the progress style change live; running timers are left alone.
    fn apply_settings(&mut self, _cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("new_timer", "New timer", || Cmd::New { ask: true }),
            self.inbox.action("new_stopwatch", "New stopwatch", || Cmd::New { ask: false }),
            self.inbox.action("edit", "Timer edit mode (move, reset, snap)", || Cmd::ToggleEdit),
            self.inbox.action("lap", "Lap the last stopwatch", || Cmd::Lap),
            self.inbox.action("add_time", "Add 5 minutes to the last timer", || Cmd::AddTime(5)),
            self.inbox.action("pause_all", "Pause all timers", || Cmd::PauseAll),
            self.inbox.action("resume_all", "Resume all timers", || Cmd::ResumeAll),
            self.inbox.action("silence", "Stop the sound of a finished timer", || Cmd::Silence),
            self.inbox.action("reopen", "Bring back the timer closed last", || Cmd::Reopen),
        ]
    }
}

impl UiModule for TimerModule {
    fn start_timer(&mut self, ms: f64, label: &str) -> bool {
        self.inbox.push(Cmd::Start { ms, label: label.to_owned() });
        true
    }

    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "new_hotkey", id: "new", label: "new timer" },
            Bind { setting: "edit_hotkey", id: "edit", label: "timer edit mode" },
            Bind { setting: "lap_hotkey", id: "lap", label: "lap" },
            Bind { setting: "pause_all_hotkey", id: "pause_all", label: "pause all timers" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        match id {
            "new" => self.inbox.push(Cmd::New { ask: true }),
            "edit" => self.inbox.push(Cmd::ToggleEdit),
            "lap" => self.inbox.push(Cmd::Lap),
            "pause_all" => self.inbox.push(Cmd::PauseOrResume),
            _ => {}
        }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("timers")
    }

    fn reset_page(&mut self) {
        self.page = PageState::default();
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("new_timer".into(), "New timer / stopwatch".into())]
    }

    fn status_lines(&self) -> Vec<String> {
        let now = self.now();
        self.panels
            .iter()
            .filter(|p| p.state.is_running() || p.state.finished)
            .map(|p| p.state.status_line(now))
            .collect()
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        self.take_commands(cx.settings);
        if !self.running {
            return;
        }
        let opts = self.options(cx.settings);
        let now = opts.now;
        let mut changed = false;
        for i in 0..self.panels.len() {
            if let Some(finish) = self.panels[i].state.tick(now) {
                self.finish(i, finish, cx.settings);
            }
        }
        let mut acts = Vec::new();
        let mut moved = false;
        let mut seen = Vec::new();
        for (i, p) in self.panels.iter_mut().enumerate() {
            if !p.panel.is_open() {
                continue;
            }
            p.retitle();
            let (state, entry, edit, id) = (&p.state, &mut p.entry, p.panel.edit_mode, p.panel.id());
            let tokens = cx.tokens.clone();
            let running = state.is_running();
            let ask = std::cell::Cell::new(false);
            let mut touched = false;
            let bare = state.compact.unwrap_or(opts.compact) && entry.is_none() && !state.finished;
            p.panel.set_bare(bare);
            let mut body_acts = Vec::new();
            let response = p.panel.show_with(
                cx.ctx,
                |ui| {
                    if ui
                        .add(
                            IconButton::shape(IconShape::Clock)
                                .size(24.0)
                                .ghost()
                                .tooltip("Type a new time (5m, 1h30, at 17:30…)"),
                        )
                        .clicked()
                    {
                        ask.set(true);
                    }
                    if running {
                        let (dot, _) = ui.allocate_exact_size(vec2(6.0, 6.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.0, RUN_GREEN);
                    }
                },
                |ui| {
                    let on_it = |p: egui::Pos2| ui.max_rect().contains(p);
                    touched =
                        ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(on_it));
                    body_acts = view::panel_body(ui, id, state, entry, edit, &opts, &tokens);
                },
            );
            if touched {
                seen.push(p.id);
            }
            if ask.get() {
                acts.push((i, Act::AskTime));
            }
            acts.extend(body_acts.into_iter().map(|a| (i, a)));
            if response.escape && p.entry.is_some() {
                acts.push((i, Act::CloseEntry));
            }
            moved |= response.geometry_changed;
        }
        for id in seen {
            self.silence(id);
        }
        for (i, act) in acts {
            changed |= self.act(i, act);
        }
        // closed panels go: what ran is logged and the file and tray are brought up to date
        let before = self.panels.len();
        let mut logged = Vec::new();
        let mut closed = None;
        self.panels.retain_mut(|p| {
            let gone = !p.panel.is_open();
            if gone && !p.state.fresh {
                let g = p.panel.geometry;
                let geometry = [g.x, g.y, g.w, g.h];
                closed = Some((p.id, Closed { state: p.state.clone(), geometry, at: Instant::now() }));
            }
            if gone && p.state.is_running() {
                logged.push((p.state.name(), p.state.reset(now)));
            }
            !gone
        });
        for (name, l) in logged {
            self.log(name, l);
        }
        if let Some((id, closed)) = closed {
            self.silence(id);
            if cx.settings.get_bool("timer.undo_close", true) {
                self.closed = Some(closed);
            }
        }
        if self.panels.len() != before {
            changed = true;
        }
        if changed {
            self.save();
            self.status_changed();
        } else if moved {
            self.geometry_due.get_or_insert(now + SAVE_GEOMETRY_AFTER);
        }
        if let Some(due) = self.geometry_due {
            if now >= due {
                self.save();
            } else {
                cx.ctx.request_repaint_after(due - now);
            }
        }
        self.edit_bar(cx);
        self.ring_on(cx.settings, cx.ctx);
        if let Some(wait) = self.next_wake(now) {
            cx.ctx.request_repaint_after(wait);
        }
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        self.take_commands(cx.settings);
        if !self.running {
            return PageFrame::default();
        }
        page::show(self, ui, rect, cx)
    }
}

impl TimerModule {
    /// Edit mode: the bar of nine anchors that snaps every panel.
    fn edit_bar(&mut self, cx: &mut UiCx<'_>) {
        if !self.edit || self.panels.is_empty() {
            return;
        }
        let screen =
            edit::cursor_screen_rect().unwrap_or_else(|| crate::window::fallback_screen(cx.ctx).rect);
        let Some(anchor) = edit::anchor_window(cx.ctx, "timers", "Snap timers to:", screen) else { return };
        let padding = number(cx.settings, "anchor_padding", 12.0);
        let sizes: Vec<_> =
            self.panels.iter().map(|p| vec2(p.panel.geometry.w, p.panel.geometry.h)).collect();
        for (p, at) in self.panels.iter_mut().zip(edit::snap_all(anchor, &sizes, padding, screen)) {
            p.panel.geometry.x = at.x;
            p.panel.geometry.y = at.y;
        }
        self.save();
    }
}
