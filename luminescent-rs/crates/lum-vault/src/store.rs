//! The vault folder, as `modules/vault_store.py` lays it out:
//!
//! ```text
//! .salt      random salt for PBKDF2
//! .master    file key wrapped with the real password's derived key
//! .dmaster   decoy file key wrapped with the decoy password's derived key (optional)
//! .recovery  file key wrapped with the recovery key
//! .meta      real index   (JSON, encrypted with the real file key)
//! .dmeta     decoy index  (JSON, encrypted with the decoy file key)
//! <hex>      encrypted file blobs, nonce + AES-GCM ciphertext
//! ```
//!
//! `.meta.bak` and `.dmeta.bak` are second copies of the indexes (the Python app does not look at them).
//!
//! Real and decoy vaults are completely independent: the old Python version shared one index file between them,
//! so opening the decoy and adding a file silently destroyed the real index.
//!
//! The index is `{"tree": {name: "<blob hex>" | {subfolder...}}, "perm": {"a/b/name": "/decrypted/copy"}}`.
//! Pre-rewrite vaults (`.hash` / `.dhash` and a password-derived file key) are moved over in place the first
//! time they are unlocked.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use lum_core::pyjson::{self, Style};
use serde_json::{Map, Value};

use crate::VaultError;
use crate::crypto::{self, Key};
use crate::files::{
    is_name, make_private_dirs, safe_name, secure_delete, unique_name, unique_path, write_atomic,
    write_private,
};

const AAD_MASTER: &[u8] = b"master";
const AAD_DECOY: &[u8] = b"dmaster";
const AAD_RECOVERY: &[u8] = b"recovery";
const AAD_INDEX: &[u8] = b"index";
const RECOVERY_COPY_START: &str = "GHOST VAULT RECOVERY KEY\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Real,
    Decoy,
}

/// A folder of the index: names to blob names (files) or to more folders.
pub type Folder = Map<String, Value>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Index {
    pub tree: Folder,
    /// Kept decrypted copies: `a/b/name` to the copy's path.
    pub perm: Map<String, Value>,
}

impl Index {
    fn to_json(&self) -> String {
        let mut v = Map::new();
        v.insert("tree".into(), Value::Object(self.tree.clone()));
        v.insert("perm".into(), Value::Object(self.perm.clone()));
        // as Python's json.dumps writes it, so the two apps' indexes look alike
        pyjson::to_string(&Value::Object(v), Style::COMPACT)
    }

    pub fn node(&self, path: &[String]) -> Result<&Folder, VaultError> {
        let mut node = &self.tree;
        for part in path {
            node = match node.get(part) {
                Some(Value::Object(sub)) => sub,
                Some(_) => return Err(VaultError::NotAFolder(part.clone())),
                None => return Err(VaultError::Missing(part.clone())),
            };
        }
        Ok(node)
    }

    fn node_mut(&mut self, path: &[String]) -> Result<&mut Folder, VaultError> {
        let mut node = &mut self.tree;
        for part in path {
            node = match node.get_mut(part) {
                Some(Value::Object(sub)) => sub,
                Some(_) => return Err(VaultError::NotAFolder(part.clone())),
                None => return Err(VaultError::Missing(part.clone())),
            };
        }
        Ok(node)
    }

    pub fn perm_copy(&self, path: &[String], name: &str) -> Option<PathBuf> {
        let p = self.perm.get(&perm_key(path, name))?.as_str().filter(|p| !p.is_empty())?;
        let p = PathBuf::from(p);
        p.exists().then_some(p)
    }

    /// Every file at `name`, or in it when it is a folder: its folder and its name.
    pub fn files_under(&self, path: &[String], name: &str) -> Vec<(Vec<String>, String)> {
        match self.node(path).ok().and_then(|n| n.get(name)) {
            Some(Value::Object(sub)) => {
                let mut inner = path.to_vec();
                inner.push(name.to_owned());
                sub.keys().flat_map(|k| self.files_under(&inner, k)).collect()
            }
            Some(Value::String(_)) => vec![(path.to_vec(), name.to_owned())],
            _ => Vec::new(),
        }
    }

    /// The files at or in `name` that have a kept decrypted copy.
    pub fn kept_under(&self, path: &[String], name: &str) -> Vec<(Vec<String>, String)> {
        if self.perm.is_empty() {
            return Vec::new();
        }
        let mut files = self.files_under(path, name);
        files.retain(|(p, n)| self.perm_copy(p, n).is_some());
        files
    }

    /// `(folder path, name, is a folder)` for every name in the vault that contains `query`, at most `limit`.
    pub fn find(&self, query: &str, limit: usize) -> Vec<(Vec<String>, String, bool)> {
        fn walk(
            node: &Folder,
            path: &[String],
            q: &str,
            limit: usize,
            out: &mut Vec<(Vec<String>, String, bool)>,
        ) {
            let mut items: Vec<_> = node.iter().collect();
            items.sort_by_key(|(name, _)| name.to_lowercase());
            for (name, val) in items {
                if out.len() >= limit {
                    return;
                }
                if name.to_lowercase().contains(q) {
                    out.push((path.to_vec(), name.clone(), val.is_object()));
                }
                if let Value::Object(sub) = val {
                    let mut deeper = path.to_vec();
                    deeper.push(name.clone());
                    walk(sub, &deeper, q, limit, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.tree, &[], &query.trim().to_lowercase(), limit, &mut out);
        out
    }

    /// Where the file kept in `blob` is, as its path with its name last.
    fn path_of(&self, blob: &str) -> Option<Vec<String>> {
        fn walk(node: &Folder, blob: &str) -> Option<Vec<String>> {
            node.iter().find_map(|(name, val)| match val {
                Value::String(b) if b == blob => Some(vec![name.clone()]),
                Value::Object(sub) => walk(sub, blob).map(|mut path| {
                    path.insert(0, name.clone());
                    path
                }),
                _ => None,
            })
        }
        walk(&self.tree, blob)
    }

    fn rekey_perm(&mut self, old_prefix: &str, new_prefix: &str) {
        let keys: Vec<String> = self
            .perm
            .keys()
            .filter(|k| *k == old_prefix || k.starts_with(&format!("{old_prefix}/")))
            .cloned()
            .collect();
        for k in keys {
            if let Some(v) = self.perm.remove(&k) {
                self.perm.insert(format!("{new_prefix}{}", &k[old_prefix.len()..]), v);
            }
        }
    }
}

pub fn perm_key(path: &[String], name: &str) -> String {
    let mut parts: Vec<&str> = path.iter().map(String::as_str).collect();
    parts.push(name);
    parts.join("/")
}

/// How far an operation has got, 0 to 100.
pub type Progress<'a> = &'a mut dyn FnMut(u8);

fn percent(done: usize, of: usize) -> u8 {
    (done * 100 / of.max(1)) as u8
}

/// How far an operation on files has got, by their size: one film among a hundred notes is most of the work.
struct Work<'a> {
    done: u64,
    of: u64,
    progress: Progress<'a>,
}

impl Work<'_> {
    fn add(&mut self, bytes: u64) {
        self.done += bytes;
        (self.progress)((self.done * 100 / self.of.max(1)).min(100) as u8);
    }
}

/// The size of a file, or of everything in a folder; links count as nothing, as they are left alone.
fn size_on_disk(path: &Path) -> u64 {
    match fs::symlink_metadata(path) {
        // empty files are work as well
        Ok(meta) if meta.is_file() => meta.len() + 1,
        Ok(meta) if meta.is_dir() => {
            let inside = fs::read_dir(path).into_iter().flatten().filter_map(Result::ok);
            inside.map(|e| size_on_disk(&e.path())).sum()
        }
        _ => 0,
    }
}

/// What the vault folder says about a file without opening it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fact {
    pub size: u64,
    /// When it was put in or last changed, in seconds since 1970.
    pub at: i64,
}

/// A decrypted copy that goes when the vault locks.
#[derive(Debug, Clone, PartialEq)]
struct TempCopy {
    file: PathBuf,
    /// The blob it came from, and what was in it: a copy you edited is not what was written any more.
    blob: String,
    hash: String,
}

impl TempCopy {
    fn is_changed(&self) -> bool {
        read_plain(&self.file).is_ok_and(|data| !data.is_empty() && hash(&data) != self.hash)
    }
}

/// The copies on the disk now, written down before each is made: a crash or a power cut would leave them there for
/// ever otherwise.
#[derive(Debug, Default)]
struct Journal(Option<PathBuf>);

impl Journal {
    fn read(&self) -> Vec<TempCopy> {
        let Some(text) = self.0.as_ref().and_then(|p| fs::read_to_string(p).ok()) else { return Vec::new() };
        let list: Value = serde_json::from_str(&text).unwrap_or_default();
        let one = |v: &Value| {
            let text = |k: &str| v[k].as_str().map(str::to_owned);
            Some(TempCopy { file: text("file")?.into(), blob: text("blob")?, hash: text("hash")? })
        };
        list.as_array().into_iter().flatten().filter_map(one).collect()
    }

    fn write(&self, copies: &[TempCopy]) -> std::io::Result<()> {
        let Some(path) = &self.0 else { return Ok(()) };
        if copies.is_empty() {
            return match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let list: Vec<Value> = copies
            .iter()
            .map(|c| serde_json::json!({"file": c.file.to_string_lossy(), "blob": c.blob, "hash": c.hash}))
            .collect();
        write_atomic(path, Value::Array(list).to_string().as_bytes())
    }
}

/// Wipes the temporary copies a run that crashed left behind. One that was edited stays until its vault is
/// unlocked, which takes the edits back in: they exist nowhere else.
pub fn wipe_left_behind(journal: &Path, passes: u32) {
    let journal = Journal(Some(journal.to_path_buf()));
    let copies = journal.read();
    if copies.is_empty() {
        return;
    }
    let (edited, same): (Vec<_>, Vec<_>) = copies.into_iter().partition(TempCopy::is_changed);
    for copy in &same {
        secure_delete(&copy.file, passes);
    }
    tracing::info!("wiped {} decrypted copies of the last run, {} were edited", same.len(), edited.len());
    if let Err(e) = journal.write(&edited) {
        tracing::warn!("could not update the list of decrypted copies: {e}");
    }
}

fn hash(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    crypto::hex(&Sha256::digest(data))
}

/// A decrypted copy's contents; never through a link someone put in its place.
fn read_plain(path: &Path) -> std::io::Result<zeroize::Zeroizing<Vec<u8>>> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    fs::read(path).map(zeroize::Zeroizing::new)
}

pub struct VaultStore {
    folder: PathBuf,
    out: PathBuf,
    passes: u32,
    key: Option<Key>,
    mode: Option<Mode>,
    index: Index,
    temp_files: Vec<TempCopy>,
    /// Folders made for temporary copies, the outermost first.
    temp_dirs: Vec<PathBuf>,
    journal: Journal,
    /// Edits made in a temporary copy go back into the vault when it locks (`vault.save_edits_on_lock`).
    pub save_edits: bool,
    /// A new recovery key is written to the output folder as well (`vault.save_recovery_copy`).
    pub save_recovery_copy: bool,
    /// Links and other things that are neither file nor folder, left alone by the last [`VaultStore::add_files`].
    pub skipped: usize,
    /// What was wrong with the index when the vault was unlocked, to be said once.
    pub warning: Option<String>,
    /// Set when unlocking a pre-rewrite vault made it a recovery key: show it once.
    pub pending_recovery_key: Option<String>,
}

impl std::fmt::Debug for VaultStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultStore")
            .field("folder", &self.folder)
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

impl VaultStore {
    pub fn new(
        folder: impl Into<PathBuf>,
        decrypt_out: impl Into<PathBuf>,
        delete_passes: u32,
    ) -> VaultStore {
        VaultStore {
            folder: folder.into(),
            out: decrypt_out.into(),
            passes: delete_passes,
            key: None,
            mode: None,
            index: Index::default(),
            temp_files: Vec::new(),
            temp_dirs: Vec::new(),
            journal: Journal::default(),
            save_edits: true,
            save_recovery_copy: false,
            skipped: 0,
            warning: None,
            pending_recovery_key: None,
        }
    }

    /// Where the list of decrypted copies is kept, for [`wipe_left_behind`] after a crash.
    pub fn with_journal(mut self, path: impl Into<PathBuf>) -> VaultStore {
        self.journal = Journal(Some(path.into()));
        self
    }

    pub fn temp_count(&self) -> usize {
        self.temp_files.len()
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn out(&self) -> &Path {
        &self.out
    }

    pub fn mode(&self) -> Option<Mode> {
        self.mode
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    fn salt_file(&self) -> PathBuf {
        self.file(".salt")
    }

    fn master_file(&self) -> PathBuf {
        self.file(".master")
    }

    fn dmaster_file(&self) -> PathBuf {
        self.file(".dmaster")
    }

    pub fn recovery_file(&self) -> PathBuf {
        self.file(".recovery")
    }

    fn index_file(&self) -> PathBuf {
        self.file(if self.mode == Some(Mode::Decoy) { ".dmeta" } else { ".meta" })
    }

    fn backup_of(file: &Path) -> PathBuf {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        file.with_file_name(format!("{name}.bak"))
    }

    /// The key file is gone, but other parts of a vault are there. The recovery key may still open it; a new vault
    /// here would make that impossible.
    pub fn has_parts_left(&self) -> bool {
        !self.exists()
            && [".salt", ".meta", ".meta.bak", ".recovery", ".dmaster", ".dmeta"]
                .iter()
                .any(|f| self.file(f).exists())
    }

    fn salt(&self) -> Result<Vec<u8>, VaultError> {
        Ok(fs::read(self.salt_file())?)
    }

    fn key(&self) -> Result<&Key, VaultError> {
        self.key.as_ref().ok_or(VaultError::Locked)
    }

    /// `Ok` when the vault folder can be made and written to.
    pub fn check_writable(&self) -> Result<(), std::io::Error> {
        fs::create_dir_all(&self.folder)?;
        let t = self.file(".writetest");
        fs::write(&t, b"ok")?;
        fs::remove_file(&t)
    }

    pub fn exists(&self) -> bool {
        self.master_file().exists() || self.file(".hash").exists()
    }

    pub fn is_old_format(&self) -> bool {
        self.file(".hash").exists() && !self.master_file().exists()
    }

    pub fn has_decoy(&self) -> bool {
        self.dmaster_file().exists() || self.file(".dhash").exists()
    }

    pub fn has_recovery(&self) -> bool {
        self.recovery_file().exists()
    }

    pub fn is_unlocked(&self) -> bool {
        self.key.is_some()
    }

    /// A brand-new vault. Gives back the recovery key to show.
    pub fn create(&mut self, password: &str, decoy_password: Option<&str>) -> Result<String, VaultError> {
        if self.exists() || self.has_parts_left() {
            return Err(VaultError::PartsLeft);
        }
        if decoy_password == Some(password) {
            return Err(VaultError::SamePassword);
        }
        fs::create_dir_all(&self.folder)?;
        make_private_dirs(&self.out)?;
        let salt = crypto::random_bytes::<32>();
        write_atomic(&self.salt_file(), &salt)?;
        let file_key = crypto::random_key();
        write_atomic(
            &self.master_file(),
            &crypto::seal(&crypto::derive_key(password, &salt), file_key.as_ref(), AAD_MASTER),
        )?;
        let recovery = self.write_recovery(&file_key, &salt)?;
        self.key = Some(file_key);
        self.mode = Some(Mode::Real);
        self.index = Index::default();
        self.save_index()?;
        if let Some(decoy) = decoy_password.filter(|d| !d.is_empty()) {
            self.set_decoy_password(Some(decoy))?;
        }
        Ok(recovery)
    }

    /// Whether `password` opens the real vault (`.master`) or the decoy. Unlocking tries the real one first, so a
    /// decoy with the same password could never be opened, and giving it away would give away the vault.
    fn opens(&self, mode: Mode, password: &str, derived: &Key, salt: &[u8]) -> bool {
        let (file, aad, old) = match mode {
            Mode::Real => (self.master_file(), AAD_MASTER, ".hash"),
            Mode::Decoy => (self.dmaster_file(), AAD_DECOY, ".dhash"),
        };
        fs::read(file).is_ok_and(|sealed| unwrap_key(derived, &sealed, aad).is_some())
            || fs::read_to_string(self.file(old)).is_ok_and(|h| {
                let hash = crypto::old_password_hash(password, salt);
                crypto::same_secret(h.trim().as_bytes(), hash.as_bytes())
            })
    }

    /// Where a copy of the recovery key goes when it is saved as well.
    fn recovery_copy_file(&self) -> PathBuf {
        self.out.join("vault_recovery.key")
    }

    /// The copy of a recovery key in the output folder, when one is there.
    pub fn recovery_copy(&self) -> Option<PathBuf> {
        let file = self.recovery_copy_file();
        let ours = fs::read(&file).is_ok_and(|text| text.starts_with(RECOVERY_COPY_START.as_bytes()));
        ours.then_some(file)
    }

    pub fn delete_recovery_copy(&self) {
        if let Some(file) = self.recovery_copy() {
            secure_delete(&file, self.passes);
        }
    }

    /// Replaces the copy in the output folder, or only takes away the old one, whose key no longer works. Gives back
    /// where it went, or nothing when there is none.
    pub fn renew_recovery_copy(&self, key: &str) -> String {
        self.delete_recovery_copy();
        if !self.save_recovery_copy {
            return String::new();
        }
        let file = self.recovery_copy_file();
        let written = make_private_dirs(&self.out)
            .and_then(|_| write_private(&file, format!("{RECOVERY_COPY_START}{key}\n").as_bytes()));
        match written {
            Ok(()) => file.to_string_lossy().into_owned(),
            Err(e) => {
                tracing::warn!("could not write a copy of the recovery key: {e}");
                String::new()
            }
        }
    }

    fn write_recovery(&self, file_key: &Key, salt: &[u8]) -> Result<String, VaultError> {
        // 32 hex characters, 128 bits
        let text = crypto::format_recovery_key(&crypto::random_hex(16));
        let rec_key = crypto::recovery_key_to_bytes(&text, salt).expect("hex is ASCII");
        write_atomic(&self.recovery_file(), &crypto::seal(&rec_key, file_key.as_ref(), AAD_RECOVERY))?;
        Ok(text)
    }

    /// Tries a password: the real vault, then the decoy, then the pre-rewrite hashes (which move the vault over).
    pub fn unlock(&mut self, password: &str) -> Result<Option<Mode>, VaultError> {
        if !self.salt_file().exists() {
            return Ok(None);
        }
        let salt = self.salt()?;
        let pw_key = crypto::derive_key(password, &salt);

        if self.master_file().exists() {
            if let Some(file_key) = unwrap_key(&pw_key, &fs::read(self.master_file())?, AAD_MASTER) {
                self.set_unlocked(file_key, Mode::Real)?;
                return Ok(Some(Mode::Real));
            }
            if self.dmaster_file().exists()
                && let Some(file_key) = unwrap_key(&pw_key, &fs::read(self.dmaster_file())?, AAD_DECOY)
            {
                self.set_unlocked(file_key, Mode::Decoy)?;
                return Ok(Some(Mode::Decoy));
            }
        }

        // pre-rewrite vaults: sha256(salt + password) hashes, and the file key was the password-derived key
        let old_hash = crypto::old_password_hash(password, &salt);
        let matches = |file: PathBuf| {
            fs::read_to_string(file)
                .is_ok_and(|h| crypto::same_secret(h.trim().as_bytes(), old_hash.as_bytes()))
        };
        let (hash_file, dhash_file) = (self.file(".hash"), self.file(".dhash"));
        if matches(hash_file.clone()) {
            write_atomic(&self.master_file(), &crypto::seal(&pw_key, pw_key.as_ref(), AAD_MASTER))?;
            self.pending_recovery_key = Some(self.write_recovery(&pw_key, &salt)?);
            fs::remove_file(&hash_file)?;
            self.set_unlocked(pw_key, Mode::Real)?;
            return Ok(Some(Mode::Real));
        }
        if matches(dhash_file.clone()) {
            let dkey = crypto::random_key();
            write_atomic(&self.dmaster_file(), &crypto::seal(&pw_key, dkey.as_ref(), AAD_DECOY))?;
            fs::remove_file(&dhash_file)?;
            self.set_unlocked(dkey, Mode::Decoy)?;
            return Ok(Some(Mode::Decoy));
        }
        Ok(None)
    }

    pub fn unlock_with_recovery(&mut self, recovery_key: &str) -> Result<bool, VaultError> {
        if !(self.recovery_file().exists() && self.salt_file().exists()) {
            return Ok(false);
        }
        let salt = self.salt()?;
        let Some(rec_key) = crypto::recovery_key_to_bytes(recovery_key, &salt) else { return Ok(false) };
        let Some(file_key) = unwrap_key(&rec_key, &fs::read(self.recovery_file())?, AAD_RECOVERY) else {
            return Ok(false);
        };
        self.set_unlocked(file_key, Mode::Real)?;
        Ok(true)
    }

    fn set_unlocked(&mut self, key: Key, mode: Mode) -> Result<(), VaultError> {
        self.mode = Some(mode);
        self.index = Index::default();
        self.warning = None;
        let file = self.index_file();
        let mut resave = false;
        let mut data = None;
        if file.exists() {
            let raw = match fs::read(&file) {
                Ok(raw) => raw,
                Err(e) => {
                    self.mode = None;
                    return Err(e.into());
                }
            };
            data = read_index(&key, &raw, AAD_INDEX);
            if data.is_none() {
                // the pre-rewrite format sealed the index without AAD
                data = read_index(&key, &raw, b"");
                resave = data.is_some();
            }
            if data.is_none() {
                // unreadable (a decoy once overwrote it): keep the old file instead of overwriting it
                let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let keep = file.with_file_name(format!("{name}.unreadable-{secs}"));
                if let Err(e) = fs::rename(&file, &keep) {
                    tracing::warn!("could not keep the unreadable vault index aside: {e}");
                }
                self.warning = Some(
                    "The vault's list of files was damaged and could not be read, so the vault looks empty. The \
                     files themselves are still there: Vault options, Check vault looks for them."
                        .to_owned(),
                );
            }
        } else if mode == Mode::Real && self.has_blobs() {
            self.warning = Some(
                "The vault's list of files is missing, so the vault looks empty. The files themselves are still \
                 there: Vault options, Check vault looks for them."
                    .to_owned(),
            );
        }
        if data.is_none()
            && let Some(copy) =
                fs::read(VaultStore::backup_of(&file)).ok().and_then(|raw| read_index(&key, &raw, AAD_INDEX))
        {
            data = Some(copy);
            resave = true;
            self.warning = Some(
                "The vault's list of files was damaged or missing, and came back from its second copy. Nothing \
                 should be missing."
                    .to_owned(),
            );
        }
        if let Some(Value::Object(mut data)) = data {
            let new_layout = data.contains_key("tree");
            let mut take = |k: &str| match data.remove(k) {
                Some(Value::Object(m)) => m,
                _ => Map::new(),
            };
            if new_layout {
                self.index = Index { tree: take("tree"), perm: take("perm") };
            } else {
                // the old layout: {"files": {...}, "decoy_files": {...}, "perm_decrypted": {...}}
                self.index = Index { tree: take("files"), perm: take("perm_decrypted") };
                resave = true;
            }
        }
        self.key = Some(key);
        let backup = VaultStore::backup_of(&file);
        if resave {
            self.save_index()?;
        } else if !backup.exists()
            && let Err(e) = fs::copy(&file, &backup)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            // a vault from before there was a second copy
            tracing::warn!("could not make a second copy of the vault index: {e}");
        }
        self.take_back_edits_of_the_last_run();
        Ok(())
    }

    /// Copies a crashed run left behind because they were edited: the ones that came from this vault are its
    /// temporary copies again, and go back in when it locks.
    fn take_back_edits_of_the_last_run(&mut self) {
        for copy in self.journal.read() {
            if self.index.path_of(&copy.blob).is_some() && !self.temp_files.contains(&copy) {
                self.temp_files.push(copy);
            }
        }
    }

    /// Every copy the list has to name: the ones of now, and edited ones of a crashed run whose vault (the real one
    /// or the decoy) has not been opened yet.
    fn listed_copies(&self) -> Vec<TempCopy> {
        let mut list = self.temp_files.clone();
        let older = self.journal.read();
        list.extend(older.into_iter().filter(|c| c.is_changed() && !self.temp_files.contains(c)));
        list
    }

    /// The blobs in the vault folder, by name.
    fn blobs(&self) -> Vec<String> {
        let names = fs::read_dir(&self.folder).into_iter().flatten().filter_map(Result::ok);
        names
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.len() == 32 && n.bytes().all(|b| b.is_ascii_hexdigit()))
            .collect()
    }

    /// Size and date of every file, by its blob. The blob's own say it: it is a few bytes longer than what is in it.
    pub fn facts(&self) -> std::collections::HashMap<String, Fact> {
        let fact = |blob: &String| {
            let meta = fs::metadata(self.file(blob)).ok()?;
            let at = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
            Some(Fact { size: meta.len().saturating_sub(crypto::OVERHEAD), at })
        };
        self.blobs().into_iter().filter_map(|b| Some((b.clone(), fact(&b)?))).collect()
    }

    fn has_blobs(&self) -> bool {
        !self.blobs().is_empty()
    }

    /// Files in the vault folder that no name in the index leads to any more come back in a folder `Recovered`.
    /// Gives back how many. A blob this key does not open is not counted or mentioned: it may be the other vault's.
    pub fn recover_lost(&mut self, progress: Progress<'_>) -> Result<usize, VaultError> {
        let blobs: Vec<String> =
            self.blobs().into_iter().filter(|b| self.index.path_of(b).is_none()).collect();
        let mut found = Map::new();
        for (i, blob) in blobs.iter().enumerate() {
            let opened = crypto::open(self.key()?, &fs::read(self.file(blob))?, b"");
            if let Ok(data) = opened.map(zeroize::Zeroizing::new) {
                let name = unique_name(&format!("file{}", extension_of(&data)), |n| found.contains_key(n));
                found.insert(name, Value::String(blob.clone()));
            }
            progress(percent(i + 1, blobs.len()));
        }
        let count = found.len();
        if count > 0 {
            let name = unique_name("Recovered", |n| self.index.tree.contains_key(n));
            self.index.tree.insert(name, Value::Object(found));
            self.save_index()?;
        }
        Ok(count)
    }

    /// Wipes the temporary copies and forgets the key and the index.
    pub fn lock(&mut self) {
        self.cleanup_temp();
        self.key = None;
        self.mode = None;
        self.index = Index::default();
    }

    fn require_real(&self) -> Result<&Key, VaultError> {
        if self.mode != Some(Mode::Real) {
            return Err(VaultError::NotReal);
        }
        self.key()
    }

    pub fn set_password(&mut self, new_password: &str) -> Result<(), VaultError> {
        let key = self.require_real()?;
        let salt = self.salt()?;
        let derived = crypto::derive_key(new_password, &salt);
        if self.opens(Mode::Decoy, new_password, &derived, &salt) {
            return Err(VaultError::SamePassword);
        }
        write_atomic(&self.master_file(), &crypto::seal(&derived, key.as_ref(), AAD_MASTER))?;
        Ok(())
    }

    /// Sets or replaces the decoy password; `None` removes the decoy. A new decoy starts empty: the old decoy
    /// key is gone, so its index could not be read any more.
    pub fn set_decoy_password(&mut self, new_password: Option<&str>) -> Result<(), VaultError> {
        self.require_real()?;
        let dmeta = self.file(".dmeta");
        let backup = VaultStore::backup_of(&dmeta);
        let Some(password) = new_password.filter(|p| !p.is_empty()) else {
            for f in [self.dmaster_file(), dmeta, backup] {
                if f.exists() {
                    fs::remove_file(f)?;
                }
            }
            return Ok(());
        };
        let salt = self.salt()?;
        let derived = crypto::derive_key(password, &salt);
        if self.opens(Mode::Real, password, &derived, &salt) {
            return Err(VaultError::SamePassword);
        }
        let dkey = crypto::random_key();
        for f in [&dmeta, &backup] {
            if f.exists() {
                fs::remove_file(f)?;
            }
        }
        write_atomic(&self.dmaster_file(), &crypto::seal(&derived, dkey.as_ref(), AAD_DECOY))?;
        let empty = crypto::seal(&dkey, Index::default().to_json().as_bytes(), AAD_INDEX);
        write_atomic(&dmeta, &empty)?;
        write_atomic(&backup, &empty)?;
        Ok(())
    }

    pub fn regenerate_recovery_key(&mut self) -> Result<String, VaultError> {
        let key = self.require_real()?;
        self.write_recovery(key, &self.salt()?)
    }

    pub fn save_index(&self) -> Result<(), VaultError> {
        let key = self.key()?;
        let sealed = crypto::seal(key, self.index.to_json().as_bytes(), AAD_INDEX);
        write_atomic(&self.index_file(), &sealed)?;
        // one after the other, so whatever goes wrong during one of them the other is whole
        write_atomic(&VaultStore::backup_of(&self.index_file()), &sealed)?;
        Ok(())
    }

    fn write_blob(&self, data: &[u8]) -> Result<String, VaultError> {
        let blob = crypto::random_hex(16);
        write_atomic(&self.file(&blob), &crypto::seal(self.key()?, data, b""))?;
        Ok(blob)
    }

    /// Encrypts files and whole folders into the folder at `path`. With `move_them` the originals are securely
    /// deleted, each only once the index that records its copy is saved. Links are not followed and stay where
    /// they are ([`VaultStore::skipped`] counts them): what they point at is not part of what was dropped here.
    pub fn add_files(
        &mut self,
        sources: &[PathBuf],
        path: &[String],
        move_them: bool,
        progress: Progress<'_>,
    ) -> Result<Vec<String>, VaultError> {
        self.index.node(path)?;
        self.skipped = 0;
        for src in sources {
            self.refuse_own_folders(src)?;
        }
        let of = sources.iter().map(|s| size_on_disk(s)).sum();
        self.add_into(sources, path, move_them, &mut Work { done: 0, of, progress })
    }

    /// The vault can not swallow the folder it is in, nor the one its decrypted files go to.
    fn refuse_own_folders(&self, src: &Path) -> Result<(), VaultError> {
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let (source, vault, out) = (real(src), real(&self.folder), real(&self.out));
        if vault.starts_with(&source) || source.starts_with(&vault) || out.starts_with(&source) {
            return Err(VaultError::OwnFolder(src.display().to_string()));
        }
        Ok(())
    }

    fn add_into(
        &mut self,
        sources: &[PathBuf],
        path: &[String],
        move_them: bool,
        work: &mut Work<'_>,
    ) -> Result<Vec<String>, VaultError> {
        let mut added = Vec::new();
        for src in sources {
            let kind = fs::symlink_metadata(src)?.file_type();
            let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if kind.is_dir() {
                let node = self.index.node_mut(path)?;
                let sub = unique_name(&name, |n| node.contains_key(n));
                node.insert(sub.clone(), Value::Object(Map::new()));
                let children =
                    fs::read_dir(src)?.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>()?;
                let mut inner = path.to_vec();
                inner.push(sub.clone());
                self.add_into(&children, &inner, move_them, work)?;
                if move_them {
                    // only when it is empty: whatever was left alone in it stays
                    let _ = fs::remove_dir(src);
                }
                added.push(sub);
            } else if kind.is_file() {
                let data = zeroize::Zeroizing::new(fs::read(src)?);
                let blob = self.write_blob(&data)?;
                let node = self.index.node_mut(path)?;
                let name = unique_name(&name, |n| node.contains_key(n));
                node.insert(name.clone(), Value::String(blob));
                added.push(name);
                if move_them {
                    // record the blob before the only other copy is destroyed
                    self.save_index()?;
                    secure_delete(src, self.passes);
                }
                work.add(data.len() as u64 + 1);
            } else {
                self.skipped += 1;
            }
        }
        self.save_index()?;
        Ok(added)
    }

    fn blob_of(&self, path: &[String], name: &str) -> Result<String, VaultError> {
        match self.index.node(path)?.get(name) {
            Some(Value::String(blob)) => Ok(blob.clone()),
            _ => Err(VaultError::NotAFile(name.to_owned())),
        }
    }

    /// Decrypts a file into the output folder (or `out_dir`). A temporary copy is wiped when the vault locks; a
    /// kept one is remembered in the index. A file that already has a kept copy gives that copy back.
    pub fn decrypt_file(
        &mut self,
        path: &[String],
        name: &str,
        temp: bool,
        out_dir: Option<&Path>,
    ) -> Result<PathBuf, VaultError> {
        let blob = self.blob_of(path, name)?;
        if let Some(existing) = self.index.perm_copy(path, name) {
            return Ok(existing);
        }
        let out_dir = out_dir.unwrap_or(&self.out).to_path_buf();
        let plain = zeroize::Zeroizing::new(crypto::open(self.key()?, &fs::read(self.file(&blob))?, b"")?);
        let made = make_private_dirs(&out_dir)?;
        let dst = unique_path(&out_dir.join(safe_name(name)));
        if temp {
            self.temp_dirs.extend(made);
            // listed before it is written, so not even half a copy can be forgotten
            self.temp_files.push(TempCopy { file: dst.clone(), blob, hash: hash(&plain) });
            self.journal.write(&self.listed_copies())?;
        }
        write_private(&dst, &plain)?;
        if !temp {
            self.index.perm.insert(perm_key(path, name), Value::String(dst.to_string_lossy().into_owned()));
            self.save_index()?;
        }
        Ok(dst)
    }

    /// A file's contents decrypted in memory only (thumbnails). Nothing is written to disk.
    pub fn read_bytes(&self, path: &[String], name: &str) -> Result<zeroize::Zeroizing<Vec<u8>>, VaultError> {
        let blob = self.blob_of(path, name)?;
        Ok(zeroize::Zeroizing::new(crypto::open(self.key()?, &fs::read(self.file(&blob))?, b"")?))
    }

    /// Decrypts a folder with everything in it into the output folder, under its own name (numbered when that is
    /// taken). Gives back where it went.
    pub fn decrypt_folder(
        &mut self,
        path: &[String],
        name: &str,
        temp: bool,
        progress: Progress<'_>,
    ) -> Result<PathBuf, VaultError> {
        let mut inner = path.to_vec();
        inner.push(name.to_owned());
        self.index.node(&inner)?;
        let of = self.index.files_under(path, name).iter().map(|(p, n)| self.size_of(p, n)).sum();
        let to = unique_path(&self.out.join(safe_name(name)));
        self.decrypt_tree(&inner, &to, temp, &mut Work { done: 0, of, progress })?;
        // everything in it may have a kept copy already
        Ok(if to.exists() { to } else { self.out.clone() })
    }

    fn decrypt_tree(
        &mut self,
        path: &[String],
        to: &Path,
        temp: bool,
        work: &mut Work<'_>,
    ) -> Result<(), VaultError> {
        let items: Vec<(String, bool)> =
            self.index.node(path)?.iter().map(|(n, v)| (n.clone(), v.is_object())).collect();
        if items.is_empty() {
            let made = make_private_dirs(to)?;
            if temp {
                self.temp_dirs.extend(made);
            }
        }
        for (name, is_dir) in items {
            if is_dir {
                let mut inner = path.to_vec();
                inner.push(name.clone());
                self.decrypt_tree(&inner, &to.join(safe_name(&name)), temp, work)?;
            } else {
                self.decrypt_file(path, &name, temp, Some(to))?;
                work.add(self.size_of(path, &name));
            }
        }
        Ok(())
    }

    /// How big a file is in the vault, for the progress.
    fn size_of(&self, path: &[String], name: &str) -> u64 {
        let blob = self.blob_of(path, name).ok();
        blob.and_then(|b| fs::metadata(self.file(&b)).ok()).map_or(0, |m| m.len())
    }

    /// Several files, or everything in folders, decrypted into the output folder.
    pub fn decrypt_files(
        &mut self,
        path: &[String],
        names: &[String],
        temp: bool,
        progress: Progress<'_>,
    ) -> Result<(), VaultError> {
        let of = names.iter().map(|n| self.size_of(path, n)).sum();
        let mut work = Work { done: 0, of, progress };
        for n in names {
            self.decrypt_file(path, n, temp, None)?;
            work.add(self.size_of(path, n));
        }
        Ok(())
    }

    /// Takes the kept copies of files, and of everything in folders, back in. Folders the copies were in go too once
    /// they are empty. Gives back the blobs that were written anew.
    pub fn reencrypt_all(
        &mut self,
        path: &[String],
        names: &[String],
        progress: Progress<'_>,
    ) -> Result<Vec<String>, VaultError> {
        let files: Vec<_> = names.iter().flat_map(|n| self.index.kept_under(path, n)).collect();
        let copies: Vec<_> = files.iter().map(|(p, n)| self.index.perm_copy(p, n)).collect();
        let of = copies.iter().flatten().map(|c| size_on_disk(c)).sum();
        let mut work = Work { done: 0, of, progress };
        let mut written = Vec::new();
        for ((p, n), copy) in files.iter().zip(copies) {
            let size = copy.as_deref().map_or(0, size_on_disk);
            self.reencrypt(p, n)?;
            written.extend(self.blob_of(p, n));
            let mut dir = copy.as_deref().and_then(Path::parent);
            while let Some(d) = dir.filter(|d| *d != self.out && d.starts_with(&self.out)) {
                if fs::remove_dir(d).is_err() {
                    break;
                }
                dir = d.parent();
            }
            work.add(size);
        }
        Ok(written)
    }

    /// Takes the kept decrypted copy back into the vault and securely deletes it.
    pub fn reencrypt(&mut self, path: &[String], name: &str) -> Result<(), VaultError> {
        let kept = perm_key(path, name);
        if let Some(copy) = self.index.perm.get(&kept).and_then(Value::as_str).map(PathBuf::from) {
            if copy.exists() {
                let data = zeroize::Zeroizing::new(fs::read(&copy)?);
                let blob = match self.index.node(path)?.get(name) {
                    Some(Value::String(b)) => b.clone(),
                    _ => crypto::random_hex(16),
                };
                write_atomic(&self.file(&blob), &crypto::seal(self.key()?, &data, b""))?;
                self.index.node_mut(path)?.insert(name.to_owned(), Value::String(blob));
                secure_delete(&copy, self.passes);
            }
            // only now: until the vault has what is in the copy, the copy must not be forgotten
            self.index.perm.remove(&kept);
        }
        self.save_index()
    }

    /// The files on the disk that go with an entry which is no longer in the index: its blobs and kept copies.
    fn files_of(&mut self, val: &Value, prefix: &str, files: &mut Vec<PathBuf>) {
        match val {
            Value::Object(sub) => {
                for (k, v) in sub {
                    self.files_of(v, &format!("{prefix}/{k}"), files);
                }
            }
            Value::String(blob) => files.push(self.file(blob)),
            _ => {}
        }
        if let Some(Value::String(copy)) = self.index.perm.remove(prefix) {
            files.push(PathBuf::from(copy));
        }
    }

    pub fn delete(
        &mut self,
        path: &[String],
        names: &[String],
        progress: Progress<'_>,
    ) -> Result<(), VaultError> {
        let before = self.index.clone();
        let mut files = Vec::new();
        for n in names {
            if let Some(val) = self.index.node_mut(path)?.shift_remove(n) {
                self.files_of(&val, &perm_key(path, n), &mut files);
            }
        }
        // the list first: a power cut half-way then leaves files nobody can open, not names that lead nowhere
        if let Err(e) = self.save_index() {
            self.index = before;
            return Err(e);
        }
        for (i, file) in files.iter().enumerate() {
            secure_delete(file, self.passes);
            progress(percent(i + 1, files.len()));
        }
        Ok(())
    }

    /// Moves a folder's contents up one level and removes the folder.
    pub fn unpack_folder(&mut self, path: &[String], name: &str) -> Result<(), VaultError> {
        let Some(Value::Object(folder)) = self.index.node(path)?.get(name).cloned() else { return Ok(()) };
        let mut inner = path.to_vec();
        inner.push(name.to_owned());
        for (k, v) in folder {
            let node = self.index.node_mut(path)?;
            let new = unique_name(&k, |n| node.contains_key(n));
            node.insert(new.clone(), v);
            let (old_key, new_key) = (perm_key(&inner, &k), perm_key(path, &new));
            if let Some(copy) = self.index.perm.remove(&old_key) {
                self.index.perm.insert(new_key, copy);
            }
        }
        self.index.node_mut(path)?.shift_remove(name);
        self.save_index()
    }

    pub fn new_folder(&mut self, path: &[String], name: &str) -> Result<String, VaultError> {
        if !is_name(name) {
            return Err(VaultError::BadName(name.to_owned()));
        }
        let node = self.index.node_mut(path)?;
        let name = unique_name(name, |n| node.contains_key(n));
        node.insert(name.clone(), Value::Object(Map::new()));
        self.save_index()?;
        Ok(name)
    }

    pub fn rename(&mut self, path: &[String], name: &str, new_name: &str) -> Result<(), VaultError> {
        let node = self.index.node_mut(path)?;
        if !node.contains_key(name) || new_name.is_empty() || new_name == name {
            return Ok(());
        }
        if !is_name(new_name) {
            return Err(VaultError::BadName(new_name.to_owned()));
        }
        let new_name = unique_name(new_name, |n| node.contains_key(n));
        let Some(val) = node.shift_remove(name) else { return Ok(()) };
        node.insert(new_name.clone(), val);
        self.index.rekey_perm(&perm_key(path, name), &perm_key(path, &new_name));
        self.save_index()
    }

    pub fn move_item(
        &mut self,
        src_path: &[String],
        name: &str,
        dst_path: &[String],
    ) -> Result<(), VaultError> {
        if !self.index.node(src_path)?.contains_key(name) || src_path == dst_path {
            return Ok(());
        }
        self.index.node(dst_path)?;
        let mut moved = src_path.to_vec();
        moved.push(name.to_owned());
        if dst_path.starts_with(&moved) {
            return Err(VaultError::IntoItself);
        }
        let Some(val) = self.index.node_mut(src_path)?.shift_remove(name) else { return Ok(()) };
        let dst = self.index.node_mut(dst_path)?;
        let new_name = unique_name(name, |n| dst.contains_key(n));
        dst.insert(new_name.clone(), val);
        self.index.rekey_perm(&perm_key(src_path, name), &perm_key(dst_path, &new_name));
        self.save_index()
    }

    /// Wipes the temporary copies. One you edited goes back into the vault first; if that does not work it is not
    /// wiped, because the edits are nowhere else.
    pub fn cleanup_temp(&mut self) {
        let mut kept = Vec::new();
        for copy in std::mem::take(&mut self.temp_files) {
            if self.save_edits
                && copy.is_changed()
                && let Err(e) = self.save_edit(&copy)
            {
                tracing::error!("could not take the edits in {} back: {e}", copy.file.display());
                kept.push(copy);
                continue;
            }
            secure_delete(&copy.file, self.passes);
        }
        // the innermost first, and only the ones nothing else was put into
        for dir in std::mem::take(&mut self.temp_dirs).iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        self.temp_files = kept;
        let left = self.listed_copies();
        self.temp_files.clear();
        if let Err(e) = self.journal.write(&left) {
            tracing::warn!("could not update the list of decrypted copies: {e}");
        }
    }

    fn save_edit(&self, copy: &TempCopy) -> Result<(), VaultError> {
        if self.index.path_of(&copy.blob).is_none() {
            // deleted from the vault meanwhile
            return Ok(());
        }
        let data = read_plain(&copy.file)?;
        write_atomic(&self.file(&copy.blob), &crypto::seal(self.key()?, &data, b""))?;
        Ok(())
    }
}

impl Drop for VaultStore {
    fn drop(&mut self) {
        self.cleanup_temp();
    }
}

fn unwrap_key(key: &[u8; 32], sealed: &[u8], aad: &[u8]) -> Option<Key> {
    let plain = zeroize::Zeroizing::new(crypto::open(key, sealed, aad).ok()?);
    let bytes: [u8; 32] = plain.as_slice().try_into().ok()?;
    Some(zeroize::Zeroizing::new(bytes))
}

fn read_index(key: &[u8; 32], raw: &[u8], aad: &[u8]) -> Option<Value> {
    serde_json::from_slice(&crypto::open(key, raw, aad).ok()?).ok()
}

/// An extension for a file whose name is lost, from how its contents start.
fn extension_of(data: &[u8]) -> &'static str {
    const STARTS: &[(&[u8], &str)] = &[
        (b"\x89PNG", ".png"),
        (b"\xff\xd8\xff", ".jpg"),
        (b"GIF8", ".gif"),
        (b"%PDF", ".pdf"),
        (b"PK\x03\x04", ".zip"),
        (b"ID3", ".mp3"),
        (b"OggS", ".ogg"),
        (b"\x1a\x45\xdf\xa3", ".mkv"),
    ];
    if let Some((_, ext)) = STARTS.iter().find(|(start, _)| data.starts_with(start)) {
        return ext;
    }
    if data.get(4..8) == Some(b"ftyp") {
        return ".mp4";
    }
    if std::str::from_utf8(data).is_ok_and(|t| !t.contains('\0')) { ".txt" } else { "" }
}
