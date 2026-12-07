//! Records and fingerprints, the same text Atlas makes for the same data, and Luminescent's notes and themes
//! turned into Atlas's fields and back.
//!
//! Every row is a record `{kind, uid, fields}`. Notes are kept as raw JSON objects, as Python keeps them, so a
//! field this version does not know survives a sync.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use regex::Regex;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use lum_core::pyjson::{self, Style};

pub const CURRENT_THEME: &str = "luminescent-current";
pub const PROTOCOL: i64 = 1;
const IGNORED_IN_FINGERPRINT: [&str; 2] = ["updated", "created"];

/// What Luminescent can keep; Atlas leaves everything else out of the comparison.
pub fn accepts() -> Value {
    json!({"kinds": ["item", "log", "event", "task", "theme"], "items": ["NOTE", "TRACKER:TIMER"]})
}

const RAW: Style = Style { indent: None, ensure_ascii: false };

/// Keys sorted, no spaces, text as it is (not `\u` escaped): what Atlas hashes.
pub fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| {
                    format!("{}:{}", pyjson::to_string(&Value::String(k.clone()), RAW), canonical(&map[k]))
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(canonical).collect::<Vec<_>>().join(",")),
        other => pyjson::to_string(other, RAW),
    }
}

pub fn kind_of(record: &Value) -> &str {
    record.get("kind").and_then(Value::as_str).unwrap_or_default()
}

pub fn uid_of(record: &Value) -> &str {
    record.get("uid").and_then(Value::as_str).unwrap_or_default()
}

pub fn fields_of(record: &Value) -> Option<&Map<String, Value>> {
    record.get("fields").and_then(Value::as_object)
}

pub fn key_of(record: &Value) -> String {
    format!("{}/{}", kind_of(record), uid_of(record))
}

pub fn fingerprint(record: &Value) -> String {
    let mut fields = fields_of(record).cloned().unwrap_or_default();
    for key in IGNORED_IN_FINGERPRINT {
        fields.shift_remove(key);
    }
    // newer fields count only once they are used, so rows from before they existed keep their fingerprint
    if fields.get("skippedDays").is_some_and(Value::is_null) {
        fields.shift_remove("skippedDays");
    }
    if let Some(Value::Object(note)) = fields.get_mut("note")
        && note.get("markdown") == Some(&Value::Bool(false))
    {
        note.shift_remove("markdown");
    }
    let mut hasher = Sha256::new();
    hasher.update(kind_of(record).as_bytes());
    hasher.update(canonical(&Value::Object(fields)).as_bytes());
    let mut text = URL_SAFE_NO_PAD.encode(hasher.finalize());
    text.truncate(22);
    text
}

pub fn baseline_digest(baseline: &Value) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(canonical(baseline).as_bytes()))
}

/// `#E5484D` as the signed ARGB number Atlas keeps; `None` for anything that is not six hex digits.
pub fn colour_to_int(colour: &str) -> Option<i64> {
    let hex = colour.strip_prefix('#').unwrap_or(colour);
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = 0xFF00_0000_i64 | i64::from_str_radix(hex, 16).ok()?;
    Some(value - (1 << 32))
}

pub fn int_to_colour(value: Option<&Value>) -> String {
    let number = match value {
        None | Some(Value::Null) => return String::new(),
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        Some(_) => 0,
    };
    format!("#{:06X}", number & 0xFF_FFFF)
}

fn colour_value(colour: &str) -> Value {
    colour_to_int(colour).map_or(Value::Null, Value::from)
}

pub(crate) fn text<'a>(map: &'a Map<String, Value>, key: &str) -> &'a str {
    map.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// Python's `bool(x)`.
pub(crate) fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        _ => false,
    }
}

fn todo_line() -> &'static Regex {
    static LINE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    LINE.get_or_init(|| {
        Regex::new(r"^- \[( |x|X)\] (.*?)(?: \(due (\d{4}-\d{2}-\d{2}(?:[ T]\d{2}:\d{2})?)\))?$")
            .expect("the to-do line pattern is valid")
    })
}

/// A note's text as Atlas shows it: to-do lists become checklist lines ("- [x] milk").
pub fn note_text(note: &Map<String, Value>) -> String {
    if text(note, "type") != "todo" {
        return text(note, "content").to_owned();
    }
    let items = note.get("items").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let lines: Vec<String> = items
        .iter()
        .filter_map(Value::as_object)
        .map(|item| {
            let due = text(item, "due");
            let due = if due.is_empty() {
                String::new()
            } else {
                let shown: String = due.replace('T', " ").chars().take(16).collect();
                format!(" (due {shown})")
            };
            let mark = if truthy(item.get("checked")) { 'x' } else { ' ' };
            format!("- [{mark}] {}{due}", text(item, "text"))
        })
        .collect();
    lines.join("\n")
}

/// Python's `str.splitlines()`, which also breaks on the rarer line ends.
fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest
            .char_indices()
            .find(|(_, c)| {
                matches!(
                    c,
                    '\n' | '\r'
                        | '\u{0b}'
                        | '\u{0c}'
                        | '\u{1c}'
                        | '\u{1d}'
                        | '\u{1e}'
                        | '\u{85}'
                        | '\u{2028}'
                        | '\u{2029}'
                )
            })
            .map(|(i, _)| i);
        match end {
            None => {
                lines.push(rest);
                break;
            }
            Some(i) => {
                lines.push(&rest[..i]);
                let after = &rest[i..];
                let skip = if after.starts_with("\r\n") {
                    2
                } else {
                    after.chars().next().map_or(1, char::len_utf8)
                };
                rest = &after[skip..];
            }
        }
    }
    lines
}

pub fn is_checklist(text: &str) -> bool {
    let lines: Vec<&str> = split_lines(text).into_iter().filter(|l| !l.trim().is_empty()).collect();
    !lines.is_empty() && lines.iter().all(|l| todo_line().is_match(l))
}

/// Checklist lines back into to-do items, keeping the ids of items whose text did not change. `new_id` makes
/// the id of an item that is new.
pub fn checklist_items(text: &str, old_items: &[Value], new_id: &mut dyn FnMut() -> String) -> Vec<Value> {
    let mut by_text: Map<String, Value> = Map::new();
    for item in old_items {
        let key = item.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
        by_text.insert(key, item.clone());
    }
    let mut items = Vec::new();
    for line in split_lines(text) {
        let Some(caps) = todo_line().captures(line) else { continue };
        let item_text = &caps[2];
        let old_id = by_text
            .get(item_text)
            .and_then(|old| old.get("id"))
            .filter(|id| truthy(Some(id)))
            .cloned()
            .unwrap_or_else(|| Value::String(new_id()));
        let due = caps.get(3).map_or(String::new(), |m| m.as_str().replace(' ', "T"));
        items.push(json!({"id": old_id, "text": item_text, "checked": &caps[1] != " ", "due": due}));
    }
    items
}

pub fn item_fields(item_type: &str, name: &str, now_ms: i64) -> Map<String, Value> {
    let value = json!({"type": item_type, "parentId": null, "name": name, "color": null, "icon": null, "sortOrder": 0,
            "pinned": false, "created": now_ms, "updated": now_ms, "archived": false, "deletedAt": null});
    match value {
        Value::Object(map) => map,
        _ => unreachable!("json! of an object is an object"),
    }
}

/// What a note looks like, to tell whether it changed here: name, text, colour, pinned, sorted tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub name: String,
    pub text: String,
    pub colour: String,
    pub pinned: bool,
    pub tags: Vec<String>,
}

/// The signature of a synced record's fields.
pub fn note_signature(fields: &Map<String, Value>) -> Signature {
    let note_text =
        fields.get("note").and_then(|n| n.get("text")).and_then(Value::as_str).unwrap_or_default();
    let mut tags: Vec<String> = fields
        .get("tags")
        .and_then(Value::as_array)
        .map(|t| t.iter().map(|v| v.as_str().unwrap_or_default().to_owned()).collect())
        .unwrap_or_default();
    tags.sort();
    Signature {
        name: text(fields, "name").to_owned(),
        text: note_text.to_owned(),
        colour: int_to_colour(fields.get("color")),
        pinned: truthy(fields.get("pinned")),
        tags,
    }
}

fn note_tags(note: &Map<String, Value>) -> Vec<String> {
    note.get("tags")
        .and_then(Value::as_array)
        .map(|t| t.iter().filter_map(Value::as_str).map(str::to_lowercase).collect())
        .unwrap_or_default()
}

/// The signature of one of Luminescent's notes.
pub fn local_signature(note: &Map<String, Value>) -> Signature {
    let mut tags = note_tags(note);
    tags.sort();
    let colour = note.get("colour").and_then(Value::as_str).unwrap_or_default();
    Signature {
        name: text(note, "name").to_owned(),
        text: note_text(note),
        colour: colour.to_uppercase(),
        pinned: truthy(note.get("pinned")),
        tags,
    }
}

/// A note's fields for Atlas, on top of what was synced before (or a new item).
pub(crate) fn note_fields(
    note: &Map<String, Value>,
    base: Option<&Map<String, Value>>,
    now_ms: i64,
) -> Value {
    let mut fields = base.cloned().unwrap_or_else(|| item_fields("NOTE", text(note, "name"), now_ms));
    let colour = note.get("colour").and_then(Value::as_str).unwrap_or_default();
    fields.insert("name".into(), json!(text(note, "name")));
    fields.insert("color".into(), colour_value(colour));
    fields.insert("pinned".into(), json!(truthy(note.get("pinned"))));
    fields.insert("note".into(), json!({"text": note_text(note)}));
    fields.insert("updated".into(), json!(now_ms));
    let mut tags = note_tags(note);
    tags.sort();
    tags.dedup();
    if tags.is_empty() {
        fields.shift_remove("tags");
    } else {
        fields.insert("tags".into(), json!(tags));
    }
    Value::Object(fields)
}

/// A Luminescent theme's colours (`bg_base`, `primary`...) as the fields of an Atlas theme record.
pub fn atlas_theme(name: &str, colours: &Map<String, Value>, dark: bool) -> Value {
    let c = |key: &str| {
        let colour = colours.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("#808080");
        colour_value(colour)
    };
    json!({"id": CURRENT_THEME, "name": format!("Luminescent: {name}"), "dark": dark,
           "background": c("bg_base"), "surface": c("bg_header"), "card": c("bg_card"), "primary": c("primary"),
           "secondary": c("primary_hover"), "accent": c("primary_text"), "text": c("text_primary"),
           "mutedText": c("text_secondary"), "border": c("border"), "danger": colour_value("#E5484D"),
           "success": colour_value("#4CAF50"), "warning": colour_value("#FFB300")})
}

/// An Atlas theme record's colours as the roles `ThemeStore::from_colours` takes.
pub fn theme_roles(fields: &Map<String, Value>) -> Map<String, Value> {
    let f = |key: &str| Value::String(int_to_colour(fields.get(key)));
    let mut roles = Map::new();
    roles.insert("primary".into(), f("primary"));
    roles.insert("bg".into(), f("background"));
    roles.insert("card".into(), f("card"));
    roles.insert("text".into(), f("text"));
    roles.insert("muted".into(), f("mutedText"));
    roles.insert("border".into(), f("border"));
    roles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_matches_python() {
        assert_eq!(split_lines("a\n\nb\r\nc\rd\n"), ["a", "", "b", "c", "d"]);
        assert!(split_lines("").is_empty());
    }
}
