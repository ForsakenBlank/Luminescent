//! System Settings on Windows: `SystemParametersInfo`, the user's registry, powercfg, tzutil and the
//! monitors through `ChangeDisplaySettingsEx`. Nothing here needs administrator rights.

use std::time::Duration;

use super::displays::Monitor;
use crate::tweaks::{Kind, Tweak, Val};
use crate::winset::{
    broadcast, mouse_precision, powercfg_put, powercfg_query, reg_read, reg_read_text, reg_write,
    reg_write_text, set_mouse_precision, spi_get, spi_set,
};

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const DESKTOP: &str = r"Control Panel\Desktop";
const INTL: &str = r"Control Panel\International";
const STICKY: &str = r"Control Panel\Accessibility\StickyKeys";

/// What to tell Windows after a registry switch changed.
#[derive(Clone, Copy)]
enum After {
    Nothing,
    Colours,
    Explorer,
}

fn after(a: After) {
    match a {
        After::Nothing => {}
        After::Colours => broadcast("ImmersiveColorSet"),
        After::Explorer => {
            use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
            // SAFETY: no item pointers are passed with this notification.
            unsafe {
                SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null())
            };
            broadcast("TraySettings");
            broadcast("ShellState");
        }
    }
}

/// A registry switch: group, key, label, path, value name, on, off, what it is when missing, then, help.
struct RegSwitch(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    u32,
    u32,
    u32,
    After,
    &'static str,
);

const SWITCHES: &[RegSwitch] = &[
    RegSwitch(
        "appearance",
        "win:apps_light",
        "Apps: dark mode",
        PERSONALIZE,
        "AppsUseLightTheme",
        0,
        1,
        1,
        After::Colours,
        "",
    ),
    RegSwitch(
        "appearance",
        "win:system_light",
        "Windows: dark mode (taskbar, Start)",
        PERSONALIZE,
        "SystemUsesLightTheme",
        0,
        1,
        1,
        After::Colours,
        "",
    ),
    RegSwitch(
        "appearance",
        "win:transparency",
        "Transparency effects",
        PERSONALIZE,
        "EnableTransparency",
        1,
        0,
        1,
        After::Colours,
        "",
    ),
    RegSwitch(
        "appearance",
        "win:accent_bars",
        "Accent colour on the taskbar and Start",
        PERSONALIZE,
        "ColorPrevalence",
        1,
        0,
        0,
        After::Colours,
        "",
    ),
    RegSwitch(
        "explorer",
        "win:extensions",
        "Show file extensions (.txt, .exe)",
        ADVANCED,
        "HideFileExt",
        0,
        1,
        1,
        After::Explorer,
        "",
    ),
    RegSwitch(
        "explorer",
        "win:hidden",
        "Show hidden files",
        ADVANCED,
        "Hidden",
        1,
        2,
        2,
        After::Explorer,
        "",
    ),
    RegSwitch(
        "explorer",
        "win:super_hidden",
        "Show protected system files",
        ADVANCED,
        "ShowSuperHidden",
        1,
        0,
        0,
        After::Explorer,
        "",
    ),
    RegSwitch(
        "explorer",
        "win:taskview",
        "Task view button",
        ADVANCED,
        "ShowTaskViewButton",
        1,
        0,
        1,
        After::Explorer,
        "",
    ),
    RegSwitch(
        "explorer",
        "win:seconds",
        "Seconds on the taskbar clock",
        ADVANCED,
        "ShowSecondsInSystemClock",
        1,
        0,
        0,
        After::Explorer,
        "",
    ),
    RegSwitch(
        "explorer",
        "win:end_task",
        "End task in the taskbar's right-click menu",
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings",
        "TaskbarEndTask",
        1,
        0,
        0,
        After::Explorer,
        "",
    ),
    RegSwitch(
        "explorer",
        "win:compact",
        "Compact view in File Explorer",
        ADVANCED,
        "UseCompactMode",
        1,
        0,
        0,
        After::Explorer,
        "",
    ),
    RegSwitch(
        "system",
        "win:notifications",
        "Notification banners",
        r"Software\Microsoft\Windows\CurrentVersion\PushNotifications",
        "ToastEnabled",
        1,
        0,
        1,
        After::Nothing,
        "",
    ),
    RegSwitch(
        "system",
        "win:clip_history",
        "Clipboard history (Win+V)",
        r"Software\Microsoft\Clipboard",
        "EnableClipboardHistory",
        1,
        0,
        0,
        After::Nothing,
        "",
    ),
    RegSwitch(
        "system",
        "win:game_mode",
        "Game Mode",
        r"Software\Microsoft\GameBar",
        "AutoGameModeEnabled",
        1,
        0,
        1,
        After::Nothing,
        "Windows puts the game you're playing first.",
    ),
    RegSwitch(
        "system",
        "win:game_capture",
        "Game Bar recording in the background",
        r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
        "AppCaptureEnabled",
        1,
        0,
        1,
        After::Nothing,
        "",
    ),
    RegSwitch(
        "system",
        "win:recent",
        "Recent files in File Explorer",
        r"Software\Microsoft\Windows\CurrentVersion\Explorer",
        "ShowRecent",
        1,
        0,
        1,
        After::Explorer,
        "",
    ),
];

/// A registry list: group, key, label, path, value name, choices, default, then.
struct RegChoice(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [(u32, &'static str)],
    u32,
    After,
);

const CHOICES: &[RegChoice] = &[
    RegChoice(
        "explorer",
        "win:launch_to",
        "File Explorer opens on",
        ADVANCED,
        "LaunchTo",
        &[(1, "This PC"), (2, "Home / Quick access"), (3, "Downloads")],
        2,
        After::Nothing,
    ),
    RegChoice(
        "explorer",
        "win:taskbar_align",
        "Taskbar icons",
        ADVANCED,
        "TaskbarAl",
        &[(0, "On the left"), (1, "In the centre")],
        1,
        After::Explorer,
    ),
    RegChoice(
        "explorer",
        "win:search",
        "Search on the taskbar",
        r"Software\Microsoft\Windows\CurrentVersion\Search",
        "SearchboxTaskbarMode",
        &[(0, "Hidden"), (1, "Icon only"), (2, "Search box"), (3, "Icon and label")],
        2,
        After::Explorer,
    ),
];

/// SystemParametersInfo numbers: key, get, set, and whether the value goes in the pointer.
const SPI: &[(&str, u32, u32, bool)] = &[
    ("win:mouse_speed", 0x70, 0x71, true),
    ("win:wheel", 0x68, 0x69, false),
    ("win:trails", 0x5E, 0x5D, false),
    ("win:sonar", 0x101C, 0x101D, true),
    ("win:snap", 0x5F, 0x60, false),
    ("win:repeat", 0x0A, 0x0B, false),
    ("win:delay", 0x16, 0x17, false),
    ("win:animations", 0x1042, 0x1043, true),
    ("win:smoothing", 0x4A, 0x4B, false),
    ("win:shadow", 0x1024, 0x1025, true),
];

fn spi(key: &str) -> Option<(u32, u32, bool)> {
    SPI.iter().find(|s| s.0 == key).map(|s| (s.1, s.2, s.3))
}

fn spi_val(key: &str, as_bool: bool) -> Option<Val> {
    let (get, _, _) = spi(key)?;
    spi_get(get).map(|v| if as_bool { Val::Bool(v != 0) } else { Val::Int(i64::from(v)) })
}

fn int(min: i64, max: i64, step: i64, suffix: &'static str) -> Kind {
    Kind::Int { min, max, step, suffix }
}

fn numbers(list: &[(i64, &str)]) -> Kind {
    Kind::Choice(list.iter().map(|(v, t)| (Val::Int(*v), (*t).to_owned())).collect())
}

fn texts(list: &[(&str, &str)]) -> Kind {
    Kind::Choice(list.iter().map(|(v, t)| (Val::Text((*v).to_owned()), (*t).to_owned())).collect())
}

fn metric(index: i32) -> i32 {
    // SAFETY: GetSystemMetrics takes a number and returns one.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(index) }
}

fn switch(s: &RegSwitch) -> Tweak {
    let now = reg_read(s.3, s.4).unwrap_or(s.7);
    Tweak::new(s.0, s.1, s.2, Kind::Bool).help(s.9).value(Some(Val::Bool(now == s.5)))
}

fn choice(c: &RegChoice) -> Tweak {
    let list = c.5.iter().map(|(v, t)| (Val::Int(i64::from(*v)), (*t).to_owned())).collect();
    Tweak::new(c.0, c.1, c.2, Kind::Choice(list))
        .value(Some(Val::Int(i64::from(reg_read(c.3, c.4).unwrap_or(c.6)))))
}

pub fn options() -> Vec<Tweak> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime;
    // SAFETY: both take nothing and return a number.
    let (dblclick, caret) = unsafe { (GetDoubleClickTime(), GetCaretBlinkTime()) };
    let mut out = vec![
        Tweak::new("mouse", "win:mouse_speed", "Pointer speed", int(1, 20, 1, ""))
            .help("10 is Windows' default.")
            .value(spi_val("win:mouse_speed", false)),
        Tweak::new("mouse", "win:precision", "Enhance pointer precision (acceleration)", Kind::Bool)
            .help("Gamers usually want it off.")
            .value(mouse_precision().map(Val::Bool)),
        // SM_SWAPBUTTON
        Tweak::new("mouse", "win:swap", "Left-handed (swap the buttons)", Kind::Bool)
            .value(Some(Val::Bool(metric(23) != 0))),
        Tweak::new("mouse", "win:wheel", "Lines to scroll per wheel notch", int(1, 30, 1, ""))
            .value(spi_val("win:wheel", false)),
        Tweak::new("mouse", "win:dblclick", "Double-click speed", int(200, 900, 10, " ms"))
            .help("How quickly the two clicks have to come. Lower is faster.")
            .value(Some(Val::Int(i64::from(dblclick)))),
        Tweak::new("mouse", "win:trails", "Pointer trails (0 off)", int(0, 7, 1, ""))
            .value(spi_val("win:trails", false)),
        Tweak::new("mouse", "win:sonar", "Show where the pointer is when you press Ctrl", Kind::Bool)
            .value(spi_val("win:sonar", true)),
        Tweak::new("mouse", "win:snap", "Jump to the default button in dialogs", Kind::Bool)
            .value(spi_val("win:snap", true)),
        Tweak::new("keyboard", "win:repeat", "Key repeat speed", int(0, 31, 1, ""))
            .help("0 slowest (about 2.5 a second), 31 fastest (about 30).")
            .value(spi_val("win:repeat", false)),
        Tweak::new(
            "keyboard",
            "win:delay",
            "Delay before a key repeats",
            numbers(&[
                (0, "Short (250 ms)"),
                (1, "Medium (500 ms)"),
                (2, "Long (750 ms)"),
                (3, "Longest (1 s)"),
            ]),
        )
        .value(spi_val("win:delay", false)),
        Tweak::new("keyboard", "win:caret", "Text cursor blink time", int(100, 1200, 50, " ms"))
            .value(Some(Val::Int(i64::from(caret)))),
    ];
    out.extend(SWITCHES.iter().filter(|s| s.0 == "appearance").map(switch));
    out.push(
        Tweak::new("appearance", "win:animations", "Animations", Kind::Bool)
            .value(spi_val("win:animations", true)),
    );
    out.push(
        Tweak::new("appearance", "win:smoothing", "Smooth the edges of fonts", Kind::Bool)
            .value(spi_val("win:smoothing", true)),
    );
    out.push(
        Tweak::new("appearance", "win:shadow", "Shadow under the pointer", Kind::Bool)
            .value(spi_val("win:shadow", true)),
    );
    // Explorer's switches and lists, in Python's order
    for key in [
        "win:extensions",
        "win:hidden",
        "win:super_hidden",
        "win:launch_to",
        "win:taskbar_align",
        "win:search",
        "win:taskview",
        "win:seconds",
        "win:end_task",
        "win:compact",
    ] {
        if let Some(s) = SWITCHES.iter().find(|s| s.1 == key) {
            out.push(switch(s));
        } else if let Some(c) = CHOICES.iter().find(|c| c.1 == key) {
            out.push(choice(c));
        }
    }
    out
}

pub fn system_options() -> Vec<Tweak> {
    let mut out: Vec<Tweak> = SWITCHES.iter().filter(|s| s.0 == "system").map(switch).collect();
    let sticky = reg_read_text(STICKY, "Flags").unwrap_or_else(|| "510".into());
    out.push(
        Tweak::new(
            "system",
            "win:sticky",
            "Ask about Sticky Keys when Shift is pressed five times",
            Kind::Bool,
        )
        .value(Some(Val::Bool(sticky != "506"))),
    );
    let snap = reg_read_text(DESKTOP, "WindowArrangementActive").unwrap_or_else(|| "1".into());
    out.push(
        Tweak::new("system", "win:snap_windows", "Snap windows to the edges of the screen", Kind::Bool)
            .value(Some(Val::Bool(snap == "1"))),
    );
    out
}

pub fn set(key: &str, value: &Val) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCaretBlinkTime;
    match key {
        "win:precision" => return set_mouse_precision(value.as_bool()),
        // SPI_SETMOUSEBUTTONSWAP
        "win:swap" => return spi_set(0x21, u32::from(value.as_bool()), false),
        // SPI_SETDOUBLECLICKTIME
        "win:dblclick" => return spi_set(0x20, value.as_int().clamp(1, 5000) as u32, false),
        "win:trails" => {
            // 1 means "off" to Windows too, so it is 0 or 2 and up
            let n = value.as_int();
            return spi_set(0x5D, if n < 2 { 0 } else { n as u32 }, false);
        }
        "win:caret" => {
            let ms = value.as_int().clamp(100, 1200) as u32;
            // SAFETY: takes a number of milliseconds.
            if unsafe { SetCaretBlinkTime(ms) } == 0 {
                return Err("Windows refused it".into());
            }
            return reg_write_text(DESKTOP, "CursorBlinkRate", &ms.to_string());
        }
        "win:sticky" => return reg_write_text(STICKY, "Flags", if value.as_bool() { "510" } else { "506" }),
        "win:snap_windows" => {
            return reg_write_text(
                DESKTOP,
                "WindowArrangementActive",
                if value.as_bool() { "1" } else { "0" },
            );
        }
        _ => {}
    }
    if let Some((_, set, via_pointer)) = spi(key) {
        let v = match value {
            Val::Bool(b) => u32::from(*b),
            other => other.as_int().max(0) as u32,
        };
        return spi_set(set, v, via_pointer);
    }
    if let Some(s) = SWITCHES.iter().find(|s| s.1 == key) {
        reg_write(s.3, s.4, if value.as_bool() { s.5 } else { s.6 })?;
        after(s.8);
        return Ok(());
    }
    if let Some(c) = CHOICES.iter().find(|c| c.1 == key) {
        reg_write(c.3, c.4, value.as_int().max(0) as u32)?;
        after(c.7);
        return Ok(());
    }
    Err(format!("{key} is not a setting here"))
}

// ── power ────────────────────────────────────────────────────────────────────

const BUTTONS: &[(i64, &str)] = &[(0, "Do nothing"), (1, "Sleep"), (2, "Hibernate"), (3, "Shut down")];

fn timeouts() -> Kind {
    numbers(super::idle::TIMEOUTS)
}

fn minutes(sub: &str, setting: &str) -> Option<Val> {
    powercfg_query(sub, setting).map(|s| Val::Int(s / 60))
}

/// The login screen after being idle is a screen saver with "on resume, display logon screen".
fn login_minutes() -> i64 {
    let text = |k: &str, d: &str| reg_read_text(DESKTOP, k).unwrap_or_else(|| d.into());
    if text("ScreenSaveActive", "0") != "1" || text("ScreenSaverIsSecure", "0") != "1" {
        return 0;
    }
    text("ScreenSaveTimeOut", "0").parse::<f64>().map_or(0, |s| (s / 60.0).round() as i64)
}

fn set_login_minutes(minutes: i64) -> Result<(), String> {
    let on = if minutes > 0 { "1" } else { "0" };
    reg_write_text(DESKTOP, "ScreenSaveActive", on)?;
    reg_write_text(DESKTOP, "ScreenSaverIsSecure", on)?;
    if minutes > 0 {
        reg_write_text(DESKTOP, "ScreenSaveTimeOut", &(minutes * 60).to_string())?;
        if reg_read_text(DESKTOP, "SCRNSAVE.EXE").unwrap_or_default().is_empty() {
            reg_write_text(DESKTOP, "SCRNSAVE.EXE", r"C:\Windows\System32\scrnsave.scr")?;
        }
    }
    Ok(())
}

const BUTTON_SETTINGS: [(&str, &str, &str); 3] = [
    ("lid", "LIDACTION", "When the lid closes"),
    ("button", "PBUTTONACTION", "When the power button is pressed"),
    ("sleep_button", "SBUTTONACTION", "When the sleep button is pressed"),
];

pub fn power_options() -> Vec<Tweak> {
    let mut out = vec![
        Tweak::new("power", "power:login", "Show the login screen after", timeouts())
            .help("Takes effect the next time you sign in. If you have no screen saver, a blank one is used.")
            .value(Some(Val::Int(login_minutes()))),
        Tweak::new("power", "power:screen", "Turn the screen off after", timeouts())
            .value(minutes("SUB_VIDEO", "VIDEOIDLE")),
        Tweak::new("power", "power:sleep", "Go to sleep after", timeouts())
            .value(minutes("SUB_SLEEP", "STANDBYIDLE")),
        Tweak::new("power", "power:hibernate", "Hibernate after", timeouts())
            .value(minutes("SUB_SLEEP", "HIBERNATEIDLE")),
        Tweak::new("power", "power:wake_login", "Ask for the password after sleep", Kind::Bool)
            .value(powercfg_query("SUB_NONE", "CONSOLELOCK").map(|v| Val::Bool(v != 0))),
    ];
    for (key, setting, label) in BUTTON_SETTINGS {
        // a desktop has no lid
        if let Some(v) = powercfg_query("SUB_BUTTONS", setting) {
            out.push(
                Tweak::new("power", format!("power:{key}"), label, numbers(BUTTONS)).value(Some(Val::Int(v))),
            );
        }
    }
    out
}

fn powercfg_change(name: &str, minutes: i64) -> Result<(), String> {
    let m = minutes.to_string();
    let r = crate::winset::powercfg_err(&["/change", &format!("{name}-ac"), &m]);
    // no battery: harmless error
    let _ = crate::winset::powercfg_err(&["/change", &format!("{name}-dc"), &m]);
    r
}

pub fn set_power(key: &str, value: &Val) -> Result<(), String> {
    match key {
        "power:login" => set_login_minutes(value.as_int()),
        "power:screen" => powercfg_change("monitor-timeout", value.as_int()),
        "power:sleep" => powercfg_change("standby-timeout", value.as_int()),
        "power:hibernate" => powercfg_change("hibernate-timeout", value.as_int()),
        "power:wake_login" => powercfg_put("SUB_NONE", "CONSOLELOCK", i64::from(value.as_bool())),
        _ => match BUTTON_SETTINGS.iter().find(|b| key == format!("power:{}", b.0)) {
            Some((_, setting, _)) => powercfg_put("SUB_BUTTONS", setting, value.as_int()),
            None => Err(format!("{key} is not a setting here")),
        },
    }
}

// ── date & time ──────────────────────────────────────────────────────────────

/// The zone ids in `tzutil /l`: each "(UTC…) name" line is followed by the id.
pub fn tzutil_zones(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    lines
        .windows(2)
        .filter(|w| w[0].starts_with("(UTC"))
        .map(|w| w[1].trim().to_owned())
        .filter(|z| !z.is_empty())
        .collect()
}

pub fn time_options() -> Vec<Tweak> {
    let short = reg_read_text(INTL, "sShortTime").unwrap_or_else(|| "HH:mm".into());
    let first = reg_read_text(INTL, "iFirstDayOfWeek").unwrap_or_else(|| "0".into());
    let days = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let day_list: Vec<(String, &str)> = days.iter().enumerate().map(|(i, d)| (i.to_string(), *d)).collect();
    let day_list: Vec<(&str, &str)> = day_list.iter().map(|(i, d)| (i.as_str(), *d)).collect();
    let mut out = vec![
        Tweak::new(
            "time",
            "time:24h",
            "Clock",
            texts(&[("24", "24 hour (17:30)"), ("12", "12 hour (5:30 PM)")]),
        )
        .value(Some(Val::Text(if short.contains('H') { "24" } else { "12" }.into()))),
        Tweak::new("time", "time:first_day", "First day of the week", texts(&day_list))
            .value(Some(Val::Text(first))),
    ];
    let zones = super::output("tzutil", &["/l"], Duration::from_secs(5))
        .map(|t| tzutil_zones(&t))
        .unwrap_or_default();
    if !zones.is_empty() {
        let now = super::output("tzutil", &["/g"], Duration::from_secs(5))
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty());
        let list = zones.into_iter().map(|z| (Val::Text(z.clone()), z)).collect();
        out.insert(
            0,
            Tweak::new("time", "time:zone", "Time zone", Kind::Choice(list)).value(now.map(Val::Text)),
        );
    }
    out
}

fn intl(name: &str, value: &str) -> Result<(), String> {
    reg_write_text(INTL, name, value)?;
    broadcast("intl");
    Ok(())
}

pub fn set_time(key: &str, value: &Val) -> Result<(), String> {
    match key {
        "time:zone" => super::run_err("tzutil", &["/s", &value.text()], Duration::from_secs(10)),
        "time:24h" => {
            let h24 = value.text() == "24";
            intl("sShortTime", if h24 { "HH:mm" } else { "h:mm tt" })?;
            intl("sTimeFormat", if h24 { "HH:mm:ss" } else { "h:mm:ss tt" })
        }
        "time:first_day" => intl("iFirstDayOfWeek", &value.text()),
        _ => Err(format!("{key} is not a setting here")),
    }
}

// ── monitors ─────────────────────────────────────────────────────────────────

use windows_sys::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, DEVMODEW, DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplaySettingsExW,
};

const ENUM_CURRENT_SETTINGS: u32 = 0xFFFF_FFFF;
const ENUM_REGISTRY_SETTINGS: u32 = 0xFFFF_FFFE;
const DM_POSITION: u32 = 0x20;
const DM_DISPLAYORIENTATION: u32 = 0x80;
const DM_PELSWIDTH: u32 = 0x8_0000;
const DM_PELSHEIGHT: u32 = 0x10_0000;
const DM_DISPLAYFREQUENCY: u32 = 0x40_0000;
const CDS_UPDATEREGISTRY: u32 = 0x1;
const CDS_SET_PRIMARY: u32 = 0x10;
const CDS_NORESET: u32 = 0x1000_0000;

fn disp_error(code: i32) -> String {
    match code {
        1 => "Windows needs a restart for this".into(),
        -1 => "the display driver refused it".into(),
        -2 => "that mode is not supported".into(),
        -3 => "it could not be saved".into(),
        -4 => "bad flags".into(),
        -5 => "bad settings".into(),
        -6 => "this computer can not show two desktops at once".into(),
        other => format!("error {other}"),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn text(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

fn device() -> DISPLAY_DEVICEW {
    // SAFETY: a plain struct; all zeroes is a valid empty one.
    let mut d: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
    d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
    d
}

fn devmode() -> DEVMODEW {
    DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() }
}

/// (device name, adapter, monitor, state flags) for every output with a screen on it.
fn devices() -> Vec<(String, String, String, u32)> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut dd = device();
        // SAFETY: `dd` is sized as the call wants and lives across it.
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) } == 0 {
            break;
        }
        // a mirroring driver, not a screen
        if dd.StateFlags & 0x8 != 0 {
            continue;
        }
        let mut mon = device();
        // SAFETY: as above; the device name is NUL-terminated by Windows.
        if unsafe { EnumDisplayDevicesW(dd.DeviceName.as_ptr(), 0, &mut mon, 0) } == 0 {
            continue;
        }
        out.push((text(&dd.DeviceName), text(&dd.DeviceString), text(&mon.DeviceString), dd.StateFlags));
    }
    out
}

/// The graphics cards, for This computer.
pub fn adapters() -> Vec<String> {
    let mut out: Vec<String> = devices().into_iter().map(|d| d.1).collect();
    out.sort();
    out.dedup();
    out
}

fn settings_of(name: &[u16], mode: u32) -> Option<DEVMODEW> {
    let mut dm = devmode();
    // SAFETY: `dm` has its size set; the name is NUL-terminated.
    (unsafe { EnumDisplaySettingsExW(name.as_ptr(), mode, &mut dm, 0) } != 0).then_some(dm)
}

pub fn monitors() -> Vec<Monitor> {
    let mut out = Vec::new();
    for (n, (name, adapter, monitor, flags)) in devices().into_iter().enumerate() {
        let wname = wide(&name);
        let current = if flags & 0x1 != 0 { settings_of(&wname, ENUM_CURRENT_SETTINGS) } else { None };
        let on = current.is_some();
        let dm = current.or_else(|| settings_of(&wname, ENUM_REGISTRY_SETTINGS)).unwrap_or_else(devmode);
        let mut modes: Vec<(i32, i32, f64)> = Vec::new();
        for i in 0.. {
            let Some(md) = settings_of(&wname, i) else { break };
            // SAFETY: display devices fill the display half of the union.
            let orientation = unsafe { md.Anonymous1.Anonymous2.dmDisplayOrientation };
            let key = (md.dmPelsWidth as i32, md.dmPelsHeight as i32, f64::from(md.dmDisplayFrequency));
            if md.dmBitsPerPel >= 24 && orientation == 0 && !modes.contains(&key) {
                modes.push(key);
            }
        }
        modes.sort_by(|a, b| {
            (i64::from(b.0) * i64::from(b.1))
                .cmp(&(i64::from(a.0) * i64::from(a.1)))
                .then(b.2.total_cmp(&a.2))
        });
        // SAFETY: as above.
        let (pos, rot) =
            unsafe { (dm.Anonymous1.Anonymous2.dmPosition, dm.Anonymous1.Anonymous2.dmDisplayOrientation) };
        let rot = (rot % 4) as u8;
        let (mut w, mut h) = (dm.dmPelsWidth as i32, dm.dmPelsHeight as i32);
        if rot % 2 == 1 {
            std::mem::swap(&mut w, &mut h);
        }
        if (w == 0 || h == 0)
            && let Some(first) = modes.first()
        {
            (w, h) = (first.0, first.1);
        }
        let label = if !monitor.is_empty() {
            format!("{monitor} ({adapter})")
        } else if !adapter.is_empty() {
            adapter
        } else {
            format!("Display {}", n + 1)
        };
        let refresh = if dm.dmDisplayFrequency > 0 {
            f64::from(dm.dmDisplayFrequency)
        } else {
            modes.first().map_or(60.0, |m| m.2)
        };
        out.push(Monitor {
            name,
            label,
            x: pos.x,
            y: pos.y,
            width: w,
            height: h,
            refresh,
            transform: rot,
            enabled: on,
            primary: flags & 0x4 != 0,
            modes,
            ..Monitor::default()
        });
    }
    out
}

pub fn apply_monitors(mons: &[Monitor]) -> Result<(), String> {
    let on: Vec<&Monitor> = mons.iter().filter(|m| m.enabled).collect();
    let Some(&main) = on.iter().find(|m| m.primary).or(on.first()) else {
        return Err("At least one monitor has to stay on.".into());
    };
    // Windows wants the main screen at 0, 0
    let (ox, oy) = (main.x, main.y);
    let mut order: Vec<&Monitor> = mons.iter().collect();
    order.sort_by_key(|m| m.name != main.name);
    for m in order {
        let name = wide(&m.name);
        let mut dm = settings_of(&name, ENUM_CURRENT_SETTINGS).unwrap_or_else(devmode);
        let mut flags = CDS_UPDATEREGISTRY | CDS_NORESET;
        if !m.enabled {
            dm.dmFields = DM_POSITION | DM_PELSWIDTH | DM_PELSHEIGHT;
            dm.dmPelsWidth = 0;
            dm.dmPelsHeight = 0;
            dm.Anonymous1.Anonymous2.dmPosition.x = 0;
            dm.Anonymous1.Anonymous2.dmPosition.y = 0;
        } else {
            let rot = u32::from(m.transform % 4);
            let (mut w, mut h) = (m.width, m.height);
            if rot % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            dm.dmFields =
                DM_POSITION | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY | DM_DISPLAYORIENTATION;
            dm.dmPelsWidth = w.max(0) as u32;
            dm.dmPelsHeight = h.max(0) as u32;
            dm.dmDisplayFrequency = m.refresh.round().max(0.0) as u32;
            dm.Anonymous1.Anonymous2.dmDisplayOrientation = rot;
            dm.Anonymous1.Anonymous2.dmPosition.x = m.x - ox;
            dm.Anonymous1.Anonymous2.dmPosition.y = m.y - oy;
            if m.name == main.name {
                flags |= CDS_SET_PRIMARY;
            }
        }
        // SAFETY: the name is NUL-terminated and `dm` is a whole DEVMODEW with its size set.
        let r = unsafe {
            ChangeDisplaySettingsExW(name.as_ptr(), &dm, std::ptr::null_mut(), flags, std::ptr::null())
        };
        if r != 0 {
            return Err(format!("{}: {}", m.label, disp_error(r)));
        }
    }
    // SAFETY: all nulls: "apply what was stored above".
    let r = unsafe {
        ChangeDisplaySettingsExW(
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            0,
            std::ptr::null(),
        )
    };
    if r == 0 { Ok(()) } else { Err(disp_error(r)) }
}
