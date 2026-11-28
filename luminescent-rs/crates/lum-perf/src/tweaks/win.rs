//! Windows' speed settings: the processor's top and bottom speed of the current power plan (powercfg) and a
//! few switches in the registry and `SystemParametersInfo`. None of them need administrator rights.

use super::{Kind, Tweak, Val};
use crate::winset::{
    broadcast, powercfg_err, powercfg_put, powercfg_query, reg_read, reg_write, spi_get, spi_set,
};

const PROC: &str = "54533251-82be-4824-96c1-47b60b740d00";
const PROC_MAX: &str = "bc5038f7-23e0-4960-96da-33abaf5935ec";
const PROC_MIN: &str = "893dee8e-2bef-41e0-89c6-b55d0929964c";
const ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// SPI_GETCLIENTAREAANIMATION and SPI_SETCLIENTAREAANIMATION.
const SPI_GET_ANIMATION: u32 = 0x1042;
const SPI_SET_ANIMATION: u32 = 0x1043;

/// A registry switch: key, label, path, value name, the values for on and off, what it is when missing, help.
struct RegSwitch {
    key: &'static str,
    label: &'static str,
    path: &'static str,
    name: &'static str,
    on: u32,
    off: u32,
    default: u32,
    help: &'static str,
}

const SWITCHES: &[RegSwitch] = &[
    RegSwitch {
        key: "win:game_mode",
        label: "Game Mode",
        path: r"Software\Microsoft\GameBar",
        name: "AutoGameModeEnabled",
        on: 1,
        off: 0,
        default: 1,
        help: "Windows gives the game you're playing more of the processor.",
    },
    RegSwitch {
        key: "win:transparency",
        label: "Transparency effects",
        path: PERSONALIZE,
        name: "EnableTransparency",
        on: 1,
        off: 0,
        default: 1,
        help: "",
    },
    RegSwitch {
        key: "win:background_apps",
        label: "Let apps run in the background",
        path: r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
        name: "GlobalUserDisabled",
        on: 0,
        off: 1,
        default: 0,
        help: "Store apps stay closed when you're not using them.",
    },
    RegSwitch {
        key: "win:game_dvr",
        label: "Game Bar background recording",
        path: r"System\GameConfigStore",
        name: "GameDVR_Enabled",
        on: 1,
        off: 0,
        default: 1,
        help: "Recording the last minutes of a game in the background costs frames.",
    },
];

fn proc_value(setting: &str) -> Option<Val> {
    powercfg_query(PROC, setting).map(Val::Int)
}

fn proc_put(setting: &str, value: i64) -> Result<(), String> {
    powercfg_put(PROC, setting, value.clamp(0, 100))
}

fn animations() -> Option<bool> {
    spi_get(SPI_GET_ANIMATION).map(|v| v != 0)
}

fn set_animations(on: bool) -> Result<(), String> {
    // this setting takes its value in the pointer itself
    spi_set(SPI_SET_ANIMATION, u32::from(on), true)
}

fn switch(s: &RegSwitch) -> Tweak {
    let now = reg_read(s.path, s.name).unwrap_or(s.default);
    Tweak::new("effects", s.key, s.label, Kind::Bool).help(s.help).value(Some(Val::Bool(now == s.on)))
}

pub fn options() -> Vec<Tweak> {
    let mut out = vec![
        Tweak::new(
            "cpu",
            "win:proc_max",
            "Top processor speed",
            Kind::Int { min: 5, max: 100, step: 5, suffix: " %" },
        )
        .help("Of the current power plan. Below 100 % also switches boost off: cooler and quieter.")
        .value(proc_value(PROC_MAX)),
        Tweak::new(
            "cpu",
            "win:proc_min",
            "Lowest processor speed",
            Kind::Int { min: 0, max: 100, step: 5, suffix: " %" },
        )
        .help("Higher keeps the processor ready (less stutter) at the cost of heat and power.")
        .value(proc_value(PROC_MIN)),
    ];
    out.extend(SWITCHES.iter().take(2).map(switch));
    out.push(
        Tweak::new("effects", "win:animations", "Animations in Windows", Kind::Bool)
            .value(animations().map(Val::Bool)),
    );
    out.extend(SWITCHES.iter().skip(2).map(switch));
    out
}

pub fn read(key: &str) -> Option<Val> {
    match key {
        "win:proc_max" => proc_value(PROC_MAX),
        "win:proc_min" => proc_value(PROC_MIN),
        "win:animations" => animations().map(Val::Bool),
        _ => SWITCHES.iter().find(|s| s.key == key).and_then(|s| switch(s).value),
    }
}

pub fn set(key: &str, value: &Val) -> Result<(), String> {
    match key {
        "win:proc_max" => proc_put(PROC_MAX, value.as_int()),
        "win:proc_min" => proc_put(PROC_MIN, value.as_int()),
        "win:animations" => set_animations(value.as_bool()),
        _ => {
            let s = SWITCHES
                .iter()
                .find(|s| s.key == key)
                .ok_or_else(|| format!("{key} is not a setting here"))?;
            reg_write(s.path, s.name, if value.as_bool() { s.on } else { s.off })?;
            if s.key == "win:transparency" {
                broadcast("ImmersiveColorSet");
            }
            Ok(())
        }
    }
}

pub fn add_ultimate_plan() -> Result<(), String> {
    powercfg_err(&["-duplicatescheme", ULTIMATE])
}
