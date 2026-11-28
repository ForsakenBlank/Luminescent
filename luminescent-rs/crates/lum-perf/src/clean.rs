//! Cleaning up: the folders that are safe to empty, and freeing the file cache (Linux, as root).

use std::path::{Path, PathBuf};

/// (name, folder) that are safe to empty.
pub fn temp_places() -> Vec<(&'static str, PathBuf)> {
    if cfg!(windows) {
        return std::env::var_os("TEMP")
            .map(|t| vec![("Temporary files", PathBuf::from(t))])
            .unwrap_or_default();
    }
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")));
    cache.map(|c| vec![("Thumbnail cache", c.join("thumbnails"))]).unwrap_or_default()
}

/// Bytes in a folder and everything under it. Links are not followed.
pub fn folder_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// Deletes what is in a folder (not the folder itself). Files in use are skipped. (bytes freed, files skipped)
pub fn empty_folder(path: &Path) -> (u64, u64) {
    let (mut freed, mut skipped) = (0, 0);
    let Ok(entries) = std::fs::read_dir(path) else { return (0, 0) };
    for e in entries.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => {
                let (f, s) = empty_folder(&p);
                freed += f;
                skipped += s;
                let _ = std::fs::remove_dir(&p);
            }
            Ok(_) => {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                if std::fs::remove_file(&p).is_ok() {
                    freed += size;
                } else {
                    skipped += 1;
                }
            }
            Err(_) => skipped += 1,
        }
    }
    (freed, skipped)
}

/// Linux: gives the file cache back (the helper syncs first, so nothing is lost).
pub fn drop_caches() -> Result<(), String> {
    crate::root::run(&[crate::root::Write::DropCaches])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_empties_a_folder_but_keeps_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let base = dir.path().join("thumbnails");
        std::fs::create_dir_all(base.join("large")).expect("folders");
        std::fs::write(base.join("a.png"), [0u8; 100]).expect("writes");
        std::fs::write(base.join("large/b.png"), [0u8; 50]).expect("writes");
        assert_eq!(folder_size(&base), 150);
        assert_eq!(empty_folder(&base), (150, 0));
        assert!(base.is_dir());
        assert_eq!(std::fs::read_dir(&base).expect("there").count(), 0);
        assert_eq!(empty_folder(&dir.path().join("missing")), (0, 0));
    }
}
