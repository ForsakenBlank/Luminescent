//! The vault's file handling: atomic writes, secure delete and the `_1`, `_2` names for clashes.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::crypto;

/// Temp file + fsync + rename: a crash or power cut never leaves a half-written key, index or blob.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // unique, so two writers never share one
    let tmp = path.with_file_name(format!("{name}.{}.tmp", crypto::random_hex(4)));
    let written = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(data)?;
        f.flush()?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)?;
        sync_folder(path);
        Ok(())
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// The new name itself has to reach the disk too, or a power cut can bring the old file back.
fn sync_folder(file: &Path) {
    #[cfg(unix)]
    if let Some(folder) = file.parent()
        && let Err(e) = File::open(folder).and_then(|f| f.sync_all())
    {
        tracing::debug!("could not flush {}: {e}", folder.display());
    }
    #[cfg(not(unix))]
    let _ = file;
}

fn is_separator(c: char) -> bool {
    c == '/' || c == '\0' || (cfg!(windows) && c == '\\')
}

/// Whether a file or folder can be called this. A `/` would make it a path, and lead out of the folder it is
/// decrypted into.
pub fn is_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(is_separator)
}

/// A name to write a file under; vaults made before names were checked can hold anything.
pub fn safe_name(name: &str) -> String {
    if is_name(name) { name.to_owned() } else { format!("_{}", name.replace(is_separator, "_")) }
}

/// Overwrites a file with random bytes `passes` times, then removes it. A file that is already gone is fine; a
/// file that can not be overwritten is still removed if it can be.
pub fn secure_delete(path: &Path, passes: u32) {
    match overwrite(path, passes) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => tracing::warn!("could not overwrite {} before deleting it: {e}", path.display()),
        Ok(()) => {}
    }
    if let Err(e) = fs::remove_file(path)
        && e.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!("could not delete {}: {e}", path.display());
    }
}

fn overwrite(path: &Path, passes: u32) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    // writing through a link, or into a file that has a second name, would destroy something that stays
    if !meta.is_file() || has_other_names(&meta) {
        return Ok(());
    }
    let size = meta.len();
    if size == 0 {
        return Ok(());
    }
    let mut f = OpenOptions::new().write(true).open(path)?;
    let mut chunk = vec![0u8; 1 << 20];
    for _ in 0..passes.max(1) {
        f.seek(SeekFrom::Start(0))?;
        let mut remaining = size;
        while remaining > 0 {
            let n = remaining.min(chunk.len() as u64) as usize;
            getrandom::fill(&mut chunk[..n]).map_err(io::Error::other)?;
            f.write_all(&chunk[..n])?;
            remaining -= n as u64;
        }
        f.flush()?;
        f.sync_all()?;
    }
    Ok(())
}

#[cfg(unix)]
fn has_other_names(meta: &fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(meta) > 1
}

#[cfg(not(unix))]
fn has_other_names(_meta: &fs::Metadata) -> bool {
    false
}

/// Writes a decrypted copy that only its owner can read. Fails when something is there already.
pub fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options.open(path)?;
    f.write_all(data)?;
    f.flush()
}

/// Makes `path` and the folders above it that are missing, for their owner only. Gives back the new ones, the
/// outermost first.
pub fn make_private_dirs(path: &Path) -> io::Result<Vec<PathBuf>> {
    let missing: Vec<&Path> = path.ancestors().take_while(|p| !p.exists()).collect();
    let mut made = Vec::new();
    for dir in missing.into_iter().rev().filter(|p| !p.as_os_str().is_empty()) {
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
        made.push(dir.to_path_buf());
    }
    Ok(made)
}

/// `os.path.splitext`: the extension starts at the last dot, unless only dots come before it (`.hidden`).
pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if name[..i].chars().any(|c| c != '.') => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// `name`, or `name_1`, `name_2`... before the extension, whichever is not taken yet.
pub fn unique_name<'a>(name: &str, taken: impl Fn(&str) -> bool + 'a) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let (stem, ext) = split_ext(name);
    (1..).map(|i| format!("{stem}_{i}{ext}")).find(|n| !taken(n)).expect("some number is free")
}

/// A path that does not exist yet, numbered like [`unique_name`] (pathlib's stem and suffix: `a.` has no suffix).
pub fn unique_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = match split_ext(&name) {
        (_, ".") => (name.as_str(), ""),
        parts => parts,
    };
    (1..)
        .map(|i| path.with_file_name(format!("{stem}_{i}{ext}")))
        .find(|p| !p.exists())
        .expect("some number is free")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_names_match_python() {
        let cases = lum_fixtures::read_json("vault_cases.json");
        for case in cases["primitives"]["unique_name"].as_array().expect("cases") {
            let taken: Vec<&str> =
                case["existing"].as_array().expect("existing").iter().filter_map(|v| v.as_str()).collect();
            let name = case["name"].as_str().expect("name");
            assert_eq!(unique_name(name, |n| taken.contains(&n)), case["result"].as_str().expect("result"));
        }
        assert_eq!(split_ext("a.b.c"), ("a.b", ".c"));
        assert_eq!(split_ext("..a"), ("..a", ""));
    }

    #[test]
    fn names_never_lead_out_of_a_folder() {
        assert!(is_name("a.b") && is_name("..a") && is_name("ä ö"));
        for bad in ["", ".", "..", "a/b", "../x", "a\0"] {
            assert!(!is_name(bad), "{bad:?}");
            assert!(is_name(&safe_name(bad)), "{bad:?}");
        }
        assert_eq!(safe_name("../x"), "_.._x");
    }

    #[test]
    fn paths_and_deletes() {
        let dir = tempfile::tempdir().expect("temp dir");
        let p = dir.path().join("a.txt");
        assert_eq!(unique_path(&p), p);
        write_atomic(&p, b"hello").expect("written");
        assert_eq!(fs::read(&p).expect("read"), b"hello");
        assert_eq!(unique_path(&p), dir.path().join("a_1.txt"));
        assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 1, "no temp file left behind");
        secure_delete(&p, 3);
        assert!(!p.exists());
        secure_delete(&p, 3);
    }
}
