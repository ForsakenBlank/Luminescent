//! The Caelestia & Glass side of the worker (`modules/caelestia.py`): what a theme gives the shell, glass rules,
//! colours kept per scheme, and the extras.

use std::sync::atomic::Ordering;
use std::time::Duration;

use notify::Watcher;
use serde_json::{Map, Value, json};

use super::{Job, Msg, Output, Worker};
use crate::caelestia::scheme::{self, is_colour};
use crate::caelestia::state_dir;

const TITLE: &str = "Caelestia & Glass";

/// Caelestia is given a moment to start drawing before the glass rules go on, as in the Python app.
const GLASS_DELAY: Duration = Duration::from_millis(1500);

fn colours_of(v: Option<&Value>) -> Vec<(String, String)> {
    v.and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| v.as_str().filter(|s| is_colour(s)).map(|s| (k.clone(), s.to_owned())))
        .collect()
}

fn theme_name(job: &Job) -> &str {
    job.theme.get("name").and_then(Value::as_str).unwrap_or("")
}

fn find<'a>(list: &'a [(String, String)], key: &str) -> Option<&'a str> {
    list.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

impl Worker {
    fn cael_notify(&self, text: String) {
        self.notify(TITLE, text, 5000);
    }

    /// The module was switched on or off: the watcher, the extras' state and the glass follow.
    pub(super) fn sync_caelestia(&mut self, at_start: bool) {
        let running = self.config.caelestia.running;
        if running && !self.caelestia_on {
            self.caelestia_on = true;
            self.caelestia_start(at_start);
        } else if !running && self.caelestia_on {
            self.caelestia_on = false;
            self.apply_glass_off();
            if self.config.caelestia.restore_on_off {
                self.give_back();
            }
        } else if running {
            self.apply_glass();
        }
    }

    /// Caelestia as it was before themes changed it: shell.json, its colours, and no pictures or glow.
    fn give_back(&mut self) {
        if cfg!(windows) {
            return;
        }
        let before = std::mem::take(&mut self.config.caelestia.before_shell);
        let (changes, _) = crate::caelestia::look::plan_shell(&self.look.read_shell(), &Map::new(), &before);
        if let Err(e) = self.look.write_shell(&changes) {
            // kept, so that it can still go back later
            self.config.caelestia.before_shell = before;
            self.cael_notify(e);
            return;
        }
        if let Some(last) = &mut self.last {
            last.config.caelestia.before_shell = Map::new();
        }
        self.setting("caelestia.before_shell", json!({}));

        let now = scheme::colours(&self.places);
        let mut colours = colours_of(Some(&Value::Object(self.config.caelestia.before_theme.clone())));
        colours.retain(|(k, v)| find(&now, k).is_some_and(|n| !n.eq_ignore_ascii_case(v)));
        if !colours.is_empty()
            && let Err(e) = scheme::write_colours(&self.places, &colours)
        {
            self.cael_notify(e);
            return;
        }
        self.remember_before_theme(Map::new());
        self.write_look_state(None);
        if !colours.is_empty() {
            self.refresh_apps();
        }
        tracing::info!("Caelestia has its own look again");
    }

    /// What the patched files show for `theme` (nothing of ours without one).
    pub(super) fn write_look_state(&self, theme: Option<&Map<String, Value>>) {
        if !self.look.available() {
            return;
        }
        let extras = theme.and_then(|t| t.get("caelestia")).and_then(|c| c.get("extras"));
        if let Err(e) = self.look.write_state(extras, &self.state_more(theme)) {
            tracing::warn!("{e}");
        }
    }

    fn caelestia_start(&mut self, _at_start: bool) {
        if self.look.available() {
            let theme = self.last.as_ref().map(|j| j.theme.clone());
            let extras = theme.as_ref().and_then(|t| t.get("caelestia")).and_then(|c| c.get("extras"));
            if let Err(e) = self.look.write_state(extras, &self.state_more(theme.as_ref())) {
                tracing::warn!("{e}");
            }
            if self.look_extras_on() && self.look.mirror_outdated() {
                // Caelestia was updated: its new files are linked in and patched again
                match self.look.build_mirror() {
                    Ok(msg) => tracing::info!(
                        "caelestia extras rebuilt after an update: {}",
                        if msg.is_empty() { "ok" } else { &msg }
                    ),
                    Err(e) => tracing::warn!("caelestia extras: {e}"),
                }
            }
        }
        self.watch_scheme();
        std::thread::sleep(GLASS_DELAY.min(self.glass_delay()));
        self.apply_glass();
    }

    /// Tests do not wait for Caelestia to start drawing.
    fn glass_delay(&self) -> Duration {
        if self.places.signal_programs { GLASS_DELAY } else { Duration::ZERO }
    }

    fn look_extras_on(&self) -> bool {
        self.config.caelestia.extras
    }

    /// The theme that follows Caelestia gets what the shell draws with now.
    pub(super) fn tell_scheme(&self) {
        if cfg!(windows) {
            return;
        }
        let colours = scheme::colours(&self.places);
        let scheme =
            (!colours.is_empty()).then(|| lum_theme::follow::Scheme { colours, font: self.look.font() });
        (self.out)(Output::Scheme(scheme));
    }

    pub(super) fn watch_scheme(&mut self) {
        if cfg!(windows) {
            return;
        }
        let dir = state_dir(&self.places);
        if !dir.is_dir() {
            return;
        }
        let tx = self.tx.clone();
        let pending = self.scheme_pending.clone();
        let made = notify::recommended_watcher(move |got: notify::Result<notify::Event>| {
            let Ok(event) = got else { return };
            let ours = event.paths.iter().any(|p| p.file_name().is_some_and(|n| n == "scheme.json"));
            if !ours || matches!(event.kind, notify::EventKind::Access(_)) {
                return;
            }
            // one save is several events; one look at the file is enough
            if !pending.swap(true, Ordering::SeqCst) {
                let _ = tx.send(Msg::SchemeChanged);
            }
        });
        // the folder is watched, not the file: a file replaced in one step drops out of a watch of its own
        self.scheme_watch =
            made.and_then(|mut w| w.watch(&dir, notify::RecursiveMode::NonRecursive).map(|()| w)).ok();
    }

    /// A Luminescent theme was applied: Caelestia gets its colours, shell settings and extras, and what an
    /// earlier theme changed that this one leaves alone goes back.
    pub(super) fn theme_caelestia(&mut self, job: &Job) {
        self.sync_caelestia(false);
        if cfg!(windows) || !self.caelestia_on {
            return;
        }
        if let Err(e) = self.apply_look(job) {
            self.cael_notify(e);
        }
        self.apply_glass();
        let wanted = colours_of(job.theme.get("caelestia").and_then(|c| c.get("colours")));
        let now = scheme::colours(&self.places);
        if now.is_empty() {
            return;
        }
        let c = &job.config.caelestia;
        // what Caelestia had before a theme changed it, so a theme without colours of its own can put it back
        let mut before: Map<String, Value> = c
            .before_theme
            .iter()
            .filter(|(_, v)| v.as_str().is_some_and(is_colour))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut todo: Vec<(String, String)> = before
            .iter()
            .filter(|(k, _)| find(&wanted, k).is_none())
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
            .collect();
        before.retain(|k, _| find(&wanted, k).is_some());
        for (k, v) in &wanted {
            if let Some(now_value) = find(&now, k) {
                before.entry(k.clone()).or_insert_with(|| json!(now_value));
                todo.push((k.clone(), v.clone()));
            }
        }
        todo.retain(|(k, v)| find(&now, k).is_some_and(|n| !n.eq_ignore_ascii_case(v)));
        self.remember_before_theme(before);
        if !todo.is_empty() {
            match scheme::write_colours(&self.places, &todo) {
                Err(e) => self.cael_notify(e),
                Ok(()) => {
                    tracing::info!("gave Caelestia {} colours for the theme {}", todo.len(), theme_name(job));
                    self.refresh_apps();
                }
            }
        }
        // Caelestia gave the terminals its colours again: the theme's go back on top (when that is on)
        self.push_terminal_colours(&job.config.terminal.clone(), false);
    }

    fn remember_before_theme(&mut self, before: Map<String, Value>) {
        self.config.caelestia.before_theme = before.clone();
        if let Some(last) = &mut self.last {
            last.config.caelestia.before_theme = before.clone();
        }
        self.setting("caelestia.before_theme", Value::Object(before));
    }

    fn apply_look(&mut self, job: &Job) -> Result<(), String> {
        if !self.look.available() {
            return Ok(());
        }
        let cael = job.theme.get("caelestia");
        let wanted = crate::caelestia::look::clean(cael.and_then(|c| c.get("shell")));
        let (changes, before) = crate::caelestia::look::plan_shell(
            &self.look.read_shell(),
            &wanted,
            &job.config.caelestia.before_shell,
        );
        self.look.write_shell(&changes)?;
        self.config.caelestia.before_shell = before.clone();
        if let Some(last) = &mut self.last {
            last.config.caelestia.before_shell = before.clone();
        }
        self.setting("caelestia.before_shell", Value::Object(before));
        if !changes.is_empty() {
            tracing::info!(
                "gave Caelestia {} shell settings for the theme {}",
                changes.len(),
                theme_name(job)
            );
            (self.out)(Output::ShellChanged);
        }
        self.look.write_state(cael.and_then(|c| c.get("extras")), &self.state_more(Some(&job.theme)))
    }

    #[cfg(unix)]
    fn glass_settings(&self) -> crate::caelestia::glass::Settings {
        let mut g = self.config.caelestia.glass.clone();
        g.theme = self
            .last
            .as_ref()
            .and_then(|j| j.theme.get("glass"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        g
    }

    pub(super) fn apply_glass(&self) {
        #[cfg(unix)]
        if let Some(hypr) = &self.hypr
            && let Err(e) = self.glass.apply(hypr, &self.glass_settings(), false)
        {
            tracing::warn!("glass: {e}");
        }
    }

    pub(super) fn apply_glass_off(&self) {
        #[cfg(unix)]
        if let Some(hypr) = &self.hypr
            && let Err(e) = self.glass.apply(hypr, &self.glass_settings(), true)
        {
            tracing::warn!("glass: {e}");
        }
    }

    /// "Apply now" on the Glass page, or the rules were changed.
    pub(super) fn glass_now(&mut self, config: super::Config) {
        self.config = config;
        #[cfg(unix)]
        if let Some(hypr) = &self.hypr
            && let Err(e) = self.glass.apply(hypr, &self.glass_settings(), !self.config.caelestia.running)
        {
            self.cael_notify(e);
        }
        self.keep();
    }

    /// Caelestia re-colours the apps it themes (terminal, btop, GTK, Qt...) from scheme.json the way it does when
    /// it switches scheme itself; Luminescent only writes scheme.json, which only the shell watches.
    fn refresh_apps(&self) {
        if !self.config.caelestia.theme_apps || !self.places.signal_programs {
            return;
        }
        let Some(exe) = self.tools_which("caelestia") else { return };
        let first = std::fs::read_to_string(&exe)
            .ok()
            .and_then(|t| t.lines().next().map(str::to_owned))
            .unwrap_or_default();
        let mut py = first
            .strip_prefix("#!")
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or("python3")
            .to_owned();
        if py.ends_with("/env") {
            py = "python3".to_owned();
        }
        let code = "import json, sys\n\
                    from caelestia.utils.theme import apply_colours\n\
                    d = json.load(open(sys.argv[1], encoding='utf-8'))\n\
                    c = d.get('colours') or d.get('colors') or {}\n\
                    apply_colours({k: str(v).lstrip('#') for k, v in c.items()}, d.get('mode') or 'dark')\n";
        let args =
            ["-c".to_owned(), code.to_owned(), scheme::path(&self.places).to_string_lossy().into_owned()];
        if let Err(e) = crate::procs::run(std::path::Path::new(&py), &args, Duration::from_secs(60)) {
            tracing::warn!("Caelestia could not re-colour its apps: {e}");
        }
    }

    fn tools_which(&self, program: &str) -> Option<std::path::PathBuf> {
        self.wallpapers.tools.which(program)
    }

    /// scheme.json changed (Caelestia switched schemes or made one from a wallpaper): kept colours go back.
    pub(super) fn scheme_changed(&mut self) {
        std::thread::sleep(Duration::from_millis(if self.places.signal_programs { 600 } else { 20 }));
        self.scheme_pending.store(false, Ordering::SeqCst);
        self.tell_scheme();
        if !self.caelestia_on {
            return;
        }
        let d = scheme::file(&self.places);
        let now = scheme::colours(&self.places);
        let c = self.config.caelestia.clone();
        let kept: Vec<(String, String)> = if c.keep_scheme_colours {
            colours_of(c.scheme_colours.get(&scheme::scheme_id(d.as_ref())))
        } else {
            Vec::new()
        };
        // the active theme's own colours win over the ones kept for the scheme, and both go in one write so they
        // can never take turns overwriting each other
        let mine = colours_of(
            self.last.as_ref().and_then(|j| j.theme.get("caelestia")).and_then(|c| c.get("colours")),
        );
        let mut wanted = kept;
        for (k, v) in &mine {
            wanted.retain(|(w, _)| w != k);
            wanted.push((k.clone(), v.clone()));
        }
        let todo: Vec<(String, String)> = wanted
            .into_iter()
            .filter(|(k, v)| find(&now, k).is_some_and(|n| !n.eq_ignore_ascii_case(v)))
            .collect();
        if !mine.is_empty() {
            // caelestia made new colours under the theme's, those are what a theme without its own puts back
            let mut before = c.before_theme.clone();
            let known = before.clone();
            for (k, _) in &mine {
                if todo.iter().any(|(t, _)| t == k)
                    && let Some(n) = find(&now, k)
                {
                    before.insert(k.clone(), json!(n));
                }
            }
            if before != known {
                self.remember_before_theme(before);
            }
        }
        if !todo.is_empty() {
            match scheme::write_colours(&self.places, &todo) {
                Err(e) => tracing::warn!("could not put the kept Caelestia colours back: {e}"),
                Ok(()) => {
                    tracing::info!(
                        "put {} colours back into Caelestia's {} scheme",
                        todo.len(),
                        scheme::scheme_id(d.as_ref())
                    );
                    self.refresh_apps();
                    let t = self.config.terminal.clone();
                    self.push_terminal_colours(&t, false);
                }
            }
        } else {
            let t = self.config.terminal.clone();
            self.push_terminal_colours(&t, false);
        }
        (self.out)(Output::SchemeChanged);
    }

    /// The Colours page: edited colours go into scheme.json, and Caelestia re-colours its apps.
    pub(super) fn apply_colours(&mut self, config: super::Config, changes: &[(String, String)], more: bool) {
        self.config = config;
        let write = if more { scheme::write_more_colours } else { scheme::write_colours };
        match write(&self.places, changes) {
            Err(e) => self.cael_notify(e),
            Ok(()) => {
                self.refresh_apps();
                let t = self.config.terminal.clone();
                self.push_terminal_colours(&t, false);
            }
        }
    }

    /// Turns the extras (pictures for the lyrics and the lock screen) on or off; Caelestia restarts once.
    pub(super) fn set_extras(&mut self, config: super::Config, on: bool) {
        self.config = config;
        if on {
            let theme = self.last.as_ref().map(|j| j.theme.clone());
            let extras = theme.as_ref().and_then(|t| t.get("caelestia")).and_then(|c| c.get("extras"));
            if let Err(e) = self.look.write_state(extras, &self.state_more(theme.as_ref())) {
                tracing::warn!("{e}");
            }
            match self.look.build_mirror() {
                Err(e) => {
                    self.cael_notify(e);
                    self.setting("caelestia.extras", Value::Bool(false));
                    return;
                }
                Ok(msg) if !msg.is_empty() => self.cael_notify(msg),
                Ok(_) => {}
            }
        } else if let Err(e) = self.look.remove_mirror() {
            self.cael_notify(e);
            return;
        }
        self.setting("caelestia.extras", Value::Bool(on));
        if let Err(e) = self.look.restart_shell() {
            self.cael_notify(e);
        }
    }

    pub(super) fn lock_screen(&mut self) {
        if let Err(e) = self.look.lock_now() {
            self.cael_notify(format!("Could not lock: {e}"));
        }
    }
}
