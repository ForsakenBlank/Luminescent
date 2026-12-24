//! Hearing Guard (Python's `HearingModule` and `HearingPanel`): the estimated level at your ear, how long it is
//! safe, today's dose, today's, the week's and the month's levels, each program's level and volume, and the limiter's mode.
//! The listening runs on lum-audio's own thread; this draws its snapshot, in a floating panel, the overlay's
//! page and dashboard boxes, each with a [`View`] of its own (D75).

pub mod calibrate;
pub mod charts;

use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use lum_audio::dsp::{AUDIBLE_DB, fmt_duration, safe_seconds, short_duration};
use lum_audio::guard::{GuardSettings, Mode, Notice, Own, today_bars};
use lum_audio::service::{Command, Files, Hearing, Hooks, NoMonitor, Snapshot};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use serde_json::json;

use self::calibrate::Calibrate;
use self::charts::{AMBER, GREEN, RED};
use crate::dialog::{AskDialog, DialogWindow, Outcome};
use crate::fonts::Weight;
use crate::overlay::PageFrame;
use crate::panel::{FloatingPanel, Geometry};
use crate::text::{Text, label};
use crate::theme::{Tokens, Tone};
use crate::tools::{dialog_id, dialog_window};
use crate::widgets::{Button, IconButton, Slider, SpinBox, menu, segmented};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

const TITLE: &str = "Hearing Guard";
const TABS: [&str; 4] = ["TODAY", "WEEK", "MONTH", "APPS"];
const APPS: usize = 3;
/// What an output of its own can do: like the others (the settings, or On speakers), or one of these.
const OWN_MODES: [(Option<Mode>, &str); 5] = [
    (None, "As set"),
    (Some(Mode::Limit), "Limit"),
    (Some(Mode::Monitor), "Warn"),
    (Some(Mode::Record), "Record"),
    (Some(Mode::Off), "Off"),
];
const SNOOZE_S: f64 = 3600.0;
const MODES: [(Mode, &str); 3] =
    [(Mode::Limit, "Limit"), (Mode::Monitor, "Monitor"), (Mode::Record, "Record")];
const HEADSET_TIP: &str = "Headphones with their own volume (a wheel, buttons or an app that shows a %) make \
everything louder or quieter after the PC. Type what they show and the estimate follows it. Off: they are taken to \
be at 100 %.";
/// Everything but the two charts, in points: what the panel needs before the charts get any room.
const FIXED_HEIGHT: f32 = 520.0;
const TODAY_MIN: f32 = 100.0;
const SAFE_MIN: f32 = 150.0;
const SIDE: f32 = 18.0;

#[derive(Debug)]
enum Cmd {
    Toggle,
    Export(std::path::PathBuf),
}

/// What a view's controls asked for this frame.
#[derive(Debug, Clone, PartialEq)]
enum Act {
    Mode(Mode),
    Headset(Option<f64>),
    Calibrate,
    ResetToday,
    Snooze(f64),
    Export,
    Own(Own),
    Settings,
    AppVolume(String, f64),
}

/// One place Hearing Guard is drawn: its tab and what is being typed or dragged there.
#[derive(Debug, Default)]
struct View {
    tab: usize,
    /// The headset's volume as typed, until the thread has it.
    headset: Option<(f64, Instant)>,
    /// A program's volume slider being dragged: its key and value.
    dragging: Option<(String, f64)>,
}

/// What the thread was last asked to do for the views.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Wants {
    watch: bool,
    history: bool,
    apps: bool,
}

pub struct HearingModule {
    services: Services,
    inbox: Inbox<Cmd>,
    /// Off for `--smoke` and the tests: nothing here may change a real desktop's volume.
    live: bool,
    service: Option<Hearing>,
    settings: GuardSettings,
    panel: FloatingPanel,
    panel_view: View,
    page_view: View,
    page_pass: u64,
    wants: Wants,
    calibrate: Option<Calibrate>,
    /// "Reset today?"
    ask: Option<DialogWindow>,
    snapshot: Snapshot,
}

impl std::fmt::Debug for HearingModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HearingModule").field("running", &self.service.is_some()).finish_non_exhaustive()
    }
}

fn settings_of(settings: &lum_core::settings::Settings) -> GuardSettings {
    GuardSettings::from_section(|k| settings.get(&format!("hearing.{k}")).cloned())
}

impl HearingModule {
    /// `live`: listen to the real sound system (off for `--smoke` and the tests).
    pub fn new(services: &Services, live: bool) -> HearingModule {
        HearingModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            live,
            service: None,
            settings: GuardSettings::default(),
            panel: FloatingPanel::new("hearing", TITLE, Geometry { x: 0.0, y: 0.0, w: 440.0, h: 820.0 })
                .min_size(vec2(380.0, 700.0))
                .drag_needs_edit_mode(false),
            panel_view: View::default(),
            page_view: View::default(),
            page_pass: 0,
            wants: Wants::default(),
            calibrate: None,
            ask: None,
            snapshot: Snapshot::default(),
        }
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_open()
    }

    /// The last snapshot drawn (for tests).
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// Opens the calibration dialog (the panel's button and menu; tests).
    pub fn open_calibration(&mut self) {
        if self.calibrate.is_none() {
            let screen = crate::window::screens()
                .into_iter()
                .find(|s| s.rect.contains(pos2(self.panel.geometry.x, self.panel.geometry.y)));
            self.calibrate = Some(Calibrate::new(self.snapshot.display_level, screen));
            self.send(Command::CalibrationMeasure(true));
        }
    }

    pub fn calibrating(&self) -> bool {
        self.calibrate.is_some()
    }

    fn send(&self, command: Command) {
        if let Some(s) = &self.service {
            s.send(command);
        }
    }

    fn centre(&mut self) {
        let screens = crate::window::screens();
        let at = crate::window::cursor_screen(&screens).or((!screens.is_empty()).then_some(0));
        if let Some(screen) = at.map(|i| &screens[i]) {
            let min_height = self.panel_min_height();
            let g = &mut self.panel.geometry;
            g.h = g.h.min(screen.work.height() - 40.0).max(min_height);
            let at = crate::panel::centred_on(vec2(g.w, g.h), screen.work);
            (g.x, g.y) = (at.x, at.y);
        }
    }

    fn panel_min_height(&self) -> f32 {
        FIXED_HEIGHT + TODAY_MIN + SAFE_MIN - 120.0
    }

    fn toggle(&mut self) {
        if !self.panel.is_open() {
            self.centre();
        }
        self.panel.toggle();
    }

    /// Tells the thread what the views on screen need: a wake-up after each tick, the charts, the programs.
    fn update_wants(&mut self, pass: u64) {
        let page = self.page_pass > 0 && self.page_pass + 2 >= pass;
        let panel = self.panel.is_open();
        let shows =
            |tab: fn(usize) -> bool| (panel && tab(self.panel_view.tab)) || (page && tab(self.page_view.tab));
        let wants = Wants {
            watch: panel || page || self.calibrate.is_some(),
            history: shows(|t| t < APPS),
            apps: shows(|t| t == APPS),
        };
        if wants == self.wants {
            return;
        }
        if wants.watch != self.wants.watch {
            self.send(Command::Watch(wants.watch));
        }
        if wants.history != self.wants.history {
            self.send(Command::History(wants.history));
        }
        if wants.apps != self.wants.apps {
            self.send(Command::Apps(wants.apps));
        }
        self.wants = wants;
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Mode(mode) => {
                self.settings.mode = mode;
                self.services
                    .send(Request::SetSetting { key: "hearing.mode".into(), value: json!(mode.key()) });
                self.send(Command::Settings(self.settings.clone()));
            }
            Act::Headset(pct) => self.send(Command::Headset(pct)),
            Act::Calibrate => self.open_calibration(),
            Act::ResetToday => {
                let text = "Today's levels and the dose so far go away. The other days stay.";
                let id = dialog_id("hearing-reset");
                let dialog = AskDialog::confirm(id, "Reset today?", text, "Reset", "Cancel", true);
                self.ask = Some(dialog_window(dialog));
            }
            Act::Snooze(secs) => self.send(Command::Snooze(secs)),
            Act::Own(own) => self.send(Command::Own(own)),
            Act::Export => {
                let inbox = self.inbox.clone();
                let request = lum_platform::dialogs::Request::new("Export the hearing history")
                    .folder(Some(lum_core::paths::user_home()))
                    .file_name("hearing.csv")
                    .filter("CSV table", &["csv"]);
                lum_platform::dialogs::save_file(request, move |path| {
                    if let Some(path) = path {
                        inbox.push(Cmd::Export(path));
                    }
                });
            }
            Act::Settings => self.services.send(Request::OpenSettings("hearing".into())),
            Act::AppVolume(key, value) => self.send(Command::AppVolume(key, value)),
        }
    }

    fn calibration(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.calibrate else { return };
        let Some(act) = dialog.show(ctx, &self.snapshot) else {
            ctx.request_repaint_after(Duration::from_millis(250));
            return;
        };
        match act {
            calibrate::Act::Restart => {
                self.send(Command::CalibrationMeasure(true));
                return;
            }
            calibrate::Act::Apply(v) => self.send(Command::Calibrate(Some(v))),
            calibrate::Act::Reset => self.send(Command::Calibrate(None)),
            calibrate::Act::Close => {}
        }
        self.calibrate = None;
        self.send(Command::CalibrationMeasure(false));
    }

    /// The ⋯ menu's entries.
    fn more_menu(ui: &mut Ui, snoozed: Option<f64>, acts: &mut Vec<Act>) {
        if menu::item(ui, "Calibrate…").clicked() {
            acts.push(Act::Calibrate);
        }
        match snoozed {
            Some(left) => {
                if menu::item(ui, &format!("Warn again (quiet for {})", fmt_duration(left))).clicked() {
                    acts.push(Act::Snooze(0.0));
                }
            }
            None => {
                if menu::item(ui, "No warnings for an hour").clicked() {
                    acts.push(Act::Snooze(SNOOZE_S));
                }
            }
        }
        if menu::item(ui, "Export as a table (CSV)…").clicked() {
            acts.push(Act::Export);
        }
        if menu::item(ui, "Reset today…").clicked() {
            acts.push(Act::ResetToday);
        }
        menu::separator(ui);
        if menu::item(ui, "Hearing Guard settings…").clicked() {
            acts.push(Act::Settings);
        }
    }
}

/// Rich text in two colours: `parts` alternate between plain (secondary) and highlighted (primary).
fn two_tone(parts: &[(&str, bool)], px: f32, mono: bool, tokens: &Tokens) -> LayoutJob {
    let mut job = LayoutJob::default();
    for (text, strong) in parts {
        let colour = if *strong { tokens.p.text_primary } else { tokens.p.text_secondary };
        let format = TextFormat {
            font_id: tokens.font(px, Weight::Regular, mono),
            color: colour,
            ..Default::default()
        };
        job.append(text, 0.0, format);
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

fn heading(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(Text::new(text).px(10.5).semibold().mono().spacing(0.12).tone(Tone::Muted))
}

/// A section with a rule along its top, the panel's side margins and its own top and bottom padding.
fn section<R>(ui: &mut Ui, rule: bool, pad: (f32, f32), add: impl FnOnce(&mut Ui) -> R) -> R {
    let tokens = Tokens::of(ui.ctx());
    let top = ui.cursor().min.y;
    if rule {
        ui.painter().hline(ui.max_rect().x_range(), top, Stroke::new(1.0, tokens.p.border));
    }
    let width = ui.available_width();
    let inner = Rect::from_min_size(
        pos2(ui.max_rect().min.x + SIDE, top + pad.0),
        vec2(width - 2.0 * SIDE, f32::INFINITY),
    );
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
    child.spacing_mut().item_spacing.y = 8.0;
    let out = add(&mut child);
    let bottom = child.min_rect().max.y + pad.1;
    ui.allocate_rect(
        Rect::from_min_max(pos2(ui.max_rect().min.x, top), pos2(ui.max_rect().min.x + width, bottom)),
        Sense::hover(),
    );
    out
}

/// Everything the panel shows, into `ui` (its own scroll area when the room is short).
struct Body<'a> {
    s: &'a Snapshot,
    settings: &'a GuardSettings,
    view: &'a mut View,
    tokens: &'a Tokens,
}

impl Body<'_> {
    fn show(mut self, ui: &mut Ui, rect: Rect) -> Vec<Act> {
        let mut acts = Vec::new();
        let room = (rect.height() - FIXED_HEIGHT).max(TODAY_MIN + SAFE_MIN);
        let today_h = (room * 0.3).max(TODAY_MIN);
        let safe_h = (room - today_h).max(SAFE_MIN);
        let mut area = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
        egui::ScrollArea::vertical()
            .id_salt(area.scope_id().with("hearing-scroll"))
            .auto_shrink([false, false])
            .show(&mut area, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_width(rect.width());
                self.now(ui, &mut acts);
                self.dose(ui);
                self.history(ui, today_h, &mut acts);
                self.safe(ui, safe_h);
                self.controls(ui, &mut acts);
            });
        acts
    }

    /// The limit for the output that plays now.
    fn limit(&self) -> f64 {
        self.s.active.limit_db
    }

    /// Headphones or speakers, and what is different for this output alone.
    fn output(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.spacing_mut().item_spacing.y = 8.0;
        let mut own = self.s.own.clone();
        let line = |ui: &mut Ui, text: &str| ui.add(label(text).px(11.5).tone(Tone::Muted));
        line(ui, "These are");
        if let Some(n) = segmented(ui, &["Headphones", "Speakers"], usize::from(self.s.speakers)) {
            own.speakers = Some(n == 1);
        }
        line(ui, "What to do with it");
        let at = OWN_MODES.iter().position(|(m, _)| *m == own.mode).unwrap_or(0);
        if let Some(n) = segmented(ui, &OWN_MODES.map(|(_, name)| name), at) {
            own.mode = OWN_MODES[n].0;
        }
        let number = |ui: &mut Ui, text: &str, suffix: &str, most: f64, value: &mut Option<f64>| {
            ui.horizontal(|ui| {
                let mut v = value.unwrap_or(0.0);
                let spin = SpinBox::new(&mut v, 0.0..=most)
                    .step(if most > 110.0 { 5.0 } else { 1.0 })
                    .suffix(suffix)
                    .special("as set")
                    .width(104.0)
                    .name(text);
                if ui.add(spin).changed() {
                    // nobody means a limit of 3 dB: the first step up from "as set" is a useful value
                    *value = (v > 0.0).then_some(if value.is_none() { v.max(most * 0.75) } else { v });
                }
                ui.add(label(text).px(12.0).tone(Tone::Secondary));
            });
        };
        number(ui, "Limit", " dB", 110.0, &mut own.limit_db);
        number(ui, "Never louder than", " %", 150.0, &mut own.max_volume);
        if own != self.s.own {
            acts.push(Act::Own(own));
        }
    }

    /// The level to show: `None` while quiet.
    fn level(&self) -> Option<f64> {
        self.s.display_level.filter(|l| *l >= AUDIBLE_DB)
    }

    fn now(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let tokens = self.tokens;
        let p = &tokens.p;
        let level = self.level();
        let limit = self.limit();
        section(ui, false, (18.0, 16.0), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (big, colour) = match level {
                    None => ("–".to_owned(), p.text_muted),
                    Some(l) => (format!("{l:.0}"), if l < limit { p.text_primary } else { RED }),
                };
                ui.add(Text::new(big).px(56.0).medium().mono().spacing(-0.03).colour(colour));
                ui.vertical(|ui| {
                    ui.add_space(14.0);
                    ui.add(Text::new("dB(A)").px(11.0).medium().mono().tone(Tone::Muted));
                    let job = match charts::safe_left(level, self.s.dose) {
                        Some(left) => two_tone(
                            &[("Safe for ", false), (&left, true), (" more today", false)],
                            13.0,
                            false,
                            tokens,
                        ),
                        None => two_tone(&[("Quiet. Nothing is playing.", false)], 13.0, false, tokens),
                    };
                    ui.add(egui::Label::new(job).wrap());
                });
            });
            let w = ui.available_width();
            let (meter, _) = ui.allocate_exact_size(vec2(w, 8.0), Sense::hover());
            charts::segment_meter(ui.painter(), meter, level, limit);
            let (scale, _) = ui.allocate_exact_size(vec2(w, 12.0), Sense::hover());
            charts::scale(ui.painter(), scale, &["40", "70", "85", "100"], tokens);
            let (volume, device) = match (&self.s.device, &self.s.reading) {
                (Some(d), Some(rd)) => {
                    let lowered = if rd.dip_db < -0.5 {
                        format!(" · apps lowered {:.0} dB", -rd.dip_db)
                    } else {
                        String::new()
                    };
                    let volume = if rd.muted {
                        "Master volume muted".to_owned()
                    } else {
                        format!(
                            "Master volume {:.0} % ({:+.1} dB){lowered}",
                            rd.volume_pct,
                            rd.volume_db - rd.dip_db
                        )
                    };
                    let (cal, custom) = self.s.calibration;
                    let device = format!(
                        "{} · {} ({cal:.0} dB)",
                        d.name,
                        if custom { "calibrated" } else { "not calibrated" }
                    );
                    (volume, device)
                }
                _ => ("No audio output device".to_owned(), self.s.error.clone()),
            };
            ui.add(label(volume).px(12.0).tone(Tone::Muted));
            if !device.is_empty() {
                ui.add(label(device).px(11.0).tone(Tone::Help).wrap());
            }
            if self.s.device.is_some() {
                let kind = if self.s.speakers { "This output: speakers" } else { "This output: headphones" };
                let button = ui.add(Button::ghost(format!("{kind}…")));
                egui::Popup::menu(&button)
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| self.output(ui, acts));
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add(label("Headset's own volume").px(11.5).tone(Tone::Muted)).on_hover_text(HEADSET_TIP);
                let fresh = self.view.headset.filter(|(_, at)| at.elapsed() < Duration::from_secs(2));
                let mut value = fresh.map_or(self.s.headset_pct.unwrap_or(0.0), |(v, _)| v);
                let spin = SpinBox::new(&mut value, 0.0..=400.0)
                    .step(5.0)
                    .suffix(" %")
                    .special("off")
                    .width(96.0)
                    .name("Headset's own volume");
                let response = ui.add_enabled(self.s.device.is_some(), spin).on_hover_text(HEADSET_TIP);
                if response.changed() {
                    self.view.headset = Some((value, Instant::now()));
                    acts.push(Act::Headset((value > 0.0).then_some(value)));
                }
                if self.s.headset_pct.is_some() {
                    ui.add(
                        Text::new(format!("{:+.1} dB", self.s.headset_db)).px(10.5).mono().tone(Tone::Muted),
                    );
                }
            });
        });
    }

    fn dose(&self, ui: &mut Ui) {
        let tokens = self.tokens;
        section(ui, true, (12.0, 14.0), |ui| {
            ui.horizontal(|ui| {
                heading(ui, "DOSE");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let listened = format!("LISTENED {}", fmt_duration(self.s.listen_seconds).to_uppercase());
                    ui.add(Text::new(listened).px(10.5).mono().tone(Tone::Muted));
                });
            });
            let dose = self.s.dose;
            ui.add(
                label(format!("{:.0} % of today's allowance used", dose * 100.0))
                    .px(13.0)
                    .tone(Tone::Secondary),
            );
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
            let colour = if dose < 0.5 {
                GREEN
            } else if dose < 1.0 {
                AMBER
            } else {
                RED
            };
            charts::bar(ui.painter(), bar, dose, colour, tokens);
        });
    }

    fn stats(&self) -> String {
        let h = &self.s.history;
        match self.view.tab {
            0 => {
                let parts: Vec<String> =
                    [h.average.map(|a| format!("AVG {a:.0}")), h.peak.map(|p| format!("PEAK {p:.0}"))]
                        .into_iter()
                        .flatten()
                        .collect();
                parts.join(" · ")
            }
            1 | 2 => {
                let days = if self.view.tab == 1 { &h.week } else { &h.month };
                let heard: Vec<f64> = days.iter().map(|d| d.2).filter(|d| *d > 0.0).collect();
                if heard.is_empty() {
                    return "NOTHING YET".into();
                }
                let over = heard.iter().filter(|d| **d >= 1.0).count();
                let avg = heard.iter().sum::<f64>() / heard.len() as f64;
                let mut text = format!("AVG DOSE {:.0} %", avg * 100.0);
                if over > 0 {
                    text += &format!(" · {over} DAY{} OVER", if over == 1 { "" } else { "S" });
                }
                text
            }
            _ => "LOUDEST FIRST".into(),
        }
    }

    fn history(&mut self, ui: &mut Ui, height: f32, acts: &mut Vec<Act>) {
        let tokens = self.tokens;
        let limit = self.limit();
        section(ui, true, (12.0, 14.0), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (i, name) in TABS.iter().enumerate() {
                    let tone = if self.view.tab == i { Tone::Primary } else { Tone::Muted };
                    let response = ui.add(
                        Text::new(*name)
                            .px(10.5)
                            .semibold()
                            .mono()
                            .spacing(0.12)
                            .tone(tone)
                            .sense(Sense::click()),
                    );
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.view.tab = i;
                    }
                }
                let stats = self.stats();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(Text::new(stats).px(10.5).mono().tone(Tone::Muted));
                });
            });
            let w = ui.available_width();
            match self.view.tab {
                0 => {
                    let (rect, response) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
                    let bars = today_bars(&self.s.history.minutes, self.s.history.now_minute);
                    let hover = response.hover_pos().and_then(|at| charts::today_hover(rect, &bars, at.x));
                    charts::today(ui.painter(), rect, &bars, limit, hover, tokens);
                    if let Some(i) = hover {
                        response.on_hover_text_at_pointer(charts::today_tip(&bars, i));
                    }
                }
                1 | 2 => {
                    let (rect, response) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
                    let h = &self.s.history;
                    let days = if self.view.tab == 1 { &h.week } else { &h.month };
                    let hover =
                        response.hover_pos().and_then(|at| charts::week_hover(rect, days.len(), at.x));
                    charts::week(ui.painter(), rect, days, hover, tokens);
                    if let Some(i) = hover {
                        let (day, avg, dose) = &days[i];
                        response.on_hover_text_at_pointer(charts::week_tip(day, *avg, *dose));
                    }
                }
                _ => self.apps(ui, height, acts),
            }
        });
    }

    fn apps(&mut self, ui: &mut Ui, height: f32, acts: &mut Vec<Act>) {
        let tokens = self.tokens;
        let limit = self.limit();
        let master = self.s.reading.map_or(0.0, |r| r.volume_db - r.dip_db);
        let cal = self.s.calibration.0 + self.s.headset_db;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
        egui::ScrollArea::vertical()
            .id_salt(child.scope_id().with("hearing-apps"))
            .auto_shrink([false, false])
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let apps = match &self.s.apps {
                    None => {
                        ui.add(label("No program is playing sound.").px(12.0).tone(Tone::Muted));
                        return;
                    }
                    Some(Err(e)) => {
                        ui.add(
                            label(format!("Can't list the programs: {e}")).px(12.0).tone(Tone::Help).wrap(),
                        );
                        return;
                    }
                    Some(Ok(apps)) => apps,
                };
                if apps.is_empty() {
                    ui.add(label("No program is playing sound.").px(12.0).tone(Tone::Muted));
                }
                for app in apps {
                    ui.horizontal(|ui| {
                        ui.add(label(&app.name).px(12.0).medium().elide());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let text = if app.peak > 1e-4 {
                                // a rough estimate: the stream's peak (it already carries the app's own volume),
                                // the master volume and the calibration
                                let est =
                                    20.0 * app.peak.log10() + master + cal - lum_audio::dsp::SINE_RMS_DB;
                                format!("≈{est:.0} dB")
                            } else if app.paused {
                                "paused".into()
                            } else {
                                "quiet".into()
                            };
                            ui.add(Text::new(text).px(10.0).mono().tone(Tone::Muted));
                        });
                    });
                    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
                    let (frac, colour) = if app.peak > 1e-4 {
                        let est = 20.0 * app.peak.log10() + master + cal - lum_audio::dsp::SINE_RMS_DB;
                        (((est - 30.0) / 70.0).clamp(0.0, 1.0), charts::level_colour(est, limit))
                    } else {
                        (0.0, tokens.p.primary)
                    };
                    charts::bar(ui.painter(), bar, frac, colour, tokens);
                    let dragging =
                        self.view.dragging.as_ref().filter(|(k, _)| *k == app.key).map(|(_, v)| *v);
                    let mut value = dragging.unwrap_or((app.volume * 100.0).round());
                    let response = ui
                        .add(
                            Slider::new(&mut value, 0.0..=100.0)
                                .step(1.0)
                                .width(ui.available_width())
                                .name(&app.name),
                        )
                        .on_hover_text("This program's own volume");
                    if response.changed() {
                        acts.push(Act::AppVolume(app.key.clone(), value / 100.0));
                    }
                    if response.dragged() || response.changed() {
                        self.view.dragging = Some((app.key.clone(), value));
                    } else if dragging.is_some() && !response.dragged() {
                        self.view.dragging = None;
                    }
                    ui.add_space(8.0);
                }
            });
    }

    fn safe(&self, ui: &mut Ui, height: f32) {
        let tokens = self.tokens;
        let limit = self.limit();
        let level = self.level();
        section(ui, true, (12.0, 14.0), |ui| {
            ui.horizontal(|ui| {
                heading(ui, "SAFE TIME PER DAY");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add(
                        Text::new("NIOSH · 85 dB FOR 8 H, HALF PER +3 dB").px(10.5).mono().tone(Tone::Muted),
                    );
                });
            });
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            charts::safe_time(ui.painter(), rect, level, limit, tokens);
            let mut job = LayoutJob::default();
            for (i, db) in (85..113).step_by(3).enumerate() {
                let muted = TextFormat {
                    font_id: tokens.font(10.0, Weight::Regular, true),
                    color: tokens.p.text_muted,
                    ..Default::default()
                };
                let strong = TextFormat { color: tokens.p.text_primary, ..muted.clone() };
                let gap = if i == 0 { "" } else { "    " };
                job.append(&format!("{gap}{db}\u{a0}dB\u{a0}"), 0.0, muted);
                job.append(&short_duration(safe_seconds(f64::from(db))).replace(' ', "\u{a0}"), 0.0, strong);
            }
            ui.add(egui::Label::new(job).wrap());
        });
    }

    fn controls(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let limit = self.limit();
        let width = ui.available_width();
        let row = Rect::from_min_size(ui.cursor().min + vec2(SIDE, 4.0), vec2(width - 2.0 * SIDE, 30.0));
        ui.allocate_rect(Rect::from_min_size(ui.cursor().min, vec2(width, 50.0)), Sense::hover());
        let mut child =
            ui.new_child(UiBuilder::new().max_rect(row).layout(Layout::left_to_right(Align::Center)));
        child.spacing_mut().item_spacing.x = 10.0;
        let current = MODES.iter().position(|(m, _)| *m == self.settings.mode).unwrap_or(0);
        let labels: Vec<&str> = MODES.iter().map(|(_, l)| *l).collect();
        if let Some(i) = segmented(&mut child, &labels, current) {
            acts.push(Act::Mode(MODES[i].0));
        }
        let text = match self.s.active.mode {
            Mode::Off => "OFF HERE".to_owned(),
            Mode::Record if self.settings.mode != Mode::Record => "RECORDING HERE".to_owned(),
            Mode::Record => "RECORDING ONLY".to_owned(),
            _ if self.s.snoozed.is_some() => "NO WARNINGS".to_owned(),
            _ => format!("LIMIT {limit:.0} dB"),
        };
        child
            .add(Text::new(text).px(11.0).mono().tone(Tone::Muted))
            .on_hover_text(format!("Limit {limit:.0} dB · volume cap {:.0} %", self.s.active.max_volume));
        child.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(Button::ghost("Calibrate…")).clicked() {
                acts.push(Act::Calibrate);
            }
        });
    }
}

impl Module for HearingModule {
    fn key(&self) -> &'static str {
        "hearing"
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.settings = settings_of(cx.settings);
        let files = Files {
            data: self.services.data_file("hearing.json"),
            dips: self.services.data_file("hearing_dips.json"),
        };
        let monitor = if self.live { lum_audio::system_monitor() } else { Box::new(NoMonitor) };
        let wake = self.services.clone();
        let tell = self.services.clone();
        let hooks = Hooks {
            changed: Box::new(move || wake.wake()),
            notice: Box::new(move |n| {
                tell.send(match n {
                    Notice::Notify(text) => Request::Notify { title: TITLE.into(), text, ms: 4000 },
                    Notice::Toast(text) => Request::Toast { title: TITLE.into(), text, ms: 8000 },
                    Notice::Event { name, text } => Request::Emit { name: name.into(), text },
                })
            }),
        };
        self.service = Some(Hearing::start(files, self.settings.clone(), monitor, hooks)?);
        self.wants = Wants::default();
        if cx.shows_on_start("hearing") {
            self.toggle();
        }
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        // the thread puts back any dip before it ends
        if let Some(mut s) = self.service.take() {
            s.stop();
        }
        self.panel.close();
        self.calibrate = None;
        self.ask = None;
        self.snapshot = Snapshot::default();
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.settings = settings_of(cx.settings);
        self.send(Command::Settings(self.settings.clone()));
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![self.inbox.action("toggle", "Hearing Guard panel", || Cmd::Toggle)]
    }
}

impl UiModule for HearingModule {
    fn binds(&self) -> Vec<Bind> {
        vec![Bind { setting: "hotkey", id: "toggle", label: "hearing guard panel" }]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "toggle" {
            self.inbox.push(Cmd::Toggle);
        }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("hearing")
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("toggle".into(), "Hearing Guard panel".into())]
    }

    fn chips(&self) -> Vec<(String, String)> {
        let level =
            self.service.as_ref().and_then(|s| s.with(|s| (s.display_level, s.dose))).unwrap_or_default();
        match level {
            (Some(db), dose) if db >= AUDIBLE_DB => {
                vec![("🎧".into(), format!("{db:.0} dB · {:.0} % of today's dose", dose * 100.0))]
            }
            _ => Vec::new(),
        }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Toggle => self.toggle(),
                Cmd::Export(path) => self.send(Command::Export(path)),
            }
        }
        if self.service.is_none() {
            return;
        }
        let pass = crate::window::root_pass(cx.ctx);
        self.update_wants(pass);
        if !(self.panel.is_open() || self.calibrate.is_some() || self.ask.is_some()) {
            return;
        }
        if let Some(service) = &self.service {
            self.snapshot = service.snapshot();
        }
        let tokens = cx.tokens.clone();
        let mut acts = Vec::new();
        let mut menu_acts = Vec::new();
        if self.panel.is_open() {
            let mut panel = self.panel.clone();
            let snoozed = self.snapshot.snoozed;
            let (s, settings, view) = (&self.snapshot, &self.settings, &mut self.panel_view);
            let response = panel.show_with(
                cx.ctx,
                |ui| {
                    let more = ui.add(IconButton::new("⋯").ghost().tooltip("More"));
                    egui::Popup::menu(&more).show(|ui| HearingModule::more_menu(ui, snoozed, &mut menu_acts));
                },
                |ui| {
                    let rect = ui.max_rect();
                    acts.extend(Body { s, settings, view, tokens: &tokens }.show(ui, rect));
                },
            );
            if response.escape {
                panel.close();
            }
            self.panel = panel;
        }
        acts.append(&mut menu_acts);
        for act in acts {
            self.act(act);
        }
        self.calibration(cx.ctx);
        if let Some(ask) = self.ask.as_mut() {
            match ask.show(cx.ctx) {
                Outcome::Open => return,
                Outcome::Accepted(_) => self.send(Command::ResetToday),
                _ => {}
            }
            self.ask = None;
        }
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        if self.service.is_none() {
            return PageFrame::default();
        }
        self.page_pass = crate::window::root_pass(cx.ctx);
        self.update_wants(self.page_pass);
        if let Some(service) = self.service.as_ref().filter(|_| !self.panel.is_open()) {
            self.snapshot = service.snapshot();
        }
        let tokens = cx.tokens.clone();
        let card = Rect::from_min_size(
            rect.min + vec2(24.0, 16.0),
            vec2(460.0f32.min(rect.width() - 48.0), (rect.height() - 32.0).max(120.0)),
        );
        ui.painter().rect_filled(card, tokens.r(), tokens.p.bg_card);
        ui.painter().rect_stroke(
            card,
            tokens.r(),
            Stroke::new(1.0, tokens.p.border),
            egui::StrokeKind::Inside,
        );
        let (s, settings, view) = (&self.snapshot, &self.settings, &mut self.page_view);
        let acts = Body { s, settings, view, tokens: &tokens }.show(ui, card.shrink(1.0));
        let busy = self.calibrate.is_some() || self.ask.is_some();
        for act in acts {
            self.act(act);
        }
        PageFrame { busy }
    }

    fn reset_page(&mut self) {
        self.page_view = View::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lum_audio::output::{Device, Reading, Source};
    use lum_audio::service::History;

    fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }

    fn body_texts(s: &Snapshot, tab: usize) -> Vec<String> {
        let ctx = egui::Context::default();
        let tokens = Tokens::of(&ctx);
        let mut view = View { tab, ..View::default() };
        let settings = GuardSettings::default();
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(440.0, 820.0));
        let input = egui::RawInput { screen_rect: Some(rect), ..Default::default() };
        let output = crate::headless_pass(&ctx, input, |ui| {
            Body { s, settings: &settings, view: &mut view, tokens: &tokens }.show(ui, rect);
        });
        let mut out = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut out);
        }
        out
    }

    #[test]
    fn the_chip_icon_is_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        let font = crate::fonts::font(14.0, crate::fonts::Weight::Regular, false);
        assert!(ctx.fonts_mut(|f| f.has_glyph(&font, '🎧')));
        assert!(!ctx.fonts_mut(|f| f.has_glyph(&font, '\u{10FFFD}')));
    }

    #[test]
    fn the_stats_line_like_python() {
        let tokens = Tokens::of(&egui::Context::default());
        let settings = GuardSettings::default();
        let history = History { average: Some(71.6), peak: Some(88.2), ..History::default() };
        let mut s = Snapshot { history, ..Snapshot::default() };
        let mut view = View::default();
        assert_eq!(
            Body { s: &s, settings: &settings, view: &mut view, tokens: &tokens }.stats(),
            "AVG 72 · PEAK 88"
        );
        view.tab = 1;
        assert_eq!(
            Body { s: &s, settings: &settings, view: &mut view, tokens: &tokens }.stats(),
            "NOTHING YET"
        );
        s.history.week = vec![("a".into(), None, 0.5), ("b".into(), None, 1.5), ("c".into(), None, 0.0)];
        assert_eq!(
            Body { s: &s, settings: &settings, view: &mut view, tokens: &tokens }.stats(),
            "AVG DOSE 100 % · 1 DAY OVER"
        );
        view.tab = 3;
        assert_eq!(
            Body { s: &s, settings: &settings, view: &mut view, tokens: &tokens }.stats(),
            "LOUDEST FIRST"
        );
        assert!(body_texts(&s, 0).iter().any(|t| t == "AVG 72 · PEAK 88"));
        s.device = Some(Device { id: "x".into(), name: "Headphones".into(), ..Device::default() });
        s.reading = Some(Reading {
            level: Some(-20.0),
            secs: 0.2,
            source: Source::Loopback,
            volume_db: -10.0,
            volume_pct: 68.0,
            muted: false,
            dip_db: -4.0,
        });
        s.display_level = Some(91.0);
        for tab in 0..4 {
            let texts = body_texts(&s, tab);
            assert!(texts.iter().any(|t| t.contains("91")), "tab {tab}: {texts:?}");
        }
    }

    /// The month's chart and what can be chosen for one output.
    #[test]
    fn the_month_and_the_output_s_own_settings() {
        use egui_kittest::kittest::Queryable;
        let month = (1..=30).map(|d| (format!("2026-11-{d:02}"), Some(70.0), f64::from(d % 7) / 5.0));
        let history = History { month: month.collect(), ..History::default() };
        let device = Device { id: "x".into(), name: "Card · Speakers".into(), ..Device::default() };
        let s = Snapshot { history, device: Some(device), speakers: true, ..Snapshot::default() };
        let acts = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let got = acts.clone();
        let mut view = View { tab: 2, ..View::default() };
        let mut ready = false;
        let builder = egui_kittest::Harness::builder().with_size(vec2(440.0, 820.0));
        let builder = if cfg!(target_os = "linux") { builder.wgpu() } else { builder };
        let mut h = builder.build_ui(move |ui| {
            if !std::mem::replace(&mut ready, true) {
                crate::fonts::install(ui.ctx());
                crate::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
            }
            let tokens = Tokens::of(ui.ctx());
            let (settings, rect) = (GuardSettings::default(), ui.max_rect());
            ui.painter().rect_filled(rect, 0.0, tokens.p.bg_base);
            let body = Body { s: &s, settings: &settings, view: &mut view, tokens: &tokens };
            got.borrow_mut().extend(body.show(ui, rect));
        });
        h.run();
        h.get_by_label("This output: speakers…").click();
        h.run();
        if cfg!(target_os = "linux") {
            let options = egui_kittest::SnapshotOptions::new().threshold(1.5).max_failed_pixels(600);
            h.snapshot_options("hearing_output_dark", &options);
        }
        h.get_by_label("Headphones").click();
        h.run();
        let own = Own { speakers: Some(false), ..Own::default() };
        assert_eq!(*acts.borrow(), [Act::Own(own)]);
    }
}
