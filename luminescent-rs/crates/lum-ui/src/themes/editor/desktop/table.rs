//! Every Caelestia colour sorted by what it does on screen, with a plain name and where it shows
//! (`CAEL_GROUPS` in `ui/colour_tools.py`).

/// (group id, title, what the group is, [(key, plain name, where it shows)])
/// One colour row: key, name, where it shows.
pub type Row = (&'static str, &'static str, &'static str);

pub const GROUPS: &[(&str, &str, &str, &[Row])] = &[
    (
        "accent",
        "Main accent",
        "The colour that stands out: what is on, picked or active.",
        &[
            (
                "primary",
                "Accent",
                "The active workspace, sliders, switches that are on, the picked item in the launcher, progress, links.",
            ),
            (
                "onPrimary",
                "Text on the accent",
                "Text and icons drawn on accent-coloured things (the picked launcher item, a switch's knob).",
            ),
            (
                "primaryContainer",
                "Soft accent background",
                "Softer accent areas: the avatar circle, media and network cards, Bluetooth and Wi-Fi rows.",
            ),
            (
                "onPrimaryContainer",
                "Text on the soft accent",
                "Text and icons on the soft accent background.",
            ),
            (
                "inversePrimary",
                "Accent on dark panels",
                "The audio visualiser on the desktop; Qt apps' highlights.",
            ),
            ("surfaceTint", "Accent tint", "A faint wash of the accent on raised surfaces."),
            (
                "primaryFixed",
                "Accent (fixed light)",
                "Pandora and a few spots that keep one shade in light and dark.",
            ),
            ("primaryFixedDim", "Accent (fixed dim)", "As above, a little darker."),
            ("onPrimaryFixed", "Text on fixed accent", "Text on the fixed accent."),
            ("onPrimaryFixedVariant", "Soft text on fixed accent", "Quieter text on the fixed accent."),
            ("primary_paletteKeyColor", "Accent seed", "The colour Caelestia built the accent shades from."),
        ],
    ),
    (
        "accent2",
        "Second accent",
        "A calmer partner to the accent: buttons, the resource rings, toggles.",
        &[
            (
                "secondary",
                "Second accent",
                "Icon buttons, resource rings (CPU, memory) and filled sliders on the dashboard, the terminal cursor.",
            ),
            ("onSecondary", "Text on second accent", "Text drawn on the second accent."),
            (
                "secondaryContainer",
                "Button background",
                "The background of most buttons, toggled icon buttons and the slider tracks. One of the most used colours.",
            ),
            ("onSecondaryContainer", "Button text and icons", "Icons and text on those buttons."),
            ("secondaryFixed", "Second accent (fixed light)", "Pandora and Qt apps (light)."),
            ("secondaryFixedDim", "Second accent (fixed dim)", "Pandora."),
            ("onSecondaryFixed", "Text on fixed second accent", "Rarely used."),
            ("onSecondaryFixedVariant", "Soft text on fixed second accent", "Rarely used."),
            (
                "secondary_paletteKeyColor",
                "Second accent seed",
                "The colour the second accent was built from.",
            ),
        ],
    ),
    (
        "accent3",
        "Third accent",
        "Little highlights: the clock, the user card, network speed.",
        &[
            ("tertiary", "Third accent", "The bar's clock, the desktop clock, network and resource numbers."),
            ("onTertiary", "Text on third accent", "Text on the third accent."),
            (
                "tertiaryContainer",
                "Soft third accent",
                "The user card on the dashboard, menu highlights, media shapes.",
            ),
            ("onTertiaryContainer", "Text on soft third accent", "Text on that soft background."),
            ("tertiaryFixed", "Third accent (fixed light)", "Rarely used."),
            ("tertiaryFixedDim", "Third accent (fixed dim)", "Rarely used."),
            ("onTertiaryFixed", "Text on fixed third accent", "Rarely used."),
            ("onTertiaryFixedVariant", "Soft text on fixed third accent", "Rarely used."),
            ("tertiary_paletteKeyColor", "Third accent seed", "The colour the third accent was built from."),
        ],
    ),
    (
        "surfaces",
        "Backgrounds and surfaces",
        "From the bar's background up through cards, each step a little closer to the text colour.",
        &[
            (
                "surface",
                "Bar and panel background",
                "The bar, the border around the screen and every drawer that slides out of it.",
            ),
            ("background", "Background", "GTK apps' window background and Pandora."),
            ("surfaceContainerLowest", "Lowest layer", "The deepest wells; Qt apps' views."),
            ("surfaceContainerLow", "Low layer", "Menus and the sidebar."),
            (
                "surfaceContainer",
                "Card background",
                "Most cards and boxes on the dashboard, the launcher, notifications groups, switch tracks. The most used background.",
            ),
            (
                "surfaceContainerHigh",
                "Raised card",
                "Text fields, notifications, the lock screen's password box.",
            ),
            (
                "surfaceContainerHighest",
                "Highest layer",
                "Occupied workspaces in the bar, switch tracks when off, spin boxes.",
            ),
            ("surfaceDim", "Dim surface", "GTK and Qt apps' dimmer areas."),
            ("surfaceBright", "Bright surface", "Qt apps (light)."),
            ("surfaceVariant", "Surface (variant)", "nvtop, Qt apps and Pandora."),
            (
                "inverseSurface",
                "Inverted surface",
                "Tooltips and snackbars drawn the other way round; filled sliders.",
            ),
            ("neutral_paletteKeyColor", "Grey seed", "The grey the surfaces were built from."),
            (
                "neutral_variant_paletteKeyColor",
                "Tinted grey seed",
                "The tinted grey outlines were built from.",
            ),
        ],
    ),
    (
        "text",
        "Text and icons",
        "Readable on the backgrounds above.",
        &[
            (
                "onSurface",
                "Text",
                "Most text: titles, names, the clock on the lock screen, the terminal's text.",
            ),
            (
                "onSurfaceVariant",
                "Quiet text and icons",
                "Labels, hints and most icons. The most used colour of all.",
            ),
            ("onBackground", "Text on the background", "GTK apps and Pandora."),
            ("inverseOnSurface", "Text on inverted surface", "Text on tooltips and snackbars."),
        ],
    ),
    (
        "lines",
        "Outlines and shadows",
        "Borders, dividers and what is drawn behind panels.",
        &[
            (
                "outline",
                "Outline",
                "Borders of fields and buttons, dividers, inactive switch knobs, icons in btop and htop.",
            ),
            (
                "outlineVariant",
                "Soft outline",
                "Quieter dividers: under the dashboard's tabs, empty workspaces, the tray menu.",
            ),
            ("shadow", "Shadow", "The shadow under panels and the desktop clock."),
            ("scrim", "Dim behind pop-ups", "The darkening behind pop-ups and the session menu."),
        ],
    ),
    (
        "status",
        "Good and bad",
        "Errors, warnings and success.",
        &[
            ("error", "Error", "The power button, a low battery, wrong passwords, failed things."),
            ("onError", "Text on error", "Text on the error colour."),
            ("errorContainer", "Soft error background", "Error messages and toasts."),
            ("onErrorContainer", "Text on soft error", "Text in error messages."),
            ("success", "Success", "Done and connected toasts; Zed and Pandora."),
            ("onSuccess", "Text on success", "Text on the success colour."),
            ("successContainer", "Soft success background", "Success toasts."),
            ("onSuccessContainer", "Text on soft success", "Text in success toasts."),
        ],
    ),
    (
        "terminal",
        "Terminal",
        "The 16 colours terminals get from Caelestia (each new shell loads them), and the Warp terminal theme.",
        &[
            ("term0", "Black", "Colour 0: dark backgrounds of prompts and tools."),
            ("term1", "Red", "Colour 1: errors, deleted lines."),
            ("term2", "Green", "Colour 2: success, added lines, many prompts."),
            ("term3", "Yellow", "Colour 3: warnings."),
            ("term4", "Blue", "Colour 4: folders, info."),
            ("term5", "Magenta", "Colour 5."),
            ("term6", "Cyan", "Colour 6."),
            ("term7", "White", "Colour 7: plain light text."),
            ("term8", "Bright black (grey)", "Colour 8: comments, hints, suggestions as you type."),
            ("term9", "Bright red", "Colour 9."),
            ("term10", "Bright green", "Colour 10."),
            ("term11", "Bright yellow", "Colour 11."),
            ("term12", "Bright blue", "Colour 12."),
            ("term13", "Bright magenta", "Colour 13."),
            ("term14", "Bright cyan", "Colour 14."),
            ("term15", "Bright white", "Colour 15."),
        ],
    ),
    (
        "named",
        "Named colours for apps",
        "Not used by the shell itself: btop, cava, htop, nvtop, Zed, Pandora and Discord take these when Caelestia themes them.",
        &[
            ("rosewater", "Rosewater", "btop and cava."),
            ("flamingo", "Flamingo", "Rarely used."),
            ("pink", "Pink", "Zed and Pandora."),
            ("mauve", "Mauve", "btop, cava, Zed, Pandora."),
            ("red", "Red", "btop, htop, nvtop (high use), Zed."),
            ("maroon", "Maroon", "btop, cava, htop, nvtop, Zed."),
            ("peach", "Peach", "btop, htop, nvtop, Zed."),
            ("yellow", "Yellow", "btop, htop, nvtop, Zed."),
            ("green", "Green", "btop, cava, htop, nvtop, Zed: graphs and meters."),
            ("teal", "Teal", "btop, cava, htop, nvtop, Zed."),
            ("sky", "Sky", "btop, cava, Zed."),
            ("sapphire", "Sapphire", "btop, cava, htop, nvtop, Zed."),
            ("blue", "Blue", "btop, cava, htop, nvtop, Zed."),
            ("lavender", "Lavender", "btop and cava."),
        ],
    ),
    (
        "steps",
        "Text and surface steps for apps",
        "Catppuccin-style steps a few apps use: text at the top, crust at the bottom.",
        &[
            ("text", "Text", "Apps' main text."),
            ("subtext1", "Subtext 1", "Zed."),
            ("subtext0", "Subtext 0", "Zed and Pandora."),
            ("overlay2", "Overlay 2", "Rarely used."),
            ("overlay1", "Overlay 1", "Pandora."),
            ("overlay0", "Overlay 0", "Rarely used."),
            ("surface2", "Surface 2", "Rarely used."),
            ("surface1", "Surface 1", "Rarely used."),
            ("surface0", "Surface 0", "Rarely used."),
            ("base", "Base", "Rarely used."),
            ("mantle", "Mantle", "Rarely used."),
            ("crust", "Crust", "Rarely used."),
        ],
    ),
    (
        "kde",
        "KDE and Qt apps",
        "Links and states in Qt and KDE apps (Dolphin, Kate...).",
        &[
            ("klink", "Links", "Links in Qt apps."),
            ("klinkSelection", "Links (selected)", "Links in a selection."),
            ("kvisited", "Visited links", "Links you have opened."),
            ("kvisitedSelection", "Visited links (selected)", "Visited links in a selection."),
            ("knegative", "Bad", "Errors in Qt apps."),
            ("knegativeSelection", "Bad (selected)", "Errors in a selection."),
            ("kneutral", "Warning", "Warnings in Qt apps."),
            ("kneutralSelection", "Warning (selected)", "Warnings in a selection."),
            ("kpositive", "Good", "Success in Qt apps."),
            ("kpositiveSelection", "Good (selected)", "Success in a selection."),
        ],
    ),
];

/// (group id, plain name, where it shows) for a Caelestia colour; unknown ones go under Other.
pub fn info(key: &str) -> (&'static str, String, &'static str) {
    for (gid, _, _, rows) in GROUPS {
        if let Some((_, name, place)) = rows.iter().find(|r| r.0 == key) {
            return (gid, (*name).to_owned(), place);
        }
    }
    (
        "other",
        lum_desktop::caelestia::nice(key),
        "A colour this version of Caelestia has that Luminescent does not know yet.",
    )
}

/// The keys of one group, in order.
pub fn group_keys(gid: &str) -> Vec<&'static str> {
    GROUPS.iter().find(|g| g.0 == gid).map(|g| g.3.iter().map(|r| r.0).collect()).unwrap_or_default()
}

/// (group id, title, note, keys present) in display order, unknown keys last under Other.
pub fn groups<'a>(
    keys: impl IntoIterator<Item = &'a str>,
) -> Vec<(&'static str, &'static str, &'static str, Vec<String>)> {
    let keys: Vec<&str> = keys.into_iter().collect();
    let mut out = Vec::new();
    for (gid, title, note, rows) in GROUPS {
        let present: Vec<String> =
            rows.iter().filter(|r| keys.contains(&r.0)).map(|r| r.0.to_owned()).collect();
        if !present.is_empty() {
            out.push((*gid, *title, *note, present));
        }
    }
    let mut rest: Vec<String> = keys
        .iter()
        .filter(|k| !GROUPS.iter().any(|g| g.3.iter().any(|r| r.0 == **k)))
        .map(|k| (*k).to_owned())
        .collect();
    rest.sort();
    if !rest.is_empty() {
        out.push(("other", "Other", "Colours Luminescent has no description for yet.", rest));
    }
    out
}

/// A search word for a colour family ("green", "blues") as `tones::family` names it.
pub fn search_family(q: &str) -> Option<&'static str> {
    let word = q.strip_suffix('s').unwrap_or(q);
    Some(match word {
        "green" => "greens",
        "blue" => "blues",
        "red" | "pink" => "reds",
        "orange" | "brown" => "oranges",
        "yellow" => "yellows",
        "teal" | "cyan" => "cyans",
        "purple" | "violet" | "magenta" => "purples",
        "grey" | "gray" => "greys",
        _ => return None,
    })
}

/// Caelestia colours matched to the theme's own (`CAELESTIA_MATCH`): Caelestia key, theme role.
pub const MATCH: [(&str, &str); 30] = [
    ("primary", "primary"),
    ("surfaceTint", "primary"),
    ("onPrimary", "on_primary"),
    ("primaryContainer", "primary_muted"),
    ("onPrimaryContainer", "primary_text"),
    ("background", "bg_base"),
    ("surface", "bg_base"),
    ("surfaceDim", "bg_base"),
    ("base", "bg_base"),
    ("surfaceContainerLowest", "bg_base"),
    ("crust", "bg_base"),
    ("mantle", "bg_frame"),
    ("surfaceContainerLow", "bg_frame"),
    ("surfaceContainer", "bg_card"),
    ("surfaceVariant", "bg_card"),
    ("surface0", "bg_card"),
    ("surfaceContainerHigh", "bg_card_hover"),
    ("surfaceBright", "bg_card_hover"),
    ("surface1", "bg_card_hover"),
    ("surfaceContainerHighest", "bg_header"),
    ("surface2", "bg_header"),
    ("onBackground", "text_primary"),
    ("onSurface", "text_primary"),
    ("text", "text_primary"),
    ("onSurfaceVariant", "text_secondary"),
    ("subtext1", "text_secondary"),
    ("subtext0", "text_muted"),
    ("outline", "text_muted"),
    ("overlay0", "text_muted"),
    ("outlineVariant", "border"),
];

/// The terminal's colours in groups (`TERM_GROUPS`): id, title, keys.
pub const TERM_GROUPS: [(&str, &str, &[&str]); 4] = [
    ("basics", "Basics", &["background", "foreground", "cursorColor", "selectionBackground"]),
    ("extra", "Accents 16 to 18", &["colour16", "colour17", "colour18"]),
    ("normal", "Normal", &["black", "red", "green", "yellow", "blue", "purple", "cyan", "white"]),
    (
        "bright",
        "Bright",
        &[
            "brightBlack",
            "brightRed",
            "brightGreen",
            "brightYellow",
            "brightBlue",
            "brightPurple",
            "brightCyan",
            "brightWhite",
        ],
    ),
];

/// "brightRed" as "Bright red", "colour16" as "Accent (16)".
pub fn term_label(name: &str) -> String {
    let known = match name {
        "background" => "Background",
        "foreground" => "Text",
        "cursorColor" => "Cursor",
        "selectionBackground" => "Selection",
        "colour16" => "Accent (16)",
        "colour17" => "Second accent (17)",
        "colour18" => "Third accent (18)",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let spaced = name.replace("bright", "bright ").to_lowercase();
    let mut chars = spaced.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// The colour slots a line of the start-up can use, with their names (`SLOT_NAMES`).
pub fn slot_names() -> Vec<(&'static str, String)> {
    lum_desktop::terminal::SLOTS.iter().map(|(key, _)| (*key, term_label(key))).collect()
}

/// What each fastfetch line shows, in plain words (`INFO_NAMES`).
pub fn info_name(kind: &str) -> &str {
    match kind {
        "os" => "Distro",
        "kernel" => "Kernel",
        "uptime" => "Uptime",
        "shell" => "Shell",
        "packages" => "Packages",
        "memory" => "Memory",
        "cpu" => "Processor",
        "gpu" => "Graphics card",
        "wm" => "Window manager",
        "terminal" => "Terminal",
        "disk" => "Disk",
        "battery" => "Battery",
        "host" => "Computer",
        "title" => "User",
        "localip" => "Local IP",
        "datetime" => "Date and time",
        "colors" => "Colour dots",
        other => other,
    }
}

/// Terminal colours from a Caelestia scheme, the way Caelestia gives them to terminals (`term_from_caelestia`).
pub fn term_from_caelestia(cols: &lum_theme::tones::Colours) -> lum_theme::tones::Colours {
    let mut out = lum_theme::tones::Colours::new();
    let pairs = [
        ("foreground", "onSurface"),
        ("background", "surface"),
        ("cursorColor", "secondary"),
        ("selectionBackground", "secondaryContainer"),
        ("colour16", "primary"),
        ("colour17", "secondary"),
        ("colour18", "tertiary"),
    ];
    for (k, ck) in pairs {
        if let Some(v) = cols.get(ck).filter(|v| lum_theme::Rgb::is_hex(v)) {
            out.insert(k.to_owned(), v.to_uppercase());
        }
    }
    // NAMES go black, brightBlack, red, brightRed...: normal colours are term0-7, bright term8-15
    for (i, name) in lum_desktop::terminal::NAMES[4..20].iter().enumerate() {
        let n = i / 2 + if i % 2 == 1 { 8 } else { 0 };
        if let Some(v) = cols.get(&format!("term{n}")).filter(|v| lum_theme::Rgb::is_hex(v)) {
            out.insert((*name).to_owned(), v.to_uppercase());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_plainly() {
        assert_eq!(term_label("brightRed"), "Bright red");
        assert_eq!(term_label("colour16"), "Accent (16)");
        assert_eq!(info("surfaceContainer").1, "Card background");
        assert_eq!(info("someNewColour").0, "other");
        assert_eq!(search_family("greens"), Some("greens"));
        let gs = groups(["primary", "term3", "zzz"]);
        assert_eq!(gs.iter().map(|g| g.0).collect::<Vec<_>>(), ["accent", "terminal", "other"]);
    }

    #[test]
    fn terminal_colours_come_from_caelestia_like_caelestia_gives_them() {
        let mut c = lum_theme::tones::Colours::new();
        c.insert("surface".into(), "#101010".into());
        c.insert("term9".into(), "#ff0000".into());
        c.insert("term1".into(), "#aa0000".into());
        let t = term_from_caelestia(&c);
        assert_eq!(t.get("background").map(String::as_str), Some("#101010"));
        assert_eq!(t.get("brightRed").map(String::as_str), Some("#FF0000"));
        assert_eq!(t.get("red").map(String::as_str), Some("#AA0000"));
    }
}
