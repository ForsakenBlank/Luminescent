//! The vaults the Python app made (fixtures/vault_fixture) open here, always from a temp copy: unlocking a
//! pre-rewrite vault rewrites it.

use std::fs;
use std::path::{Path, PathBuf};

use lum_vault::crypto;
use lum_vault::{Mode, VaultStore};
use serde_json::Value;

fn cases() -> Value {
    lum_fixtures::read_json("vault_cases.json")
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("made");
    for entry in fs::read_dir(from).expect("listed") {
        let entry = entry.expect("entry");
        fs::copy(entry.path(), to.join(entry.file_name())).expect("copied");
    }
}

/// A temp copy of a fixture vault and an empty output folder.
fn copy_of(case: &Value) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().expect("temp dir");
    let folder = tmp.path().join("vault");
    copy_dir(&lum_fixtures::path(case["folder"].as_str().expect("folder")), &folder);
    let out = tmp.path().join("out");
    (tmp, folder, out)
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

fn index_json(store: &VaultStore) -> Value {
    serde_json::json!({"tree": store.index().tree, "perm": store.index().perm})
}

fn split(path: &str) -> (Vec<String>, String) {
    let mut parts: Vec<String> = path.split('/').map(str::to_owned).collect();
    let name = parts.pop().expect("a name");
    (parts, name)
}

fn check_files(store: &VaultStore, files: &Value) {
    for (path, want) in files.as_object().expect("files") {
        let (folder, name) = split(path);
        let got = store.read_bytes(&folder, &name).expect("decrypts");
        let want = match want.get("text") {
            Some(t) => t.as_str().expect("text").as_bytes().to_vec(),
            None => unhex(want["hex"].as_str().expect("hex")),
        };
        assert_eq!(*got, want, "{path}");
    }
}

#[test]
fn the_python_vault_opens_with_each_key() {
    let case = &cases()["real"];
    let (_tmp, folder, out) = copy_of(case);
    let mut store = VaultStore::new(&folder, &out, 3);
    assert!(store.exists());
    assert!(store.has_decoy());
    assert!(!store.is_old_format());

    assert_eq!(store.unlock("not the password").expect("tried"), None);
    assert!(!store.is_unlocked());

    assert_eq!(store.unlock(case["password"].as_str().expect("password")).expect("tried"), Some(Mode::Real));
    assert_eq!(index_json(&store), case["index"]);
    check_files(&store, &case["files"]);
    store.lock();
    assert!(!store.is_unlocked());
    assert!(store.index().tree.is_empty());

    assert_eq!(
        store.unlock(case["decoy_password"].as_str().expect("decoy")).expect("tried"),
        Some(Mode::Decoy)
    );
    assert_eq!(index_json(&store), case["decoy_index"]);
    check_files(&store, &case["decoy_files"]);
    store.lock();

    assert!(!store.unlock_with_recovery("0000-0000-0000-0000-0000-0000-0000-0000").expect("tried"));
    let key = case["recovery_key"].as_str().expect("key").to_lowercase().replace('-', " ");
    assert!(store.unlock_with_recovery(&key).expect("tried"));
    assert_eq!(store.mode(), Some(Mode::Real));
    assert_eq!(index_json(&store), case["index"]);

    // opening reads only: every file is byte for byte what it was
    store.lock();
    for entry in fs::read_dir(&folder).expect("listed") {
        let entry = entry.expect("entry");
        if entry.file_name().to_string_lossy().ends_with(".bak") {
            // the second copy of an index, which Python does not make
            continue;
        }
        let original = lum_fixtures::path(case["folder"].as_str().expect("folder")).join(entry.file_name());
        assert_eq!(fs::read(entry.path()).expect("read"), fs::read(original).expect("read"));
    }
}

#[test]
fn the_aad_strings_are_pythons() {
    let case = &cases()["real"];
    let folder = lum_fixtures::path(case["folder"].as_str().expect("folder"));
    let salt = fs::read(folder.join(".salt")).expect("salt");
    let pw_key = crypto::derive_key(case["password"].as_str().expect("password"), &salt);
    let file_key =
        crypto::open(&pw_key, &fs::read(folder.join(".master")).expect("master"), b"master").expect("opens");
    let file_key: [u8; 32] = file_key.try_into().expect("32 bytes");
    assert!(crypto::open(&file_key, &fs::read(folder.join(".meta")).expect("meta"), b"index").is_ok());
    assert!(crypto::open(&file_key, &fs::read(folder.join(".meta")).expect("meta"), b"").is_err());
    let blob = case["files"]["hello.txt"]["blob"].as_str().expect("blob");
    assert!(crypto::open(&file_key, &fs::read(folder.join(blob)).expect("blob"), b"").is_ok());
}

#[test]
fn an_index_sealed_without_aad_opens_and_is_saved_back_with_it() {
    let case = &cases()["legacy_index"];
    let (_tmp, folder, out) = copy_of(case);
    let mut store = VaultStore::new(&folder, &out, 3);
    assert_eq!(store.unlock(case["password"].as_str().expect("password")).expect("tried"), Some(Mode::Real));
    assert_eq!(index_json(&store), case["index"]);
    store.lock();

    let salt = fs::read(folder.join(".salt")).expect("salt");
    let pw_key = crypto::derive_key(case["password"].as_str().expect("password"), &salt);
    let file_key: [u8; 32] =
        crypto::open(&pw_key, &fs::read(folder.join(".master")).expect("master"), b"master")
            .expect("opens")
            .try_into()
            .expect("32 bytes");
    assert!(crypto::open(&file_key, &fs::read(folder.join(".meta")).expect("meta"), b"index").is_ok());
}

#[test]
fn a_pre_rewrite_vault_moves_over_in_place() {
    let case = &cases()["pre_rewrite"];
    let (_tmp, folder, out) = copy_of(case);
    let mut store = VaultStore::new(&folder, &out, 3);
    assert!(store.is_old_format());
    assert!(store.exists());
    assert_eq!(store.unlock("wrong").expect("tried"), None);
    assert_eq!(store.unlock(case["password"].as_str().expect("password")).expect("tried"), Some(Mode::Real));
    let recovery = store.pending_recovery_key.take().expect("a recovery key was made");
    assert_eq!(recovery.len(), case["recovery_key_made"].as_str().expect("key").len());
    assert_eq!(index_json(&store), case["index_after"]);
    let mut names: Vec<String> = fs::read_dir(&folder)
        .expect("listed")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .filter(|n| !n.ends_with(".bak"))
        .collect();
    names.sort();
    let want: Vec<String> = case["files_after"]
        .as_array()
        .expect("files")
        .iter()
        .map(|v| v.as_str().expect("name").to_owned())
        .collect();
    assert_eq!(names, want);
    assert_eq!(&*store.read_bytes(&[], "hello.txt").expect("decrypts"), b"Hello from the Python vault.\n");

    // the moved-over vault opens again with the password and with its new recovery key
    store.lock();
    assert!(!store.is_old_format());
    assert_eq!(store.unlock(case["password"].as_str().expect("password")).expect("tried"), Some(Mode::Real));
    store.lock();
    assert!(store.unlock_with_recovery(&recovery).expect("tried"));
}
