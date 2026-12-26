//! Geist for the UI and Geist Mono for hotkeys, counts and labels, bundled in the binary (the same files as
//! `assets/fonts`). egui has no font weights, so each weight is a family of its own.
//!
//! Qt finds symbols Geist lacks (✕, ✓, ✦, ⚙) in the system's fonts; egui only has what it is given. So every
//! family falls back to the app's icons ([`crate::icon_font`]), to Luminescent Symbols (a subset of DejaVu Sans, `luminescent-rs/assets/fonts`), then to
//! egui's own fonts with their black and white emoji, which cover the emoji the Python app uses as icons.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId};

use crate::widgets::icons::IconLook;

const GEIST: [(&str, &[u8]); 3] = [
    ("Geist", include_bytes!("../../../../assets/fonts/Geist-Regular.ttf")),
    ("Geist Medium", include_bytes!("../../../../assets/fonts/Geist-Medium.ttf")),
    ("Geist SemiBold", include_bytes!("../../../../assets/fonts/Geist-SemiBold.ttf")),
];

const GEIST_MONO: [(&str, &[u8]); 3] = [
    ("Geist Mono", include_bytes!("../../../../assets/fonts/GeistMono-Regular.ttf")),
    ("Geist Mono Medium", include_bytes!("../../../../assets/fonts/GeistMono-Medium.ttf")),
    ("Geist Mono SemiBold", include_bytes!("../../../../assets/fonts/GeistMono-SemiBold.ttf")),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Weight {
    #[default]
    Regular,
    Medium,
    SemiBold,
}

impl Weight {
    /// From a CSS-style number, as the Python code writes them (`qfont(px, 600)`).
    pub fn from_css(weight: u16) -> Weight {
        match weight {
            0..=449 => Weight::Regular,
            450..=549 => Weight::Medium,
            _ => Weight::SemiBold,
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// The family for a weight of Geist or Geist Mono.
pub fn family(weight: Weight, mono: bool) -> FontFamily {
    match (weight, mono) {
        (Weight::Regular, false) => FontFamily::Proportional,
        (Weight::Regular, true) => FontFamily::Monospace,
        (w, false) => FontFamily::Name(GEIST[w.index()].0.into()),
        (w, true) => FontFamily::Name(GEIST_MONO[w.index()].0.into()),
    }
}

/// A font at `px` logical pixels (already scaled by the caller if it should follow the text size).
pub fn font(px: f32, weight: Weight, mono: bool) -> FontId {
    FontId::new(px, family(weight, mono))
}

/// Geist's regular face, for fonts that need it to fall back on (the font picker's rows).
pub const GEIST_REGULAR: &[u8] = GEIST[0].1;

const SYMBOLS: (&str, &[u8]) =
    ("Luminescent Symbols", include_bytes!("../../../assets/fonts/LuminescentSymbols.ttf"));

/// The fonts, each falling back to the icons, the symbols and then to egui's own fonts.
pub fn definitions() -> FontDefinitions {
    definitions_with(&[None, None], IconLook::default())
}

/// A theme's own font, read from its files: the regular, medium and semibold (or bold) faces, the last two
/// only where the family has them.
#[derive(Clone)]
pub struct ThemeFont {
    pub name: String,
    pub faces: [Option<Arc<Vec<u8>>>; 3],
}

impl std::fmt::Debug for ThemeFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThemeFont").field("name", &self.name).finish_non_exhaustive()
    }
}

/// A theme's font for the UI and its own one for hotkeys, counts and code.
pub type ThemeFonts = [Option<ThemeFont>; 2];

/// [`definitions`] with a theme's fonts in front of Geist and Geist Mono in every weight (Geist, the symbols and egui's
/// fonts still fill in what they lack).
pub fn definitions_with(theme: &ThemeFonts, icons: IconLook) -> FontDefinitions {
    let mut fonts = definitions_geist(icons);
    for (theme, mono) in theme.iter().zip([false, true]) {
        let Some(theme) = theme else { continue };
        for (i, weight) in [Weight::Regular, Weight::Medium, Weight::SemiBold].into_iter().enumerate() {
            // a missing weight uses the regular face rather than dropping back to Geist halfway through a line
            let Some(bytes) = theme.faces[i].as_ref().or(theme.faces[0].as_ref()) else { continue };
            let key = format!("Theme {} {i}", theme.name);
            fonts.font_data.insert(key.clone(), Arc::new(FontData::from_owned(bytes.as_ref().clone())));
            if let Some(chain) = fonts.families.get_mut(&family(weight, mono)) {
                chain.insert(0, key);
            }
        }
    }
    fonts
}

fn definitions_geist(icons: IconLook) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let made = FontData::from_owned(crate::icon_font::build(icons));
    fonts.font_data.insert(ICONS.to_owned(), Arc::new(made));
    fonts.font_data.insert(SYMBOLS.0.to_owned(), Arc::new(FontData::from_static(SYMBOLS.1)));
    let mut fallbacks = vec![ICONS.to_owned(), SYMBOLS.0.to_owned()];
    fallbacks.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    for (list, mono) in [(&GEIST, false), (&GEIST_MONO, true)] {
        for (i, (name, bytes)) in list.iter().enumerate() {
            fonts.font_data.insert((*name).to_owned(), Arc::new(FontData::from_static(bytes)));
            // a heavier weight falls back to the regular one, then to egui's fonts
            let mut chain = vec![(*name).to_owned()];
            if i > 0 {
                chain.push(list[0].0.to_owned());
            }
            chain.extend(fallbacks.iter().cloned());
            let weight = [Weight::Regular, Weight::Medium, Weight::SemiBold][i];
            fonts.families.insert(family(weight, mono), chain);
        }
    }
    fonts
}

const ICONS: &str = "Luminescent Icons";

fn generation_id() -> egui::Id {
    egui::Id::unique("lum-fonts-set")
}

/// Every font egui has is replaced by these, the ones added later too (the font picker's rows).
fn set_all(ctx: &egui::Context, fonts: FontDefinitions) {
    ctx.set_fonts(fonts);
    ctx.data_mut(|d| *d.get_temp_mut_or_default::<u64>(generation_id()) += 1);
}

/// Changes whenever all of egui's fonts were replaced: what was added before is gone.
pub fn generation(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp(generation_id())).unwrap_or(0)
}

pub fn install(ctx: &egui::Context) {
    crate::widgets::focus::watch(ctx);
    set_all(ctx, definitions());
}

fn theme_font_id() -> egui::Id {
    egui::Id::unique("lum-theme-font")
}

/// Where loading the theme's font is at: the name wanted, and the files once a thread has read them.
#[derive(Clone, Default)]
struct Following {
    wanted: [String; 2],
    loaded: Arc<std::sync::Mutex<Option<ThemeFonts>>>,
}

/// Uses the theme's `font_family` for the UI. Call it every frame: it only does something when the name changes
/// (the files are found and read on a thread of its own, then installed on a later frame). "Geist", an empty
/// name or a font that is not installed keep the bundled Geist.
pub fn follow_theme(ctx: &egui::Context, name: &str, mono: &str) {
    let (name, mono) = (name.trim(), mono.trim());
    let name = if name == GEIST[0].0 { "" } else { name };
    let mut state: Following = ctx.data(|d| d.get_temp(theme_font_id())).unwrap_or_default();
    let both = [name.to_owned(), mono.to_owned()];
    if state.wanted != both {
        state.wanted = both;
        state.loaded = Arc::default();
        if name.is_empty() && mono.is_empty() {
            use_theme_font(ctx, [None, None]);
        } else {
            let slot = state.loaded.clone();
            let (wanted, ctx2) = (state.wanted.clone(), ctx.clone());
            let spawned = std::thread::Builder::new().name("lum-theme-font".into()).spawn(move || {
                let read = |name: String| {
                    let font = if name.is_empty() { None } else { read_family(&name) };
                    if font.is_none() && !name.is_empty() {
                        tracing::info!("the theme's font {name} is not installed: Geist it is");
                    }
                    font
                };
                let found = wanted.map(read);
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some(found);
                }
                ctx2.request_repaint();
            });
            if let Err(e) = spawned {
                tracing::warn!("could not load the theme's font: {e}");
            }
        }
        ctx.data_mut(|d| d.insert_temp(theme_font_id(), state.clone()));
    }
    let ready = state.loaded.lock().ok().and_then(|mut l| l.take());
    if let Some(fonts) = ready {
        use_theme_font(ctx, fonts);
    }
}

fn in_use_id() -> egui::Id {
    egui::Id::unique("lum-theme-font-in-use")
}

fn use_theme_font(ctx: &egui::Context, fonts: ThemeFonts) {
    set_all(ctx, definitions_with(&fonts, IconLook::of(ctx)));
    ctx.data_mut(|d| d.insert_temp(in_use_id(), fonts));
}

/// Draws the icons this way from now on. Call it every frame: it only does something when that changed.
pub fn follow_icons(ctx: &egui::Context, look: IconLook) {
    if IconLook::of(ctx) == look {
        return;
    }
    look.install(ctx);
    let theme = ctx.data(|d| d.get_temp::<ThemeFonts>(in_use_id())).unwrap_or_default();
    set_all(ctx, definitions_with(&theme, look));
}

/// The regular, medium and semibold faces of the installed family `name`, read from disk. Blocks: call it off
/// the UI thread.
pub fn read_family(name: &str) -> Option<ThemeFont> {
    use lum_platform::fonts::{MEDIUM, REGULAR, SEMIBOLD};
    let families = lum_platform::fonts::installed();
    let family = families.iter().find(|f| f.name.eq_ignore_ascii_case(name))?;
    let read = |weight: u32, exact: bool| -> Option<Arc<Vec<u8>>> {
        let face = family.face(weight)?;
        // a medium that is really the regular file is left out, so the fallback chain is honest
        if exact && face.weight.abs_diff(weight) > 30 {
            return None;
        }
        std::fs::read(&face.path).ok().map(Arc::new)
    };
    let regular = read(REGULAR, false)?;
    Some(ThemeFont {
        name: family.name.clone(),
        faces: [Some(regular), read(MEDIUM, true), read(SEMIBOLD, true)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_weight_has_a_family_that_starts_with_its_own_file() {
        let defs = definitions();
        for mono in [false, true] {
            for weight in [Weight::Regular, Weight::Medium, Weight::SemiBold] {
                let chain = &defs.families[&family(weight, mono)];
                assert!(chain[0].starts_with(if mono { "Geist Mono" } else { "Geist" }), "{chain:?}");
                assert!(chain.contains(&SYMBOLS.0.to_owned()), "the symbols fill in: {chain:?}");
                assert!(chain.len() > 3, "egui's fonts come last: {chain:?}");
            }
        }
        assert_eq!(Weight::from_css(400), Weight::Regular);
        assert_eq!(Weight::from_css(500), Weight::Medium);
        assert_eq!(Weight::from_css(700), Weight::SemiBold);
    }

    /// egui stops with "No glyph" on a symbol no font has, so every one the theme editor writes must be there.
    #[test]
    fn every_symbol_of_the_theme_editor_has_a_glyph() {
        let sources = [
            include_str!("themes/editor/mod.rs"),
            include_str!("themes/editor/pages.rs"),
            include_str!("themes/editor/tools.rs"),
            include_str!("themes/editor/preview.rs"),
            include_str!("themes/editor/desktop/mod.rs"),
            include_str!("themes/editor/desktop/cael.rs"),
            include_str!("themes/editor/desktop/look.rs"),
            include_str!("themes/editor/desktop/borders.rs"),
            include_str!("themes/editor/desktop/term.rs"),
            include_str!("themes/editor/desktop/more.rs"),
            include_str!("themes/editor/desktop/preview.rs"),
            include_str!("themes/editor/desktop/table.rs"),
        ];
        let ctx = egui::Context::default();
        install(&ctx);
        crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        let mut missing: Vec<char> = Vec::new();
        for text in sources {
            // only what sits in quotes is drawn; comments may say anything
            for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for c in line.chars().filter(|c| !c.is_ascii()) {
                    if missing.contains(&c) {
                        continue;
                    }
                    let found = ctx.fonts_mut(|f| f.has_glyph(&font(12.0, Weight::SemiBold, false), c));
                    if !found {
                        missing.push(c);
                    }
                }
            }
        }
        crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        assert!(missing.is_empty(), "no font has {missing:?}");
    }
}
