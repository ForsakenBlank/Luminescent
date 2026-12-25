//! What a theme changes outside Luminescent. The work runs on `lum-desktop`'s thread; the app builds each job
//! from the settings, and keeps what the writers want remembered.

use lum_automation::{Answer, Reply};
use lum_core::Paths;
use lum_core::module::Notifier;

use lum_core::settings::Settings;
use lum_desktop::caelestia::glass;
use lum_desktop::{CaelestiaConfig, Config, ExtrasConfig, Output, Places, TerminalConfig, Tools};
use lum_ui::module::{CaelestiaAsk, ThemeNotes};
use lum_ui::themes::{DesktopSettings, EditorAsk};
use serde_json::{Map, Value, json};

use super::{App, AppMsg, Mailbox};

/// The settings the theme editor's desktop pages show next to the theme's own values.
pub(super) fn editor_settings(settings: &Settings) -> DesktopSettings {
    let number = |key: &str, default: f64| settings.get_f64(key).unwrap_or(default);
    let defaults = DesktopSettings::default();
    DesktopSettings {
        caelestia_running: !cfg!(windows) && settings.get_bool("caelestia.enabled", true),
        extras: settings.get_bool("caelestia.extras", false),
        glow: settings.get_bool("caelestia.glow", true),
        panel_glass: settings.get_bool("ui.panel_glass", false),
        glass_parts: settings
            .get("ui.glass_parts")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or(defaults.glass_parts),
        glass_amount: number("ui.glass_amount", defaults.glass_amount),
        all_active: number("caelestia.all_active", 0.0),
        all_inactive: number("caelestia.all_inactive", 0.0),
        blur_size: number("caelestia.blur_size", 0.0) as i64,
        blur_passes: number("caelestia.blur_passes", 0.0) as i64,
        own_terminal: settings.get_bool("ui.own_terminal", false),
        performance_mode: settings.get_bool("ui.performance_mode", false),
        gif_speed: number("appearance.gif_speed", 1.0),
        gif_speed_desktop: settings.get_bool("appearance.gif_speed_desktop", false),
        theme_cursor: settings.get_bool("ui.theme_cursor", true),
        theme_cava: settings.get_bool("ui.theme_cava", true),
        theme_cmatrix: settings.get_bool("ui.theme_cmatrix", true),
    }
}

/// The folders the desktop writers work in. A real run uses the user's own; a test copy (`LUMINESCENT_HOME`)
/// gets a stand-in home inside the data folder unless `XDG_CONFIG_HOME` says where to work, and `--smoke` always
/// does, so neither can touch the real `~/.config`.
pub(super) fn places(paths: &Paths, live: bool) -> Places {
    let stand_in = || Places::under(paths.data.join("smoke-home"), paths.data.clone());
    if !live {
        return stand_in();
    }
    if paths.custom_home && std::env::var_os("XDG_CONFIG_HOME").is_none_or(|v| v.is_empty()) {
        return Places::under(paths.data.join("desktop-home"), paths.data.clone());
    }
    let places = Places::from_env(paths.data.clone());
    // a test copy pointed at a copy of ~/.config must not recolour the terminals open on the real desktop
    if paths.custom_home { places.without_running_programs() } else { places }
}

/// "17:00  Dentist", with the day in front when it is not today.
fn upcoming(
    now: jiff::civil::DateTime,
    count: usize,
    calendar: &lum_calc::calendar::Calendar,
    reminders: Option<&[Value]>,
) -> Vec<(String, String)> {
    use lum_calc::calendar::Kind;
    lum_calc::calendar::upcoming(now, count, calendar, reminders, &jiff::tz::TimeZone::system())
        .into_iter()
        .map(|(day, item)| {
            let icon = match item.kind {
                Kind::Reminder => "⏰",
                Kind::Event => "📅",
                Kind::Task | Kind::Done => "✓",
            };
            let day = if day == now.date() { String::new() } else { day.strftime("%a %-d %b  ").to_string() };
            (icon.to_owned(), format!("{day}{}  {}", item.when, item.title))
        })
        .collect()
}

impl App {
    /// Reads how round Caelestia's screen border is, on a thread of its own, for the overlay's dim.
    pub(super) fn refresh_edge(&self, live: bool) {
        let places = places(&self.paths, live);
        let spawned = std::thread::Builder::new().name("lum-edge".into()).spawn(move || {
            let round = lum_desktop::caelestia::look::border_of(&places).map(|(_, round)| round);
            lum_ui::window::set_border_round(round);
            let surface = round.and_then(|_| {
                let colours = lum_desktop::caelestia::scheme::colours(&places);
                colours.into_iter().find(|(name, _)| name == "surface")
            });
            let surface = surface.and_then(|(_, hex)| lum_theme::Rgb::parse(&hex));
            lum_ui::overlay::nav::set_caelestia_colour(surface.map(lum_ui::theme::colour));
        });
        if let Err(e) = spawned {
            tracing::warn!("could not read Caelestia's border: {e}");
        }
    }

    /// The rows of the overlay's "Coming up" element. They are worked out on a thread, when the overlay opens, the
    /// reminders change or a minute has gone by: Atlas's calendar is read from its file.
    pub(super) fn upcoming_lines(&self, wanted: bool, now: jiff::civil::DateTime) -> Vec<(String, String)> {
        type Made = (Option<u64>, Vec<(String, String)>);
        static MADE: std::sync::Mutex<Made> = std::sync::Mutex::new((None, Vec::new()));
        let Ok(mut made) = MADE.lock() else { return Vec::new() };
        if !wanted {
            made.0 = None;
            return Vec::new();
        }
        let reminders = self
            .host
            .is_running("reminders")
            .then(|| self.settings.get("reminders.items").and_then(Value::as_array).cloned())
            .flatten();
        let count = self.settings.get_f64("ui.upcoming_count").unwrap_or(4.0).clamp(1.0, 10.0) as usize;
        let atlas = self.settings.get_bool("atlas_sync.enabled", false);
        let of = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::hash::DefaultHasher::new();
            (now.date().to_string(), now.hour(), now.minute(), count, atlas).hash(&mut hasher);
            reminders.as_ref().map(|r| serde_json::to_string(r).unwrap_or_default()).hash(&mut hasher);
            hasher.finish()
        };
        if made.0 != Some(of) {
            made.0 = Some(of);
            let file = atlas.then(|| self.paths.data_file("atlas_sync.json"));
            let waker = self.waker.clone();
            let spawned = std::thread::Builder::new().name("lum-upcoming".into()).spawn(move || {
                let calendar = file.map(|f| lum_calc::calendar::Calendar::load(&f)).unwrap_or_default();
                let lines = upcoming(now, count, &calendar, reminders.as_deref());
                if let Ok(mut made) = MADE.lock()
                    && made.1 != lines
                {
                    made.1 = lines;
                    waker.wake();
                }
            });
            if let Err(e) = spawned {
                tracing::warn!("could not work out what is coming up: {e}");
            }
        }
        made.1.clone()
    }

    /// The battery for the navigation bar, when it is on it: `84 %`. It is read on a thread of its own, once a
    /// minute while the overlay is up.
    pub(super) fn battery_line(&self) -> String {
        use lum_ui::overlay::nav::Extra;
        static READ: std::sync::Mutex<(Option<std::time::Instant>, String)> =
            std::sync::Mutex::new((None, String::new()));
        let bar = self.overlay_config.bar_with(&self.tokens());
        let element = self.overlay_config.chrome_items.iter().any(|i| i["kind"] == "battery");
        if !element && !bar.start.iter().chain(&bar.end).any(|e| *e == Extra::Battery) {
            return String::new();
        }
        let Ok(mut read) = READ.lock() else { return String::new() };
        if read.0.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(55)) {
            read.0 = Some(std::time::Instant::now());
            let waker = self.waker.clone();
            let spawned = std::thread::Builder::new().name("lum-battery".into()).spawn(move || {
                let text = lum_perf::battery().map(|b| format!("{:.0} %", b.percent)).unwrap_or_default();
                if let Ok(mut read) = READ.lock()
                    && read.1 != text
                {
                    read.1 = text;
                    waker.wake();
                }
            });
            if let Err(e) = spawned {
                tracing::warn!("could not read the battery: {e}");
            }
        }
        read.1.clone()
    }

    pub(super) fn start_theme_desktop(&mut self, mailbox: &Mailbox, live: bool) {
        let places = places(&self.paths, live);
        // --smoke finds no program to start and no Hyprland to ask
        let tools = if live { Tools::system() } else { Tools::in_dirs(Vec::new()) };
        let out = mailbox.clone();
        let send = move |output: Output| out.send(AppMsg::ThemeDesktop(output));
        #[cfg(unix)]
        let hypr = if live { lum_hypr::Hypr::from_env() } else { None };
        self.theme_desktop = Some(lum_desktop::ThemeDesktop::spawn(
            places,
            tools,
            #[cfg(unix)]
            hypr,
            send,
        ));
    }

    fn desktop_config(&self) -> Config {
        Config {
            wallpaper: self.wallpaper_options(),
            performance_mode: self.settings.get_bool("ui.performance_mode", false),
            terminal: TerminalConfig {
                scheme: self.settings.get_bool("ui.terminal_scheme", true),
                own: self.settings.get_bool("ui.own_terminal", false),
                pushed: self.settings.get_bool("ui.terminal_pushed", false),
                fastfetch_before: self.settings.get("ui.fastfetch_before").cloned().unwrap_or_default(),
                // the star in the theme's colour for the Windows Terminal profile, as the Python app keeps it
                icon_png: Some(self.paths.data.join("luminescent.png")),
            },
            caelestia: self.caelestia_config(),
            extras: ExtrasConfig {
                cursor: self.settings.get_bool("ui.theme_cursor", true),
                cursor_before: self.setting_map("ui.cursor_before"),
                cava: self.settings.get_bool("ui.theme_cava", true),
                cava_before: self.setting_map("ui.cava_before"),
                cmatrix: self.settings.get_bool("ui.theme_cmatrix", true),
            },
        }
    }

    fn setting_map(&self, key: &str) -> Map<String, Value> {
        self.settings.get(key).and_then(Value::as_object).cloned().unwrap_or_default()
    }

    fn caelestia_config(&self) -> CaelestiaConfig {
        let map = |key: &str| self.setting_map(key);
        let number = |key: &str| self.settings.get_f64(key).unwrap_or(0.0);
        CaelestiaConfig {
            running: !cfg!(windows) && self.settings.get_bool("caelestia.enabled", true),
            theme_apps: self.settings.get_bool("caelestia.theme_apps", true),
            keep_scheme_colours: self.settings.get_bool("caelestia.keep_scheme_colours", true),
            before_shell: map("caelestia.before_shell"),
            before_theme: map("caelestia.before_theme"),
            scheme_colours: map("caelestia.scheme_colours"),
            glass: glass::Settings {
                rules: self
                    .settings
                    .get("caelestia.glass")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(glass::Rule::from_value).collect())
                    .unwrap_or_default(),
                all_active: number("caelestia.all_active"),
                all_inactive: number("caelestia.all_inactive"),
                blur_size: number("caelestia.blur_size") as i64,
                blur_passes: number("caelestia.blur_passes") as i64,
                theme: Map::new(),
            },
            extras: self.settings.get_bool("caelestia.extras", false),
            glow: self.settings.get_bool("caelestia.glow", true),
            restore_on_off: self.settings.get_bool("caelestia.restore_on_off", true),
        }
    }

    pub(super) fn wallpaper_options(&self) -> lum_desktop::wallpaper::Options {
        lum_desktop::wallpaper::Options {
            custom_command: self.settings.get_str("ui.wallpaper_command").unwrap_or_default().to_owned(),
            engine_exe: self.settings.get_str("ui.wallpaper_engine_exe").unwrap_or_default().to_owned(),
            gif_speed: self
                .settings
                .get_bool("appearance.gif_speed_desktop", false)
                .then(|| self.settings.get_f64("appearance.gif_speed").unwrap_or(1.0)),
        }
    }

    /// The desktop around Luminescent follows the new theme, once the new look is on its way.
    pub(super) fn desktop_follows(&mut self, id: &str) {
        let Some(theme) = self.themes.get(id).map(|t| t.0.clone()) else { return };
        let config = self.desktop_config();
        if let Some(desktop) = &mut self.theme_desktop {
            desktop.theme_applied(theme, config);
        }
    }

    /// At start only what lives in the running desktop (the window borders) is made to match the theme; the
    /// wallpaper and the files outside Luminescent were put there when it was last applied.
    pub(super) fn desktop_started(&mut self) {
        let id = self.themes.active_id().to_owned();
        let Some(theme) = self.themes.get(&id).map(|t| t.0.clone()) else { return };
        let config = self.desktop_config();
        if let Some(desktop) = &mut self.theme_desktop {
            desktop.theme_started(theme, config);
        }
    }

    /// The theme that follows Caelestia takes its colours as the settings say.
    pub(super) fn follow_caelestia(&mut self) {
        let Some(scheme) = &self.scheme else { return };
        let how = lum_theme::follow::Follow {
            keeps_font: self.settings.get_bool("caelestia.follow_keeps_font", true),
            fixes_contrast: self.settings.get_bool("caelestia.follow_contrast_fix", true),
        };
        self.themes.follow_caelestia(scheme.as_ref(), how);
        self.theme_events();
    }

    pub(super) fn desktop_output(&mut self, output: Output) {
        match output {
            Output::Notify { title, text, ms } => self.notifier.notify(&title, &text, ms),
            Output::AskOwnTerminal { name, what } => self.ask_own_terminal(&name, &what),
            // the Colours page notices the new file on its next pass; this makes sure there is one
            Output::SchemeChanged => self.waker.wake(),
            Output::Scheme(scheme) => {
                self.scheme = Some(scheme);
                self.follow_caelestia();
            }
            Output::ShellChanged => {
                // Caelestia takes a moment to read the file and move
                let waker = self.waker.clone();
                lum_ui::window::refresh_screens_after(std::time::Duration::from_secs(2), move || {
                    waker.wake()
                });
                self.refresh_edge(self.notifier.running);
            }
            Output::Setting { key, value } => {
                self.settings.set(&key, value);
                if let Err(e) = self.settings.save_quiet() {
                    tracing::warn!("could not save {key}: {e}");
                }
            }
            Output::Now(now) => {
                self.desktop_now = Some(*now);
                self.desktop_now_asked = false;
                self.waker.wake();
            }
        }
    }

    /// While the theme editor is open its desktop pages need what the desktop has now; it is read once on
    /// the desktop thread and forgotten when the editor closes, so the next one starts fresh.
    pub(super) fn read_desktop_for_editor(&mut self) {
        if self.themes_ui.editor().is_none() {
            self.desktop_now = None;
            self.desktop_now_asked = false;
            return;
        }
        if self.desktop_now.is_none()
            && !self.desktop_now_asked
            && let Some(d) = &self.theme_desktop
        {
            d.read_now();
            self.desktop_now_asked = true;
        }
    }

    /// What the theme editor asks of the app.
    pub(super) fn editor_ask(&mut self, ask: EditorAsk) {
        match ask {
            EditorAsk::Extras(on) => self.caelestia_ask(CaelestiaAsk::Extras(on)),
            EditorAsk::LockScreen => self.caelestia_ask(CaelestiaAsk::LockScreen),
            EditorAsk::Setting(key, value) => {
                self.settings.set(&key, value);
                if let Err(e) = self.settings.save_quiet() {
                    tracing::warn!("could not save {key}: {e}");
                }
                let section = key.split('.').next().unwrap_or_default().to_owned();
                self.settings_saved(&[section]);
            }
            EditorAsk::Notify(title, text) => self.notifier.notify(&title, &text, 4000),
            EditorAsk::LinkOwnTerminal => {
                let config = self.desktop_config();
                if let Some(d) = &self.theme_desktop {
                    d.link_own_terminal(config);
                }
            }
            EditorAsk::ReadNow => {
                self.desktop_now = None;
                self.desktop_now_asked = false;
            }
        }
    }

    /// The Set wallpaper node.
    /// The Wallpapers page and its slideshow. What did not work is said; what did is there to see.
    pub(super) fn put_wallpaper(&self, path: String, monitor: Option<String>) {
        let Some(walls) = self.theme_desktop.as_ref().map(lum_desktop::ThemeDesktop::wallpapers) else {
            return;
        };
        let (options, services) = (self.wallpaper_options(), self.services.clone());
        let spawned = std::thread::Builder::new().name("wallpaper".into()).spawn(move || {
            if let Err(text) = walls.apply_on(&path, monitor.as_deref(), &options) {
                services.send(lum_ui::Request::Notify { title: "Wallpapers".into(), text, ms: 6000 });
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("could not set the wallpaper: {e}");
        }
    }

    pub(super) fn automation_wallpaper(&self, path: String, reply: Reply) {
        let Some(walls) = self.theme_desktop.as_ref().map(lum_desktop::ThemeDesktop::wallpapers) else {
            self.answer_node(&reply, Answer::Failed("the desktop is not available".into()));
            return;
        };
        let options = self.wallpaper_options();
        self.answer_later(reply, move || match walls.apply(&path, &options) {
            Ok(_) => Answer::Done(path),
            Err(e) => Answer::Failed(e),
        });
    }
}

impl App {
    /// Settings were applied: your own terminal is linked or let go, and new windows follow the switches.
    pub(super) fn desktop_settings_applied(&mut self) {
        let config = self.desktop_config();
        if let Some(desktop) = &self.theme_desktop {
            desktop.settings_applied(config);
        }
    }

    fn ask_own_terminal(&mut self, name: &str, what: &str) {
        if self.own_terminal_dialog.is_some() {
            return;
        }
        if !self.notifier.running {
            // nobody to ask (--smoke): nothing is changed in their terminal
            self.own_terminal_declined();
            return;
        }
        let dialog = lum_ui::dialog::AskDialog::confirm(
            egui::Id::unique("lum-own-terminal"),
            &format!("Colour your {name} windows"),
            &format!("{what} Go ahead?"),
            "Do it",
            "Cancel",
            false,
        );
        let screens = lum_ui::window::screens();
        let screen = lum_ui::window::cursor_screen(&screens)
            .or((!screens.is_empty()).then_some(0))
            .map(|i| screens[i].clone());
        self.own_terminal_dialog = Some(lum_ui::dialog::DialogWindow::new(dialog, screen));
        self.waker.wake();
    }

    pub(super) fn show_own_terminal_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = &mut self.own_terminal_dialog else { return };
        match dialog.show(ctx) {
            lum_ui::dialog::Outcome::Open => {}
            lum_ui::dialog::Outcome::Accepted(_) => {
                self.own_terminal_dialog = None;
                let config = self.desktop_config();
                if let Some(desktop) = &self.theme_desktop {
                    desktop.link_own_terminal(config);
                }
            }
            lum_ui::dialog::Outcome::Cancelled => {
                self.own_terminal_dialog = None;
                self.own_terminal_declined();
            }
        }
    }

    fn own_terminal_declined(&mut self) {
        self.desktop_output(Output::Setting { key: "ui.own_terminal".into(), value: false.into() });
    }
}

impl App {
    /// What Caelestia & Glass asks for.
    pub(super) fn caelestia_ask(&mut self, ask: CaelestiaAsk) {
        match ask {
            CaelestiaAsk::Glass => {
                let config = self.desktop_config();
                if let Some(d) = &self.theme_desktop {
                    d.glass_now(config);
                }
            }
            CaelestiaAsk::Colours(changes) => {
                let config = self.desktop_config();
                if let Some(d) = &self.theme_desktop {
                    d.apply_colours(config, changes, false);
                }
            }
            CaelestiaAsk::MoreColours(changes) => {
                let config = self.desktop_config();
                if let Some(d) = &self.theme_desktop {
                    d.apply_colours(config, changes, true);
                }
            }
            CaelestiaAsk::Extras(on) => {
                let config = self.desktop_config();
                if let Some(d) = &self.theme_desktop {
                    d.set_extras(config, on);
                }
            }
            CaelestiaAsk::LockScreen => {
                if let Some(d) = &self.theme_desktop {
                    d.lock_screen();
                }
            }
            CaelestiaAsk::Themes(reply) => {
                let active = self.themes.active();
                reply.send(ThemeNotes {
                    active_name: active.name().to_owned(),
                    glass: active.0.get("glass").and_then(Value::as_object).cloned().unwrap_or_default(),
                    shell: lum_desktop::caelestia::look::clean(
                        active.0.get("caelestia").and_then(|c| c.get("shell")),
                    )
                    .into_iter()
                    .map(|(key, _)| key)
                    .collect(),
                    themes: self
                        .themes
                        .themes()
                        .iter()
                        .map(|t| (t.id().to_owned(), t.name().to_owned()))
                        .collect(),
                });
            }
            CaelestiaAsk::KeepForTheme { id, colours } => self.caelestia_keep_for_theme(&id, colours),
            CaelestiaAsk::ThemeFromScheme(colours) => self.theme_from_caelestia(&colours),
        }
    }

    /// A theme keeps these colours for Caelestia: they are written whenever it is applied. Its shell settings and
    /// extras stay as they are.
    fn caelestia_keep_for_theme(&mut self, id: &str, colours: Vec<(String, String)>) {
        let Some(mut theme) = self.themes.get(id).cloned() else { return };
        let mut cael = theme.0.get("caelestia").and_then(Value::as_object).cloned().unwrap_or_default();
        let map: Map<String, Value> = colours.into_iter().map(|(k, v)| (k, json!(v))).collect();
        cael.insert("colours".into(), Value::Object(map));
        theme.set("caelestia", Value::Object(cael));
        self.themes.update_theme(theme);
        self.theme_events();
    }

    /// "Luminescent theme from it": a theme in Caelestia's colours, switched to.
    fn theme_from_caelestia(&mut self, colours: &[(String, String)]) {
        let pick = |names: &[&str]| {
            names
                .iter()
                .find_map(|n| colours.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone()))
                .unwrap_or_default()
        };
        if colours.is_empty() {
            self.notifier.notify("Caelestia & Glass", "Caelestia's colour scheme was not found.", 4000);
            return;
        }
        let roles: Map<String, Value> = [
            ("primary", pick(&["primary", "accent", "blue"])),
            ("bg", pick(&["surface", "background", "base"])),
            ("card", pick(&["surfaceContainer", "surface_container", "mantle", "surfaceContainerLow"])),
            ("text", pick(&["onSurface", "on_surface", "text"])),
            ("muted", pick(&["onSurfaceVariant", "outline", "subtext0"])),
            ("border", pick(&["outlineVariant", "outline_variant", "surface2", "outline"])),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), json!(v)))
        .collect();
        if let Some(id) = self.themes.from_colours("Caelestia", &roles) {
            self.apply_theme(&id);
            self.notifier.notify(
                "Caelestia & Glass",
                "Made a Caelestia theme from the shell's colours and switched to it.",
                4000,
            );
        }
    }
}
