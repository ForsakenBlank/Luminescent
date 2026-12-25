//! The overlay's pages and the order the page switcher shows them in (`NAV_SECTIONS`, `EXTRA_PAGES` and
//! `nav_order` in the Python app).

/// The pages the switcher has by default, in that order.
pub const NAV_SECTIONS: &[(&str, &str)] = &[
    ("dashboard", "Dashboard"),
    ("automation", "Automation"),
    ("themes", "Themes"),
    ("clipboard", "Clipboard"),
    ("settings", "Settings"),
];

/// Pages you can add to the switcher (Settings → Overlay → Navigation bar).
pub const EXTRA_PAGES: &[(&str, &str)] = &[
    ("notes", "Notes"),
    ("timers", "Timers"),
    ("reminders", "Reminders"),
    ("calculator", "Calculator"),
    ("today", "Today"),
    ("stats", "Usage"),
    ("calendar", "Calendar"),
    ("hearing", "Hearing Guard"),
    ("sysmon", "System Monitor"),
    ("media", "Media"),
    ("syscontrol", "System Settings"),
    ("performance", "Performance"),
    ("screenshots", "Screenshots"),
    ("notifications", "Notifications"),
    ("wallpapers", "Wallpapers"),
];

/// These are always in the switcher, whatever the settings say.
pub const REQUIRED_PAGES: &[&str] = &["dashboard", "settings"];

/// Pages that fill the screen instead of sitting in the panel below the switcher.
pub const FULL_PAGES: &[&str] = &["dashboard", "automation"];

pub fn all_pages() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    NAV_SECTIONS.iter().chain(EXTRA_PAGES)
}

/// The page's name in the switcher, or `None` for a key that is not a page.
pub fn title(key: &str) -> Option<&'static str> {
    all_pages().find(|(k, _)| *k == key).map(|(_, name)| *name)
}

pub fn is_full(key: &str) -> bool {
    FULL_PAGES.contains(&key)
}

/// The pages in the switcher, in order, from `ui.nav_order`: unknown keys and repeats dropped, Dashboard put
/// first and Settings last when they are missing.
pub fn nav_order(wanted: &[String]) -> Vec<String> {
    let mut order: Vec<String> = Vec::new();
    for key in wanted {
        if title(key).is_some() && !order.contains(key) {
            order.push(key.clone());
        }
    }
    for key in REQUIRED_PAGES {
        if !order.iter().any(|k| k == key) {
            let at = if *key == "dashboard" { 0 } else { order.len() };
            order.insert(at, (*key).to_owned());
        }
    }
    order
}

/// The settings key of a page's "Jump to" hotkey.
pub fn hotkey_setting(key: &str) -> String {
    if key == "settings" { "ui.hotkey_settings_page".to_owned() } else { format!("ui.hotkey_{key}") }
}

/// What was clicked on the page of a module that is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    TurnOn,
    Settings,
}

/// The page of a module that is turned off: what it is, what it does and a button that turns it on. The words come
/// from the module's section in Settings.
pub fn placeholder(ui: &mut egui::Ui, key: &str) -> Option<Asked> {
    use crate::widgets::{Button, EmptyState, IconShape};
    if key != "clipboard" && !MODULE_PAGES.contains(&key) {
        ui.centered_and_justified(|ui| ui.add(crate::text::hint(key)));
        return None;
    }
    let module = page_module(key);
    let section = lum_core::settings::Schema::get().sections.iter().find(|s| s.key == module);
    let name = section.map(|s| s.title.clone()).unwrap_or_else(|| capitalised(key));
    let does = section.map(|s| first_sentence(&s.description)).unwrap_or_default();
    let clicked = EmptyState::new(IconShape::of_page(key), format!("{name} is turned off"))
        .text(does)
        .button(Button::primary("Turn it on"))
        .button(Button::ghost("Open its settings"))
        .show(ui)?;
    Some(if clicked == 0 { Asked::TurnOn } else { Asked::Settings })
}

fn first_sentence(text: &str) -> &str {
    text.find(". ").map_or(text, |end| &text[..=end])
}

/// The pages a module draws (`_build_page` in Python's overlay).
const MODULE_PAGES: &[&str] = &[
    "notes",
    "timers",
    "calculator",
    "hearing",
    "sysmon",
    "media",
    "syscontrol",
    "performance",
    "screenshots",
    "wallpapers",
];

fn capitalised(key: &str) -> String {
    let mut chars = key.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// The module whose page `key` is, as Python's overlay named them.
pub fn page_module(key: &str) -> &str {
    match key {
        "timers" => "timer",
        "clipboard" => "snippets",
        "screenshots" => "screenshot",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| (*k).to_owned()).collect()
    }

    #[test]
    fn the_order_keeps_what_it_knows_and_adds_what_it_must() {
        assert_eq!(
            nav_order(&keys(&["themes", "notes", "nope", "themes"])),
            keys(&["dashboard", "themes", "notes", "settings"])
        );
        assert_eq!(nav_order(&[]), keys(&["dashboard", "settings"]));
        assert_eq!(nav_order(&keys(&["settings", "dashboard"])), keys(&["settings", "dashboard"]));
    }

    #[test]
    fn page_names_and_hotkeys() {
        assert_eq!(title("stats"), Some("Usage"));
        assert_eq!(title("gallery"), None);
        assert!(is_full("automation") && !is_full("themes"));
        assert_eq!(hotkey_setting("settings"), "ui.hotkey_settings_page");
        assert_eq!(hotkey_setting("themes"), "ui.hotkey_themes");
    }

    #[test]
    fn every_module_page_has_a_section_that_names_it() {
        let schema = lum_core::settings::Schema::get();
        for key in MODULE_PAGES.iter().chain(&["clipboard"]) {
            let module = page_module(key);
            let section = schema.sections.iter().find(|s| s.key == module).unwrap_or_else(|| panic!("{key}"));
            assert!(!first_sentence(&section.description).is_empty(), "{key}");
        }
        assert_eq!(first_sentence("One thing. Another."), "One thing.");
        assert_eq!(first_sentence("Only 1.5 things"), "Only 1.5 things");
    }
}
