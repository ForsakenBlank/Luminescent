//! The first start of 2.0 on a 1.9.x setup (DATA_AND_MIGRATION.md, "Moving users to 2.0").
//!
//! 2.0 uses the same data folder as the 1.9.x downloads, so there is nothing to move. What it does before its
//! first write is zip everything into `data/backups/before-2.0-<date>.zip`, then read every JSON file once so
//! anything that can not be read is named in a card instead of quietly becoming defaults. People who ran the
//! Python app from its source folder kept their data there; a fresh data folder can take it over with
//! [`copy_from_source`], as `_first_frozen_run` did for the first start of a downloaded build.
//!
//! Everything here takes the folders it works in, so tests and `--smoke` run on temp copies.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use jiff::civil::{Date, DateTime};
use serde_json::Value;

use crate::backup::{self, BackupError};
use crate::paths::Paths;
use crate::version;

/// The version whose first start makes the safety backup.
pub const FIRST_RUST: &str = "2.0.0";

/// What the first-run checks found, for the log and the "What is new" message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirstRun {
    /// The version the settings say was used last (`general.seen_version`); `None` when there were no settings.
    pub before: Option<String>,
    /// The safety backup and how many files went into it, or why it could not be made.
    pub backup: Option<Result<(PathBuf, usize), String>>,
    /// Files that could not be read, relative to the home folder (`data/notes.json`).
    pub unreadable: Vec<String>,
    /// Nothing was there yet: no settings.json and no data files. The place to offer a source folder.
    pub fresh: bool,
}

impl FirstRun {
    /// This start came from a 1.9.x setup (or one of the Rust app's test builds before 2.0).
    pub fn from_older(&self) -> bool {
        self.backup.is_some()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    #[error("There is no settings.json in {0}, so it is not a Luminescent folder.")]
    NotLuminescent(String),
    #[error("That is this copy's own folder.")]
    SameFolder,
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("{0}")]
    Backup(#[from] BackupError),
}

/// Runs before the app writes anything: the safety backup when the setup comes from before 2.0, and the load
/// check. `today` names the zip.
pub fn first_run(paths: &Paths, today: Date) -> FirstRun {
    let saved = read_settings(&paths.settings_file());
    let fresh = saved.is_none() && !has_data(&paths.data);
    let before = saved.as_ref().map(|s| seen_version(s).to_owned());
    let older = !fresh && before.as_deref().is_none_or(|seen| version::newer(FIRST_RUST, seen));
    let backup = older.then(|| {
        let leave_out = saved.as_ref().map(private_folders).unwrap_or_default();
        safety_backup(paths, today, &leave_out)
    });
    FirstRun { before, backup, unreadable: unreadable(paths), fresh }
}

fn read_settings(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    // a damaged settings.json still means there is a setup to keep
    Some(serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn seen_version(settings: &Value) -> &str {
    settings.pointer("/general/seen_version").and_then(Value::as_str).unwrap_or_default()
}

/// The data folder has something in it besides what any start writes (the lock and the logs).
fn has_data(data: &Path) -> bool {
    let quiet = ["instance.lock", "launcher.log", "crash.log", "starting.json"];
    fs::read_dir(data).into_iter().flatten().flatten().any(|entry| {
        let name = entry.file_name();
        !quiet.iter().any(|q| name == *q)
    })
}

/// The vault and its decrypted copies never go into a backup, even when they sit inside the data folder.
fn private_folders(settings: &Value) -> Vec<PathBuf> {
    ["/vault/storage_path", "/vault/decrypt_output"]
        .iter()
        .filter_map(|key| settings.pointer(key).and_then(Value::as_str))
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn safety_backup(paths: &Paths, today: Date, leave_out: &[PathBuf]) -> Result<(PathBuf, usize), String> {
    let dir = paths.backups_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stem = format!("before-2.0-{}", today.strftime("%Y-%m-%d"));
    let mut zip = dir.join(format!("{stem}.zip"));
    let mut n = 2;
    while zip.exists() {
        zip = dir.join(format!("{stem}-{n}.zip"));
        n += 1;
    }
    match backup::everything(paths, &zip, leave_out) {
        Ok(count) => Ok((zip, count)),
        Err(e) => {
            let _ = fs::remove_file(&zip);
            Err(e.to_string())
        }
    }
}

/// Every JSON file of the setup that does not parse: settings.json, the data folder's own files and the
/// profiles. They are left where they are; the part that owns each one keeps it as `.bad` when it loads it.
pub fn unreadable(paths: &Paths) -> Vec<String> {
    let mut found = Vec::new();
    if !parses(&paths.settings_file()) {
        found.push("settings.json".to_owned());
    }
    for (dir, prefix) in [(paths.data.clone(), "data"), (paths.profiles_dir(), "data/profiles")] {
        let mut names: Vec<String> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.ends_with(".json"))
            .collect();
        names.sort();
        found.extend(
            names.into_iter().filter(|name| !parses(&dir.join(name))).map(|n| format!("{prefix}/{n}")),
        );
    }
    found
}

/// A missing file is fine (the defaults are used); one that is there must be JSON.
fn parses(path: &Path) -> bool {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes).is_ok(),
        Err(e) => e.kind() == io::ErrorKind::NotFound || path.is_dir(),
    }
}

/// The folder a picked path stands for: one with settings.json in it, or the `data` folder inside one.
pub fn source_home(picked: &Path) -> Option<PathBuf> {
    if picked.join("settings.json").is_file() {
        return Some(picked.to_owned());
    }
    let parent = picked.parent()?;
    (picked.file_name()? == "data" && parent.join("settings.json").is_file()).then(|| parent.to_owned())
}

/// Copies settings.json and the data folder from where a source-run Python app kept them (`src`) into this
/// copy's folders, after zipping what is here now into `data/backups/auto-<time>.zip`, as an import does. The
/// app restarts afterwards. Returns how many files came over.
///
/// `_first_frozen_run` copied only `.json` and `.txt` files; this takes every file (theme pictures too) but
/// leaves out the backups, the logs, the lock and the start guard's state, which belong to the other copy.
pub fn copy_from_source(src: &Path, paths: &Paths, now: DateTime) -> Result<usize, MigrateError> {
    let src = source_home(src).ok_or_else(|| MigrateError::NotLuminescent(src.display().to_string()))?;
    if same_folder(&src, &paths.home) {
        return Err(MigrateError::SameFolder);
    }
    fs::create_dir_all(paths.backups_dir())?;
    let auto = paths.backups_dir().join(format!("auto-{}.zip", now.strftime("%Y%m%d-%H%M%S")));
    backup::export(paths, &auto)?;
    let mut count = 0;
    crate::store::write_atomically(&paths.settings_file(), &fs::read(src.join("settings.json"))?)?;
    count += 1;
    copy_tree(&src.join("data"), &paths.data, true, &mut count)?;
    Ok(count)
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn copy_tree(from: &Path, to: &Path, top: bool, count: &mut usize) -> io::Result<()> {
    let entries = match fs::read_dir(from) {
        Ok(read) => read,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    fs::create_dir_all(to)?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let text = name.to_string_lossy();
        let kind = entry.file_type()?;
        if top && (text == "backups" || text == "instance.lock" || text == "starting.json") {
            continue;
        }
        if text.starts_with("launcher.log") || text.starts_with("crash.log") || text.ends_with(".tmp") {
            continue;
        }
        if kind.is_dir() {
            copy_tree(&entry.path(), &to.join(&name), false, count)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), to.join(&name))?;
            *count += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn home(settings: &str) -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::custom(dir.path());
        paths.create_dirs().unwrap();
        if !settings.is_empty() {
            fs::write(paths.settings_file(), settings).unwrap();
        }
        (dir, paths)
    }

    fn day() -> Date {
        jiff::civil::date(2026, 12, 10)
    }

    fn zip_names(path: &Path) -> Vec<String> {
        let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned()).collect()
    }

    #[test]
    fn a_setup_from_1_9_is_zipped_whole_before_anything_is_written() {
        let (_dir, paths) = home(r#"{"general": {"seen_version": "1.9.21"}}"#);
        fs::write(paths.data_file("notes.json"), r#"{"notes": []}"#).unwrap();
        fs::write(paths.data_file("launcher.log"), "old log").unwrap();
        fs::write(paths.data_file("instance.lock"), "").unwrap();
        fs::create_dir_all(paths.data_file("theme-images")).unwrap();
        fs::write(paths.data_file("theme-images/sky.png"), [1, 2, 3]).unwrap();
        fs::create_dir_all(paths.backups_dir()).unwrap();
        fs::write(paths.backups_dir().join("weekly-2026-12-01.zip"), "zip").unwrap();

        let run = first_run(&paths, day());
        assert_eq!(run.before.as_deref(), Some("1.9.21"));
        assert!(run.from_older() && !run.fresh && run.unreadable.is_empty());
        let (zip, count) = run.backup.unwrap().unwrap();
        assert!(zip.ends_with("data/backups/before-2.0-2026-12-10.zip"));
        assert_eq!(count, 4);
        assert_eq!(
            zip_names(&zip),
            ["settings.json", "data/launcher.log", "data/notes.json", "data/theme-images/sky.png"]
        );
        let mut archive = zip::ZipArchive::new(fs::File::open(&zip).unwrap()).unwrap();
        let mut text = String::new();
        archive.by_name("data/notes.json").unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text, r#"{"notes": []}"#);

        // a second first run on the same day (going back to 1.9.21 and coming again) keeps the first zip
        let again = first_run(&paths, day()).backup.unwrap().unwrap().0;
        assert!(again.ends_with("before-2.0-2026-12-10-2.zip"));
    }

    #[test]
    fn a_setup_already_on_2_0_is_left_alone() {
        let (_dir, paths) = home(r#"{"general": {"seen_version": "2.0.0"}}"#);
        let run = first_run(&paths, day());
        assert!(!run.from_older() && !run.fresh);
        assert!(!paths.backups_dir().exists());
    }

    #[test]
    fn settings_without_a_version_count_as_older() {
        let (_dir, paths) = home(r#"{"general": {}}"#);
        assert!(first_run(&paths, day()).from_older());
    }

    #[test]
    fn a_fresh_folder_is_offered_a_source_folder_and_not_backed_up() {
        let (_dir, paths) = home("");
        fs::write(paths.data_file("launcher.log"), "this start").unwrap();
        let run = first_run(&paths, day());
        assert!(run.fresh && !run.from_older() && run.before.is_none());
    }

    #[test]
    fn the_vault_stays_out_even_inside_the_data_folder() {
        let (dir, paths) = home("");
        let vault = paths.data_file("vault");
        let settings = serde_json::json!({"vault": {"storage_path": vault, "decrypt_output": ""}});
        fs::write(paths.settings_file(), settings.to_string()).unwrap();
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join(".salt"), "salt").unwrap();
        fs::write(paths.data_file("dashboard.json"), "{}").unwrap();
        let (zip, _) = first_run(&paths, day()).backup.unwrap().unwrap();
        assert_eq!(zip_names(&zip), ["settings.json", "data/dashboard.json"]);
        drop(dir);
    }

    #[test]
    fn files_that_do_not_parse_are_named_and_left_in_place() {
        let (_dir, paths) = home("{not json");
        fs::write(paths.data_file("themes.json"), "[1, 2").unwrap();
        fs::write(paths.data_file("notes.json"), "{}").unwrap();
        fs::create_dir_all(paths.profiles_dir()).unwrap();
        fs::write(paths.profiles_dir().join("gaming.json"), "").unwrap();
        let run = first_run(&paths, day());
        assert_eq!(run.unreadable, ["settings.json", "data/themes.json", "data/profiles/gaming.json"]);
        assert!(paths.data_file("themes.json").exists());
        // a damaged settings.json is still a setup to keep
        assert!(run.from_older());
    }

    #[test]
    fn every_sample_home_file_loads() {
        let sample = lum_fixtures::path("sample_home");
        let paths = Paths::custom(&sample);
        assert_eq!(unreadable(&paths), Vec::<String>::new());
    }

    #[test]
    fn a_source_folder_is_copied_over_after_a_backup() {
        let src = tempfile::tempdir().unwrap();
        fs::write(src.path().join("settings.json"), r#"{"general": {"seen_version": "1.9.21"}}"#).unwrap();
        let data = src.path().join("data");
        fs::create_dir_all(data.join("backups")).unwrap();
        fs::create_dir_all(data.join("profiles")).unwrap();
        fs::write(data.join("notes.json"), r#"{"notes": [1]}"#).unwrap();
        fs::write(data.join("profiles/gaming.json"), "{}").unwrap();
        fs::write(data.join("backups/weekly.zip"), "z").unwrap();
        fs::write(data.join("launcher.log.1"), "log").unwrap();
        fs::write(data.join("starting.json"), "{}").unwrap();

        let (_dir, paths) = home(r#"{"general": {}}"#);
        let now = jiff::civil::date(2026, 12, 10).at(9, 30, 0, 0);
        // the data folder itself may be picked too
        let count = copy_from_source(&data, &paths, now).unwrap();
        assert_eq!(count, 3);
        assert_eq!(fs::read_to_string(paths.data_file("notes.json")).unwrap(), r#"{"notes": [1]}"#);
        assert!(paths.profiles_dir().join("gaming.json").is_file());
        assert!(!paths.data_file("starting.json").exists() && !paths.data_file("launcher.log.1").exists());
        assert!(paths.backups_dir().join("auto-20261210-093000.zip").is_file());
        assert!(!paths.backups_dir().join("weekly.zip").exists());

        assert!(matches!(copy_from_source(&paths.home, &paths, now), Err(MigrateError::SameFolder)));
        let empty = tempfile::tempdir().unwrap();
        assert!(matches!(copy_from_source(empty.path(), &paths, now), Err(MigrateError::NotLuminescent(_))));
    }
}
