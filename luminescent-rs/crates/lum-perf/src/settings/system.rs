//! Date & time and Network & system: timedatectl, nmcli, bluetoothctl and hostnamectl on Linux; tzutil and the
//! registry on Windows.

#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use super::{output, run_err};
#[cfg(unix)]
use crate::tweaks::{Kind, Tweak, Val};

#[cfg(unix)]
const QUICK: Duration = Duration::from_secs(5);
/// timedatectl and hostnamectl can ask for your password, so they get longer than a usual command.
#[cfg(unix)]
const PASSWORD: Duration = Duration::from_secs(60);

#[cfg(unix)]
fn timedate(prop: &str) -> String {
    output("timedatectl", &["show", "-p", prop, "--value"], QUICK).unwrap_or_default().trim().to_owned()
}

#[cfg(unix)]
pub fn time_options() -> Vec<Tweak> {
    if super::program("timedatectl").is_none() {
        return Vec::new();
    }
    let zone = timedate("Timezone");
    if zone.is_empty() {
        return Vec::new();
    }
    let zones: Vec<(Val, String)> = output("timedatectl", &["list-timezones"], QUICK)
        .unwrap_or_default()
        .split_whitespace()
        .map(|z| (Val::Text(z.to_owned()), z.replace('_', " ")))
        .collect();
    vec![
        Tweak::new("time", "time:zone", "Time zone", Kind::Choice(zones)).value(Some(Val::Text(zone))),
        Tweak::new("time", "time:ntp", "Set the time automatically", Kind::Bool)
            .value(Some(Val::Bool(timedate("NTP") == "yes"))),
    ]
}

#[cfg(unix)]
fn nmcli_radio() -> String {
    output("nmcli", &["-t", "-f", "WIFI-HW,WIFI", "radio"], QUICK).unwrap_or_default().trim().to_owned()
}

#[cfg(unix)]
fn bluetooth_powered() -> Option<bool> {
    let out = output("bluetoothctl", &["show"], Duration::from_secs(3))?;
    let line = out.lines().find_map(|l| l.trim().strip_prefix("Powered:"))?;
    match line.trim() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

#[cfg(unix)]
fn hostname() -> Option<String> {
    let name = output("hostnamectl", &["hostname"], QUICK)?.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

#[cfg(unix)]
pub fn system_options() -> Vec<Tweak> {
    let mut out = Vec::new();
    if super::program("nmcli").is_some() {
        let radio = nmcli_radio();
        if radio.split(':').next() == Some("enabled") {
            out.push(
                Tweak::new("system", "net:wifi", "Wi-Fi", Kind::Bool)
                    .value(Some(Val::Bool(radio.ends_with(":enabled")))),
            );
        }
    }
    // bluetoothctl waits forever with no adapter, so it is only asked when there is one
    let adapters = std::fs::read_dir("/sys/class/bluetooth").map(|d| d.count()).unwrap_or(0);
    if super::program("bluetoothctl").is_some()
        && adapters > 0
        && let Some(on) = bluetooth_powered()
    {
        out.push(Tweak::new("system", "net:bluetooth", "Bluetooth", Kind::Bool).value(Some(Val::Bool(on))));
    }
    if let Some(name) = hostname() {
        out.push(
            Tweak::new("system", "net:hostname", "Computer name", Kind::Text)
                .help("How this computer shows up on your network. Can ask for your password.")
                .value(Some(Val::Text(name))),
        );
    }
    out
}

#[cfg(unix)]
pub fn set(key: &str, value: &Val) -> Result<(), String> {
    let on_off = |v: &Val| if v.as_bool() { "on" } else { "off" };
    match key {
        "time:zone" => run_err("timedatectl", &["set-timezone", &value.text()], PASSWORD),
        "time:ntp" => {
            run_err("timedatectl", &["set-ntp", if value.as_bool() { "true" } else { "false" }], PASSWORD)
        }
        "net:wifi" => run_err("nmcli", &["radio", "wifi", on_off(value)], Duration::from_secs(10)),
        "net:bluetooth" => run_err("bluetoothctl", &["power", on_off(value)], Duration::from_secs(10)),
        "net:hostname" => {
            let name = value.text();
            let name = name.trim();
            if name.is_empty() {
                return Err("The name can't be empty.".into());
            }
            run_err("hostnamectl", &["set-hostname", name], PASSWORD)
        }
        _ => Err(format!("{key} is not a setting here")),
    }
}

#[cfg(windows)]
pub use super::win::{set_time as set, system_options, time_options};
