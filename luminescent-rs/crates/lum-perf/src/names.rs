//! What to call a process, and whether it is one from a list the user typed.

use crate::sample::ProcMeta;

/// Programs that run a script: the process is named after the script instead (`python · bot.py`).
const INTERPRETERS: &[&str] = &[
    "python",
    "python3",
    "python2",
    "pythonw",
    "node",
    "nodejs",
    "bun",
    "deno",
    "java",
    "javaw",
    "ruby",
    "perl",
    "php",
    "bash",
    "sh",
    "zsh",
    "fish",
    "dash",
    "lua",
    "luajit",
    "wine",
    "wine64",
    "wine64-preloader",
    "wine-preloader",
    "powershell",
    "pwsh",
    "cmd",
    "wscript",
    "cscript",
    "dotnet",
    "electron",
    "py",
    "uv",
    "uvx",
];

/// Arguments after which the rest is inline code, not a script.
const INLINE_CODE: &[&str] = &["-c", "-e", "/c", "/k", "-command", "-encodedcommand", "--eval"];

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// `python3.11` and `node.exe` without their version or `.exe`, as Python's `(\.exe|\d+(\.\d+)*)$` cuts them.
fn stem(base: &str) -> String {
    let lower = base.to_lowercase();
    if let Some(cut) = lower.strip_suffix(".exe") {
        return cut.to_owned();
    }
    let is_version = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_digit())
            && s.ends_with(|c: char| c.is_ascii_digit())
            && s.chars().all(|c| c.is_ascii_digit() || c == '.')
            && !s.contains("..")
    };
    match lower.char_indices().find(|(i, _)| is_version(&lower[*i..])) {
        Some((i, _)) => lower[..i].to_owned(),
        None => lower,
    }
}

/// What to call a process: the script for interpreters (`python · bot.py`), the program otherwise.
pub fn display_name(name: &str, exe: &str, cmd: &[String]) -> String {
    let cmd0 = cmd
        .first()
        .filter(|c| !c.is_empty())
        .map(|c| basename(c).split(' ').next().unwrap_or(""))
        .unwrap_or("");
    let mut base = if !name.is_empty() {
        name
    } else if !exe.is_empty() {
        basename(exe)
    } else {
        cmd0
    };
    if cmd0.to_lowercase().ends_with(".exe") && !base.to_lowercase().ends_with(".exe") {
        // a Windows program under Wine (its thread renamed it)
        base = cmd0;
    } else if name.chars().count() == 15 && cmd0.starts_with(name) {
        // Linux cuts names at 15 letters
        base = cmd0;
    }
    if INTERPRETERS.contains(&stem(base).as_str()) {
        if let Some(i) = cmd.iter().position(|a| a == "-m")
            && let Some(module) = cmd.get(i + 1)
        {
            return format!("{base} · {module}");
        }
        for arg in cmd.iter().skip(1) {
            if INLINE_CODE.contains(&arg.to_lowercase().as_str()) {
                break;
            }
            if arg.starts_with('-') {
                continue;
            }
            let script = basename(arg);
            if !script.is_empty() {
                return format!("{base} · {script}");
            }
            break;
        }
    }
    if base.is_empty() { "?".to_owned() } else { base.to_owned() }
}

/// A process matches a name from a list when its name, program or script starts with it (case ignored). A
/// name of four letters or more also matches anywhere inside.
pub fn matches(meta: &ProcMeta, names: &[String]) -> bool {
    let hay = [meta.name.to_lowercase(), meta.proc.to_lowercase(), basename(&meta.exe).to_lowercase()];
    names.iter().any(|n| {
        let n = n.trim().to_lowercase();
        !n.is_empty()
            && hay
                .iter()
                .filter(|h| !h.is_empty())
                .any(|h| h.starts_with(&n) || (n.chars().count() >= 4 && h.contains(&n)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn scripts_are_named_after_the_script() {
        assert_eq!(
            display_name("python3", "/usr/bin/python3.12", &cmd(&["python3", "/home/a/bot.py"])),
            "python3 · bot.py"
        );
        assert_eq!(
            display_name("python3.11", "", &cmd(&["python3.11", "-u", "x/run.py"])),
            "python3.11 · run.py"
        );
        assert_eq!(
            display_name("python", "", &cmd(&["python", "-m", "http.server"])),
            "python · http.server"
        );
        assert_eq!(display_name("python", "", &cmd(&["python", "-c", "print(1)"])), "python");
        assert_eq!(
            display_name("node.exe", "", &cmd(&["C:\\node.exe", "C:\\app\\index.js"])),
            "node.exe · index.js"
        );
        assert_eq!(display_name("bash", "", &cmd(&["bash"])), "bash");
    }

    #[test]
    fn wine_and_cut_names() {
        assert_eq!(display_name("wine64-preload", "", &cmd(&["C:\\Games\\game.exe"])), "game.exe");
        assert_eq!(
            display_name("gnome-shell-cal", "", &cmd(&["/usr/libexec/gnome-shell-calendar-server"])),
            "gnome-shell-calendar-server"
        );
        assert_eq!(display_name("", "/usr/bin/foo", &[]), "foo");
        assert_eq!(display_name("", "", &[]), "?");
    }

    #[test]
    fn stems_drop_versions_and_exe() {
        assert_eq!(stem("python3.11"), "python");
        assert_eq!(stem("Python.EXE"), "python");
        assert_eq!(stem("python3.11.exe"), "python3.11");
        assert_eq!(stem("py3."), "py3.");
        assert_eq!(stem("lua5.4"), "lua");
    }

    #[test]
    fn matching_like_the_rules_page() {
        let meta = ProcMeta {
            name: "Discord".into(),
            proc: "Discord".into(),
            exe: "/opt/discord/Discord".into(),
            ..ProcMeta::default()
        };
        assert!(matches(&meta, &cmd(&["disc"])));
        assert!(matches(&meta, &cmd(&["  DISCORD "])));
        assert!(matches(&meta, &cmd(&["scor"])), "four letters match anywhere");
        assert!(!matches(&meta, &cmd(&["cor"])), "three do not");
        assert!(!matches(&meta, &cmd(&["", "steam"])));
        assert!(!matches(&meta, &[]));
    }
}
