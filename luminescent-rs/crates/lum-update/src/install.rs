use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use crate::net::{Net, NetError};
use crate::release::{ASSET, Release};

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("This release has no {0} to download.")]
    NoAsset(&'static str),
    #[error("The download did not have the program in it.")]
    NotInDownload,
    #[error("{0}")]
    Net(#[from] NetError),
    #[error("{0} came out of the download empty, so nothing was changed.")]
    Empty(String),
    #[error("The download is not what was published (its SHA-256 is different), so nothing was changed.")]
    WrongHash,
    #[error("The download could not be unpacked: {0}")]
    Unpack(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

/// The folder a downloaded build runs from: the one with `Luminescent` (`Luminescent.exe`) in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub dir: PathBuf,
    pub windows: bool,
}

/// What [`install`] left to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    /// The new version is in the program folder now (Linux): start it from [`Program::exe`] and quit.
    Swapped,
    /// Quit, and let this script swap the folders and start the new version (Windows).
    Script(PathBuf),
}

impl Program {
    pub fn at(dir: impl Into<PathBuf>, windows: bool) -> Program {
        Program { dir: dir.into(), windows }
    }

    /// The running program, when it is a downloaded build. Builds from source are named `luminescent` by cargo
    /// and live in `target/`, so they never replace themselves.
    pub fn current() -> Option<Program> {
        let exe = std::env::current_exe().ok()?;
        let program = Program::at(exe.parent()?, cfg!(windows));
        (exe.file_name()? == program.exe_name()).then_some(program)
    }

    pub fn exe_name(&self) -> &'static str {
        if self.windows { "Luminescent.exe" } else { "Luminescent" }
    }

    pub fn exe(&self) -> PathBuf {
        self.dir.join(self.exe_name())
    }

    fn parent(&self) -> PathBuf {
        self.dir.parent().map(Path::to_owned).unwrap_or_else(|| self.dir.clone())
    }

    /// Where a download is unpacked, next to the program folder so the swap is a rename on the same disk.
    pub fn stage(&self) -> PathBuf {
        self.parent().join(".luminescent-update")
    }

    /// Where the old version waits after a swap, until the new one has started.
    pub fn old(&self) -> PathBuf {
        let mut name = self.dir.file_name().map(|n| n.to_os_string()).unwrap_or_default();
        name.push(".old");
        self.parent().join(name)
    }

    /// The folder the program sits in, which an update needs to write to.
    pub fn container(&self) -> PathBuf {
        self.parent()
    }
}

/// How far an update is.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub text: String,
    /// 0 to 1, when the size is known.
    pub done: Option<f32>,
}

/// Downloads a release's archive, checks it against the hash GitHub has for it, unpacks it next to the program folder and
/// swaps it in (Linux) or writes the script that does so once this process `pid` is gone (Windows, into
/// `script_dir`). `progress` gets short texts for a notification. Blocks for as long as the download takes.
pub fn install(
    program: &Program,
    release: &Release,
    net: &dyn Net,
    script_dir: &Path,
    pid: u32,
    progress: &mut dyn FnMut(Step),
) -> Result<Installed, UpdateError> {
    let asset = release.asset.as_str();
    if asset.is_empty() {
        return Err(UpdateError::NoAsset(ASSET));
    }
    let stage = program.stage();
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir_all(&stage)?;
    let zip = program.windows;
    let archive = stage.join(if zip { "Luminescent-windows.zip" } else { "Luminescent-linux.tar.gz" });
    download(net, asset, &archive, progress)?;
    if let Err(e) = check(&archive, &release.sha256) {
        let _ = fs::remove_dir_all(&stage);
        return Err(e);
    }
    progress(Step { text: "Unpacking…".to_owned(), done: Some(1.0) });
    let out = stage.join("new");
    if zip { unzip(&archive, &out) } else { untar(&archive, &out) }.map_err(UpdateError::Unpack)?;
    fs::remove_file(&archive)?;
    let new = out.join("Luminescent");
    if !new.join(program.exe_name()).is_file() {
        let _ = fs::remove_dir_all(&stage);
        return Err(UpdateError::NotInDownload);
    }
    if let Err(e) = settle(&new) {
        let _ = fs::remove_dir_all(&stage);
        return Err(e);
    }
    if program.windows {
        let script = script_dir.join("luminescent-update.bat");
        fs::write(&script, swap_script(program, &stage, &new, pid))?;
        return Ok(Installed::Script(script));
    }
    // a running program's folder can be renamed on Linux, so the swap happens now and the restart starts
    // the new one
    let old = program.old();
    let _ = fs::remove_dir_all(&old);
    fs::rename(&program.dir, &old)?;
    if let Err(e) = fs::rename(&new, &program.dir) {
        let _ = fs::rename(&old, &program.dir);
        return Err(e.into());
    }
    // both renames are done; if they can not be made safe now, the old version is still next to the new one
    if let Err(e) = sync_folder(&program.container()) {
        tracing::warn!("could not sync {}: {e}", program.container().display());
    }
    let _ = fs::remove_dir_all(&stage);
    Ok(Installed::Swapped)
}

fn download(net: &dyn Net, url: &str, to: &Path, progress: &mut dyn FnMut(Step)) -> Result<(), UpdateError> {
    let mut file = BufWriter::new(File::create(to)?);
    let mut shown: Option<u64> = None;
    net.download(url, &mut file, &mut |got, total| {
        // a note every twentieth of the way (or every 10 MB when the size is unknown)
        let (step, text, done) = match total.filter(|t| *t > 0) {
            Some(total) => {
                let pct = got * 100 / total;
                (pct / 5, format!("Downloading… {pct} %"), Some(pct as f32 / 100.0))
            }
            None => (got / 10_000_000, format!("Downloading… {} MB", got / 1_000_000), None),
        };
        if shown != Some(step) {
            shown = Some(step);
            progress(Step { text, done });
        }
    })?;
    file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(())
}

/// Releases from before GitHub kept hashes have none: those are taken as they are.
fn check(archive: &Path, sha256: &str) -> Result<(), UpdateError> {
    use sha2::{Digest, Sha256};
    if sha256.is_empty() {
        return Ok(());
    }
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(archive)?, &mut hasher)?;
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got.eq_ignore_ascii_case(sha256) { Ok(()) } else { Err(UpdateError::WrongHash) }
}

/// Puts the version before an update back in its place. The broken one is deleted.
pub fn roll_back(program: &Program) -> io::Result<()> {
    let (old, broken) = (program.old(), program.stage().with_extension("broken"));
    if !old.join(program.exe_name()).is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "the version before is not there any more"));
    }
    let _ = fs::remove_dir_all(&broken);
    fs::rename(&program.dir, &broken)?;
    if let Err(e) = fs::rename(&old, &program.dir) {
        let _ = fs::rename(&broken, &program.dir);
        return Err(e);
    }
    let _ = fs::remove_dir_all(&broken);
    sync_folder(&program.container())
}

fn unzip(archive: &Path, out: &Path) -> Result<(), String> {
    let mut zip =
        zip::ZipArchive::new(File::open(archive).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    // extract keeps every name inside `out` (no `..` or absolute paths)
    zip.extract(out).map_err(|e| e.to_string())
}

fn untar(archive: &Path, out: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    tar.set_preserve_permissions(true);
    // unpack refuses names that would land outside `out`, as Python's data filter does
    tar.unpack(out).map_err(|e| e.to_string())
}

/// Puts every file of a program folder on the disk, then the folders that name them. Unpacking only fills the
/// system's cache: a power cut after the swap once left a program of 0 bytes. An empty file is refused, because
/// no release has one.
fn settle(dir: &Path) -> Result<(), UpdateError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            settle(&path)?;
        } else if kind.is_file() {
            // Windows only syncs a file that is open for writing
            let file = fs::OpenOptions::new().read(true).write(cfg!(windows)).open(&path)?;
            if file.metadata()?.len() == 0 {
                return Err(UpdateError::Empty(entry.file_name().to_string_lossy().into_owned()));
            }
            file.sync_all()?;
        }
    }
    sync_folder(dir)?;
    Ok(())
}

/// Windows has no call to sync a folder.
fn sync_folder(dir: &Path) -> io::Result<()> {
    if cfg!(unix) { File::open(dir)?.sync_all() } else { Ok(()) }
}

/// Waits for this process to end, swaps the folders (retrying while Windows still holds a file) and starts the
/// new version, which removes the old one once it runs ([`clean_old`]).
fn swap_script(program: &Program, stage: &Path, new: &Path, pid: u32) -> String {
    let here = program.dir.display();
    let old = program.old();
    let old = old.display();
    let stage = stage.display();
    let new = new.display();
    let exe = program.exe();
    let exe = exe.display();
    [
        "@echo off".to_owned(),
        ":wait".to_owned(),
        format!(
            "tasklist /FI \"PID eq {pid}\" 2>nul | find \"{pid}\" >nul && (timeout /t 1 /nobreak >nul & goto wait)"
        ),
        format!("if exist \"{old}\" rmdir /s /q \"{old}\""),
        "set tries=0".to_owned(),
        ":swap".to_owned(),
        format!(
            "move \"{here}\" \"{old}\" >nul 2>&1 || (set /a tries+=1 & timeout /t 1 /nobreak >nul & if %tries% lss 30 goto swap)"
        ),
        format!("move \"{new}\" \"{here}\" >nul 2>&1 || (move \"{old}\" \"{here}\" >nul 2>&1 & goto start)"),
        format!("rmdir /s /q \"{stage}\""),
        ":start".to_owned(),
        format!("start \"\" \"{exe}\""),
        "del \"%~f0\"".to_owned(),
        String::new(),
    ]
    .join("\r\n")
}

/// The version before an update stays next to the new one until that has run for a while; then it calls this.
/// The new one is put on the disk first: versions up to 2.0.4 swapped it in without doing that.
pub fn clean_old(program: &Program) {
    let old = program.old();
    if !old.exists() {
        return;
    }
    let safe = settle(&program.dir).and_then(|()| Ok(sync_folder(&program.container())?));
    if let Err(e) = safe {
        tracing::warn!("kept the old version in {}: {e}", old.display());
        return;
    }
    match fs::remove_dir_all(&old) {
        Ok(()) => tracing::info!("removed the old version in {}", old.display()),
        Err(e) => tracing::warn!("could not remove {}: {e}", old.display()),
    }
}

/// Packs a program folder the way the release workflow does: `Luminescent/...` inside a zip (Windows) or a
/// gzipped tar (Linux). `--smoke` and the tests make their stand-in releases with it.
pub fn pack(folder: &Path, archive: &Path, windows: bool) -> io::Result<()> {
    if windows {
        let mut zip = zip::ZipWriter::new(File::create(archive)?);
        for (name, path) in files_in(folder, "Luminescent")? {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).map_err(io::Error::other)?;
            io::copy(&mut File::open(path)?, &mut zip)?;
        }
        zip.finish().map_err(io::Error::other)?.sync_all()
    } else {
        let gz = flate2::write::GzEncoder::new(File::create(archive)?, flate2::Compression::default());
        let mut tar = tar::Builder::new(gz);
        tar.append_dir_all("Luminescent", folder)?;
        tar.into_inner()?.finish()?.sync_all()
    }
}

fn files_in(dir: &Path, prefix: &str) -> io::Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            out.extend(files_in(&entry.path(), &name)?);
        } else {
            out.push((name, entry.path()));
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{Files, Offline};

    /// A release archive laid out as the release workflow packs it: `Luminescent/<exe>` plus a helper.
    fn archive(dir: &Path, windows: bool, version: &str) -> PathBuf {
        let exe = if windows { "Luminescent.exe" } else { "Luminescent" };
        let folder = dir.join(format!("build-{windows}"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(exe), version).unwrap();
        fs::write(folder.join("luminescent-helper"), version).unwrap();
        #[cfg(unix)]
        for name in [exe, "luminescent-helper"] {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(folder.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = dir.join(if windows { "Luminescent-windows.zip" } else { "Luminescent-linux.tar.gz" });
        pack(&folder, &path, windows).unwrap();
        path
    }

    fn at(url: &str) -> Release {
        Release { asset: url.to_owned(), ..Release::default() }
    }

    #[test]
    fn a_download_with_another_hash_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let program = installed_copy(root.path(), false);
        let downloads = tempfile::tempdir().unwrap();
        let url = "https://dl.invalid/Luminescent-linux.tar.gz";
        let file = archive(downloads.path(), false, "2.0.0");
        let net = Files::default().with(url, file.clone());
        let mut release = Release { sha256: "00".repeat(32), ..at(url) };
        let wrong = install(&program, &release, &net, root.path(), 1, &mut |_| {});
        assert!(matches!(wrong, Err(UpdateError::WrongHash)), "{wrong:?}");
        assert_eq!(fs::read_to_string(program.exe()).unwrap(), "1.9.21", "nothing was changed");
        assert!(!program.stage().exists());
        use sha2::{Digest, Sha256};
        release.sha256 = format!("{:x}", Sha256::digest(fs::read(&file).unwrap()));
        assert_eq!(
            install(&program, &release, &net, root.path(), 1, &mut |_| {}).unwrap(),
            Installed::Swapped
        );
        assert_eq!(fs::read_to_string(program.exe()).unwrap(), "2.0.0");

        roll_back(&program).unwrap();
        assert_eq!(fs::read_to_string(program.exe()).unwrap(), "1.9.21");
        assert!(!program.old().exists());
        assert!(roll_back(&program).is_err(), "only once");
        assert!(program.exe().is_file());
    }

    fn installed_copy(root: &Path, windows: bool) -> Program {
        let program = Program::at(root.join("apps").join("Luminescent"), windows);
        fs::create_dir_all(&program.dir).unwrap();
        fs::write(program.exe(), "1.9.21").unwrap();
        fs::write(program.dir.join("left-from-the-old.txt"), "x").unwrap();
        program
    }

    #[test]
    fn linux_swaps_the_folder_and_keeps_the_old_one_until_the_restart() {
        let root = tempfile::tempdir().unwrap();
        let program = installed_copy(root.path(), false);
        let downloads = tempfile::tempdir().unwrap();
        let url = "https://dl.invalid/Luminescent-linux.tar.gz";
        let net = Files::default().with(url, archive(downloads.path(), false, "2.0.0"));
        let mut said = Vec::new();
        let done = install(&program, &at(url), &net, root.path(), 1, &mut |t| said.push(t)).unwrap();
        assert_eq!(done, Installed::Swapped);
        assert_eq!(fs::read_to_string(program.exe()).unwrap(), "2.0.0");
        assert!(program.dir.join("luminescent-helper").is_file());
        assert!(!program.dir.join("left-from-the-old.txt").exists());
        assert!(program.old().join("left-from-the-old.txt").is_file());
        assert!(!program.stage().exists());
        assert_eq!(said.first().map(|s| s.text.as_str()), Some("Downloading… 100 %"));
        assert_eq!(said.last().map(|s| s.text.as_str()), Some("Unpacking…"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(program.exe()).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111, "the program must stay executable");
        }
        clean_old(&program);
        assert!(!program.old().exists());
    }

    #[test]
    fn windows_leaves_the_swap_to_a_script() {
        let root = tempfile::tempdir().unwrap();
        let program = installed_copy(root.path(), true);
        let downloads = tempfile::tempdir().unwrap();
        let url = "https://dl.invalid/Luminescent-windows.zip";
        let net = Files::default().with(url, archive(downloads.path(), true, "2.0.0"));
        let scripts = tempfile::tempdir().unwrap();
        let done = install(&program, &at(url), &net, scripts.path(), 4242, &mut |_| {}).unwrap();
        let Installed::Script(script) = done else { panic!("expected a script") };
        let text = fs::read_to_string(&script).unwrap();
        assert!(text.contains("PID eq 4242"));
        assert!(text.contains(&format!("start \"\" \"{}\"", program.exe().display())));
        // nothing moves until the script runs
        assert_eq!(fs::read_to_string(program.exe()).unwrap(), "1.9.21");
        assert!(program.stage().join("new").join("Luminescent").join("Luminescent.exe").is_file());
    }

    #[test]
    fn a_download_without_the_program_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let program = installed_copy(root.path(), false);
        let downloads = tempfile::tempdir().unwrap();
        // a Windows zip is not what a Linux copy needs
        let url = "https://dl.invalid/wrong";
        let net = Files::default().with(url, archive(downloads.path(), true, "2.0.0"));
        assert!(install(&program, &at(url), &net, root.path(), 1, &mut |_| {}).is_err());
        assert_eq!(fs::read_to_string(program.exe()).unwrap(), "1.9.21");

        let net = Files::default().with(url, archive(downloads.path(), false, "2.0.0"));
        let windows = Program::at(&program.dir, true);
        assert!(matches!(
            install(&windows, &at(url), &net, root.path(), 1, &mut |_| {}),
            Err(UpdateError::Unpack(_))
        ));
        assert!(matches!(
            install(&program, &at(""), &Offline, root.path(), 1, &mut |_| {}),
            Err(UpdateError::NoAsset(_))
        ));
        assert!(matches!(
            install(&program, &at(url), &Offline, root.path(), 1, &mut |_| {}),
            Err(UpdateError::Net(NetError::Offline))
        ));
        assert_eq!(fs::read_to_string(program.exe()).unwrap(), "1.9.21");
    }

    #[test]
    fn an_empty_program_is_never_swapped_in() {
        let root = tempfile::tempdir().unwrap();
        let program = installed_copy(root.path(), false);
        let downloads = tempfile::tempdir().unwrap();
        let url = "https://dl.invalid/Luminescent-linux.tar.gz";
        let net = Files::default().with(url, archive(downloads.path(), false, ""));
        let done = install(&program, &at(url), &net, root.path(), 1, &mut |_| {});
        assert!(matches!(done, Err(UpdateError::Empty(_))));
        assert_eq!(fs::read_to_string(program.exe()).unwrap(), "1.9.21");
        assert!(!program.stage().exists());
    }

    #[test]
    fn the_old_folder_sits_next_to_the_program() {
        let program = Program::at("/opt/apps/Luminescent", false);
        assert_eq!(program.old(), Path::new("/opt/apps/Luminescent.old"));
        assert_eq!(program.stage(), Path::new("/opt/apps/.luminescent-update"));
        assert_eq!(program.exe(), Path::new("/opt/apps/Luminescent/Luminescent"));
    }
}
