use lum_core::version;

/// The changelog this build was made with, for the "What is new" message after an update.
pub const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// The changelog's entries newer than `old`: its headings and paragraphs, each on a line of its own. The file is
/// wrapped at a fixed width, and those line breaks made short and long lines take turns in a narrower window.
fn newer_lines(changelog: &str, old: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut keep = false;
    // the line before can go on: it is a bullet or a paragraph, not a heading or empty
    let mut open = false;
    for line in changelog.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            keep = version::newer(heading.trim(), old);
        }
        if !keep {
            continue;
        }
        let words = line.trim();
        let starts = words.starts_with(['#', '|', '`']) || words.starts_with("* ") || words.starts_with("- ");
        match out.last_mut() {
            Some(last) if open && !starts && !words.is_empty() => {
                last.push(' ');
                last.push_str(words);
            }
            _ => out.push(line.trim_end().to_owned()),
        }
        open = !words.is_empty() && !words.starts_with(['#', '|', '`']);
    }
    out
}

/// What is new since `old`, as Markdown. Empty when nothing is.
pub fn changes_markdown(changelog: &str, old: &str) -> String {
    let lines = newer_lines(changelog, old).into_iter().map(|line| match line.strip_prefix("## ") {
        Some(tag) => format!("## Version {}", tag.trim()),
        None => line,
    });
    lines.collect::<Vec<_>>().join("\n").trim().to_owned()
}

/// The same as plain text: "Version 1.2.3" for a heading, a dot for a bullet and no bold marks.
pub fn changes_since(changelog: &str, old: &str) -> String {
    let lines = newer_lines(changelog, old).into_iter().map(|line| {
        let line = line.replace("**", "");
        if let Some(tag) = line.strip_prefix("## ") {
            return format!("Version {}", tag.trim());
        }
        match line.strip_prefix("* ").or(line.strip_prefix("- ")) {
            Some(point) => format!("•  {point}"),
            None => line,
        }
    });
    lines.collect::<Vec<_>>().join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str =
        "# Changelog\n\n## 2.0.0\n\n**New**: the Rust app.\n\n## 1.9.21\n\n- a fix\n\n## 1.9.20\n\n- older\n";

    #[test]
    fn only_newer_versions_are_kept() {
        assert_eq!(
            changes_since(LOG, "1.9.20"),
            "Version 2.0.0\n\nNew: the Rust app.\n\nVersion 1.9.21\n\n•  a fix"
        );
        assert_eq!(changes_since(LOG, "1.9.21"), "Version 2.0.0\n\nNew: the Rust app.");
        assert_eq!(changes_since(LOG, "2.0.0"), "");
    }

    #[test]
    fn wrapped_lines_are_put_together() {
        let log =
            "## 2.0.1\n\n* **One thing** that goes\n  on here.\n* Another.\n\nA paragraph\nin two lines.\n";
        assert_eq!(
            changes_since(log, "2.0.0"),
            "Version 2.0.1\n\n•  One thing that goes on here.\n•  Another.\n\nA paragraph in two lines."
        );
        let markdown = changes_markdown(log, "2.0.0");
        assert!(markdown.starts_with("## Version 2.0.1\n\n* **One thing** that goes on here.\n* Another."));
    }

    #[test]
    fn the_built_in_changelog_has_versions() {
        assert!(!changes_since(CHANGELOG, "1.0.0").is_empty());
    }
}
