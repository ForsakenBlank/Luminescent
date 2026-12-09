//! The fish greeting for a theme: its text, then fastfetch, with less (or no picture) when the terminal is
//! narrow so nothing wraps.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::theme::{TerminalTheme, slot};

fn fish_str(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

pub fn script(t: &TerminalTheme, fastfetch_conf: &Path) -> String {
    let g = t.greeting().cloned().unwrap_or_default();
    let narrow = t.get("narrow");
    let below = narrow.and_then(|n| n["below"].as_i64()).unwrap_or(90);
    let then = narrow.and_then(|n| n["then"].as_str()).unwrap_or("hide");
    let text = g.get("text").and_then(Value::as_str).unwrap_or_default();
    let text_w =
        if text.is_empty() { 0 } else { text.split('\n').map(|l| l.chars().count()).max().unwrap_or(0) };
    let mut out: Vec<String> = [
        "# Written by Luminescent for the theme's start-up text (theme settings > Terminal). It takes the place",
        "# of your own fish_greeting while it is here; delete this file, or untick the start-up text in the",
        "# theme, to get yours back.",
        "function fish_greeting",
        "    set -l w $COLUMNS",
    ]
    .map(str::to_owned)
    .to_vec();
    if !text.is_empty() {
        let colour = slot(g.get("colour").and_then(Value::as_str).unwrap_or("colour16"));
        let lines: Vec<String> = text.split('\n').map(fish_str).collect();
        out.push(format!("    if test $w -ge {text_w}"));
        out.push(format!("        printf '\\e[{colour}m'"));
        out.push(format!("        printf '%s\\n' {}", lines.join(" ")));
        out.push("        set_color normal".to_owned());
        out.push("    end".to_owned());
    }
    let info = g.get("info").and_then(Value::as_str).unwrap_or("own");
    if info != "none" {
        let cfg = if info == "luminescent" {
            format!(" -c {}", fish_str(&fastfetch_conf.to_string_lossy()))
        } else {
            String::new()
        };
        let args = g
            .get("args")
            .and_then(Value::as_str)
            .filter(|a| !a.is_empty())
            .map(|a| format!(" {a}"))
            .unwrap_or_default();
        let run = format!("fastfetch{cfg}{args}");
        out.push("    command -q fastfetch; or return".to_owned());
        out.push(format!("    if test $w -lt {below}"));
        match then {
            "hide" => out.push(format!("        {run} --logo-type none")),
            "top" => out.push(format!(
                "        {run} --logo-position top --logo-width (math \"min($w - 4, {})\")",
                t.logo_width()
            )),
            _ => out.push("        return".to_owned()),
        }
        out.push("    else".to_owned());
        out.push(format!("        {run}"));
        out.push("    end".to_owned());
    }
    out.push("end".to_owned());
    out.push(String::new());
    out.join("\n")
}

static ECHO_SINGLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^echo\s+(-\w+\s+)?'(.*)'\s*(#.*)?$").expect("a valid pattern"));
static ECHO_DOUBLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^echo\s+(-\w+\s+)?"(.*)"\s*(#.*)?$"#).expect("a valid pattern"));
static FASTFETCH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bfastfetch\b([^;&|]*)$").expect("a valid pattern"));

/// (the text your own fish greeting prints, the options it gives fastfetch), read from
/// `functions/fish_greeting.fish`: echo lines only, so it is a starting point, not a copy of the script.
pub fn own_greeting(source: &str) -> (String, String) {
    let (mut lines, mut args) = (Vec::new(), String::new());
    for line in source.split('\n') {
        let s = line.trim();
        if let Some(m) = ECHO_SINGLE.captures(s).or_else(|| ECHO_DOUBLE.captures(s)) {
            let escape_code = m.get(1).is_some_and(|f| f.as_str().contains('e')) && m[2].starts_with("\\x1b");
            if !escape_code {
                lines.push(m[2].replace("\\'", "'"));
            }
        }
        if let Some(m) = FASTFETCH.captures(s)
            && (!s.starts_with("command -v") || s.contains("&&"))
        {
            args = m[1].trim().to_owned();
        }
    }
    (lines.join("\n"), args)
}
