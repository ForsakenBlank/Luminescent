//! Atlas Sync (Python's `modules/atlas_sync.py`): swaps notes and timer time with the Atlas app on your phone (or
//! another PC) over Wi-Fi.
//!
//! Press "Let Atlas connect", then in Atlas open Sync and type the address and code shown here. Atlas compares
//! both sides and lists every change before anything is written. The protocol and what is remembered between
//! syncs are lum-atlas's; its host thread reaches the notes through the app ([`Request::Atlas`]), which keeps them.
//! Atlas's events and tasks also become desktop notifications, like the phone shows.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Align, Layout, Rect, Ui, vec2};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lum_atlas::notices::{self, Rules};
use lum_atlas::{Change, Host, Local, Snapshot, Store, SyncError};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::settings::Settings;
use lum_platform::power;

use crate::dialog::AskDialog;
use crate::fonts::Weight;
use crate::module::{AtlasCall, AtlasJob};
use crate::panel::{FloatingPanel, Geometry};
use crate::text::{Text, caps};
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, IconButton};
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

pub const INTRO: &str =
    "Swap notes and timer time with Atlas on your phone. Both need to be on the same Wi-Fi.";
pub const CONNECT: &str = "Let Atlas connect";
pub const STOP: &str = "Stop";
/// How long the host thread waits for the app to hand over or save the notes.
const APP_WAIT: Duration = Duration::from_secs(60);
/// The calendar is looked at again at least this often, in case the computer slept past a notice.
const LONGEST_NAP: Duration = Duration::from_secs(15 * 60);

#[derive(Debug)]
enum Cmd {
    Show,
    Host,
    Status(String),
    WrongCode(String),
    Addresses(Vec<String>),
    CalendarChanged,
}

/// The host thread's way to the app: questions go out as requests and it waits for the answers.
struct Bridge {
    services: Services,
    inbox: Inbox<Cmd>,
}

impl Local for Bridge {
    fn read(&self) -> Result<Snapshot, SyncError> {
        let (answer, wait) = mpsc::channel();
        self.services.send(Request::Atlas(AtlasCall::new(AtlasJob::Read(answer))));
        wait.recv_timeout(APP_WAIT).map_err(|_| SyncError::new("Luminescent is busy, try again"))
    }

    fn write(&self, change: Change) -> Result<(), SyncError> {
        let (done, wait) = mpsc::channel();
        self.services.send(Request::Atlas(AtlasCall::new(AtlasJob::Write(change, done))));
        wait.recv_timeout(APP_WAIT).map_err(|_| SyncError::new("Luminescent is busy, try again"))?;
        self.inbox.push(Cmd::CalendarChanged);
        Ok(())
    }

    fn status(&self, text: &str) {
        self.inbox.push(Cmd::Status(text.to_owned()));
    }

    fn wrong_code(&self, text: &str) {
        self.inbox.push(Cmd::WrongCode(text.to_owned()));
    }
}

pub struct AtlasModule {
    services: Services,
    inbox: Inbox<Cmd>,
    port: u16,
    panel: Option<FloatingPanel>,
    store: Option<Arc<Mutex<Store>>>,
    host: Option<Host>,
    last_status: String,
    /// `None` while they are looked up.
    addresses: Option<Vec<String>>,
    /// Hosting ends by itself after this long without a sync.
    stop_after: Option<Duration>,
    /// When hosting began, or Atlas last did something. On the clock that goes on while the computer sleeps.
    last_used: Instant,
    last_line: String,
    error: Option<AskDialog>,
    notify_calendar: bool,
    rules: Rules,
    check_at: Option<Instant>,
}

impl std::fmt::Debug for AtlasModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AtlasModule").field("hosting", &self.hosting()).finish_non_exhaustive()
    }
}

impl AtlasModule {
    pub fn new(services: &Services) -> AtlasModule {
        AtlasModule::on_port(services, lum_atlas::wire::PORT)
    }

    /// Listening on another port (0: any free one), for tests.
    pub fn on_port(services: &Services, port: u16) -> AtlasModule {
        AtlasModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            port,
            panel: None,
            store: None,
            host: None,
            last_status: String::new(),
            addresses: None,
            stop_after: Some(Duration::from_secs(10 * 60)),
            last_used: power::now(),
            last_line: String::new(),
            error: None,
            notify_calendar: true,
            rules: Rules { lead_minutes: 15, task_hour: 9, catch_up_minutes: 120 },
            check_at: None,
        }
    }

    pub fn hosting(&self) -> bool {
        self.host.as_ref().is_some_and(Host::running)
    }

    /// The code Atlas needs while hosting is on.
    pub fn code(&self) -> Option<&str> {
        self.host.as_ref().filter(|h| h.running()).map(Host::code)
    }

    /// The port it listens on while hosting is on.
    pub fn port(&self) -> Option<u16> {
        self.host.as_ref().filter(|h| h.running()).map(Host::port)
    }

    pub fn is_open(&self) -> bool {
        self.panel.as_ref().is_some_and(FloatingPanel::is_open)
    }

    pub fn status(&self) -> &str {
        &self.last_status
    }

    fn read_settings(&mut self, settings: &Settings) {
        self.notify_calendar = settings.get_bool("atlas_sync.notify_calendar", true);
        let number = |key: &str, unset: i64| settings.get_i64(key).unwrap_or(unset);
        // 0 is an answer: at the start, at midnight
        self.rules = Rules {
            lead_minutes: number("atlas_sync.lead_minutes", 15).max(0),
            task_hour: i8::try_from(number("atlas_sync.task_hour", 9).clamp(0, 23)).unwrap_or(9),
            catch_up_minutes: number("reminders.catch_up_minutes", 120).max(0),
        };
        let minutes = u64::try_from(number("atlas_sync.stop_after_minutes", 10)).unwrap_or(0);
        self.stop_after = (minutes > 0).then(|| Duration::from_secs(minutes * 60));
        self.check_at = Some(power::now());
    }

    fn show_panel(&mut self, ctx: &egui::Context) {
        self.refresh_last_line();
        if let Some(panel) = &mut self.panel {
            panel.open();
            return;
        }
        let screens = crate::window::screens();
        let screen = crate::window::cursor_screen(&screens)
            .and_then(|i| screens.get(i).cloned())
            .unwrap_or_else(|| crate::window::fallback_screen(ctx));
        let at = crate::panel::centred_on(vec2(380.0, 440.0), screen.work);
        let mut panel =
            FloatingPanel::new("atlas_sync", "Atlas Sync", Geometry { x: at.x, y: at.y, w: 380.0, h: 440.0 })
                .min_size(vec2(340.0, 380.0))
                .drag_needs_edit_mode(false);
        panel.opacity = 0.97;
        panel.open();
        self.panel = Some(panel);
    }

    fn refresh_last_line(&mut self) {
        let last = self.store.as_ref().and_then(|s| lum_atlas::host::lock(s).last_peer());
        self.last_line = match last {
            Some((name, ms)) => {
                let when = Timestamp::from_millisecond(ms)
                    .map(|t| TimeZone::system().to_datetime(t).strftime("%d %b, %H:%M").to_string())
                    .unwrap_or_default();
                format!("Last synced with {name} on {when}")
            }
            None => "Not synced yet".to_owned(),
        };
    }

    fn toggle_hosting(&mut self, ctx: &egui::Context) {
        if self.hosting() {
            self.stop_hosting();
        } else {
            self.start_hosting(ctx);
        }
    }

    fn start_hosting(&mut self, ctx: &egui::Context) {
        if self.hosting() {
            self.show_panel(ctx);
            return;
        }
        let Some(store) = self.store.clone() else { return };
        let bridge = Arc::new(Bridge { services: self.services.clone(), inbox: self.inbox.clone() });
        let name = lum_platform::system::hostname();
        let name = if name.is_empty() { "PC".to_owned() } else { name };
        match Host::start(store, &name, bridge, self.port) {
            Ok(host) => {
                self.host = Some(host);
                self.addresses = None;
                self.last_used = power::now();
                // the host name's addresses can take a moment to look up
                let inbox = self.inbox.clone();
                let looked_up = std::thread::Builder::new()
                    .name("atlas-addresses".into())
                    .spawn(move || inbox.push(Cmd::Addresses(lum_atlas::local_addresses(&name))));
                if let Err(e) = looked_up {
                    tracing::warn!("could not look up this computer's addresses: {e}");
                }
            }
            Err(e) => {
                self.host = None;
                self.last_status.clear();
                let text = format!("Couldn't start listening on port {}: {e}", self.port);
                self.error = Some(AskDialog::error(egui::Id::unique("atlas-error"), "Atlas Sync", &text));
            }
        }
        self.show_panel(ctx);
    }

    fn stop_hosting(&mut self) {
        if let Some(mut host) = self.host.take() {
            host.stop();
        }
        self.last_status.clear();
    }

    /// Leaving the port open for days because the panel was closed is not what anyone meant.
    fn stop_when_idle(&mut self, ctx: &egui::Context) {
        let Some(after) = self.stop_after.filter(|_| self.hosting()) else { return };
        let idle = power::now().saturating_duration_since(self.last_used);
        if idle < after {
            ctx.request_repaint_after(after - idle);
            return;
        }
        self.stop_hosting();
        self.last_status =
            format!("Stopped listening after {} minutes without a sync.", after.as_secs() / 60);
    }

    fn set_status(&mut self, text: String) {
        if text.starts_with("Synced") && !text.contains("nothing new") {
            self.services.send(Request::Notify { title: "Atlas Sync".into(), text: text.clone(), ms: 4000 });
        }
        if text.starts_with("Synced") {
            self.refresh_last_line();
        }
        self.last_status = text;
    }

    /// Desktop notifications for Atlas events about to start and tasks due today.
    fn check_calendar(&mut self, ctx: &egui::Context) {
        let Some(due) = self.check_at else { return };
        let now = power::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }
        self.check_at = None;
        let Some(store) = self.store.clone() else { return };
        if !self.notify_calendar {
            return;
        }
        let now_ms = Timestamp::now().as_millisecond();
        let check =
            notices::check(&mut lum_atlas::host::lock(&store), now_ms, self.rules, &TimeZone::system());
        for (title, text) in check.notices {
            self.services.send(Request::Toast { title, text, ms: 8000 });
        }
        if check.changed {
            let saved = std::thread::Builder::new().name("atlas-save".into()).spawn(move || {
                if let Err(e) = lum_atlas::host::lock(&store).save() {
                    tracing::warn!("could not save atlas_sync.json: {e}");
                }
            });
            if let Err(e) = saved {
                tracing::warn!("could not start saving atlas_sync.json: {e}");
            }
        }
        let wait = check
            .next_ms
            .map_or(LONGEST_NAP, |at| Duration::from_millis(u64::try_from(at - now_ms).unwrap_or(0)))
            .clamp(Duration::from_secs(1), LONGEST_NAP);
        self.check_at = Some(now + wait);
        ctx.request_repaint_after(wait);
    }

    fn body(&mut self, ui: &mut Ui, tokens: &Tokens, toggle: &mut bool, close: &mut bool) {
        let rect = ui.max_rect();
        let inner = Rect::from_min_max(rect.min + vec2(18.0, 14.0), rect.max - vec2(18.0, 18.0));
        let mut child =
            ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
        ui.add(Text::new(INTRO).px(12.0).tone(Tone::Help).wrap());
        let on = self.hosting();
        let label = if on { STOP } else { CONNECT };
        if ui.add(Button::primary(label).min_width(ui.available_width())).clicked() {
            *toggle = true;
        }
        if on {
            let first = self.addresses.as_ref().and_then(|a| a.first());
            caption(ui, "ADDRESS", first.map(String::as_str));
            let address = match &self.addresses {
                None => "Looking…".to_owned(),
                Some(none) if none.is_empty() => "No network found".to_owned(),
                Some(some) => some.join("\n"),
            };
            let job = Text::new(address).px(18.0).semibold().job(tokens);
            ui.add(egui::Label::new(job).selectable(true));
            let code = self.code().unwrap_or_default();
            caption(ui, "CODE", Some(code));
            let shown =
                format!("{} {}", code.get(..3).unwrap_or_default(), code.get(3..).unwrap_or_default());
            ui.add(Text::new(shown).px(34.0).weight(Weight::SemiBold).mono().tone(Tone::Accent));
        }
        if !self.last_status.is_empty() {
            ui.add(Text::new(self.last_status.as_str()).px(12.0).wrap());
        }
        let below = 11.0 * 2.6 + 34.0 + 20.0;
        ui.add_space((ui.available_height() - below).max(0.0));
        ui.add(Text::new(self.last_line.as_str()).px(11.0).tone(Tone::Help).wrap());
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 34.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                if ui.add(Button::ghost("Close")).clicked() {
                    *close = true;
                }
            },
        );
    }
}

/// The word over the address or the code, with a button that copies it.
fn caption(ui: &mut Ui, text: &str, copies: Option<&str>) {
    ui.horizontal(|ui| {
        ui.add(caps(text).px(10.0).semibold().tone(Tone::Muted).spacing(0.1));
        if let Some(copies) = copies {
            let tip = format!("Copy the {}", text.to_lowercase());
            if ui.add(IconButton::new("📋").size(20.0).font_px(12.0).ghost().tooltip(&tip)).clicked() {
                crate::tools::clip::copy(copies);
            }
        }
    });
}

impl Module for AtlasModule {
    fn key(&self) -> &'static str {
        "atlas_sync"
    }

    fn title(&self) -> &'static str {
        "Atlas Sync"
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        let path: PathBuf = self.services.data_file("atlas_sync.json");
        self.store = Some(Arc::new(Mutex::new(Store::open(&path))));
        self.read_settings(cx.settings);
        // the first look waits a little, so a start-up is not slowed by it
        self.check_at = Some(power::now() + Duration::from_secs(5));
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.stop_hosting();
        self.panel = None;
        self.error = None;
        self.check_at = None;
        self.store = None;
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx.settings);
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("open", "Sync with Atlas…", || Cmd::Show),
            self.inbox.action("host", CONNECT, || Cmd::Host),
        ]
    }
}

impl UiModule for AtlasModule {
    fn binds(&self) -> Vec<Bind> {
        vec![Bind { setting: "hotkey", id: "open", label: "Atlas Sync" }]
    }

    fn bind_pressed(&mut self, id: &str) {
        if id == "open" {
            self.inbox.push(Cmd::Show);
        }
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("open".into(), "Sync with Atlas…".into())]
    }

    fn desktop_event(&mut self, event: &lum_platform::desktop::DesktopEvent) {
        if matches!(event, lum_platform::desktop::DesktopEvent::Woke) && self.store.is_some() {
            self.check_at = Some(power::now());
        }
    }

    fn chips(&self) -> Vec<(String, String)> {
        if self.hosting() { vec![("⇄".into(), "Listening for Atlas".into())] } else { Vec::new() }
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Show => self.show_panel(cx.ctx),
                Cmd::Host => self.start_hosting(cx.ctx),
                Cmd::Status(text) => {
                    self.last_used = power::now();
                    self.set_status(text);
                }
                Cmd::WrongCode(text) => self.last_status = text,
                Cmd::Addresses(list) => self.addresses = Some(list),
                Cmd::CalendarChanged => self.check_at = Some(power::now()),
            }
        }
        // too many wrong codes stop the host by itself
        if self.host.as_ref().is_some_and(|h| !h.running()) {
            self.host = None;
        }
        self.stop_when_idle(cx.ctx);
        self.check_calendar(cx.ctx);

        let Some(mut panel) = self.panel.take() else { return };
        if !panel.is_open() {
            self.panel = Some(panel);
            return;
        }
        let tokens = Tokens::of(cx.ctx);
        let (mut toggle, mut close) = (false, false);
        let mut error = self.error.take();
        let response = panel.show(cx.ctx, |ui| {
            self.body(ui, &tokens, &mut toggle, &mut close);
            if let Some(dialog) = &mut error
                && dialog.show(ui.ctx()) != crate::dialog::Outcome::Open
            {
                close = false;
                error = None;
            }
        });
        let had_error = error.is_some();
        self.error = error;
        if close || (response.escape && !had_error) {
            panel.close();
        }
        self.panel = Some(panel);
        if toggle {
            self.toggle_hosting(cx.ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_glyphs_are_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        let font = crate::fonts::font(18.0, Weight::Regular, false);
        for glyph in ['📅', '✓', '⇄', '…', '·', '📋'] {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, glyph)), "{glyph} is missing");
        }
    }
}
