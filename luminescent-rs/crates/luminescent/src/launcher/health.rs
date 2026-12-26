//! "Check my setup": what the app knows about itself, and which optional programs are there.

use lum_platform::terminal::which;
use lum_ui::settings::Check;

use super::{App, AppMsg};

/// An optional program: its name, the package it is in on Arch, and what does not work without it.
const PROGRAMS: &[(&str, &str, &str)] = &[
    ("grim", "grim", "Screenshots when the desktop's own way does not work."),
    ("tesseract", "tesseract tesseract-data-eng", "Screen Text Grab can not read text."),
    ("ffmpeg", "ffmpeg", "Metadata Stripper can not clean videos."),
    ("wtype", "wtype", "Pasting and sending keys may not work in some apps."),
    ("pkexec", "polkit", "Boost and ending system processes can not ask for your password."),
    ("pactl", "libpulse", "The volume and sound devices in System Settings can not be changed."),
    ("ratbagd", "libratbag", "The speed (DPI) and extra buttons of a gaming mouse can not be changed."),
    ("fc-list", "fontconfig", "The font picker has no list of fonts."),
];

impl App {
    /// Keeps a refused hotkey for "Check my setup".
    pub(super) fn note_refused(&self, what: &str, why: &str) {
        let mut refused = self.refused_keys.borrow_mut();
        if !refused.iter().any(|(w, _)| w == what) {
            refused.push((what.to_owned(), why.to_owned()));
        }
    }

    pub(super) fn check_setup(&mut self) {
        let mut found = Vec::new();
        let errors = self.host.errors();
        if errors.is_empty() {
            found.push(Check::good("Every part of Luminescent that is switched on has started"));
        }
        for (key, error) in errors {
            let title = self.host.title(key).unwrap_or(key);
            found.push(Check::bad(format!("{title} did not start"), error));
        }
        let refused = self.refused_keys.borrow();
        if refused.is_empty() {
            found.push(Check::good("Every hotkey is registered"));
        }
        for (what, why) in refused.iter() {
            found.push(Check::bad(format!("The hotkey for {what} is not registered"), why.as_str()));
        }
        drop(refused);
        if self.safe_mode {
            let text = "No modules run and automations are paused. Restart Luminescent to leave it.";
            found.push(Check::bad("Safe mode is on", text));
        }
        if self.software_renderer {
            let text =
                "No graphics driver was found, so everything is drawn by the processor and feels slow.";
            found.push(Check::bad("Drawing without the graphics card", text));
        }
        if cfg!(target_os = "linux") && self.layer_surfaces {
            found.push(if self.layers_up {
                Check::good("The overlay is drawn as a layer of the desktop")
            } else {
                let text = "This desktop has no layer-shell, or it failed to start; the log says why.";
                Check::bad("The overlay uses normal windows", text)
            });
        }
        let skipped = lum_perf::reads::skipped();
        if !skipped.is_empty() {
            let text = "A run ended while reading them. Performance → Options & HUD can try them again.";
            found.push(Check::bad(format!("Left out in Performance: {}", skipped.join(", ")), text));
        }
        self.background(move || {
            // looking for programs reads the disk
            if cfg!(target_os = "linux") {
                let install = which("pacman").is_some();
                for (program, package, without) in PROGRAMS {
                    if which(program).is_some() {
                        found.push(Check::good(format!("{program} is installed")));
                        continue;
                    }
                    let check = Check::bad(format!("{program} is not installed"), *without);
                    found.push(if install { check.fix(format!("sudo pacman -S {package}")) } else { check });
                }
            }
            AppMsg::SetupChecked(found)
        });
    }
}
