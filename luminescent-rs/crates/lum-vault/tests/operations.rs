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
    assert_eq!(seen, vec![33, 66, 100], "three files of the same size");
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
    assert_eq!(fs::read_to_string(dir.path().join("out/folder/inner/c.txt")).expect("read"), "ccc");
    // as paths: Windows writes them with either slash
    let nested = store.index().perm["folder/inner/c.txt"].clone();
    assert_eq!(Path::new(nested.as_str().expect("a path")), dir.path().join("out/folder/inner/c.txt"));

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
    assert_eq!(seen.last(), Some(&100));
    assert!(store.index().tree.is_empty());
    assert!(store.index().perm.is_empty());
    assert!(!kept.exists(), "a kept copy is wiped with its file");
    assert_eq!(fs::read_dir(dir.path().join("vault")).expect("listed").count(), blobs_before - 2);
}

#[test]
fn the_decoy_password_differs_from_the_real_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = VaultStore::new(dir.path().join("vault"), dir.path().join("out"), 1);
    assert!(matches!(store.create("pw", Some("pw")), Err(VaultError::SamePassword)));
    assert!(!store.exists() && !store.has_parts_left(), "nothing was made");
    store.create("pw", None).expect("created");
    assert!(matches!(store.set_decoy_password(Some("pw")), Err(VaultError::SamePassword)));
    assert!(!store.has_decoy());
    store.set_decoy_password(Some("other")).expect("set");
    assert!(matches!(store.set_password("other"), Err(VaultError::SamePassword)));
    store.lock();
    assert_eq!(store.unlock("pw").expect("tried"), Some(Mode::Real), "the old password still works");
}

#[test]
fn names_that_are_paths_are_refused_and_folders_keep_their_shape() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (mut store, _) = new_vault(dir.path());
    let src = dir.path().join("x.txt");
    fs::write(&src, "x").expect("written");
    for bad in ["../x", "a/b", "..", "."] {
        assert!(matches!(store.new_folder(&[], bad), Err(VaultError::BadName(_))), "{bad}");
    }
    for (at, name) in [(&[][..], "a"), (&["a"], "b"), (&["a", "b"], "photos"), (&["a"], "photos")] {
        store.new_folder(&s(at), name).expect("made");
    }
    store.add_files(std::slice::from_ref(&src), &s(&["a", "b"]), false, &mut |_| {}).expect("added");
    assert!(matches!(store.rename(&s(&["a", "b"]), "x.txt", "../x"), Err(VaultError::BadName(_))));
    let out = store.decrypt_folder(&[], "a", true, &mut |_| {}).expect("decrypted");
    assert_eq!(out, dir.path().join("out/a"));
    assert!(out.join("b/x.txt").is_file() && out.join("b/photos").is_dir() && out.join("photos").is_dir());
    // the name is taken now
    let again = store.decrypt_folder(&[], "a", true, &mut |_| {}).expect("decrypted");
    assert_eq!(again, dir.path().join("out/a_1"));
    store.lock();
    assert!(!out.exists() && !again.exists());
}

#[cfg(unix)]
#[test]
fn a_failure_never_loses_a_file_or_a_copy() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("temp dir");
    let (mut store, _) = new_vault(dir.path());
    let src = dir.path().join("x.txt");
    fs::write(&src, "x").expect("written");
    store.add_files(std::slice::from_ref(&src), &[], false, &mut |_| {}).expect("added");
    let kept = store.decrypt_file(&[], "x.txt", false, None).expect("kept");
    let vault = dir.path().join("vault");
    let allow = |mode| fs::set_permissions(&vault, fs::Permissions::from_mode(mode)).expect("mode");
    allow(0o500);
    if fs::write(vault.join("probe"), "").is_ok() {
        // root writes anywhere
        return;
    }
    let (deleted, taken_back) =
        (store.delete(&[], &s(&["x.txt"]), &mut |_| {}), store.reencrypt(&[], "x.txt"));
    allow(0o700);
    assert!(deleted.is_err() && taken_back.is_err());
    assert_eq!(&*store.read_bytes(&[], "x.txt").expect("still there"), b"x");
    assert_eq!(store.index().perm_copy(&[], "x.txt"), Some(kept));
}

#[test]
fn a_saved_recovery_key_is_private_and_goes_with_its_key() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (mut store, key) = new_vault(dir.path());
    assert_eq!(store.renew_recovery_copy(&key), "");
    store.save_recovery_copy = true;
    let file = store.renew_recovery_copy(&key);
    assert_eq!(store.recovery_copy(), Some(file.clone().into()));
    assert!(fs::read_to_string(&file).expect("read").contains(&key));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&file).expect("there").permissions().mode() & 0o777, 0o600);
    }
    store.save_recovery_copy = false;
    let new = store.regenerate_recovery_key().expect("made");
    assert_eq!(store.renew_recovery_copy(&new), "");
    assert_eq!(store.recovery_copy(), None, "the old key opens nothing any more");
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
        matches!(&events[0], Event::Created { recovery_key, saved_to } if recovery_key.len() == 39 && saved_to.is_empty())
    );
    assert!(!dir.path().join("out/vault_recovery.key").exists(), "the key is not left lying about");
    assert_eq!(vault.snapshot().mode, Some(Mode::Real));
    assert!(vault.snapshot().busy.is_none());

    let picture = dir.path().join("p.png");
    image::RgbaImage::from_pixel(10, 10, image::Rgba([0, 0, 255, 255])).save(&picture).expect("saved");
    vault.send(Job::Add { paths: vec![picture.clone()], at: vec![], move_them: false });
    wait_for(&vault, |e| *e == Event::Done(Finished::Added { left_alone: 0 }));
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

fn open_vault(dir: &Path) -> VaultStore {
    let mut store =
        VaultStore::new(dir.join("vault"), dir.join("out"), 1).with_journal(dir.join("copies.json"));
    if store.exists() {
        assert_eq!(store.unlock("pw").expect("read"), Some(Mode::Real));
    } else {
        store.create("pw", None).expect("made");
    }
    store
}

fn with_note(dir: &Path) -> VaultStore {
    let mut store = open_vault(dir);
    fs::write(dir.join("note.txt"), "first").expect("written");
    store.add_files(&[dir.join("note.txt")], &[], false, &mut |_| {}).expect("added");
    store
}

fn note_in(store: &VaultStore) -> String {
    String::from_utf8(store.read_bytes(&[], "note.txt").expect("read").to_vec()).expect("text")
}

#[cfg(unix)]
#[test]
fn moving_a_folder_leaves_what_its_links_point_at_alone() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = open_vault(dir.path());
    let (src, outside) = (dir.path().join("src"), dir.path().join("outside"));
    fs::create_dir_all(src.join("deep")).expect("made");
    fs::create_dir_all(&outside).expect("made");
    fs::write(outside.join("keep.txt"), "mine").expect("written");
    fs::write(outside.join("twice.txt"), "two names").expect("written");
    fs::write(src.join("deep/a.txt"), "a").expect("written");
    symlink(outside.join("keep.txt"), src.join("link.txt")).expect("linked");
    symlink(&outside, src.join("deep/folder")).expect("linked");
    fs::hard_link(outside.join("twice.txt"), src.join("twice.txt")).expect("linked");
    store.add_files(std::slice::from_ref(&src), &[], true, &mut |_| {}).expect("added");
    assert_eq!(store.skipped, 2);
    assert_eq!(fs::read_to_string(outside.join("keep.txt")).expect("there"), "mine");
    assert_eq!(fs::read_to_string(outside.join("twice.txt")).expect("there"), "two names");
    assert!(!src.join("deep/a.txt").exists() && !src.join("twice.txt").exists(), "these moved in");
    assert!(src.join("link.txt").symlink_metadata().is_ok(), "the links are still there");
    assert!(store.index().node(&["src".into(), "deep".into()]).expect("folder").contains_key("a.txt"));
}

#[test]
fn the_vault_does_not_swallow_itself() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = open_vault(dir.path());
    for own in [dir.path().to_path_buf(), dir.path().join("vault"), dir.path().join("out")] {
        let refused = store.add_files(&[own], &[], true, &mut |_| {});
        assert!(matches!(refused, Err(VaultError::OwnFolder(_))));
    }
    assert!(dir.path().join("vault/.master").exists());
}

#[test]
fn edits_to_an_opened_file_go_back_in_when_the_vault_locks() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = with_note(dir.path());
    let copy = store.decrypt_file(&[], "note.txt", true, None).expect("opened");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&copy).expect("there").permissions().mode() & 0o777, 0o600);
    }
    fs::write(&copy, "second").expect("edited");
    store.lock();
    assert!(!copy.exists() && !dir.path().join("copies.json").exists());
    let mut store = open_vault(dir.path());
    assert_eq!(note_in(&store), "second");

    store.save_edits = false;
    let copy = store.decrypt_file(&[], "note.txt", true, None).expect("opened");
    fs::write(&copy, "third").expect("edited");
    store.lock();
    assert!(!copy.exists());
    assert_eq!(note_in(&open_vault(dir.path())), "second", "switched off");
}

#[test]
fn a_crash_leaves_no_copy_behind_and_loses_no_edit() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = with_note(dir.path());
    let same = store.decrypt_file(&[], "note.txt", true, None).expect("opened");
    let edited = store.decrypt_file(&[], "note.txt", true, None).expect("opened");
    fs::write(&edited, "edited before the crash").expect("edited");
    std::mem::forget(store);
    lum_vault::wipe_left_behind(&dir.path().join("copies.json"), 1);
    assert!(!same.exists(), "nothing in it that is not in the vault");
    assert!(edited.exists(), "the edits are nowhere else yet");
    let mut store = open_vault(dir.path());
    store.lock();
    assert!(!edited.exists());
    assert_eq!(note_in(&open_vault(dir.path())), "edited before the crash");
}

#[test]
fn folders_made_for_temporary_copies_go_too() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = open_vault(dir.path());
    fs::create_dir_all(dir.path().join("private")).expect("made");
    fs::write(dir.path().join("private/a.txt"), "a").expect("written");
    store.add_files(&[dir.path().join("private")], &[], false, &mut |_| {}).expect("added");
    store.decrypt_folder(&[], "private", true, &mut |_| {}).expect("decrypted");
    assert!(dir.path().join("out/private/a.txt").exists());
    store.lock();
    assert!(!dir.path().join("out/private").exists(), "its name is the vault's business");
}

#[test]
fn a_damaged_index_comes_back_and_a_lost_one_can_be_searched_for() {
    let dir = tempfile::tempdir().expect("temp dir");
    drop(with_note(dir.path()));
    let index = dir.path().join("vault/.meta");
    fs::write(&index, b"nonsense").expect("damaged");
    let store = open_vault(dir.path());
    assert!(store.warning.as_ref().is_some_and(|w| w.contains("second copy")), "{:?}", store.warning);
    assert_eq!(note_in(&store), "first");
    drop(store);

    fs::remove_file(&index).expect("gone");
    fs::remove_file(dir.path().join("vault/.meta.bak")).expect("gone");
    let mut store = open_vault(dir.path());
    assert!(store.index().tree.is_empty() && store.warning.is_some());
    assert_eq!(store.recover_lost(&mut |_| {}).expect("searched"), 1);
    assert_eq!(&**store.read_bytes(&["Recovered".into()], "file.txt").expect("read"), b"first");
    assert_eq!(store.recover_lost(&mut |_| {}).expect("searched"), 0);
}

#[test]
fn a_vault_without_its_key_file_is_not_made_anew() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut store = VaultStore::new(dir.path().join("vault"), dir.path().join("out"), 1);
    let recovery = store.create("pw", None).expect("made");
    fs::write(dir.path().join("note.txt"), "first").expect("written");
    store.add_files(&[dir.path().join("note.txt")], &[], false, &mut |_| {}).expect("added");
    store.lock();
    fs::remove_file(dir.path().join("vault/.master")).expect("gone");
    assert!(!store.exists() && store.has_parts_left());
    assert!(matches!(store.create("new", None), Err(VaultError::PartsLeft)));
    assert!(store.unlock_with_recovery(&recovery).expect("read"));
    store.set_password("again").expect("saved");
    assert_eq!(note_in(&store), "first");
    store.lock();
    assert_eq!(store.unlock("again").expect("read"), Some(Mode::Real));
}

#[test]
fn a_folder_goes_back_in_as_a_whole_and_says_how_big_its_files_are() {
    let dir = tempfile::tempdir().expect("temp");
    let trip = dir.path().join("trip");
    std::fs::create_dir_all(trip.join("day 2")).expect("made");
    std::fs::write(trip.join("a.txt"), "aaaa").expect("written");
    std::fs::write(trip.join("day 2/b.txt"), vec![b'b'; 96]).expect("written");
    let out = dir.path().join("out");
    let mut store = VaultStore::new(dir.path().join("vault"), &out, 0);
    store.create("pw", None).expect("made");
    let mut seen = Vec::new();
    store.add_files(&[trip], &[], false, &mut |p| seen.push(p)).expect("added");
    assert_eq!(seen.last(), Some(&100));
    assert!(seen.iter().any(|p| *p < 10 || (90..100).contains(p)), "by size, not by number: {seen:?}");
    let mut sizes: Vec<u64> = store.facts().values().map(|f| f.size).collect();
    sizes.sort();
    assert_eq!(sizes, [4, 96]);

    let to = store.decrypt_folder(&[], "trip", false, &mut |_| {}).expect("decrypted");
    std::fs::write(to.join("day 2/b.txt"), "changed").expect("written");
    std::fs::write(out.join("mine.txt"), "x").expect("written");
    assert_eq!(store.index().kept_under(&[], "trip").len(), 2);
    let written = store.reencrypt_all(&[], &s(&["trip"]), &mut |_| {}).expect("taken back");
    assert_eq!(written.len(), 2);
    assert!(!to.exists() && out.join("mine.txt").exists());
    assert!(store.index().perm.is_empty());
    assert_eq!(&**store.read_bytes(&s(&["trip", "day 2"]), "b.txt").expect("read"), b"changed");
}
