//! The fonts installed on the system, grouped by family, for the font pickers (the theme's font and Caelestia's
//! six). On Linux fontconfig knows them; `fc-list` is asked once, off the UI thread. Elsewhere the list is empty
//! and the pickers fall back to typing a name.

use std::path::PathBuf;

/// One file of a family: its style ("Regular", "SemiBold Italic"), fontconfig's weight (80 regular, 100 medium,
/// 180 semibold, 200 bold) and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub style: String,
    pub weight: u32,
    pub italic: bool,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Family {
    pub name: String,
    /// Every letter is as wide as the next (fontconfig's spacing 90 or 100).
    pub mono: bool,
    pub faces: Vec<Face>,
}

impl Family {
    pub fn is_serif(&self) -> bool {
        let lower = self.name.to_lowercase();
        lower.contains("serif") && !lower.contains("sans")
    }

    pub fn is_nerd(&self) -> bool {
        self.name.contains("Nerd Font")
    }

    /// The upright face closest to `weight`.
    pub fn face(&self, weight: u32) -> Option<&Face> {
        let upright = self.faces.iter().filter(|f| !f.italic);
        let any = || self.faces.iter();
        upright
            .clone()
            .min_by_key(|f| f.weight.abs_diff(weight))
            .or_else(|| any().min_by_key(|f| f.weight.abs_diff(weight)))
    }
}

/// fontconfig's weights for the three egui families the app has.
pub const REGULAR: u32 = 80;
pub const MEDIUM: u32 = 100;
pub const SEMIBOLD: u32 = 180;

/// Every installed family, sorted by name. Asks fontconfig, so call it off the UI thread.
pub fn installed() -> Vec<Family> {
    #[cfg(target_os = "linux")]
    {
        let out = std::process::Command::new("fc-list")
            .args(["--format", "%{family[0]}|%{style[0]}|%{spacing}|%{weight}|%{file}\\n"])
            .output();
        match out {
            Ok(out) if out.status.success() => parse(&String::from_utf8_lossy(&out.stdout)),
            Ok(_) | Err(_) => {
                tracing::info!("fc-list gave no fonts: the font pickers take a typed name");
                Vec::new()
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    Vec::new()
}

/// Reads `fc-list`'s lines (`family|style|spacing|weight|file`) into families.
pub fn parse(text: &str) -> Vec<Family> {
    let mut families: std::collections::BTreeMap<String, Family> = std::collections::BTreeMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.splitn(5, '|').collect();
        let [name, style, spacing, weight, file] = parts[..] else { continue };
        let name = name.trim();
        if name.is_empty() || file.is_empty() {
            continue;
        }
        // variable fonts give a range, "[40 200]": the lightest end stands in
        let weight = weight.trim_matches(['[', ']']).split_whitespace().next().and_then(|w| w.parse().ok());
        let lower = style.to_lowercase();
        let face = Face {
            style: style.to_owned(),
            weight: weight.unwrap_or(REGULAR),
            italic: lower.contains("italic") || lower.contains("oblique"),
            path: PathBuf::from(file),
        };
        let mono = matches!(spacing.trim().parse::<u32>(), Ok(90 | 100));
        let entry = families.entry(name.to_owned()).or_insert_with(|| Family {
            name: name.to_owned(),
            mono,
            faces: Vec::new(),
        });
        entry.mono |= mono;
        entry.faces.push(face);
    }
    families.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
JetBrainsMono Nerd Font Mono|Bold|100|200|/usr/share/fonts/JBMono-Bold.ttf
JetBrainsMono Nerd Font Mono|Regular|100|80|/usr/share/fonts/JBMono-Regular.ttf
Noto Serif|Regular||80|/usr/share/fonts/NotoSerif-Regular.ttf
Noto Serif|Italic||80|/usr/share/fonts/NotoSerif-Italic.ttf
Inter|Regular||[100 900]|/usr/share/fonts/Inter.ttf
broken line
";

    #[test]
    fn families_group_their_files_and_say_what_they_are() {
        let list = parse(SAMPLE);
        assert_eq!(list.len(), 3);
        let mono = list.iter().find(|f| f.name.starts_with("JetBrains")).unwrap();
        assert!(mono.mono && mono.is_nerd() && !mono.is_serif());
        assert_eq!(mono.face(SEMIBOLD).unwrap().style, "Bold");
        assert_eq!(mono.face(REGULAR).unwrap().style, "Regular");
        let serif = list.iter().find(|f| f.name == "Noto Serif").unwrap();
        assert!(serif.is_serif() && !serif.mono);
        assert!(!serif.face(REGULAR).unwrap().italic, "upright first");
        assert_eq!(list.iter().find(|f| f.name == "Inter").unwrap().faces[0].weight, 100);
    }
}
