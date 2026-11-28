//! Performance: a window of widgets for everything the computer is doing, every running app with its CPU,
//! memory, GPU and VRAM, and the settings that make it faster; plus the gaming HUD. The numbers come from
//! `lum_perf::Perf`, which measures only while this module (or something else) asks for them.

pub mod apps;
pub mod data;
pub mod hud;
pub mod options;
pub mod overview;
pub mod processes;

use std::sync::Arc;

use egui::{Align, Layout, Rect, Ui, UiBuilder, pos2, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::pyjson::{self, Style};
use lum_core::store::Writer;
use lum_perf::format::bytes;
use lum_perf::{Perf, Priority, Sample, Want};
use serde_json::{Value, json};

use crate::dialog::{AskDialog, DialogWindow, Outcome};
use crate::overlay::PageFrame;
use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::system::graph::pct;
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::tools::{dialog_id, dialog_window};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};
use apps::{App, Icons, group_apps};
use data::History;

/// The pages down the side: key and label. Python's ⏻ is not in the fonts, so Startup apps has ▸.
pub const PAGES: &[(&str, &str)] = &[
    ("overview", "▦  Overview"),
    ("processes", "☰  Processes"),
    ("boost", "⚡  Boost"),
    ("game", "🎮  Game mode"),
    ("alerts", "🔔  Alerts & rules"),
    ("startup", "▸  Startup apps"),
];
const OPTIONS_PAGE: (&str, &str) = ("options", "⚙  Options & HUD");
const SIDEBAR: f32 = 190.0;

#[derive(Debug)]
enum Cmd {
    Toggle,
    Open(&'static str),
    ToggleHud,
}

#[derive(Debug)]
enum Ask {
    Reset,
    End { pids: Vec<u32>, force: bool },
}

/// One place the pages are drawn: the floating window or the overlay's page. Each keeps its own page and
/// scroll, as two Python `PerformancePanel`s did.
#[derive(Debug)]
struct View {
    page: &'static str,
    overview: overview::State,
    processes: processes::State,
}

impl View {
    fn new() -> View {
        View {
            page: "overview",
            overview: overview::State::default(),
            processes: processes::State::default(),
        }
    }

    fn wants_processes(&self, data: &Value) -> bool {
        match self.page {
            "processes" => true,
            "overview" => overview::wants_processes(data),
            _ => false,
        }
    }
}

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
    wanted: Option<Want>,
    dialog: Option<(DialogWindow, Ask)>,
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
            wanted: None,
            dialog: None,
        }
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

    fn path(&self) -> std::path::PathBuf {
        self.services.data_file("performance.json")
    }

    fn save(&self) {
        self.writer.save(&self.path(), pyjson::to_string(&self.data, Style::COMPACT));
    }

    fn notify(&self, text: impl Into<String>) {
        self.services.send(Request::Notify { title: "Performance".into(), text: text.into(), ms: 4000 });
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
                Cmd::ToggleHud => self.hud_on = !self.hud_on,
            }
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
            self.history.record(&s);
            self.last = Some(s);
        }
    }

    /// Tells the sampler what is needed now: numbers while a page or the HUD is on screen.
    fn refresh_wants(&mut self, pass: u64) {
        let page_shown = self.page_pass + 2 >= pass && self.page_pass > 0;
        let panel = self.running && self.panel.is_open();
        let views = panel || page_shown;
        let procs = (panel && self.panel_view.wants_processes(&self.data))
            || (page_shown && self.page_view.wants_processes(&self.data));
        let want = (self.running && (views || self.hud_on))
            .then(|| Want::every(data::interval(&self.data)).with_procs(procs));
        if want != self.wanted {
            self.wanted = want;
            let services = self.services.clone();
            self.perf.want("performance", want, Some(Arc::new(move || services.wake())));
        }
    }

    fn apps(&self) -> Vec<App> {
        let Some(s) = &self.last else { return Vec::new() };
        let per_core = self.data["cpu_mode"] == "core";
        s.procs.as_ref().map(|p| group_apps(p, per_core, s.cpu.logical)).unwrap_or_default()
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
                let text = format!("{verb} {what}{count}? Anything unsaved in it is lost.");
                let dialog = AskDialog::confirm(dialog_id("perf-end"), button, &text, button, "Cancel", true);
                self.dialog = Some((dialog_window(dialog), Ask::End { pids, force }));
            }
            P::Priority(targets, level) => {
                for (pid, name) in targets {
                    if let Err(e) = lum_perf::actions::set_priority(pid, level) {
                        self.notify(format!("Priority of {name}: {e}"));
                        break;
                    }
                }
            }
            P::Cores(targets, cores) => {
                for (pid, name) in targets {
                    if let Err(e) = lum_perf::actions::set_affinity(pid, &cores) {
                        self.notify(format!("Cores of {name}: {e}"));
                        break;
                    }
                }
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
                if let Err(e) = lum_platform::apps::reveal(&exe) {
                    self.notify(e);
                }
            }
            P::Copy(text) => {
                if let Err(e) = lum_platform::clipboard::set_text(&text) {
                    self.notify(e);
                }
            }
            P::Columns(cols) => {
                self.data["proc_columns"] = json!(cols);
                self.save();
            }
            P::Group(on) => {
                self.data["group_apps"] = json!(on);
                self.save();
            }
        }
    }

    fn add_rule(&mut self, name: &str, level: Priority) {
        let mut rules: Vec<Value> = self.data["rules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| !r["match"].as_str().unwrap_or("").eq_ignore_ascii_case(name))
            .cloned()
            .collect();
        rules.push(json!({"match": name, "priority": level.key(), "cores": []}));
        self.data["rules"] = json!(rules);
        self.save();
        self.notify(format!("{name} now always starts with {} priority (Alerts & rules).", level.label()));
    }

    fn end(&mut self, pids: &[u32], force: bool) {
        let mut denied = 0;
        for pid in pids {
            match lum_perf::actions::end_process(*pid, force) {
                Ok(()) => {}
                Err(lum_perf::actions::ActionError::Denied) => denied += 1,
                Err(e) => {
                    self.notify(format!("Could not end {pid}: {e}"));
                    return;
                }
            }
        }
        if denied > 0 {
            let text = if cfg!(windows) {
                "Windows did not let Luminescent end that. Run it as administrator to end system processes."
                    .to_owned()
            } else {
                format!(
                    "{denied} of them belong to the system or another user, so Luminescent may not end them."
                )
            };
            self.notify(text);
        }
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some((window, _)) = self.dialog.as_mut() else { return };
        let outcome = window.show(ctx);
        if outcome == Outcome::Open {
            return;
        }
        let Some((_, ask)) = self.dialog.take() else { return };
        if let Outcome::Accepted(_) = outcome {
            match ask {
                Ask::Reset => {
                    overview::apply(&mut self.data, &overview::Act::Reset);
                    self.save();
                }
                Ask::End { pids, force } => self.end(&pids, force),
            }
        }
    }

    fn hud_act(&mut self, act: options::Act) {
        match act {
            options::Act::Put(key, value) => self.data[key] = value,
            options::Act::Hud(key, value) => self.data["hud"][key] = value,
            options::Act::ToggleHud => {
                self.hud_on = !self.hud_on;
                return;
            }
        }
        self.save();
    }

    /// The sidebar and the current page, into `rect`. `embedded`: the overlay's page, not the window.
    fn body(&mut self, ui: &mut Ui, rect: Rect, embedded: bool, tokens: &Tokens) {
        let side = Rect::from_min_size(rect.min, vec2(SIDEBAR, rect.height()));
        let content = Rect::from_min_max(pos2(side.right(), rect.top()), rect.max);
        ui.painter().rect_filled(side, 0.0, tokens.p.bg_frame);
        let mut bar = ui.new_child(
            UiBuilder::new().max_rect(side.shrink2(vec2(10.0, 12.0))).layout(Layout::top_down(Align::Min)),
        );
        bar.spacing_mut().item_spacing.y = 2.0;
        let current = if embedded { self.page_view.page } else { self.panel_view.page };
        let mut chosen = None;
        let width = side.width() - 20.0;
        for (key, label) in PAGES {
            if side_button(&mut bar, label, current == *key, width, tokens).clicked() {
                chosen = Some(*key);
            }
        }
        let foot =
            Rect::from_min_max(pos2(side.left() + 10.0, side.bottom() - 120.0), side.max - vec2(10.0, 12.0));
        let mut low = ui.new_child(UiBuilder::new().max_rect(foot).layout(Layout::bottom_up(Align::Min)));
        if side_button(&mut low, OPTIONS_PAGE.1, current == OPTIONS_PAGE.0, width, tokens).clicked() {
            chosen = Some(OPTIONS_PAGE.0);
        }
        low.add_space(6.0);
        if let Some(s) = &self.last {
            low.add(Text::new(mini(s)).px(10.5).mono().tone(Tone::Muted));
        }
        let view = if embedded { &mut self.page_view } else { &mut self.panel_view };
        if let Some(page) = chosen {
            view.page = page;
        }
        let page = view.page;
        match page {
            "overview" => {
                let apps = self.apps();
                let env = overview::Env {
                    sample: self.last.as_deref(),
                    history: &self.history,
                    apps: &apps,
                    interval: data::interval(&self.data),
                    tokens,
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
            other => {
                let title = PAGES
                    .iter()
                    .find(|p| p.0 == other)
                    .and_then(|p| p.1.split_once("  "))
                    .map_or(other, |(_, t)| t);
                let ui = ui.new_child(UiBuilder::new().max_rect(content));
                let galley = ui.painter().layout(
                    format!("{title} is not in this build yet."),
                    tokens.font(12.0, crate::fonts::Weight::Regular, false),
                    tokens.p.text_muted,
                    content.width() - 48.0,
                );
                ui.painter().galley(content.center() - galley.size() / 2.0, galley, tokens.p.text_muted);
            }
        }
    }
}

/// A page's button down the side: the label on the left, the current page in the accent.
fn side_button(ui: &mut Ui, label: &str, current: bool, width: f32, tokens: &Tokens) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, current, label));
    let fill = if current {
        Some(tokens.p.primary_muted)
    } else if response.hovered() {
        Some(tokens.p.bg_card_hover)
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, tokens.rs(), fill);
    }
    let colour = if current { tokens.p.primary_text } else { tokens.p.text_secondary };
    let weight = if current { crate::fonts::Weight::SemiBold } else { crate::fonts::Weight::Medium };
    ui.painter().text(
        rect.left_center() + vec2(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        tokens.font(13.0, weight, false),
        colour,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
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
        self.panel.opacity = cx.settings.get_f64("performance.bg_opacity").unwrap_or(0.95) as f32;
        self.running = true;
        if cx.shows_on_start("performance") {
            self.open_panel();
        }
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.writer.flush();
        self.panel.close();
        self.hud_on = false;
        self.running = false;
        self.wanted = None;
        self.perf.want("performance", None, None);
        self.icons.clear();
        self.dialog = None;
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.panel.opacity = cx.settings.get_f64("performance.bg_opacity").unwrap_or(0.95) as f32;
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("toggle", "Performance (CPU, GPU, VRAM, processes, boost)", || Cmd::Toggle),
            self.inbox.action("processes", "Performance: processes", || Cmd::Open("processes")),
            self.inbox.action("hud", "Gaming HUD on / off", || Cmd::ToggleHud),
            self.inbox.action("boost", "Performance: boost settings", || Cmd::Open("boost")),
        ]
    }
}

impl UiModule for PerformanceModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "hotkey", id: "toggle", label: "performance" },
            Bind { setting: "hud_hotkey", id: "hud", label: "gaming HUD" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        match id {
            "toggle" => self.inbox.push(Cmd::Toggle),
            "hud" => self.inbox.push(Cmd::ToggleHud),
            _ => {}
        }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("performance")
    }

    fn reset_page(&mut self) {
        self.page_view = View::new();
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("toggle".into(), "Performance".into()), ("hud".into(), "Gaming HUD".into())]
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        self.take_commands();
        if !self.running {
            return;
        }
        self.take_sample();
        self.refresh_wants(cx.ctx.cumulative_pass_nr());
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
            let lines = match &self.last {
                Some(s) => hud::lines(s, &self.data["hud"], &cx.tokens),
                None => vec![("CPU", "…".to_owned(), None)],
            };
            hud::show(cx.ctx, &lines, &self.data["hud"], &cx.tokens);
        }
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        self.take_commands();
        if !self.running {
            return PageFrame::default();
        }
        self.page_pass = cx.ctx.cumulative_pass_nr();
        self.take_sample();
        self.refresh_wants(self.page_pass);
        let tokens = cx.tokens.clone();
        self.body(ui, rect, true, &tokens);
        self.show_dialog(cx.ctx);
        let typing = cx.ctx.egui_wants_keyboard_input();
        PageFrame { busy: typing || self.dialog.is_some() || self.page_view.overview.editor.is_some() }
    }
}
