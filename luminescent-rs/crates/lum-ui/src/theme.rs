//! The palette and the design tokens every widget reads, from `core/theme.py`.
//!
//! The theme store (`lum-theme`) works out the colours; this turns them into egui colours. Each frame widgets
//! read the current [`Tokens`] from the context, so a theme change restyles everything on the next frame with
//! nothing to rebuild.

use std::sync::Arc;

use egui::style::{ScrollStyle, Selection, TextCursorStyle, WidgetVisuals, Widgets};
use egui::{Color32, CornerRadius, FontId, Margin, Shadow, Stroke, Style, TextStyle, Vec2, Visuals};

use crate::anim;
use crate::fonts::{self, Weight};

pub const DANGER: Color32 = Color32::from_rgb(0xE8, 0x64, 0x5E);
pub const WARNING: Color32 = Color32::from_rgb(0xE0, 0xAE, 0x3F);
pub const OK: Color32 = Color32::from_rgb(0x3F, 0xBF, 0x74);
const ALARM: Color32 = Color32::from_rgb(0xF2, 0xB7, 0x05);

pub use lum_theme::{GradientKind, Role};

/// A colour role painted as a gradient. `angle` works like CSS: the direction it runs in, 0 = upwards,
/// 90 = to the right.
#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub kind: GradientKind,
    pub angle: f32,
    /// Sorted by position, at least two.
    pub stops: Vec<(f32, Color32)>,
}

impl Gradient {
    pub fn new(kind: GradientKind, angle: f32, mut stops: Vec<(f32, Color32)>) -> Option<Gradient> {
        if stops.len() < 2 {
            return None;
        }
        for stop in &mut stops {
            stop.0 = stop.0.clamp(0.0, 1.0);
        }
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some(Gradient { kind, angle: angle.rem_euclid(360.0), stops })
    }

    /// The colour at position `t` (0 to 1), like `gradient_at`.
    pub fn at(&self, t: f32) -> Color32 {
        let first = self.stops[0];
        if t <= first.0 {
            return first.1;
        }
        for pair in self.stops.windows(2) {
            let ((p0, c0), (p1, c1)) = (pair[0], pair[1]);
            if t <= p1 {
                let f = if p1 <= p0 { 0.0 } else { (t - p0) / (p1 - p0) };
                return mix(c0, c1, f);
            }
        }
        self.stops[self.stops.len() - 1].1
    }
}

/// `a` blended towards `b` by `t`, like `theme.mix` (Python's `round` sends halves to the even number).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = f64::from(t);
    let ch = |x: u8, y: u8| {
        (f64::from(x) + (f64::from(y) - f64::from(x)) * t).round_ties_even().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}

/// `colour` with an alpha from 0 to 1, like `theme.rgba`.
pub fn alpha(colour: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = colour.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

pub fn luminance(c: Color32) -> f32 {
    0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())
}

/// `c`, lighter or darker until it can be seen on `behind`.
pub fn seen_on(c: lum_theme::Rgb, behind: Color32) -> Color32 {
    let c = colour(c);
    let to = readable_on(behind);
    let steps = (0..=10).map(|i| mix(c, to, i as f32 / 10.0));
    steps.into_iter().find(|c| contrast_of(*c, behind) >= 3.5).unwrap_or(to)
}

/// Black or white, whichever can be read on `c`.
pub fn readable_on(c: Color32) -> Color32 {
    colour(lum_theme::tones::readable_on(lum_theme::Rgb::new(c.r(), c.g(), c.b()), None))
}

pub fn colour(c: lum_theme::Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

impl From<&lum_theme::Gradient> for Gradient {
    fn from(g: &lum_theme::Gradient) -> Gradient {
        Gradient {
            kind: g.kind,
            angle: g.angle as f32,
            stops: g.stops.iter().map(|&(p, c)| (p as f32, colour(c))).collect(),
        }
    }
}

impl From<&lum_theme::Palette> for Palette {
    fn from(p: &lum_theme::Palette) -> Palette {
        let c = |role: Role| colour(p.get(role));
        Palette {
            primary: c(Role::Primary),
            primary_hover: c(Role::PrimaryHover),
            primary_muted: c(Role::PrimaryMuted),
            primary_text: c(Role::PrimaryText),
            on_primary: c(Role::OnPrimary),
            bg_base: c(Role::BgBase),
            bg_card: c(Role::BgCard),
            bg_card_hover: c(Role::BgCardHover),
            bg_frame: c(Role::BgFrame),
            bg_header: c(Role::BgHeader),
            border: c(Role::Border),
            text_primary: c(Role::TextPrimary),
            text_secondary: c(Role::TextSecondary),
            text_muted: c(Role::TextMuted),
            folder_color: c(Role::FolderColor),
            folder_border: c(Role::FolderBorder),
            danger: p.status[0].map_or(DANGER, colour),
            warning: p.status[1].map_or(WARNING, colour),
            alarm: p.status[1].map_or(ALARM, colour),
            ok: p.status[2].map_or(OK, colour),
            radius: p.radius.clamp(0, 40) as u8,
            font_family: p.font_family.clone(),
            glow: p.glow,
            style: p.style.clone(),
            background_image: p.background_image.clone(),
            image_opacity: p.image_opacity.clamp(0.0, 1.0) as f32,
            gradients: p.gradients.iter().map(|(r, g)| (*r, Gradient::from(g))).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub primary: Color32,
    pub primary_hover: Color32,
    pub primary_muted: Color32,
    /// Accent-coloured text (links, PINNED, "+" glyphs).
    pub primary_text: Color32,
    /// Text drawn on an accent-coloured background.
    pub on_primary: Color32,
    pub bg_base: Color32,
    pub bg_card: Color32,
    pub bg_card_hover: Color32,
    pub bg_frame: Color32,
    pub bg_header: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub folder_color: Color32,
    pub folder_border: Color32,
    /// What went wrong, and buttons that delete.
    pub danger: Color32,
    pub warning: Color32,
    /// The same for the big warnings in the middle of the screen, brighter unless the theme picks one.
    pub alarm: Color32,
    pub ok: Color32,
    pub radius: u8,
    pub font_family: String,
    /// The accent glow around the overlay (off in performance mode).
    pub glow: bool,
    /// The theme's shapes.
    pub style: lum_theme::style::Style,
    /// Drawn behind the overlay content, empty for none.
    pub background_image: String,
    pub image_opacity: f32,
    pub gradients: Vec<(Role, Gradient)>,
}

impl Palette {
    /// Near-black with a bluey-purple accent (the default).
    pub fn dark() -> Palette {
        Palette::from(&lum_theme::Palette::dark())
    }

    /// White with a yellow accent.
    pub fn light() -> Palette {
        Palette::from(&lum_theme::Palette::light())
    }

    pub fn colour(&self, role: Role) -> Color32 {
        match role {
            Role::Primary => self.primary,
            Role::PrimaryHover => self.primary_hover,
            Role::PrimaryMuted => self.primary_muted,
            Role::PrimaryText => self.primary_text,
            Role::OnPrimary => self.on_primary,
            Role::BgBase => self.bg_base,
            Role::BgCard => self.bg_card,
            Role::BgCardHover => self.bg_card_hover,
            Role::BgFrame => self.bg_frame,
            Role::BgHeader => self.bg_header,
            Role::Border => self.border,
            Role::TextPrimary => self.text_primary,
            Role::TextSecondary => self.text_secondary,
            Role::TextMuted => self.text_muted,
            Role::FolderColor => self.folder_color,
            Role::FolderBorder => self.folder_border,
        }
    }

    pub fn gradient(&self, role: Role) -> Option<&Gradient> {
        self.gradients.iter().find(|(r, _)| *r == role).map(|(_, g)| g)
    }

    fn towards(&self, to: &Palette, t: f32) -> Palette {
        let c = |role: Role| mix(self.colour(role), to.colour(role), t);
        let gradients = to
            .gradients
            .iter()
            .map(|(role, g)| {
                // from the old gradient when it runs the same way, else from the old plain colour
                let old =
                    self.gradient(*role).filter(|old| (old.kind, old.stops.len()) == (g.kind, g.stops.len()));
                let stops = g.stops.iter().enumerate().map(|(i, (at, colour))| match old {
                    Some(old) => {
                        (old.stops[i].0 + (at - old.stops[i].0) * t, mix(old.stops[i].1, *colour, t))
                    }
                    None => (*at, mix(self.colour(*role), *colour, t)),
                });
                let angle = old.map_or(g.angle, |old| old.angle + (g.angle - old.angle) * t);
                (*role, Gradient { kind: g.kind, angle, stops: stops.collect() })
            })
            .collect();
        // one picture at a time: the old one goes in the first half, the new one comes in the second
        let same = self.background_image == to.background_image;
        let (image, opacity) = if same {
            (to, self.image_opacity + (to.image_opacity - self.image_opacity) * t)
        } else if t < 0.5 {
            (self, self.image_opacity * (1.0 - 2.0 * t))
        } else {
            (to, to.image_opacity * (2.0 * t - 1.0))
        };
        let radius = f32::from(self.radius) + (f32::from(to.radius) - f32::from(self.radius)) * t;
        Palette {
            primary: c(Role::Primary),
            primary_hover: c(Role::PrimaryHover),
            primary_muted: c(Role::PrimaryMuted),
            primary_text: c(Role::PrimaryText),
            on_primary: c(Role::OnPrimary),
            bg_base: c(Role::BgBase),
            bg_card: c(Role::BgCard),
            bg_card_hover: c(Role::BgCardHover),
            bg_frame: c(Role::BgFrame),
            bg_header: c(Role::BgHeader),
            border: c(Role::Border),
            text_primary: c(Role::TextPrimary),
            text_secondary: c(Role::TextSecondary),
            text_muted: c(Role::TextMuted),
            folder_color: c(Role::FolderColor),
            folder_border: c(Role::FolderBorder),
            danger: mix(self.danger, to.danger, t),
            warning: mix(self.warning, to.warning, t),
            alarm: mix(self.alarm, to.alarm, t),
            ok: mix(self.ok, to.ok, t),
            radius: radius.round() as u8,
            font_family: to.font_family.clone(),
            glow: to.glow,
            style: self.style.towards(&to.style, t),
            background_image: image.background_image.clone(),
            image_opacity: opacity,
            gradients,
        }
    }

    /// The line round cards, inputs and panels.
    pub fn line(&self) -> Stroke {
        Stroke::new(self.style.border_width, self.border)
    }

    /// The corners of something small (a tick box, a badge, a key cap) that are `usual` pixels in most themes: square
    /// in a theme without corners, rounder in a very round one.
    pub fn chip(&self, usual: f32) -> f32 {
        let r = self.style.control_radius.unwrap_or(f32::from(self.radius));
        usual * if r < 6.0 { r / 6.0 } else { (r / 14.0).clamp(1.0, 1.7) }
    }

    /// The corners of a pill or a switch that is twice `half` high.
    pub fn pill(&self, half: f32) -> f32 {
        match self.style.pill_radius {
            Some(r) => r.min(half),
            None if self.radius == 0 => 0.0,
            None => half,
        }
    }

    /// The background is light (picks the light tray icon, the pale scrim and so on).
    pub fn is_light(&self) -> bool {
        luminance(self.bg_base) > 140.0
    }
}

/// The palette with what Settings → Appearance says about shapes and lines.
fn dressed(mut p: Palette, settings: &lum_core::settings::Settings) -> Palette {
    if !settings.get_bool("appearance.theme_style", true) {
        p.style = lum_theme::style::Style::default();
    }
    match settings.get_str("appearance.border_style").unwrap_or_default() {
        "none" => p.style.border_width = 0.0,
        "accent" => p.border = mix(p.border, p.primary, 0.45),
        _ => {}
    }
    p
}

/// Settings → Appearance → Shape of buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonShape {
    #[default]
    Theme,
    Square,
    Rounded,
    Pill,
}

/// The sizes text comes in, before Settings → Text size.
pub mod scale {
    /// A page's name.
    pub const TITLE: f32 = 20.0;
    /// The name of a part of a page or of an open note.
    pub const SECTION: f32 = 15.0;
    /// The sentence under a page's name.
    pub const SUBTITLE: f32 = 12.5;
}

/// How text and colours are picked: a palette plus the Text size setting and the hover switch.
#[derive(Debug, Clone, PartialEq)]
pub struct Tokens {
    pub p: Palette,
    /// Settings → Overlay & Interface → Text size, 0.8 to 1.6.
    pub text_scale: f32,
    /// Settings → Animations → Hover effects.
    pub hover: bool,
    /// Settings → Overlay & Interface → Performance mode: no glow, no background image, no animation.
    pub performance: bool,
    /// Settings → General → Enter saves and closes: Enter in an edit window saves it and closes it.
    pub enter_saves: bool,
    /// Settings → Overlay & Interface → Show where the keyboard is.
    pub focus_ring: bool,
    /// Settings → Appearance → Text contrast.
    pub contrast: Contrast,
    /// Settings → Appearance → GIF speed for every GIF the app plays: 0 is Paused, else 0.25 to 4.
    pub gif_speed: f64,
    /// Settings → Appearance → Space between things: 0.85, 1 or 1.15.
    pub density: f32,
    pub button_shape: ButtonShape,
    /// Settings → Appearance → Shadow under pages and dialogs: how dark, 0 for none.
    pub shadow: f32,
    /// The lists down the side of Settings and other pages.
    pub side: crate::widgets::sidebar::Look,
    /// The looks a theme gives single modules, notifications (`toasts`) and warnings (`alerts`), as whole palettes.
    pub sections: Vec<(String, Palette)>,
    /// The theme's own navigation bar: the options of `nav` it sets.
    pub nav: Option<Arc<serde_json::Map<String, serde_json::Value>>>,
    /// Between a dark and a light theme: the tint of a dimmed screen on its way from one to the other.
    pub scrim_now: Option<Color32>,
}

/// The colour a label takes, as the `tone` property in the Python stylesheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Primary,
    Secondary,
    Muted,
    /// Sentences that explain something: muted, but always light or dark enough to read.
    Help,
    /// `primary_text`: accent-coloured text.
    Accent,
    /// The accent itself.
    Accent2,
    Danger,
}

/// How far the grey texts stand out (`appearance.contrast`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Contrast {
    /// Exactly the theme's own greys.
    Soft,
    #[default]
    Normal,
    Strong,
}

/// How much two colours stand out from each other, 1 to 21 (WCAG).
pub fn contrast_of(a: Color32, b: Color32) -> f32 {
    let light = |c: Color32| {
        let part = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A theme change on its way.
#[derive(Clone)]
struct Fade {
    from: Arc<Tokens>,
    to: Arc<Tokens>,
    serial: u64,
}

fn fade_id() -> egui::Id {
    egui::Id::unique("lum-theme-fade")
}

fn tokens_id() -> egui::Id {
    egui::Id::unique("lum-tokens")
}

impl Tokens {
    pub fn new(p: Palette, text_scale: f32) -> Tokens {
        let text_scale = if text_scale.is_finite() { text_scale.clamp(0.8, 1.6) } else { 1.0 };
        Tokens {
            p,
            text_scale,
            hover: true,
            performance: false,
            enter_saves: true,
            focus_ring: true,
            contrast: Contrast::Normal,
            gif_speed: 1.0,
            density: 1.0,
            button_shape: ButtonShape::Theme,
            shadow: 0.0,
            side: Default::default(),
            sections: Vec::new(),
            nav: None,
            scrim_now: None,
        }
    }

    /// The look `t` of the way (0 to 1) from this one to `to`: colours blend, and the picture goes and the new
    /// one comes.
    fn towards(&self, to: &Tokens, t: f32) -> Tokens {
        let sections = to
            .sections
            .iter()
            .map(|(key, p)| {
                let from = self.sections.iter().find(|(k, _)| k == key).map_or(&self.p, |(_, p)| p);
                (key.clone(), from.towards(p, t))
            })
            .collect();
        Tokens {
            p: self.p.towards(&to.p, t),
            sections,
            scrim_now: Some(mix(self.scrim(), to.scrim(), t)),
            ..to.clone()
        }
    }

    /// Makes these the tokens every widget reads, blending from the ones before for a moment ("Crossfade when the
    /// theme changes"). [`Tokens::fade`] carries it on.
    pub fn change_to(self, ctx: &egui::Context) {
        let from = Tokens::of(ctx);
        let id = fade_id();
        if from.p == self.p {
            ctx.data_mut(|d| d.remove::<Fade>(id));
            self.install(ctx);
            return;
        }
        let serial = ctx.data(|d| d.get_temp::<u64>(id)).unwrap_or(0) + 1;
        ctx.data_mut(|d| {
            d.insert_temp(id, serial);
            d.insert_temp(id, Fade { from, to: Arc::new(self), serial });
        });
        Tokens::fade(ctx);
    }

    /// One step of the blend after a theme change; does nothing (and asks for no frames) when there is none.
    /// Gives back true when the tokens changed.
    pub fn fade(ctx: &egui::Context) -> bool {
        let id = fade_id();
        let Some(fade) = ctx.data(|d| d.get_temp::<Fade>(id)) else { return false };
        let step = id.with(fade.serial);
        let t = anim::value_from(ctx, step, 0.0, 1.0, anim::Kind::Theme, 340.0, anim::Ease::Linear);
        if t >= 1.0 {
            ctx.data_mut(|d| d.remove::<Fade>(id));
            anim::forget(ctx, step);
            (*fade.to).clone().install(ctx);
        } else {
            fade.from.towards(&fade.to, t).install(ctx);
        }
        ctx.request_repaint();
        true
    }

    /// The palette with the Text size, Hover effects, Performance mode, Enter saves and closes and GIF speed settings applied.
    pub fn with_settings(p: Palette, settings: &lum_core::settings::Settings) -> Tokens {
        let mut tokens = Tokens::new(p, settings.get_f64("ui.text_scale").unwrap_or(1.0) as f32);
        tokens.hover = settings.get_bool("animations.hover", true);
        tokens.performance = settings.get_bool("ui.performance_mode", false);
        tokens.enter_saves = settings.get_bool("general.enter_saves", true);
        tokens.focus_ring = settings.get_bool("ui.focus_ring", true);
        tokens.contrast = match settings.get_str("appearance.contrast").unwrap_or_default() {
            "soft" => Contrast::Soft,
            "strong" => Contrast::Strong,
            _ => Contrast::Normal,
        };
        let text = |key: &str| settings.get_str(key).unwrap_or_default();
        tokens.density = match text("appearance.density") {
            "compact" => 0.85,
            "roomy" => 1.15,
            _ => 1.0,
        };
        tokens.button_shape = match text("appearance.button_shape") {
            "square" => ButtonShape::Square,
            "rounded" => ButtonShape::Rounded,
            "pill" => ButtonShape::Pill,
            _ => ButtonShape::Theme,
        };
        tokens.shadow = match text("appearance.shadow") {
            "soft" => 0.3,
            "strong" => 0.6,
            _ => 0.0,
        };
        tokens.side = crate::widgets::sidebar::Look {
            width: settings.get_f64("appearance.sidebar_width").unwrap_or(220.0).clamp(180.0, 300.0) as f32,
            collapsed: settings.get_bool("appearance.sidebar_collapsed", false),
            marker: match text("appearance.sidebar_marker") {
                "bar" => crate::widgets::sidebar::Marker::Bar,
                "outline" => crate::widgets::sidebar::Marker::Outline,
                _ => crate::widgets::sidebar::Marker::Pill,
            },
        };
        tokens.p = dressed(tokens.p, settings);
        tokens.gif_speed = crate::gif::clean_speed(settings.get_f64("appearance.gif_speed").unwrap_or(1.0));
        tokens
    }

    /// The tokens of a theme: its palette and what it gives single modules, with the settings applied.
    pub fn of_theme(
        palette: &lum_theme::Palette,
        sections: &[(String, lum_theme::Section)],
        settings: &lum_core::settings::Settings,
    ) -> Tokens {
        let mut tokens = Tokens::with_settings(Palette::from(palette), settings);
        tokens.sections = sections
            .iter()
            .map(|(key, section)| {
                (key.clone(), dressed(Palette::from(&palette.with_section(section)), settings))
            })
            .collect();
        tokens
    }

    /// These tokens with one module's own look (`with module_colours(key)`), or `None` when the theme gives it
    /// none. Draw that module's windows with them.
    pub fn for_section(&self, key: &str) -> Option<Tokens> {
        let (_, p) = self.sections.iter().find(|(k, _)| k == key)?;
        Some(Tokens { p: p.clone(), sections: Vec::new(), ..self.clone() })
    }

    /// The accent glow around the overlay and panels is wanted.
    pub fn glow(&self) -> bool {
        self.p.glow && self.p.style.glow_strength > 0.0 && !self.performance
    }

    pub fn dark() -> Tokens {
        Tokens::new(Palette::dark(), 1.0)
    }

    pub fn light() -> Tokens {
        Tokens::new(Palette::light(), 1.0)
    }

    /// The tokens the context was given last (Dark until something installs others).
    pub fn of(ctx: &egui::Context) -> Arc<Tokens> {
        ctx.data(|d| d.get_temp::<Arc<Tokens>>(tokens_id())).unwrap_or_else(|| Arc::new(Tokens::dark()))
    }

    /// Makes these the tokens every widget reads and restyles egui's own widgets to match.
    pub fn install(self, ctx: &egui::Context) {
        let style = Arc::new(self.style());
        let theme = if self.p.is_light() { egui::Theme::Light } else { egui::Theme::Dark };
        ctx.set_style_of(egui::Theme::Dark, style.clone());
        ctx.set_style_of(egui::Theme::Light, style);
        ctx.set_theme(theme);
        ctx.data_mut(|d| d.insert_temp(tokens_id(), Arc::new(self)));
    }

    /// The corner radius of panels and big cards.
    pub fn r(&self) -> f32 {
        f32::from(self.p.radius)
    }

    /// Small controls: buttons, inputs, hovered rows (never sharp unless the theme is).
    pub fn rs(&self) -> f32 {
        if let Some(own) = self.p.style.control_radius {
            return own;
        }
        let r = self.r();
        r.min((r - 4.0).max(6.0))
    }

    /// The corners of a button that is `height` high.
    pub fn button_radius(&self, height: f32) -> f32 {
        match self.button_shape {
            ButtonShape::Theme => self.rs().min(height / 2.0),
            ButtonShape::Square => 0.0,
            ButtonShape::Rounded => 8.0,
            ButtonShape::Pill => height / 2.0,
        }
    }

    /// How high a control is that is `usual` pixels at the normal density. Large text always fits.
    pub fn control_h(&self, usual: f32) -> f32 {
        (usual * self.density).max(self.fs(13.0) * 1.35 + 8.0).round()
    }

    /// Room between things that is `usual` pixels at the normal density.
    pub fn gap(&self, usual: f32) -> f32 {
        (usual * self.density).round()
    }

    /// The shadow under a page or a dialog, when there is one.
    pub fn page_shadow(&self, rect: egui::Rect, radius: f32) -> Option<egui::Shape> {
        let color = Color32::from_black_alpha((self.shadow * 255.0) as u8);
        let shadow = Shadow { offset: [0, 10], blur: 34, spread: 2, color };
        (self.shadow > 0.0).then(|| shadow.as_shape(rect, CornerRadius::from(radius)).into())
    }

    /// Boxes inside a panel.
    pub fn rb(&self) -> f32 {
        (self.r() - 2.0).max(0.0)
    }

    /// A font size in pixels at the chosen text size, like `fs()`: always a whole number, because letters drawn
    /// at 10.5 px are softer than at 10.
    pub fn fs(&self, px: f32) -> f32 {
        (px * self.text_scale).round_ties_even().max(1.0)
    }

    /// `qfont(px, weight, mono)`: scaled with the text size.
    pub fn font(&self, px: f32, weight: Weight, mono: bool) -> FontId {
        fonts::font(self.fs(px), weight, mono)
    }

    pub fn tone(&self, tone: Tone) -> Color32 {
        match tone {
            Tone::Primary => self.p.text_primary,
            Tone::Secondary => self.p.text_secondary,
            Tone::Muted if self.contrast == Contrast::Strong => self.readable(self.p.text_muted, 4.5),
            Tone::Muted => self.p.text_muted,
            Tone::Help => match self.contrast {
                Contrast::Soft => self.p.text_muted,
                Contrast::Normal => self.readable(self.p.text_muted, 4.5),
                Contrast::Strong => self.readable(self.p.text_muted, 7.0),
            },
            Tone::Accent => self.p.primary_text,
            Tone::Accent2 => self.p.primary,
            Tone::Danger => self.p.danger,
        }
    }

    /// `colour` moved towards the secondary and then the primary text until it stands out `least` to one from panels
    /// and cards. A theme whose own text does not reach that gets its text colour.
    fn readable(&self, colour: Color32, least: f32) -> Color32 {
        let reads =
            |c: Color32| [self.p.bg_base, self.p.bg_card].iter().all(|bg| contrast_of(c, *bg) >= least);
        let steps = [(colour, self.p.text_secondary), (self.p.text_secondary, self.p.text_primary)];
        for (from, to) in steps {
            for i in 0..=8 {
                let c = mix(from, to, i as f32 / 8.0);
                if reads(c) {
                    return c;
                }
            }
        }
        self.p.text_primary
    }

    /// The tint of a dimmed screen: near-black on dark themes, a pale paper colour on light ones.
    pub fn scrim(&self) -> Color32 {
        if let Some(now) = self.scrim_now {
            return now;
        }
        if self.p.is_light() { Color32::from_rgb(236, 236, 230) } else { Color32::from_rgb(6, 6, 10) }
    }

    /// A border that leans towards the accent: hovered cards and boxes.
    pub fn hover_border(&self, amount: f32) -> Color32 {
        mix(self.p.border, self.p.primary, amount)
    }

    pub fn glow_alpha(&self) -> f32 {
        self.p.style.glow_strength * if self.p.is_light() { 0.32 } else { 0.26 }
    }

    /// egui's own widgets (text fields, scroll bars, menus, tooltips, combo pop-ups) in the stylesheet's look.
    pub fn style(&self) -> Style {
        let p = &self.p;
        let light = p.is_light();
        let rs = CornerRadius::from(self.rs());
        let state = |bg: Color32, stroke: Color32, fg: Color32| WidgetVisuals {
            bg_fill: bg,
            weak_bg_fill: bg,
            bg_stroke: Stroke::new(1.0, stroke),
            corner_radius: rs,
            fg_stroke: Stroke::new(1.0, fg),
            expansion: 0.0,
        };
        let widgets = Widgets {
            noninteractive: WidgetVisuals {
                bg_fill: p.bg_base,
                weak_bg_fill: p.bg_base,
                bg_stroke: Stroke::new(1.0, p.border),
                corner_radius: rs,
                fg_stroke: Stroke::new(1.0, p.text_primary),
                expansion: 0.0,
            },
            inactive: state(p.bg_card, p.border, p.text_primary),
            hovered: state(p.bg_card_hover, if self.hover { p.text_muted } else { p.border }, p.text_primary),
            active: state(p.bg_card_hover, p.text_muted, p.text_primary),
            open: state(p.bg_card_hover, p.border, p.text_primary),
        };
        let shadow = Shadow {
            offset: [0, p.style.shadow_offset as i8],
            blur: p.style.shadow_blur as u8,
            spread: 0,
            color: Color32::from_black_alpha(match p.style.shadow_opacity {
                Some(a) => (a * 255.0) as u8,
                None if light => 30,
                None => 110,
            }),
        };
        let visuals = Visuals {
            dark_mode: !light,
            override_text_color: None,
            weak_text_color: Some(p.text_muted),
            widgets,
            selection: Selection { bg_fill: p.primary_muted, stroke: Stroke::new(1.0, p.text_primary) },
            hyperlink_color: p.primary_text,
            faint_bg_color: p.bg_card,
            extreme_bg_color: p.bg_frame,
            text_edit_bg_color: Some(p.bg_frame),
            code_bg_color: p.bg_frame,
            warn_fg_color: p.warning,
            error_fg_color: p.danger,
            window_corner_radius: CornerRadius::from(self.r() + 4.0),
            window_shadow: shadow,
            window_fill: p.bg_base,
            window_stroke: Stroke::new(1.0, p.border),
            window_highlight_topmost: false,
            menu_corner_radius: CornerRadius::from(self.rb()),
            panel_fill: p.bg_base,
            popup_shadow: shadow,
            text_cursor: TextCursorStyle { stroke: Stroke::new(1.5, p.primary), ..Default::default() },
            button_frame: true,
            collapsing_header_frame: false,
            indent_has_left_vline: false,
            striped: false,
            slider_trailing_fill: true,
            interact_cursor: Some(egui::CursorIcon::PointingHand),
            image_loading_spinners: false,
            // egui thickens light text on dark by default, which made every label look half a weight too bold
            text_options: egui::epaint::TextOptions {
                color_transfer_function: egui::epaint::FontColorTransferFunction::Off,
                ..Default::default()
            },
            ..if light { Visuals::light() } else { Visuals::dark() }
        };

        let mut style = Style { visuals, ..Style::default() };
        style.text_styles = [
            (TextStyle::Small, self.font(11.0, Weight::Regular, false)),
            (TextStyle::Body, self.font(13.0, Weight::Regular, false)),
            (TextStyle::Button, self.font(13.0, Weight::Medium, false)),
            (TextStyle::Heading, self.font(20.0, Weight::SemiBold, false)),
            (TextStyle::Monospace, self.font(12.0, Weight::Regular, true)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = Vec2::new(8.0, self.gap(6.0));
        s.button_padding = Vec2::new(12.0, self.gap(6.0));
        s.interact_size = Vec2::new(24.0, self.control_h(30.0));
        s.menu_margin = Margin::same(5);
        s.menu_width = crate::widgets::menu::MIN_WIDTH;
        s.window_margin = Margin::same(14);
        s.icon_width = 16.0;
        s.icon_width_inner = 10.0;
        s.icon_spacing = 9.0;
        s.slider_rail_height = 4.0;
        s.combo_height = 300.0;
        // `QScrollBar`: a thin handle and nothing behind it, inside the box's edge
        s.scroll = ScrollStyle {
            floating: true,
            bar_width: 6.0,
            floating_width: 4.0,
            floating_allocated_width: 8.0,
            bar_outer_margin: 2.0,
            handle_min_length: 24.0,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            dormant_handle_opacity: 1.0,
            active_handle_opacity: 1.0,
            interact_handle_opacity: 1.0,
            ..ScrollStyle::thin()
        };
        style.interaction.tooltip_delay = 0.4;
        // the Animator decides how long things take; egui's own fades stay short
        style.animation_time = 0.12;
        style
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(rgb: u32) -> Color32 {
        colour(lum_theme::Rgb::from_u32(rgb))
    }

    #[test]
    fn help_can_be_read_in_every_built_in_theme() {
        let dir = tempfile::tempdir().expect("a folder");
        let paths = lum_core::Paths::custom(dir.path().to_path_buf());
        paths.create_dirs().expect("folders");
        let store = lum_theme::ThemeStore::load(&paths, &serde_json::Map::new());
        assert!(store.themes().len() >= 12);
        for theme in store.themes() {
            let mut t = Tokens::new(Palette::from(&theme.palette()), 1.0);
            for (contrast, least) in [(Contrast::Normal, 4.5), (Contrast::Strong, 7.0)] {
                t.contrast = contrast;
                for bg in [t.p.bg_base, t.p.bg_card] {
                    let got = contrast_of(t.tone(Tone::Help), bg);
                    // a theme whose own text is under seven to one can not do better than that
                    let best = contrast_of(t.p.text_primary, bg).min(least);
                    assert!(got >= best - 0.01, "{}: {got:.2} of {least}", theme.name());
                    assert!(contrast == Contrast::Strong || got >= 4.5, "{}: {got:.2}", theme.name());
                }
            }
            t.contrast = Contrast::Soft;
            assert_eq!(t.tone(Tone::Help), t.p.text_muted);
        }
        assert!((contrast_of(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
    }

    #[test]
    fn radii_follow_the_stylesheet() {
        let t = Tokens::dark();
        assert_eq!((t.r(), t.rs(), t.rb()), (10.0, 6.0, 8.0));
        let mut sharp = Tokens::dark();
        sharp.p.radius = 0;
        assert_eq!((sharp.rs(), sharp.rb()), (0.0, 0.0));
        let mut round = Tokens::dark();
        round.p.radius = 20;
        assert_eq!(round.rs(), 16.0);
    }

    #[test]
    fn text_scale_is_clamped_like_python() {
        assert_eq!(Tokens::new(Palette::dark(), 3.0).text_scale, 1.6);
        assert_eq!(Tokens::new(Palette::dark(), 0.1).text_scale, 0.8);
        assert_eq!(Tokens::new(Palette::dark(), f32::NAN).text_scale, 1.0);
        assert_eq!(Tokens::new(Palette::dark(), 1.25).fs(12.0), 15.0);
    }

    #[test]
    fn colour_maths_matches_python() {
        // theme.mix("#7B6CF6", "#FFFFFF", 0.35), how derive_primary_text lightens the accent
        assert_eq!(mix(hex(0x7B6CF6), hex(0xFFFFFF), 0.35), hex(0xA99FF9));
        assert_eq!(mix(hex(0x000000), hex(0x030303), 0.5), hex(0x020202), "1.5 rounds to the even 2");
        assert!(Palette::light().is_light() && !Palette::dark().is_light());
        let g = Gradient::new(GradientKind::Linear, -90.0, vec![(1.0, hex(0x000000)), (0.0, hex(0xFFFFFF))])
            .expect("two stops");
        assert_eq!(g.angle, 270.0);
        assert_eq!(g.at(0.0), hex(0xFFFFFF));
        assert_eq!(g.at(0.5), hex(0x808080));
        assert!(Gradient::new(GradientKind::Radial, 0.0, vec![(0.0, hex(0))]).is_none());
    }

    #[test]
    fn a_theme_change_blends_and_then_rests() {
        let ctx = egui::Context::default();
        let step = |time: f64, f: &mut dyn FnMut(&egui::Context)| {
            let input = egui::RawInput { time: Some(time), ..Default::default() };
            ctx.run_ui(input, |ui| f(ui.ctx())).textures_delta.clear();
        };
        crate::Motion::default().install(&ctx);
        step(0.0, &mut |ctx| Tokens::dark().install(ctx));
        step(1.0, &mut |ctx| Tokens::light().change_to(ctx));
        step(1.1, &mut |ctx| {
            assert!(Tokens::fade(ctx));
            let (now, dark, light) = (Tokens::of(ctx), Tokens::dark(), Tokens::light());
            let r = |t: &Tokens| t.p.bg_base.r();
            assert!(r(&dark) < r(&now) && r(&now) < r(&light), "{} is on its way", r(&now));
            assert!(now.scrim() != dark.scrim() && now.scrim() != light.scrim());
        });
        step(9.0, &mut |ctx| {
            Tokens::fade(ctx);
            assert_eq!(*Tokens::of(ctx), Tokens::light());
        });
        step(9.1, &mut |ctx| assert!(!Tokens::fade(ctx)));
        step(9.2, &mut |ctx| assert!(!Tokens::fade(ctx)));

        crate::Motion::off().install(&ctx);
        step(10.0, &mut |ctx| {
            Tokens::dark().change_to(ctx);
            assert_eq!(*Tokens::of(ctx), Tokens::dark(), "at once without animations");
        });
    }
}
