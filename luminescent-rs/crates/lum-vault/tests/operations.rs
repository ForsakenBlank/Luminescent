//! Every vault operation on a vault made in a temp folder, against the behaviour of `vault_store.py`.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use lum_vault::service::{Event, Finished, Job, Vault};
use lum_vault::{Mode, VaultError, VaultStore};
use serde_json::{Value, json};
use zeroize::Zeroizing;

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|p| (*p).to_owned()).collect()
}

fn names(store: &VaultStore, path: &[&str]) -> Vec<String> {
    store.index().node(&s(path)).expect("a folder").keys().cloned().collect()
}

fn new_vault(dir: &Path) -> (VaultStore, String) {
    let mut store = VaultStore::new(dir.join("vault"), dir.join("out"), 1);
    store.check_writable().expect("writable");
    assert!(!store.exists());
    let recovery = store.create("pw", None).expect("created");
    (store, recovery)
}

#[test]
fn create_add_and_take_out() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (mut store, recovery) = new_vault(dir.path());
    assert_eq!(recovery.len(), 39);
    assert!(recovery.chars().all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));
    assert!(store.has_recovery());
    assert!(!store.has_decoy());
    assert!(dir.path().join("out").is_dir());

    let src = dir.path().join("src");
    fs::create_dir_all(src.join("folder/inner")).expect("made");
    fs::write(src.join("a.txt"), "aaa").expect("written");
    fs::write(src.join("folder/b.txt"), "bbb").expect("written");
    fs::write(src.join("folder/inner/c.txt"), "ccc").expect("written");

    let mut seen = Vec::new();
    let added = store
        .add_files(&[src.join("a.txt"), src.join("folder")], &[], false, &mut |p| seen.push(p))
        .expect("added");
    assert_eq!(added, s(&["a.txt", "folder"]));
    assert_eq!(seen, vec![50, 100]);
    assert!(src.join("a.txt").exists(), "copying leaves the originals alone");
    // the same name again gets a number
    store.add_files(&[src.join("a.txt")], &[], false, &mut |_| {}).expect("added");
    assert_eq!(names(&store, &[]), s(&["a.txt", "folder", "a_1.txt"]));
    assert_eq!(&*store.read_bytes(&s(&["folder", "inner"]), "c.txt").expect("read"), b"ccc");

    // moving in securely deletes the originals, folders too
    store.add_files(&[src.join("folder")], &s(&["folder"]), true, &mut |_| {}).expect("added");
    assert!(!src.join("folder").exists());
    let mut inside = names(&store, &["folder"]);
    inside[..2].sort();
    assert_eq!(inside, s(&["b.txt", "inner", "folder"]), "the folder's own files first, in the order listed");

    // temp copies go when the vault locks; kept ones are remembered
    let temp = store.decrypt_file(&[], "a.txt", true, None).expect("decrypted");
    assert_eq!(fs::read_to_string(&temp).expect("read"), "aaa");
    let kept = store.decrypt_file(&[], "a_1.txt", false, None).expect("decrypted");
    assert_eq!(store.index().perm["a_1.txt"], json!(kept.to_string_lossy()));
    assert_eq!(
        store.decrypt_file(&[], "a_1.txt", false, None).expect("again"),
        kept,
        "a kept copy is reused"
    );
    assert_eq!(store.decrypt_file(&[], "a.txt", true, None).expect("again"), dir.path().join("out/a_2.txt"));
    assert!(matches!(store.decrypt_file(&[], "folder", true, None), Err(VaultError::NotAFile(_))));

    store.decrypt_folder(&[], "folder", false, &mut |_| {}).expect("decrypted");
    assert_eq!(fs::read_to_string(dir.path().join("out/folder/b.txt")).expect("read"), "bbb");
    // as in Python, a folder inside lands in the output folder under its own name
    assert_eq!(fs::read_to_string(dir.path().join("out/inner/c.txt")).expect("read"), "ccc");
    // as paths: Windows writes them with either slash
    let nested = store.index().perm["folder/inner/c.txt"].clone();
    assert_eq!(Path::new(nested.as_str().expect("a path")), dir.path().join("out/inner/c.txt"));

    // re-encrypting takes the edited copy back in and wipes it
    fs::write(&kept, "edited").expect("written");
    store.reencrypt(&[], "a_1.txt").expect("re-encrypted");
    assert!(!kept.exists());
    assert!(!store.index().perm.contains_key("a_1.txt"));
    assert_eq!(&*store.read_bytes(&[], "a_1.txt").expect("read"), b"edited");

    store.lock();
    assert!(!temp.exists());
    assert!(!dir.path().join("out/a_2.txt").exists());
    assert!(dir.path().join("out/folder/b.txt").exists(), "kept copies stay");

    assert_eq!(store.unlock("pw").expect("tried"), Some(Mode::Real));
    assert_eq!(names(&store, &[]), s(&["a.txt", "folder", "a_1.txt"]));
    store.lock();
    assert!(store.unlock_with_recovery(&recovery).expect("tried"));
}

#[test]
fn rename_move_unpack_delete_and_find() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (mut store, _) = new_vault(dir.path());
    let src = dir.path().join("x.txt");
    fs::write(&src, "x").expect("written");
    assert_eq!(store.new_folder(&[], "docs").expect("made"), "docs");
    assert_eq!(store.new_folder(&[], "docs").expect("made"), "docs_1");
    store.add_files(std::slice::from_ref(&src), &s(&["docs"]), false, &mut |_| {}).expect("added");
    store.add_files(std::slice::from_ref(&src), &[], false, &mut |_| {}).expect("added");
    let kept = store.decrypt_file(&s(&["docs"]), "x.txt", false, None).expect("kept");

    store.rename(&[], "docs", "Papers").expect("renamed");
    assert_eq!(names(&store, &[]), s(&["docs_1", "x.txt", "Papers"]));
    assert!(store.index().perm.contains_key("Papers/x.txt"), "kept copies follow a rename");
    store.rename(&[], "x.txt", "Papers").expect("renamed");
    assert_eq!(names(&store, &[]), s(&["docs_1", "Papers", "Papers_1"]));
    store.rename(&[], "nothing", "y").expect("nothing to do");

    assert!(matches!(store.move_item(&[], "Papers", &s(&["Papers"])), Err(VaultError::IntoItself)));
    store.move_item(&[], "Papers", &s(&["docs_1"])).expect("moved");
    assert_eq!(names(&store, &["docs_1"]), s(&["Papers"]));
    assert!(store.index().perm.contains_key("docs_1/Papers/x.txt"));
    assert!(matches!(store.move_item(&[], "docs_1", &s(&["docs_1", "Papers"])), Err(VaultError::IntoItself)));

    let found = store.index().find("PAP", 300);
    assert_eq!(
        found,
        vec![(s(&["docs_1"]), "Papers".to_owned(), true), (vec![], "Papers_1".to_owned(), false)]
    );
    assert_eq!(store.index().find("x", 300), vec![(s(&["docs_1", "Papers"]), "x.txt".to_owned(), false)]);
    assert_eq!(store.index().find("", 1).len(), 1);

    store.unpack_folder(&s(&["docs_1"]), "Papers").expect("unpacked");
    assert_eq!(names(&store, &["docs_1"]), s(&["x.txt"]));
    assert!(store.index().perm.contains_key("docs_1/x.txt"));

    let blobs_before = fs::read_dir(dir.path().join("vault")).expect("listed").count();
    let mut seen = Vec::new();
    store.delete(&[], &s(&["docs_1", "Papers_1"]), &mut |p| seen.push(p)).expect("deleted");
    assert_eq!(seen, vec![50, 100]);
    assert!(store.index().tree.is_empty());
    assert!(store.index().perm.is_empty());
    assert!(!kept.exists(), "a kept copy is wiped with its file");
    assert_eq!(fs::read_dir(dir.path().join("vault")).expect("listed").count(), blobs_before - 2);
}

#[test]
fn passwords_decoys_and_recovery_keys() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (mut store, first_key) = new_vault(dir.path());
    store.set_password("new pw").expect("changed");
    store.set_decoy_password(Some("decoy")).expect("set");
    assert!(store.has_decoy());
    let second_key = store.regenerate_recovery_key().expect("made");
    assert_ne!(first_key, second_key);
    store.new_folder(&[], "real stuff").expect("made");
    store.lock();

    assert_eq!(store.unlock("pw").expect("tried"), None);
    assert!(!store.unlock_with_recovery(&first_key).expect("tried"), "the old recovery key stops working");
    assert_eq!(store.unlock("decoy").expect("tried"), Some(Mode::Decoy));
    assert!(store.index().tree.is_empty(), "the decoy vault is separate");
    assert!(matches!(store.set_password("x"), Err(VaultError::NotReal)));
    assert!(matches!(store.regenerate_recovery_key(), Err(VaultError::NotReal)));
    store.new_folder(&[], "innocent").expect("made");
    store.lock();

    assert_eq!(store.unlock("new pw").expect("tried"), Some(Mode::Real));
    assert_eq!(names(&store, &[]), s(&["real stuff"]), "the decoy never touches the real index");
    store.set_decoy_password(None).expect("removed");
    assert!(!store.has_decoy());
    assert!(!dir.path().join("vault/.dmeta").exists());
    store.lock();
    assert_eq!(store.unlock("decoy").expect("tried"), None);
    assert!(store.unlock_with_recovery(&second_key).expect("tried"));

    let (mut fresh, _) = new_vault(&dir.path().join("second"));
    fresh.lock();
    let mut with_decoy = VaultStore::new(dir.path().join("third/vault"), dir.path().join("third/out"), 1);
    with_decoy.create("a", Some("b")).expect("created");
    with_decoy.lock();
    assert_eq!(with_decoy.unlock("b").expect("tried"), Some(Mode::Decoy));
    assert_eq!(
        serde_json::to_value(&with_decoy.index().tree).expect("json"),
        Value::Object(Default::default())
    );
}

fn wait_for(vault: &Vault, what: impl Fn(&Event) -> bool) -> Vec<Event> {
    let start = Instant::now();
    let mut seen = Vec::new();
    while start.elapsed() < Duration::from_secs(60) {
        let events = vault.take_events();
        let done = events.iter().any(&what);
        seen.extend(events);
        if done {
            return seen;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the vault thread did not answer: {seen:?}");
}

#[test]
fn the_vault_thread_answers_and_wakes_only_for_news() {
    let dir = tempfile::tempdir().expect("temp dir");
    let wakes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = wakes.clone();
    let store = VaultStore::new(dir.path().join("vault"), dir.path().join("out"), 1);
    let vault = Vault::start(
        store,
        Box::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }),
    )
    .expect("started");
    vault.send(Job::Create { password: Zeroizing::new("pw".into()), decoy: None });
    let events = wait_for(&vault, |e| matches!(e, Event::Created { .. }));
    assert!(
        matches!(&events[0], Event::Created { recovery_key, saved_to } if recovery_key.len() == 39 && saved_to.ends_with("vault_recovery.key"))
    );
    assert_eq!(vault.snapshot().mode, Some(Mode::Real));
    assert!(vault.snapshot().busy.is_none());

    let picture = dir.path().join("p.png");
    image::RgbaImage::from_pixel(10, 10, image::Rgba([0, 0, 255, 255])).save(&picture).expect("saved");
    vault.send(Job::Add { paths: vec![picture.clone()], at: vec![], move_them: false });
    wait_for(&vault, |e| *e == Event::Done(Finished::Added));
    assert!(vault.snapshot().index.tree.contains_key("p.png"));

    vault.send(Job::Thumbs { at: vec![], names: vec!["p.png".into()] });
    let start = Instant::now();
    while vault.snapshot().thumbs.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(30), "no thumbnail came");
        std::thread::sleep(Duration::from_millis(10));
    }

    vault.send(Job::Lock);
    wait_for(&vault, |e| *e == Event::Locked);
    assert_eq!(vault.snapshot().mode, None);
    assert!(vault.snapshot().thumbs.is_empty(), "thumbnails go with the key");
    assert!(vault.snapshot().index.tree.is_empty());

    vault.send(Job::Unlock(Zeroizing::new("nope".into())));
    wait_for(&vault, |e| *e == Event::WrongPassword);
    vault.send(Job::Unlock(Zeroizing::new("pw".into())));
    wait_for(&vault, |e| matches!(e, Event::Unlocked { mode: Mode::Real, upgraded: None }));

    vault.send(Job::Rename { at: vec![], name: "missing".into(), new_name: "x".into() });
    wait_for(&vault, |e| *e == Event::Done(Finished::Changed));
    vault.send(Job::Move { from: vec![], name: "p.png".into(), to: vec!["nowhere".into()] });
    let events = wait_for(&vault, |e| matches!(e, Event::Failed(_)));
    assert!(events.contains(&Event::Failed("nowhere is not in the vault".into())));

    // nothing asked, nothing woken
    std::thread::sleep(Duration::from_millis(100));
    let before = wakes.load(std::sync::atomic::Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(wakes.load(std::sync::atomic::Ordering::SeqCst), before);
    vault.finish();
}
