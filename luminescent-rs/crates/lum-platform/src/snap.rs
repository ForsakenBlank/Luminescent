//! Moving another program's window for the window snapper. On Hyprland the window is made floating and then
//! sized and moved inside its monitor's free area (the bars stay clear); "back into tiling" floats it no more.
//! On Windows the window is moved inside its screen's work area, a maximised window is restored first, and
//! Windows 10 and 11's invisible resize borders are allowed for so the gaps look even; "back" puts it where
//! it was. Every call asks the system, so make them off the UI thread.

pub use lum_screen::snap::Area;

/// The window that has the keyboard, and the free area of its screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    /// Hyprland's address, or the window handle on Windows.
    pub id: String,
    pub floating: bool,
    /// Full screen or maximised: it has to leave that before it can be moved (Hyprland).
    pub fullscreen: bool,
    /// Where it is now, where the system says so with the rest (Hyprland).
    pub rect: Option<Area>,
    /// The screen minus bars, docks and the taskbar, in desktop coordinates.
    pub area: Area,
    /// Real pixels per layout pixel on that screen (Windows sizes the gap by it).
    pub scale: f64,
    /// Every screen (Hyprland), and which of them it is on.
    pub screens: Vec<OnScreen>,
    pub on: usize,
}

/// A screen a window can be sent to.
#[derive(Debug, Clone, PartialEq)]
pub struct OnScreen {
    /// Free of bars and docks, like [`Window::area`].
    pub area: Area,
    /// The workspace it shows, the way Hyprland's Lua takes it.
    pub workspace: String,
}

impl Window {
    /// The free area of every screen.
    pub fn areas(&self) -> Vec<Area> {
        self.screens.iter().map(|s| s.area).collect()
    }
}

/// What [`active`] found.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    Window(Window),
    /// Nothing to snap: the desktop, nothing focused, or one of our own windows (they snap with their own
    /// buttons).
    Nothing,
    /// This desktop can not move other programs' windows.
    Unsupported,
}

pub fn active() -> Found {
    imp::active()
}

/// Puts the window at `rect` (x, y, width, height).
pub fn place(window: &Window, rect: Area) {
    imp::place(window, rect)
}

/// Sends the window to the workspace that screen `to` shows, as it is: a tiled one stays tiled.
pub fn send(window: &Window, to: usize) {
    imp::send(window, to)
}

/// The gaps of Hyprland's own tiling: at the edge of the screen and on each window's side.
pub fn tiling_gaps() -> Option<(i32, i32)> {
    imp::tiling_gaps()
}

/// Where the window is now, kept so "back" can put it there again.
pub fn rect(window: &Window) -> Option<Area> {
    imp::rect(window)
}

/// How a window was before it was snapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Before {
    pub floating: bool,
    pub rect: Option<Area>,
}

/// Undoes the snapping: a floating window goes back to where it was, a tiled one back into the layout.
pub fn put_back(window: &Window, before: Before) {
    imp::put_back(window, before)
}

/// The same calls against a given Hyprland (the fake one in tests).
#[cfg(target_os = "linux")]
pub mod hyprland {
    use super::{Area, Before, Found, OnScreen, Window};
    use lum_hypr::{Hypr, lua};

    pub fn active(hypr: &Hypr) -> Found {
        let Some(win) = hypr.query("activewindow") else { return Found::Nothing };
        let text = |k: &str| win.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
        let (addr, class) = (text("address"), text("class"));
        if addr.is_empty() || class == crate::desktop::APP_ID {
            return Found::Nothing;
        }
        let floating = win.get("floating").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let on = win.get("monitor").and_then(serde_json::Value::as_i64);
        let monitors = hypr.monitors();
        let at = monitors.iter().position(|m| Some(m.id) == on);
        let Some(at) = at.or_else(|| monitors.iter().position(|m| m.focused)) else {
            return Found::Nothing;
        };
        let screens: Vec<OnScreen> = monitors
            .iter()
            .map(|m| OnScreen {
                area: lum_screen::snap::usable_area(
                    m.x,
                    m.y,
                    m.width,
                    m.height,
                    m.scale,
                    m.transform,
                    m.reserved(),
                ),
                workspace: match &m.active_workspace {
                    w if w.id > 0 => w.id.to_string(),
                    w => lua::lstr(&format!("name:{}", w.name)),
                },
            })
            .collect();
        let (area, scale) = (screens[at].area, monitors[at].scale);
        let pair = |key: &str| {
            let list = win.get(key)?.as_array()?;
            Some((list.first()?.as_i64()? as i32, list.get(1)?.as_i64()? as i32))
        };
        let rect = pair("at").zip(pair("size")).map(|((x, y), (w, h))| (x, y, w, h));
        // a number (which kind), or yes and no before 0.42
        let fullscreen =
            win.get("fullscreen").is_some_and(|v| v.as_bool() == Some(true) || v.as_i64() > Some(0));
        Found::Window(Window { id: addr, floating, fullscreen, rect, area, scale, screens, on: at })
    }

    /// The Lua that takes the window to the screen `rect` is on, when that is another one. Placing it there is not
    /// enough: it would still belong to the workspace it came from.
    fn over(window: &Window, (x, y, w, h): Area) -> String {
        let (cx, cy) = (x + w / 2, y + h / 2);
        let inside = |(x, y, w, h): Area| (x..x + w).contains(&cx) && (y..y + h).contains(&cy);
        match window.screens.iter().position(|s| inside(s.area)) {
            Some(to) if to != window.on => {
                format!("{} ", lua::to_workspace(&window.id, &window.screens[to].workspace))
            }
            _ => String::new(),
        }
    }

    pub fn send(hypr: &Hypr, window: &Window, to: usize) {
        let Some(screen) = window.screens.get(to) else { return };
        if let Err(e) = hypr.lua(&lua::to_workspace(&window.id, &screen.workspace)) {
            tracing::warn!("could not send the window to the other screen: {e}");
        }
    }

    pub fn tiling_gaps(hypr: &Hypr) -> Option<(i32, i32)> {
        let gap = |name: &str| Some(hypr.option(&format!("general:{name}"))?.as_i64()?.clamp(0, 200) as i32);
        Some((gap("gaps_out")?, gap("gaps_in")?))
    }

    pub fn place(hypr: &Hypr, window: &Window, rect: Area) {
        let (x, y, w, h) = rect;
        let mut code = String::new();
        if window.fullscreen {
            code.push_str(&lua::leave_fullscreen(&window.id));
            code.push(' ');
        }
        if !window.floating {
            code.push_str(&lua::float(&window.id, true));
            code.push(' ');
        }
        code.push_str(&over(window, rect));
        code.push_str(&format!("{} {}", lua::resize(&window.id, w, h), lua::move_other(&window.id, x, y)));
        if let Err(e) = hypr.lua(&code) {
            tracing::warn!("could not snap the window: {e}");
        }
    }

    pub fn put_back(hypr: &Hypr, window: &Window, before: Before) {
        let code = match before {
            Before { floating: true, rect: Some(rect) } => {
                let (x, y, w, h) = rect;
                let (size, at) = (lua::resize(&window.id, w, h), lua::move_other(&window.id, x, y));
                format!("{}{size} {at}", over(window, rect))
            }
            Before { floating: false, rect } if window.floating => {
                let over = rect.map(|r| over(window, r)).unwrap_or_default();
                format!("{over}{}", lua::float(&window.id, false))
            }
            _ => return,
        };
        if let Err(e) = hypr.lua(&code) {
            tracing::warn!("could not put the window back: {e}");
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{Area, Before, Found, Window, hyprland};
    use lum_hypr::Hypr;

    pub fn active() -> Found {
        match Hypr::from_env() {
            Some(hypr) => hyprland::active(&hypr),
            None => Found::Unsupported,
        }
    }

    pub fn place(window: &Window, rect: Area) {
        if let Some(hypr) = Hypr::from_env() {
            hyprland::place(&hypr, window, rect);
        }
    }

    pub fn send(window: &Window, to: usize) {
        if let Some(hypr) = Hypr::from_env() {
            hyprland::send(&hypr, window, to);
        }
    }

    pub fn tiling_gaps() -> Option<(i32, i32)> {
        hyprland::tiling_gaps(&Hypr::from_env()?)
    }

    pub fn rect(window: &Window) -> Option<Area> {
        window.rect
    }

    pub fn put_back(window: &Window, before: Before) {
        if let Some(hypr) = Hypr::from_env() {
            hyprland::put_back(&hypr, window, before);
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{Area, Before, Found, Window};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, IsZoomed, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow,
    };

    fn hwnd_of(window: &Window) -> HWND {
        window.id.parse::<isize>().unwrap_or(0) as HWND
    }

    fn empty() -> RECT {
        RECT { left: 0, top: 0, right: 0, bottom: 0 }
    }

    pub fn active() -> Found {
        // SAFETY: plain queries about the foreground window into buffers and structs sized for each call.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
                return Found::Nothing;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId() {
                return Found::Nothing;
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
                return Found::Nothing;
            }
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
                return Found::Nothing;
            }
            let r = info.rcWork;
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 };
            Found::Window(Window {
                id: (hwnd as isize).to_string(),
                floating: true,
                fullscreen: false,
                rect: None,
                area: (r.left, r.top, r.right - r.left, r.bottom - r.top),
                scale,
                screens: Vec::new(),
                on: 0,
            })
        }
    }

    pub fn send(_window: &Window, _to: usize) {}

    pub fn tiling_gaps() -> Option<(i32, i32)> {
        None
    }

    pub fn rect(window: &Window) -> Option<Area> {
        let mut r = empty();
        // SAFETY: a RECT to write into; a stale handle just fails.
        (unsafe { GetWindowRect(hwnd_of(window), &mut r) } != 0).then_some((
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
        ))
    }

    /// Windows 10 and 11 windows have invisible resize borders: left, top, right and bottom of them.
    fn borders(hwnd: HWND) -> [i32; 4] {
        let (mut outer, mut frame) = (empty(), empty());
        // SAFETY: both RECTs are written by the calls, sized as they expect.
        unsafe {
            GetWindowRect(hwnd, &mut outer);
            let got = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut frame as *mut RECT).cast(),
                std::mem::size_of::<RECT>() as u32,
            );
            if got != 0 {
                return [0; 4];
            }
        }
        [
            frame.left - outer.left,
            frame.top - outer.top,
            outer.right - frame.right,
            outer.bottom - frame.bottom,
        ]
    }

    fn move_to(hwnd: HWND, (x, y, w, h): Area) {
        // SAFETY: a live window of another program; these calls only restore and move it.
        unsafe {
            if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetWindowPos(hwnd, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    pub fn place(window: &Window, rect: Area) {
        let hwnd = hwnd_of(window);
        // SAFETY: as above; a maximised window ignores SetWindowPos, so it is restored before the borders are read
        unsafe {
            if IsZoomed(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
        }
        move_to(hwnd, lum_screen::snap::with_borders(rect, borders(hwnd)));
    }

    pub fn put_back(window: &Window, before: Before) {
        let before = before.rect;
        if let Some(rect) = before {
            move_to(hwnd_of(window), rect);
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    use super::{Area, Before, Found, Window};

    pub fn active() -> Found {
        Found::Unsupported
    }

    pub fn place(_window: &Window, _rect: Area) {}

    pub fn send(_window: &Window, _to: usize) {}

    pub fn tiling_gaps() -> Option<(i32, i32)> {
        None
    }

    pub fn rect(_window: &Window) -> Option<Area> {
        None
    }

    pub fn put_back(_window: &Window, _before: Before) {}
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use lum_hypr::fake::FakeHyprland;

    const MONITORS: &str = r#"[
        {"id": 0, "name": "DP-1", "x": 0, "y": 0, "width": 1920, "height": 1080, "scale": 1.0, "transform": 0,
         "focused": false, "reserved": [0, 30, 0, 0], "activeWorkspace": {"id": 3, "name": "3"}},
        {"id": 1, "name": "DP-2", "x": 1920, "y": 0, "width": 3840, "height": 2160, "scale": 1.5, "transform": 0,
         "focused": true, "reserved": [0, 40, 0, 0], "activeWorkspace": {"id": -1337, "name": "gaming"}}
    ]"#;

    fn fake(active: &'static str) -> FakeHyprland {
        let fake = FakeHyprland::start();
        fake.set_monitors(MONITORS);
        fake.answer(move |c| (c == "j/activewindow").then(|| active.to_owned()));
        fake
    }

    fn screens() -> Vec<OnScreen> {
        vec![
            OnScreen { area: (0, 30, 1920, 1050), workspace: "3".into() },
            OnScreen { area: (1920, 40, 2560, 1400), workspace: "\"name:gaming\"".into() },
        ]
    }

    #[test]
    fn a_window_is_taken_to_the_other_screen_s_workspace() {
        let fake = fake(r#"{"address": "0xabc", "class": "kitty", "floating": true, "monitor": 0}"#);
        let Found::Window(w) = hyprland::active(&fake.hypr()) else { panic!("a window") };
        hyprland::place(&fake.hypr(), &w, (1928, 48, 1268, 1384));
        let sent = fake.wait_for(|c| c.contains("resize")).expect("a command");
        let over = sent.find("workspace = \"name:gaming\"").expect("sent over");
        assert!(over < sent.find("window.resize").expect("sized"), "{sent}");
        fake.clear();
        hyprland::place(&fake.hypr(), &w, (8, 48, 1268, 900));
        let sent = fake.wait_for(|c| c.contains("resize")).expect("a command");
        assert!(!sent.contains("workspace"), "{sent}");
        fake.clear();
        hyprland::send(&fake.hypr(), &w, 1);
        let sent = fake.wait_for(|c| c.contains("name:gaming")).expect("a command");
        assert!(!sent.contains("float"), "{sent}");
    }

    #[test]
    fn the_active_window_and_its_monitor_s_free_area() {
        let tiled = fake(r#"{"address": "0xabc", "class": "kitty", "floating": false, "monitor": 1}"#);
        let found = hyprland::active(&tiled.hypr());
        let want = Window {
            id: "0xabc".into(),
            floating: false,
            fullscreen: false,
            rect: None,
            area: (1920, 40, 2560, 1400),
            scale: 1.5,
            screens: screens(),
            on: 1,
        };
        assert_eq!(found, Found::Window(want));
        let game = fake(
            r#"{"address": "0xabc", "class": "g", "floating": true, "monitor": 1, "fullscreen": 2,
                "at": [1930, 50], "size": [800, 600]}"#,
        );
        let Found::Window(w) = hyprland::active(&game.hypr()) else { panic!("a window") };
        assert!(w.fullscreen);
        assert_eq!(w.rect, Some((1930, 50, 800, 600)));
        hyprland::place(&game.hypr(), &w, (8, 38, 948, 1034));
        let sent = game.wait_for(|c| c.contains("resize")).expect("a command");
        assert!(sent.find("fullscreen_state") < sent.find("window.resize"), "{sent}");
    }

    #[test]
    fn our_own_windows_and_nothing_focused_are_left_alone() {
        let ours = fake(r#"{"address": "0x1", "class": "luminescent", "monitor": 0}"#);
        assert_eq!(hyprland::active(&ours.hypr()), Found::Nothing);
        let none = fake(r#"{}"#);
        assert_eq!(hyprland::active(&none.hypr()), Found::Nothing);
    }

    #[test]
    fn a_tiled_window_is_floated_sized_and_moved_in_one_go() {
        let fake = fake("{}");
        let w = Window {
            id: "0xabc".into(),
            floating: false,
            fullscreen: false,
            rect: None,
            area: (0, 30, 1920, 1050),
            scale: 1.0,
            screens: screens(),
            on: 0,
        };
        hyprland::place(&fake.hypr(), &w, (8, 38, 948, 1034));
        let sent = fake.wait_for(|c| c.contains("resize")).expect("a command");
        let float = sent.find("window.float").expect("floated first");
        let resize = sent.find("window.resize").expect("then sized");
        let moved = sent.find("window.move").expect("then moved");
        assert!(float < resize && resize < moved, "{sent}");
        assert!(sent.contains("x = 948, y = 1034") && sent.contains("x = 8, y = 38"), "{sent}");
        fake.clear();
        let snapped = Window { floating: true, ..w };
        hyprland::put_back(&fake.hypr(), &snapped, Before { floating: false, rect: None });
        let back = fake.wait_for(|c| c.contains("window.float")).expect("unfloated");
        assert!(back.contains("disable"), "{back}");
        fake.clear();
        // one that floated before goes back to its place, and stays floating
        hyprland::put_back(&fake.hypr(), &snapped, Before { floating: true, rect: Some((5, 6, 70, 80)) });
        let back = fake.wait_for(|c| c.contains("window.move")).expect("moved");
        assert!(back.contains("x = 5, y = 6") && back.contains("x = 70, y = 80"), "{back}");
        assert!(!back.contains("window.float"), "{back}");
    }
}
