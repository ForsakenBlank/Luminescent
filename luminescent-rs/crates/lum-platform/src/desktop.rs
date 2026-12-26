//! Screens, the window rules our windows need and the desktop session the app runs in.
//!
//! Wayland lets no program place its own windows or keep them from taking the focus, so on Hyprland each
//! window carries an invisible marker in its title and window rules (run as Lua inside Hyprland, from
//! lum-hypr) do the rest, the same way `core/hypr.py` does it. Everywhere else most of this does nothing.

use crate::window::{self, WindowPlacer};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The Wayland app id, which Hyprland calls the window class.
pub const APP_ID: &str = "luminescent";

/// Title markers, the same characters as the Python app. They are invisible in a title.
pub mod marker {
    pub use lum_hypr::marker::*;
}

/// The namespace of the overlay's layers of the desktop that blur what is behind them.
pub use lum_hypr::lua::BLUR_NAMESPACE;

/// The unseen main window's title. It is a transparent pixel; on Hyprland a rule keeps it small, unfocused and
/// in a corner.
pub const ROOT_TITLE: &str = "Luminescent root";

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    pub name: String,
    /// Top-left corner in desktop coordinates (logical pixels on Hyprland, physical on Windows).
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub primary: bool,
    /// What bars and docks keep for themselves on each side (they stay above our windows). Caelestia's bar
    /// sits on the left, so the sides matter as much as the top and the bottom.
    pub top_inset: u32,
    pub bottom_inset: u32,
    pub left_inset: u32,
    pub right_inset: u32,
}

/// A window to open full size on one monitor (Hyprland only places it if a rule says so before it maps).
#[derive(Debug, Clone)]
pub struct Cover {
    pub title: String,
    pub monitor: String,
}

/// The title of the window a cover prefix opens on `monitor` (see [`Desktop::start`]). The space at the end
/// keeps `DP-1` from also matching `DP-10`.
pub fn cover_title(prefix: &str, monitor: &str) -> String {
    format!("{prefix} on {monitor} ")
}

/// Every screen, the primary one first. Empty when the system can not say (other Linux desktops).
pub fn monitors() -> Vec<Monitor> {
    let mut list = imp::monitors();
    list.sort_by_key(|m| !m.primary);
    list
}

/// Where the mouse pointer is, in desktop coordinates, when the system says.
pub fn cursor() -> Option<(i32, i32)> {
    imp::cursor()
}

/// Moves the mouse pointer to a point in desktop coordinates (the pickers' arrow keys). False when the system
/// does not let us.
pub fn move_cursor(x: i32, y: i32) -> bool {
    imp::move_cursor(x, y)
}

/// A window on screen: where it is on the desktop (layout pixels) and what it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Window {
    pub rect: [i32; 4],
    pub class: String,
    pub title: String,
    /// It has the keyboard, or had it last.
    pub active: bool,
}

/// The windows that can be seen, the ones on top first, and how round their corners are. Nothing where the desktop does
/// not say. It asks the compositor, so not on the UI thread.
pub fn windows() -> (Vec<Window>, f32) {
    imp::windows()
}

/// The window that has the keyboard (Hyprland only): its address, unless it is one of ours. Asks the
/// compositor, so call it off the UI thread.
pub fn active_window() -> Option<String> {
    imp::active_window()
}

/// Gives the keyboard back to `addr` (Hyprland only) without the mouse jumping: focusing a window makes Hyprland
/// warp the pointer onto it, so it is put back where it was. Asks the compositor; call it off the UI thread.
pub fn refocus(addr: &str) {
    imp::refocus(addr)
}

/// Gives the keyboard to `addr` whoever has it (Hyprland only), without the mouse jumping. Asks the compositor;
/// call it off the UI thread.
pub fn focus_app(addr: &str) {
    imp::focus_app(addr)
}

/// The compositor places our windows through rules (Hyprland), so a window's own position means nothing.
pub fn places_windows_by_rule() -> bool {
    #[cfg(target_os = "linux")]
    return lum_hypr::Hypr::from_env().is_some();
    #[cfg(not(target_os = "linux"))]
    return false;
}

/// Installs the rules for a separate app id (the spikes'): the same rules as the app's, the hidden main
/// window and `covers`, in a table of their own. `Ok(false)` means there is nothing to do here.
pub fn install_rules(app_id: &str, covers: &[Cover]) -> Result<bool, String> {
    imp::install_rules(app_id, covers)
}

/// Switches off the rules `install_rules` made for this app id.
pub fn remove_rules(app_id: &str) {
    imp::remove_rules(app_id)
}

/// Where the compositor really put this process's windows, one line each, for the spike's report. Empty when
/// the system does not say.
pub fn describe_windows() -> Vec<String> {
    imp::describe_windows()
}

/// Something the desktop told us.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopEvent {
    /// A bind of ours fired: its id, and when we heard of it (for the hotkey latency counter).
    Bind {
        id: String,
        at: std::time::Instant,
    },
    /// The compositor reloaded its config. Our rules are back already; binds must be made again.
    Reloaded,
    /// A monitor was plugged in or pulled out.
    MonitorsChanged,
    /// Another program's layer (a bar, say) came or went: what the bars leave free may be different now.
    BarsChanged,
    /// The computer goes to sleep, or the screen was locked.
    Sleeping,
    Locked,
    /// It woke up: what waits for a time may be late.
    Woke,
    /// These monitors show a full-screen window now (the bars are gone there).
    Fullscreen(Vec<String>),
    /// For the automations, while one listens ([`listen_for`]): which trigger, which of its outputs, and the values.
    News {
        what: &'static str,
        port: &'static str,
        values: serde_json::Map<String, serde_json::Value>,
    },
    /// Another window has the keyboard: its app and title. Also only while an automation wants it.
    Focused {
        app: String,
        title: String,
    },
    /// Another program opened a window.
    ForeignWindow {
        addr: String,
        class: String,
    },
}

static NEWS: AtomicBool = AtomicBool::new(false);

/// Whether anything wants [`DesktopEvent::News`]: windows come and go all day, and each would wake the app.
pub fn listen_for(news: bool) {
    NEWS.store(news, Ordering::Relaxed);
}

/// Whether this is a Hyprland session.
pub fn is_hyprland() -> bool {
    cfg!(unix) && std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty())
}

/// One of the automations' Hyprland actions (`hypr_go`...). Waits for the compositor: not on the UI thread.
pub fn act(what: &str, fields: &serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    #[cfg(unix)]
    {
        let hypr = lum_hypr::Hypr::from_env().ok_or("Hyprland is not running")?;
        lum_hypr::act::run(&hypr, what, fields)
    }
    #[cfg(not(unix))]
    {
        let _ = (what, fields);
        Err("this needs Hyprland".to_owned())
    }
}

/// The desktop the app runs in: who places the windows and where desktop events come from.
pub struct Desktop {
    placer: Arc<dyn WindowPlacer>,
    #[cfg(target_os = "linux")]
    hyprland: Option<hyprland::Session>,
}

impl Desktop {
    /// Sets the desktop up for our windows; call it before the first one opens. Each of `cover_prefixes`
    /// opens full size on a monitor when its title is [`cover_title`] (the dims and the overlay backdrops).
    pub fn start(cover_prefixes: &[&str]) -> Desktop {
        #[cfg(target_os = "linux")]
        if let Some(session) = hyprland::Session::start(cover_prefixes) {
            return Desktop { placer: session.placer(), hyprland: Some(session) };
        }
        let _ = cover_prefixes;
        #[cfg(windows)]
        return Desktop { placer: window::windows() };
        #[cfg(not(windows))]
        Desktop::none()
    }

    /// Nothing to place or listen to (tests, `--smoke`, no display).
    pub fn none() -> Desktop {
        Desktop {
            placer: window::none(),
            #[cfg(target_os = "linux")]
            hyprland: None,
        }
    }

    pub fn placer(&self) -> Arc<dyn WindowPlacer> {
        self.placer.clone()
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn hypr(&self) -> Option<&lum_hypr::Hypr> {
        self.hyprland.as_ref().map(|s| &s.hypr)
    }

    /// Plain words for the log and `ctl status`.
    pub fn describe(&self) -> &'static str {
        #[cfg(target_os = "linux")]
        if self.hyprland.is_some() {
            return "Hyprland";
        }
        if cfg!(windows) { "Windows" } else { "no window placement" }
    }

    /// Starts listening for desktop events on `runtime`; each one goes to `sink`.
    pub fn listen(
        &self,
        runtime: &tokio::runtime::Handle,
        sink: impl Fn(DesktopEvent) + Send + Sync + 'static,
    ) {
        #[cfg(target_os = "linux")]
        if let Some(session) = &self.hyprland {
            session.listen(runtime, Arc::new(sink));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (runtime, sink);
    }

    /// Makes another program's window float above ours, centred on the area `[x, y, width, height]` (the
    /// screen with the mouse). Only Hyprland can do this; elsewhere windows already open on top.
    pub fn float_foreign(&self, addr: &str, area: [i32; 4]) {
        #[cfg(target_os = "linux")]
        if let Some(session) = &self.hyprland {
            let [x, y, w, h] = area;
            session.sync().float_on_top(addr, lum_hypr::sync::Area { x, y, w, h });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (addr, area);
    }

    /// Puts a window floated by [`Desktop::float_foreign`] back into the tiling layout.
    pub fn unfloat_foreign(&self, addr: &str) {
        #[cfg(target_os = "linux")]
        if let Some(session) = &self.hyprland {
            session.sync().unfloat(addr);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = addr;
    }

    /// Blurs what is behind the overlay's layers of the desktop that ask for it (Hyprland only: a layer has no title
    /// for the blur marker, so a layer rule does it). Put back after every config reload; off takes it out.
    pub fn set_layer_blur(&self, on: bool) {
        #[cfg(target_os = "linux")]
        if let Some(session) = &self.hyprland {
            session.set_layer_blur(on);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = on;
    }

    /// Our binds go quiet; call it on the way out.
    pub fn shutdown(&self) {
        #[cfg(target_os = "linux")]
        if let Some(session) = &self.hyprland {
            session.shutdown();
        }
    }
}

#[cfg(target_os = "linux")]
mod hyprland {
    use super::{DesktopEvent, ROOT_TITLE, cover_title};
    use crate::window::WindowPlacer;
    use crate::window::hyprland::HyprPlacer;
    use lum_hypr::events::{self, Event};
    use lum_hypr::lua::Cover;
    use lum_hypr::sync::WindowSync;
    use lum_hypr::{Hypr, fifo};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Works out which monitors show a full-screen window whenever that can have changed, on a thread of its own
    /// that sleeps in between. Nothing is asked while no window is full screen.
    fn watch_fullscreen(
        hypr: lum_hypr::Hypr,
        sink: Arc<dyn Fn(DesktopEvent) + Send + Sync>,
    ) -> impl Fn(&Event) + Send {
        let any = Arc::new(AtomicBool::new(false));
        let (ask, asked) = std::sync::mpsc::channel::<()>();
        let seen = any.clone();
        let started = std::thread::Builder::new().name("lum-fullscreen".into()).spawn(move || {
            let mut last: Vec<String> = Vec::new();
            while asked.recv().is_ok() {
                // a workspace switch sends several events at once: one answer does for all of them
                while asked.try_recv().is_ok() {}
                let now = hypr.fullscreen_monitors();
                seen.store(!now.is_empty(), Ordering::Relaxed);
                if now != last {
                    last.clone_from(&now);
                    sink(DesktopEvent::Fullscreen(now));
                }
            }
        });
        if let Err(e) = started {
            tracing::warn!("could not watch for full-screen windows: {e}");
        }
        // one may be up already
        let _ = ask.send(());
        move |event| {
            let changed = match event {
                Event::Other { name, .. } => matches!(
                    name.as_str(),
                    "fullscreen" | "workspacev2" | "focusedmonv2" | "moveworkspacev2" | "movewindowv2"
                ),
                Event::CloseWindow { .. } => any.load(Ordering::Relaxed),
                Event::MonitorsChanged { .. } => true,
                _ => false,
            };
            if changed {
                let _ = ask.send(());
            }
        }
    }

    /// Hyprland's events in the words of the automations. A window that closes only gives its address, so what is open
    /// is kept here.
    struct News {
        hypr: Hypr,
        sink: Arc<dyn Fn(DesktopEvent) + Send + Sync>,
        /// App, title and workspace by address; `None` until something listens.
        windows: Option<std::collections::HashMap<String, [String; 3]>>,
    }

    impl News {
        fn new(hypr: Hypr, sink: Arc<dyn Fn(DesktopEvent) + Send + Sync>) -> News {
            News { hypr, sink, windows: None }
        }

        fn say(&self, what: &'static str, port: &'static str, values: &[(&str, &str)]) {
            let values = values.iter().map(|(k, v)| ((*k).to_owned(), serde_json::json!(v))).collect();
            (self.sink)(DesktopEvent::News { what, port, values });
        }

        fn event(&mut self, event: &Event) {
            if !super::NEWS.load(Ordering::Relaxed) {
                self.windows = None;
                return;
            }
            if self.windows.is_none() {
                let known = self.hypr.clients().into_iter();
                let all = known.map(|c| (c.address, [c.class, c.title, c.workspace.name])).collect();
                self.windows = Some(all);
            }
            let windows = self.windows.get_or_insert_default();
            match event {
                Event::OpenWindow { addr, workspace, class, title } if class != super::APP_ID => {
                    let values = [class.clone(), title.clone(), workspace.clone()];
                    windows.insert(addr.clone(), values);
                    self.say(
                        "hypr_window",
                        "opened",
                        &[("app", class), ("title", title), ("workspace", workspace)],
                    );
                }
                Event::CloseWindow { addr } => {
                    let Some([app, title, workspace]) = windows.remove(addr) else { return };
                    if app != super::APP_ID {
                        self.say(
                            "hypr_window",
                            "closed",
                            &[("app", &app), ("title", &title), ("workspace", &workspace)],
                        );
                    }
                }
                Event::MonitorsChanged { name, added } => {
                    let port = if *added { "plugged" } else { "unplugged" };
                    self.say("hypr_monitor", port, &[("monitor", name)]);
                }
                Event::ActiveWindow { class, title } if class != super::APP_ID => {
                    (self.sink)(DesktopEvent::Focused { app: class.clone(), title: title.clone() });
                }
                Event::Other { name, data } => match name.as_str() {
                    "windowtitlev2" => {
                        if let Some((addr, title)) = data.split_once(',')
                            && let Some(known) = windows.get_mut(&format!("0x{addr}"))
                        {
                            title.clone_into(&mut known[1]);
                        }
                    }
                    // the monitor is asked for: the event names only the workspace
                    "workspacev2" => {
                        let name = data.split_once(',').map_or(data.as_str(), |(_, n)| n).trim().to_owned();
                        let on = self.hypr.monitors().into_iter().find(|m| m.active_workspace.name == name);
                        let monitor = on.map(|m| m.name).unwrap_or_default();
                        self.say("hypr_workspace", "changed", &[("workspace", &name), ("monitor", &monitor)]);
                    }
                    "submap" => self.say("hypr_submap", "changed", &[("submap", data.trim())]),
                    _ => {}
                },
                _ => {}
            }
        }
    }

    pub struct Session {
        pub hypr: Hypr,
        sync: WindowSync,
        placer: Arc<HyprPlacer>,
        covers: Arc<Vec<String>>,
        /// The layer blur rule is wanted (a reload throws it away with the other runtime rules).
        layer_blur: Arc<AtomicBool>,
    }

    impl Session {
        pub fn start(cover_prefixes: &[&str]) -> Option<Session> {
            let hypr = Hypr::from_env()?;
            // a test copy (LUMINESCENT_NO_HOOK) must not wipe the binds of the real one
            if std::env::var_os("LUMINESCENT_NO_HOOK").is_none()
                && let Err(e) = hypr.bootstrap()
            {
                tracing::warn!("could not install the Hyprland helpers: {e}");
            }
            let covers: Arc<Vec<String>> = Arc::new(cover_prefixes.iter().map(|p| (*p).to_owned()).collect());
            let layer_blur = Arc::new(AtomicBool::new(false));
            install_extras(&hypr, &covers, &layer_blur);
            let (sync, _thread) = WindowSync::start(hypr.clone());
            let placer = Arc::new(HyprPlacer::new(sync.clone()));
            Some(Session { hypr, sync, placer, covers, layer_blur })
        }

        /// The socket can be slow to answer, so the rule goes in on a thread of its own, and only on a change.
        pub fn set_layer_blur(&self, on: bool) {
            if self.layer_blur.swap(on, Ordering::Relaxed) == on {
                return;
            }
            let hypr = self.hypr.clone();
            let spawned = std::thread::Builder::new().name("layer-blur".into()).spawn(move || {
                if let Err(e) = hypr.layer_blur(on) {
                    tracing::warn!("could not set the blur rule for the overlay's layers: {e}");
                }
            });
            if let Err(e) = spawned {
                tracing::warn!("could not set the blur rule: {e}");
            }
        }

        pub fn placer(&self) -> Arc<dyn WindowPlacer> {
            self.placer.clone()
        }

        pub fn sync(&self) -> &WindowSync {
            &self.sync
        }

        pub fn listen(
            &self,
            runtime: &tokio::runtime::Handle,
            sink: Arc<dyn Fn(DesktopEvent) + Send + Sync>,
        ) {
            let (hypr, sync, placer, covers) =
                (self.hypr.clone(), self.sync.clone(), self.placer.clone(), self.covers.clone());
            let layer_blur = self.layer_blur.clone();
            let app_id = hypr.names().app_id.clone();
            let to_app = sink.clone();
            let again = hypr.clone();
            let full = watch_fullscreen(hypr.clone(), sink.clone());
            let mut news = News::new(hypr.clone(), sink.clone());
            runtime.spawn(events::listen(hypr, move |event| {
                sync.event(&event);
                full(&event);
                news.event(&event);
                match event {
                    Event::OpenWindow { addr, class, .. } if class != app_id => {
                        to_app(DesktopEvent::ForeignWindow { addr, class })
                    }
                    Event::CloseWindow { .. } => placer.forget_all(),
                    Event::MonitorsChanged { .. } => {
                        install_extras(&again, &covers, &layer_blur);
                        to_app(DesktopEvent::MonitorsChanged);
                    }
                    // not our own surfaces, which come and go all the time
                    Event::LayersChanged { namespace } if !namespace.starts_with("luminescent") => {
                        to_app(DesktopEvent::BarsChanged);
                    }
                    Event::ConfigReloaded => {
                        install_extras(&again, &covers, &layer_blur);
                        to_app(DesktopEvent::Reloaded);
                    }
                    _ => {}
                }
            }));
            let path = self.hypr.names().fifo.clone();
            runtime.spawn(async move {
                if let Err(e) = fifo::listen(&path, move |id| {
                    sink(DesktopEvent::Bind { id, at: std::time::Instant::now() })
                })
                .await
                {
                    tracing::error!("could not read {}: {e}", path.display());
                }
            });
        }

        pub fn shutdown(&self) {
            self.sync.stop();
            self.hypr.shutdown();
            if self.layer_blur.load(Ordering::Relaxed) {
                let _ = self.hypr.layer_blur(false);
            }
        }
    }

    /// The rules the Python app does not have: the hidden main window's, and a cover rule per prefix and
    /// monitor. They go after the bootstrap and again whenever monitors change or the config reloads.
    fn install_extras(hypr: &Hypr, prefixes: &[String], layer_blur: &AtomicBool) {
        if let Err(e) = hypr.root_rule(ROOT_TITLE) {
            tracing::warn!("could not set the main window's rule: {e}");
        }
        if layer_blur.load(Ordering::Relaxed)
            && let Err(e) = hypr.layer_blur(true)
        {
            tracing::warn!("could not set the blur rule for the overlay's layers: {e}");
        }
        let covers: Vec<Cover> = hypr
            .monitors()
            .iter()
            .flat_map(|m| {
                let (width, height) = m.logical_size();
                prefixes.iter().map(move |p| Cover {
                    title: cover_title(p, &m.name),
                    monitor: m.name.clone(),
                    width,
                    height,
                })
            })
            .collect();
        if let Err(e) = hypr.cover_monitors(&covers) {
            tracing::warn!("could not set the cover rules: {e}");
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Cover, Monitor, ROOT_TITLE};
    use lum_hypr::lua::{self, Names};
    use lum_hypr::{Hypr, marker};

    pub fn monitors() -> Vec<Monitor> {
        let Some(hypr) = Hypr::from_env() else { return Vec::new() };
        hypr.monitors()
            .into_iter()
            .map(|m| {
                let (width, height) = m.logical_size();
                let [left, top, right, bottom] = m.reserved();
                Monitor {
                    name: m.name,
                    x: m.x,
                    y: m.y,
                    width,
                    height,
                    scale: m.scale.max(0.1) as f32,
                    primary: m.focused,
                    top_inset: top.max(0) as u32,
                    bottom_inset: bottom.max(0) as u32,
                    left_inset: left.max(0) as u32,
                    right_inset: right.max(0) as u32,
                }
            })
            .collect()
    }

    pub fn cursor() -> Option<(i32, i32)> {
        Hypr::from_env()?.cursor_pos()
    }

    pub fn move_cursor(x: i32, y: i32) -> bool {
        Hypr::from_env().is_some_and(|h| h.move_cursor(x, y).is_ok())
    }

    pub fn windows() -> (Vec<super::Window>, f32) {
        let Some(hypr) = Hypr::from_env() else { return Default::default() };
        let monitors = hypr.monitors();
        let shown: Vec<i64> = monitors.iter().map(|m| m.active_workspace.id).collect();
        let special: Vec<i64> =
            monitors.iter().map(|m| m.special_workspace.id).filter(|id| *id != 0).collect();
        // one that fills its monitor is over the floating ones
        let fills = |c: &lum_hypr::socket::Client| {
            monitors.iter().any(|m| {
                let (w, h) = m.logical_size();
                c.at == (m.x, m.y) && c.size == (w as i32, h as i32)
            })
        };
        let mut clients: Vec<_> = hypr
            .clients()
            .into_iter()
            .filter(|c| !c.hidden && c.class != super::APP_ID && c.size.0 > 0)
            .filter(|c| c.pinned || shown.contains(&c.workspace.id) || special.contains(&c.workspace.id))
            .collect();
        clients.sort_by_key(|c| {
            let on_special = special.contains(&c.workspace.id);
            (!c.pinned, !on_special, !fills(c), !c.floating, c.focus_history_id)
        });
        let first = clients.iter().map(|c| c.focus_history_id).min();
        let windows = clients
            .into_iter()
            .map(|c| super::Window {
                rect: [c.at.0, c.at.1, c.size.0, c.size.1],
                active: Some(c.focus_history_id) == first,
                class: c.class,
                title: c.title,
            })
            .collect();
        let round = hypr.option("decoration:rounding").and_then(|v| v.as_f64()).unwrap_or(0.0);
        (windows, round as f32)
    }

    pub fn active_window() -> Option<String> {
        let hypr = Hypr::from_env()?;
        let win = hypr.query("activewindow")?;
        let class = win.get("class").and_then(|c| c.as_str()).unwrap_or_default();
        let addr = win.get("address").and_then(|a| a.as_str()).unwrap_or_default();
        (class != super::APP_ID && !addr.is_empty()).then(|| addr.to_owned())
    }

    pub fn refocus(addr: &str) {
        let Some(hypr) = Hypr::from_env() else { return };
        // only when one of ours took the keyboard meanwhile
        let ours = hypr
            .query("activewindow")
            .is_some_and(|w| w.get("class").and_then(|c| c.as_str()) == Some(super::APP_ID));
        if ours {
            focus_app(addr);
        }
    }

    pub fn focus_app(addr: &str) {
        let Some(hypr) = Hypr::from_env() else { return };
        let at = hypr.cursor_pos();
        if let Err(e) = hypr.lua(&lua::focus(addr)) {
            tracing::warn!("could not give {addr} the keyboard: {e}");
        }
        if let Some((x, y)) = at {
            let _ = hypr.move_cursor(x, y);
        }
    }

    fn spike(app_id: &str) -> Option<Hypr> {
        let runtime = lum_hypr::socket::runtime_dir()?;
        let hypr = Hypr::from_env()?;
        // its own table and class, so it never touches a running Luminescent
        let names = Names {
            table: "LUMSPIKE".to_owned(),
            app_id: app_id.to_owned(),
            fifo: runtime.join("luminescent").join("spike.fifo"),
        };
        Some(Hypr::at(hypr.socket_path().parent()?, names))
    }

    pub fn install_rules(app_id: &str, covers: &[Cover]) -> Result<bool, String> {
        let Some(hypr) = spike(app_id) else { return Ok(false) };
        hypr.bootstrap()?;
        hypr.root_rule(ROOT_TITLE)?;
        let screens = hypr.monitors();
        let covers: Vec<lua::Cover> = covers
            .iter()
            .filter_map(|c| {
                let m = screens.iter().find(|m| m.name == c.monitor)?;
                let (width, height) = m.logical_size();
                Some(lua::Cover { title: c.title.clone(), monitor: c.monitor.clone(), width, height })
            })
            .collect();
        hypr.cover_monitors(&covers)?;
        Ok(true)
    }

    pub fn remove_rules(app_id: &str) {
        let Some(hypr) = spike(app_id) else { return };
        let t = &hypr.names().table;
        let code = format!(
            "if {t} then for _, r in pairs({t}.rules or {{}}) do pcall(function() r:set_enabled(false) end) end \
             {t}.rules_version = nil if {t}.root_rule then pcall(function() {t}.root_rule:set_enabled(false) end) end end"
        );
        let cleared = hypr.lua(&code).and_then(|()| hypr.lua(&lua::clear_cover_rules(hypr.names())));
        if let Err(e) = cleared {
            tracing::warn!("could not switch off the window rules: {e}");
        }
    }

    pub fn describe_windows() -> Vec<String> {
        let Some(hypr) = Hypr::from_env() else { return Vec::new() };
        let me = i64::from(std::process::id());
        hypr.clients()
            .into_iter()
            .filter(|c| c.pid == me)
            .map(|c| {
                let title = marker::strip(&c.title);
                format!(
                    "\"{title}\" at {},{} size {}x{} on monitor {} floating={} pinned={} focused={}",
                    c.at.0,
                    c.at.1,
                    c.size.0,
                    c.size.1,
                    c.monitor,
                    c.floating,
                    c.pinned,
                    c.focus_history_id == 0
                )
            })
            .collect()
    }
}

#[cfg(windows)]
mod imp {
    use super::{Cover, Monitor};
    use windows_sys::Win32::Foundation::{LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
    use windows_sys::core::BOOL;

    unsafe extern "system" fn collect(monitor: HMONITOR, _dc: HDC, _rect: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the &mut Vec<Monitor> monitors() passed in, alive for the whole enumeration.
        let list = unsafe { &mut *(data as *mut Vec<Monitor>) };
        // SAFETY: plain reads of a monitor handle Windows just gave us, into structs sized for the call.
        unsafe {
            let mut info = std::mem::zeroed::<MONITORINFOEXW>();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(monitor, &mut info.monitorInfo) == 0 {
                return TRUE;
            }
            let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) != 0 {
                dpi_x = 96;
            }
            let r = info.monitorInfo.rcMonitor;
            let work = info.monitorInfo.rcWork;
            let end = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
            list.push(Monitor {
                name: String::from_utf16_lossy(&info.szDevice[..end]),
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(0) as u32,
                height: (r.bottom - r.top).max(0) as u32,
                scale: dpi_x as f32 / 96.0,
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                top_inset: (work.top - r.top).max(0) as u32,
                bottom_inset: (r.bottom - work.bottom).max(0) as u32,
                left_inset: (work.left - r.left).max(0) as u32,
                right_inset: (r.right - work.right).max(0) as u32,
            });
        }
        TRUE
    }

    pub fn cursor() -> Option<(i32, i32)> {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut at = POINT { x: 0, y: 0 };
        // SAFETY: writes into the POINT it is given.
        (unsafe { GetCursorPos(&mut at) } != 0).then_some((at.x, at.y))
    }

    pub fn windows() -> (Vec<super::Window>, f32) {
        Default::default()
    }

    pub fn active_window() -> Option<String> {
        None
    }

    pub fn refocus(_addr: &str) {}

    pub fn focus_app(_addr: &str) {}

    pub fn move_cursor(x: i32, y: i32) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;
        // SAFETY: no pointers involved; Windows keeps the point on the desktop itself.
        unsafe { SetCursorPos(x, y) != 0 }
    }

    pub fn monitors() -> Vec<Monitor> {
        let mut list: Vec<Monitor> = Vec::new();
        // SAFETY: the callback only runs during this call, while `list` is borrowed mutably here.
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(collect),
                &mut list as *mut _ as LPARAM,
            );
        }
        list
    }

    pub fn install_rules(_app_id: &str, _covers: &[Cover]) -> Result<bool, String> {
        Ok(false)
    }

    pub fn remove_rules(_app_id: &str) {}

    pub fn describe_windows() -> Vec<String> {
        Vec::new()
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::{Cover, Monitor};

    pub fn monitors() -> Vec<Monitor> {
        Vec::new()
    }

    pub fn cursor() -> Option<(i32, i32)> {
        None
    }

    pub fn windows() -> (Vec<super::Window>, f32) {
        Default::default()
    }

    pub fn active_window() -> Option<String> {
        None
    }

    pub fn refocus(_addr: &str) {}

    pub fn focus_app(_addr: &str) {}

    pub fn move_cursor(_x: i32, _y: i32) -> bool {
        false
    }

    pub fn install_rules(_app_id: &str, _covers: &[Cover]) -> Result<bool, String> {
        Ok(false)
    }

    pub fn remove_rules(_app_id: &str) {}

    pub fn describe_windows() -> Vec<String> {
        Vec::new()
    }
}

/// Whether windows can be opened at all. On Linux that needs a Wayland or X11 display; CI and SSH sessions
/// have none, and the app then runs without windows.
pub fn has_display() -> bool {
    if cfg!(target_os = "linux") {
        ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()))
    } else {
        true
    }
}
