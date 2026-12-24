//! Shell history for the Prompt Log (Python's `modules/promptlog.py`): reading fish, bash, zsh and PowerShell
//! history files and Luminescent's own launch log, telling when an entry ran, and writing a file back without the
//! entries someone deleted.
//!
//! * fish: `~/.local/share/fish/fish_history` ("- cmd: ..." entries with their time and paths)
//! * bash: `$HISTFILE` or `~/.bash_history` (one command per line, "#<time>" lines kept with them)
//! * zsh: `$HISTFILE` or `~/.zsh_history` (": <time>:0;command", backslash-continued lines)
//! * PowerShell (Windows): PSReadLine's `<host>_history.txt`; multi-line commands end each continued line with `
//! * Luminescent: everything the Dashboard launched (`data/command_log.txt`)
//!
//! Deleting rewrites the file atomically. A shell that is open keeps its own in-memory history and may write it
//! back when it exits; fish merges, so deleting there too ("history delete") helps if a command keeps coming back.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use crate::pyjson::Style;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Fish,
    Bash,
    Zsh,
    PowerShell,
    /// Luminescent's own `command_log.txt`.
    Log,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Fish => "fish",
            Kind::Bash => "bash",
            Kind::Zsh => "zsh",
            Kind::PowerShell => "powershell",
            Kind::Log => "log",
        }
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase().replace('/', "\\")
            == b.to_string_lossy().to_lowercase().replace('/', "\\")
    } else {
        a == b
    }
}

/// What kind of history a file is, from its name.
pub fn kind_of(path: &Path, command_log: &Path) -> Kind {
    if same_path(path, command_log) {
        return Kind::Log;
    }
    let base = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if base.ends_with("_history.txt") && path.to_string_lossy().contains("PSReadLine") {
        Kind::PowerShell
    } else if base == "fish_history" {
        Kind::Fish
    } else if base.contains("zsh") {
        Kind::Zsh
    } else {
        Kind::Bash
    }
}

/// A command and the exact text the file keeps it as (with its time line, continuation marks and so on).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub command: String,
    /// Bytes, not text: zsh writes many letters in a way of its own, and an old history can hold anything.
    pub raw: Vec<u8>,
}

impl Entry {
    /// [`Entry::raw`] to look at (never to write back).
    pub fn raw_text(&self) -> String {
        String::from_utf8_lossy(&self.raw).into_owned()
    }
}

/// The bytes of a file as characters of the same number, and back. The parsers only look at ASCII, so everything
/// else passes through them untouched.
fn as_chars(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn as_bytes(text: &str) -> Vec<u8> {
    text.chars().map(|c| c as u8).collect()
}

/// A command as it is shown, searched and copied. zsh stores many bytes above 127 as 0x83 and the byte with one bit
/// turned over.
fn readable(text: &str, kind: Kind) -> String {
    let mut bytes = as_bytes(text);
    if kind == Kind::Zsh {
        let mut plain = Vec::with_capacity(bytes.len());
        let mut rest = bytes.into_iter();
        while let Some(b) = rest.next() {
            match b {
                0x83 => plain.extend(rest.next().map(|b| b ^ 0x20)),
                b => plain.push(b),
            }
        }
        bytes = plain;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Lines end with a line feed and nothing else: Python's `splitlines` also broke commands at form feeds and at bytes
/// that are half of a letter.
fn lines_of(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

/// Python's `str.splitlines()`: every kind of line break, no empty last line.
pub fn splitlines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let is_break = matches!(
            c,
            '\n' | '\r'
                | '\u{0b}'
                | '\u{0c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        );
        if !is_break {
            continue;
        }
        lines.push(&text[start..i]);
        start = i + c.len_utf8();
        if c == '\r' && chars.peek().is_some_and(|&(_, n)| n == '\n') {
            chars.next();
            start += 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn fish_unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(next) = chars.next()
        {
            out.push(if next == 'n' { '\n' } else { next });
            continue;
        }
        out.push(c);
    }
    out
}

fn entry(command: impl Into<String>, raw: impl Into<String>, kind: Kind) -> Entry {
    let command: String = command.into();
    // PowerShell ends its lines the Windows way
    let command = command.replace("\r\n", "\n");
    Entry { command: readable(command.trim_end_matches('\r'), kind), raw: as_bytes(&raw.into()) }
}

/// Every entry in file order (oldest first). A missing or unreadable file has none.
pub fn read_entries(path: &Path, kind: Kind) -> Vec<Entry> {
    let Ok(bytes) = fs::read(path) else { return Vec::new() };
    parse(&bytes, kind)
}

pub fn parse(bytes: &[u8], kind: Kind) -> Vec<Entry> {
    let text = as_chars(bytes);
    let lines = lines_of(&text);
    let mut out = Vec::new();
    match kind {
        Kind::Fish => {
            let mut block: Vec<&str> = Vec::new();
            for line in lines.iter().copied().chain(["- cmd: "]) {
                if line.starts_with("- cmd: ") {
                    if let Some(first) = block.first() {
                        out.push(entry(fish_unescape(&first["- cmd: ".len()..]), block.join("\n"), kind));
                    }
                    block = vec![line];
                } else if !block.is_empty() {
                    block.push(line);
                }
            }
            out.retain(|e: &Entry| !e.command.trim().is_empty());
        }
        Kind::Zsh => {
            let mut buf: Vec<&str> = Vec::new();
            for line in lines {
                buf.push(line);
                if line.ends_with('\\') {
                    continue;
                }
                let text = buf.join("\n");
                let command = match text.strip_prefix(": ").and_then(|_| text.split_once(';')) {
                    Some((_, command)) => command.to_owned(),
                    None => text.clone(),
                };
                out.push(entry(command.replace("\\\n", "\n"), text, kind));
                buf.clear();
            }
            out.retain(|e| !e.command.trim().is_empty());
        }
        Kind::Log => {
            for line in lines.into_iter().filter(|l| !l.trim().is_empty()) {
                let command = line.split_once('\t').map_or(line, |(_, c)| c);
                out.push(entry(command, line, kind));
            }
        }
        Kind::PowerShell => {
            let mut buf: Vec<&str> = Vec::new();
            for line in lines {
                buf.push(line);
                if line.trim_end_matches('\r').ends_with('`') {
                    continue;
                }
                let command: Vec<&str> = buf
                    .iter()
                    .map(|b| b.trim_end_matches('\r'))
                    .map(|b| b.strip_suffix('`').unwrap_or(b))
                    .collect();
                out.push(entry(command.join("\n"), buf.join("\n"), kind));
                buf.clear();
            }
            if !buf.is_empty() {
                out.push(entry(buf.join("\n"), buf.join("\n"), kind));
            }
            out.retain(|e| !e.command.trim().is_empty());
        }
        Kind::Bash => {
            let mut stamp = String::new();
            for line in lines {
                let digits = line
                    .strip_prefix('#')
                    .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
                if digits {
                    stamp = format!("{line}\n");
                    continue;
                }
                if !line.trim().is_empty() {
                    out.push(entry(line, format!("{stamp}{line}"), kind));
                }
                stamp.clear();
            }
        }
    }
    out
}

fn leading_number(text: &str) -> Option<i64> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() { None } else { digits.parse().ok() }
}

/// When an entry ran, if its file keeps that (fish, zsh with timestamps, bash with HISTTIMEFORMAT, Luminescent's
/// own log), in the local time of `tz`.
pub fn entry_time(kind: Kind, raw: &str, tz: &TimeZone) -> Option<DateTime> {
    let seconds = match kind {
        Kind::Log => {
            let stamp = raw.split_once('\t').map_or(raw, |(t, _)| t);
            return stamp.parse::<DateTime>().ok();
        }
        Kind::Fish => raw.split('\n').find_map(|line| {
            let rest = line.trim_start();
            // `^\s+when: `: the indent is needed, so the command line itself never counts
            if rest.len() == line.len() {
                return None;
            }
            leading_number(rest.strip_prefix("when: ")?)
        }),
        Kind::Zsh => raw.strip_prefix(": ").and_then(|rest| {
            let n = leading_number(rest)?;
            rest[n.to_string().len()..].starts_with(':').then_some(n)
        }),
        Kind::Bash | Kind::PowerShell => raw.strip_prefix('#').and_then(|rest| {
            let n = leading_number(rest)?;
            rest[n.to_string().len()..].starts_with('\n').then_some(n)
        }),
    }?;
    let at = Timestamp::from_second(seconds).ok()?;
    Some(tz.to_datetime(at))
}

/// When an entry ran as a row shows it: "14:05" today, "3 Nov 14:05" this year, "3 Nov 2024" before.
pub fn when_text(at: Option<DateTime>, now: DateTime) -> String {
    let Some(at) = at else { return String::new() };
    if at.date() == now.date() {
        at.strftime("%H:%M").to_string()
    } else if at.year() == now.year() {
        format!("{} {}", at.day(), at.strftime("%b %H:%M"))
    } else {
        format!("{} {}", at.day(), at.strftime("%b %Y"))
    }
}

/// Takes entries out of a history file: each by its bytes and the place it had when it was read. The file is read
/// again first, since every shell that is open goes on writing into it.
pub fn delete_entries(path: &Path, kind: Kind, drop: &[(usize, Vec<u8>)]) -> io::Result<()> {
    let entries = parse(&fs::read(path)?, kind);
    let mut gone = vec![false; entries.len()];
    for (index, raw) in drop {
        // the same command can be in there many times: the one nearest to where it was
        let same = entries.iter().enumerate().filter(|(i, e)| !gone[*i] && e.raw == *raw);
        if let Some((i, _)) = same.min_by_key(|(i, _)| i.abs_diff(*index)) {
            gone[i] = true;
        }
    }
    let keep: Vec<Vec<u8>> =
        entries.into_iter().zip(gone).filter(|(_, gone)| !gone).map(|(e, _)| e.raw).collect();
    write_entries(path, &keep)
}

/// Writes the entries kept, one after the other, through a temporary file that is on the disk before it takes the
/// old one's place, so neither a crash nor a power cut leaves half a history. The file keeps its permissions
/// (histories are often private to their owner).
pub fn write_entries(path: &Path, raw: &[Vec<u8>]) -> io::Result<()> {
    use std::io::Write;
    let mut text = raw.join(&b'\n');
    if !raw.is_empty() {
        text.push(b'\n');
    }
    // a history that is a link into a folder of dotfiles stays one
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let mut file = fs::File::create(&tmp)?;
    if let Ok(meta) = fs::metadata(&path) {
        // before anything is in it
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    file.write_all(&text)?;
    file.sync_all()?;
    fs::rename(&tmp, &path)
}

/// Where to look for history files.
#[derive(Debug, Clone, Default)]
pub struct Places {
    pub home: PathBuf,
    /// `$XDG_DATA_HOME`, when set.
    pub data_home: Option<PathBuf>,
    pub histfile: Option<PathBuf>,
    pub shell: String,
    /// `%APPDATA%` on Windows.
    pub appdata: Option<PathBuf>,
    pub command_log: PathBuf,
}

impl Places {
    pub fn from_env(command_log: &Path) -> Places {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        Places {
            home: crate::paths::user_home(),
            data_home: var("XDG_DATA_HOME"),
            histfile: var("HISTFILE"),
            shell: std::env::var("SHELL").unwrap_or_default(),
            appdata: var("APPDATA"),
            command_log: command_log.to_owned(),
        }
    }
}

/// The name and path of every history file that exists, then Luminescent's own log.
pub fn sources(places: &Places) -> Vec<(String, PathBuf)> {
    let data = places.data_home.clone().unwrap_or_else(|| places.home.join(".local/share"));
    let histfile = |shell: &str| places.histfile.clone().filter(|_| places.shell.ends_with(shell));
    let candidates = [
        ("fish", Some(data.join("fish").join("fish_history"))),
        ("bash", histfile("bash")),
        ("bash", Some(places.home.join(".bash_history"))),
        ("zsh", histfile("zsh")),
        ("zsh", Some(places.home.join(".zsh_history"))),
    ];
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for (name, path) in candidates {
        let Some(path) = path else { continue };
        if path.is_file() && !out.iter().any(|(_, p)| *p == path) {
            out.push((name.to_owned(), path));
        }
    }
    if let Some(appdata) = &places.appdata {
        let dir = appdata.join("Microsoft").join("Windows").join("PowerShell").join("PSReadLine");
        let mut found: Vec<PathBuf> =
            fs::read_dir(&dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        found.retain(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with("_history.txt")));
        found.sort();
        for path in found {
            let base = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let host = base.trim_end_matches("_history.txt");
            let name = match host {
                "ConsoleHost" => "PowerShell (Terminal / console)".to_owned(),
                "Visual Studio Code Host" => "PowerShell in VS Code".to_owned(),
                other => format!("PowerShell ({other})"),
            };
            out.push((name, path));
        }
    }
    out.push(("Launched by Luminescent".to_owned(), places.command_log.clone()));
    out
}

/// Pinned commands, in `data/promptlog.json` as `{"pins": [...]}`.
pub fn load_pins(path: &Path) -> Vec<String> {
    crate::store::load_json(path)
        .and_then(|v| v.get("pins").and_then(Value::as_array).cloned())
        .map(|pins| pins.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

pub fn save_pins(path: &Path, pins: &[String]) -> Result<(), crate::store::StoreError> {
    crate::store::save_json(path, &json!({"pins": pins}), Style::indented(2))
}
