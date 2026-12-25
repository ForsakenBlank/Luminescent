//! The Caelestia shell: its colour scheme, its `shell.json`, the extras that need patched files, and the
//! see-through (glass) window rules. Nothing of Caelestia's is edited without a copy in `data/caelestia-backups`
//! first; Caelestia watches its files and reloads by itself.

pub mod glass;
pub mod look;
pub mod options;
pub mod patches;
pub mod scheme;
pub mod shell;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lum_core::clock::{Clock, SystemClock};

use crate::places::Places;

/// How many copies of each file are kept: every theme switch can write one.
const KEPT: usize = 40;

pub fn config_dir(places: &Places) -> PathBuf {
    places.config.join("caelestia")
}

pub fn state_dir(places: &Places) -> PathBuf {
    places.state.join("caelestia")
}

/// Calls `changed` when something in one of these folders was written, for as long as it is kept. The folders are
/// watched, not the files: a file replaced in one step drops out of a watch of its own.
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
}

impl Watch {
    pub fn new(dirs: &[PathBuf], changed: impl Fn() + Send + 'static) -> Option<Watch> {
        use notify::Watcher;
        let mut watcher = notify::recommended_watcher(move |got: notify::Result<notify::Event>| {
            if got.is_ok_and(|e| !matches!(e.kind, notify::EventKind::Access(_))) {
                changed();
            }
        })
        .ok()?;
        let watched = dirs.iter().filter(|d| d.is_dir());
        let count = watched.filter(|d| watcher.watch(d, notify::RecursiveMode::NonRecursive).is_ok()).count();
        (count > 0).then_some(Watch { _watcher: watcher })
    }
}

/// Copies `path` to `data/caelestia-backups/<time>-<name>`, then drops all but the newest copies of that name.
pub fn backup(places: &Places, path: &Path) -> io::Result<PathBuf> {
    backup_into(&places.caelestia_backups(), path)
}

/// Copies `path` into `dir` as `<time>-<name>` and keeps only the newest copies of that name.
pub fn backup_into(dir: &Path, path: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stamp = SystemClock.now().strftime("%Y%m%d-%H%M%S");
    let to = dir.join(format!("{stamp}-{name}"));
    if path.exists() {
        fs::copy(path, &to)?;
    }
    let suffix = format!("-{name}");
    let mut copies: Vec<String> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(&suffix))
        .collect();
    copies.sort();
    let drop = copies.len().saturating_sub(KEPT);
    for old in &copies[..drop] {
        let _ = fs::remove_file(dir.join(old));
    }
    Ok(to)
}

/// Written beside the target and moved over it in one step, so the shell never reads half a file.
pub fn replace_file(path: &Path, text: &str) -> io::Result<()> {
    // a config kept in a dotfiles folder is a link: the file it points at is written, and the link stays
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".lum-tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

const TEXT_EXT: [&str; 12] =
    ["json", "conf", "txt", "toml", "ini", "lua", "qml", "css", "scss", "sh", "yaml", "yml"];

/// Every text file in `~/.config/caelestia` (and one folder down), shell.json first.
pub fn config_files(places: &Places) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else { return };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                if depth < 1 {
                    walk(&path, depth + 1, out);
                }
                continue;
            }
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let known = ext.is_empty() || TEXT_EXT.contains(&ext.as_str());
            if known && fs::metadata(&path).is_ok_and(|m| m.len() < 2_000_000) {
                out.push(path);
            }
        }
    }
    let root = config_dir(places);
    let mut out = Vec::new();
    walk(&root, 0, &mut out);
    out.sort_by_key(|p| (p.file_name().is_none_or(|n| n != "shell.json"), p.clone()));
    out
}

/// `showOnHover` as "Show on hover", `max_size` as "Max size".
pub fn nice(key: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = key.replace('_', " ").chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if c.is_uppercase() && i > 0 && chars[i - 1].is_lowercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(*c);
        }
    }
    let mut it = out.chars();
    it.next().map(|f| f.to_uppercase().collect::<String>() + it.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_like_words() {
        assert_eq!(nice("showOnHover"), "Show on hover");
        assert_eq!(nice("max_size"), "Max size");
        assert_eq!(nice("a"), "A");
    }
}
