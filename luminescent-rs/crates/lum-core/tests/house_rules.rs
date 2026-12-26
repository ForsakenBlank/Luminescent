//! What keeps coming back however often it is taken out: em dashes in texts, colours written into a widget, and drawing
//! code that waits for the disk or a program.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Colours that are the same in every theme, by file: the red of a recording, black and white scrims, the colour of a QR
/// code. Only lower these.
const OWN_COLOURS: &[(&str, usize)] = &[
    ("lum-ui/src/alert.rs", 1),
    ("lum-ui/src/audio/hearing/charts.rs", 3),
    ("lum-ui/src/automation/node.rs", 3),
    ("lum-ui/src/caelestia/colours.rs", 1),
    ("lum-ui/src/dashboard/boxes.rs", 1),
    ("lum-ui/src/gallery.rs", 1),
    ("lum-ui/src/overlay/nav/paint.rs", 1),
    ("lum-ui/src/system/graph.rs", 8),
    ("lum-ui/src/themes/editor/desktop/preview.rs", 2),
    ("lum-ui/src/themes/previews.rs", 1),
    ("lum-ui/src/tools/calculator/view.rs", 1),
    ("lum-ui/src/tools/draw.rs", 2),
    ("lum-ui/src/tools/notes/view.rs", 2),
    ("lum-ui/src/tools/qr/mod.rs", 1),
    ("lum-ui/src/tools/snippets/view.rs", 4),
    ("lum-ui/src/tools/timer/view.rs", 1),
];

/// Functions that draw and still wait, as `file: function`. Only take names off this list.
const KNOWN_TO_WAIT: &[&str] = &["lum-ui/src/tools/snippets/mod.rs: draw_page"];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs" || e == "json") {
            out.push(path);
        }
    }
}

/// Every source file under `crates/`, by its name from there. Tests at the end of a file are cut off.
fn code() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut files = Vec::new();
    for entry in fs::read_dir(&crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            sources(&src, &mut files);
        }
    }
    files.sort();
    let read = |path: PathBuf| {
        let name = path.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/");
        // Windows checks them out with its own line ends
        let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
        let text = text.split("\n#[cfg(test)]\nmod ").next().unwrap_or_default().to_owned();
        (name, text)
    };
    files.into_iter().map(read).collect()
}

#[test]
fn no_text_has_an_em_dash() {
    let long = ['\u{2014}'.to_string(), ["\\u{", "2014}"].concat()];
    let mut found = Vec::new();
    for (file, text) in code() {
        for (n, line) in text.lines().enumerate() {
            if long.iter().any(|dash| line.contains(dash.as_str())) {
                found.push(format!("{file}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(found.is_empty(), "use a comma, a colon or brackets:\n{}", found.join("\n"));
}

#[test]
fn colours_come_from_the_theme() {
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for (file, text) in code() {
        let own = file.ends_with("src/theme.rs") || file.ends_with("src/paint.rs");
        if !file.starts_with("lum-ui/") || own {
            continue;
        }
        let count = text.matches("Color32::from_rgb").count();
        if count > 0 {
            found.insert(file, count);
        }
    }
    let known: BTreeMap<String, usize> = OWN_COLOURS.iter().map(|(f, n)| ((*f).to_owned(), *n)).collect();
    let new: Vec<_> = found.iter().filter(|(f, n)| known.get(*f).is_none_or(|k| k < n)).collect();
    assert!(new.is_empty(), "take these from Tokens: {new:?}");
    let gone: Vec<_> = known.iter().filter(|(f, n)| found.get(*f).is_none_or(|k| k < n)).collect();
    assert!(gone.is_empty(), "good: lower these on the list: {gone:?}");
}

/// The functions of a file as (their head, their body), by counting braces.
fn functions(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("fn ") {
        rest = &rest[at + 3..];
        let Some(open) = rest.find(['{', ';']) else { break };
        if rest.as_bytes()[open] == b';' {
            continue;
        }
        let (mut deep, mut end) = (0usize, rest.len());
        for (i, c) in rest[open..].char_indices() {
            match c {
                '{' => deep += 1,
                '}' => deep = deep.saturating_sub(1),
                _ => {}
            }
            if deep == 0 {
                end = open + i;
                break;
            }
        }
        out.push((rest[..open].to_owned(), rest[open..end].to_owned()));
        // functions inside it are looked at by themselves too
        rest = &rest[open..];
    }
    out
}

#[test]
fn what_draws_does_not_wait() {
    // reading `spawn` as "somewhere else" is rough, but what is left is short enough to look at
    let waits = [
        "fs::read",
        "fs::write",
        "fs::remove",
        "fs::copy",
        "fs::create",
        "Command::new(",
        ".request(\"",
        ".query(\"",
    ];
    let elsewhere = ["spawn(", "on_thread(", "self.work(", "work = move"];
    let mut found = Vec::new();
    for (file, text) in code().iter().filter(|(f, _)| f.starts_with("lum-ui/")) {
        for (head, body) in functions(text) {
            let draws =
                head.contains(": &mut Ui") || head.contains(": &Ui") || head.contains(": &mut egui::Ui");
            if draws && waits.iter().any(|w| body.contains(w)) && !elsewhere.iter().any(|e| body.contains(e))
            {
                found.push(format!("{file}: {}", head.split(['(', '<']).next().unwrap_or_default()));
            }
        }
    }
    let new: Vec<_> = found.iter().filter(|f| !KNOWN_TO_WAIT.contains(&f.as_str())).collect();
    assert!(new.is_empty(), "do this on a thread: {new:#?}");
    let gone: Vec<_> = KNOWN_TO_WAIT.iter().filter(|k| !found.iter().any(|f| f == *k)).collect();
    assert!(gone.is_empty(), "good: take these off the list: {gone:?}");
}
