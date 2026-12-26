//! The commands `luminescent ctl` understands.

#[derive(Debug, Clone, PartialEq)]
pub enum CtlCommand {
    Ping,
    Status,
    /// Open the overlay, on a page if one is named.
    Overlay(Option<String>),
    Palette,
    Settings(Option<String>),
    /// Run `"<owner>:<action>"` from the action registry.
    Action(String),
    /// Switch theme: `next`, `previous`, `back` (the one before) or a theme's name.
    Theme(String),
    /// Show a notification: a title, and the text after a `|`.
    Notify(String, String),
    /// Show the warning in the middle of the screen: a title, and the text after a `|`.
    Alert(String, String),
    /// Open the overlay (on a page), or hide it when it is up.
    Toggle(Option<String>),
    Hide,
    KeepAwake(Switch),
    /// `true`: in safe mode.
    Restart(bool),
    /// Look for an update, or (`true`) install the one there is.
    Update(bool),
    Module(String, Switch),
    /// `true` pauses the automations.
    Automation(bool),
    /// Every hotkey on or off.
    Hotkeys(Switch),
    Get(String),
    /// A setting and its new value.
    Set(String, serde_json::Value),
    Help,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    On,
    Off,
    Toggle,
}

impl Switch {
    fn parse(word: &str) -> Result<Switch, String> {
        match word.to_lowercase().as_str() {
            "on" => Ok(Switch::On),
            "off" => Ok(Switch::Off),
            "toggle" | "" => Ok(Switch::Toggle),
            other => Err(format!("'{other}' is not on, off or toggle")),
        }
    }

    pub fn from(self, now: bool) -> bool {
        match self {
            Switch::On => true,
            Switch::Off => false,
            Switch::Toggle => !now,
        }
    }
}

/// What `ctl help` prints.
pub const HELP: &str = "\
overlay [page]             open the overlay (hide: put it away, toggle [page]: the one or the other)
palette                    open the command palette
settings [section]         open Settings
action <module:action>     run something of a module, like notes:new_note
theme <name>               switch theme (or: next, previous, back)
module <key> on|off        switch a module (or: toggle)
automation pause|resume    pause or resume every automation
hotkeys on|off             give Luminescent's hotkeys back, or all keys to the apps (or: toggle)
keepawake on|off           keep the screen on (or: toggle)
update check|install       look for a new version, or install it
get <section.key>          read a setting
set <section.key> <value>  change one (Settings → General has to allow it)
notify <title> | <text>    show a notification
alert <title> | <text>     show a warning in the middle of the screen
restart [safe]             start again (safe: without modules)
status, ping, quit";

fn rest_or(arg: Option<String>, error: &str) -> Result<String, String> {
    arg.ok_or_else(|| error.to_owned())
}

pub fn parse(line: &str) -> Result<CtlCommand, String> {
    let mut words = line.split_whitespace();
    let verb = words.next().unwrap_or_default().to_lowercase();
    let rest = words.collect::<Vec<_>>().join(" ");
    let arg = (!rest.is_empty()).then(|| rest.clone());
    match verb.as_str() {
        "ping" => Ok(CtlCommand::Ping),
        "status" => Ok(CtlCommand::Status),
        "overlay" | "open" | "show" => Ok(CtlCommand::Overlay(arg)),
        "palette" => Ok(CtlCommand::Palette),
        "settings" => Ok(CtlCommand::Settings(arg)),
        "action" if rest.contains(':') => Ok(CtlCommand::Action(rest)),
        "action" => Err("action needs an id like notes:new_note".to_owned()),
        "theme" => rest_or(arg, "theme needs next, previous, back or a theme's name").map(CtlCommand::Theme),
        "notify" | "alert" => {
            let (title, text) = rest.split_once('|').unwrap_or((rest.as_str(), ""));
            let (title, text) = (title.trim().to_owned(), text.trim().to_owned());
            if title.is_empty() {
                return Err(format!("{verb} needs a title, and the text after a |"));
            }
            Ok(if verb == "notify" {
                CtlCommand::Notify(title, text)
            } else {
                CtlCommand::Alert(title, text)
            })
        }
        "toggle" => Ok(CtlCommand::Toggle(arg)),
        "hide" | "close" => Ok(CtlCommand::Hide),
        "keepawake" => Switch::parse(&rest).map(CtlCommand::KeepAwake),
        "hotkeys" => Switch::parse(&rest).map(CtlCommand::Hotkeys),
        "restart" => match rest.to_lowercase().as_str() {
            "" => Ok(CtlCommand::Restart(false)),
            "safe" => Ok(CtlCommand::Restart(true)),
            _ => Err("restart takes nothing, or safe".to_owned()),
        },
        "update" => match rest.to_lowercase().as_str() {
            "" | "check" => Ok(CtlCommand::Update(false)),
            "install" => Ok(CtlCommand::Update(true)),
            _ => Err("update takes check or install".to_owned()),
        },
        "module" => match rest.split_once(' ') {
            Some((key, how)) => Ok(CtlCommand::Module(key.to_lowercase(), Switch::parse(how.trim())?)),
            None => Err("module needs a name and on, off or toggle, like module notes off".to_owned()),
        },
        "automation" => match rest.to_lowercase().as_str() {
            "pause" => Ok(CtlCommand::Automation(true)),
            "resume" => Ok(CtlCommand::Automation(false)),
            _ => Err("automation takes pause or resume".to_owned()),
        },
        "get" if rest.contains('.') => Ok(CtlCommand::Get(rest)),
        "get" => Err("get needs a setting, like get ui.overlay_dim".to_owned()),
        "set" => {
            let error = "set needs a setting and a value, like set ui.overlay_dim 0.4";
            let (_, rest) = line.trim_start().split_once(char::is_whitespace).ok_or(error)?;
            let (key, value) = rest.trim().split_once(char::is_whitespace).ok_or(error)?;
            if !key.contains('.') {
                return Err(error.to_owned());
            }
            // a word that is no JSON is meant as text
            let value = value.trim();
            let value = serde_json::from_str(value).unwrap_or_else(|_| value.into());
            Ok(CtlCommand::Set(key.to_owned(), value))
        }
        "help" => Ok(CtlCommand::Help),
        "quit" => Ok(CtlCommand::Quit),
        "" => Err("no command given".to_owned()),
        other => Err(format!(
            "unknown command '{other}' (try overlay, toggle, hide, palette, settings, action, theme, module, status or help)"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        assert_eq!(parse("ping"), Ok(CtlCommand::Ping));
        assert_eq!(parse(" Overlay  notes "), Ok(CtlCommand::Overlay(Some("notes".into()))));
        assert_eq!(parse("show"), Ok(CtlCommand::Overlay(None)));
        assert_eq!(parse("action notes:new_note"), Ok(CtlCommand::Action("notes:new_note".into())));
        assert!(parse("action").is_err());
        assert_eq!(parse("theme next"), Ok(CtlCommand::Theme("next".into())));
        assert_eq!(parse("theme Tokyo Night"), Ok(CtlCommand::Theme("Tokyo Night".into())));
        assert!(parse("theme").is_err());
        assert!(parse("dance").unwrap_err().contains("unknown command 'dance'"));
        assert_eq!(
            parse("notify Hi | there you are"),
            Ok(CtlCommand::Notify("Hi".into(), "there you are".into()))
        );
        assert_eq!(parse("alert CPU is hot"), Ok(CtlCommand::Alert("CPU is hot".into(), String::new())));
        assert!(parse("alert").is_err());
    }

    #[test]
    fn switches_and_settings() {
        assert_eq!(parse("toggle notes"), Ok(CtlCommand::Toggle(Some("notes".into()))));
        assert_eq!(parse("hide"), Ok(CtlCommand::Hide));
        assert_eq!(parse("keepawake"), Ok(CtlCommand::KeepAwake(Switch::Toggle)));
        assert_eq!(parse("module Notes off"), Ok(CtlCommand::Module("notes".into(), Switch::Off)));
        assert!(parse("module notes maybe").is_err() && parse("module notes").is_err());
        assert_eq!(parse("automation pause"), Ok(CtlCommand::Automation(true)));
        assert_eq!(parse("restart safe"), Ok(CtlCommand::Restart(true)));
        assert_eq!(parse("update install"), Ok(CtlCommand::Update(true)));
        let set = |line: &str| match parse(line) {
            Ok(CtlCommand::Set(key, value)) => (key, value),
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(set("set ui.overlay_dim 0.4"), ("ui.overlay_dim".into(), serde_json::json!(0.4)));
        assert_eq!(set("set ui.x  some  words"), ("ui.x".into(), serde_json::json!("some  words")));
        assert_eq!(set("set ui.blur false").1, serde_json::json!(false));
        assert!(parse("set ui.blur").is_err() && parse("set blur 1").is_err() && parse("get blur").is_err());
        assert!(Switch::Toggle.from(false) && !Switch::Off.from(true));
    }
}
