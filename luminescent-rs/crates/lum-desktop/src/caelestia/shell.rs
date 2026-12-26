//! What the running Caelestia can be asked to do: its drawers, its settings window, its switches and its toasts, over
//! the messages its own `caelestia` command sends.

use std::time::Duration;

use crate::places::Tools;
use crate::procs;

/// Something of Caelestia's that Luminescent offers as a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    pub id: &'static str,
    pub label: &'static str,
    args: &'static [&'static str],
    /// It opens on the screen, where Luminescent's overlay would be over it.
    pub shows: bool,
}

const fn tool(id: &'static str, label: &'static str, args: &'static [&'static str], shows: bool) -> Tool {
    Tool { id, label, args, shows }
}

pub const TOOLS: [Tool; 9] = [
    tool("dashboard", "Caelestia: dashboard", &["shell", "drawers", "toggle", "dashboard"], true),
    tool("launcher", "Caelestia: launcher", &["shell", "drawers", "toggle", "launcher"], true),
    tool("sidebar", "Caelestia: sidebar (notifications)", &["shell", "drawers", "toggle", "sidebar"], true),
    tool("session", "Caelestia: power menu", &["shell", "drawers", "toggle", "session"], true),
    tool("settings", "Caelestia: its settings window", &["shell", "nexus", "open"], true),
    tool("game_mode", "Caelestia: game mode on / off", &["shell", "gameMode", "toggle"], false),
    tool("keep_awake", "Caelestia: keep awake on / off", &["shell", "idleInhibitor", "toggle"], false),
    tool("screenshot", "Caelestia: take a screenshot", &["shell", "picker", "open"], true),
    tool("random_wallpaper", "Caelestia: random wallpaper", &["wallpaper", "-r"], false),
];

/// Long enough for its Python to start on a busy computer.
const LIMIT: Duration = Duration::from_secs(10);

/// Asks Caelestia and waits for the answer: not on the UI thread.
pub fn run(tools: &Tools, tool: &Tool) -> Result<(), String> {
    ask(tools, tool.args.iter().map(|a| (*a).to_owned()).collect())
}

/// Changes its colour scheme as `caelestia scheme set` does; what is empty stays.
pub fn set_scheme(tools: &Tools, name: &str, flavour: &str, mode: &str, variant: &str) -> Result<(), String> {
    let mut args = vec!["scheme".to_owned(), "set".to_owned()];
    for (option, value) in [("-n", name), ("-f", flavour), ("-m", mode), ("-v", variant)] {
        let value = value.trim();
        if value.starts_with('-') {
            return Err(format!("{value} is not a name"));
        }
        if !value.is_empty() {
            args.extend([option.to_owned(), value.to_owned()]);
        }
    }
    if args.len() == 2 {
        return Err("say what to change".to_owned());
    }
    ask(tools, args)
}

/// A notice as one of Caelestia's toasts, at the bottom of the screen.
pub fn toast(tools: &Tools, title: &str, message: &str) -> Result<(), String> {
    // words that start with a dash would be taken for an option
    let plain = |s: &str| if s.starts_with('-') { format!(" {s}") } else { s.to_owned() };
    let words = ["shell", "toaster", "info"].map(str::to_owned);
    ask(tools, [words.to_vec(), vec![plain(title), plain(message), "auto_awesome".to_owned()]].concat())
}

fn ask(tools: &Tools, args: Vec<String>) -> Result<(), String> {
    let exe = tools.which("caelestia").ok_or("The caelestia command was not found.")?;
    procs::run(&exe, &args, LIMIT).map_err(|said| {
        tracing::warn!("caelestia {}: {said}", args.join(" "));
        "Caelestia did not answer. Is it running?".to_owned()
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_words_reach_caelestia_and_a_failure_is_told() {
        let dir = tempfile::tempdir().expect("temp folder");
        let said = dir.path().join("said");
        let exe = dir.path().join("caelestia");
        let script = format!("#!/bin/sh\nprintf '%s|' \"$@\" >{}\n[ \"$1\" = shell ]\n", said.display());
        std::fs::write(&exe, script).expect("a stand-in");
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).expect("may run");
        let tools = Tools::in_dirs(vec![dir.path().to_path_buf()]);
        let read = || std::fs::read_to_string(&said).expect("called");
        let by_id = |id: &str| TOOLS.iter().find(|t| t.id == id).expect("known");

        run(&tools, by_id("dashboard")).expect("opened");
        assert_eq!(read(), "shell|drawers|toggle|dashboard|");
        toast(&tools, "Timer", "- 5 minutes").expect("shown");
        assert_eq!(read(), "shell|toaster|info|Timer| - 5 minutes|auto_awesome|");
        assert!(run(&tools, by_id("random_wallpaper")).is_err_and(|e| e.contains("Is it running")));
        assert!(run(&Tools::in_dirs(Vec::new()), by_id("launcher")).is_err_and(|e| e.contains("not found")));
    }
}
