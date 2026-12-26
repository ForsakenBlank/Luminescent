//! The drawing side of a module (D12): lum-core's [`Module`] knows nothing about windows, so a module that
//! shows something implements [`UiModule`] as well, and the app's host holds `dyn UiModule`s.
//!
//! A module's actions, hotkeys and the app's answers all reach it through its [`Inbox`]: they may come from
//! any thread, so they queue a command and wake the UI, and the module takes its commands at the top of
//! `show`. What a module wants from the rest of the app (a card, an event, the overlay closed) goes the other
//! way as a [`Request`] through [`Services`].

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lum_core::actions::Action;
use lum_core::module::Module;
use lum_core::settings::Settings;

use crate::anim::Motion;
use crate::overlay::PageFrame;
use crate::palette::Entry;
use crate::theme::Tokens;

/// What a module gets while it draws.
pub struct UiCx<'a> {
    pub ctx: &'a egui::Context,
    pub settings: &'a Settings,
    pub tokens: Arc<Tokens>,
    pub motion: Arc<Motion>,
    pub choices: Choices<'a>,
}

/// What a reminder can switch to, run or open: ids and names. Only filled in where the page of Reminders is drawn.
#[derive(Debug, Clone, Copy, Default)]
pub struct Choices<'a> {
    pub themes: &'a [(String, String)],
    pub items: &'a [(String, String)],
    pub notes: &'a [(String, String)],
}

impl<'a> UiCx<'a> {
    pub fn new(ctx: &'a egui::Context, settings: &'a Settings) -> UiCx<'a> {
        UiCx { ctx, settings, tokens: Tokens::of(ctx), motion: Motion::of(ctx), choices: Choices::default() }
    }
}

/// A hotkey a module owns: the setting inside its section that holds the key, the id it is told with when
/// the key is pressed, and the label the cheat sheet and the activity log use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bind {
    pub setting: &'static str,
    pub id: &'static str,
    pub label: &'static str,
}

/// What a module asks of the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    HideOverlay,
    /// The overlay and the palette go at once: a tool is about to take a picture of the screen.
    ClearScreen,
    OpenSettings(String),
    /// A page of the overlay.
    OpenPage(String),
    Notify {
        title: String,
        text: String,
        ms: u32,
    },
    /// A card that always shows, whatever Show notifications says (reminders, finished timers).
    Toast {
        title: String,
        text: String,
        ms: u32,
    },
    /// The same with up to three buttons, each its words and an action to run (`timer:silence`).
    ToastWith {
        title: String,
        text: String,
        ms: u32,
        actions: Vec<(String, String)>,
    },
    Emit {
        name: String,
        text: String,
    },
    /// A card that is written over by the next one with the same key, with a bar (0 to 1): the brightness while its
    /// keys are pressed.
    Level {
        key: &'static str,
        title: String,
        text: String,
        level: f32,
    },
    /// A card that says something is being done, until [`Request::WorkDone`] with the same key or for `ms` at most.
    Working {
        key: &'static str,
        title: String,
        text: String,
        ms: u32,
    },
    WorkDone(&'static str),
    /// Counts in the usage file ("tools", a key and what to call it).
    Usage {
        kind: String,
        key: String,
        label: String,
    },
    /// A line for the Today page's log, with how long it took when that is known.
    Activity {
        kind: String,
        label: String,
        secs: Option<f64>,
    },
    /// The tray's tooltip (running timers) and the chips on the overlay need drawing again.
    StatusChanged,
    /// A to-do item's due date changed: Reminders keeps its reminder in step.
    TodoReminder(lum_core::notes::TodoSync),
    /// Add, replace, remove or switch off a reminder in the list in Settings.
    ReminderEdit(lum_calc::reminder::Edit),
    /// Switch to the theme with this id (a reminder that changes the theme at a set time).
    ApplyTheme(String),
    /// Runs a dashboard item, as if it was double-clicked.
    RunItem(String),
    /// The Notes panel on that note.
    OpenNote(String),
    /// A timer that runs straight away.
    StartTimer {
        ms: f64,
        label: String,
    },
    /// A desktop notification and nothing else: no card of ours, whatever the notification style is.
    SystemNotice {
        title: String,
        text: String,
        ms: u32,
    },
    /// Press a key combination in the window that has the keyboard (Snippets pasting). With
    /// `release_modifiers`, keys the person is still holding are let go of first.
    SendKeys {
        combo: String,
        release_modifiers: bool,
    },
    /// Everything the command palette has, and your own keybinds, for the quick ring.
    Entries(Reply<Vec<crate::palette::Entry>>),
    /// Does what such an entry does.
    RunEntry(Box<crate::palette::Entry>),
    /// Puts a wallpaper on the desktop, on one monitor only when there is a name.
    Wallpaper {
        path: String,
        monitor: Option<String>,
    },
    /// Whether one monitor can have a wallpaper of its own.
    WallpaperMonitors(Reply<bool>),
    /// The active theme brings this wallpaper from now on.
    ThemeWallpaper(String),
    /// A theme in these colours (`primary`, `bg`, `text`) that brings this wallpaper, switched to.
    ThemeFromPicture {
        name: String,
        roles: serde_json::Map<String, serde_json::Value>,
        wallpaper: String,
    },
    /// One of Hyprland's options was changed somewhere else than in System Settings, which puts its own back after a
    /// config reload: it has to know the new value.
    KeepOption {
        key: String,
        value: serde_json::Value,
    },
    /// Store a setting quietly, as the Settings page would (the folder picked on the Clipboard page).
    SetSetting {
        key: String,
        value: serde_json::Value,
    },
    /// The active theme gets this colour (`#RRGGBB`) as its accent.
    ThemeAccent(String),
    /// A new theme around this colour, applied straight away.
    ThemeFromColour {
        colour: String,
        light: bool,
    },
    /// Atlas Sync wants the notes, the activity log and the theme, or has a change to make to them.
    Atlas(AtlasCall),
    /// The active board's boxes that take items, as (id, title), for "Save to Dashboard…".
    DashboardBoxes(Reply<Vec<(String, String)>>),
    /// An item for a box (`None`: a new "Commands" box, when there is none to put it in).
    DashboardAdd {
        tab: Option<String>,
        item: serde_json::Map<String, serde_json::Value>,
    },
    /// Every hotkey Luminescent has registered, for the Keybinds panel.
    Hotkeys(Reply<Vec<HotkeyRow>>),
    /// Every module's actions as (`notes:new`, "Notes: New note"), for My keybinds' "Use a Luminescent tool".
    Tools(Reply<Vec<(String, String)>>),
    /// Run an action (`notes:new`), as the palette would.
    RunAction(String),
    /// Ignore every hotkey while a new one is being recorded, so the keys reach the recorder.
    SuspendKeys(bool),
    /// Game mode went on or off (`general.pause_hotkeys_in_game`).
    GameMode(bool),
    /// Keys this module has only while it is in use (Doodle's tools while you draw), in place of the ones it had. A key
    /// something else has is left out without a word.
    ToolKeys {
        owner: &'static str,
        binds: Vec<FixedBind>,
    },
    /// Tell this module ([`UiModule::keys_released`]) when every key of this combo is let go; `None` stops.
    /// One combo at a time for the whole app, shared with the cheat sheet.
    WatchRelease {
        owner: &'static str,
        combo: Option<String>,
    },
    /// Store a setting and apply it, as Save & Apply would: modules bind their hotkeys again.
    SaveSetting {
        key: String,
        value: serde_json::Value,
    },
    /// Caelestia & Glass wants something done on the desktop or asks about the themes.
    Caelestia(CaelestiaAsk),
}

/// What Caelestia & Glass asks of the app.
#[derive(Debug, Clone, PartialEq)]
pub enum CaelestiaAsk {
    /// The glass rules, the blur or the every-app opacity changed (already stored): apply them now.
    Glass,
    /// Colours edited on the Colours page go into scheme.json.
    Colours(Vec<(String, String)>),
    /// More of them right after others (the live preview): no second backup.
    MoreColours(Vec<(String, String)>),
    /// The extras (pictures for the lyrics and the lock screen) on or off; Caelestia restarts once.
    Extras(bool),
    LockScreen,
    /// The active theme's name and glass settings, and every theme as (id, name).
    Themes(Reply<ThemeNotes>),
    /// A theme keeps these colours for Caelestia, written whenever it is applied.
    KeepForTheme {
        id: String,
        colours: Vec<(String, String)>,
    },
    /// A theme in Caelestia's colours, switched to.
    ThemeFromScheme(Vec<(String, String)>),
}

/// What the Caelestia page needs to know about the themes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThemeNotes {
    pub active_name: String,
    /// The active theme's own `glass` key.
    pub glass: serde_json::Map<String, serde_json::Value>,
    /// The keys of shell.json the active theme sets.
    pub shell: Vec<String>,
    pub themes: Vec<(String, String)>,
}

/// One of Luminescent's hotkeys: its combo, who registered it (`notes`, `launcher`, `mykeys`), what it does,
/// and what that owner is called ("Notes").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyRow {
    pub combo: String,
    pub owner: String,
    pub label: String,
    pub owner_title: String,
    /// Why it does not work, for one of your own keybinds that could not be registered.
    pub refused: String,
}

/// The owner Luminescent registers your own keybinds under (Keybinds → My keybinds).
pub const MY_KEYS: &str = "mykeys";

/// One of your own keybinds, registered under [`MY_KEYS`]; a press comes back to the module that offered it
/// through `bind_pressed(id)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomBind {
    pub combo: String,
    pub id: String,
    /// The list's name for it ("Open Firefox").
    pub name: String,
    /// Also fires while other keys are held.
    pub always: bool,
}

/// An answer the app sends back to a module, which looks for it on its next pass.
pub struct Reply<T>(Arc<Mutex<Option<std::sync::mpsc::Sender<T>>>>);

impl<T> Reply<T> {
    pub fn new() -> (Reply<T>, std::sync::mpsc::Receiver<T>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (Reply(Arc::new(Mutex::new(Some(tx)))), rx)
    }

    pub fn send(&self, value: T) {
        if let Some(tx) = self.0.lock().ok().and_then(|mut slot| slot.take()) {
            let _ = tx.send(value);
        }
    }
}

impl<T> Clone for Reply<T> {
    fn clone(&self) -> Reply<T> {
        Reply(self.0.clone())
    }
}

impl<T> std::fmt::Debug for Reply<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reply")
    }
}

impl<T> PartialEq for Reply<T> {
    fn eq(&self, other: &Reply<T>) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What Atlas Sync's host thread asks of the app, which keeps the notes and the activity log on the UI thread.
pub enum AtlasJob {
    Read(std::sync::mpsc::Sender<lum_atlas::Snapshot>),
    Write(lum_atlas::Change, std::sync::mpsc::Sender<()>),
}

/// An [`AtlasJob`] in a request: the app takes it once and answers on the channel inside, while the host thread
/// waits for that answer.
#[derive(Clone)]
pub struct AtlasCall(Arc<Mutex<Option<AtlasJob>>>);

impl AtlasCall {
    pub fn new(job: AtlasJob) -> AtlasCall {
        AtlasCall(Arc::new(Mutex::new(Some(job))))
    }

    pub fn take(&self) -> Option<AtlasJob> {
        self.0.lock().ok()?.take()
    }
}

impl std::fmt::Debug for AtlasCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AtlasCall")
    }
}

impl PartialEq for AtlasCall {
    fn eq(&self, other: &AtlasCall) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// A key a module always wants, whatever the settings say (Doodle's Esc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixedBind {
    pub combo: String,
    pub id: &'static str,
    pub label: &'static str,
    /// The key press also reaches the app that has the keyboard.
    pub non_consuming: bool,
}

/// What happens to a module's hold key (Doodle's "hold Alt to draw").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldEvent {
    Down,
    Up,
    /// Another key went down while it was held: its name.
    Interrupted(String),
    /// The key can not be a hold key here; the reason.
    Refused(String),
}

type Wake = Arc<dyn Fn() + Send + Sync>;

/// How a module reaches the app from any thread.
#[derive(Clone)]
pub struct Services {
    data_dir: PathBuf,
    requests: Arc<Mutex<Vec<Request>>>,
    wake: Wake,
}

impl std::fmt::Debug for Services {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Services").field("data_dir", &self.data_dir).finish_non_exhaustive()
    }
}

impl Services {
    pub fn new(data_dir: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Services {
        Services { data_dir, requests: Arc::default(), wake: Arc::new(wake) }
    }

    /// For tests and the widget gallery: nothing to wake.
    pub fn detached(data_dir: PathBuf) -> Services {
        Services::new(data_dir, || {})
    }

    pub fn data_file(&self, name: &str) -> PathBuf {
        self.data_dir.join(name)
    }

    /// Puts `text` on the clipboard, on a thread, and says so under `title`.
    pub fn copy(&self, title: &str, text: String) {
        let (services, title) = (self.clone(), title.to_owned());
        std::thread::spawn(move || {
            let text = match lum_platform::clipboard::set_text(&text) {
                Ok(()) => format!("Copied: {text}"),
                Err(e) => format!("Could not copy: {e}"),
            };
            services.send(Request::Notify { title, text, ms: 2500 });
        });
    }

    pub fn wake(&self) {
        (self.wake)();
    }

    pub fn send(&self, request: Request) {
        if let Ok(mut queue) = self.requests.lock() {
            queue.push(request);
        }
        self.wake();
    }

    /// What modules asked for since the last call (the app answers them once per pass).
    pub fn take(&self) -> Vec<Request> {
        self.requests.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
    }
}

/// Commands for a module, queued from any thread (a hotkey, an action in the palette, a worker that finished).
pub struct Inbox<C> {
    queue: Arc<Mutex<VecDeque<C>>>,
    services: Services,
}

impl<C> Clone for Inbox<C> {
    fn clone(&self) -> Inbox<C> {
        Inbox { queue: self.queue.clone(), services: self.services.clone() }
    }
}

impl<C> std::fmt::Debug for Inbox<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Inbox")
    }
}

impl<C: Send + 'static> Inbox<C> {
    pub fn new(services: &Services) -> Inbox<C> {
        Inbox { queue: Arc::default(), services: services.clone() }
    }

    pub fn push(&self, command: C) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.push_back(command);
        }
        self.services.wake();
    }

    /// The same without a wake-up: for what nobody is waiting to see, taken the next time something draws.
    pub fn push_quietly(&self, command: C) {
        if let Ok(mut queue) = self.queue.lock() {
            queue.push_back(command);
        }
    }

    pub fn take(&self) -> Vec<C> {
        self.queue.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default()
    }

    /// An action that queues `make()` when it runs.
    pub fn action(&self, id: &str, label: &str, make: impl Fn() -> C + Send + Sync + 'static) -> Action {
        let inbox = self.clone();
        Action::new(id, label, move || inbox.push(make()))
    }
}

pub trait UiModule: Module {
    /// Draws the module's windows for this frame, each one it has open (a panel, a pop-up). Runs whenever
    /// the app repaints, so it must not do anything slow; a module with nothing open does nothing.
    fn show(&mut self, _cx: &mut UiCx<'_>) {}

    /// The hotkeys this module wants registered while it runs, and what to do when one is pressed.
    fn binds(&self) -> Vec<Bind> {
        Vec::new()
    }

    fn bind_pressed(&mut self, _id: &str) {}

    /// Something the desktop said: Hyprland reloaded its config, a monitor came or went.
    fn desktop_event(&mut self, _event: &lum_platform::desktop::DesktopEvent) {}

    /// Keys the module wants that are not settings (Esc while drawing).
    fn fixed_binds(&self) -> Vec<FixedBind> {
        Vec::new()
    }

    /// Your own keybinds, registered under [`MY_KEYS`] (only Keybinds has them).
    fn custom_binds(&self) -> Vec<CustomBind> {
        Vec::new()
    }

    /// The setting inside its section that holds a key it wants told about while it is held.
    fn hold_setting(&self) -> Option<&'static str> {
        None
    }

    fn hold_event(&mut self, _event: HoldEvent) {}

    /// The combo asked for with [`Request::WatchRelease`] was let go. `known` false: the system could not tell
    /// whether its keys were held, so treat it as a quick press.
    fn keys_released(&mut self, _combo: &str, _known: bool) {}

    /// The key of the overlay page this module draws (`calculator`), when it has one.
    fn page_key(&self) -> Option<&'static str> {
        None
    }

    /// Draws the page into `rect` (the overlay's panel or a dashboard box). Return `busy` while a dialog or a
    /// text box has the keyboard.
    fn page(&mut self, _ui: &mut egui::Ui, _rect: egui::Rect, _cx: &mut UiCx<'_>) -> PageFrame {
        PageFrame::default()
    }

    /// Draws one of the dashboard's small boxes into `rect`: "media", "note". `false` when it is not this module's.
    fn widget(&mut self, _ui: &mut egui::Ui, _rect: egui::Rect, _kind: &str, _cx: &mut UiCx<'_>) -> bool {
        false
    }

    /// A page that panicked is started again from scratch.
    fn reset_page(&mut self) {}

    /// Entries for the tray menu: the action's id inside this module and its label.
    fn tray_actions(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Menus of the module's own in the tray (the colour picker's Recent colours). An entry whose id starts with
    /// `row:` runs that palette row of the module.
    fn tray_menu(&self) -> Vec<lum_platform::tray::MenuItem> {
        Vec::new()
    }

    /// Lines for the tray's tooltip and the overlay's chips ("Focus: 12:30 left").
    fn status_lines(&self) -> Vec<String> {
        Vec::new()
    }

    /// Lines for the overlay's line boxes of `kind` (`media`: "Now playing"), each an icon and a line.
    fn overlay_lines(&self, _ctx: &egui::Context, _kind: &str) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Chips for the overlay's status strip, each an icon and a line ("⏰", "Fri 14:30  Stretch").
    fn chips(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Rows the palette lists whatever is typed (a calculator pin).
    fn palette_entries(&self) -> Vec<Entry> {
        Vec::new()
    }

    /// Rows that depend on what is typed (a sum, "remind me in 20m").
    fn palette_live(&self, _text: &str) -> Vec<Entry> {
        Vec::new()
    }

    /// Reminders only: sets or drops the reminder of a to-do item. `false` when this module is not Reminders.
    fn todo_reminder(&mut self, _sync: &lum_core::notes::TodoSync) -> bool {
        false
    }

    /// Every due date that is still ahead, for when Reminders is switched on after they were set.
    fn due_todos(&self) -> Vec<lum_core::notes::TodoSync> {
        Vec::new()
    }

    /// System Settings only: remembers this option of Hyprland's, to put back after a reload.
    fn keep_option(&mut self, _key: &str, _value: &serde_json::Value) {}

    /// Reminders only: its page is about to open to make a new one for this day.
    fn new_reminder_on(&mut self, _day: jiff::civil::Date) -> bool {
        false
    }

    /// Reminders only: goes off as a test (the Settings editor's "Test this reminder now"). `false` when this
    /// module is not Reminders.
    fn preview_reminder(&mut self, _rem: &serde_json::Value) -> bool {
        false
    }

    /// Runs a row this module made. `false` when the id is not one of its own.
    fn run_palette(&mut self, _id: &str, _services: &Services) -> bool {
        false
    }

    /// Timer only: a new timer panel, already running (`ms` 0: a stopwatch). `false` when this module is not
    /// Timer.
    fn start_timer(&mut self, _ms: f64, _label: &str) -> bool {
        false
    }

    /// Notes only: shows the Notes panel on that note. `false` when this module is not Notes.
    fn show_note(&mut self, _id: &str) -> bool {
        false
    }

    /// Notes only: every note's id and name, for the automation node that opens one.
    fn note_choices(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Notes only: every note as it is saved in `notes.json` (Atlas Sync reads them). `None` when this module is
    /// not Notes.
    fn notes_raw(&mut self) -> Option<Vec<serde_json::Value>> {
        None
    }

    /// Notes only: lets `change` edit the notes as saved in `notes.json`, then saves and shows the result (what
    /// Atlas Sync brought). `false` when this module is not Notes.
    fn change_notes(&mut self, _change: &mut dyn FnMut(&mut Vec<serde_json::Value>)) -> bool {
        false
    }
}
