//! The Luminescent overlay: a full-screen hub, the way game bars do it (`ui/overlay.py`).
//!
//! One frameless, always-on-top, see-through window per screen. Every screen is dimmed and dotted edge to
//! edge. The screen it opens on (the one with the mouse, or the primary one) also carries the page switcher
//! hanging from the top-centre edge and the round ✕ top-right. The Dashboard and Automation fill the screen;
//! the other pages sit in a centred panel below the switcher. ✕, Esc or the hotkey only hide it: the app keeps
//! running, so it reopens at once.
//!
//! Nothing runs while it is hidden: its windows are gone and nothing asks for frames. What it paints is made of
//! textures that are built once (see `backdrop.rs`), so opening it and switching pages costs a few quads.
//!
//! The overlay does not know the pages themselves. The app hands [`MainOverlay::show`] a function that draws
//! the page asked for into the space it is given; a page that panics while drawing is reported back so the app
//! can throw its state away and build it again (`repair` in the Python app).

pub mod backdrop;
pub mod backing;
pub mod chrome;
pub mod nav;
pub mod pages;
pub mod tour;

use std::panic::AssertUnwindSafe;

use egui::emath::TSTransform;
use egui::layers::ShapeIdx;
use egui::{
    Align, Area, Color32, Context, Event, Id, Key, Layout, Modifiers, Order, Rect, Sense, Ui, UiBuilder,
    Vec2, ViewportBuilder, ViewportId, pos2, vec2,
};
use lum_core::settings::Settings;
use lum_platform::desktop::{self, APP_ID, marker};
use lum_platform::hotkeys::{self, Os};

use self::backing::Backing;
use self::nav::{Extra, NavAct, NavBar, NavStyle, Room, Side};
use crate::anim::{self, Ease, Kind};
use crate::fonts::Weight;
use crate::paint;
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::IconButton;
use crate::window::{self, Keyboard, Layer, LayerSpec, Screen};

pub use backdrop::{Backdrop, PagePlace, PageSize};
pub use chrome::{ChromeData, ChromeLayer};
pub use tour::{Tour, TourAct};

/// The overlay's windows are titled per monitor, so on Hyprland a cover rule opens each full size on its own
/// screen.
pub const COVER_PREFIX: &str = "Luminescent overlay";

/// The backdrop is up as the overlay layer right now. Cards (toasts) on the top layer would be under it, so they
/// go up to the overlay layer too while this is set.
static COVERING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn covering() -> bool {
    COVERING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the overlay or the palette is up, and since when it is not.
static SHOWN: std::sync::Mutex<(bool, Option<std::time::Instant>)> = std::sync::Mutex::new((false, None));

/// The app says after every pass whether the overlay or the palette is on the screen.
pub fn set_shown(on: bool) {
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    if shown.0 && !on {
        shown.1 = Some(std::time::Instant::now());
    }
    shown.0 = on;
}

/// Nothing of them is left on the screen: they are closed, and the desktop had the time to paint without them. A tool
/// that takes a picture of the screen had half a dashboard on it.
pub fn is_clear() -> bool {
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    !shown.0 && shown.1.is_none_or(|at| at.elapsed() > std::time::Duration::from_millis(60))
}

/// The overlay was thrown away (after it broke while drawing) instead of closing.
pub fn gone() {
    COVERING.store(false, std::sync::atomic::Ordering::Relaxed);
    window::set_overlay_up(false);
}

/// The layer for something small that has to stay in sight while the overlay is open: `layer`, or above the
/// overlay while that covers the bars.
pub fn above_it(layer: Layer) -> Layer {
    if covering() { Layer::Overlay } else { layer }
}

/// What one screen's backdrop asks of the layer-shell host. The screen it opens on takes every key while it is
/// open, as its window does; the others never do (their windows do not activate). Closing, the keys go back at
/// once while it fades. With "Frosted (blurred) background" on, what is behind it is blurred, as its window's
/// title marker asks.
///
/// It leaves the bars their room, as the Python overlay did, unless `over_bars` (`ui.overlay_over_bars`).
/// Caelestia draws its border and bar on the top layer too, and Hyprland stacks layers of one level in the order
/// they were made, so on the top layer the overlay was above them after a fresh open and below them after Caelestia
/// restarted or reloaded. The overlay layer, where it covers them, is always above the top one.
pub fn layer_spec(screen: &Screen, host: bool, closing: bool, blur: bool, over_bars: bool) -> LayerSpec {
    let keyboard = if host && !closing { Keyboard::Exclusive } else { Keyboard::None };
    LayerSpec::spread(screen, over_bars).keyboard(keyboard).input(window::Input::Whole).blur(blur)
}

/// The part of the monitor `whole` (the monitor in window coordinates) that the Dashboard's boxes and the clock,
/// logo and chips are placed in: the full height, but only the width the side bars leave free. Caelestia keeps
/// 60 px on the left; anything placed from the monitor's left edge would be under its bar. It is the same while
/// the overlay covers the bars, or every box would move 60 px when that is switched.
///
/// `ui.clear_of_side_bars` off gives the whole width, as the Python app did.
pub fn layout_rect(whole: Rect, screen: &Screen) -> Rect {
    if !window::clear_of_side_bars() {
        return whole;
    }
    let left = (screen.work.min.x - screen.rect.min.x).max(0.0);
    let right = (screen.rect.max.x - screen.work.max.x).max(0.0);
    let rect = Rect::from_min_max(whole.min + vec2(left, 0.0), whole.max - vec2(right, 0.0));
    if rect.is_positive() { rect } else { whole }
}

/// What the overlay takes from the settings. The app makes a new one whenever the settings change.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// How dark the backdrop is, 0 to 1.
    pub dim: f32,
    /// The same on the screens beside the one it opened on (`ui.overlay_dim_other`).
    pub dim_other: f32,
    pub monitors: Monitors,
    /// The navigation bar's pages: key, name and tooltip.
    pub nav: Vec<(String, String, String)>,
    /// How the navigation bar looks.
    pub bar: NavStyle,
    /// `nav.themes`: a theme's own bar replaces it.
    pub theme_bars: bool,
    /// `nav.temp_page`: a page that is not on the bar is there while it is open.
    pub temporary_page: bool,
    /// `nav.wheel`
    pub wheel: bool,
    /// `ui.start_page`, when the last page is not remembered.
    pub first_page: String,
    /// The overlay hotkey in capitals, shown top right.
    pub hotkey_hint: String,
    pub safe_mode: bool,
    pub click_outside_closes: bool,
    pub type_to_search: bool,
    pub remember_page: bool,
    pub last_page: String,
    /// Open on the screen with the mouse instead of the primary one.
    pub on_cursor_screen: bool,
    /// Hyprland blurs what is behind the backdrop.
    pub blur: bool,
    /// `ui.chrome_items`, as saved (empty for the default layout).
    pub chrome_items: Vec<serde_json::Value>,
    pub show_clock: bool,
    pub show_status: bool,
    /// The dashboard's snap grid, which chrome elements snap to as well.
    pub snap: f32,
    /// `ui.overlay_over_bars`: the backdrop covers the bars and is drawn above them.
    pub over_bars: bool,
    /// `ui.chrome_backing`: what is behind words drawn straight on the overlay.
    pub backing: Backing,
    pub chrome_on_pages: chrome::OnPages,
    pub open_style: OpenStyle,
    pub page_size: backdrop::PageSize,
    /// Pages with a size of their own (`ui.page_sizes`).
    pub page_sizes: Vec<(String, backdrop::PageSize)>,
    pub page_place: backdrop::PagePlace,
    pub backdrop: backdrop::Look,
}

/// Which screens the overlay takes (`ui.overlay_monitors`). It opens on one either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Monitors {
    #[default]
    All,
    /// The others are only dimmed, and can be clicked and typed into.
    Through,
    /// The others are left as they are.
    One,
}

impl Monitors {
    fn from_key(key: &str) -> Monitors {
        match key {
            "through" => Monitors::Through,
            "one" => Monitors::One,
            _ => Monitors::All,
        }
    }
}

/// How the overlay comes and goes (`ui.overlay_open_style`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenStyle {
    /// It drops with the Caelestia animation style and fades with the others.
    #[default]
    Auto,
    Fade,
    /// The bar slides in from its edge and the page rises.
    Drop,
    Zoom,
}

impl OpenStyle {
    fn from_key(key: &str) -> OpenStyle {
        match key {
            "fade" => OpenStyle::Fade,
            "drop" => OpenStyle::Drop,
            "zoom" => OpenStyle::Zoom,
            _ => OpenStyle::Auto,
        }
    }

    fn now(self, ctx: &Context) -> OpenStyle {
        match self {
            OpenStyle::Auto if anim::Motion::of(ctx).style == anim::Style::Caelestia => OpenStyle::Drop,
            OpenStyle::Auto => OpenStyle::Fade,
            other => other,
        }
    }
}

/// How far a page comes up as the overlay drops in, in pixels.
const RISE: f32 = 28.0;

impl Default for Config {
    /// The settings' defaults.
    fn default() -> Config {
        let order: Vec<String> = pages::NAV_SECTIONS.iter().map(|(k, _)| (*k).to_owned()).collect();
        Config {
            dim: 0.64,
            dim_other: 0.64,
            monitors: Monitors::default(),
            nav: nav_entries(&order, |_| String::new()),
            bar: NavStyle::default(),
            theme_bars: true,
            temporary_page: true,
            wheel: true,
            first_page: "dashboard".to_owned(),
            hotkey_hint: hotkeys::pretty("ctrl+shift+space", Os::current()).to_uppercase(),
            safe_mode: false,
            click_outside_closes: true,
            type_to_search: true,
            remember_page: false,
            last_page: "dashboard".to_owned(),
            on_cursor_screen: true,
            blur: true,
            chrome_items: Vec::new(),
            show_clock: true,
            show_status: true,
            snap: 8.0,
            over_bars: false,
            backing: Backing::default(),
            chrome_on_pages: chrome::OnPages::default(),
            open_style: OpenStyle::default(),
            page_size: Default::default(),
            page_sizes: Vec::new(),
            page_place: Default::default(),
            backdrop: Default::default(),
        }
    }
}

fn next_shape(ui: &Ui) -> ShapeIdx {
    ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx())
}

/// Moves what was drawn already, for the overlay's opening. Clicks still land where things come to rest.
fn move_shapes(ui: &Ui, shapes: std::ops::Range<ShapeIdx>, by: TSTransform) {
    ui.ctx().graphics_mut(|g| {
        g.entry(ui.layer_id()).transform_after_rounding_range(shapes.start, shapes.end, by);
    });
}

/// The switcher's entries: key, name and a tooltip with Ctrl+1…9 and the page's own hotkey, if it has one.
fn nav_entries(order: &[String], own_hotkey: impl Fn(&str) -> String) -> Vec<(String, String, String)> {
    order
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let name = pages::title(key).unwrap_or(key).to_owned();
            let jump = if i < 9 { format!("Ctrl+{}", i + 1) } else { String::new() };
            let own = own_hotkey(key);
            let tip = match (own.is_empty(), jump.is_empty()) {
                (true, _) => jump,
                (false, true) => own,
                (false, false) => format!("{own}   ·   {jump}"),
            };
            (key.clone(), name, tip)
        })
        .collect()
}

impl Config {
    pub fn from_settings(settings: &Settings, safe_mode: bool) -> Config {
        let os = Os::current();
        let order = pages::nav_order(&settings.get_str_list("ui.nav_order"));
        let nav = nav_entries(&order, |key| {
            let own = pages::NAV_SECTIONS.iter().any(|(k, _)| *k == key);
            let combo =
                if own { settings.get_str(&pages::hotkey_setting(key)).unwrap_or_default() } else { "" };
            if combo.is_empty() { String::new() } else { hotkeys::pretty(combo, os) }
        });
        let performance = settings.get_bool("ui.performance_mode", false);
        let dim = settings.get_f64("ui.overlay_dim").unwrap_or(0.64) as f32;
        let own_dim = settings.get_bool("ui.overlay_dim_apart", false);
        Config {
            dim,
            dim_other: settings
                .get_f64("ui.overlay_dim_other")
                .filter(|_| own_dim)
                .map_or(dim, |other| other as f32),
            monitors: Monitors::from_key(settings.get_str("ui.overlay_monitors").unwrap_or_default()),
            nav,
            bar: NavStyle::from_settings(settings),
            theme_bars: settings.get_bool("nav.themes", true),
            temporary_page: settings.get_bool("nav.temp_page", true),
            wheel: settings.get_bool("nav.wheel", true),
            first_page: settings.get_str("ui.start_page").unwrap_or("dashboard").to_owned(),
            hotkey_hint: hotkeys::pretty(settings.get_str("ui.overlay_hotkey").unwrap_or_default(), os)
                .to_uppercase(),
            safe_mode,
            click_outside_closes: settings.get_bool("ui.click_outside_closes", true),
            type_to_search: settings.get_bool("ui.type_to_search", true),
            remember_page: settings.get_bool("ui.remember_page", false),
            last_page: settings.get_str("ui.last_page").unwrap_or("dashboard").to_owned(),
            on_cursor_screen: settings.get_str("ui.overlay_screen").unwrap_or("cursor") == "cursor",
            blur: settings.get_bool("ui.blur", true) && !performance,
            chrome_items: settings
                .get("ui.chrome_items")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .unwrap_or_default(),
            show_clock: settings.get_bool("ui.show_clock", true),
            show_status: settings.get_bool("ui.show_status", true),
            snap: settings.get_f64("dashboard.snap").unwrap_or(8.0).max(1.0) as f32,
            over_bars: settings.get_bool("ui.overlay_over_bars", false),
            backing: Backing::from_key(settings.get_str("ui.chrome_backing").unwrap_or_default()),
            chrome_on_pages: chrome::OnPages::from_key(
                settings.get_str("ui.chrome_on_pages").unwrap_or_default(),
            ),
            open_style: OpenStyle::from_key(settings.get_str("ui.overlay_open_style").unwrap_or_default()),
            page_size: settings.get_str("ui.page_size").and_then(PageSize::from_key).unwrap_or_default(),
            page_sizes: settings
                .get("ui.page_sizes")
                .and_then(serde_json::Value::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(page, size)| Some((page.clone(), PageSize::from_key(size.as_str()?)?)))
                .collect(),
            page_place: PagePlace::from_key(settings.get_str("ui.page_place").unwrap_or_default()),
            backdrop: backdrop::Look::from_settings(settings),
        }
    }

    /// The size of a page of its own, if it has one.
    pub fn own_size(&self, page: &str) -> Option<PageSize> {
        self.page_sizes.iter().find(|(key, _)| key == page).map(|(_, size)| *size)
    }

    /// Where the overlay opens: the Dashboard, or the page you were on (Settings → Overlay).
    pub fn start_page(&self) -> String {
        if self.remember_page && self.nav.iter().any(|(k, _, _)| *k == self.last_page) {
            return self.last_page.clone();
        }
        if pages::title(&self.first_page).is_some() {
            return self.first_page.clone();
        }
        "dashboard".to_owned()
    }

    /// The bar with this theme: the theme's options over the person's own.
    pub fn bar_with(&self, tokens: &Tokens) -> NavStyle {
        match tokens.nav.as_ref().filter(|_| self.theme_bars) {
            None => self.bar.clone(),
            Some(theme) => {
                let own = self.bar.to_map();
                NavStyle::read(|key| theme.get(key).or_else(|| own.get(key)).cloned())
            }
        }
    }
}

/// Where the app should draw a page this frame.
#[derive(Debug, Clone)]
pub struct PageSlot<'a> {
    pub key: &'a str,
    /// The page's space in desktop coordinates, so dialogs and windows it opens can go in front of it.
    pub on_desktop: Rect,
    /// Set when this is another screen than the switcher's; only the Dashboard has anything there.
    pub extra_screen: Option<&'a str>,
    /// The name of the screen this is drawn on.
    pub screen: &'a str,
    /// The part of this screen the Dashboard's boxes are placed in, in the `Ui`'s own coordinates.
    pub canvas: Rect,
    /// What is centred on the screen is centred in this: the switcher and a page's own bars share one middle.
    pub area: Rect,
    /// Add this to a point of the window to get its place on the desktop.
    pub to_desktop: egui::Vec2,
    /// Every screen of the overlay, in desktop coordinates.
    pub screens: &'a [Screen],
    /// The page is on this one of the screens only: nothing can be carried to the others.
    pub alone: bool,
    /// How far down the logo, clock and chips reach on the switcher's screen (0 on the others), so the
    /// Dashboard's boxes start below them.
    pub chrome_bottom: f32,
    /// What the navigation bar takes at the top and the bottom of this screen.
    pub bar_above: f32,
    pub bar_below: f32,
}

/// What a page says about itself after a frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageFrame {
    /// It uses Esc and typed keys itself right now (a dialog of its own is open).
    pub busy: bool,
}

/// Draws one page into the `Ui` it is given.
pub type PageFn<'a> = dyn FnMut(&mut Ui, &PageSlot<'_>) -> PageFrame + 'a;

/// What happened on the overlay this frame, for the app to act on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Out {
    /// It finished going away (after its fade).
    pub closed: bool,
    /// Typing on the Dashboard or Themes page: open the command palette with this text.
    pub palette: Option<String>,
    /// The first frame of an open was drawn (for the open latency).
    pub first_frame: bool,
    /// The page shown changed to this one.
    pub page_shown: Option<String>,
    /// This page panicked while drawing: throw its state away and build it again.
    pub repair: Option<String>,
    /// The chrome elements changed: save this list as `ui.chrome_items`.
    pub chrome: Option<Vec<serde_json::Value>>,
    /// The welcome tour was finished, or asked for a first item.
    pub tour: Option<TourAct>,
    /// What was done with the navigation bar that the overlay cannot do itself.
    pub nav: Vec<NavAct>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Closed,
    Open,
    Closing,
}

#[derive(Debug)]
pub struct MainOverlay {
    state: State,
    current: String,
    screens: Vec<Screen>,
    /// A menu or a pop-up list was open when the last frame ended.
    menu_open: bool,
    /// The same, being found out this frame: each screen knows only its own menus.
    menu_now: bool,
    /// The screen with the switcher and the panel.
    host: usize,
    /// Counts opens, so each one fades in afresh.
    serial: u64,
    /// It goes without fading out.
    at_once: bool,
    /// Counts page switches while open, so each new page fades in.
    switches: u64,
    /// The page before the switch filled the screen, so the whole panel fades in, not just the page.
    from_full: bool,
    /// The page before was in a panel too.
    from_panel: bool,
    focus_pending: bool,
    first_frame_pending: bool,
    backdrop: Backdrop,
    pub chrome: ChromeLayer,
    nav: NavBar,
    /// The welcome tour, while it is shown. It goes when the overlay does.
    pub tour: Option<Tour>,
    /// The page used the keys itself on the frame before.
    was_busy: bool,
    /// The bar and the buttons in the corner on the switcher's screen, in desktop coordinates: cards keep clear
    /// of them.
    keep: Vec<Rect>,
    /// What the surfaces were made with (the layer and the blur of each screen).
    made: Vec<(Layer, bool)>,
}

impl Default for MainOverlay {
    fn default() -> MainOverlay {
        MainOverlay {
            state: State::Closed,
            current: "dashboard".to_owned(),
            screens: Vec::new(),
            menu_open: false,
            menu_now: false,
            host: 0,
            serial: 0,
            at_once: false,
            switches: 0,
            from_full: false,
            from_panel: false,
            focus_pending: false,
            first_frame_pending: false,
            backdrop: Backdrop::default(),
            chrome: ChromeLayer::default(),
            nav: NavBar::default(),
            tour: None,
            was_busy: false,
            keep: Vec::new(),
            made: Vec::new(),
        }
    }
}

fn base_id() -> Id {
    Id::unique("lum-overlay")
}

impl MainOverlay {
    /// Open (or still fading out): its windows are on screen.
    pub fn is_visible(&self) -> bool {
        self.state != State::Closed
    }

    /// Open and staying open; a second press of the hotkey hides it.
    pub fn is_open(&self) -> bool {
        self.state == State::Open
    }

    pub fn current(&self) -> &str {
        &self.current
    }

    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    /// The screen with the switcher, once it has been opened.
    pub fn host_screen(&self) -> Option<&Screen> {
        self.screens.get(self.host)
    }

    /// What cards should not cover while it is open: its bar and the buttons in the corner.
    pub fn keep_clear(&self) -> &[Rect] {
        if self.state == State::Open { &self.keep } else { &[] }
    }

    /// Something on it shows this kind of element ("media", "system", ...), as one of the elements or on the bar.
    pub fn wants(config: &Config, tokens: &Tokens, kind: &str) -> bool {
        if config.chrome_items.iter().any(|i| i.get("kind").and_then(|k| k.as_str()) == Some(kind)) {
            return true;
        }
        let extra = match kind {
            "media" => Extra::Playing,
            "timers" => Extra::Timers,
            _ => return false,
        };
        let bar = config.bar_with(tokens);
        bar.start.iter().chain(&bar.end).any(|e| *e == extra)
    }

    /// A monitor came or went while it is open: the ones left keep their overlay, and the switcher stays on its
    /// screen or goes to the first one. Two covers on one screen dimmed it twice and took each other's clicks.
    fn follow_screens(&mut self, ctx: &Context) {
        if self.screens.is_empty() || window::screens_are_given(ctx) {
            return;
        }
        let Some(now) = window::other_screens(&self.screens) else { return };
        let name = self.screens[self.host].name.clone();
        self.host = now.iter().position(|s| s.name == name).unwrap_or(0);
        tracing::info!("the screens changed under the overlay: {} now", now.len());
        self.screens = now;
        self.focus_pending = true;
    }

    /// Picks the screen to open on: the one with the mouse when the settings say so, else the primary one
    /// (listed first).
    pub fn host_for(screens: &[Screen], on_cursor_screen: bool) -> usize {
        if on_cursor_screen { window::cursor_screen(screens).unwrap_or(0) } else { 0 }
    }

    /// Shows the overlay on `page` across `screens`. When it is open already it only switches page (it does
    /// not jump to the screen the mouse is on while it is up).
    pub fn open(&mut self, page: &str, screens: Vec<Screen>, host: usize) {
        let page = if pages::title(page).is_some() { page } else { "dashboard" };
        if self.state == State::Open {
            self.show_page(page);
            return;
        }
        self.screens = screens;
        self.host = host.min(self.screens.len().saturating_sub(1));
        self.at_once = false;
        // opened again while it fades: it comes back from where it is
        if self.state != State::Closing {
            self.serial += 1;
        }
        self.state = State::Open;
        self.switches = 0;
        self.focus_pending = true;
        self.first_frame_pending = true;
        self.was_busy = false;
        self.keep.clear();
        self.made.clear();
        window::overlay_is_new(true);
        self.current = page.to_owned();
    }

    /// Fades it out; [`Out::closed`] says when it is gone.
    pub fn hide(&mut self) {
        if self.state == State::Open {
            self.state = State::Closing;
            self.chrome.set_editing(false, false);
        }
    }

    /// Gone on the next pass, without the fade: something wants a picture of what is under it.
    pub fn hide_at_once(&mut self) {
        self.hide();
        self.at_once = true;
    }

    /// Switches page while it is open (or picks the page it opens on next).
    pub fn show_page(&mut self, key: &str) {
        if key == self.current || pages::title(key).is_none() {
            return;
        }
        self.from_full = pages::is_full(&self.current);
        self.from_panel = !self.from_full;
        self.current = key.to_owned();
        if self.state == State::Open {
            self.switches += 1;
        }
    }

    /// Gets the expensive parts ready before the first open: the picture is decoded, the glow, halo and dot
    /// textures are made for each screen and the switcher's and chrome's text is in the font atlas. Nothing is
    /// shown: it all goes through a painter that draws nowhere.
    pub fn prewarm(&mut self, ctx: &Context, screens: &[Screen], config: &Config) {
        let tokens = Tokens::of(ctx);
        self.backdrop.prepare(ctx, &tokens);
        let layer = egui::LayerId::new(Order::Background, base_id().with("prewarm"));
        let painter = ctx.layer_painter(layer).with_clip_rect(Rect::NOTHING);
        let host = MainOverlay::host_for(screens, config.on_cursor_screen);
        for (i, screen) in screens.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(0.0, 0.0), screen.rect.size());
            let edge = window::Edge::of(screen, config.over_bars);
            self.backdrop.paint(&painter, rect, &edge, &tokens, config.dim, &config.backdrop);
            if i == host && config.backdrop.halo {
                paint::top_halo(&painter, rect, &tokens);
            }
            let panel =
                backdrop::panel_rect(edge.free, &Room::default(), config.page_size, config.page_place);
            backdrop::panel(&painter, panel, &tokens);
        }
        for (_, name, _) in &config.nav {
            drop(painter.layout_no_wrap(
                name.clone(),
                tokens.font(14.0, Weight::Medium, false),
                Color32::WHITE,
            ));
        }
        for text in ["LUMINESCENT", "0123456789:", &config.hotkey_hint] {
            for (px, mono) in [(15.0, true), (26.0, true), (10.5, true), (10.0, true), (11.5, true)] {
                drop(painter.layout_no_wrap(
                    text.to_owned(),
                    tokens.font(px, Weight::Medium, mono),
                    Color32::WHITE,
                ));
            }
        }
        tracing::debug!("overlay prewarmed for {} screens", screens.len());
    }

    /// Draws the overlay for this frame on every screen (nothing while it is hidden). Call it every frame.
    pub fn show(&mut self, ctx: &Context, config: &Config, data: &ChromeData, page: &mut PageFn<'_>) -> Out {
        let mut out = Out::default();
        let layers = window::layers_on(ctx);
        if self.state != State::Closed && !ctx.embed_viewports() {
            self.follow_screens(ctx);
        }
        // Luminescent often starts before the bar, and a bar can be shown or hidden while this is open
        for screen in &mut self.screens {
            screen.work = window::work_now(screen).unwrap_or(screen.work);
        }
        let covers = self
            .screens
            .iter()
            .enumerate()
            .any(|(i, s)| (i == self.host || config.monitors != Monitors::One) && covers(s, config));
        let covering = self.state != State::Closed && covers && layers;
        window::set_overlay_up(self.state == State::Open && layers && !lum_platform::dialogs::any_open());
        COVERING.store(covering, std::sync::atomic::Ordering::Relaxed);
        if self.state == State::Closed {
            return out;
        }
        if self.screens.is_empty() {
            self.screens.push(window::fallback_screen(ctx));
        }
        let reveal_id = base_id().with(("reveal", self.serial));
        let (target, ms, ease) =
            if self.state == State::Closing { (0.0, 120.0, Ease::In) } else { (1.0, 150.0, Ease::Out) };
        let reveal = anim::value_from(ctx, reveal_id, 0.0, target, Kind::Overlay, ms, ease);
        if self.state == State::Closing && (reveal <= 0.0 || self.at_once) {
            self.state = State::Closed;
            self.tour = None;
            // nobody calls this again until it opens, and cards went over games and videos until then
            COVERING.store(false, std::sync::atomic::Ordering::Relaxed);
            window::set_overlay_up(false);
            anim::forget(ctx, reveal_id);
            out.closed = true;
            ctx.request_repaint();
            return out;
        }
        if self.first_frame_pending {
            nav::snap(ctx, base_id().with("switcher"));
            tracing::info!("opening {} the bars", if config.over_bars { "over" } else { "clear of" });
        }
        let top =
            self.screens.get(self.host).map_or(0.0, |s| window::Edge::of(s, config.over_bars).free.min.y);
        let corner = vec2(0.0, top) + corner_under(&config.bar_with(&Tokens::of(ctx)));
        self.chrome.load(&config.chrome_items, corner);
        let pass = Pass { reveal, config, data };

        if ctx.embed_viewports() {
            // no separate windows (tests, --smoke): the switcher's screen over this whole window
            let rect = ctx.content_rect();
            Area::new(base_id().with("embedded")).order(Order::Background).fixed_pos(rect.min).show(
                ctx,
                |ui| {
                    let rect = Rect::from_min_size(ui.cursor().min, rect.size());
                    ui.allocate_rect(rect, Sense::hover());
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                    self.draw_screen(&mut child, self.host, &pass, page, &mut out);
                },
            );
        } else {
            let focus_now = std::mem::take(&mut self.focus_pending);
            let mut made = Vec::new();
            for i in 0..self.screens.len() {
                let screen = self.screens[i].clone();
                let host = i == self.host;
                if !host && config.monitors == Monitors::One {
                    continue;
                }
                let through = !host && config.monitors == Monitors::Through;
                let title = title(&screen, host, config.blur);
                let builder = ViewportBuilder::default()
                    .with_title(title.clone())
                    .with_app_id(APP_ID)
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_always_on_top()
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_active(host)
                    .with_mouse_passthrough(through)
                    .with_position(screen.rect.min)
                    .with_inner_size(screen.rect.size());
                let id = ViewportId::from_hash_of(("lum-overlay", &screen.name));
                let mut spec =
                    layer_spec(&screen, host, self.state == State::Closing, config.blur, config.over_bars);
                let shared = config.monitors != Monitors::All && self.screens.len() > 1;
                if spec.keyboard == Keyboard::Exclusive && (shared || window::panel_above(ctx)) {
                    // a tool panel is open above it, or the apps on the other screen can be used: whichever is
                    // clicked gets the keys
                    spec.keyboard = Keyboard::OnDemand;
                }
                if through {
                    spec = spec.input(window::Input::Through);
                }
                made.push((spec.layer, spec.blur));
                let layered = window::layer(ctx, id, spec);
                ctx.show_viewport_immediate(id, builder, |ui, _| {
                    let rect = if layered {
                        Rect::from_min_size(pos2(0.0, 0.0), screen.rect.size())
                    } else {
                        ui.max_rect()
                    };
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
                    self.draw_screen(&mut child, i, &pass, page, &mut out);
                });
                if !layered {
                    window::shown(ctx, &title, None, host);
                    if host && focus_now {
                        window::placer(ctx).focus(&title);
                    }
                }
            }
            if !self.made.is_empty() && self.made != made {
                // a new surface is on top of what was opened above the old one
                window::overlay_is_new(false);
                ctx.request_repaint();
            }
            self.made = made;
        }
        if std::mem::take(&mut self.first_frame_pending) {
            out.first_frame = true;
        }
        self.menu_open = std::mem::take(&mut self.menu_now);
        out.chrome = self.chrome.take_changes();
        out
    }

    fn draw_screen(
        &mut self,
        ui: &mut Ui,
        index: usize,
        pass: &Pass<'_>,
        page: &mut PageFn<'_>,
        out: &mut Out,
    ) {
        let (config, data) = (pass.config, pass.data);
        let tokens = Tokens::of(ui.ctx());
        let screen = self.screens[index].clone();
        // `max_rect` is the whole monitor in the window's coordinates
        let to_desktop = screen.rect.min - ui.max_rect().min;
        let whole = ui.max_rect();
        let rect = layout_rect(whole, &screen);
        let edge = window::Edge::of(&screen, config.over_bars).translate(whole.min.to_vec2());
        // the switcher, the panel and the ✕: the whole monitor when the overlay covers the bars, else what they
        // leave free (beside a bar on the side only as `ui.clear_of_side_bars` says)
        let area = if covers(&screen, config) {
            whole
        } else {
            Rect::from_x_y_ranges(rect.x_range(), edge.free.y_range())
        };
        // the chrome reads `max_rect` and lays itself out in the part the side bars leave free
        let mut laid = ui.new_child(UiBuilder::new().max_rect(rect));
        let ui = &mut laid;
        let host = index == self.host;
        ui.multiply_opacity(pass.reveal);
        ui.set_clip_rect(ui.clip_rect().intersect(edge.reach()));
        let dim = if host { config.dim } else { config.dim_other };
        self.backdrop.paint(ui.painter(), whole, &edge, &tokens, dim, &config.backdrop);
        if !host && config.monitors == Monitors::Through {
            return;
        }
        if host && config.backdrop.halo {
            // from the monitor's edge, also where a bar covers its first pixels
            paint::top_halo(ui.painter(), Rect::from_x_y_ranges(area.x_range(), whole.y_range()), &tokens);
        }
        let from = next_shape(ui);
        // the dimmed screen goes first, so everything drawn on it takes clicks before it does
        let background = ui.interact(edge.free, base_id().with(("backdrop", index)), Sense::click());
        let full = pages::is_full(&self.current);
        // the Dashboard stays where its boxes are saved
        let surface = if self.current == "dashboard" {
            Rect::from_x_y_ranges(rect.x_range(), area.y_range())
        } else {
            area
        };
        let mut frame = PageFrame::default();

        let names: Vec<String> = self.screens.iter().map(|s| s.name.clone()).collect();
        let rects: Vec<Rect> = self.screens.iter().map(|s| s.rect).collect();
        let host_name = self.screens[self.host].name.clone();
        let host_top = window::Edge::of(&self.screens[self.host], config.over_bars).free.min.y;
        let current = self.current.clone();
        let screens = self.screens.clone();
        let mut place = chrome::Place {
            screen: &screen.name,
            host: &host_name,
            screens: &names,
            rects: &rects,
            to_desktop,
            page: &current,
            show_clock: config.show_clock,
            show_status: config.show_status,
            snap: config.snap,
            top: host_top,
            panel: None,
            on_pages: config.chrome_on_pages,
        };
        config.backing.install(ui.ctx());
        let bar_id = base_id().with("switcher");
        let bar_pages = nav::Shown {
            pages: &config.nav,
            current: &current,
            temporary: config.temporary_page,
            wheel: config.wheel,
            data,
            full_page: full,
            editing: self.chrome.editing,
            menu_open: self.menu_open,
            start_page: &config.first_page,
            page_size: config.own_size(&current),
        };
        let (mut page_shapes, mut bar_shapes) = (from..from, from..from);
        let bar = host.then(|| {
            let style = config.bar_with(&tokens);
            // the ✕ and ✎ stay in their corner
            let corner =
                if style.side == Side::Top && !style.end.contains(&Extra::Close) { 128.0 } else { 0.0 };
            self.nav.measure(ui, bar_id, area, &style, &bar_pages, (0.0, corner))
        });
        let room = bar.as_ref().map(nav::Measured::room).unwrap_or_default();
        // pages that fill the screen go on under a bar that hangs from the top, but not under any other
        let across = bar.as_ref().is_some_and(|b| b.style.shape == nav::Shape::Full);
        let beside = Room { top: if across { room.top } else { 0.0 }, ..room };
        // the ✕ and ✎ go under a bar as wide as the screen
        let under = if across && room.top > 0.0 { 14.0 } else { 0.0 };
        let panel_room = Room { top: room.top + under, ..room };
        let middle = Room { top: 0.0, bottom: 0.0, ..room }.leave(area);
        let chrome_bottom = if host && self.current == "dashboard" {
            self.chrome.bottom_on_host(ui, &place, data)
        } else {
            0.0
        };
        if host {
            if full {
                let surface = if self.current == "dashboard" { surface } else { beside.leave(surface) };
                let slot = PageSlot {
                    key: &self.current,
                    on_desktop: surface.translate(to_desktop),
                    extra_screen: None,
                    screen: &screen.name,
                    canvas: rect,
                    area: middle,
                    to_desktop,
                    screens: &screens,
                    alone: config.monitors != Monitors::All,
                    chrome_bottom: if across { chrome_bottom.max(room.top) } else { chrome_bottom },
                    bar_above: room.top,
                    bar_below: room.bottom,
                };
                frame = self.draw_page(ui, surface, &slot, false, page, out);
            } else {
                let size = config.own_size(&self.current).unwrap_or(config.page_size);
                let panel = backdrop::panel_rect(area, &panel_room, size, config.page_place);
                let panel = self.panel_moving(ui.ctx(), panel, pass.reveal < 1.0);
                place.panel = Some(panel);
                let fade = self.page_fade(ui.ctx(), self.from_full);
                ui.scope(|ui| {
                    ui.multiply_opacity(fade);
                    backdrop::panel(ui.painter(), panel, &tokens);
                });
                ui.interact(panel, base_id().with("panel"), Sense::click());
                let inner = panel.shrink(1.0);
                let slot = PageSlot {
                    key: &self.current,
                    on_desktop: inner.translate(to_desktop),
                    extra_screen: None,
                    screen: &screen.name,
                    canvas: rect,
                    area: middle,
                    to_desktop,
                    screens: &screens,
                    alone: config.monitors != Monitors::All,
                    chrome_bottom: 0.0,
                    bar_above: room.top,
                    bar_below: room.bottom,
                };
                frame = self.draw_page(ui, inner, &slot, true, page, out);
            }
            page_shapes = from..next_shape(ui);
            self.chrome.show(ui, &place, data);
            if let Some(bar) = &bar {
                let bar_from = next_shape(ui);
                let shown = nav::Shown { editing: self.chrome.editing, ..bar_pages };
                for act in self.nav.show(ui, bar_id, bar, &shown) {
                    match act {
                        NavAct::Go(key) => self.switch_to(&key, out),
                        NavAct::Close => self.hide(),
                        NavAct::Edit => self.toggle_editing(config),
                        NavAct::Search => out.palette = Some(String::new()),
                        other => out.nav.push(other),
                    }
                }
                bar_shapes = bar_from..next_shape(ui);
                let (clicked, corner) = self.top_right(ui, area, config, bar);
                self.keep = vec![corner.translate(to_desktop), bar.layout.dock.translate(to_desktop)];
                match clicked {
                    Some(TopRight::Close) => self.hide(),
                    Some(TopRight::Edit) => self.toggle_editing(config),
                    None => {}
                }
            }
            if let Some(act) = self.tour.as_ref().and_then(|t| t.show(ui, middle)) {
                self.tour = None;
                out.tour = Some(act);
            }
        } else if self.current == "dashboard" {
            let slot = PageSlot {
                key: &self.current,
                on_desktop: surface.translate(to_desktop),
                extra_screen: Some(&screen.name),
                screen: &screen.name,
                canvas: rect,
                area,
                to_desktop,
                screens: &screens,
                alone: config.monitors != Monitors::All,
                chrome_bottom: 0.0,
                bar_above: 0.0,
                bar_below: 0.0,
            };
            frame = self.draw_page(ui, surface, &slot, false, page, out);
            page_shapes = from..next_shape(ui);
        }
        if !host {
            self.chrome.show(ui, &place, data);
        }
        let left = 1.0 - pass.reveal;
        if left > 0.0 {
            match config.open_style.now(ui.ctx()) {
                OpenStyle::Drop => {
                    move_shapes(ui, page_shapes, TSTransform::from_translation(vec2(0.0, RISE * left)));
                    if let Some(bar) = &bar {
                        let dock = bar.layout.dock;
                        let away = match bar.style.side {
                            Side::Top => vec2(0.0, whole.min.y - dock.max.y),
                            Side::Bottom => vec2(0.0, whole.max.y - dock.min.y),
                            Side::Left => vec2(whole.min.x - dock.max.x, 0.0),
                            Side::Right => vec2(whole.max.x - dock.min.x, 0.0),
                        };
                        move_shapes(ui, bar_shapes, TSTransform::from_translation(away * left));
                    }
                }
                OpenStyle::Zoom => {
                    let scale = 1.0 - 0.05 * left;
                    let middle = whole.center().to_vec2();
                    let zoom = TSTransform::new(middle * (1.0 - scale), scale);
                    move_shapes(ui, from..next_shape(ui), zoom);
                }
                OpenStyle::Auto | OpenStyle::Fade => {}
            }
        }

        // the Dashboard works like a desktop: clicking it never closes the overlay
        let empty_space = !full || (!host && self.current != "dashboard");
        // a click beside an open menu only closes the menu
        if background.clicked() && empty_space && config.click_outside_closes && !self.menu_open {
            self.hide();
        }
        if host {
            self.keys(ui, config, frame, out);
        }
        self.menu_now |= egui::Popup::is_any_open(ui.ctx());
    }

    /// The panel on its way from the size the page before it had.
    fn panel_moving(&self, ctx: &Context, to: Rect, opening: bool) -> Rect {
        let id = base_id().with("panel-size");
        if opening || !self.from_panel {
            // there at once: what it had when the overlay was open last is no place to come from
            ctx.data_mut(|d| d.insert_temp(id, to));
        }
        let was = ctx.data(|d| d.get_temp::<Rect>(id)).unwrap_or(to);
        if was == to || !anim::Motion::of(ctx).on(anim::Kind::Pages) {
            ctx.data_mut(|d| d.insert_temp(id, to));
            return to;
        }
        let step = 1.0 - (-ctx.input(|i| i.stable_dt).min(0.05) * 18.0).exp();
        let mut now = was.lerp_towards(&to, step);
        if (now.min - to.min).length() + (now.max - to.max).length() < 1.0 {
            now = to;
        }
        ctx.data_mut(|d| d.insert_temp(id, now));
        ctx.request_repaint();
        Rect::from_min_max(now.min.round(), now.max.round())
    }

    /// The page with its fade after a switch, inside `rect` and clipped to it.
    fn draw_page(
        &self,
        ui: &mut Ui,
        rect: Rect,
        slot: &PageSlot<'_>,
        in_panel: bool,
        page: &mut PageFn<'_>,
        out: &mut Out,
    ) -> PageFrame {
        let fade = self.page_fade(ui.ctx(), false);
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        child.multiply_opacity(fade);
        if in_panel {
            child.shrink_clip_rect(rect.shrink(0.5));
        }
        let drawn = std::panic::catch_unwind(AssertUnwindSafe(|| page(&mut child, slot)));
        drawn.unwrap_or_else(|_| {
            tracing::error!("the {} page failed while drawing: building it again", slot.key);
            out.repair = Some(slot.key.to_owned());
            PageFrame::default()
        })
    }

    /// How far the page shown last has faded in (1 when nothing was switched since it opened).
    fn page_fade(&self, ctx: &Context, only_if_from_full: bool) -> f32 {
        if self.switches == 0 || (only_if_from_full && !self.from_full) {
            return 1.0;
        }
        let id = base_id().with(("page", self.serial, self.switches));
        anim::value_from(ctx, id, 0.0, 1.0, Kind::Pages, 170.0, Ease::Out)
    }

    fn toggle_editing(&mut self, config: &Config) {
        let on = !self.chrome.editing;
        self.chrome.set_editing(on, config.chrome_items.is_empty());
    }

    fn switch_to(&mut self, key: &str, out: &mut Out) {
        if key != self.current {
            self.show_page(key);
            out.page_shown = Some(key.to_owned());
        }
    }

    /// The overlay hotkey, SAFE MODE when it applies, ✎ and the round ✕.
    /// Gives back what was clicked and the room it takes.
    fn top_right(
        &self,
        ui: &mut Ui,
        area: Rect,
        config: &Config,
        bar: &nav::Measured,
    ) -> (Option<TopRight>, Rect) {
        let mut right = pos2(area.max.x - 28.0, area.min.y + 26.0);
        let corner = Rect::from_min_max(pos2(right.x - 100.0, right.y), pos2(right.x, right.y + 36.0));
        // a bar that reaches the corner moves them out of its way
        if bar.layout.dock.expand(6.0).intersects(corner) {
            match bar.style.side {
                Side::Right => right.x = bar.layout.dock.min.x - 14.0,
                _ => right.y = bar.layout.dock.max.y + 12.0,
            }
        }
        let area = Rect::from_min_max(pos2(right.x - 600.0, right.y), pos2(right.x, right.y + 36.0));
        let mut clicked = None;
        let mut row =
            ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
        row.spacing_mut().item_spacing.x = 14.0;
        let tip = "Hide (Esc). Luminescent keeps running; quit from Settings → General.";
        if !bar.has(Extra::Close)
            && row.add(IconButton::new("✕").size(36.0).font_px(13.0).tooltip(tip)).clicked()
        {
            clicked = Some(TopRight::Close);
        }
        let tip = "Edit the layout: move, add, copy, resize or freeze the logo, clock, date and status chips";
        if !bar.has(Extra::Edit)
            && row.add(IconButton::new("✎").size(36.0).font_px(13.0).tooltip(tip)).clicked()
        {
            clicked = Some(TopRight::Edit);
        }
        let behind = row.painter().add(egui::Shape::Noop);
        let mut words = Rect::NOTHING;
        if config.safe_mode {
            words |= row
                .add(Text::new("SAFE MODE").px(10.0).semibold().mono().spacing(0.08).tone(Tone::Danger))
                .rect;
        }
        if !config.hotkey_hint.is_empty() {
            let hint = Text::new(&config.hotkey_hint).px(10.0).medium().mono().spacing(0.08);
            words |= row.add(hint).rect;
        }
        if words.is_positive() {
            row.painter().set(behind, config.backing.shape(words, &Tokens::of(row.ctx())));
        }
        (clicked, row.min_rect())
    }

    /// Esc, Ctrl+1…9, and typing on the Dashboard or Themes page, which opens the palette with what was typed.
    fn keys(&mut self, ui: &mut Ui, config: &Config, frame: PageFrame, out: &mut Out) {
        let busy = frame.busy || self.chrome.busy();
        // a hotkey box that just heard Ctrl+2 is done with this frame, and those keys are still its own
        let was_busy = std::mem::replace(&mut self.was_busy, busy);
        if busy {
            return;
        }
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        let (escape, jump, typed) = ui.input_mut(|i| {
            let escape = i.key_pressed(Key::Escape);
            let digits = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
            ];
            let jump =
                if was_busy { None } else { digits.iter().position(|k| i.consume_key(Modifiers::CTRL, *k)) };
            let plain = !(i.modifiers.ctrl || i.modifiers.alt || i.modifiers.mac_cmd);
            let typed: String = if plain {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        Event::Text(t) => Some(t.as_str()),
                        _ => None,
                    })
                    .collect()
            } else {
                String::new()
            };
            (escape, jump, typed)
        });
        if let Some(n) = jump {
            if let Some((key, _, _)) = config.nav.get(n) {
                let key = key.clone();
                self.switch_to(&key, out);
            }
            return;
        }
        if let Some(key) = nav::stepped(ui, &config.nav, &self.current) {
            self.switch_to(&key, out);
            return;
        }
        if escape && self.menu_open {
            // that Esc is the menu's, also when the menu is on another screen than the keyboard
            egui::Popup::close_all(ui.ctx());
            return;
        }
        if escape && self.chrome.editing {
            // Esc leaves edit mode before it closes anything
            self.chrome.set_editing(false, false);
            return;
        }
        if escape && self.tour.take().is_some() {
            return;
        }
        if escape {
            self.hide();
            return;
        }
        let printable =
            !typed.is_empty() && typed.chars().all(|c| !c.is_control()) && !typed.trim().is_empty();
        let searchable = matches!(self.current.as_str(), "dashboard" | "themes");
        if printable && config.type_to_search && searchable && !typing {
            out.palette = Some(typed);
        }
    }
}

/// The overlay takes all of this screen, bars included.
fn covers(screen: &Screen, config: &Config) -> bool {
    config.over_bars || window::fullscreen_on(&screen.name)
}

/// What every screen of one frame shares.
struct Pass<'a> {
    /// How far it has faded in (or out), 0 to 1.
    reveal: f32,
    config: &'a Config,
    data: &'a ChromeData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TopRight {
    Edit,
    Close,
}

fn title(screen: &Screen, host: bool, blur: bool) -> String {
    let mut title = desktop::cover_title(COVER_PREFIX, &screen.name);
    title.push(marker::NO_PIN);
    if !host {
        title.push(marker::NO_ACTIVATE);
    }
    if blur {
        title.push(marker::BLUR);
    }
    title
}

/// How far the logo and the clock move into the screen for a bar that is in their corner.
fn corner_under(bar: &NavStyle) -> Vec2 {
    let there = bar.shape == nav::Shape::Full || bar.along == nav::Along::Start;
    let deep = bar.gap + bar.text_size * 1.4 + 2.0 * bar.pad.1 + 14.0;
    match bar.side {
        _ if !there || bar.hides == nav::Hides::Always => Vec2::ZERO,
        Side::Top => vec2(0.0, deep.round()),
        Side::Left if !matches!(bar.shows, nav::Shows::Names | nav::Shows::Both) => {
            vec2((bar.gap + bar.text_size * 1.3 + 2.0 * bar.pad.0 + 12.0).round(), 0.0)
        }
        _ => Vec2::ZERO,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_backdrop_as_a_layer() {
        let mut screen = Screen::new("DP-1", Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0)));
        screen.work.min.y = 40.0;
        let host = layer_spec(&screen, true, false, false, false);
        assert_eq!((host.layer, host.zone, host.keyboard), (Layer::Top, -1, Keyboard::Exclusive));
        assert!(!host.blur && layer_spec(&screen, true, false, true, false).blur, "blur as the setting says");
        let below_bar = Rect::from_min_max(pos2(0.0, 40.0), pos2(1920.0, 1080.0));
        assert_eq!(host.place, window::Place::Cover);
        assert_eq!(host.input, window::Input::Rects(vec![below_bar]), "the bar keeps its clicks");
        assert_eq!(
            layer_spec(&screen, false, false, false, false).keyboard,
            Keyboard::None,
            "the other screens"
        );
        let closing = layer_spec(&screen, true, true, false, false);
        assert_eq!((closing.keyboard, &closing.input), (Keyboard::None, &host.input));
    }

    #[test]
    fn over_the_bars_the_backdrop_is_above_them_and_covers_the_whole_monitor() {
        let mut screen =
            Screen::new("HDMI-A-2", Rect::from_min_size(pos2(1920.0, 0.0), vec2(1920.0, 1080.0)));
        screen.work = Rect::from_min_max(pos2(1980.0, 10.0), pos2(3830.0, 1070.0));
        let over = layer_spec(&screen, true, false, false, true);
        assert_eq!((over.layer, over.zone, over.keyboard), (Layer::Overlay, -1, Keyboard::Exclusive));
        assert_eq!((over.room, over.input), (None, window::Input::Whole));
        assert!(
            layer_spec(&screen, true, false, false, false).room.is_some(),
            "Caelestia's room is left alone"
        );
        let dir = tempfile::tempdir().expect("temp");
        let paths = lum_core::Paths::custom(dir.path().to_path_buf());
        paths.create_dirs().expect("dirs");
        let mut settings = Settings::load(&paths);
        assert!(!Config::from_settings(&settings, false).over_bars, "off by default");
        settings.set("ui.overlay_over_bars", serde_json::json!(true));
        assert!(Config::from_settings(&settings, false).over_bars);
    }

    #[test]
    fn it_opens_where_the_settings_say() {
        let mut config = Config::default();
        assert_eq!(config.start_page(), "dashboard");
        config.remember_page = true;
        config.last_page = "themes".into();
        assert_eq!(config.start_page(), "themes");
        config.last_page = "stats".into();
        assert_eq!(config.start_page(), "dashboard", "a page no longer in the switcher");
    }

    #[test]
    fn the_switcher_lists_hotkeys_in_its_tooltips() {
        let config = Config::default();
        let keys: Vec<&str> = config.nav.iter().map(|(k, _, _)| k.as_str()).collect();
        assert_eq!(keys, ["dashboard", "automation", "themes", "clipboard", "settings"]);
        assert_eq!(config.nav[2].2, "Ctrl+3");
        assert_eq!(config.hotkey_hint, "CTRL+SHIFT+SPACE");
    }

    #[test]
    fn showing_a_page_while_hidden_only_picks_it() {
        let mut overlay = MainOverlay::default();
        overlay.show_page("themes");
        assert_eq!(overlay.current(), "themes");
        assert!(!overlay.is_visible());
        overlay.open(
            "nonsense",
            vec![Screen::new("A", Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0)))],
            4,
        );
        assert_eq!(overlay.current(), "dashboard");
        assert!(overlay.is_open());
        overlay.hide();
        assert!(overlay.is_visible() && !overlay.is_open());
    }
}
