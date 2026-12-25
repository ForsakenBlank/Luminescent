//! Every option Caelestia has, read from the installed shell: the plugin that holds its config describes its types in a
//! `.qmltypes` file, so a new version brings its new options along. What that file can not say (the values Caelestia
//! uses by itself, friendlier names) comes from [`super::look`]; without the file there are the options known there
//! and whatever is in shell.json.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::look::{self, Kind, OPTIONS};
use super::nice;

#[derive(Debug, Clone, PartialEq)]
pub enum Type {
    Bool,
    Int,
    Real,
    Text,
    /// One of these words, each with what it is called.
    Words(Vec<(String, String)>),
    /// A list of texts.
    Texts,
    /// Anything else, shown as JSON.
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Opt {
    /// Its place in shell.json, `bar.clock.showDate`.
    pub key: String,
    pub label: String,
    pub kind: Type,
    /// What Caelestia uses without it in shell.json, where that is known.
    pub default: Option<Value>,
}

/// The options that sit together in shell.json: `bar`, `bar.clock`.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub key: String,
    pub title: String,
    pub options: Vec<Opt>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Options {
    pub groups: Vec<Group>,
    /// They come from the installed Caelestia, not from what is known here.
    pub installed: bool,
}

/// Where the config plugin of the installed shell may be.
fn folders() -> Vec<PathBuf> {
    let own = std::env::var("QML2_IMPORT_PATH").unwrap_or_default();
    let more = std::env::var("QML_IMPORT_PATH").unwrap_or_default();
    let named = [own, more].join(":");
    let usual = [
        "/usr/lib/qt6/qml",
        "/usr/lib64/qt6/qml",
        "/usr/local/lib/qt6/qml",
        "/usr/lib/x86_64-linux-gnu/qt6/qml",
    ];
    named
        .split(':')
        .filter(|p| !p.is_empty())
        .chain(usual)
        .map(|p| PathBuf::from(p).join("Caelestia/Config"))
        .collect()
}

/// The text of the installed shell's description of its config, `None` when it is not there.
pub fn installed() -> Option<String> {
    folders().into_iter().find_map(|dir| {
        let entries = std::fs::read_dir(dir).ok()?;
        let mut found = entries.flatten().map(|e| e.path());
        let path = found.find(|p| p.extension().is_some_and(|e| e == "qmltypes"))?;
        std::fs::read_to_string(path).ok()
    })
}

/// The options from a `.qmltypes` text (when there is one), with what shell.json has besides them.
pub fn read(qmltypes: Option<&str>, shell: &Map<String, Value>) -> Options {
    let from_file = qmltypes.map(options_of).unwrap_or_default();
    let installed = !from_file.is_empty();
    let mut all = if installed { from_file } else { known() };
    let have: HashSet<String> = all.iter().map(|o| o.key.clone()).collect();
    extra(shell, "", &have, &mut all);
    let mut groups: BTreeMap<String, Vec<Opt>> = BTreeMap::new();
    for o in all {
        let group = o.key.rsplit_once('.').map_or("", |(g, _)| g).to_owned();
        groups.entry(group).or_default().push(o);
    }
    let groups = groups
        .into_iter()
        .map(|(key, options)| Group {
            title: if key.is_empty() {
                "General".to_owned()
            } else {
                key.split('.').map(nice).collect::<Vec<_>>().join(" \u{203a} ")
            },
            key,
            options,
        })
        .collect();
    Options { groups, installed }
}

/// The options Luminescent knows by itself.
fn known() -> Vec<Opt> {
    let rows = OPTIONS.iter().flat_map(|g| g.rows);
    let mut out: Vec<Opt> = rows
        .map(|r| {
            let kind = match r.kind {
                Kind::Bool => Type::Bool,
                Kind::Real { .. } => Type::Real,
                Kind::Int { .. } => Type::Int,
                Kind::Font | Kind::Image => Type::Text,
                Kind::Choice(_) => Type::Other,
            };
            option(r.key.to_owned(), kind)
        })
        .collect();
    out.push(option("bar.entries".into(), Type::Other));
    out
}

/// What is known about one key goes over what its type says.
fn option(key: String, kind: Type) -> Opt {
    let row = OPTIONS.iter().flat_map(|g| g.rows).find(|r| r.key == key);
    let kind = match row.map(|r| r.kind) {
        Some(Kind::Choice(words)) => {
            Type::Words(words.iter().map(|(w, l)| ((*w).to_owned(), (*l).to_owned())).collect())
        }
        _ => kind,
    };
    let leaf = key.rsplit('.').next().unwrap_or(&key);
    Opt {
        label: row.map_or_else(|| nice(leaf), |r| r.label.to_owned()),
        default: if key == "bar.entries" { Some(bar_entries()) } else { look::default_of(&key) },
        kind,
        key,
    }
}

/// What the bar has without a list of its own, from top to bottom.
fn bar_entries() -> Value {
    let ids =
        ["logo", "workspaces", "spacer", "activeWindow", "spacer", "tray", "clock", "statusIcons", "power"];
    Value::Array(ids.iter().map(|id| json!({"id": id, "enabled": true})).collect())
}

/// What shell.json has that nothing here knows about.
fn extra(shell: &Map<String, Value>, at: &str, have: &HashSet<String>, out: &mut Vec<Opt>) {
    for (k, v) in shell {
        let key = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
        if have.contains(&key) {
            continue;
        }
        let kind = match v {
            Value::Object(inner) => {
                extra(inner, &key, have, out);
                continue;
            }
            Value::Bool(_) => Type::Bool,
            Value::Number(n) if n.is_f64() => Type::Real,
            Value::Number(_) => Type::Int,
            Value::String(_) => Type::Text,
            Value::Array(list) if !list.is_empty() && list.iter().all(Value::is_string) => Type::Texts,
            _ => Type::Other,
        };
        out.push(option(key, kind));
    }
}

// ── the .qmltypes file ─────────────────────────────────────────────────────

#[derive(Debug, Default)]
struct Component {
    name: String,
    /// Name, type, and whether it can not be written.
    properties: Vec<(String, String, bool, bool)>,
    enums: Vec<(String, Vec<String>)>,
}

/// One object of a QML file: `Property { name: "x"; type: "bool" }`.
#[derive(Debug, Default)]
struct Node {
    kind: String,
    fields: Vec<(String, Vec<String>)>,
    children: Vec<Node>,
}

impl Node {
    fn field(&self, name: &str) -> &str {
        self.fields.iter().find(|(k, _)| k == name).and_then(|(_, v)| v.first()).map_or("", String::as_str)
    }
}

/// The words of the file: names, texts without their quotes, and single signs. Comments are left out.
fn tokens(text: &str) -> Vec<(char, String)> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => s.extend(chars.next()),
                        c => s.push(c),
                    }
                }
                out.push(('"', s));
            }
            '/' if chars.peek() == Some(&'/') => while chars.next().is_some_and(|c| c != '\n') {},
            c if c.is_alphanumeric() || c == '_' || c == '-' || c == '.' => {
                let mut s = String::from(c);
                while let Some(c) = chars.next_if(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-')) {
                    s.push(c);
                }
                out.push(('a', s));
            }
            c if c.is_whitespace() => {}
            c => out.push((c, String::new())),
        }
    }
    out
}

/// Everything up to the `}` that closes this object. A file that is not what is expected gives what could be read.
fn node(kind: String, words: &[(char, String)], at: &mut usize) -> Node {
    let mut out = Node { kind, ..Node::default() };
    while let Some((sign, word)) = words.get(*at) {
        *at += 1;
        match (sign, words.get(*at).map(|w| w.0)) {
            ('}', _) => break,
            ('a', Some('{')) => {
                *at += 1;
                let child = node(word.clone(), words, at);
                out.children.push(child);
            }
            ('a', Some(':')) => {
                *at += 1;
                let mut values = Vec::new();
                let mut depth = 0;
                while let Some((sign, value)) = words.get(*at) {
                    match sign {
                        '[' | '{' => depth += 1,
                        ']' | '}' if depth > 0 => depth -= 1,
                        '}' => break,
                        '"' | 'a' => {
                            // the next field begins without a sign between them
                            let field =
                                *sign == 'a' && depth == 0 && words.get(*at + 1).is_some_and(|w| w.0 == ':');
                            let child =
                                *sign == 'a' && depth == 0 && words.get(*at + 1).is_some_and(|w| w.0 == '{');
                            if field || child {
                                break;
                            }
                            values.push(value.clone());
                        }
                        ';' if depth == 0 => {
                            *at += 1;
                            break;
                        }
                        _ => {}
                    }
                    *at += 1;
                }
                out.fields.push((word.clone(), values));
            }
            _ => {}
        }
    }
    out
}

fn components(text: &str) -> Vec<Component> {
    let words = tokens(text);
    let mut at = 0;
    let file = node(String::new(), &words, &mut at);
    let module = file.children.into_iter().find(|c| c.kind == "Module");
    let list = module.map(|m| m.children).unwrap_or_default();
    list.into_iter()
        .filter(|c| c.kind == "Component")
        .map(|c| {
            let mut out = Component { name: c.field("name").to_owned(), ..Component::default() };
            for part in &c.children {
                match part.kind.as_str() {
                    "Property" => out.properties.push((
                        part.field("name").to_owned(),
                        part.field("type").to_owned(),
                        part.field("isReadonly") == "true",
                        part.field("isList") == "true",
                    )),
                    "Enum" => {
                        let values = part.fields.iter().find(|(k, _)| k == "values").map(|(_, v)| v.clone());
                        out.enums.push((part.field("name").to_owned(), values.unwrap_or_default()));
                    }
                    _ => {}
                }
            }
            out
        })
        .collect()
}

/// `caelestia::config::BarConfig*` as `BarConfig`.
fn plain(name: &str) -> &str {
    name.trim_end_matches(['*', ' ']).rsplit("::").next().unwrap_or(name)
}

fn options_of(text: &str) -> Vec<Opt> {
    let all = components(text);
    let by_name = |name: &str| all.iter().find(|c| plain(&c.name) == plain(name));
    // the one that holds the others: `bar`, `launcher`, `lock` and so on are parts of it
    let parts = |c: &Component| c.properties.iter().filter(|(_, t, ..)| by_name(t).is_some()).count();
    let Some(root) = all.iter().max_by_key(|c| (c.properties.iter().any(|(n, ..)| n == "bar"), parts(c)))
    else {
        return Vec::new();
    };
    if parts(root) == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    walk(&all, root, "", &mut vec![plain(&root.name)], &mut out);
    out
}

fn walk<'a>(all: &'a [Component], c: &'a Component, at: &str, seen: &mut Vec<&'a str>, out: &mut Vec<Opt>) {
    for (name, kind, fixed, list) in &c.properties {
        if name.is_empty() || name == "objectName" || name.starts_with('_') {
            continue;
        }
        let key = if at.is_empty() { name.clone() } else { format!("{at}.{name}") };
        if let Some(part) =
            all.iter().find(|p| !list && plain(&p.name) == plain(kind) && !p.properties.is_empty())
        {
            // a part of a part of itself would never end
            if !seen.contains(&plain(&part.name)) {
                seen.push(plain(&part.name));
                walk(all, part, &key, seen, out);
                seen.pop();
            }
            continue;
        }
        if *fixed {
            continue;
        }
        let kind = match plain(kind) {
            _ if *list => Type::Other,
            "bool" => Type::Bool,
            "int" | "uint" | "qlonglong" | "qint64" => Type::Int,
            "double" | "qreal" | "float" => Type::Real,
            "QString" | "string" | "QUrl" | "QColor" => Type::Text,
            "QStringList" => Type::Texts,
            _ => words(all, c, kind).map_or(Type::Other, Type::Words),
        };
        out.push(option(key, kind));
    }
}

/// The words of an enum, written in shell.json as Caelestia writes its own: `Left` as `left`.
fn words(all: &[Component], here: &Component, kind: &str) -> Option<Vec<(String, String)>> {
    let parts: Vec<&str> = kind.trim_end_matches(['*', ' ']).rsplit("::").collect();
    let mut found = None;
    for c in std::iter::once(here).chain(all) {
        for (name, values) in &c.enums {
            let named = parts.first() == Some(&name.as_str());
            // `BarPosition::Enum`: the enum's own name says nothing, the type it is in does
            let owned = named && parts.get(1).is_none_or(|owner| plain(&c.name) == *owner);
            if owned && !values.is_empty() {
                found.get_or_insert(values);
            }
        }
    }
    let lower = |w: &str| {
        let mut chars = w.chars();
        chars.next().map(|f| f.to_lowercase().chain(chars).collect::<String>()).unwrap_or_default()
    };
    Some(found?.iter().map(|w| (lower(w), nice(w))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
import QtQuick.tooling 1.2

// made by the build
Module {
    Component {
        file: "barconfig.hpp"
        name: "caelestia::config::BarConfig"
        accessSemantics: "reference"
        prototype: "caelestia::config::ConfigObject"
        exports: ["Caelestia.Config/BarConfig 1.0"]
        isCreatable: false
        exportMetaObjectRevisions: [256]
        Property { name: "persistent"; type: "bool"; read: "persistent"; notify: "persistentChanged"; index: 0 }
        Property { name: "position"; type: "QString"; index: 1 }
        Property { name: "dragThreshold"; type: "int"; index: 2 }
        Property { name: "entries"; type: "QVariantList"; index: 3 }
        Property {
            name: "clock"
            type: "caelestia::config::BarClock"
            isPointer: true
            isReadonly: true
            index: 4
        }
        Property { name: "mood"; type: "BarMood::Enum"; index: 5 }
        Property { name: "loaded"; type: "bool"; isReadonly: true; index: 6 }
        Signal { name: "persistentChanged" }
        Method { name: "reset"; Parameter { name: "why"; type: "QString" } }
    }
    Component {
        name: "caelestia::config::BarClock"
        Property { name: "showDate"; type: "bool"; index: 0 }
        Property { name: "names"; type: "QStringList"; index: 1 }
        Property { name: "size"; type: "double"; index: 2 }
    }
    Component {
        name: "caelestia::config::BarMood"
        Enum { name: "Enum"; values: ["Calm", "VeryLoud"] }
    }
    Component {
        name: "caelestia::config::GlobalConfig"
        isSingleton: true
        Property { name: "bar"; type: "caelestia::config::BarConfig"; isPointer: true; isReadonly: true }
        Property { name: "enabled"; type: "bool" }
    }
}
"#;

    #[test]
    fn the_installed_shells_options_are_read_with_their_types() {
        let shell = json!({"bar": {"persistent": false, "scrollActions": {"brightness": true}}});
        let got = read(Some(FILE), shell.as_object().expect("an object"));
        assert!(got.installed);
        let keys: Vec<&str> = got.groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["", "bar", "bar.clock", "bar.scrollActions"]);
        assert_eq!(got.groups[2].title, "Bar \u{203a} Clock");
        let all: Vec<&Opt> = got.groups.iter().flat_map(|g| &g.options).collect();
        let by = |key: &str| *all.iter().find(|o| o.key == key).expect(key);
        assert_eq!(
            (&by("bar.persistent").kind, &by("bar.persistent").default),
            (&Type::Bool, &Some(json!(true)))
        );
        assert!(
            matches!(&by("bar.position").kind, Type::Words(w) if w[0].0 == "left"),
            "known here to be a choice"
        );
        assert_eq!(by("bar.dragThreshold").kind, Type::Int);
        assert_eq!((&by("bar.clock.size").kind, &by("bar.clock.names").kind), (&Type::Real, &Type::Texts));
        let mood =
            vec![("calm".to_owned(), "Calm".to_owned()), ("veryLoud".to_owned(), "Very loud".to_owned())];
        assert_eq!(by("bar.mood").kind, Type::Words(mood));
        assert_eq!(by("bar.clock.showDate").label, "Date in the clock");
        assert_eq!(by("bar.scrollActions.brightness").kind, Type::Bool, "in shell.json only");
        assert!(all.iter().all(|o| o.key != "bar.loaded"), "it can not be set");
    }

    #[test]
    fn without_it_the_known_options_are_there() {
        for text in [None, Some(""), Some("Module { Component { name: \"X\" Property {"), Some("}}}} {{ : [")]
        {
            let got = read(text, &Map::new());
            assert!(!got.installed);
            let keys: Vec<&str> =
                got.groups.iter().flat_map(|g| &g.options).map(|o| o.key.as_str()).collect();
            assert!(keys.contains(&"bar.position") && keys.contains(&"bar.entries"));
        }
    }
}
