//! Caelestia & Glass (`modules/caelestia.py`): the Caelestia shell's config files as forms, see-through windows
//! per app, and the colours of its scheme. What happens on the desktop (Hyprland rules, scheme.json, the
//! patched shell) is done by `lum-desktop`'s thread; this module is the panel and the settings it keeps.

mod colours;
mod files;
mod glass;
mod options;

pub(crate) use glass::open_classes;

use std::sync::mpsc::Receiver;

use egui::{Id, Response, Sense, Stroke, StrokeKind, Ui, vec2};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_desktop::caelestia::{self, Watch, shell};
use lum_desktop::{Places, Tools};

use crate::module::{CaelestiaAsk, ThemeNotes};
use crate::panel::{FloatingPanel, Geometry, centred_on};
use crate::picker::{ColourDialog, Picked, PickerKind};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::Button;
use crate::{Bind, Inbox, Request, Services, UiCx, UiModule};

pub const KEY: &str = "caelestia";
pub const TITLE: &str = "Caelestia & Glass";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Options,
    Files,
    Glass,
    Colours,
}

#[derive(Debug)]
enum Cmd {
    Toggle,
    Lock,
    /// One of [`shell::TOOLS`], by its place in the list.
    Tool(usize),
    /// The class of the window that was clicked, `None` when none was in time.
    Picked(Option<String>),
    /// The classes of the windows that are open.
    Classes(Vec<String>),
    /// What the Shell files tab's threads read or wrote.
    Files(files::Done),
    Scheme(colours::Read),
    Options(options::Done),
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
    options: options::Page,
    files: files::Files,
    glass: glass::Glass,
    colours: colours::Colours,
    notes: ThemeNotes,
    notes_rx: Option<Receiver<ThemeNotes>>,
    /// Caelestia's folders, while the panel is open.
    watch: Option<Watch>,
    picker: ColourDialog,
    /// The colour the picker was opened on, to put back on Cancel.
    picked_from: String,
}

/// A click on a colour, on its way to the picker.
#[derive(Debug, Clone, Default)]
struct Pick {
    /// `scheme:primary` or `file:border.colour`
    target: String,
    name: String,
    hex: String,
}

fn pick_id() -> Id {
    Id::unique("caelestia-pick")
}

/// The square that shows a colour; a click opens the colour picker on it.
pub(crate) fn colour_chip(ui: &mut Ui, hex: &str, target: &str, name: &str, tokens: &Tokens) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::click());
    ui.painter().rect_filled(rect, tokens.p.chip(5.0), colours::colour32(hex));
    let edge = if response.hovered() { tokens.p.primary } else { tokens.p.border };
    ui.painter().rect_stroke(rect, tokens.p.chip(5.0), Stroke::new(1.0, edge), StrokeKind::Inside);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Pick {name}")));
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.clicked() {
        let pick = Pick { target: target.to_owned(), name: name.to_owned(), hex: hex.to_owned() };
        ui.ctx().data_mut(|d| d.insert_temp(pick_id(), pick));
    }
    response
}

/// `hex` as see-through as `old` was (`#RRGGBBAA`); the picker knows only solid colours.
pub(crate) fn with_alpha_of(hex: &str, old: &str) -> String {
    let alpha = if old.len() == 9 { old.get(7..).unwrap_or("") } else { "" };
    format!("{}{alpha}", hex.get(..7).unwrap_or(hex))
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
            tab: Tab::Options,
            options: options::Page::default(),
            files: files::Files::default(),
            glass: glass::Glass::default(),
            colours: colours::Colours::default(),
            notes: ThemeNotes::default(),
            notes_rx: None,
            watch: None,
            picker: ColourDialog::new(services.data_file("picker.json"), services.data_file("colours.json")),
            picked_from: String::new(),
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
        self.options.opened();
        self.show_tab(Tab::Options);
        self.ask_notes();
        let inbox = self.inbox.clone();
        let dirs = [caelestia::config_dir(&self.places), caelestia::state_dir(&self.places)];
        self.watch = Watch::new(&dirs, move || inbox.push(Cmd::Disk));
    }

    fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
        match tab {
            Tab::Options => {
                self.options.reload(&self.places, &self.inbox);
                self.ask_notes();
            }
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

    /// Asks Caelestia for one of its own things, on a thread: its command is a Python program that takes a moment.
    fn use_tool(&self, index: usize) {
        let Some(tool) = shell::TOOLS.get(index).filter(|_| self.live) else { return };
        if tool.shows {
            self.services.send(Request::HideOverlay);
        }
        let services = self.services.clone();
        std::thread::spawn(move || {
            if let Err(text) = shell::run(&Tools::system(), tool) {
                services.send(Request::Notify { title: TITLE.into(), text, ms: 5000 });
            }
        });
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Toggle if self.panel.is_open() => self.panel.close(),
            Cmd::Toggle => self.open(),
            Cmd::Lock => self.lock(),
            Cmd::Tool(index) => self.use_tool(index),
            Cmd::Picked(class) => self.glass.picked(class, &self.services),
            Cmd::Classes(list) => self.glass.classes = list,
            Cmd::Files(done) => self.files.done(done, &self.services, &self.inbox),
            Cmd::Options(done) => self.options.done(done, &self.services),
            Cmd::Scheme(read) => self.colours.arrived(read),
            Cmd::Disk if self.panel.is_open() => match self.tab {
                Tab::Options => self.options.reload(&self.places, &self.inbox),
                Tab::Files => self.files.disk_changed(&self.places, &self.inbox),
                Tab::Colours => self.colours.disk_changed(&self.places, &self.inbox),
                Tab::Glass => {}
            },
            Cmd::Disk => {}
        }
    }

    /// Opens the picker on a colour that was clicked, and brings back what is picked.
    fn pick_colours(&mut self, ctx: &egui::Context) {
        if let Some(pick) = ctx.data_mut(|d| d.remove_temp::<Pick>(pick_id()))
            && let Some(start) = lum_theme::Rgb::parse(pick.hex.get(..7).unwrap_or(&pick.hex))
        {
            self.picked_from = start.hex();
            let near = self.panel.geometry.rect();
            self.picker.open(&pick.target, &pick.name, Picked::Colour(start), false, near);
        }
        for event in self.picker.show(ctx) {
            let hex = match event.kind {
                PickerKind::Live(v) | PickerKind::Done(v) => v.first().hex(),
                PickerKind::Cancelled => self.picked_from.clone(),
            };
            match event.target.split_once(':') {
                Some(("scheme", key)) => self.colours.set(key, &hex, ctx.input(|i| i.time)),
                Some(("option", key)) => self.options.picked(key, &hex),
                Some(("file", path)) => self.files.picked(path, &hex),
                _ => {}
            }
        }
    }

    fn draw(&mut self, ui: &mut Ui, cx_settings: &lum_core::settings::Settings, tokens: &Tokens) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (tab, name) in [
                (Tab::Options, "Settings"),
                (Tab::Glass, "Glass"),
                (Tab::Colours, "Colours"),
                (Tab::Files, "Shell files"),
            ] {
                if ui.add(Button::ghost(name).checked(self.tab == tab)).clicked() && self.tab != tab {
                    self.show_tab(tab);
                }
            }
        });
        ui.add_space(8.0);
        match self.tab {
            Tab::Options => self.options.show(ui, &self.notes.shell, tokens),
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
    ui.add(Text::new(text).px(px).tone(Tone::Help).wrap());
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
        let own = [
            self.inbox.action("open", "Caelestia shell settings and glass", || Cmd::Toggle),
            self.inbox.action("lock", "Lock the screen (Caelestia's lock screen)", || Cmd::Lock),
        ];
        let tools = shell::TOOLS.iter().enumerate();
        own.into_iter()
            .chain(tools.map(|(i, tool)| self.inbox.action(tool.id, tool.label, move || Cmd::Tool(i))))
            .collect()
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
            self.options.write(cx.ctx, &self.places, &self.inbox, true);
            self.picker.close();
            self.colours.put_back(&self.services);
            return;
        }
        let tokens = cx.tokens.clone();
        let mut panel = self.panel.clone();
        let response = panel.show(cx.ctx, |ui| self.draw(ui, cx.settings, &tokens));
        if response.escape {
            panel.close();
        }
        self.panel = panel;
        self.pick_colours(cx.ctx);
        self.options.write(cx.ctx, &self.places, &self.inbox, false);
        self.colours.preview(cx.ctx, cx.settings, &self.services);
    }
}
