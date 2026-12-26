//! A font picker: a button that shows the font's name in that font, and a pop-up to find another one, with a
//! fuzzy search, filters (All, Sans, Serif, Mono, Nerd Fonts), favourites and the ones used last at the top,
//! every row in its own font, and a line to try it on. Used for the theme's font and Caelestia's six.
//!
//! The installed fonts are listed once, on a thread (`lum_platform::fonts`). A row's font is read from disk on a
//! thread when the row is first seen and added to egui then; the rest of the time it costs nothing.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{FontFamily, FontId, Id, Rect, Response, Sense, Stroke, StrokeKind, Ui, vec2};
use lum_platform::fonts::Family;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32String};
use serde_json::{Value, json};

use crate::fonts::Weight;
use crate::paint;
use crate::text::Text;
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::{TextInput, segmented};

/// The bundled font every theme starts with.
pub const DEFAULT: &str = lum_theme::palette::DEFAULT_FONT;

const FILTERS: [&str; 5] = ["All", "Sans", "Serif", "Mono", "Nerd Fonts"];
const ROW_H: f32 = 30.0;
/// At most this many fonts are read for their rows in one go, and this many kept in egui in all (each one is a
/// font file in memory).
const LOAD_AT_ONCE: usize = 30;
const LOADED_MOST: usize = 160;
const RECENT_MOST: usize = 8;

/// A family's name and its regular face's bytes, read for a row.
type FontFile = (String, Vec<u8>);

/// The installed fonts, the rows' fonts loaded so far, and the favourites and recent picks.
#[derive(Clone, Default)]
struct Catalog {
    families: Option<Arc<Vec<Family>>>,
    listing: Arc<Mutex<Option<Vec<Family>>>>,
    asked: bool,
    loaded: HashSet<String>,
    /// Which set of egui's fonts they were added to.
    generation: u64,
    /// Handed to egui in this pass: it has them from the next one, and until then drew boxes for letters.
    arriving: Vec<(u64, String)>,
    pending: HashSet<String>,
    read: Arc<Mutex<Vec<FontFile>>>,
    prefs: Prefs,
}

#[derive(Clone, Default)]
struct Prefs {
    path: Option<PathBuf>,
    favourites: Vec<String>,
    recent: Vec<String>,
}

fn catalog_id() -> Id {
    Id::unique("lum-font-catalog")
}

fn catalog(ctx: &egui::Context) -> Catalog {
    let mut c = ctx.data(|d| d.get_temp::<Catalog>(catalog_id())).unwrap_or_default();
    let generation = crate::fonts::generation(ctx);
    if c.generation != generation {
        // a theme with another font replaced them all: the rows' fonts have to be added again
        c.generation = generation;
        c.loaded.clear();
        c.arriving.clear();
    }
    c
}

fn store(ctx: &egui::Context, c: Catalog) {
    ctx.data_mut(|d| d.insert_temp(catalog_id(), c));
}

/// Where the favourites and recent fonts are kept (`data/fonts.json`). Call it once at the start.
pub fn install_prefs(ctx: &egui::Context, path: PathBuf) {
    let saved = lum_core::store::load_json(&path).unwrap_or(Value::Null);
    let list = |key: &str| -> Vec<String> {
        saved[key]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    };
    let mut c = catalog(ctx);
    c.prefs = Prefs { favourites: list("favourites"), recent: list("recent"), path: Some(path) };
    store(ctx, c);
}

fn save_prefs(prefs: &Prefs) {
    let Some(path) = prefs.path.clone() else { return };
    let value = json!({"favourites": prefs.favourites, "recent": prefs.recent});
    // a tiny file, but the UI never waits on the disk
    let spawned = std::thread::Builder::new().name("lum-font-prefs".into()).spawn(move || {
        let text = lum_core::pyjson::to_string(&value, lum_core::pyjson::Style::indented(2));
        if let Err(e) = lum_core::store::save_text(&path, &text) {
            tracing::warn!("could not save the font favourites: {e}");
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("could not save the font favourites: {e}");
    }
}

/// The installed fonts, once a thread has listed them (it starts on the first call).
fn families(ctx: &egui::Context) -> Option<Arc<Vec<Family>>> {
    let mut c = catalog(ctx);
    if c.families.is_none() {
        if let Some(list) = c.listing.lock().ok().and_then(|mut l| l.take()) {
            c.families = Some(Arc::new(list));
        } else if !c.asked {
            c.asked = true;
            let (slot, ctx2) = (c.listing.clone(), ctx.clone());
            let spawned = std::thread::Builder::new().name("lum-fonts".into()).spawn(move || {
                let list = lum_platform::fonts::installed();
                if let Ok(mut slot) = slot.lock() {
                    *slot = Some(list);
                }
                ctx2.request_repaint();
            });
            if let Err(e) = spawned {
                tracing::warn!("could not list the fonts: {e}");
            }
        }
    }
    let out = c.families.clone();
    store(ctx, c);
    out
}

fn preview_family(name: &str) -> FontFamily {
    FontFamily::Name(format!("lum-pick {name}").into())
}

/// The font a row or the button draws `name` in: its own once loaded, else the UI's.
pub(crate) fn font_for(ctx: &egui::Context, name: &str, px: f32) -> FontId {
    if catalog(ctx).loaded.contains(name) {
        FontId::new(px, preview_family(name))
    } else {
        crate::fonts::font(px, Weight::Regular, false)
    }
}

/// Adds the fonts read last time to egui, and reads the ones of `names` not loaded yet on a thread.
pub(crate) fn load_previews(ctx: &egui::Context, names: &[String]) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let mut c = catalog(ctx);
    let pass = crate::window::root_pass(ctx);
    let (new, there): (Vec<_>, Vec<_>) =
        std::mem::take(&mut c.arriving).into_iter().partition(|(at, _)| *at == pass);
    c.arriving = new;
    c.loaded.extend(there.into_iter().map(|(_, name)| name));
    let ready: Vec<FontFile> = c.read.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default();
    for (name, bytes) in ready {
        c.pending.remove(&name);
        let family = preview_family(&name);
        ctx.add_font(FontInsert::new(
            &format!("lum-pick {name}"),
            egui::FontData::from_owned(bytes),
            vec![InsertFontFamily { family: family.clone(), priority: FontPriority::Highest }],
        ));
        // the UI's font fills in what the picked one lacks, so no row ever runs out of glyphs
        ctx.add_font(FontInsert::new(
            &format!("lum-pick-fallback {name}"),
            egui::FontData::from_static(crate::fonts::GEIST_REGULAR),
            vec![InsertFontFamily { family, priority: FontPriority::Lowest }],
        ));
        c.arriving.push((pass, name));
        ctx.request_repaint();
    }
    let room = LOADED_MOST.saturating_sub(c.loaded.len() + c.arriving.len() + c.pending.len());
    let wanted: Vec<String> = names
        .iter()
        .filter(|n| {
            !c.loaded.contains(*n)
                && !c.arriving.iter().any(|(_, a)| a == *n)
                && !c.pending.contains(*n)
                && n.as_str() != DEFAULT
        })
        .take(LOAD_AT_ONCE.min(room))
        .cloned()
        .collect();
    if let (false, Some(all)) = (wanted.is_empty(), c.families.clone()) {
        c.pending.extend(wanted.iter().cloned());
        let (slot, ctx2) = (c.read.clone(), ctx.clone());
        let spawned = std::thread::Builder::new().name("lum-font-rows".into()).spawn(move || {
            let mut got = Vec::new();
            for name in wanted {
                let face =
                    all.iter().find(|f| f.name == name).and_then(|f| f.face(lum_platform::fonts::REGULAR));
                if let Some(bytes) = face.and_then(|face| std::fs::read(&face.path).ok()) {
                    got.push((name, bytes));
                }
            }
            if let Ok(mut slot) = slot.lock() {
                slot.extend(got);
            }
            ctx2.request_repaint();
        });
        if let Err(e) = spawned {
            tracing::warn!("could not read fonts for the picker: {e}");
        }
    }
    store(ctx, c);
}

/// What one pop-up remembers while it is open.
#[derive(Clone, Default)]
struct Open {
    query: String,
    filter: usize,
    sample: String,
    hovered: Option<String>,
    /// The row the arrows are on: the first match until they are used.
    at: usize,
    /// The search box has had the cursor, so it is not taken back from the other boxes.
    ready: bool,
}

pub struct FontPicker<'a> {
    id: Id,
    value: &'a mut String,
    mono: bool,
    width: f32,
    name: String,
}

impl<'a> FontPicker<'a> {
    /// A picker for the font name in `value` (empty or [`DEFAULT`] is the bundled Geist).
    pub fn new(id: Id, value: &'a mut String) -> FontPicker<'a> {
        FontPicker { id, value, mono: false, width: 260.0, name: "Font".to_owned() }
    }

    /// Opens on the Mono filter (Caelestia's monospace font).
    pub fn mono(mut self, mono: bool) -> FontPicker<'a> {
        self.mono = mono;
        self
    }

    pub fn width(mut self, width: f32) -> FontPicker<'a> {
        self.width = width;
        self
    }

    pub fn name(mut self, name: impl Into<String>) -> FontPicker<'a> {
        self.name = name.into();
        self
    }

    /// Draws it; the response is marked changed when a font was picked.
    pub fn show(self, ui: &mut Ui) -> Response {
        let FontPicker { id, value, mono, width, name } = self;
        let tokens = Tokens::of(ui.ctx());
        let ctx = ui.ctx().clone();
        let current = if value.trim().is_empty() { DEFAULT.to_owned() } else { value.trim().to_owned() };
        let list = families(&ctx);
        load_previews(&ctx, std::slice::from_ref(&current));
        let (rect, mut response) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
        if ui.is_rect_visible(rect) {
            // the same box as a drop-down list
            let open = egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&response));
            paint::fill(ui.painter(), rect, tokens.rs(), &tokens, Role::BgFrame, 1.0);
            let border = match (open, response.hovered()) {
                (true, _) => tokens.p.primary,
                (false, true) => tokens.p.text_muted,
                _ => tokens.p.border,
            };
            let stroke = Stroke::new(1.0, border);
            ui.painter().rect_stroke(rect, tokens.rs(), stroke, StrokeKind::Inside);
            let shown = if current == DEFAULT { format!("{DEFAULT} (the default)") } else { current.clone() };
            let galley =
                ui.painter().layout_no_wrap(shown, font_for(&ctx, &current, 13.0), tokens.p.text_primary);
            let at = rect.left_center() + vec2(10.0, -galley.size().y / 2.0);
            let words = Rect::from_min_max(rect.min, rect.max - vec2(26.0, 0.0));
            ui.painter().with_clip_rect(words).galley(at, galley, tokens.p.text_primary);
            let arrow = rect.right_center() - vec2(14.0, 0.0);
            super::choice::chevron(ui.painter(), arrow, vec2(8.0, 5.0), false, tokens.p.text_muted);
            super::focus::ring(ui, &response, rect, tokens.rs(), &tokens);
        }
        let installed =
            |l: &Vec<Family>| l.is_empty() || l.iter().any(|f| f.name.eq_ignore_ascii_case(&current));
        if current != DEFAULT && list.as_ref().is_some_and(|l| !installed(l)) {
            let text = format!("{current} is not installed here: Geist is used instead.");
            ui.add(Text::new(text).px(11.0).tone(Tone::Danger).wrap());
        }
        let state_id = id.with("open");
        if !egui::Popup::is_id_open(&ctx, egui::Popup::default_response_id(&response)) {
            // starts over the next time it opens
            ctx.data_mut(|d| d.remove::<Open>(state_id));
        }
        let mut picked = None;
        egui::Popup::from_toggle_button_response(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(380.0)
            .show(|ui| {
                let mut open: Open = ui.ctx().data(|d| d.get_temp(state_id)).unwrap_or_else(|| Open {
                    filter: if mono { 3 } else { 0 },
                    sample: "The quick brown fox jumps over the lazy dog 0123456789".to_owned(),
                    ..Default::default()
                });
                picked = popup(ui, &mut open, list.as_deref(), &current, id);
                ui.ctx().data_mut(|d| d.insert_temp(state_id, open));
                if picked.is_some() {
                    ui.close();
                }
            });
        if let Some(font) = picked {
            remember(&ctx, &font);
            *value = font;
            response.mark_changed();
        }
        response
    }
}

fn remember(ctx: &egui::Context, font: &str) {
    let mut c = catalog(ctx);
    c.prefs.recent.retain(|f| f != font);
    c.prefs.recent.insert(0, font.to_owned());
    c.prefs.recent.truncate(RECENT_MOST);
    save_prefs(&c.prefs);
    store(ctx, c);
}

fn toggle_favourite(ctx: &egui::Context, font: &str) {
    let mut c = catalog(ctx);
    if c.prefs.favourites.iter().any(|f| f == font) {
        c.prefs.favourites.retain(|f| f != font);
    } else {
        c.prefs.favourites.push(font.to_owned());
    }
    save_prefs(&c.prefs);
    store(ctx, c);
}

/// The names to list, best first: the default, favourites and recent picks (when nothing is typed), then every
/// family the filter keeps; or the fuzzy matches of `query`.
pub fn listed(
    families: &[Family],
    query: &str,
    filter: usize,
    favourites: &[String],
    recent: &[String],
) -> Vec<String> {
    let keep = |f: &Family| match filter {
        1 => !f.mono && !f.is_serif(),
        2 => f.is_serif(),
        3 => f.mono,
        4 => f.is_nerd(),
        _ => true,
    };
    if query.trim().is_empty() {
        let mut names: Vec<String> = Vec::new();
        if filter == 0 {
            names.push(DEFAULT.to_owned());
        }
        for name in favourites.iter().chain(recent) {
            if families.iter().any(|f| f.name == *name && keep(f)) && !names.contains(name) {
                names.push(name.clone());
            }
        }
        let rest: Vec<String> =
            families.iter().filter(|f| keep(f) && !names.contains(&f.name)).map(|f| f.name.clone()).collect();
        names.extend(rest);
        return names;
    }
    let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
    let mut matcher = Matcher::new(nucleo_matcher::Config::DEFAULT);
    let mut scored: Vec<(u32, &str)> = families
        .iter()
        .filter(|f| keep(f))
        .filter_map(|f| {
            let hay = Utf32String::from(f.name.as_str());
            pattern.score(hay.slice(..), &mut matcher).map(|s| (s, f.name.as_str()))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    scored.into_iter().map(|(_, n)| n.to_owned()).collect()
}

/// The pop-up's contents; gives back the font picked.
fn popup(ui: &mut Ui, open: &mut Open, list: Option<&Vec<Family>>, current: &str, id: Id) -> Option<String> {
    let ctx = ui.ctx().clone();
    let tokens = Tokens::of(&ctx);
    ui.spacing_mut().item_spacing.y = 6.0;
    let width = ui.available_width();
    let search_id = id.with("search");
    let input = TextInput::new(&mut open.query).hint("Find a font…").width(width).name("Find a font");
    let search = ui.add(input.id(search_id));
    if !std::mem::replace(&mut open.ready, true) {
        search.request_focus();
    }
    let mut start_over = search.changed();
    if let Some(i) = segmented(ui, &FILTERS, open.filter) {
        open.filter = i;
        start_over = true;
    }
    let Some(list) = list else {
        ui.add(Text::new("Looking for your fonts…").px(12.0).tone(Tone::Muted));
        return None;
    };
    if list.is_empty() {
        let text = "No list of fonts on this system: type the name instead.";
        ui.add(Text::new(text).px(12.0).tone(Tone::Help).wrap());
        let mut typed = current.to_owned();
        let edited = ui.add(TextInput::new(&mut typed).width(width).name("Font name"));
        return (edited.lost_focus() && typed.trim() != current).then(|| typed.trim().to_owned());
    }
    let prefs = catalog(&ctx).prefs;
    let names = listed(list, &open.query, open.filter, &prefs.favourites, &prefs.recent);
    let mut picked = None;
    let step = if search.has_focus() {
        ui.input_mut(|i| {
            let mut pressed = |key| i.consume_key(egui::Modifiers::NONE, key);
            i32::from(pressed(egui::Key::ArrowDown)) - i32::from(pressed(egui::Key::ArrowUp))
        })
    } else {
        0
    };
    if start_over {
        open.at = 0;
    }
    open.at = open.at.saturating_add_signed(step as isize).min(names.len().saturating_sub(1));
    // a one-line box gives the focus up on Enter
    if (search.has_focus() || search.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        picked = names.get(open.at).cloned();
    }
    if names.is_empty() {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 90.0), Sense::hover());
        let mut room = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        super::EmptyState::new(super::IconShape::Search, "No font matches").show(&mut room);
    }
    let mut star = None;
    let mut seen: Vec<String> = Vec::new();
    open.hovered = None;
    let show = (step != 0 || start_over).then_some(open.at);
    super::virtual_list_at(ui, id.with("rows"), names.len(), ROW_H, 300.0, show, |ui, i| {
        let name = &names[i];
        seen.push(name.clone());
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
        let favourite = prefs.favourites.contains(name);
        let star_rect = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), vec2(22.0, 22.0));
        if response.hovered() {
            open.hovered = Some(name.clone());
            paint::fill(ui.painter(), rect, tokens.rs(), &tokens, Role::BgCardHover, 1.0);
        } else if name == current {
            paint::fill(ui.painter(), rect, tokens.rs(), &tokens, Role::PrimaryMuted, 1.0);
        }
        if i == open.at {
            let edge = Stroke::new(1.0, tokens.p.primary);
            ui.painter().rect_stroke(rect, tokens.rs(), edge, StrokeKind::Inside);
        }
        let text = if name == DEFAULT { format!("{DEFAULT} (the default)") } else { name.clone() };
        let galley = ui.painter().layout_no_wrap(text, font_for(&ctx, name, 14.0), tokens.p.text_primary);
        let at = rect.left_center() + vec2(10.0, -galley.size().y / 2.0);
        ui.painter().with_clip_rect(rect.shrink2(vec2(30.0, 0.0))).galley(at, galley, tokens.p.text_primary);
        if name != DEFAULT {
            let colour = if favourite { tokens.p.primary } else { tokens.p.text_muted };
            let glyph = if favourite { "★" } else { "☆" };
            let font = tokens.font(13.0, Weight::Regular, false);
            ui.painter().text(star_rect.center(), egui::Align2::CENTER_CENTER, glyph, font, colour);
        }
        if response.clicked() {
            let on_star = response.interact_pointer_pos().is_some_and(|p| star_rect.contains(p));
            if on_star && name != DEFAULT {
                star = Some(name.clone());
            } else {
                picked = Some(name.clone());
            }
        }
        response
    });
    load_previews(&ctx, &seen);
    if let Some(name) = star {
        toggle_favourite(&ctx, &name);
    }
    let shown = open
        .hovered
        .clone()
        .or_else(|| names.get(open.at).filter(|_| open.at > 0 || !open.query.is_empty()).cloned())
        .unwrap_or_else(|| current.to_owned());
    ui.separator();
    ui.add(TextInput::new(&mut open.sample).width(width).name("Try it on"));
    for px in [13.0, 20.0] {
        let galley = ui.painter().layout(
            open.sample.clone(),
            font_for(&ctx, &shown, px),
            tokens.p.text_primary,
            width,
        );
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        ui.painter().galley(rect.min, galley, tokens.p.text_primary);
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family(name: &str, mono: bool) -> Family {
        Family { name: name.to_owned(), mono, faces: Vec::new() }
    }

    #[test]
    fn the_glyphs_are_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        for c in ['★', '☆', '…'] {
            let font = crate::fonts::font(13.0, Weight::Regular, false);
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, c)), "{c}");
        }
    }

    #[test]
    fn favourites_and_recent_come_first_and_filters_keep_their_kind() {
        let all = vec![family("Inter", false), family("JetBrains Mono", true), family("Noto Serif", false)];
        let names = listed(&all, "", 0, &["Noto Serif".into()], &["Inter".into()]);
        assert_eq!(names, ["Geist", "Noto Serif", "Inter", "JetBrains Mono"]);
        assert_eq!(listed(&all, "", 3, &[], &[]), ["JetBrains Mono"]);
        assert_eq!(listed(&all, "", 2, &[], &[]), ["Noto Serif"]);
        assert_eq!(listed(&all, "jbm", 0, &[], &[]), ["JetBrains Mono"], "a fuzzy search");
    }
}
