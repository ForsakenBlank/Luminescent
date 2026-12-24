//! How the Windows & desktop page is laid out: its headings, and a few options that go together.

/// The headings of the long Windows & desktop page, in their order.
pub const SUBHEADINGS: [&str; 4] = ["Gaps and borders", "Opacity", "Blur and shadow", "Behaviour"];

/// Under which heading of the page one of its options is, "" for an option of another page.
pub fn subheading(key: &str) -> &'static str {
    let Some(path) = key.strip_prefix("hypr:") else { return "" };
    match path {
        "general:gaps_in"
        | "general:gaps_out"
        | "general:border_size"
        | "general:resize_on_border"
        | "decoration:rounding" => SUBHEADINGS[0],
        "decoration:active_opacity"
        | "decoration:inactive_opacity"
        | "decoration:dim_inactive"
        | "decoration:dim_strength" => SUBHEADINGS[1],
        "animations:enabled"
        | "general:layout"
        | "misc:vrr"
        | "misc:focus_on_activate"
        | "misc:animate_manual_resizes"
        | "dwindle:preserve_split"
        | "binds:workspace_back_and_forth"
        | "misc:disable_hyprland_logo"
        | "misc:disable_splash_rendering" => SUBHEADINGS[3],
        _ if path.starts_with("decoration:") => SUBHEADINGS[2],
        _ => "",
    }
}

/// A few of Hyprland's options that go together: name, what it is, and the options as JSON values.
pub type Preset = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

pub const PRESETS: [Preset; 3] = [
    (
        "Compact",
        "Hardly any gaps, a thin border",
        &[
            ("general:gaps_in", "2"),
            ("general:gaps_out", "4"),
            ("general:border_size", "1"),
            ("decoration:rounding", "6"),
        ],
    ),
    (
        "Roomy",
        "Wide gaps and round corners",
        &[
            ("general:gaps_in", "8"),
            ("general:gaps_out", "20"),
            ("general:border_size", "2"),
            ("decoration:rounding", "16"),
        ],
    ),
    (
        "Performance",
        "No blur, shadows or animations: the least work for the graphics card",
        &[
            ("decoration:blur:enabled", "false"),
            ("decoration:shadow:enabled", "false"),
            ("animations:enabled", "false"),
            ("decoration:active_opacity", "1.0"),
            ("decoration:inactive_opacity", "1.0"),
        ],
    ),
];
