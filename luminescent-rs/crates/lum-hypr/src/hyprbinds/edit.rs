//! Changing binds in the config files: new keys, a new command, commented out, or a new bind at the end of
//! the file with the most binds. Every change keeps a backup first, reloads Hyprland, and puts the old file
//! back if Hyprland reports a config error.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use lum_core::clock::{Clock, SystemClock};
use regex::Regex;

use super::Hyprland;
use super::list::Bind;
use super::parse::{Call, parse_config};

pub const ADDED_MARK: &str = "-- added with Luminescent";

pub const NOT_FOUND: &str = "This bind was not found in your config files.";
pub const IN_LOOP: &str = "This bind is made in a loop; edit that loop in the file instead.";
pub const CHANGED: &str = "The file changed since the list was loaded. Refresh and try again.";
pub const SHARED_LINE: &str = "That line holds more than this bind; edit it in the file instead.";

/// Where the config lives and where backups go (`data/hypr-backups`).
#[derive(Debug, Clone)]
pub struct Places {
    pub config: PathBuf,
    pub backups: PathBuf,
}

/// A copy of `path` in the backups folder, named after the file and the time.
fn backup(path: &Path, backups: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(backups)?;
    let stamp = SystemClock.now().strftime("%Y%m%d-%H%M%S").to_string();
    let base = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut dst = backups.join(format!("{base}.{stamp}"));
    let mut n = 2;
    while dst.exists() {
        dst = backups.join(format!("{base}.{stamp}-{n}"));
        n += 1;
    }
    fs::copy(path, &dst)?;
    Ok(dst)
}

/// Writes `path`, reloads Hyprland, and puts the old file back if Hyprland complains. `Err` is what to tell.
fn write_and_reload(hypr: &dyn Hyprland, places: &Places, path: &Path, new_text: &str) -> Result<(), String> {
    let old = fs::read_to_string(path).map_err(|e| e.to_string())?;
    // the config may have had a mistake somewhere else already: that is no reason to undo this
    let known = hypr.config_errors();
    let saved = backup(path, &places.backups).map_err(|e| format!("Could not keep a backup: {e}"))?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".luminescent-tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, new_text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    hypr.reload();
    let errors = new_errors(&known, hypr.config_errors());
    if !errors.is_empty() {
        fs::write(path, old).map_err(|e| e.to_string())?;
        hypr.reload();
        let first: Vec<&str> = errors.iter().take(5).map(String::as_str).collect();
        return Err(format!("Hyprland did not accept the change, so it was undone:\n{}", first.join("\n")));
    }
    tracing::info!("edited {} (backup {})", path.display(), saved.display());
    Ok(())
}

/// The errors that are not in `known`. Their numbers are left out of it: a line added above moves an old one down.
fn new_errors(known: &[String], now: Vec<String>) -> Vec<String> {
    let plain = |e: &String| e.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    let mut known: Vec<String> = known.iter().map(plain).collect();
    now.into_iter()
        .filter(|e| match known.iter().position(|k| *k == plain(e)) {
            Some(i) => {
                known.swap_remove(i);
                false
            }
            None => true,
        })
        .collect()
}

/// The call as it is in the file now, or `None` if the file changed since it was listed.
fn fresh(call: &Call) -> Option<&Call> {
    let now = fs::read_to_string(&call.file).ok()?;
    (*now == *call.src).then_some(call)
}

fn editable(bind: &Bind) -> Result<&Call, String> {
    let call = bind.call.as_ref().ok_or(NOT_FOUND)?;
    if call.in_loop {
        return Err(IN_LOOP.into());
    }
    fresh(call).ok_or_else(|| CHANGED.to_owned())
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Gives an `hl.bind(...)` other keys ("SUPER + SHIFT + G"; `None` leaves them as they are written) and, with
/// `command`, makes it run that command.
/// Both go into the file in one write, so one reload checks them together.
pub fn edit(
    hypr: &dyn Hyprland,
    places: &Places,
    bind: &Bind,
    new_keys: Option<&str>,
    command: Option<&str>,
) -> Result<(), String> {
    let call = editable(bind)?;
    let mut src = call.src.to_string();
    if let Some(command) = command
        && let Some((start, end)) = call.arg_span(1)
    {
        src = format!("{}hl.dsp.exec_cmd({}){}", &src[..start], quoted(command), &src[end..]);
    }
    if let Some(new_keys) = new_keys {
        let (start, end) = call.arg_span(0).ok_or(NOT_FOUND)?;
        let new_expr = keys_expr(call, &call.src[start..end], new_keys);
        src = format!("{}{new_expr}{}", &src[..start], &src[end..]);
    }
    write_and_reload(hypr, places, &call.file, &src)
}

pub fn change_keys(hypr: &dyn Hyprland, places: &Places, bind: &Bind, new_keys: &str) -> Result<(), String> {
    edit(hypr, places, bind, Some(new_keys), None)
}

static VAR_FORM: [LazyLock<Regex>; 2] = [
    LazyLock::new(|| Regex::new(r#"(?s)^\s*([A-Za-z_]\w*)\s*\.\.\s*"(.*)"\s*$"#).expect("a valid pattern")),
    LazyLock::new(|| Regex::new(r#"(?s)^\s*([A-Za-z_]\w*)\s*\.\.\s*'(.*)'\s*$"#).expect("a valid pattern")),
];

/// The new keys as Lua, keeping the `mainMod .. " + G"` style when the variable still fits.
fn keys_expr(call: &Call, old_expr: &str, new_keys: &str) -> String {
    let mut expr = format!("\"{}\"", new_keys.replace('"', "\\\""));
    let found = VAR_FORM.iter().find_map(|re| re.captures(old_expr));
    if let Some(found) = found {
        let name = &found[1];
        if let Some(value) = call.local_vars.get(name)
            && new_keys.starts_with(&format!("{value} "))
        {
            expr = format!("{name} .. \"{}\"", &new_keys[value.len()..]);
        }
    }
    expr
}

/// Comments an `hl.bind(...)` out.
pub fn delete(hypr: &dyn Hyprland, places: &Places, bind: &Bind) -> Result<(), String> {
    let call = editable(bind)?;
    let src = &*call.src;
    let line_start = src[..call.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = src[call.end..].find('\n').map_or(src.len(), |i| call.end + i);
    if !src[line_start..call.start].trim().is_empty() || !src[call.end..line_end].trim().is_empty() {
        return Err(SHARED_LINE.into());
    }
    let commented: Vec<String> = src[line_start..line_end].split('\n').map(|l| format!("-- {l}")).collect();
    let text = format!("{}{}{}", &src[..line_start], commented.join("\n"), &src[line_end..]);
    write_and_reload(hypr, places, &call.file, &text)
}

/// Where new binds go: the config file with the most `hl.bind` calls.
pub fn binds_file(config: &Path) -> PathBuf {
    let mut best = config.join("hyprland.lua");
    let mut most = None;
    for file in parse_config(config) {
        if most.is_none_or(|n| file.calls.len() > n) {
            most = Some(file.calls.len());
            best = file.path;
        }
    }
    best
}

/// Adds `hl.bind(keys, hl.dsp.exec_cmd(command))` to the config.
pub fn add(hypr: &dyn Hyprland, places: &Places, keys: &str, command: &str) -> Result<(), String> {
    let path = binds_file(&places.config);
    if !path.is_file() {
        return Err(format!("{} does not exist (is your config hyprland.lua?)", path.display()));
    }
    let mut src = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if !src.contains(ADDED_MARK) {
        src = format!("{}\n\n{ADDED_MARK}\n", src.trim_end_matches('\n'));
    }
    let line = format!("hl.bind({}, hl.dsp.exec_cmd({}))", quoted(keys), quoted(command));
    let text = format!("{}\n{line}\n", src.trim_end_matches('\n'));
    write_and_reload(hypr, places, &path, &text)
}
