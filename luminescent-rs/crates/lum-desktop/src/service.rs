//! The thread that moves the desktop along with a theme: the wallpaper first, then everything that follows it.
//! One job runs at a time, in the order themes were applied; a job whose theme was replaced meanwhile stops
//! after the wallpaper, because the newer theme does the rest itself.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use serde_json::{Map, Value};

use crate::places::{Places, Tools};
use crate::wallpaper::{Options, Wallpapers};

/// Settings the jobs need, read when a theme is applied.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub wallpaper: Options,
    /// Settings → Overlay & Interface → Performance mode: no wallpaper changes.
    pub performance_mode: bool,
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
}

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
            #[cfg(unix)]
            borders: crate::borders::Borders::default(),
            #[cfg(unix)]
            hypr: wallpapers.hypr().cloned(),
        };
        let spawned = std::thread::Builder::new().name("theme-desktop".into()).spawn(move || {
            for msg in rx {
                match msg {
                    Msg::Job(job) => worker.run(job),
                    Msg::Start(job) => worker.start(job),
                    Msg::Reloaded => worker.reloaded(),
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
}

struct Worker {
    wallpapers: Arc<Wallpapers>,
    latest: Arc<AtomicU64>,
    out: Sink,
    /// The newest job that went all the way through, for what a reload undoes.
    last: Option<Job>,
    #[cfg(unix)]
    borders: crate::borders::Borders,
    #[cfg(unix)]
    hypr: Option<lum_hypr::Hypr>,
}

impl Worker {
    fn run(&mut self, job: Job) {
        self.theme_wallpaper(&job);
        if self.latest.load(Ordering::SeqCst) != job.generation {
            return;
        }
        self.theme_borders(&job.theme);
        self.last = Some(job);
    }

    fn start(&mut self, job: Job) {
        self.theme_borders(&job.theme);
        self.last = Some(job);
    }

    fn reloaded(&mut self) {
        #[cfg(unix)]
        {
            self.borders.forget();
            if let Some(job) = self.last.take() {
                self.theme_borders(&job.theme);
                self.last = Some(job);
            }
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

    fn notify(&self, title: &str, text: String, ms: u32) {
        (self.out)(Output::Notify { title: title.to_owned(), text, ms });
    }

    /// The theme's wallpaper. A theme with none stops only the moving wallpaper this run started.
    fn theme_wallpaper(&self, job: &Job) {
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
        if let Err(e) = self.wallpapers.apply(&path, &job.config.wallpaper) {
            tracing::warn!("wallpaper: {e}");
        }
    }
}
