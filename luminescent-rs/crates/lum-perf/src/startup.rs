//! Startup apps: what starts by itself when you log in. Linux reads the autostart folders (the system's under
//! `$XDG_CONFIG_DIRS`, then yours, which win); switching one off writes `Hidden=` into your own copy. Windows
//! reads the Run keys and the Startup folder, and switches them on and off in `StartupApproved`, as Task
//! Manager does.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupApp {
    pub id: String,
    pub name: String,
    pub command: String,
    pub enabled: bool,
    /// "you", "the system" or "every user".
    pub place: String,
    pub icon: String,
    /// Where it is kept: the desktop file (Linux), or the hive, kind and value name (Windows).
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    /// `machine`: HKLM rather than HKCU; `kind`: `Run` or `StartupFolder`.
    Registry {
        machine: bool,
        kind: &'static str,
        value: String,
    },
}

pub fn list() -> Vec<StartupApp> {
    #[cfg(windows)]
    return win::list();
    #[cfg(not(windows))]
    {
        let dirs = std::env::var("XDG_CONFIG_DIRS").unwrap_or_default();
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        linux_list(&dirs, &own_dir(), &desktop)
    }
}

pub fn set(app: &StartupApp, on: bool) -> Result<(), String> {
    match &app.source {
        Source::File(path) => set_file(path, &own_dir(), on),
        #[cfg(windows)]
        Source::Registry { machine, kind, value } => win::set(*machine, kind, value, on),
        #[cfg(not(windows))]
        Source::Registry { .. } => Err("only on Windows".into()),
    }
}

/// `~/.config/autostart`.
pub fn own_dir() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    config.join("autostart")
}

/// The keys of the `[Desktop Entry]` group (the first of each wins, as Python's `setdefault`).
pub fn desktop_entry(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut in_main = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if in_main && let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            if !out.iter().any(|(have, _)| have == k) {
                out.push((k.to_owned(), v.trim().to_owned()));
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn get<'a>(entry: &'a [(String, String)], key: &str) -> Option<&'a str> {
    entry.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

#[cfg(not(windows))]
pub(crate) fn linux_list(config_dirs: &str, own: &Path, desktop: &str) -> Vec<StartupApp> {
    let mut bases: Vec<PathBuf> = config_dirs
        .split(':')
        .filter(|d| !d.is_empty())
        .map(|d| PathBuf::from(d).join("autostart"))
        .collect();
    if bases.is_empty() {
        bases.push(PathBuf::from("/etc/xdg/autostart"));
    }
    bases.reverse();
    bases.push(own.to_path_buf());
    let mut apps: Vec<StartupApp> = Vec::new();
    for base in &bases {
        let mut files: Vec<PathBuf> = std::fs::read_dir(base)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "desktop"))
            .collect();
        files.sort();
        for path in files {
            let entry = desktop_entry(&std::fs::read_to_string(&path).unwrap_or_default());
            let id = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let only = get(&entry, "OnlyShowIn").unwrap_or("");
            if !only.is_empty() {
                let shown: Vec<&str> = only.split(';').collect();
                if !desktop.split(':').any(|d| !d.is_empty() && shown.contains(&d)) {
                    continue;
                }
            }
            let enabled = !get(&entry, "Hidden").unwrap_or("false").eq_ignore_ascii_case("true")
                && !get(&entry, "X-GNOME-Autostart-enabled").unwrap_or("true").eq_ignore_ascii_case("false");
            let app = StartupApp {
                name: get(&entry, "Name")
                    .map_or_else(|| id.trim_end_matches(".desktop").to_owned(), str::to_owned),
                command: get(&entry, "Exec").unwrap_or("").to_owned(),
                enabled,
                place: if base == own { "you" } else { "the system" }.to_owned(),
                icon: get(&entry, "Icon").unwrap_or("").to_owned(),
                source: Source::File(path.clone()),
                id,
            };
            match apps.iter_mut().find(|a| a.id == app.id) {
                Some(old) => *old = app,
                None => apps.push(app),
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Switches a desktop file on or off. A system one gets a copy in your own folder, which overrides it.
pub(crate) fn set_file(path: &Path, own_dir: &Path, on: bool) -> Result<(), String> {
    let name = path.file_name().ok_or("not a desktop file")?;
    let own = own_dir.join(name);
    std::fs::create_dir_all(own_dir).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with("Hidden=") && !l.starts_with("X-GNOME-Autostart-enabled="))
        .collect();
    let at = lines.iter().position(|l| l.trim() == "[Desktop Entry]").map_or(lines.len(), |i| i + 1);
    let hidden = format!("Hidden={}", if on { "false" } else { "true" });
    lines.insert(at, &hidden);
    std::fs::write(&own, lines.join("\n") + "\n").map_err(|e| e.to_string())
}

#[cfg(windows)]
mod win {
    use winreg::RegKey;
    use winreg::RegValue;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_BINARY, RegType};

    use super::{Source, StartupApp};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

    fn hive(machine: bool) -> RegKey {
        RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
    }

    /// The first byte is odd (03, 01) for off and even (02, 06) for on; no entry means on.
    fn approved(machine: bool, kind: &str, name: &str) -> bool {
        let Ok(key) = hive(machine).open_subkey(format!("{APPROVED}\\{kind}")) else { return true };
        match key.get_raw_value(name) {
            Ok(v) => v.bytes.first().is_none_or(|b| b % 2 == 0),
            Err(_) => true,
        }
    }

    pub fn list() -> Vec<StartupApp> {
        let mut out = Vec::new();
        for (machine, place) in [(false, "you"), (true, "every user")] {
            let Ok(key) = hive(machine).open_subkey(RUN) else { continue };
            for (name, value) in key.enum_values().flatten() {
                let command = match value.vtype {
                    RegType::REG_SZ | RegType::REG_EXPAND_SZ => value.to_string(),
                    _ => continue,
                };
                out.push(StartupApp {
                    id: format!("run:{place}:{name}"),
                    enabled: approved(machine, "Run", &name),
                    place: place.to_owned(),
                    icon: String::new(),
                    source: Source::Registry { machine, kind: "Run", value: name.clone() },
                    name,
                    command,
                });
            }
        }
        let folder = std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
            .join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        let mut files: Vec<_> =
            std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        for path in files {
            let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if file.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(StartupApp {
                id: format!("folder:{file}"),
                name: stem,
                command: path.to_string_lossy().into_owned(),
                enabled: approved(false, "StartupFolder", &file),
                place: "you".into(),
                icon: String::new(),
                source: Source::Registry { machine: false, kind: "StartupFolder", value: file },
            });
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        out
    }

    pub fn set(machine: bool, kind: &str, value: &str, on: bool) -> Result<(), String> {
        let fail =
            |e: std::io::Error| format!("{e} (apps for every user need Luminescent to run as administrator)");
        let (key, _) = hive(machine)
            .create_subkey_with_flags(format!("{APPROVED}\\{kind}"), KEY_SET_VALUE)
            .map_err(fail)?;
        let mut bytes = vec![0u8; 12];
        bytes[0] = if on { 2 } else { 3 };
        key.set_raw_value(value, &RegValue { bytes: bytes.into(), vtype: REG_BINARY }).map_err(fail)
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn yours_override_the_systems_and_switch_off() {
        let dir = tempfile::tempdir().expect("temp dir");
        let system = dir.path().join("xdg");
        let own = dir.path().join("home/autostart");
        std::fs::create_dir_all(system.join("autostart")).expect("folders");
        std::fs::create_dir_all(&own).expect("folders");
        std::fs::write(
            system.join("autostart/nm-applet.desktop"),
            "[Desktop Entry]\nName=Network\nExec=nm-applet\nIcon=nm\n[Desktop Action x]\nName=Other\n",
        )
        .expect("writes");
        std::fs::write(
            system.join("autostart/kde-only.desktop"),
            "[Desktop Entry]\nName=K\nOnlyShowIn=KDE;\n",
        )
        .expect("writes");
        std::fs::write(own.join("app.desktop"), "[Desktop Entry]\nName=app\nExec=app\nHidden=true\n")
            .expect("writes");
        let apps = linux_list(&system.to_string_lossy(), &own, "Hyprland");
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["app", "Network"]);
        assert!(!apps[0].enabled);
        assert_eq!(apps[1].place, "the system");
        assert_eq!(apps[1].icon, "nm");
        assert_eq!(linux_list(&system.to_string_lossy(), &own, "KDE").len(), 3);

        let Source::File(path) = &apps[1].source else { panic!("a file") };
        set_file(path, &own, false).expect("switches it off");
        let apps = linux_list(&system.to_string_lossy(), &own, "Hyprland");
        let network = apps.iter().find(|a| a.id == "nm-applet.desktop").expect("still listed");
        assert!(!network.enabled);
        assert_eq!(network.place, "you", "your copy wins");
        let text = std::fs::read_to_string(own.join("nm-applet.desktop")).expect("copied");
        assert!(text.starts_with("[Desktop Entry]\nHidden=true\nName=Network"));

        let Source::File(path) = &network.source else { panic!("a file") };
        set_file(path, &own, true).expect("and on again");
        let text = std::fs::read_to_string(own.join("nm-applet.desktop")).expect("there");
        assert_eq!(text.matches("Hidden=").count(), 1);
        assert!(text.contains("Hidden=false"));
    }
}
