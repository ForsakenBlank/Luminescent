//! Comparing version numbers the way `core/updates.py` does: `v1.9.21`, `1.9.21` and `2.0.0-dev` are read as
//! numbers part by part, with the letters in a part dropped, so `2.0.0-dev` counts as 2.0.0.

/// The first three numbers of a version, missing ones as 0.
pub fn parts(tag: &str) -> Vec<u64> {
    let mut out: Vec<u64> = tag
        .trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|part| {
            let digits: String = part.chars().filter(char::is_ascii_digit).collect();
            digits.parse().unwrap_or(0)
        })
        .collect();
    while out.len() < 3 {
        out.push(0);
    }
    out
}

/// Is `tag` newer than `than`?
pub fn newer(tag: &str, than: &str) -> bool {
    parts(tag) > parts(than)
}

/// The same version, written either way (`v2.0.0` and `2.0.0`).
pub fn same(a: &str, b: &str) -> bool {
    parts(a) == parts(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("v2.0.0", "1.9.21"));
        assert!(newer("1.10", "1.9.21"));
        assert!(!newer("v1.9.21", "1.9.21"));
        assert!(!newer("1.9.3", "1.9.21"));
        assert!(same("2.0.0-dev", "v2.0.0"));
        assert_eq!(parts("2"), vec![2, 0, 0]);
        assert_eq!(parts(""), vec![0, 0, 0]);
        // Python's parts keep a fourth number too, so 1.9.21.1 is newer than 1.9.21
        assert!(newer("1.9.21.1", "1.9.21"));
    }
}
