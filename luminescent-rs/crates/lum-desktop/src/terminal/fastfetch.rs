//! The picture fastfetch shows when a terminal opens, and Luminescent's own info box for it. fastfetch's
//! `config.jsonc` has comments, so the logo is found and replaced as text; nothing else in the file moves.

use std::path::Path;

use lum_core::pyjson::{self, Style};
use serde_json::{Map, Value, json};

use super::theme::{TerminalTheme, slot};

fn skip_space(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\r' | b'\n') {
        i += 1;
    }
    i
}

/// The end of a string whose opening quote is at `i`: where the closing quote is.
fn string_end(b: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < b.len() && b[i] != b'"' {
        i += if b[i] == b'\\' { 2 } else { 1 };
    }
    i
}

/// Where the JSON value starting at `start` ends (strings, nested `{}` and `[]` understood).
fn value_span(b: &[u8], start: usize) -> usize {
    let (mut i, mut depth) = (start, 0usize);
    while i < b.len() {
        match b[i] {
            b'"' => i = string_end(b, i),
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b',' | b'\n' if depth == 0 => return i,
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// (start, end) of the value of a top-level key in a JSON(C) object, `None` when it is not there.
pub fn top_level_key(text: &str, key: &str) -> Option<(usize, usize)> {
    let b = text.as_bytes();
    let (mut i, mut depth) = (0usize, 0i64);
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i = text[i..].find('\n').map_or(b.len(), |p| i + p);
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = text[i..].find("*/").map_or(b.len(), |p| i + p + 2);
                continue;
            }
            b'"' => {
                let j = string_end(b, i);
                if depth == 1 && text.get(i + 1..j) == Some(key) {
                    let k = skip_space(b, j + 1);
                    if b.get(k) == Some(&b':') {
                        let k = skip_space(b, k + 1);
                        return Some((k, value_span(b, k)));
                    }
                }
                i = j + 1;
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    None
}

/// The logo value in fastfetch's config as JSON text, `None` when the key is not there.
pub fn logo_in(text: &str) -> Option<String> {
    top_level_key(text, "logo").map(|(s, e)| text[s..e.min(text.len())].trim().to_owned())
}

/// `text` with `value` (JSON text) as its logo, or without the key for `None`. The rest of the file, comments
/// included, is left as it is. `Ok(None)` means there was nothing to change.
pub fn with_logo(text: &str, value: Option<&str>) -> Result<Option<String>, String> {
    let span = top_level_key(text, "logo");
    let new = match (span, value) {
        (Some((start, end)), Some(value)) => format!("{}{value}{}", &text[..start], &text[end..]),
        (Some((start, end)), None) => {
            // the key's line goes: from the line break before it to the comma after its value
            let mut end = end;
            if text[end..].trim_start_matches([' ', '\t']).starts_with(',') {
                end = end + text[end..].find(',').unwrap_or(0) + 1;
            }
            match text[..start].rfind("\"logo\"") {
                Some(k) => {
                    let line = text[..k].rfind('\n').unwrap_or(k);
                    format!("{}{}", &text[..line], &text[end..])
                }
                None => text.to_owned(),
            }
        }
        (None, Some(value)) => {
            let brace = text.find('{').ok_or("fastfetch's config is not a JSON object.")?;
            format!("{}\n    \"logo\": {value},{}", &text[..=brace], &text[brace + 1..])
        }
        (None, None) => return Ok(None),
    };
    Ok(Some(new))
}

/// The theme's start-up picture as fastfetch's "logo" (JSON text), `None` when the theme has none.
pub fn logo_value(t: &TerminalTheme, home: &Path) -> Option<String> {
    let logo = t.get("logo").and_then(Value::as_str).filter(|l| !l.is_empty())?;
    let source = match logo.strip_prefix("~/") {
        // always with "/", which Windows takes too: joining there mixed both kinds in one path
        Some(rest) => format!("{}/{rest}", home.to_string_lossy()),
        None if logo == "~" => home.to_string_lossy().into_owned(),
        None => logo.to_owned(),
    };
    let int = |k: &str, d: i64| t.get(k).and_then(Value::as_i64).unwrap_or(d);
    let mut m = Map::new();
    m.insert("type".into(), json!("auto"));
    m.insert("source".into(), json!(source));
    m.insert("width".into(), json!(t.logo_width()));
    if int("logo_height", 0) != 0 {
        m.insert("height".into(), json!(int("logo_height", 0)));
    }
    let pad = int("logo_padding", 2);
    m.insert("padding".into(), json!({"top": int("logo_padding_top", 0), "left": pad, "right": pad}));
    let position = t.get("logo_position").and_then(Value::as_str).unwrap_or("left");
    if position != "left" {
        m.insert("position".into(), json!(position));
    }
    Some(pyjson::to_string(&Value::Object(m), Style::COMPACT))
}

/// Luminescent's own info box for fastfetch (JSON with a comment on top). `own_logo` is the logo in the user's
/// own config, used when the theme has none.
pub fn info_box(g: &Map<String, Value>, theme_logo: Option<&str>, own_logo: Option<&str>) -> String {
    let lines: &[Value] = g.get("lines").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let label = |l: &Value| l["label"].as_str().unwrap_or_default().to_owned();
    let width = lines.iter().map(|l| label(l).chars().count()).chain([4]).max().unwrap_or(4);
    let boxed = g.get("style").and_then(Value::as_str) == Some("box");
    let edge = slot(g.get("colour").and_then(Value::as_str).unwrap_or("colour16"));
    let mut mods: Vec<Value> = vec![json!("break")];
    let rule = |corner: &str| json!({"type": "custom", "key": format!("{corner}{}", "─".repeat(width + 30)), "keyColor": edge, "format": ""});
    if boxed {
        mods.push(rule("╭"));
    }
    for ln in lines {
        let pad = |s: String| format!("{s}{}", " ".repeat(width.saturating_sub(s.chars().count())));
        let prefix = if boxed { "│ " } else { "" };
        let kind = ln["type"].as_str().unwrap_or_default();
        if kind == "colors" {
            mods.push(json!({"type": "colors", "key": format!("{prefix}{}", " ".repeat(width)), "symbol": "circle"}));
        } else {
            let colour = slot(ln["colour"].as_str().unwrap_or("colour16"));
            mods.push(
                json!({"type": kind, "key": format!("{prefix}{}", pad(label(ln))), "keyColor": colour}),
            );
        }
    }
    if boxed {
        mods.push(rule("╰"));
    }
    mods.push(json!("break"));
    let mut conf = Map::new();
    conf.insert(
        "$schema".into(),
        json!("https://github.com/fastfetch-cli/fastfetch/raw/dev/doc/json_schema.json"),
    );
    conf.insert("display".into(), json!({"separator": "  "}));
    conf.insert("modules".into(), Value::Array(mods));
    let logo = theme_logo.or(own_logo).and_then(|l| serde_json::from_str::<Value>(l).ok());
    if let Some(logo) = logo {
        conf.insert("logo".into(), logo);
    }
    let style = Style { indent: Some(4), ensure_ascii: false };
    format!(
        "// Written by Luminescent from the theme's Terminal page (the info box). It is rewritten when the theme changes;\n// your own config.jsonc is not used for it.\n{}\n",
        pyjson::to_string(&Value::Object(conf), style)
    )
}
