//! What the writing helpers do to the text of a note: marks round words, marks before lines, lists that go on by
//! themselves, and finding. Places are counted in characters, as egui counts its cursor.

use std::ops::Range;

fn byte(text: &str, at: usize) -> usize {
    text.char_indices().nth(at).map_or(text.len(), |(i, _)| i)
}

fn slice(text: &str, range: &Range<usize>) -> Range<usize> {
    byte(text, range.start)..byte(text, range.end)
}

/// Puts `mark` on both sides of what is selected, or takes it away when it is there. Gives back the new selection.
pub fn around(text: &mut String, selected: Range<usize>, mark: &str) -> Range<usize> {
    let n = mark.chars().count();
    let bytes = slice(text, &selected);
    let (before, after) = (&text[..bytes.start], &text[bytes.end..]);
    // "**bold**" ends in a star too, so taking the slant away must not take half of it
    let only = |part: &str, end: bool| {
        let more = format!("{mark}*");
        if end { !part.starts_with(&more) } else { !part.ends_with(&more) }
    };
    let there = before.ends_with(mark) && after.starts_with(mark) && only(before, false) && only(after, true);
    if there {
        text.replace_range(bytes.end..bytes.end + mark.len(), "");
        text.replace_range(bytes.start - mark.len()..bytes.start, "");
        return selected.start - n..selected.end - n;
    }
    text.insert_str(bytes.end, mark);
    text.insert_str(bytes.start, mark);
    selected.start + n..selected.end + n
}

/// `[words](https://)` with the address selected.
pub fn link(text: &mut String, selected: Range<usize>) -> Range<usize> {
    let bytes = slice(text, &selected);
    let words = text[bytes.clone()].to_owned();
    let words = if words.is_empty() { "text".to_owned() } else { words };
    let start = selected.start + words.chars().count() + 3;
    text.replace_range(bytes, &format!("[{words}](https://)"));
    start..start + 8
}

/// What a line starts with that makes it a heading, a list or a task: its length in bytes.
fn mark_of(line: &str) -> usize {
    for task in ["- [ ] ", "- [x] ", "- [X] "] {
        if line.starts_with(task) {
            return task.len();
        }
    }
    if ["- ", "* ", "+ "].iter().any(|m| line.starts_with(m)) {
        return 2;
    }
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
        return hashes + 1;
    }
    0
}

/// Starts every selected line with `mark`, in place of the mark it has; or takes it away when they all have it.
pub fn before_lines(text: &mut String, selected: Range<usize>, mark: &str) -> Range<usize> {
    let bytes = slice(text, &selected);
    let start = text[..bytes.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[bytes.end..].find('\n').map_or(text.len(), |i| bytes.end + i);
    let block = text[start..end].to_owned();
    let marked = |line: &str| line.trim_start().starts_with(mark) && mark_of(line.trim_start()) == mark.len();
    let all = block.lines().filter(|l| !l.trim().is_empty()).all(marked) && !block.trim().is_empty();
    let lines: Vec<String> = block
        .split('\n')
        .map(|line| {
            let indent = line.len() - line.trim_start().len();
            let (space, words) = line.split_at(indent);
            let words = &words[mark_of(words)..];
            if all { format!("{space}{words}") } else { format!("{space}{mark}{words}") }
        })
        .collect();
    let new = lines.join("\n");
    let from = text[..start].chars().count();
    let size = new.chars().count();
    text.replace_range(start..end, &new);
    if selected.is_empty() {
        // the cursor stays by the same letter
        let grew = size as i64 - block.chars().count() as i64;
        let at = (selected.start as i64 + grew).max(from as i64) as usize;
        return at..at;
    }
    from..from + size
}

/// Enter was pressed at the end of a list's line and `at` is on the new one: the next point, or no list any more when
/// the line above had nothing in it. Gives back where the cursor goes.
pub fn go_on(text: &mut String, at: usize) -> Option<usize> {
    let here = byte(text, at);
    let above_end = here.checked_sub(1).filter(|i| text.as_bytes()[*i] == b'\n')?;
    let above_start = text[..above_end].rfind('\n').map_or(0, |i| i + 1);
    let above = text[above_start..above_end].to_owned();
    let indent = above.len() - above.trim_start().len();
    let (space, line) = above.split_at(indent);
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let numbered = (1..=6).contains(&digits) && line[digits..].starts_with(". ");
    let (mark, next) = if numbered {
        let n: u64 = line[..digits].parse().ok()?;
        (digits + 2, format!("{}. ", n + 1))
    } else {
        let mark = mark_of(line);
        if mark == 0 || line.starts_with('#') {
            return None;
        }
        // a new task is open, whatever the one above is
        (mark, if mark == 6 { "- [ ] ".to_owned() } else { line[..2].to_owned() })
    };
    if line[mark..].trim().is_empty() {
        text.replace_range(above_start..here, "");
        return Some(text[..above_start].chars().count());
    }
    let next = format!("{space}{next}");
    text.insert_str(here, &next);
    Some(at + next.chars().count())
}

/// Every place `query` is in, whatever the case.
pub fn find(text: &str, query: &str) -> Vec<Range<usize>> {
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let hay: Vec<char> = text.chars().map(fold).collect();
    let needle: Vec<char> = query.chars().map(fold).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while !needle.is_empty() && i + needle.len() <= hay.len() {
        if hay[i..].starts_with(&needle) {
            out.push(i..i + needle.len());
            i += needle.len();
        } else {
            i += 1;
        }
    }
    out
}

pub fn words(text: &str) -> usize {
    text.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_go_on_and_off() {
        let mut text = "Élan and more".to_owned();
        let at = around(&mut text, 0..4, "**");
        assert_eq!((text.as_str(), at.clone()), ("**Élan** and more", 2..6));
        around(&mut text, at.clone(), "*");
        assert_eq!(text, "***Élan*** and more", "slanted as well, not half of the bold taken away");
        let mut plain = "**Élan** and more".to_owned();
        assert_eq!(around(&mut plain, at, "**"), 0..4);
        assert_eq!(plain, "Élan and more");
    }

    #[test]
    fn lines_get_one_mark() {
        let mut text = "one\ntwo\nthree".to_owned();
        let at = before_lines(&mut text, 0..7, "- ");
        assert_eq!((text.as_str(), at.clone()), ("- one\n- two\nthree", 0..11));
        let at = before_lines(&mut text, at, "- [ ] ");
        assert_eq!(text, "- [ ] one\n- [ ] two\nthree");
        before_lines(&mut text, at, "- [ ] ");
        assert_eq!(text, "one\ntwo\nthree");
        assert_eq!(before_lines(&mut text, 5..5, "# "), 7..7);
        assert_eq!(text, "one\n# two\nthree");
    }

    #[test]
    fn a_list_goes_on_until_a_line_is_empty() {
        let mut text = "- milk\n".to_owned();
        assert_eq!(go_on(&mut text, 7), Some(9));
        assert_eq!(text, "- milk\n- ");
        text.push('\n');
        assert_eq!(go_on(&mut text, 10), Some(7));
        assert_eq!(text, "- milk\n");
        let mut numbers = "  9. nine\nrest".to_owned();
        assert_eq!(go_on(&mut numbers, 10), Some(16));
        assert_eq!(numbers, "  9. nine\n  10. rest");
        let mut done = "- [x] a\n".to_owned();
        go_on(&mut done, 8);
        assert_eq!(done, "- [x] a\n- [ ] ");
        assert_eq!(go_on(&mut "# Title\n".to_owned(), 8), None);
        assert_eq!(go_on(&mut "plain\n".to_owned(), 6), None);
    }

    #[test]
    fn finding_links_and_counting() {
        assert_eq!(find("Tea, tea and TEAPOT", "tea"), [0..3, 5..8, 13..16]);
        assert!(find("tea", "").is_empty());
        let mut text = "see docs".to_owned();
        assert_eq!(link(&mut text, 4..8), 11..19);
        assert_eq!(text, "see [docs](https://)");
        assert_eq!(words("One, two - three"), 3);
    }
}
