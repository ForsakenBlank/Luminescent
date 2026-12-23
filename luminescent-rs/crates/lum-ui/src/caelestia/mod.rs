//! Caelestia & Glass (`modules/caelestia.py`): the Caelestia shell's config files as forms, see-through windows
//! per app, and the colours of its scheme. What happens on the desktop (Hyprland rules, scheme.json, the
//! patched shell) is done by `lum-desktop`'s thread; this module is the panel and the settings it keeps.

mod colours;
mod files;
mod glass;

use std::sync::mpsc::Receiver;

use egui::{Ui, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_desktop::Places;
use lum_desktop::caelestia::{self, Watch};

use crate::module::{CaelestiaAsk, ThemeNotes};
use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::Button;
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

pub const KEY: &str = "caelestia";
pub const TITLE: &str = "Caelestia & Glass";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Files,
    Glass,
    Colours,
}

#[derive(Debug)]
enum Cmd {
    Toggle,
    Lock,
    /// The class of the window that was clicked, `None` when none was in time.
    Picked(Option<String>),
    /// The classes of the windows that are open.
    Classes(Vec<String>),
    /// What the Shell files tab's threads read or wrote.
    Files(files::Done),
    Scheme(colours::Read),
    /// Something in Caelestia's folders was written.
    Disk,
}

pub struct CaelestiaModule {
    services: Services,
    inbox: Inbox<Cmd>,
    places: Places,
    /// Whether Hyprland may be asked (not in `--smoke`).
    live: bool,
    running: bool,
    panel: FloatingPanel,
    tab: Tab,
    files: files::Files,
    glass: glass::Glass,
    colours: colours::Colours,
    notes: ThemeNotes,
    notes_rx: Option<Receiver<ThemeNotes>>,
    /// Caelestia's folders, while the panel is open.
    watch: Option<Watch>,
}

impl std::fmt::Debug for CaelestiaModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaelestiaModule").field("running", &self.running).finish_non_exhaustive()
    }
}

impl CaelestiaModule {
    /// `places` are the folders it works in: the real ones, or a stand-in home with `--smoke`.
    pub fn new(services: &Services, places: Places, live: bool) -> CaelestiaModule {
        CaelestiaModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            places,
            live,
            running: false,
            panel: FloatingPanel::new(KEY, TITLE, Geometry { x: 0.0, y: 0.0, w: 980.0, h: 660.0 })
                .min_size(vec2(720.0, 460.0))
                .drag_needs_edit_mode(false),
            tab: Tab::Files,
            files: files::Files::default(),
            glass: glass::Glass::default(),
            colours: colours::Colours::default(),
            notes: ThemeNotes::default(),
            notes_rx: None,
            watch: None,
        }
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_open()
    }

    fn open(&mut self) {
        let screens = crate::window::screens();
        let screen = crate::window::cursor_screen(&screens).or((!screens.is_empty()).then_some(0));
        if let Some(i) = screen {
            let size = vec2(self.panel.geometry.w, self.panel.geometry.h);
            let at = centred_on(size, screens[i].rect);
            (self.panel.geometry.x, self.panel.geometry.y) = (at.x, at.y);
        }
        self.panel.open();
        self.show_tab(Tab::Files);
        self.ask_notes();
        let inbox = self.inbox.clone();
        let dirs = [caelestia::config_dir(&self.places), caelestia::state_dir(&self.places)];
        self.watch = Watch::new(&dirs, move || inbox.push(Cmd::Disk));
    }

    fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
        match tab {
            Tab::Files => self.files.reload(&self.places, &self.inbox),
            Tab::Glass => {
                self.glass.reload_needed();
                self.ask_notes();
                self.fetch_classes();
            }
            Tab::Colours => self.colours.reload(&self.places, &self.inbox),
        }
    }

    fn ask_notes(&mut self) {
        let (reply, rx) = crate::module::Reply::new();
        self.notes_rx = Some(rx);
        self.services.send(Request::Caelestia(CaelestiaAsk::Themes(reply)));
    }

    /// The windows that are open, asked on a thread (Hyprland is a socket away).
    fn fetch_classes(&self) {
        if !self.live {
            return;
        }
        let inbox = self.inbox.clone();
        std::thread::spawn(move || inbox.push(Cmd::Classes(glass::open_classes())));
    }

    fn lock(&self) {
        self.services.send(Request::Caelestia(CaelestiaAsk::LockScreen));
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Toggle if self.panel.is_open() => self.panel.close(),
            Cmd::Toggle => self.open(),
            Cmd::Lock => self.lock(),
            Cmd::Picked(class) => self.glass.picked(class, &self.services),
            Cmd::Classes(list) => self.glass.classes = list,
            Cmd::Files(done) => self.files.done(done, &self.services, &self.inbox),
            Cmd::Scheme(read) => self.colours.arrived(read),
            Cmd::Disk if self.panel.is_open() => match self.tab {
                Tab::Files => self.files.disk_changed(&self.places, &self.inbox),
                Tab::Colours => self.colours.disk_changed(&self.places, &self.inbox),
                Tab::Glass => {}
            },
            Cmd::Disk => {}
        }
    }

    fn draw(&mut self, ui: &mut Ui, cx_settings: &lum_core::settings::Settings, tokens: &Tokens) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (tab, name) in [(Tab::Files, "Shell files"), (Tab::Glass, "Glass"), (Tab::Colours, "Colours")]
            {
                if ui.add(Button::ghost(name).checked(self.tab == tab)).clicked() && self.tab != tab {
                    self.show_tab(tab);
                }
            }
        });
        ui.add_space(8.0);
        match self.tab {
            Tab::Files => self.files.show(ui, &self.places, &self.inbox, tokens),
            Tab::Glass => {
                let live = self.live;
                self.glass.show(ui, cx_settings, &self.services, &self.notes, live, &self.inbox, tokens);
            }
            Tab::Colours => {
                self.colours.show(ui, &self.places, cx_settings, &self.services, &self.notes, tokens)
            }
        }
    }
}

pub(crate) fn muted(ui: &mut Ui, text: &str, px: f32) {
    ui.add(Text::new(text).px(px).tone(Tone::Muted).wrap());
}

impl Module for CaelestiaModule {
    fn key(&self) -> &'static str {
        KEY
    }

    fn title(&self) -> &'static str {
        TITLE
    }

    fn start(&mut self, _cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.running = true;
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        self.panel.close();
        self.running = false;
    }

    fn apply_settings(&mut self, _cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("open", "Caelestia shell settings and glass", || Cmd::Toggle),
            self.inbox.action("lock", "Lock the screen (Caelestia's lock screen)", || Cmd::Lock),
        ]
    }
}

impl UiModule for CaelestiaModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "hotkey", id: "open", label: "Caelestia & Glass" },
            Bind { setting: "lock_hotkey", id: "lock", label: "Lock the screen" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        match id {
            "open" => self.inbox.push(Cmd::Toggle),
            "lock" => self.inbox.push(Cmd::Lock),
            _ => {}
        }
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("open".into(), "Caelestia & Glass".into()), ("lock".into(), "Lock the screen".into())]
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        let mut disk = false;
        for cmd in self.inbox.take() {
            // one save is several events; one look is enough
            if matches!(cmd, Cmd::Disk) && std::mem::replace(&mut disk, true) {
                continue;
            }
            self.handle(cmd);
        }
        if let Some(notes) = self.notes_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.notes = notes;
            self.notes_rx = None;
        }
        if !self.running || !self.panel.is_open() {
            self.watch = None;
            return;
        }
        let tokens = cx.tokens.clone();
        let mut panel = self.panel.clone();
        let response = panel.show(cx.ctx, |ui| self.draw(ui, cx.settings, &tokens));
        if response.escape {
            panel.close();
        }
        self.panel = panel;
    }
}
