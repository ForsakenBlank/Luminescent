//! Media controls: what is playing (title, artist, cover, progress) with previous / play-pause / next, in a small
//! panel, its overlay page and dashboard box. Click the player's name to pick a player when several are open. The hotkeys for play / pause, next and previous work with the panel closed too.

use std::time::{Duration, Instant};

use egui::{Align, Align2, CursorIcon, Layout, Rect, Sense, TextureHandle, Ui, UiBuilder, pos2, vec2};
use lum_audio::media::{self, Control, Follow, Media, Player, Players, Repeat};
use lum_core::actions::Action;
use lum_core::module::{Module, ModuleCx, StartError};
use lum_core::pyjson::{self, Style};
use lum_core::store::{self, Writer};
use serde_json::{Value, json};

use crate::fonts::Weight;
use crate::overlay::PageFrame;
use crate::panel::{FloatingPanel, Geometry};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Anchor, IconButton, IconShape, menu};
use crate::{Bind, Inbox, Services, UiCx, UiModule};

const SAVE_GEOMETRY_AFTER: Duration = Duration::from_millis(500);
const COVER: f32 = 84.0;

#[derive(Debug)]
enum Cmd {
    Toggle,
    Send(Control),
}

/// The player line: `SPOTIFY  ·  PLAYING  ·  2 PLAYERS`.
pub fn player_line(player: &Player, count: usize) -> String {
    let more = if count > 1 { format!("  ·  {count} PLAYERS") } else { String::new() };
    format!("{}  ·  {}{more}", player.name.to_uppercase(), player.status.to_uppercase())
}

/// The progress text and how far along the bar is (`None`: no bar).
pub fn progress(player: &Player) -> (String, Option<f32>) {
    if player.length > 0 {
        let done = (player.position as f64 / player.length as f64).clamp(0.0, 1.0) as f32;
        (format!("{} / {}", media::clock(player.position), media::clock(player.length)), Some(done))
    } else if player.position > 0 {
        (media::clock(player.position), None)
    } else {
        (String::new(), None)
    }
}

/// The overlay's "Now playing" line: `▶ Song · Artist`, nothing when no player has a title.
pub fn now_playing(player: Option<&Player>) -> Vec<(String, String)> {
    let Some(player) = player.filter(|p| !p.title.is_empty()) else { return Vec::new() };
    let icon = if player.status == "Playing" { "▶" } else { "⏸" };
    let line = [player.title.as_str(), player.artist.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>();
    vec![(icon.to_owned(), line.join(" · "))]
}

pub struct MediaModule {
    services: Services,
    inbox: Inbox<Cmd>,
    live: bool,
    /// Players for the tests, in place of this computer's.
    backend: Option<Box<dyn media::Backend>>,
    media: Option<Media>,
    panel: FloatingPanel,
    writer: Writer,
    geometry_due: Option<Instant>,
    cover: Option<(String, TextureHandle)>,
    page_pass: u64,
    /// The overlay's "Now playing" was drawn in this pass.
    line_pass: std::cell::Cell<u64>,
    watching: bool,
    look: Look,
    /// `media.accent_from_art`, and the colour of the cover shown.
    from_art: bool,
    accent: Option<egui::Color32>,
    /// `media.wheel_volume`
    wheel_volume: bool,
    scrolled: f32,
    volume_shown: Option<(u8, Instant)>,
    /// The part of the track the bar is being dragged to.
    seeking: Option<f32>,
    /// What a player said its place was, and when.
    said: Option<((String, i64), Instant)>,
}

impl std::fmt::Debug for MediaModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaModule").field("running", &self.media.is_some()).finish_non_exhaustive()
    }
}

impl MediaModule {
    /// `live` is false for --smoke and --bench-startup, which then never ask or tell this computer's players.
    pub fn new(services: &Services, live: bool) -> MediaModule {
        MediaModule {
            services: services.clone(),
            inbox: Inbox::new(services),
            live,
            backend: None,
            media: None,
            panel: FloatingPanel::new("media", "Media", Geometry { x: 0.0, y: 0.0, w: 380.0, h: 170.0 })
                .min_size(vec2(300.0, 150.0))
                .drag_needs_edit_mode(false)
                .activate_on_show(false),
            writer: Writer::new("media-save"),
            geometry_due: None,
            cover: None,
            page_pass: 0,
            line_pass: std::cell::Cell::new(0),
            watching: false,
            look: Look::default(),
            from_art: false,
            accent: None,
            wheel_volume: true,
            scrolled: 0.0,
            volume_shown: None,
            seeking: None,
            said: None,
        }
    }

    /// Asks and tells this instead of this computer's players.
    pub fn with_backend(mut self, backend: Box<dyn media::Backend>) -> MediaModule {
        self.backend = Some(backend);
        self
    }

    pub fn panel_open(&self) -> bool {
        self.panel.is_open()
    }

    fn path(&self) -> std::path::PathBuf {
        self.services.data_file("media.json")
    }

    fn place(&mut self) {
        let saved = store::load_json(&self.path()).filter(Value::is_object).unwrap_or_default();
        let num = |k: &str| saved[k].as_f64().map(|v| v as f32);
        let g = &mut self.panel.geometry;
        g.w = num("w").unwrap_or(380.0);
        g.h = num("h").unwrap_or(170.0);
        match (num("x"), num("y")) {
            (Some(x), Some(y)) => (g.x, g.y) = (x, y),
            _ => {
                let screens = crate::window::screens();
                if let Some(s) = screens.first() {
                    let at = Anchor::BottomRight.place(vec2(g.w, g.h), 16.0, s.work);
                    (g.x, g.y) = (at.x, at.y);
                }
            }
        }
    }

    fn save_geometry(&mut self) {
        self.geometry_due = None;
        let g = self.panel.geometry;
        let v = json!({"x": g.x.round() as i64, "y": g.y.round() as i64, "w": g.w.round() as i64, "h": g.h.round() as i64});
        self.writer.save(&self.path(), pyjson::to_string(&v, Style::COMPACT));
    }

    fn players(&self) -> Players {
        self.media.as_ref().map(|m| m.players().clone()).unwrap_or_default()
    }

    fn send(&self, what: Control) {
        if let Some(media) = &self.media {
            media.control(what);
        }
    }

    fn refresh_wants(&mut self, ctx: &egui::Context) {
        let pass = crate::window::root_pass(ctx);
        let recent = |at: u64| at > 0 && at + 2 >= pass;
        let line_shown = recent(self.line_pass.get());
        let want = self.media.is_some() && (self.panel.is_open() || recent(self.page_pass) || line_shown);
        if line_shown && self.line_pass.get() + 1 < pass {
            // the overlay is gone: one more look, so that its players are left alone again
            ctx.request_repaint();
        }
        if want != self.watching {
            self.watching = want;
            if let Some(media) = &self.media {
                media.watch(want);
            }
        }
    }

    fn cover_texture(&mut self, ctx: &egui::Context, player: Option<&Player>) -> Option<TextureHandle> {
        let Some(cover) = player.and_then(|p| p.cover.as_ref()) else {
            (self.cover, self.accent) = (None, None);
            return None;
        };
        if self.cover.as_ref().is_none_or(|(key, _)| *key != cover.key) {
            let side = cover.side as usize;
            let image = egui::ColorImage::from_rgba_unmultiplied([side, side], &cover.rgba);
            let texture = ctx.load_texture("media-cover", image, egui::TextureOptions::LINEAR);
            self.cover = Some((cover.key.clone(), texture));
            let accent = self.from_art.then(|| accent_of(cover)).flatten();
            let behind = Tokens::of(ctx).p.bg_base;
            self.accent = accent.map(|c| crate::theme::seen_on(c, behind));
        }
        self.cover.as_ref().map(|(_, t)| t.clone())
    }

    /// Where the track is now: players are asked once a second, and between two answers time goes on.
    fn place_in(&mut self, player: &Player) -> i64 {
        let said = (player.id.clone(), player.position);
        if self.said.as_ref().is_none_or(|(s, _)| *s != said) {
            self.said = Some((said, Instant::now()));
        }
        let since = self.said.as_ref().map_or(Duration::ZERO, |(_, at)| at.elapsed());
        if player.status != "Playing" {
            return player.position;
        }
        let now = player.position + since.min(Duration::from_secs(3)).as_micros() as i64;
        if player.length > 0 { now.min(player.length) } else { now }
    }

    /// Draws the player into `rect` in the chosen style and gives back what was asked for.
    fn draw(&mut self, ui: &mut Ui, rect: Rect, tokens: &Tokens, style: Look) -> Option<Pressed> {
        let players = self.players();
        let mut player = players.current().cloned();
        let playing = player.as_ref().is_some_and(|p| p.status == "Playing");
        if let Some(pl) = &mut player {
            pl.position = self.place_in(pl);
        }
        if playing {
            // the bar moves a pixel or two between these
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        let cover = self.cover_texture(ui.ctx(), player.as_ref());
        let own = self.accent.filter(|_| cover.is_some()).map(|c| {
            let mut own = tokens.clone();
            own.p.primary = c;
            own.p.primary_text = c;
            own.p.on_primary = crate::theme::readable_on(c);
            own
        });
        let tokens = own.as_ref().unwrap_or(tokens);
        let mut pressed = None;
        let wheel = self.wheel(ui, rect, player.as_ref());
        // a small box has no room for a large picture
        let style = if style == Look::Large && rect.height() < 320.0 { Look::Compact } else { style };
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let art = |ui: &mut Ui, at: Rect| {
            let p = ui.painter();
            let r = tokens.rs();
            match &cover {
                Some(texture) => {
                    crate::paint::image_rounded(p, texture.id(), at, whole, egui::Color32::WHITE, at, r)
                }
                None => {
                    p.rect_filled(at, r, tokens.p.bg_card);
                    let note = Rect::from_center_size(at.center(), egui::Vec2::splat(at.width() * 0.3));
                    IconShape::Media.paint_line(p, note, tokens.p.text_muted);
                }
            }
            p.rect_stroke(at, r, tokens.p.line(), egui::StrokeKind::Inside);
            let raise = player.as_ref().is_some_and(|p| p.able.raise);
            let sense = if raise { Sense::click() } else { Sense::hover() };
            let response = ui.interact(at, ui.scope_id().with("media-art"), sense);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, raise, "Show the player"));
            raise && response.on_hover_text("Show the player").clicked()
        };
        let inner = Rect::from_min_max(rect.min + vec2(14.0, 12.0), rect.max - vec2(14.0, 14.0));
        let (column, align) = match style {
            Look::Compact => {
                let at = Rect::from_min_size(inner.min, vec2(COVER, COVER));
                if art(ui, at) {
                    pressed = Some(Pressed::Send(Control::Raise));
                }
                (Rect::from_min_max(pos2(at.right() + 14.0, inner.top()), inner.max), Align::Min)
            }
            Look::Large => {
                let side = (inner.height() - 172.0).min(inner.width());
                let at = Rect::from_min_size(
                    pos2(inner.center().x - side / 2.0, inner.top()),
                    egui::Vec2::splat(side),
                );
                if art(ui, at) {
                    pressed = Some(Pressed::Send(Control::Raise));
                }
                (Rect::from_min_max(pos2(inner.left(), at.bottom() + 12.0), inner.max), Align::Center)
            }
            Look::Behind => {
                if let Some(texture) = &cover {
                    // cut to the box, and dark enough that white words can be read on any picture
                    let (w, h) = (rect.width(), rect.height());
                    let part = vec2((w / w.max(h)).min(1.0), (h / w.max(h)).min(1.0)) / 2.0;
                    let uv = Rect::from_min_max(pos2(0.5, 0.5) - part, pos2(0.5, 0.5) + part);
                    let r = tokens.r();
                    let white = egui::Color32::WHITE;
                    crate::paint::image_rounded(ui.painter(), texture.id(), rect, uv, white, rect, r);
                    ui.painter().rect_filled(rect, r, crate::theme::alpha(tokens.p.bg_base, 0.72));
                }
                (inner, Align::Min)
            }
        };
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(align)));
        ui.set_clip_rect(ui.clip_rect().intersect(rect));
        ui.spacing_mut().item_spacing.y = 4.0;
        let (head, title, artist) = match &player {
            Some(pl) => {
                let artist = [pl.artist.as_str(), pl.album.as_str()]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" · ");
                let title = if pl.title.is_empty() { "(no title)".to_owned() } else { pl.title.clone() };
                (player_line(pl, players.list.len()), title, artist)
            }
            None => (
                "NO PLAYER".to_owned(),
                "Nothing playing".to_owned(),
                players.error.clone().unwrap_or_default(),
            ),
        };
        let name = ui.add(
            Text::new(head)
                .px(10.5)
                .weight(Weight::SemiBold)
                .mono()
                .spacing(0.12)
                .colour(tokens.p.primary_text)
                .elide()
                .sense(Sense::click()),
        );
        if players.list.len() > 1 {
            let name = name.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Click to pick a player");
            egui::Popup::menu(&name).show(|ui| {
                let mut entry = |ui: &mut Ui, text: &str, id: &str| {
                    let mut on = players.chosen == id;
                    if menu::check_item(ui, text, &mut on).clicked() {
                        pressed = Some(Pressed::Choose(id.to_owned()));
                    }
                };
                entry(ui, "Auto: whichever plays", "");
                menu::separator(ui);
                for player in &players.list {
                    entry(ui, &player_entry(player), &player.id);
                }
            });
        }
        let big = if style == Look::Large { 18.0 } else { 14.0 };
        ui.add(Text::new(title).px(big).semibold().elide());
        ui.add(Text::new(artist).px(12.0).tone(Tone::Secondary).elide());
        let blank = Player::default();
        let of = player.as_ref().unwrap_or(&blank);
        if let Some(to) = self.bar(&mut ui, of, tokens) {
            pressed = Some(Pressed::Send(Control::Seek(to)));
        }
        let row = ui.available_width();
        if let Some(what) = buttons(&mut ui, of, player.is_some(), row, style, tokens) {
            pressed = Some(Pressed::Send(what));
        }
        pressed.or(wheel)
    }

    /// The bar and the times. Click or drag it to go to a place, for a player that can.
    fn bar(&mut self, ui: &mut Ui, player: &Player, tokens: &Tokens) -> Option<i64> {
        let (text, done) = progress(player);
        let can = player.able.seek && player.length > 0;
        let size = vec2(ui.available_width(), 14.0);
        let (area, response) =
            ui.allocate_exact_size(size, if can { Sense::click_and_drag() } else { Sense::hover() });
        let part = |x: f32| ((x - area.left()) / area.width()).clamp(0.0, 1.0);
        let mouse = response.interact_pointer_pos().map(|p| part(p.x));
        let mut to = None;
        if can && (response.dragged() || response.is_pointer_button_down_on()) {
            self.seeking = mouse.or(self.seeking);
        }
        if can
            && (response.clicked() || response.drag_stopped())
            && let Some(at) = self.seeking.take().or(mouse)
        {
            let place = (f64::from(at) * player.length as f64) as i64;
            // until the player says so itself
            self.said = Some(((player.id.clone(), place), Instant::now()));
            to = Some(place);
        }
        let done = self.seeking.filter(|_| can).or(done);
        let lit = can && (response.hovered() || self.seeking.is_some());
        let thick = if lit { 5.0 } else { 3.0 };
        let track = Rect::from_center_size(area.center(), vec2(area.width(), thick));
        let round = tokens.p.pill(thick / 2.0);
        ui.painter().rect_filled(track, round, tokens.p.border);
        if let Some(done) = done {
            let filled = Rect::from_min_size(track.min, vec2(track.width() * done, thick));
            ui.painter().rect_filled(filled, round, tokens.p.primary);
            if lit {
                let at = pos2(filled.right(), track.center().y);
                ui.painter().circle_filled(at, 5.5, tokens.p.primary);
            }
        }
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, can, "Place in the track"));
        if lit {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let shown = self.volume_shown.filter(|(_, at)| at.elapsed() < Duration::from_millis(1500));
        let words = match (shown, self.seeking.filter(|_| can)) {
            (Some((volume, _)), _) => format!("Volume {volume} %"),
            (_, Some(at)) => {
                let place = (f64::from(at) * player.length as f64) as i64;
                format!("{} / {}", media::clock(place), media::clock(player.length))
            }
            _ => text,
        };
        ui.add(Text::new(words).px(10.0).mono().tone(Tone::Muted));
        to
    }

    /// The wheel over the player changes the player's own volume, five percent at a time.
    fn wheel(&mut self, ui: &Ui, rect: Rect, player: Option<&Player>) -> Option<Pressed> {
        let now = player.and_then(|p| p.volume).filter(|_| self.wheel_volume)?;
        if !ui.rect_contains_pointer(rect) {
            return None;
        }
        self.scrolled += ui.input(|i| i.smooth_scroll_delta.y);
        let steps = (self.scrolled / 24.0).trunc();
        if steps == 0.0 {
            return None;
        }
        self.scrolled -= steps * 24.0;
        // several steps can come before the player has answered the first
        let from = self.volume_shown.filter(|(_, at)| at.elapsed() < Duration::from_secs(1));
        let from = from.map_or(now, |(v, _)| v);
        let to = (f32::from(from) + steps * 5.0).clamp(0.0, 100.0) as u8;
        self.volume_shown = Some((to, Instant::now()));
        ui.ctx().request_repaint_after(Duration::from_millis(1600));
        Some(Pressed::Send(Control::Volume(to)))
    }

    fn pressed(&mut self, pressed: Option<Pressed>) {
        match pressed {
            Some(Pressed::Send(what)) => self.send(what),
            Some(Pressed::Choose(id)) => {
                if let Some(media) = &self.media {
                    media.choose(&id);
                }
            }
            None => {}
        }
    }

    fn read_settings(&mut self, cx: &ModuleCx<'_>) {
        self.look = Look::from_key(cx.settings.get_str("media.style").unwrap_or_default());
        self.from_art = cx.settings.get_bool("media.accent_from_art", false);
        self.wheel_volume = cx.settings.get_bool("media.wheel_volume", true);
        self.cover = None;
        self.panel.opacity = cx.settings.get_f64("media.bg_opacity").unwrap_or(0.92) as f32;
        let Some(media) = &self.media else { return };
        media.follow(Follow {
            pinned: cx.settings.get_str("media.follow") == Some("pinned"),
            preferred: cx.settings.get_str("media.preferred_player").unwrap_or_default().to_owned(),
        });
        let web = cx.settings.get_bool("media.web_covers", false);
        media.web_covers(web.then(|| self.services.data_file("covers")));
    }
}

/// A player in the menu: `spotify · Song`.
fn player_entry(player: &Player) -> String {
    if player.title.is_empty() { player.name.clone() } else { format!("{} · {}", player.name, player.title) }
}

/// `media.style`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    #[default]
    Compact,
    /// The cover above the words, as large as fits.
    Large,
    /// The cover behind everything.
    Behind,
}

impl Look {
    fn from_key(key: &str) -> Look {
        match key {
            "large" => Look::Large,
            "behind" => Look::Behind,
            _ => Look::Compact,
        }
    }
}

/// Previous, play or pause, next; shuffle and repeat for a player that has them and a box with the room.
fn buttons(
    ui: &mut Ui,
    player: &Player,
    there: bool,
    width: f32,
    look: Look,
    tokens: &Tokens,
) -> Option<Control> {
    let mut out = None;
    let roomy = width >= 210.0;
    let playing = player.status == "Playing";
    let extra =
        usize::from(roomy && player.shuffle.is_some()) + usize::from(roomy && player.repeat.is_some());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.set_min_height(if look == Look::Large { 42.0 } else { 34.0 });
        if look == Look::Large {
            let used = 2.0 * 34.0 + 42.0 + extra as f32 * 30.0 + (2 + extra) as f32 * 6.0;
            ui.add_space(((width - used) / 2.0).max(0.0));
        }
        if let Some(on) = player.shuffle.filter(|_| roomy) {
            let tip = if on { "Shuffle is on" } else { "Shuffle is off" };
            let button = IconButton::shape(IconShape::Shuffle).size(30.0).ghost().checked(on).tooltip(tip);
            if ui.add(button).clicked() {
                out = Some(Control::Shuffle(!on));
            }
        }
        let play = if playing { IconShape::Pause } else { IconShape::Play };
        let middle = if look == Look::Large { 42.0 } else { 34.0 };
        for (on, icon, size, tip, what) in [
            (player.able.previous, IconShape::Previous, 34.0, "Previous", Control::Previous),
            (true, play, middle, "Play / pause", Control::PlayPause),
            (player.able.next, IconShape::Next, 34.0, "Next", Control::Next),
        ] {
            let button = IconButton::shape(icon).size(size).tooltip(tip);
            if ui.add_enabled(there && on, button).clicked() {
                out = Some(what);
            }
        }
        if let Some(how) = player.repeat.filter(|_| roomy) {
            let tip = match how {
                Repeat::Off => "Repeat is off",
                Repeat::All => "Repeats everything",
                Repeat::Track => "Repeats this track",
            };
            let on = how != Repeat::Off;
            let button = IconButton::shape(IconShape::Repeat).size(30.0).ghost().checked(on).tooltip(tip);
            let response = ui.add(button);
            if how == Repeat::Track {
                let at = response.rect.right_bottom() - vec2(6.0, 6.0);
                ui.painter().circle_filled(at, 6.0, tokens.p.primary);
                let font = tokens.font(9.0, Weight::SemiBold, true);
                ui.painter().text(at, Align2::CENTER_CENTER, "1", font, tokens.p.on_primary);
            }
            if response.clicked() {
                out = Some(Control::Repeat(how.next()));
            }
        }
    });
    out
}

/// The colour a cover is remembered by: the strongest one it has enough of, made light enough for a dark panel.
/// `None` for a grey picture.
fn accent_of(cover: &media::Cover) -> Option<lum_theme::Rgb> {
    let mut bins = [(0.0f32, [0.0f32; 3]); 24];
    for px in cover.rgba.chunks_exact(4).step_by(7) {
        let [r, g, b] = [px[0], px[1], px[2]].map(f32::from);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let strong = most - least;
        if strong < 40.0 || most < 60.0 {
            continue;
        }
        let hue = if most == r {
            ((g - b) / strong).rem_euclid(6.0)
        } else if most == g {
            (b - r) / strong + 2.0
        } else {
            (r - g) / strong + 4.0
        };
        let (weight, sum) = &mut bins[(hue * 4.0) as usize % 24];
        *weight += strong;
        for (s, c) in sum.iter_mut().zip([r, g, b]) {
            *s += c * strong;
        }
    }
    let (weight, sum) = bins.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).filter(|(w, _)| *w > 0.0)?;
    let [r, g, b] = sum.map(|c| (c / weight) as u8);
    Some(lum_theme::Rgb::new(r, g, b))
}

enum Pressed {
    Send(Control),
    /// A player by its id, or whichever plays when empty.
    Choose(String),
}

impl Module for MediaModule {
    fn key(&self) -> &'static str {
        "media"
    }

    fn title(&self) -> &'static str {
        "Media Controls"
    }

    fn start(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.place();
        let backend = match self.backend.take() {
            Some(backend) => backend,
            None if self.live => media::system_backend(),
            None => Box::new(media::NoBackend),
        };
        let services = self.services.clone();
        let started = Media::start(backend, Box::new(move || services.wake()));
        self.media = Some(started.map_err(|e| format!("could not start the media thread: {e}"))?);
        self.read_settings(cx);
        if cx.shows_on_start("media") {
            self.panel.open();
        }
        Ok(())
    }

    fn stop(&mut self, _cx: &mut ModuleCx<'_>) {
        if self.geometry_due.is_some() {
            self.save_geometry();
        }
        self.writer.flush();
        self.panel.close();
        self.media = None;
        self.watching = false;
        self.cover = None;
    }

    fn apply_settings(&mut self, cx: &mut ModuleCx<'_>) -> Result<(), StartError> {
        self.read_settings(cx);
        Ok(())
    }

    fn actions(&self) -> Vec<Action> {
        vec![
            self.inbox.action("toggle", "Media controls", || Cmd::Toggle),
            self.inbox.action("play_pause", "Media: play / pause", || Cmd::Send(Control::PlayPause)),
            self.inbox.action("next", "Media: next track", || Cmd::Send(Control::Next)),
            self.inbox.action("previous", "Media: previous track", || Cmd::Send(Control::Previous)),
        ]
    }
}

impl UiModule for MediaModule {
    fn binds(&self) -> Vec<Bind> {
        vec![
            Bind { setting: "hotkey", id: "toggle", label: "media controls" },
            Bind { setting: "play_hotkey", id: "play_pause", label: "play / pause" },
            Bind { setting: "next_hotkey", id: "next", label: "next track" },
            Bind { setting: "previous_hotkey", id: "previous", label: "previous track" },
        ]
    }

    fn bind_pressed(&mut self, id: &str) {
        match id {
            "toggle" => self.inbox.push(Cmd::Toggle),
            "play_pause" => self.inbox.push(Cmd::Send(Control::PlayPause)),
            "next" => self.inbox.push(Cmd::Send(Control::Next)),
            "previous" => self.inbox.push(Cmd::Send(Control::Previous)),
            _ => {}
        }
    }

    fn page_key(&self) -> Option<&'static str> {
        Some("media")
    }

    fn tray_actions(&self) -> Vec<(String, String)> {
        vec![("toggle".into(), "Media controls".into())]
    }

    fn overlay_lines(&self, ctx: &egui::Context, kind: &str) -> Vec<(String, String)> {
        let Some(media) = self.media.as_ref().filter(|_| kind == "media") else { return Vec::new() };
        // the players are watched for as long as this is drawn, so a new track shows by itself
        self.line_pass.set(crate::window::root_pass(ctx));
        let players = media.players();
        now_playing(players.current())
    }

    fn show(&mut self, cx: &mut UiCx<'_>) {
        for cmd in self.inbox.take() {
            match cmd {
                Cmd::Toggle => self.panel.toggle(),
                Cmd::Send(what) => self.send(what),
            }
        }
        if self.media.is_none() {
            return;
        }
        self.refresh_wants(cx.ctx);
        if self.panel.is_open() {
            let tokens = cx.tokens.clone();
            let mut panel = self.panel.clone();
            let mut pressed = None;
            let response = panel.show(cx.ctx, |ui| {
                let rect = ui.max_rect();
                pressed = self.draw(ui, rect, &tokens, self.look);
            });
            if response.escape {
                panel.close();
            }
            if response.geometry_changed {
                self.geometry_due.get_or_insert(Instant::now() + SAVE_GEOMETRY_AFTER);
            }
            self.panel = panel;
            self.pressed(pressed);
        }
        if let Some(due) = self.geometry_due {
            let now = Instant::now();
            if now >= due {
                self.save_geometry();
            } else {
                cx.ctx.request_repaint_after(due - now);
            }
        }
    }

    fn widget(&mut self, ui: &mut Ui, rect: Rect, kind: &str, cx: &mut UiCx<'_>) -> bool {
        if kind != "media" || self.media.is_none() {
            return false;
        }
        self.page_pass = crate::window::root_pass(cx.ctx);
        self.refresh_wants(cx.ctx);
        let tokens = cx.tokens.clone();
        let pressed = self.draw(ui, rect, &tokens, self.look);
        self.pressed(pressed);
        true
    }

    fn page(&mut self, ui: &mut Ui, rect: Rect, cx: &mut UiCx<'_>) -> PageFrame {
        if self.media.is_none() {
            return PageFrame::default();
        }
        self.page_pass = crate::window::root_pass(cx.ctx);
        self.refresh_wants(cx.ctx);
        let tokens = cx.tokens.clone();
        // the page has the room, so the cover is large there unless it is to be behind everything
        let look = if self.look == Look::Behind { Look::Behind } else { Look::Large };
        let room = rect.shrink2(vec2(24.0, 20.0));
        let size = if look == Look::Behind { vec2(720.0, 260.0) } else { vec2(460.0, 580.0) };
        let card = Rect::from_center_size(room.center(), size.min(room.size()));
        ui.painter().rect_filled(card, tokens.r(), tokens.p.bg_card);
        ui.painter().rect_stroke(card, tokens.r(), tokens.p.line(), egui::StrokeKind::Inside);
        let pressed = self.draw(ui, card, &tokens, look);
        self.pressed(pressed);
        PageFrame::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(status: &str, title: &str, artist: &str) -> Player {
        Player {
            name: "spotify".into(),
            status: status.into(),
            title: title.into(),
            artist: artist.into(),
            ..Player::default()
        }
    }

    #[test]
    fn the_glyphs_are_in_the_fonts() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let _ = crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        let font = crate::fonts::font(15.0, Weight::Regular, false);
        for glyph in ['⏮', '⏭', '♪', '▶', '⏸'] {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&font, glyph)), "{glyph} is missing");
        }
    }

    #[test]
    fn the_colour_of_a_cover() {
        let side = 8u32;
        let of = |f: &dyn Fn(u32) -> [u8; 4]| media::Cover {
            key: "k".into(),
            side,
            rgba: std::sync::Arc::new((0..side * side).flat_map(f).collect()),
        };
        let blue = accent_of(&of(&|i| if i % 3 == 0 { [20, 60, 220, 255] } else { [120, 120, 120, 255] }));
        let blue = blue.expect("it has blue in it");
        assert!(blue.b > 150 && blue.r < 80, "{blue:?}");
        assert!(accent_of(&of(&|_| [90, 92, 91, 255])).is_none(), "grey has none");
    }

    #[test]
    fn the_lines_like_python() {
        let mut p = player("Playing", "Song", "Someone");
        assert_eq!(player_line(&p, 1), "SPOTIFY  ·  PLAYING");
        assert_eq!(player_line(&p, 3), "SPOTIFY  ·  PLAYING  ·  3 PLAYERS");
        assert_eq!(progress(&p), (String::new(), None));
        p.position = 65_000_000;
        assert_eq!(progress(&p), ("1:05".to_owned(), None));
        p.length = 130_000_000;
        assert_eq!(progress(&p), ("1:05 / 2:10".to_owned(), Some(0.5)));
        assert_eq!(now_playing(Some(&p)), vec![("▶".to_owned(), "Song · Someone".to_owned())]);
        let paused = player("Paused", "Song", "");
        assert_eq!(now_playing(Some(&paused)), vec![("⏸".to_owned(), "Song".to_owned())]);
        assert!(now_playing(Some(&player("Playing", "", "Someone"))).is_empty());
        assert!(now_playing(None).is_empty());
    }
}
