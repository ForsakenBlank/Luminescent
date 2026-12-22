//! Power modes (power-profiles-daemon over D-Bus on Linux) and power plans (powercfg on Windows), for Boost,
//! Game mode and System Settings. Every call can take a moment: use them on a worker thread.

/// The modes or plans this computer has: (id, name).
pub fn profiles() -> Vec<(String, String)> {
    imp::profiles()
}

pub fn active() -> Option<String> {
    imp::active()
}

pub fn set_active(id: &str) -> Result<(), String> {
    imp::set_active(id)
}

/// The fastest mode or plan there is.
pub fn best() -> Option<String> {
    best_of(&profiles())
}

pub(crate) fn best_of(profiles: &[(String, String)]) -> Option<String> {
    for want in ["performance", "ultimate", "high"] {
        for (id, name) in profiles {
            if id.to_lowercase().contains(want) || name.to_lowercase().contains(want) {
                return Some(id.clone());
            }
        }
    }
    None
}

/// The plan names in `powercfg /list`, as (lower-case GUID, name).
pub fn parse_powercfg_list(text: &str) -> Vec<(String, String)> {
    text.lines().filter_map(parse_guid_line).collect()
}

fn parse_guid_line(line: &str) -> Option<(String, String)> {
    let (at, guid) = find_guid(line)?;
    let after = &line[at + 36..];
    let open = after.find('(')?;
    let close = after[open..].find(')')? + open;
    Some((guid, after[open + 1..close].to_owned()))
}

/// The first GUID (36 characters of hex digits and dashes) in a line, lower-cased.
pub fn first_guid(line: &str) -> Option<String> {
    find_guid(line).map(|(_, guid)| guid)
}

fn find_guid(line: &str) -> Option<(usize, String)> {
    (0..line.len().saturating_sub(35)).find_map(|i| {
        let part = line.get(i..i + 36)?;
        let ok = part
            .bytes()
            .enumerate()
            .all(|(j, b)| if [8, 13, 18, 23].contains(&j) { b == b'-' } else { b.is_ascii_hexdigit() });
        ok.then(|| (i, part.to_lowercase()))
    })
}

/// The plugged-in value of a power setting: `powercfg /query` prints the AC value, then the DC one, last.
pub fn powercfg_value(text: &str) -> Option<i64> {
    let vals: Vec<i64> = text
        .lines()
        .filter_map(|line| {
            let (_, hex) = line.trim_end().rsplit_once(": 0x")?;
            i64::from_str_radix(hex.trim(), 16).ok()
        })
        .collect();
    (vals.len() >= 2).then(|| vals[vals.len() - 2])
}

#[cfg(target_os = "linux")]
mod imp {
    use std::collections::HashMap;

    use zbus::zvariant::OwnedValue;

    /// Newer power-profiles-daemon (and tuned-ppd) answer on the UPower name, older ones on hadess's.
    const NAMES: [(&str, &str); 2] = [
        ("org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles"),
        ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
    ];

    fn on_bus<T>(f: impl AsyncFn(zbus::Proxy<'static>) -> zbus::Result<T>) -> Result<T, String> {
        let runtime =
            tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        runtime.block_on(async {
            let bus = zbus::Connection::system().await.map_err(|e| e.to_string())?;
            let mut last = "power-profiles-daemon is not running".to_owned();
            for (name, path) in NAMES {
                // one question, so nothing to keep: filling a cache logged a warning for each name nobody has
                let built = async {
                    zbus::proxy::Builder::<zbus::Proxy<'static>>::new(&bus)
                        .destination(name)?
                        .path(path)?
                        .interface(name)?
                        .cache_properties(zbus::proxy::CacheProperties::No)
                        .build()
                        .await
                };
                let proxy = match built.await {
                    Ok(p) => p,
                    Err(e) => {
                        last = e.to_string();
                        continue;
                    }
                };
                match f(proxy).await {
                    Ok(v) => return Ok(v),
                    Err(zbus::Error::MethodError(..) | zbus::Error::FDO(_)) => continue,
                    Err(e) => last = e.to_string(),
                }
            }
            Err(last)
        })
    }

    fn label(id: &str) -> String {
        match id {
            "performance" => "Performance".into(),
            "balanced" => "Balanced".into(),
            "power-saver" => "Power saver".into(),
            other => {
                let mut c = other.chars();
                c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
            }
        }
    }

    pub fn profiles() -> Vec<(String, String)> {
        let found = on_bus(async |proxy| {
            let list: Vec<HashMap<String, OwnedValue>> = proxy.get_property("Profiles").await?;
            Ok(list)
        });
        let Ok(list) = found else { return Vec::new() };
        list.iter()
            .filter_map(|p| String::try_from(p.get("Profile")?.try_clone().ok()?).ok())
            .map(|id| {
                let name = label(&id);
                (id, name)
            })
            .collect()
    }

    pub fn active() -> Option<String> {
        on_bus(async |proxy| proxy.get_property::<String>("ActiveProfile").await).ok()
    }

    pub fn set_active(id: &str) -> Result<(), String> {
        let id = id.to_owned();
        on_bus(async move |proxy| proxy.set_property("ActiveProfile", id.as_str()).await.map_err(Into::into))
    }
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;

    use crate::nvidia::{find_program, run};

    pub(crate) fn powercfg(args: &[&str]) -> Option<String> {
        run(&find_program("powercfg")?, args, Duration::from_secs(5))
    }

    pub fn profiles() -> Vec<(String, String)> {
        powercfg(&["/list"]).map(|t| super::parse_powercfg_list(&t)).unwrap_or_default()
    }

    pub fn active() -> Option<String> {
        super::first_guid(&powercfg(&["/getactivescheme"])?)
    }

    pub fn set_active(id: &str) -> Result<(), String> {
        powercfg(&["/setactive", id]).map(|_| ()).ok_or_else(|| "powercfg refused it".to_owned())
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod imp {
    pub fn profiles() -> Vec<(String, String)> {
        Vec::new()
    }

    pub fn active() -> Option<String> {
        None
    }

    pub fn set_active(_id: &str) -> Result<(), String> {
        Err("not available here".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_powercfg_list() {
        let text = "Existing Power Schemes (* Active)\n-----------------------------------\n\
            Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced) *\n\
            Power Scheme GUID: 8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C  (High performance)\n";
        let list = parse_powercfg_list(text);
        assert_eq!(
            list,
            vec![
                ("381b4222-f694-41f0-9685-ff5bb260df2e".to_owned(), "Balanced".to_owned()),
                ("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c".to_owned(), "High performance".to_owned()),
            ]
        );
        assert_eq!(best_of(&list).as_deref(), Some("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"));
        let linux =
            vec![("balanced".to_owned(), "Balanced".to_owned()), ("performance".to_owned(), "x".to_owned())];
        assert_eq!(best_of(&linux).as_deref(), Some("performance"));
        assert_eq!(best_of(&linux[..1]), None);
    }

    #[test]
    fn reads_the_plugged_in_value() {
        let text = "    Power Setting GUID: bc5038f7-23e0-4960-96da-33abaf5935ec  (Maximum processor state)\n\
            Minimum Possible Setting: 0x00000000\n      Maximum Possible Setting: 0x00000064\n\
            Possible Settings increment: 0x00000001\n    Current AC Power Setting Index: 0x00000050\n\
            Current DC Power Setting Index: 0x00000064\n";
        assert_eq!(powercfg_value(text), Some(80));
        assert_eq!(powercfg_value("nothing"), None);
    }
}
