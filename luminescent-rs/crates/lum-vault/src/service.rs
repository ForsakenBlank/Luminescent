//! The "vault" thread: owns the [`VaultStore`] and does everything slow with it (480 000 PBKDF2 rounds per
//! password, encrypting and decrypting files, thumbnails), one job at a time, so the UI thread never waits on
//! the vault. The UI reads a [`Snapshot`] behind a mutex and takes the [`Event`]s that answer its jobs; the
//! thread wakes it only when one of those changed.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender, TryRecvError};
use zeroize::Zeroizing;

use crate::store::{Fact, Index, Mode, VaultStore};
use crate::thumbs::{self, Look, Thumb};

pub type Secret = Zeroizing<String>;
pub type Path = Vec<String>;

/// A file as the window shows it.
#[derive(Debug, PartialEq)]
pub struct View {
    pub at: Path,
    pub name: String,
    pub what: Look,
}

/// What the vault window asks of the vault thread.
#[derive(Debug)]
pub enum Job {
    Create {
        password: Secret,
        decoy: Option<Secret>,
    },
    Unlock(Secret),
    Recover(Secret),
    SetPassword(Secret),
    /// `None` removes the decoy.
    SetDecoy(Option<Secret>),
    NewRecoveryKey,
    Add {
        paths: Vec<PathBuf>,
        at: Path,
        move_them: bool,
    },
    Decrypt {
        at: Path,
        names: Vec<String>,
        temp: bool,
    },
    DecryptFolder {
        at: Path,
        name: String,
        temp: bool,
    },
    /// Decrypt to a temporary copy and open it.
    Open {
        at: Path,
        name: String,
    },
    Reencrypt {
        at: Path,
        names: Vec<String>,
    },
    Delete {
        at: Path,
        names: Vec<String>,
    },
    Unpack {
        at: Path,
        name: String,
    },
    NewFolder {
        at: Path,
        name: String,
    },
    Rename {
        at: Path,
        name: String,
        new_name: String,
    },
    Move {
        from: Path,
        name: String,
        to: Path,
    },
    /// Look at a picture or a text in the window. Nothing is written to the disk.
    View {
        at: Path,
        name: String,
    },
    /// Thumbnails for these pictures in that folder; replaces any still waiting.
    Thumbs {
        at: Path,
        names: Vec<String>,
    },
    /// Look for files the index has lost.
    Check,
    /// Wipe the copy of a recovery key in the output folder.
    DeleteRecoveryCopy,
    Lock,
}

/// The answers the window acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `saved_to`: the copy of the key written to the output folder, empty when there is none.
    Created {
        recovery_key: String,
        saved_to: String,
    },
    /// `upgraded` is the recovery key a pre-rewrite vault was given while it was moved over, and its copy.
    Unlocked {
        mode: Mode,
        upgraded: Option<(String, String)>,
    },
    WrongPassword,
    Recovered,
    RecoveryRefused,
    PasswordChanged,
    DecoySet,
    DecoyRemoved,
    /// A new one, and its copy, as for [`Event::Created`].
    RecoveryKey {
        key: String,
        saved_to: String,
    },
    /// A long job finished; what follows it (opening the output folder) is up to the window.
    Done(Finished),
    Opened(PathBuf),
    /// What [`Job::View`] asked for.
    Viewed(Arc<View>),
    /// Something was wrong when the vault opened.
    Warning(String),
    /// How many lost files came back.
    Checked(usize),
    Failed(String),
    Locked,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Finished {
    /// `left_alone`: links and the like that were not followed.
    Added {
        left_alone: usize,
    },
    Decrypted {
        folder: PathBuf,
        temp: bool,
    },
    Reencrypted,
    Deleted,
    Changed,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// The thread has looked at the folder: the fields below are known.
    pub ready: bool,
    /// Why the vault folder can not be written to, when it can not.
    pub not_writable: Option<String>,
    pub exists: bool,
    pub old_format: bool,
    /// Parts of a vault without its key file: nothing to unlock, and nothing to write a new vault over.
    pub parts_left: bool,
    /// Temporary decrypted copies on the disk now.
    pub temp_copies: usize,
    pub mode: Option<Mode>,
    pub index: Index,
    pub has_decoy: bool,
    pub has_recovery: bool,
    /// A recovery key lies in the output folder for anyone to read. Only the real vault says so.
    pub recovery_copy: Option<PathBuf>,
    /// The running job's label and how far it is, 0 to 100.
    pub busy: Option<(String, u8)>,
    /// Thumbnails by blob name, in memory only and gone when the vault locks.
    pub thumbs: HashMap<String, Arc<Thumb>>,
    /// Size and date of the files, by blob name.
    pub facts: Arc<HashMap<String, Fact>>,
    pub out: PathBuf,
    /// Goes up each time the index changes, so the window knows to look again.
    pub revision: u64,
}

pub struct Vault {
    tx: Sender<Job>,
    snapshot: Arc<Mutex<Snapshot>>,
    events: Arc<Mutex<Vec<Event>>>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Vault")
    }
}

impl Vault {
    /// `changed` runs on the vault thread each time the snapshot changes or an event comes.
    pub fn start(store: VaultStore, changed: Box<dyn Fn() + Send>) -> std::io::Result<Vault> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let worker = Worker {
            store,
            rx,
            snapshot: snapshot.clone(),
            events: events.clone(),
            changed,
            thumbs_due: VecDeque::new(),
            thumbs_at: Vec::new(),
        };
        let thread = std::thread::Builder::new().name("vault".into()).spawn(move || worker.run())?;
        Ok(Vault { tx, snapshot, events, thread: Some(thread) })
    }

    pub fn send(&self, job: Job) {
        let _ = self.tx.send(job);
    }

    pub fn snapshot(&self) -> MutexGuard<'_, Snapshot> {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Locks after the jobs already sent and waits for the thread to end: the launcher quitting lets a running
    /// operation finish first, as the Python app's `wait_and_close` does.
    pub fn finish(mut self) {
        self.close();
    }

    fn close(&mut self) {
        let _ = self.tx.send(Job::Lock);
        let (tx, _) = crossbeam_channel::bounded(0);
        // dropping the only sender ends the thread's wait once the queue is empty
        drop(std::mem::replace(&mut self.tx, tx));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        self.close();
    }
}

struct Worker {
    store: VaultStore,
    rx: Receiver<Job>,
    snapshot: Arc<Mutex<Snapshot>>,
    events: Arc<Mutex<Vec<Event>>>,
    changed: Box<dyn Fn() + Send>,
    thumbs_due: VecDeque<String>,
    thumbs_at: Path,
}

impl Worker {
    fn run(mut self) {
        let not_writable = self.store.check_writable().err().map(|e| e.to_string());
        self.snapshot().not_writable = not_writable;
        self.publish(false);
        loop {
            // pictures wait behind every job: a click never queues behind a folder of thumbnails
            let job = if self.thumbs_due.is_empty() {
                match self.rx.recv() {
                    Ok(job) => job,
                    Err(_) => break,
                }
            } else {
                match self.rx.try_recv() {
                    Ok(job) => job,
                    Err(TryRecvError::Empty) => {
                        self.next_thumb();
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => break,
                }
            };
            self.handle(job);
        }
        self.store.lock();
    }

    fn snapshot(&self) -> MutexGuard<'_, Snapshot> {
        self.snapshot.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Copies the store's state into the snapshot; `index_changed` makes the window look again.
    fn publish(&mut self, index_changed: bool) {
        let mode = self.store.mode();
        let index = self.store.index().clone();
        let (has_decoy, has_recovery) = (self.store.has_decoy(), self.store.has_recovery());
        let (exists, old_format) = (self.store.exists(), self.store.is_old_format());
        let (parts_left, temp_copies) = (self.store.has_parts_left(), self.store.temp_count());
        let recovery_copy = if mode == Some(Mode::Real) { self.store.recovery_copy() } else { None };
        let out = self.store.out().to_path_buf();
        let facts = (index_changed && mode.is_some()).then(|| Arc::new(self.store.facts()));
        let mut snap = self.snapshot();
        snap.ready = true;
        snap.exists = exists;
        snap.old_format = old_format;
        snap.parts_left = parts_left;
        snap.temp_copies = temp_copies;
        snap.mode = mode;
        snap.index = index;
        snap.has_decoy = has_decoy;
        snap.has_recovery = has_recovery;
        snap.recovery_copy = recovery_copy;
        snap.out = out;
        if mode.is_none() {
            snap.thumbs.clear();
            snap.facts = Arc::default();
        }
        if let Some(facts) = facts {
            snap.facts = facts;
        }
        if index_changed {
            snap.revision += 1;
        }
        drop(snap);
        (self.changed)();
    }

    fn event(&self, event: Event) {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).push(event);
        (self.changed)();
    }

    fn set_busy(&self, busy: Option<(String, u8)>) {
        let mut snap = self.snapshot();
        if snap.busy != busy {
            snap.busy = busy;
            drop(snap);
            (self.changed)();
        }
    }

    fn handle(&mut self, job: Job) {
        let label = match &job {
            Job::Create { .. } => "Creating the vault…",
            Job::Unlock(_) | Job::Recover(_) => "Unlocking…",
            Job::Add { .. } => "Encrypting…",
            Job::Decrypt { .. } | Job::DecryptFolder { .. } | Job::Open { .. } | Job::View { .. } => {
                "Decrypting…"
            }
            Job::Reencrypt { .. } => "Re-encrypting…",
            Job::Delete { .. } => "Deleting…",
            Job::Check => "Checking the vault…",
            Job::SetPassword(_) | Job::SetDecoy(_) => "Saving the password…",
            _ => "",
        };
        let label = match &job {
            Job::DecryptFolder { name, .. } => format!("Decrypting {name}…"),
            _ => label.to_owned(),
        };
        if !label.is_empty() {
            self.set_busy(Some((label.clone(), 0)));
        }
        let result = self.run_job(job, &label);
        self.set_busy(None);
        // before the event: whoever hears "locked" and looks must not find the vault still open
        self.publish(true);
        if let Some(warning) = self.store.warning.take() {
            self.event(Event::Warning(warning));
        }
        match result {
            Ok(Some(event)) => self.event(event),
            Ok(None) => {}
            Err(e) => {
                tracing::error!("vault operation failed: {e}");
                self.event(Event::Failed(e.to_string()));
            }
        }
    }

    fn run_job(&mut self, job: Job, label: &str) -> Result<Option<Event>, crate::VaultError> {
        let snapshot = self.snapshot.clone();
        let changed = &self.changed;
        let mut progress = |p: u8| {
            let mut snap = snapshot.lock().unwrap_or_else(|e| e.into_inner());
            if snap.busy.as_ref().is_some_and(|(_, at)| *at != p) {
                snap.busy = Some((label.to_owned(), p));
                drop(snap);
                changed();
            }
        };
        let store = &mut self.store;
        let event = match job {
            Job::Create { password, decoy } => {
                let recovery_key = store.create(&password, decoy.as_deref().map(String::as_str))?;
                let saved_to = store.renew_recovery_copy(&recovery_key);
                Some(Event::Created { recovery_key, saved_to })
            }
            Job::Unlock(password) => match store.unlock(&password)? {
                Some(mode) => {
                    let upgraded = store.pending_recovery_key.take().map(|key| {
                        let saved_to = store.renew_recovery_copy(&key);
                        (key, saved_to)
                    });
                    Some(Event::Unlocked { mode, upgraded })
                }
                None => Some(Event::WrongPassword),
            },
            Job::Recover(key) => Some(if store.unlock_with_recovery(&key)? {
                Event::Recovered
            } else {
                Event::RecoveryRefused
            }),
            Job::SetPassword(password) => {
                store.set_password(&password)?;
                Some(Event::PasswordChanged)
            }
            Job::SetDecoy(password) => {
                let removing = password.is_none();
                store.set_decoy_password(password.as_deref().map(String::as_str))?;
                Some(if removing { Event::DecoyRemoved } else { Event::DecoySet })
            }
            Job::NewRecoveryKey => {
                let key = store.regenerate_recovery_key()?;
                let saved_to = store.renew_recovery_copy(&key);
                Some(Event::RecoveryKey { key, saved_to })
            }
            Job::DeleteRecoveryCopy => {
                store.delete_recovery_copy();
                None
            }
            Job::Add { paths, at, move_them } => {
                store.add_files(&paths, &at, move_them, &mut progress)?;
                Some(Event::Done(Finished::Added { left_alone: store.skipped }))
            }
            Job::Decrypt { at, names, temp } => {
                store.decrypt_files(&at, &names, temp, &mut progress)?;
                Some(Event::Done(Finished::Decrypted { folder: store.out().to_path_buf(), temp }))
            }
            Job::DecryptFolder { at, name, temp } => {
                let folder = store.decrypt_folder(&at, &name, temp, &mut progress)?;
                Some(Event::Done(Finished::Decrypted { folder, temp }))
            }
            Job::Open { at, name } => Some(Event::Opened(store.decrypt_file(&at, &name, true, None)?)),
            Job::Reencrypt { at, names } => {
                let written = store.reencrypt_all(&at, &names, &mut progress)?;
                // the picture may be another one now
                let mut snap = snapshot.lock().unwrap_or_else(|e| e.into_inner());
                snap.thumbs.retain(|blob, _| !written.contains(blob));
                Some(Event::Done(Finished::Reencrypted))
            }
            Job::Delete { at, names } => {
                store.delete(&at, &names, &mut progress)?;
                Some(Event::Done(Finished::Deleted))
            }
            Job::Unpack { at, name } => {
                store.unpack_folder(&at, &name)?;
                Some(Event::Done(Finished::Changed))
            }
            Job::NewFolder { at, name } => {
                store.new_folder(&at, &name)?;
                Some(Event::Done(Finished::Changed))
            }
            Job::Rename { at, name, new_name } => {
                store.rename(&at, &name, &new_name)?;
                Some(Event::Done(Finished::Changed))
            }
            Job::Move { from, name, to } => {
                store.move_item(&from, &name, &to)?;
                Some(Event::Done(Finished::Changed))
            }
            Job::View { at, name } => {
                let what = thumbs::look(store.read_bytes(&at, &name)?);
                Some(Event::Viewed(Arc::new(View { at, name, what })))
            }
            Job::Thumbs { at, names } => {
                let have = self.snapshot().thumbs.keys().cloned().collect::<Vec<_>>();
                let index = self.store.index();
                let folder = index.node(&at).ok();
                self.thumbs_due = names
                    .into_iter()
                    .filter(|n| {
                        folder
                            .and_then(|f| f.get(n))
                            .and_then(|v| v.as_str())
                            .is_some_and(|b| !have.iter().any(|h| h == b))
                    })
                    .collect();
                self.thumbs_at = at;
                None
            }
            Job::Check => Some(Event::Checked(store.recover_lost(&mut progress)?)),
            Job::Lock => {
                self.thumbs_due.clear();
                self.store.lock();
                Some(Event::Locked)
            }
        };
        Ok(event)
    }

    fn next_thumb(&mut self) {
        let Some(name) = self.thumbs_due.pop_front() else { return };
        let Ok(Some(blob)) = self
            .store
            .index()
            .node(&self.thumbs_at)
            .map(|f| f.get(&name).and_then(|v| v.as_str()).map(str::to_owned))
        else {
            return;
        };
        let Ok(bytes) = self.store.read_bytes(&self.thumbs_at, &name) else { return };
        if let Some(thumb) = thumbs::make(&bytes) {
            self.snapshot().thumbs.insert(blob, Arc::new(thumb));
            (self.changed)();
        }
    }
}
