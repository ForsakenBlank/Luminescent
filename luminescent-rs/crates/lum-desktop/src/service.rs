//! The thread that moves the desktop along with a theme: the wallpaper first, then everything that follows it.
//! One job runs at a time, in the order themes were applied; a job whose theme was replaced meanwhile stops
//! after the wallpaper, because the newer theme does the rest itself.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::caelestia::glass;
use crate::caelestia::look::{Look, StateMore};
use crate::cursor::Cursor;
use crate::places::{Places, Tools};
use crate::terminal::Terminal;
use crate::wallpaper::{Options, Wallpapers};

/// kitty reloads its config a moment after it is told to; the colours for the open terminals wait for that,
/// or kitty would paint its own over them.
const KITTY_SETTLES: Duration = Duration::from_millis(400);

mod caelestia;

/// The settings of Caelestia & Glass and what its writers remembered in them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CaelestiaConfig {
    /// The module is switched on: themes give Caelestia their colours and shell settings, glass is applied.
    pub running: bool,
    /// `caelestia.theme_apps`: Caelestia re-colours its own apps after a colour change.
    pub theme_apps: bool,
    /// `caelestia.keep_scheme_colours`: colours kept for a Caelestia scheme come back with it.
    pub keep_scheme_colours: bool,
    /// `caelestia.before_shell`: shell.json as it was before themes changed it (`null`: it had no such key).
    pub before_shell: Map<String, Value>,
    /// `caelestia.before_theme`: the scheme colours as they were before a theme changed them.
    pub before_theme: Map<String, Value>,
    /// `caelestia.scheme_colours`: colours kept per Caelestia scheme.
    pub scheme_colours: Map<String, Value>,
    pub glass: glass::Settings,
    /// `caelestia.extras`: the patched copy of the shell is in place.
    pub extras: bool,
    /// `caelestia.glow`: a theme may give Caelestia's panels a glow (it needs the extras).
    pub glow: bool,
    /// `caelestia.restore_on_off`: switching the module off gives Caelestia back what it had before the theme.
    pub restore_on_off: bool,
}

/// The 2026-12-02 extras (Settings → Overlay & Interface) and what their writers remembered.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtrasConfig {
    /// `ui.theme_cursor`: themes may change the mouse cursor.
    pub cursor: bool,
    /// `ui.cursor_before`: the cursor from before a theme changed it.
    pub cursor_before: Map<String, Value>,
    /// `ui.theme_cava`: themes may colour cava.
    pub cava: bool,
    /// `ui.cava_before`: what cava's colour keys said before a theme changed them.
    pub cava_before: Map<String, Value>,
    /// `ui.theme_cmatrix`: themes may colour cmatrix.
    pub cmatrix: bool,
}

/// The terminal settings (Settings → Overlay & Interface) and what the writers remembered in them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerminalConfig {
    /// `ui.terminal_scheme`: new terminal windows open in the theme's colours.
    pub scheme: bool,
    /// `ui.own_terminal`: your own kitty (Windows Terminal) follows the theme.
    pub own: bool,
    /// `ui.terminal_pushed`: the theme's colours are in Caelestia's sequences file.
    pub pushed: bool,
    /// `ui.fastfetch_before`: `null`, or `{"value": ...}` with the logo fastfetch had before a theme set its own.
    pub fastfetch_before: Value,
    /// A picture of the star for the Windows Terminal profile.
    pub icon_png: Option<PathBuf>,
}

/// Settings the jobs need, read when a theme is applied.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub wallpaper: Options,
    /// Settings → Overlay & Interface → Performance mode: no wallpaper changes.
    pub performance_mode: bool,
    pub terminal: TerminalConfig,
    pub caelestia: CaelestiaConfig,
    pub extras: ExtrasConfig,
}

/// What a job tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Notify {
        title: String,
        text: String,
        ms: u32,
    },
    /// A setting the desktop writers keep their memory in (what was there before a theme changed it).
    Setting {
        key: String,
        value: Value,
    },
    /// "Your own terminal follows the theme" is on but not set up: the app asks, then calls
    /// [`ThemeDesktop::link_own_terminal`] on a yes.
    AskOwnTerminal {
        name: String,
        what: String,
    },
    /// Caelestia's scheme.json changed: its Colours page shows the new ones.
    SchemeChanged,
    /// What Caelestia draws with, at the start and whenever it changes; `None` when it is not there.
    Scheme(Option<lum_theme::follow::Scheme>),
    /// Caelestia's settings were changed for a theme: its bar and border may be somewhere else now.
    ShellChanged,
    /// What the desktop has now, asked for by [`ThemeDesktop::read_now`] for the theme editor.
    Now(Box<crate::DesktopNow>),
}

#[derive(Clone)]
struct Job {
    generation: u64,
    theme: Map<String, Value>,
    config: Config,
}

enum Msg {
    Job(Job),
    /// The app started: what lives in the running desktop follows the active theme.
    Start(Job),
    /// Hyprland reloaded its config: what it threw away goes back.
    Reloaded,
    /// Settings were saved: the terminal switches follow them.
    Settings(Config),
    /// The user said yes to colouring their own terminal.
    LinkOwn(Config),
    /// Caelestia's scheme.json changed.
    SchemeChanged,
    /// Caelestia & Glass: the glass rules were changed or "Apply now" was pressed.
    Glass(Config),
    /// Caelestia & Glass: colours edited in the Colours page go into scheme.json.
    /// `true`: more on top of changes written a moment ago.
    Colours(Config, Vec<(String, String)>, bool),
    /// Caelestia & Glass: the extras (pictures for the lyrics and the lock screen) on or off.
    Extras(Config, bool),
    LockScreen,
    Now,
    /// The app is quitting: what only lives in the running Hyprland goes back. Says when it is done.
    Quit(mpsc::Sender<()>),
}

type Sink = Arc<dyn Fn(Output) + Send + Sync>;

/// The desktop writers and the thread they run on.
pub struct ThemeDesktop {
    tx: mpsc::Sender<Msg>,
    latest: Arc<AtomicU64>,
    wallpapers: Arc<Wallpapers>,
    next: u64,
}

impl ThemeDesktop {
    pub fn spawn(
        places: Places,
        tools: Tools,
        #[cfg(unix)] hypr: Option<lum_hypr::Hypr>,
        out: impl Fn(Output) + Send + Sync + 'static,
    ) -> ThemeDesktop {
        let terminal = Terminal::new(places.clone(), tools.clone());
        let cursor = Cursor::new(places.clone(), tools.clone());
        let look = Look::new(places.clone(), tools.clone());
        let worker_places = places.clone();
        let worker_tools = tools.clone();
        let wallpapers = Wallpapers::new(places, tools);
        #[cfg(unix)]
        let wallpapers = wallpapers.with_hypr(hypr);
        let wallpapers = Arc::new(wallpapers);
        let (tx, rx) = mpsc::channel::<Msg>();
        let latest = Arc::new(AtomicU64::new(0));
        let mut worker = Worker {
            wallpapers: wallpapers.clone(),
            latest: latest.clone(),
            out: Arc::new(out),
            last: None,
            terminal,
            cursor,
            look,
            places: worker_places,
            tools: worker_tools,
            config: Config::default(),
            tx: tx.clone(),
            caelestia_on: false,
            scheme_watch: None,
            scheme_pending: Arc::new(AtomicBool::new(false)),
            #[cfg(unix)]
            glass: glass::Glass::default(),
            #[cfg(unix)]
            borders: crate::borders::Borders::default(),
            #[cfg(unix)]
            hypr: wallpapers.hypr().cloned(),
        };
        let spawned = std::thread::Builder::new().name("theme-desktop".into()).spawn(move || {
            worker.recall();
            for msg in rx {
                match msg {
                    Msg::Job(job) => worker.run(job),
                    Msg::Start(job) => worker.start(job),
                    Msg::Reloaded => worker.reloaded(),
                    Msg::Settings(config) => worker.settings(config),
                    Msg::LinkOwn(config) => worker.link_own(config),
                    Msg::SchemeChanged => worker.scheme_changed(),
                    Msg::Glass(config) => worker.glass_now(config),
                    Msg::Colours(config, changes, more) => worker.apply_colours(config, &changes, more),
                    Msg::Extras(config, on) => worker.set_extras(config, on),
                    Msg::LockScreen => worker.lock_screen(),
                    Msg::Now => worker.read_now(),
                    Msg::Quit(done) => {
                        worker.quit();
                        let _ = done.send(());
                        return;
                    }
                }
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("could not start the desktop thread: {e}");
        }
        ThemeDesktop { tx, latest, wallpapers, next: 0 }
    }

    /// The wallpaper backends, for the Set wallpaper node.
    pub fn wallpapers(&self) -> Arc<Wallpapers> {
        self.wallpapers.clone()
    }

    /// A theme was applied: move the desktop along with it.
    pub fn theme_applied(&mut self, theme: Map<String, Value>, config: Config) {
        self.next += 1;
        self.latest.store(self.next, Ordering::SeqCst);
        if self.tx.send(Msg::Job(Job { generation: self.next, theme, config })).is_err() {
            tracing::warn!("the desktop thread is not running");
        }
    }

    /// The app started with this theme on.
    pub fn theme_started(&mut self, theme: Map<String, Value>, config: Config) {
        self.next += 1;
        self.latest.store(self.next, Ordering::SeqCst);
        let _ = self.tx.send(Msg::Start(Job { generation: self.next, theme, config }));
    }

    /// Hyprland reloaded its config, which throws away what was set at run time (the window borders).
    pub fn config_reloaded(&self) {
        let _ = self.tx.send(Msg::Reloaded);
    }

    /// Settings were applied: your own terminal is linked or let go, and the colours for new windows follow.
    pub fn settings_applied(&self, config: Config) {
        let _ = self.tx.send(Msg::Settings(config));
    }

    pub fn glass_now(&self, config: Config) {
        let _ = self.tx.send(Msg::Glass(config));
    }

    pub fn apply_colours(&self, config: Config, changes: Vec<(String, String)>, more: bool) {
        let _ = self.tx.send(Msg::Colours(config, changes, more));
    }

    pub fn set_extras(&self, config: Config, on: bool) {
        let _ = self.tx.send(Msg::Extras(config, on));
    }

    pub fn lock_screen(&self) {
        let _ = self.tx.send(Msg::LockScreen);
    }

    /// Reads what the desktop has now; the answer comes back as [`Output::Now`].
    pub fn read_now(&self) {
        let _ = self.tx.send(Msg::Now);
    }

    /// Puts back what the theme changed in the running Hyprland, and waits a moment for that.
    pub fn quit(&self) {
        let (done, wait) = mpsc::channel();
        if self.tx.send(Msg::Quit(done)).is_ok() && wait.recv_timeout(Duration::from_secs(1)).is_err() {
            tracing::warn!("the desktop was still busy: the theme's borders stay until Hyprland reloads");
        }
    }

    /// The answer yes to [`Output::AskOwnTerminal`].
    pub fn link_own_terminal(&self, config: Config) {
        let _ = self.tx.send(Msg::LinkOwn(config));
    }
}

struct Worker {
    wallpapers: Arc<Wallpapers>,
    latest: Arc<AtomicU64>,
    out: Sink,
    /// The newest job that went all the way through, for what a reload undoes.
    last: Option<Job>,
    terminal: Terminal,
    cursor: Cursor,
    look: Look,
    places: Places,
    tools: Tools,
    /// The settings of the newest job or settings change.
    config: Config,
    tx: mpsc::Sender<Msg>,
    caelestia_on: bool,
    scheme_watch: Option<notify::RecommendedWatcher>,
    /// A scheme.json change is already waiting to be looked at (one save makes several events).
    scheme_pending: Arc<AtomicBool>,
    #[cfg(unix)]
    glass: glass::Glass,
    #[cfg(unix)]
    borders: crate::borders::Borders,
    #[cfg(unix)]
    hypr: Option<lum_hypr::Hypr>,
}

impl Worker {
    fn run(&mut self, mut job: Job) {
        self.config = job.config.clone();
        self.theme_wallpaper(&mut job);
        if self.latest.load(Ordering::SeqCst) != job.generation {
            return;
        }
        self.theme_borders(&job.theme);
        self.theme_terminal(&job);
        self.theme_extras(&job);
        self.last = Some(job.clone());
        self.theme_caelestia(&job);
        self.keep();
    }

    /// Takes over what an earlier run (one that crashed) had changed in this Hyprland.
    fn recall(&self) {
        #[cfg(unix)]
        if let Some(hypr) = &self.hypr {
            let kept = crate::kept::read(hypr);
            self.borders.remember(&kept.borders);
            self.glass.remember(kept.decoration);
        }
    }

    /// Writes down what Hyprland had before, for a start after a crash.
    pub(super) fn keep(&self) {
        #[cfg(unix)]
        if let Some(hypr) = &self.hypr {
            let kept = crate::kept::Kept {
                hyprland: hypr.instance(),
                borders: self.borders.remembered(),
                decoration: self.glass.remembered(),
            };
            crate::kept::write(hypr, &kept);
        }
    }

    fn quit(&mut self) {
        self.scheme_watch = None;
        self.theme_borders(&Map::new());
        if self.caelestia_on {
            self.apply_glass_off();
        }
        self.keep();
    }

    fn start(&mut self, job: Job) {
        self.config = job.config.clone();
        self.theme_borders(&job.theme);
        self.theme_terminal(&job);
        self.theme_cursor(&job);
        self.last = Some(job.clone());
        self.sync_caelestia(true);
        self.tell_scheme();
        // also with the module off: a theme can follow Caelestia's colours without it
        if self.scheme_watch.is_none() {
            self.watch_scheme();
        }
        self.keep();
    }

    fn settings(&mut self, config: Config) {
        let was = std::mem::replace(&mut self.config, config.clone());
        self.sync_own_terminal(&config, true);
        let Some(job) = self.last.take() else { return };
        let job = Job { config, ..job };
        self.theme_terminal(&job);
        // unticking "Themes may change the cursor" (or cava, cmatrix) takes the theme's away at once
        let switches = |c: &Config| (c.extras.cursor, c.extras.cava, c.extras.cmatrix);
        if switches(&was) != switches(&self.config) {
            self.theme_extras(&job);
        }
        self.last = Some(job.clone());
        let was_on = self.caelestia_on;
        self.sync_caelestia(false);
        if self.caelestia_on && !was_on {
            // switched on again: the theme's look for Caelestia comes back with it
            self.theme_caelestia(&job);
        } else if self.caelestia_on
            && (was.caelestia.glow, was.performance_mode)
                != (self.config.caelestia.glow, self.config.performance_mode)
        {
            self.write_look_state(Some(&job.theme));
        }
        self.keep();
    }

    fn read_now(&self) {
        let now = crate::now::gather(
            &self.places,
            &self.tools,
            #[cfg(unix)]
            self.hypr.as_ref(),
        );
        (self.out)(Output::Now(Box::new(now)));
    }

    fn link_own(&mut self, config: Config) {
        if let Err(e) = self.terminal.link_own() {
            self.own_terminal_failed(&e);
            return;
        }
        self.push_terminal_colours(&config.terminal, true);
    }

    fn reloaded(&mut self) {
        #[cfg(unix)]
        {
            self.borders.forget();
            self.glass.forget();
            if self.caelestia_on {
                // Hyprland is still starting its config again: give it a moment, as the Python app did
                std::thread::sleep(Duration::from_millis(500));
                self.apply_glass();
            }
            if let Some(job) = self.last.take() {
                self.theme_borders(&job.theme);
                // a reload gives Hyprland the config's cursor again
                self.theme_cursor(&job);
                self.last = Some(job);
            }
            self.keep();
        }
    }

    /// The theme's window borders; a theme without them puts back the config's own.
    fn theme_borders(&self, theme: &Map<String, Value>) {
        #[cfg(unix)]
        if let Some(hypr) = &self.hypr
            && let Err(e) = self.borders.set(hypr, theme.get("borders").and_then(Value::as_object))
        {
            tracing::warn!("window borders: {e}");
        }
        #[cfg(not(unix))]
        let _ = theme;
    }

    fn setting(&self, key: &str, value: Value) {
        (self.out)(Output::Setting { key: key.to_owned(), value });
    }

    fn own_terminal_failed(&self, why: &str) {
        let name = Terminal::own_name();
        self.notify("Luminescent", format!("Could not change {name}: {why}"), 5000);
        self.setting("ui.own_terminal", Value::Bool(false));
    }

    fn notify(&self, title: &str, text: String, ms: u32) {
        (self.out)(Output::Notify { title: title.to_owned(), text, ms });
    }

    /// The theme's wallpaper. A theme with none stops only the moving wallpaper this run started.
    fn theme_wallpaper(&mut self, job: &mut Job) {
        if job.config.performance_mode {
            return;
        }
        let want = job.theme.get("wallpaper").and_then(Value::as_str).unwrap_or("");
        let path = lum_platform::runner::expand(want.trim().trim_matches('"'));
        if path.is_empty() {
            self.wallpapers.stop_animated(false);
            return;
        }
        let name = job.theme.get("name").and_then(Value::as_str).unwrap_or("this theme");
        if !std::path::Path::new(&path).exists() {
            self.notify("Luminescent", format!("The wallpaper of {name} was not found:\n{path}"), 6000);
            return;
        }
        let scheme_before = crate::caelestia::scheme::colours(&self.places);
        let opts = self.wallpaper_options(job);
        match self.wallpapers.apply(&path, &opts) {
            Err(e) => tracing::warn!("wallpaper: {e}"),
            Ok(by)
                if by == "Caelestia" && crate::caelestia::scheme::colours(&self.places) != scheme_before =>
            {
                // Caelestia made new colours from the picture: those are now what a theme without colours of its
                // own shows, not the ones from the old wallpaper
                self.config.caelestia.before_theme = Map::new();
                job.config.caelestia.before_theme = Map::new();
                self.setting("caelestia.before_theme", json!({}));
            }
            Ok(_) => {}
        }
    }

    /// The wallpaper settings with the theme's own GIF speed, when it has one and GIF speed reaches the desktop.
    fn wallpaper_options(&self, job: &Job) -> Options {
        let mut opts = job.config.wallpaper.clone();
        if opts.gif_speed.is_some()
            && let Some(own) = job.theme.get("gif_speed").and_then(Value::as_f64)
        {
            opts.gif_speed = Some(crate::gif_speed::clean(own));
        }
        opts
    }

    /// What the patched Caelestia files take besides the pictures: the GIF speed and the glow.
    pub(super) fn state_more(&self, theme: Option<&Map<String, Value>>) -> StateMore {
        let speed = theme
            .and_then(|t| {
                let job = Job { generation: 0, theme: t.clone(), config: self.config.clone() };
                self.wallpaper_options(&job).gif_speed
            })
            .or(self.config.wallpaper.gif_speed)
            .unwrap_or(1.0);
        let glow =
            theme.filter(|_| self.config.caelestia.glow && !self.config.performance_mode).and_then(|t| {
                let colour = lum_theme::Theme(t.clone()).palette().get(lum_theme::Role::Primary).hex();
                crate::caelestia::look::glow_of(t.get("caelestia").and_then(|c| c.get("extras")), &colour)
            });
        StateMore { gif_speed: speed, glow }
    }
}

/// The terminal side of a theme (`Launcher._write_terminal_scheme`).
impl Worker {
    fn theme_terminal(&mut self, job: &Job) {
        let theme = lum_theme::Theme(job.theme.clone());
        self.terminal.set_theme(theme.palette(), job.theme.get("terminal"));
        let icon = job.config.terminal.icon_png.clone();
        if let Some(png) = icon.as_ref().filter(|_| job.config.terminal.scheme) {
            // the star in the theme's accent, for the Windows Terminal profile
            let accent = theme.palette().get(lum_theme::Role::Primary);
            let star = lum_platform::tray::sparkle_icon(256, [accent.r, accent.g, accent.b]);
            let saved = image::RgbaImage::from_raw(star.size, star.size, star.rgba)
                .map(|img| img.save(png).map_err(|e| e.to_string()));
            if let Some(Err(e)) = saved {
                tracing::warn!("the terminal's icon: {e}");
            }
        }
        self.terminal.set_icon(icon);
        self.fastfetch_logo(&job.config.terminal);
        if !cfg!(windows)
            && let Err(e) = self.terminal.write_greeting()
        {
            tracing::warn!("start-up text: {e}");
        }
        if job.config.terminal.own {
            self.sync_own_terminal(&job.config, false);
        }
        self.push_terminal_colours(&job.config.terminal, true);
        if job.config.terminal.scheme {
            if let Err(e) = self.terminal.colours_on_now() {
                tracing::warn!("Windows Terminal scheme: {e}");
            }
        } else {
            self.terminal.colours_off();
        }
        lum_platform::terminal::set_theme_colours(
            self.terminal.command_line_colours().into_iter().collect(),
            self.terminal.windows_scheme_present(),
        );
    }

    /// "Your own terminal follows the theme": linked (after asking) or let go.
    fn sync_own_terminal(&mut self, config: &Config, asked: bool) {
        let linked = self.terminal.own_linked();
        let want = config.terminal.own;
        let name = Terminal::own_name();
        if want && !linked && asked {
            if !self.terminal.own_installed() {
                self.notify(
                    "Luminescent",
                    format!("{name} is not installed, so there is nothing to colour."),
                    5000,
                );
                self.setting("ui.own_terminal", Value::Bool(false));
                return;
            }
            let what = if cfg!(windows) {
                "Luminescent will give your PowerShell and Command Prompt profiles in Windows Terminal its \\
                 colours (through its own fragment file; your Terminal settings file is not edited)."
                    .to_owned()
            } else {
                "Luminescent will add one line to ~/.config/kitty/kitty.conf:\n\n    include luminescent-theme.conf\n\n\\
                 and keep luminescent-theme.conf in the theme's colours. A copy of your kitty.conf goes to \\
                 data/terminal-backups first."
                    .to_owned()
            };
            (self.out)(Output::AskOwnTerminal { name: name.to_owned(), what });
        } else if want && linked {
            if let Err(e) = self.terminal.write_own() {
                tracing::warn!("{name}: {e}");
            }
        } else if !want
            && linked
            && asked
            && let Err(e) = self.terminal.unlink_own()
        {
            self.own_terminal_failed(&e);
        }
    }

    /// The theme's colours into the file Caelestia's fish config loads in every new shell and into every open
    /// terminal, or Caelestia's own back when "your own terminal follows the theme" is off.
    fn push_terminal_colours(&mut self, config: &TerminalConfig, wait: bool) {
        if cfg!(windows) {
            return;
        }
        if config.own {
            if wait && self.terminal.own_linked() {
                std::thread::sleep(KITTY_SETTLES);
            }
            match self.terminal.push_colours() {
                Err(e) => tracing::warn!("terminal colours: {e}"),
                Ok(()) if !config.pushed => self.setting("ui.terminal_pushed", Value::Bool(true)),
                Ok(()) => {}
            }
        } else if config.pushed {
            self.terminal.give_back_colours();
            self.setting("ui.terminal_pushed", Value::Bool(false));
        }
    }

    /// The theme's start-up picture goes into fastfetch's config; a theme without one puts back whatever was
    /// there before a theme changed it.
    fn fastfetch_logo(&mut self, config: &TerminalConfig) {
        if cfg!(windows) {
            return;
        }
        let wants = self.terminal.theme().get("logo").is_some();
        let before = &config.fastfetch_before;
        if wants {
            if before.is_null() {
                let was = self.terminal.fastfetch_logo();
                if was.is_none() && !self.terminal.fastfetch_conf().is_file() {
                    return;
                }
                self.setting("ui.fastfetch_before", json!({"value": was}));
            }
            let value = self.terminal.theme_logo_value();
            if self.terminal.fastfetch_logo() != value
                && let Err(e) = self.terminal.set_fastfetch_logo(value.as_deref())
            {
                tracing::warn!("fastfetch logo: {e}");
            }
        } else if let Some(before) = before.as_object() {
            if let Err(e) = self.terminal.set_fastfetch_logo(before.get("value").and_then(Value::as_str)) {
                tracing::warn!("fastfetch logo: {e}");
            }
            self.setting("ui.fastfetch_before", Value::Null);
        }
    }
}

/// The extras a theme can change besides the terminal and Caelestia: the cursor, cava and cmatrix. Each one is
/// behind its own setting; with the setting off, what a theme changed goes back as if the theme had none.
impl Worker {
    fn theme_extras(&mut self, job: &Job) {
        self.theme_cursor(job);
        self.theme_cava(job);
        self.theme_cmatrix(job);
    }

    fn theme_cursor(&mut self, job: &Job) {
        let want = job.config.extras.cursor.then(|| crate::cursor::wanted(job.theme.get("cursor"))).flatten();
        let before = self.config.extras.cursor_before.clone();
        match self.cursor.apply(
            #[cfg(unix)]
            self.hypr.as_ref(),
            want.as_ref(),
            &before,
        ) {
            Ok(Some(memory)) => {
                self.config.extras.cursor_before = memory.clone();
                self.setting("ui.cursor_before", Value::Object(memory));
            }
            Ok(None) => {}
            Err(e) => self.notify("Luminescent", format!("Cursor: {e}"), 5000),
        }
    }

    fn theme_cava(&mut self, job: &Job) {
        if cfg!(windows) {
            return;
        }
        let palette = lum_theme::Theme(job.theme.clone()).palette();
        let want =
            job.config.extras.cava.then(|| crate::cava::wanted(job.theme.get("cava"), &palette)).flatten();
        let before = self.config.extras.cava_before.clone();
        match crate::cava::apply(&self.places, want.as_deref(), &before) {
            Ok(crate::cava::Done::Remember(memory)) => {
                self.config.extras.cava_before = memory.clone();
                self.setting("ui.cava_before", Value::Object(memory));
            }
            Ok(crate::cava::Done::Nothing) => {}
            Err(e) => tracing::warn!("cava: {e}"),
        }
    }

    fn theme_cmatrix(&mut self, job: &Job) {
        if cfg!(windows) {
            return;
        }
        let want = job
            .config
            .extras
            .cmatrix
            .then(|| crate::terminal::cmatrix::wanted(job.theme.get("cmatrix")))
            .flatten();
        if let Err(e) = crate::terminal::cmatrix::write(&self.places, want, &self.terminal.scheme()) {
            tracing::warn!("cmatrix: {e}");
        }
    }
}
