//! A small Lua tokenizer: enough of Lua to find `hl.bind(...)` calls, the variables they use and the helpers
//! that work out their keys. Comments disappear, strings keep both their source text and their value.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Name,
    Str,
    Num,
    Op,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Name => "name",
            Kind::Str => "str",
            Kind::Num => "num",
            Kind::Op => "op",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tok {
    pub kind: Kind,
    /// The token as written.
    pub text: String,
    /// Byte offsets in the source.
    pub start: usize,
    pub end: usize,
    pub line: usize,
    /// A string's value (escapes worked out) or a number's text; empty for names and operators.
    pub value: String,
}

impl Tok {
    pub fn op(text: &str) -> Tok {
        Tok { kind: Kind::Op, text: text.to_owned(), start: 0, end: 0, line: 0, value: String::new() }
    }

    pub fn is_op(&self, text: &str) -> bool {
        self.kind == Kind::Op && self.text == text
    }

    pub fn is_name(&self, text: &str) -> bool {
        self.kind == Kind::Name && self.text == text
    }

    /// `(`, `[` or `{`.
    pub fn opens(&self) -> bool {
        self.kind == Kind::Op && matches!(self.text.as_str(), "(" | "[" | "{")
    }

    pub fn closes(&self) -> bool {
        self.kind == Kind::Op && matches!(self.text.as_str(), ")" | "]" | "}")
    }
}

const OPS: [&str; 10] = ["...", "..", "==", "~=", "<=", ">=", "::", "//", "<<", ">>"];

/// The source as characters, with each one's byte offset (and the length at the end), so the scanner can work
/// in characters like Python's and still hand out byte offsets for slicing.
struct Source<'a> {
    text: &'a str,
    chars: Vec<char>,
    at: Vec<usize>,
}

impl<'a> Source<'a> {
    fn new(text: &'a str) -> Source<'a> {
        let mut chars = Vec::with_capacity(text.len());
        let mut at = Vec::with_capacity(text.len() + 1);
        for (i, c) in text.char_indices() {
            chars.push(c);
            at.push(i);
        }
        at.push(text.len());
        Source { text, chars, at }
    }

    fn len(&self) -> usize {
        self.chars.len()
    }

    fn byte(&self, i: usize) -> usize {
        self.at[i.min(self.chars.len())]
    }

    fn slice(&self, from: usize, to: usize) -> &'a str {
        &self.text[self.byte(from)..self.byte(to)]
    }

    fn starts_with(&self, i: usize, s: &str) -> bool {
        self.text.get(self.byte(i)..).is_some_and(|rest| i <= self.len() && rest.starts_with(s))
    }

    /// The character index of the next `s` at or after `i`.
    fn find(&self, s: &str, i: usize) -> Option<usize> {
        let from = self.byte(i);
        let found = from + self.text[from..].find(s)?;
        Some(self.at.partition_point(|&b| b < found))
    }

    fn newlines(&self, from: usize, to: usize) -> usize {
        self.chars[from.min(self.len())..to.min(self.len())].iter().filter(|&&c| c == '\n').count()
    }

    /// `[`, any number of `=`, `[` at `i`: the closing text and where the body starts.
    fn long_open(&self, i: usize) -> Option<(String, usize)> {
        if self.chars.get(i) != Some(&'[') {
            return None;
        }
        let mut j = i + 1;
        while self.chars.get(j) == Some(&'=') {
            j += 1;
        }
        (self.chars.get(j) == Some(&'[')).then(|| (format!("]{}]", "=".repeat(j - i - 1)), j + 1))
    }

    fn number_end(&self, i: usize) -> Option<usize> {
        let digit = |j: usize| self.chars.get(j).is_some_and(char::is_ascii_digit);
        let c = self.chars[i];
        if c == '0' && matches!(self.chars.get(i + 1), Some('x' | 'X')) {
            let mut j = i + 2;
            while self.chars.get(j).is_some_and(char::is_ascii_hexdigit) {
                j += 1;
            }
            if j > i + 2 {
                return Some(j);
            }
        }
        if digit(i) {
            let mut j = i;
            while digit(j) {
                j += 1;
            }
            if self.chars.get(j) == Some(&'.') {
                j += 1;
                while digit(j) {
                    j += 1;
                }
            }
            if matches!(self.chars.get(j), Some('e' | 'E')) {
                let mut k = j + 1;
                if matches!(self.chars.get(k), Some('+' | '-')) {
                    k += 1;
                }
                if digit(k) {
                    while digit(k) {
                        k += 1;
                    }
                    j = k;
                }
            }
            return Some(j);
        }
        if c == '.' && digit(i + 1) {
            let mut j = i + 1;
            while digit(j) {
                j += 1;
            }
            return Some(j);
        }
        None
    }
}

fn escape(c: char) -> char {
    match c {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        'a' => '\u{7}',
        'b' => '\u{8}',
        'f' => '\u{c}',
        'v' => '\u{b}',
        '0' => '\0',
        other => other,
    }
}

pub fn tokenize(text: &str) -> Vec<Tok> {
    let src = Source::new(text);
    let n = src.len();
    let mut toks = Vec::new();
    let mut line = 1;
    let mut i = 0;
    let tok = |kind, start: usize, end: usize, line, value: String| Tok {
        kind,
        text: src.slice(start, end).to_owned(),
        start: src.byte(start),
        end: src.byte(end),
        line,
        value,
    };
    while i < n {
        let c = src.chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if src.starts_with(i, "--") {
            let j = match src.long_open(i + 2) {
                Some((close, body)) => src.find(&close, body).map_or(n, |j| j + close.chars().count()),
                None => src.find("\n", i).unwrap_or(n),
            };
            line += src.newlines(i, j);
            i = j;
            continue;
        }
        if let Some((close, body)) = src.long_open(i) {
            let j = src.find(&close, body).unwrap_or(n);
            let end = j + close.chars().count();
            let value =
                if j > body { src.slice(body, j).trim_start_matches('\n').to_owned() } else { String::new() };
            toks.push(tok(Kind::Str, i, end, line, value));
            line += src.newlines(i, end);
            i = end;
            continue;
        }
        if c == '"' || c == '\'' {
            let mut j = i + 1;
            let mut value = String::new();
            while j < n && src.chars[j] != c && src.chars[j] != '\n' {
                if src.chars[j] == '\\' && j + 1 < n {
                    value.push(escape(src.chars[j + 1]));
                    j += 2;
                    continue;
                }
                value.push(src.chars[j]);
                j += 1;
            }
            // like the Python app, an unclosed string takes its line break with it
            toks.push(tok(Kind::Str, i, j + 1, line, value));
            i = j + 1;
            continue;
        }
        if (c.is_ascii_digit() || c == '.')
            && let Some(end) = src.number_end(i)
        {
            let number = src.slice(i, end).to_owned();
            toks.push(tok(Kind::Num, i, end, line, number));
            i = end;
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let mut j = i + 1;
            while src.chars.get(j).is_some_and(|&c| c.is_alphanumeric() || c == '_') {
                j += 1;
            }
            toks.push(tok(Kind::Name, i, j, line, String::new()));
            i = j;
            continue;
        }
        let len = OPS.iter().find(|op| src.starts_with(i, op)).map_or(1, |op| op.len());
        toks.push(tok(Kind::Op, i, i + len, line, String::new()));
        i += len;
    }
    toks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_are_bytes_and_text_survives_non_ascii() {
        let toks = tokenize("x = \"é\" .. 'ü'");
        assert_eq!(toks[2].value, "é");
        assert_eq!(toks[2].start, 4);
        assert_eq!(toks[2].end, 8);
        assert_eq!(toks[4].text, "'ü'");
    }
}
