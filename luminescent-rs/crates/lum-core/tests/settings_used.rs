//! Every option in Settings does something and says what it does. An option can lose its last reader in a rewrite
//! without any test noticing: the theme crossfade did, and its tick box stayed.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};

use lum_core::settings::{FieldType, Schema};

/// Options whose key is put together from parts, so the search below can not see it: a page's hotkey and the
/// switch of a module (`ModuleHost`).
fn is_built(dotted: &str) -> bool {
    dotted.starts_with("ui.hotkey_") || dotted.ends_with(".enabled")
}

/// Options that do nothing yet. Only take names off this list.
const KNOWN_UNREAD: [&str; 1] = ["animations.boxes"];

/// How many options have no help text. Lower it when one gets its text, never raise it.
const WITHOUT_HELP: usize = 151;

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The code of every crate, without its tests and without the schema itself.
fn code() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut files = Vec::new();
    for entry in fs::read_dir(crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            sources(&src, &mut files);
        }
    }
    files
        .iter()
        .filter(|p| !p.ends_with("settings/schema.rs"))
        .map(|p| {
            // Windows checks them out with its own line ends
            let text = fs::read_to_string(p).unwrap().replace("\r\n", "\n");
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap_or_default().to_owned();
            (p.to_string_lossy().replace('\\', "/"), code)
        })
        .collect()
}

/// `"section.key"` in full, or `"key"` in a file that belongs to the section or names it (a module reads its own
/// section with a prefix).
fn is_read(code: &[(String, String)], section: &str, key: &str) -> bool {
    let (whole, part) = (format!("\"{section}.{key}\""), format!("\"{key}\""));
    let (alone, prefix) = (format!("\"{section}\""), format!("\"{section}."));
    code.iter().any(|(path, text)| {
        let own = path.contains(section) || text.contains(&alone) || text.contains(&prefix);
        text.contains(&whole) || (own && text.contains(&part))
    })
}

#[test]
fn every_stored_option_is_read_somewhere() {
    let code = code();
    let mut unread: Vec<String> = Vec::new();
    for section in &Schema::get().sections {
        for field in section.fields.iter().filter(|f| f.is_stored()) {
            let dotted = format!("{}.{}", section.key, field.key);
            if !is_built(&dotted) && !is_read(&code, &section.key, &field.key) {
                unread.push(dotted);
            }
        }
    }
    unread.retain(|k| !KNOWN_UNREAD.contains(&k.as_str()));
    assert!(unread.is_empty(), "nothing reads these options: {unread:#?}");
}

/// Each kind of animation has a tick box, so something has to animate with it.
#[test]
fn every_kind_of_animation_is_used() {
    let code = code();
    let kinds = &code.iter().find(|(path, _)| path.ends_with("lum-ui/src/anim.rs")).unwrap().1;
    let animations = Schema::get().section("animations").unwrap();
    for field in animations.fields.iter().filter(|f| f.kind == FieldType::Bool) {
        let mut name = field.key.clone();
        name[..1].make_ascii_uppercase();
        let dotted = format!("animations.{}", field.key);
        let kind = format!("Kind::{name}");
        if !kinds.contains(&format!("{kind} => ")) {
            continue;
        }
        // the list of kinds itself does not count; two of them have a helper beside it
        let sign = match field.key.as_str() {
            "controls" => "anim::hover(",
            "numbers" => "anim::count_up(",
            _ => &kind,
        };
        let used = code.iter().any(|(path, text)| !path.ends_with("anim.rs") && text.contains(sign));
        assert_ne!(used, KNOWN_UNREAD.contains(&dotted.as_str()), "{dotted}: used is {used}");
    }
}

#[test]
fn options_say_what_they_do() {
    let mut silent: Vec<String> = Vec::new();
    for section in &Schema::get().sections {
        for field in &section.fields {
            let shown = field.is_stored() && field.kind != FieldType::Hidden;
            if shown && field.help.trim().is_empty() {
                silent.push(format!("{}.{}", section.key, field.key));
            }
        }
    }
    let ours: Vec<&String> = silent.iter().filter(|k| Schema::is_rust_only(k)).collect();
    assert!(ours.is_empty(), "options of the Rust app without a help text: {ours:#?}");
    assert!(silent.len() <= WITHOUT_HELP, "{} options without a help text: {silent:#?}", silent.len());
}
