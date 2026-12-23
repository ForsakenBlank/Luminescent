#![allow(clippy::unwrap_used)]

//! `fixtures/hyprbinds_cases`: the Python app's tokens, parsed calls, listed binds and the exact text every edit
//! writes (or the error it gives), on temporary copies of a sample config. Hyprland is a stand-in that counts
//! reloads and reports config errors when asked to.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};

use lum_fixtures::{read_json, read_text};
use lum_hypr::hyprbinds::{self, Bind, Hyprland, OwnBind, Places, lex, list, parse};
use serde_json::{Value, json};

const FILES: [&str; 4] = ["hyprland.lua", "variables.lua", "binds.lua", "hyprland.conf"];

fn cases() -> Value {
    read_json("hyprbinds_cases/cases.json")
}

#[derive(Default)]
struct FakeHypr {
    errors: RefCell<Vec<String>>,
    /// Errors the config had before anything was changed.
    standing: Vec<String>,
    reloads: Cell<usize>,
}

impl Hyprland for FakeHypr {
    fn reload(&self) {
        self.reloads.set(self.reloads.get() + 1);
    }

    fn config_errors(&self) -> Vec<String> {
        // they come with the change
        if self.reloads.get() == 0 { self.standing.clone() } else { self.errors.borrow().clone() }
    }
}

struct Sample {
    _dir: tempfile::TempDir,
    places: Places,
}

impl Sample {
    fn new() -> Sample {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("hypr");
        fs::create_dir_all(&config).unwrap();
        for name in FILES {
            fs::write(config.join(name), read_text(&format!("hyprbinds_cases/{name}"))).unwrap();
        }
        let places = Places { config, backups: dir.path().join("hypr-backups") };
        Sample { _dir: dir, places }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.places.config.join(name)
    }

    /// What Hyprland reported, with the Lua function's file moved to this copy of the config.
    fn runtime(&self) -> Vec<Value> {
        let mut binds = read_json("hyprbinds_cases/runtime_binds.json").as_array().unwrap().clone();
        for b in &mut binds {
            if b["lua"]["kind"] == "L" {
                b["lua"]["source"] = json!(self.file("binds.lua").to_string_lossy());
            }
        }
        binds
    }

    fn own() -> Vec<OwnBind> {
        cases()["luminescent_binds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| {
                let combo = b[0].as_str().unwrap().to_owned();
                OwnBind {
                    keys: hyprland_keys(&combo),
                    combo,
                    owner: b[1].as_str().unwrap().to_owned(),
                    label: b[2].as_str().unwrap().to_owned(),
                }
            })
            .collect()
    }

    fn rows(&self) -> Vec<Bind> {
        hyprbinds::load(&self.places.config, &self.runtime(), &Sample::own())
    }
}

/// `hotkeys.to_hyprland` for the three combos the fixture uses (lum-platform does it for real; it sits above
/// this crate).
fn hyprland_keys(combo: &str) -> Vec<String> {
    match combo {
        "ctrl+shift+space" => vec!["CTRL + SHIFT + space".into()],
        "alt" => vec!["ALT + Alt_L".into(), "ALT + Alt_R".into()],
        "super+c" => vec!["SUPER + c".into()],
        other => panic!("no keys for {other}"),
    }
}

#[test]
fn tokens_match() {
    for case in cases()["tokens"].as_array().unwrap() {
        let got: Vec<Value> = lex::tokenize(case["src"].as_str().unwrap())
            .iter()
            .map(|t| json!([t.kind.name(), t.text, t.line]))
            .collect();
        assert_eq!(Value::Array(got), case["tokens"], "{}", case["src"]);
    }
}

#[test]
fn files_and_calls_match() {
    let sample = Sample::new();
    let cases = cases();
    let order: Vec<String> = parse::config_files(&sample.places.config)
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(json!(order), cases["files_in_order"]);
    for (path, want) in
        parse::config_files(&sample.places.config).iter().zip(cases["parsed"].as_array().unwrap())
    {
        let parsed = parse::parse_file(path, &Default::default()).unwrap();
        assert_eq!(json!(parsed.variables), want["variables"], "{}", path.display());
        assert_eq!(json!(parsed.globals), want["globals"], "{}", path.display());
        let calls = want["calls"].as_array().unwrap();
        assert_eq!(parsed.calls.len(), calls.len(), "{}", path.display());
        for (call, want) in parsed.calls.iter().zip(calls) {
            let args: Vec<&str> = (0..call.args.len()).map(|i| call.arg_text(i)).collect();
            assert_eq!(json!(args), want["args"]);
            assert_eq!(call.line, want["line"].as_u64().unwrap() as usize);
            assert_eq!(call.end_line, want["end_line"].as_u64().unwrap() as usize);
            assert_eq!(call.in_loop, want["in_loop"]);
            assert_eq!(json!(call.keys_text(0)), want["keys"], "{args:?}");
            let (mods, key) = list::static_keys(call, 0).unwrap();
            assert_eq!(json!([mods, key]), want["static_keys"], "{args:?}");
            assert_eq!(list::dispatcher(call).0, want["dispatcher"]);
        }
    }
}

#[test]
fn binds_are_listed_like_python() {
    let sample = Sample::new();
    let rows = sample.rows();
    let want = cases()["listed"].as_array().unwrap().clone();
    assert_eq!(rows.len(), want.len());
    for (row, want) in rows.iter().zip(&want) {
        let mut want = want.clone();
        if want["keys"] == "SUPER + 1" {
            // "1" and "code:10" are one key: Python did not see that clash
            want["conflict"] = json!(true);
        }
        let file = row.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let got = json!({
            "keys": row.keys, "mods": row.mods, "key": row.key, "action": row.action, "detail": row.detail,
            "origin": row.origin, "owner": row.owner, "file": file, "line": row.line, "flags": row.flags,
            "release": row.release, "conflict": row.conflict, "editable": row.editable(), "combo": row.combo,
            "runs_command": hyprbinds::runs_command(row),
        });
        assert_eq!(got, want);
    }
}

#[test]
fn conf_lines_are_found() {
    let sample = Sample::new();
    for case in cases()["find_conf_line"].as_array().unwrap() {
        let mods: Vec<String> =
            case["mods"].as_array().unwrap().iter().map(|m| m.as_str().unwrap().to_owned()).collect();
        let (path, line) = hyprbinds::find_conf_line(
            &sample.places.config,
            case["key"].as_str().unwrap(),
            &mods,
            case["arg"].as_str().unwrap(),
        );
        let base = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        assert_eq!(json!([base, line]), case["found"], "{case}");
    }
}

fn by<'a>(rows: &'a [Bind], keys: &str) -> &'a Bind {
    rows.iter().find(|b| b.keys == keys && b.origin == "hyprland").unwrap()
}

fn backups(sample: &Sample) -> Vec<String> {
    let Ok(entries) = fs::read_dir(&sample.places.backups) else { return Vec::new() };
    entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

fn check_files(sample: &Sample, case: &Value) {
    for name in FILES {
        let now = fs::read_to_string(sample.file(name)).unwrap();
        match case["files_after"].get(name) {
            Some(want) => assert_eq!(now, want.as_str().unwrap(), "{}: {name}", case["name"]),
            None => assert_eq!(
                now,
                read_text(&format!("hyprbinds_cases/{name}")),
                "{}: {name} should be untouched",
                case["name"]
            ),
        }
    }
}

#[test]
fn edits_write_what_python_wrote() {
    let cases = cases();
    for case in cases["edits"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let sample = Sample::new();
        let hypr = FakeHypr::default();
        let rows = sample.rows();
        let places = &sample.places;
        let result = match name {
            "change keys keeps the mainMod .. form" => {
                hyprbinds::change_keys(&hypr, places, by(&rows, "SUPER + C"), "SUPER + SHIFT + C")
            }
            "change keys to another modifier" => {
                hyprbinds::change_keys(&hypr, places, by(&rows, "SUPER + C"), "ALT + C")
            }
            "edit keys and command" => hyprbinds::edit(
                &hypr,
                places,
                by(&rows, "SUPER + Q"),
                Some("SUPER + RETURN"),
                Some("foot \"-e\" htop"),
            ),
            "delete comments the call out" => {
                hyprbinds::delete(&hypr, places, by(&rows, "SUPER + SHIFT + E"))
            }
            "delete refuses a shared line" => hyprbinds::delete(&hypr, places, by(&rows, "SUPER + D")),
            "delete refuses a loop" => hyprbinds::delete(&hypr, places, by(&rows, "SUPER + 2")),
            "add goes to the file with most binds" => {
                hyprbinds::add(&hypr, places, "SUPER + N", "notify-send \"hi\"")
            }
            "file changed since it was listed" => {
                let bind = by(&rows, "SUPER + C");
                let mut text = fs::read_to_string(sample.file("binds.lua")).unwrap();
                text.push_str("-- changed\n");
                fs::write(sample.file("binds.lua"), text).unwrap();
                hyprbinds::change_keys(&hypr, places, bind, "SUPER + X")
            }
            "Hyprland reports an error: the old file is put back" => {
                hypr.errors.borrow_mut().push("binds.lua:3: syntax error".into());
                hyprbinds::change_keys(&hypr, places, by(&rows, "SUPER + C"), "SUPER + X")
            }
            other => panic!("no case {other}"),
        };
        assert_eq!(result.err().unwrap_or_default(), case["error"].as_str().unwrap(), "{name}");
        check_files(&sample, case);
        let wrote = hypr.reloads.get() > 0;
        if wrote {
            // every write kept the file as it was first
            let kept = backups(&sample);
            assert_eq!(kept.len(), 1, "{name}: {kept:?}");
            let base = kept[0].split('.').take(2).collect::<Vec<_>>().join(".");
            assert!(FILES.contains(&base.as_str()), "{name}: {kept:?}");
        } else {
            assert!(backups(&sample).is_empty(), "{name}: a refused edit kept a backup");
        }
        if name.starts_with("Hyprland reports") {
            assert_eq!(hypr.reloads.get(), 2, "reloaded with the change, then without it");
        }
    }
}

#[test]
fn a_mistake_that_was_there_before_does_not_undo_an_edit() {
    let sample = Sample::new();
    let binds = sample.file("binds.lua");
    let before = fs::read_to_string(&binds).unwrap();
    let rows = sample.rows();
    let old = "rules.lua:12: unknown rule".to_owned();
    // the same mistake, a line further down after the edit
    let hypr = FakeHypr {
        standing: vec![old],
        errors: RefCell::new(vec!["rules.lua:13: unknown rule".into()]),
        ..Default::default()
    };
    hyprbinds::change_keys(&hypr, &sample.places, by(&rows, "SUPER + C"), "SUPER + X").unwrap();
    assert_ne!(fs::read_to_string(&binds).unwrap(), before, "the edit is kept");
    assert_eq!(hypr.reloads.get(), 1);

    let kept = fs::read_to_string(&binds).unwrap();
    let rows = sample.rows();
    let hypr = FakeHypr {
        standing: vec!["rules.lua:13: unknown rule".into()],
        errors: RefCell::new(vec!["rules.lua:13: unknown rule".into(), "binds.lua:3: syntax error".into()]),
        ..Default::default()
    };
    let said =
        hyprbinds::change_keys(&hypr, &sample.places, by(&rows, "SUPER + Q"), "SUPER + Y").unwrap_err();
    assert!(said.contains("syntax error") && !said.contains("unknown rule"), "only the new one: {said}");
    assert_eq!(fs::read_to_string(&binds).unwrap(), kept);
}

#[test]
fn the_added_mark_matches() {
    assert_eq!(cases()["added_mark"], hyprbinds::ADDED_MARK);
    assert!(Path::new(&lum_fixtures::path("hyprbinds_cases/binds.lua")).is_file());
}

#[test]
fn a_new_command_leaves_the_keys_as_they_are_written() {
    let sample = Sample::new();
    let binds = sample.file("binds.lua");
    let before = fs::read_to_string(&binds).unwrap();
    let rows = sample.rows();
    let bind = by(&rows, "SUPER + Q");
    hyprbinds::edit(&FakeHypr::default(), &sample.places, bind, None, Some("new")).unwrap();
    let after = fs::read_to_string(&binds).unwrap();
    assert_ne!(before, after);
    assert!(after.contains("hl.bind(mainMod .. \" + Q\", hl.dsp.exec_cmd(\"new\"))"), "{after}");
}
