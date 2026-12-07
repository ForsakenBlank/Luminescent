#![allow(clippy::unwrap_used)]

//! The Prompt Log's history parsers against `fixtures/promptlog_cases`: fish, bash, zsh, PowerShell and the
//! command log read into the same commands and times as Python, and deleting rows writes the same file back.

use std::path::Path;

use jiff::tz::TimeZone;
use lum_core::history::{self, Kind};
use lum_fixtures::read_json;
use serde_json::Value;

fn kind(name: &str) -> Kind {
    match name {
        "fish" => Kind::Fish,
        "zsh" => Kind::Zsh,
        "powershell" => Kind::PowerShell,
        "log" => Kind::Log,
        _ => Kind::Bash,
    }
}

#[test]
fn every_history_reads_and_deletes_like_python() {
    let cases = read_json("promptlog_cases/cases.json");
    let dir = tempfile::tempdir().unwrap();
    for case in cases["cases"].as_array().unwrap() {
        let file = case["file"].as_str().unwrap();
        let text = lum_fixtures::read_text(&format!("promptlog_cases/{file}"));
        let kind = kind(case["kind"].as_str().unwrap());
        assert_eq!(kind.name(), case["kind"]);
        let path = dir.path().join(file);
        std::fs::write(&path, &text).unwrap();
        let entries = history::read_entries(&path, kind);
        let want = case["entries"].as_array().unwrap();
        assert_eq!(entries.len(), want.len(), "{file}");
        for (got, want) in entries.iter().zip(want) {
            assert_eq!(got.command, want["command"], "{file}");
            assert_eq!(got.raw, want["raw"], "{file}");
            let time = history::entry_time(kind, &got.raw, &TimeZone::UTC).map(|t| t.to_string());
            let want_time = want["time"].as_str().map(str::to_owned);
            assert_eq!(time, want_time, "{file}: {}", got.raw);
        }

        let keep: Vec<String> = entries.iter().step_by(2).map(|e| e.raw.clone()).collect();
        let kept: Vec<&Value> = case["delete_odd_rows"]["kept_raw"].as_array().unwrap().iter().collect();
        assert_eq!(keep, kept.iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>(), "{file}");
        history::write_entries(&path, &keep).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), case["delete_odd_rows"]["file_after"], "{file}");
        history::write_entries(&path, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), case["delete_all"], "{file}");
    }
}

#[test]
fn kinds_come_from_the_file_name() {
    let log = Path::new("/home/me/.config/Luminescent/data/command_log.txt");
    assert_eq!(history::kind_of(log, log), Kind::Log);
    assert_eq!(history::kind_of(Path::new("/x/fish/fish_history"), log), Kind::Fish);
    assert_eq!(history::kind_of(Path::new("/x/.zsh_history"), log), Kind::Zsh);
    assert_eq!(history::kind_of(Path::new("/x/PSReadLine/ConsoleHost_history.txt"), log), Kind::PowerShell);
    assert_eq!(history::kind_of(Path::new("/x/.bash_history"), log), Kind::Bash);
}

#[test]
fn rows_say_when_in_short() {
    let now = jiff::civil::date(2026, 11, 23).at(15, 0, 0, 0);
    assert_eq!(history::when_text(Some(jiff::civil::date(2026, 11, 23).at(9, 5, 0, 0)), now), "09:05");
    assert_eq!(history::when_text(Some(jiff::civil::date(2026, 3, 4).at(9, 5, 0, 0)), now), "4 Mar 09:05");
    assert_eq!(history::when_text(Some(jiff::civil::date(2024, 3, 4).at(9, 5, 0, 0)), now), "4 Mar 2024");
    assert_eq!(history::when_text(None, now), "");
}

#[test]
fn sources_list_what_exists_then_the_log() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join(".local/share/fish")).unwrap();
    std::fs::write(home.join(".local/share/fish/fish_history"), "").unwrap();
    std::fs::write(home.join(".zsh_history"), "").unwrap();
    let places = history::Places {
        home: home.clone(),
        histfile: Some(home.join(".zsh_history")),
        shell: "/usr/bin/zsh".into(),
        command_log: dir.path().join("command_log.txt"),
        ..history::Places::default()
    };
    let names: Vec<String> = history::sources(&places).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["fish", "zsh", "Launched by Luminescent"]);

    let pins = dir.path().join("promptlog.json");
    assert!(history::load_pins(&pins).is_empty());
    history::save_pins(&pins, &["ls -la".to_owned()]).unwrap();
    assert_eq!(std::fs::read_to_string(&pins).unwrap(), "{\n  \"pins\": [\n    \"ls -la\"\n  ]\n}");
    assert_eq!(history::load_pins(&pins), ["ls -la"]);
}
