//! Values written the way Python's `str()` writes them, so the metadata table reads as it did in the Python
//! app (people copy it as text and compare).

use serde_json::Value;

/// `repr(float)`: shortest form that reads back, always with a point or an exponent.
pub fn float(f: f64) -> String {
    if f.is_nan() {
        return "nan".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let abs = f.abs();
    if abs != 0.0 && !(1e-4..1e16).contains(&abs) {
        // Python switches to an exponent outside this range and writes it as 1e-05 / 1e+16
        let text = format!("{f:e}");
        let (mantissa, exp) = text.split_once('e').unwrap_or((&text, "0"));
        let exp: i32 = exp.parse().unwrap_or(0);
        let sign = if exp < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exp.abs());
    }
    let text = format!("{f}");
    if text.contains('.') { text } else { format!("{text}.0") }
}

/// `repr(bytes)`: b'...' with printable ASCII as itself and the rest escaped.
pub fn bytes(data: &[u8]) -> String {
    let quote = if data.contains(&b'\'') && !data.contains(&b'"') { '"' } else { '\'' };
    let mut out = String::with_capacity(data.len() + 3);
    out.push('b');
    out.push(quote);
    for &b in data {
        match b {
            b'\\' => out.push_str("\\\\"),
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            _ if b as char == quote => {
                out.push('\\');
                out.push(quote);
            }
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\x{b:02x}")),
        }
    }
    out.push(quote);
    out
}

/// `repr(str)` for the strings inside a dict or list.
pub fn quoted(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// A tuple as Python prints it: `(1, 2)`, and `(1,)` for one item.
pub fn tuple(items: &[String]) -> String {
    match items {
        [one] => format!("({one},)"),
        _ => format!("({})", items.join(", ")),
    }
}

/// `str()` of a value that came out of JSON: strings bare, everything else as `repr()`.
pub fn json_str(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => json_repr(other),
    }
}

fn json_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => i.to_string(),
            (_, Some(u), _) => u.to_string(),
            (_, _, Some(f)) => float(f),
            _ => n.to_string(),
        },
        Value::String(s) => quoted(s),
        Value::Array(items) => format!("[{}]", items.iter().map(json_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(k, v)| format!("{}: {}", quoted(k), json_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// `str(value)[:limit]`: Python cuts by characters, not bytes.
pub fn cut(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((at, _)) => text[..at].to_owned(),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_read_like_python() {
        assert_eq!(float(72.0), "72.0");
        assert_eq!(float(0.5), "0.5");
        assert_eq!(float(1e-5), "1e-05");
        assert_eq!(float(2.5e16), "2.5e+16");
        assert_eq!(float(f64::NAN), "nan");
    }

    #[test]
    fn bytes_and_strings_read_like_python() {
        assert_eq!(bytes(b"GIF89a"), "b'GIF89a'");
        assert_eq!(bytes(&[2, 3, 0, 0]), "b'\\x02\\x03\\x00\\x00'");
        assert_eq!(bytes(b"it's"), "b\"it's\"");
        assert_eq!(quoted("a'b\"c"), "'a\\'b\"c'");
        assert_eq!(tuple(&["1".into()]), "(1,)");
        assert_eq!(tuple(&["1".into(), "2".into()]), "(1, 2)");
    }

    #[test]
    fn json_values_read_like_python() {
        let v: Value = serde_json::json!({"default": 1, "title": "x", "ok": true, "n": null, "f": 0.5});
        assert_eq!(json_str(&v), "{'default': 1, 'title': 'x', 'ok': True, 'n': None, 'f': 0.5}");
        assert_eq!(json_str(&Value::String("h264".into())), "h264");
        assert_eq!(cut("héllo", 2), "hé");
    }
}
