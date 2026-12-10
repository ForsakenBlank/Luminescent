use lum_core::version;

/// The changelog this build was made with, for the "What is new" message after an update.
pub const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// The changelog's entries newer than `old`, as plain text: each `## 1.2.3` heading becomes "Version 1.2.3" and
/// the bold marks go. Empty when nothing is newer.
pub fn changes_since(changelog: &str, old: &str) -> String {
    let mut out = Vec::new();
    let mut keep = false;
    for line in changelog.lines() {
        if let Some(heading) = line.strip_prefix("## ") {
            let tag = heading.trim();
            keep = version::newer(tag, old);
            if keep {
                out.push(format!("Version {tag}"));
            }
            continue;
        }
        if keep {
            out.push(line.replace("**", ""));
        }
    }
    out.join("\n").trim().to_owned()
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
            "Version 2.0.0\n\nNew: the Rust app.\n\nVersion 1.9.21\n\n- a fix"
        );
        assert_eq!(changes_since(LOG, "1.9.21"), "Version 2.0.0\n\nNew: the Rust app.");
        assert_eq!(changes_since(LOG, "2.0.0"), "");
    }

    #[test]
    fn the_built_in_changelog_has_versions() {
        assert!(!changes_since(CHANGELOG, "1.0.0").is_empty());
    }
}
