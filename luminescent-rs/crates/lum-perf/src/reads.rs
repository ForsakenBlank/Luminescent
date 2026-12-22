//! Every reading that can reach a driver goes through [`read`]. With Settings → Performance → Remember what is
//! being read on, its name is written to a small file and synced to the disk before the reading starts. When a driver takes the whole computer down, nothing else survives:
//! the journal and the log lose their last seconds. At the next start [`open`] finds the name still there, and
//! that one reading is skipped until [`retry`].
//!
//! The notes are off by default: they are for finding a driver that freezes a computer, and cost a write to the
//! disk for every reading.
//!
//! It also holds which graphics card readings are wanted at all. They are off until [`configure`] is called.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::json;

const NOTE: &str = "perf-reading.txt";
const SKIP: &str = "perf-skip.json";
/// The note is always this long: writing over the same bytes keeps the file system's own bookkeeping out of it.
const NOTE_LEN: usize = 512;
const READING: &str = "reading: ";
const LAST: &str = "last: ";
const CLOSED: &str = "closed";
const BETWEEN: &str = " | ";
/// How long quitting waits for a reading to end.
const CLOSE_WAIT: Duration = Duration::from_secs(1);

static GPU: AtomicBool = AtomicBool::new(false);
static GPU_APPS: AtomicBool = AtomicBool::new(false);
static NOTING: AtomicBool = AtomicBool::new(false);

/// The readings that are left out. On its own, so a window can ask without waiting for the disk.
static SKIPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static READS: Mutex<Reads> = Mutex::new(Reads::new());
static ENDED: Condvar = Condvar::new();

struct Reads {
    note: Option<File>,
    skip_file: Option<PathBuf>,
    now: Vec<String>,
    last: String,
    closing: bool,
    /// The note names a reading, so it has to be written over even when notes were just switched off.
    noted: bool,
}

impl Reads {
    const fn new() -> Reads {
        Reads {
            note: None,
            skip_file: None,
            now: Vec::new(),
            last: String::new(),
            closing: false,
            noted: false,
        }
    }

    fn write(&mut self, text: &str, sync: bool) {
        let Some(file) = &mut self.note else { return };
        if let Err(e) = put(file, text, sync) {
            tracing::warn!("the note about hardware readings could not be written: {e}");
            self.note = None;
        }
    }

    fn state(&self) -> String {
        if self.now.is_empty() {
            format!("resting\n{LAST}{}\n", self.last)
        } else {
            format!("{READING}{}\n{LAST}{}\n", self.now.join(BETWEEN), self.last)
        }
    }
}

fn put(file: &mut File, text: &str, sync: bool) -> io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    file.write_all(format!("{text:<NOTE_LEN$}").as_bytes())?;
    if sync { file.sync_data() } else { Ok(()) }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the last run left in the note.
#[derive(Debug, PartialEq)]
enum Ended {
    /// It quit as it should, or there was no last run.
    Well,
    /// It stopped with these readings under way.
    Inside(Vec<String>),
    /// It stopped without quitting, but not in a reading. The name is the last one that finished.
    Between(String),
}

fn ended(note: &str) -> Ended {
    let mut lines = note.lines();
    let first = lines.next().unwrap_or("").trim();
    if let Some(names) = first.strip_prefix(READING) {
        return Ended::Inside(names.split(BETWEEN).map(str::to_owned).collect());
    }
    let last = lines.next().and_then(|l| l.strip_prefix(LAST)).unwrap_or("").trim();
    if first == CLOSED || last.is_empty() { Ended::Well } else { Ended::Between(last.to_owned()) }
}

/// Starts the notes in the data folder and gives the readings the last run ended in, which are skipped from now
/// on. Call it once, before anything measures. Without it (tests, `--smoke`) nothing is written.
pub fn open(data: &Path) -> Vec<String> {
    let note = data.join(NOTE);
    let skip_file = data.join(SKIP);
    let mut skip: Vec<String> = lum_core::store::load_json(&skip_file)
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let mut news = Vec::new();
    match ended(&std::fs::read_to_string(&note).unwrap_or_default()) {
        Ended::Well => {}
        Ended::Between(last) => tracing::warn!(
            "the last run was cut off, but not inside a hardware reading; the last one that finished: {last}"
        ),
        Ended::Inside(names) => {
            tracing::error!("the last run ended while reading: {}", names.join(", "));
            news = names;
        }
    }
    for name in &news {
        if !skip.contains(name) {
            skip.push(name.clone());
        }
    }
    // the list has to be safe on the disk before the note that led to it is written over
    if !news.is_empty() {
        save_skip(&skip_file, &skip);
    }
    if !skip.is_empty() {
        tracing::warn!("hardware readings that are skipped: {}", skip.join(", "));
    }
    *lock(&SKIPPED) = skip;
    let mut reads = lock(&READS);
    reads.skip_file = Some(skip_file);
    match new_note(&note, data) {
        Ok(file) => reads.note = Some(file),
        Err(e) => tracing::warn!("could not write {}: {e}", note.display()),
    }
    news
}

fn new_note(path: &Path, folder: &Path) -> io::Result<File> {
    let mut file = OpenOptions::new().create(true).write(true).truncate(true).open(path)?;
    put(&mut file, "resting\n", false)?;
    file.sync_all()?;
    sync_folder(folder)?;
    Ok(file)
}

/// A new name in a folder is only safe once the folder itself is synced (Windows has no such call).
fn sync_folder(folder: &Path) -> io::Result<()> {
    if cfg!(unix) { File::open(folder)?.sync_all() } else { Ok(()) }
}

fn save_skip(path: &Path, skip: &[String]) {
    let saved = lum_core::store::save_text(path, &json!(skip).to_string());
    if let Err(e) = saved {
        tracing::warn!("could not keep the skipped readings: {e}");
    }
    if let Some(folder) = path.parent() {
        let _ = sync_folder(folder);
    }
}

/// Runs one reading with its name on the disk first. `None` when it is skipped or the app is quitting.
pub(crate) fn read<T>(name: &str, job: impl FnOnce() -> T) -> Option<T> {
    if lock(&SKIPPED).iter().any(|s| s == name) {
        return None;
    }
    {
        let mut reads = lock(&READS);
        if reads.closing {
            return None;
        }
        reads.now.push(name.to_owned());
        if NOTING.load(Ordering::Relaxed) {
            let state = reads.state();
            reads.write(&state, true);
            reads.noted = true;
        }
    }
    let _under_way = UnderWay(name);
    Some(job())
}

/// Takes the name off again, also when the reading panics.
struct UnderWay<'a>(&'a str);

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        let mut reads = lock(&READS);
        if let Some(i) = reads.now.iter().position(|n| n == self.0) {
            reads.now.remove(i);
        }
        reads.last = self.0.to_owned();
        if reads.noted {
            // not synced: the next reading or `rest` does that, and a mere crash of the app keeps it anyway
            let state = reads.state();
            reads.write(&state, false);
            reads.noted = NOTING.load(Ordering::Relaxed) || !reads.now.is_empty();
        }
        ENDED.notify_all();
    }
}

/// A round of readings is over: puts "resting" on the disk, so a power cut in the pause blames nothing.
pub(crate) fn rest() {
    let mut reads = lock(&READS);
    if reads.now.is_empty() && NOTING.load(Ordering::Relaxed) {
        let state = reads.state();
        reads.write(&state, true);
    }
}

/// The app is quitting: no new readings, and the note says so once the ones under way have ended. One that
/// hangs stays in the note.
pub fn close() {
    let mut reads = lock(&READS);
    reads.closing = true;
    let (mut reads, _) =
        ENDED.wait_timeout_while(reads, CLOSE_WAIT, |r| !r.now.is_empty()).unwrap_or_else(|e| e.into_inner());
    if reads.now.is_empty() {
        reads.write(&format!("{CLOSED}\n"), true);
    }
}

/// What Settings → Performance says: read the graphics card, each app's share of it, and keep notes.
pub fn configure(gpu: bool, gpu_apps: bool, notes: bool) {
    GPU.store(gpu, Ordering::Relaxed);
    GPU_APPS.store(gpu && gpu_apps, Ordering::Relaxed);
    NOTING.store(notes, Ordering::Relaxed);
}

/// Whether the graphics card may be read.
pub fn gpu() -> bool {
    GPU.load(Ordering::Relaxed)
}

/// Whether each app's share of the graphics card may be read.
pub fn gpu_apps() -> bool {
    GPU_APPS.load(Ordering::Relaxed)
}

/// The readings that are left out because a run ended in them.
pub fn skipped() -> Vec<String> {
    lock(&SKIPPED).clone()
}

/// Reads everything again. Writes a file: call it on a worker thread.
pub fn retry() {
    lock(&SKIPPED).clear();
    let file = lock(&READS).skip_file.clone();
    if let Some(file) = file {
        save_skip(&file, &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_says_how_the_last_run_ended() {
        let mut reads = Reads::new();
        assert_eq!(ended(""), Ended::Well);
        assert_eq!(ended(&reads.state()), Ended::Well, "nothing was read yet");
        reads.last = "processor".into();
        assert_eq!(ended(&reads.state()), Ended::Between("processor".into()));
        reads.now = vec!["NVIDIA load".into()];
        assert_eq!(ended(&reads.state()), Ended::Inside(vec!["NVIDIA load".into()]));
        reads.now.push("processor settings".into());
        let padded = format!("{:<NOTE_LEN$}", reads.state());
        assert_eq!(ended(&padded), Ended::Inside(vec!["NVIDIA load".into(), "processor settings".into()]));
        assert_eq!(ended("closed\n"), Ended::Well);
    }
}
