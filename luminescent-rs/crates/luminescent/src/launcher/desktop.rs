//! What a theme changes outside Luminescent. The work runs on `lum-desktop`'s thread; the app builds each job
//! from the settings, and keeps what the writers want remembered.

use lum_automation::{Answer, Reply};
use lum_core::Paths;
use lum_core::module::Notifier;

use lum_desktop::{Config, Output, Places, TerminalConfig, Tools};

use super::{App, AppMsg, Mailbox};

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

impl App {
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
                icon_png: None,
            },
        }
    }

    pub(super) fn wallpaper_options(&self) -> lum_desktop::wallpaper::Options {
        lum_desktop::wallpaper::Options {
            custom_command: self.settings.get_str("ui.wallpaper_command").unwrap_or_default().to_owned(),
            engine_exe: self.settings.get_str("ui.wallpaper_engine_exe").unwrap_or_default().to_owned(),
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

    pub(super) fn desktop_output(&mut self, output: Output) {
        match output {
            Output::Notify { title, text, ms } => self.notifier.notify(&title, &text, ms),
            Output::AskOwnTerminal { name, what } => self.ask_own_terminal(&name, &what),
            Output::Setting { key, value } => {
                self.settings.set(&key, value);
                if let Err(e) = self.settings.save_quiet() {
                    tracing::warn!("could not save {key}: {e}");
                }
            }
        }
    }

    /// The Set wallpaper node.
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
