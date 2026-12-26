//! USB devices that are plugged in, and where the sound goes.

use std::collections::BTreeSet;
use std::path::Path;

/// Each device's name, a line break and its port, so two of the same are two.
pub fn usb() -> BTreeSet<String> {
    if cfg!(target_os = "linux") { usb_in(Path::new("/sys/bus/usb/devices")) } else { BTreeSet::new() }
}

fn usb_in(dir: &Path) -> BTreeSet<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return BTreeSet::new() };
    let mut out = BTreeSet::new();
    for entry in entries.flatten() {
        let port = entry.file_name().to_string_lossy().into_owned();
        // "usb1" is a controller of the computer and "1-2:1.0" a part of the device "1-2"
        if port.starts_with("usb") || port.contains(':') {
            continue;
        }
        let read = |name: &str| {
            std::fs::read_to_string(entry.path().join(name)).map(|t| t.trim().to_owned()).unwrap_or_default()
        };
        let (maker, product) = (read("manufacturer"), read("product"));
        let name = match (maker.is_empty(), product.is_empty()) {
            // many products say their maker already
            (false, false) if !product.starts_with(&maker) => format!("{maker} {product}"),
            (_, false) => product,
            (false, true) => maker,
            (true, true) => format!("USB {}:{}", read("idVendor"), read("idProduct")),
        };
        out.insert(format!("{name}\n{port}"));
    }
    out
}

/// A place the sound can go: the name pactl wants and the one people read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    id: String,
    pub name: String,
}

fn outputs(list: &str) -> Vec<Output> {
    let mut out = Vec::new();
    let mut id = None;
    for line in list.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("Name: ") {
            id = Some(name.to_owned());
        } else if let Some(name) = line.strip_prefix("Description: ")
            && let Some(id) = id.take()
        {
            out.push(Output { id, name: name.to_owned() });
        }
    }
    out
}

/// Which one is meant: the one whose name has `want` in it, or without that the one after the one in use.
fn choose<'a>(all: &'a [Output], now: &str, want: &str) -> Result<&'a Output, String> {
    let want = want.trim().to_lowercase();
    if want.is_empty() {
        let at = all.iter().position(|o| o.id == now).map_or(0, |i| (i + 1) % all.len().max(1));
        return all.get(at).ok_or_else(|| "there is no sound output".to_owned());
    }
    let fits = |o: &&Output| o.name.to_lowercase().contains(&want) || o.id.to_lowercase().contains(&want);
    all.iter().find(fits).ok_or_else(|| {
        let names: Vec<&str> = all.iter().map(|o| o.name.as_str()).collect();
        format!("no output is called {want}. There are: {}", names.join(", "))
    })
}

/// Sends the sound to the output whose name contains `want` (empty: the next one). Gives back its name.
pub fn switch_output(want: &str) -> Result<String, String> {
    let ask = |args: &[&str]| {
        let out = std::process::Command::new("pactl").args(args).env("LC_ALL", "C").output();
        let out =
            out.map_err(|_| "pactl is not installed (package libpulse or pulseaudio-utils)".to_owned())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let all = outputs(&ask(&["list", "sinks"])?);
    let now = ask(&["get-default-sink"])?;
    let to = choose(&all, now.trim(), want)?;
    ask(&["set-default-sink", &to.id])?;
    Ok(to.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    // the ports are folders with a colon in their names, which only Linux has
    #[cfg(unix)]
    #[test]
    fn devices_have_their_names_and_hubs_of_the_computer_are_left_out() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let device = |port: &str, files: &[(&str, &str)]| {
            let at = dir.path().join(port);
            std::fs::create_dir_all(&at).expect("made");
            for (name, text) in files {
                std::fs::write(at.join(name), format!("{text}\n")).expect("written");
            }
        };
        device("usb1", &[("product", "xHCI Host Controller")]);
        device("1-2", &[("manufacturer", "Yubico"), ("product", "YubiKey OTP")]);
        device("1-2:1.0", &[]);
        device("1-3", &[("manufacturer", "Kingston"), ("product", "Kingston DataTraveler")]);
        device("1-4", &[("idVendor", "046d"), ("idProduct", "c52b")]);
        let got: Vec<String> = usb_in(dir.path()).into_iter().collect();
        assert_eq!(got, ["Kingston DataTraveler\n1-3", "USB 046d:c52b\n1-4", "Yubico YubiKey OTP\n1-2"]);
    }

    #[test]
    fn an_output_is_found_by_its_name_or_is_the_next_one() {
        let list = "Sink #1\n\tName: alsa.hdmi\n\tDescription: HDA NVidia HDMI\n\tMute: no\nSink #2\n\tName: bluez.wh\n\tDescription: WH-1000XM4\n";
        let all = outputs(list);
        assert_eq!(all.len(), 2);
        let name = |now: &str, want: &str| choose(&all, now, want).map(|o| o.name.clone());
        assert_eq!(name("alsa.hdmi", "wh-1000").as_deref(), Ok("WH-1000XM4"));
        assert_eq!(name("bluez.wh", "").as_deref(), Ok("HDA NVidia HDMI"));
        assert!(name("bluez.wh", "usb").is_err_and(|e| e.contains("WH-1000XM4")));
        assert!(choose(&[], "", "").is_err());
    }
}
