//! The dashboard store against the Python app's `_load` (fixtures/dashboard_migration_cases.json) and the
//! sample home's real file.

#![allow(clippy::unwrap_used)]

use std::fs;

use lum_core::dashboard::{DashboardStore, ToolSource, snap_to};
use serde_json::{Map, Value, json};

/// Python's ids are random, so a generated one (ten hex digits) is compared as a placeholder.
fn mask_ids(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, v) in map.iter_mut() {
                match v.as_str() {
                    Some(id)
                        if key == "id" && id.len() == 10 && id.chars().all(|c| c.is_ascii_hexdigit()) =>
                    {
                        *v = json!("<id>");
                    }
                    _ => mask_ids(v),
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(mask_ids),
        _ => {}
    }
}

fn masked(map: &Map<String, Value>) -> Value {
    let mut value = Value::Object(map.clone());
    mask_ids(&mut value);
    value
}

fn tools(fake: &Value) -> Vec<ToolSource> {
    fake.as_object()
        .unwrap()
        .iter()
        .map(|(key, m)| ToolSource {
            key: key.clone(),
            icon: m["icon"].as_str().unwrap().to_owned(),
            actions: m["actions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| (a[0].as_str().unwrap().to_owned(), a[1].as_str().unwrap().to_owned()))
                .collect(),
        })
        .collect()
}

#[test]
fn every_migration_case_matches_the_python_load() {
    let doc = lum_fixtures::read_json("dashboard_migration_cases.json");
    let sources = tools(&doc["fake_modules"]);
    for case in doc["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dashboard.json");
        if !case["saved"].is_null() {
            fs::write(&path, case["saved"].to_string()).unwrap();
        }
        let raw = case["raw_settings"].as_object().cloned().unwrap_or_default();
        let store = DashboardStore::load(&path, &sources, &raw);
        assert_eq!(
            masked(store.document()),
            {
                let mut expected = case["result"].clone();
                mask_ids(&mut expected);
                expected
            },
            "{name}"
        );
    }
}

#[test]
fn a_first_start_writes_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboard.json");
    let _ = DashboardStore::load(&path, &[], &Map::new());
    let written: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(written["layout"], 3);
    assert_eq!(written["boards"][0]["tabs"][0]["id"], "tools");
}

#[test]
fn the_sample_home_dashboard_round_trips_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboard.json");
    let before = lum_fixtures::read_text("sample_home/data/dashboard.json");
    fs::write(&path, &before).unwrap();
    let store = DashboardStore::load(&path, &[], &Map::new());
    store.save();
    store.flush();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

fn store_with(json_text: &str) -> (tempfile::TempDir, DashboardStore) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dashboard.json");
    fs::write(&path, json_text).unwrap();
    let mut n = 0;
    let ids = Box::new(move || {
        n += 1;
        format!("{n:010x}")
    });
    let store = DashboardStore::load_with(&path, &[], &Map::new(), ids);
    (dir, store)
}

const TWO_BOXES: &str = r#"{"layout": 3, "active": "main", "boards": [{"id": "main", "name": "Main", "tabs": [
  {"id": "a", "title": "A", "items": [{"id": "i1", "name": "One", "hotkey": "ctrl+1"}, {"id": "i2", "name": "Two"},
     {"id": "i3", "name": "Three", "kind": "group", "group": ["i1", "i2"]}]},
  {"id": "b", "title": "B", "items": []}]}]}"#;

fn names(store: &DashboardStore, tab: &str) -> Vec<String> {
    store.tab(tab).unwrap().items().map(|i| i.name().to_owned()).collect()
}

#[test]
fn items_move_within_a_box_and_between_boxes() {
    let (_dir, mut store) = store_with(TWO_BOXES);
    store.move_item("i1", "", 1, -1);
    assert_eq!(names(&store, "a"), ["Two", "One", "Three"]);
    store.move_item("i1", "", -5, -1);
    assert_eq!(names(&store, "a"), ["Two", "One", "Three"], "out of range does nothing");
    // dropped below the last row: the list shrank above the drop point, so it still ends up last
    store.move_item("i2", "", 0, 3);
    assert_eq!(names(&store, "a"), ["One", "Three", "Two"]);
    store.move_item("i3", "b", 0, -1);
    assert_eq!(names(&store, "b"), ["Three"]);
    store.move_item("i1", "b", 0, 0);
    assert_eq!(names(&store, "b"), ["One", "Three"]);
}

#[test]
fn deleting_an_item_takes_it_out_of_groups() {
    let (_dir, mut store) = store_with(TWO_BOXES);
    store.delete_item("i1");
    let group = store.find_item("i3").unwrap().1.group();
    assert_eq!(group, ["i2"]);
}

#[test]
fn a_copied_board_gets_new_ids_and_no_hotkeys() {
    let (_dir, mut store) = store_with(TWO_BOXES);
    let copy = store.add_board("Work", "main", false, &[]);
    assert_eq!(store.active_id(), copy);
    let board = store.board(&copy).unwrap();
    let ids: Vec<&str> = board.tabs().map(|t| t.id()).collect();
    assert!(!ids.contains(&"a") && !ids.contains(&"b"));
    let first = board.tabs().next().unwrap().items().next().unwrap();
    assert_ne!(first.id(), "i1");
    assert_eq!(first.hotkey(), "");
    assert_eq!(store.board_count(), 2);
}

#[test]
fn screens_follow_their_board_and_the_last_board_stays() {
    let (_dir, mut store) = store_with(TWO_BOXES);
    let second = store.add_board("Second", "", true, &[]);
    store.set_screen_board("DP-1", &second);
    assert_eq!(store.screen_board("DP-1").unwrap().id(), second);
    assert_eq!(store.pinned_screens(&second), ["DP-1"]);
    store.delete_board(&second);
    assert!(store.screen_board("DP-1").is_none());
    assert_eq!(store.active_id(), "main");
    store.delete_board("main");
    assert_eq!(store.board_count(), 1, "the last board can not go");
}

#[test]
fn files_dropped_in_become_named_items() {
    let (dir, mut store) = store_with(TWO_BOXES);
    let file = dir.path().join("backup.sh");
    fs::write(&file, "").unwrap();
    let folder = dir.path().join("Games");
    fs::create_dir(&folder).unwrap();
    let paths = [file.to_string_lossy().into_owned(), format!("{}/", folder.display())];
    store.add_paths("b", &paths, -1, &|_| None);
    assert_eq!(names(&store, "b"), ["backup", "Games"]);
    assert_eq!(store.tab("b").unwrap().items().nth(1).unwrap().path(), folder.to_string_lossy());
}

#[test]
fn hotkey_users_name_the_item() {
    let (_dir, store) = store_with(TWO_BOXES);
    let users = store.hotkey_users("", &|c| c.to_lowercase());
    assert_eq!(users["ctrl+1"], "Dashboard → A → One");
    assert!(store.hotkey_users("i1", &|c| c.to_owned()).is_empty());
}

#[test]
fn snapping_rounds_halves_to_even_like_python() {
    assert_eq!(snap_to(4.0, 8), 0);
    assert_eq!(snap_to(12.0, 8), 16);
    assert_eq!(snap_to(20.0, 8), 16);
    assert_eq!(snap_to(5.5, 0), 6);
    assert_eq!(snap_to(6.5, 1), 6);
}

#[test]
fn a_picture_box_keeps_its_own_gif_speed_and_the_python_keys() {
    let text = r#"{"layout": 3, "active": "main", "boards": [{"id": "main", "name": "Main", "tabs": [
      {"id": "p", "kind": "picture", "title": "Cat", "path": "/x/cat.gif", "x": 0, "y": 0, "w": 200, "h": 100,
       "frame": "panel", "fit": "fit", "radius": 12, "opacity": 1.0, "title_bar": false, "collapsed": false,
       "screen": "", "items": [], "from_a_newer_app": [1, 2]}]}]}"#;
    let (dir, mut store) = store_with(text);
    assert_eq!(store.tab("p").unwrap().gif_speed(), None, "no speed of its own until one is set");
    store.set_geometry("p", &[("gif_speed", json!(0.5))]);
    assert_eq!(store.tab("p").unwrap().gif_speed(), Some(0.5));
    store.set_geometry("p", &[("gif_speed", Value::Null)]);
    assert_eq!(store.tab("p").unwrap().gif_speed(), None, "back to the setting's speed");
    store.set_geometry("p", &[("gif_speed", json!(0.0))]);
    store.flush();
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(dir.path().join("dashboard.json")).unwrap()).unwrap();
    let tab = &saved["boards"][0]["tabs"][0];
    assert_eq!(tab["gif_speed"], json!(0.0), "Paused is its own value");
    assert_eq!(tab["from_a_newer_app"], json!([1, 2]), "keys it does not know stay");
    assert_eq!(tab["path"], "/x/cat.gif");
}

#[test]
fn every_dashboard_has_its_own_tools_box() {
    let json = r#"{"layout": 2, "active": "a", "boards": [
        {"id": "a", "name": "One", "tabs": [{"id": "tools", "title": "Tools", "x": 16, "y": 16, "items": []}]},
        {"id": "b", "name": "Two", "tabs": [{"id": "tools", "title": "Tools", "x": 500, "y": 16, "items": []}]}]}"#;
    // a file from before: both boxes have the same id
    let (_dir, mut store) = store_with(json);
    let boxes = |store: &DashboardStore, board: &str| -> Vec<String> {
        store.board(board).unwrap().tabs().map(|t| t.id().to_owned()).collect()
    };
    let (one, two) = (boxes(&store, "a"), boxes(&store, "b"));
    assert_eq!(one, ["tools"]);
    assert_ne!(one, two);
    assert!(store.board("b").unwrap().has_tools(), "it is still the Tools box");
    store.rename_tab(&two[0], "Second");
    assert_eq!(store.tab("tools").unwrap().title(), "Tools", "the first one is left alone");

    let copy = store.add_board("Copy", "a", false, &[]);
    assert_ne!(boxes(&store, &copy), one);
    assert!(store.board(&copy).unwrap().has_tools());
    let empty = store.add_board("Empty", "", true, &[]);
    store.restore_tools(&[], 0, 0, &empty, "");
    assert_ne!(boxes(&store, &empty), one);
    store.restore_tools(&[], 0, 0, &empty, "");
    assert_eq!(boxes(&store, &empty).len(), 1, "only one each");
}

fn group(store: &DashboardStore, item: &str) -> Vec<String> {
    store
        .find_item(item)
        .map(|(_, i)| i.group().iter().map(|g| (*g).to_owned()).collect())
        .unwrap_or_default()
}

#[test]
fn sorting_leaves_headings_and_separators_where_they_are() {
    let (_dir, mut store) = store_with(
        r#"{"layout": 3, "active": "m", "boards": [{"id": "m", "name": "M", "tabs": [{"id": "t", "title": "T", "items": [
            {"id": "1", "name": "pear"}, {"id": "2", "name": "Apple"}, {"id": "3", "kind": "heading", "name": "Work"},
            {"id": "4", "name": "zed"}, {"id": "5", "name": "code"}, {"id": "6", "kind": "separator"},
            {"id": "7", "name": "b"}, {"id": "8", "name": "a"}]}]}]}"#,
    );
    store.sort_tab("t");
    assert_eq!(names(&store, "t"), ["Apple", "pear", "Work", "code", "zed", "", "a", "b"]);
}

#[test]
fn a_copied_boards_group_runs_the_copies_and_loses_what_is_deleted() {
    let (_dir, mut store) = store_with(
        r#"{"layout": 3, "active": "m", "boards": [{"id": "m", "name": "M", "tabs": [
            {"id": "t", "title": "T", "items": [{"id": "a", "name": "A"}, {"id": "g", "kind": "group", "name": "G", "group": ["a", "b"]}]},
            {"id": "u", "title": "U", "items": [{"id": "b", "name": "B"}]}]}]}"#,
    );
    let copy = store.add_board("Copy", "m", false, &[]);
    let board = store.board(&copy).expect("the copy");
    let own: Vec<String> =
        board.tabs().flat_map(|t| t.items().map(|i| i.id().to_owned()).collect::<Vec<_>>()).collect();
    let copied = group(&store, &own[1]);
    assert_eq!(copied, [own[0].clone(), own[2].clone()], "its own A and B");
    assert_eq!(group(&store, "g"), ["a", "b"]);
    store.delete_tabs(&["u".to_owned()]);
    assert_eq!(group(&store, "g"), ["a"]);
    store.delete_board("m");
    assert_eq!(group(&store, &own[1]), copied, "the copy needs nothing of the first one");
}

const WITH_A_GROUP: &str = r#"{"layout": 3, "active": "m", "boards": [{"id": "m", "name": "M", "tabs": [
    {"id": "t", "title": "T", "x": 10, "items": [{"id": "a", "name": "A", "hotkey": "ctrl+1"},
        {"id": "g", "kind": "group", "name": "G", "group": ["a", "b"]}]},
    {"id": "u", "title": "U", "items": [{"id": "b", "name": "B", "hotkey": "ctrl+2"}]}]}]}"#;

#[test]
fn changes_can_be_undone_and_done_again() {
    let (_dir, mut store) = store_with(WITH_A_GROUP);
    let change =
        |store: &mut DashboardStore, label: &str, kind: Option<&str>, f: &dyn Fn(&mut DashboardStore)| {
            let before = store.snapshot();
            f(store);
            store.record(before, label, kind.map(str::to_owned), 3)
        };
    assert!(change(&mut store, "Deleted U", None, &|s| s.delete_tabs(&["u".to_owned()])));
    assert_eq!(group(&store, "g"), ["a"]);
    store.set_geometry("t", &[("collapsed", json!(true))]);
    assert_eq!(store.undo(), Some("Deleted U".to_owned()));
    assert_eq!(
        (names(&store, "u"), group(&store, "g")),
        (vec!["B".to_owned()], vec!["a".into(), "b".into()])
    );
    assert!(store.tab("t").expect("there").collapsed(), "folding is not a change to undo");
    assert_eq!(store.redo(), Some("Deleted U".to_owned()));
    assert!(store.tab("u").is_none());

    assert!(!change(&mut store, "Nothing", None, &|_| {}), "nothing happened");
    assert!(!change(&mut store, "Folded", None, &|s| s.set_geometry("t", &[("collapsed", json!(false))])));
    for x in [11, 12, 13] {
        change(&mut store, "Moved T", Some("move:t"), &|s| s.set_geometry("t", &[("x", json!(x))]));
    }
    assert_eq!(store.undo_label(), Some("Moved T"));
    store.undo();
    assert_eq!(store.tab("t").expect("there").x(), 10, "three steps of an arrow key are one");
    for name in ["1", "2", "3", "4"] {
        change(&mut store, name, None, &|s| s.rename_tab("t", name));
    }
    assert_eq!(store.redo_label(), None, "a new change ends what could be done again");
    let undone: Vec<String> = std::iter::from_fn(|| store.undo()).collect();
    assert_eq!(undone, ["4", "3", "2"], "no more than was asked for");
}

#[test]
fn a_dashboard_goes_into_a_file_and_comes_back_as_a_new_one() {
    let (_dir, mut store) = store_with(WITH_A_GROUP);
    let text = store.export_board("m").expect("a file");
    assert_eq!(store.import_board(&text, &|combo| combo == "ctrl+1"), Ok("M".to_owned()));
    let board = store.active_board();
    assert_ne!(board.id(), "m");
    let own: Vec<(String, String)> = board
        .tabs()
        .flat_map(|t| t.items().map(|i| (i.id().to_owned(), i.hotkey().to_owned())).collect::<Vec<_>>())
        .collect();
    assert_eq!(own.iter().map(|(_, h)| h.as_str()).collect::<Vec<_>>(), ["", "", "ctrl+2"]);
    assert_eq!(group(&store, &own[1].0), [own[0].0.clone(), own[2].0.clone()], "it runs its own items");
    assert_eq!(group(&store, "g"), ["a", "b"], "the first one is as it was");
    let script =
        r#"{"lumdash": 1, "tabs": [{"kind": "widget", "widget": "script", "script": {"command": "rm x"}}]}"#;
    store.import_board(script, &|_| false).expect("a board");
    let asks = store.active_board().tabs().all(|t| t.0["script"]["ask"] == true);
    assert!(asks, "somebody else's script does not run by itself");
    for wrong in ["", "[]", "{\"tabs\": []}", "{\"lumdash\": 1}"] {
        assert!(store.import_board(wrong, &|_| false).is_err(), "{wrong:?}");
    }
}
