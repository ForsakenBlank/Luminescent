//! Media controls: what is playing (title, artist, cover, progress) with previous / play-pause / next, in a small
//! panel, its overlay page and dashboard box. Click the player's name to pick a player when several are open. The hotkeys for play / pause, next and previous work with the panel closed too.

use std::time::{Duration, Instant};

use egui::{
    Align, Align2, CursorIcon, Layout, Rect, Sense, Stroke, TextureHandle, Ui, UiBuilder, pos2, vec2,
};
use lum_audio::media::{self, Control, Follow, Media, Player, Players};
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
use crate::widgets::{Anchor, IconButton, menu};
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
    media: Option<Media>,
    panel: FloatingPanel,
    writer: Writer,
    geometry_due: Option<Instant>,
    cover: Option<(String, TextureHandle)>,
    page_pass: u64,
    /// The overlay's "Now playing" was drawn in this pass.
    line_pass: std::cell::Cell<u64>,
    watching: bool,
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
        }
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
            self.cover = None;
            return None;
        };
        if self.cover.as_ref().is_none_or(|(key, _)| *key != cover.key) {
            let side = cover.side as usize;
            let image = egui::ColorImage::from_rgba_unmultiplied([side, side], &cover.rgba);
            let texture = ctx.load_texture("media-cover", image, egui::TextureOptions::LINEAR);
            self.cover = Some((cover.key.clone(), texture));
        }
        self.cover.as_ref().map(|(_, t)| t.clone())
    }

    /// Draws the panel's body into `rect` and gives back a pressed button or a click on the player's name.
    fn draw(&mut self, ui: &mut Ui, rect: Rect, tokens: &Tokens) -> Option<Pressed> {
        let players = self.players();
        let player = players.current().cloned();
        let cover = self.cover_texture(ui.ctx(), player.as_ref());
        let inner = Rect::from_min_max(rect.min + vec2(14.0, 12.0), rect.max - vec2(14.0, 14.0));
        let art = Rect::from_min_size(inner.min, vec2(COVER, COVER));
        let p = ui.painter();
        let r = egui::CornerRadius::same(8);
        match &cover {
            Some(texture) => {
                p.add(egui::Shape::image(
                    texture.id(),
                    art,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                ));
                p.rect_stroke(art, r, tokens.p.line(), egui::StrokeKind::Inside);
            }
            None => {
                p.rect_filled(art, r, tokens.p.bg_card);
                p.rect_stroke(art, r, tokens.p.line(), egui::StrokeKind::Inside);
                p.text(
                    art.center(),
                    Align2::CENTER_CENTER,
                    "♪",
                    tokens.font(28.0, Weight::Regular, false),
                    tokens.p.text_muted,
                );
            }
        }
        let column = Rect::from_min_max(pos2(art.right() + 14.0, inner.top()), inner.max);
        let mut pressed = None;
        let mut ui = ui.new_child(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)));
        ui.spacing_mut().item_spacing.y = 4.0;
        let (head, title, artist, bar, fill) = match &player {
            Some(pl) => {
                let (bar, fill) = progress(pl);
                let artist = [pl.artist.as_str(), pl.album.as_str()]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" · ");
                let title = if pl.title.is_empty() { "(no title)".to_owned() } else { pl.title.clone() };
                (player_line(pl, players.list.len()), title, artist, bar, fill)
            }
            None => (
                "NO PLAYER".to_owned(),
                "Nothing playing".to_owned(),
                players.error.clone().unwrap_or_default(),
                String::new(),
                None,
            ),
        };
        let name = ui.add(
            Text::new(head)
                .px(10.5)
                .weight(Weight::SemiBold)
                .mono()
                .spacing(0.12)
                .tone(Tone::Accent)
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
        ui.add(Text::new(title).px(14.0).semibold().elide());
        ui.add(Text::new(artist).px(12.0).tone(Tone::Secondary).elide());
        ui.add(Text::new(bar).px(10.0).mono().tone(Tone::Muted));
        let (track, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.0), Sense::hover());
        ui.painter().rect_filled(track, 0.0, tokens.p.border);
        if let Some(done) = fill {
            let filled = Rect::from_min_size(track.min, vec2(track.width() * done, 2.0));
            ui.painter().rect_filled(filled, 0.0, tokens.p.primary);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (glyph, tip, what) in [
                ("⏮", "Previous", Control::Previous),
                // no font we can bundle has ⏯ (D20), so it is painted on an empty button
                ("", "Play / pause", Control::PlayPause),
                ("⏭", "Next", Control::Next),
            ] {
                let button = ui.add(IconButton::new(glyph).size(34.0).font_px(15.0).tooltip(tip));
                if glyph.is_empty() {
                    play_pause_icon(ui.painter(), button.rect.center(), tokens.p.text_primary);
                }
                if button.clicked() {
                    pressed = Some(Pressed::Send(what));
                }
            }
        });
        pressed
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

/// ⏯ drawn: a play triangle and the two bars of pause, about the size of the other buttons' glyphs.
fn play_pause_icon(painter: &egui::Painter, centre: egui::Pos2, colour: egui::Color32) {
    let (left, top, bottom) = (centre.x - 7.0, centre.y - 5.0, centre.y + 5.0);
    let triangle = vec![pos2(left, top), pos2(left + 7.0, centre.y), pos2(left, bottom)];
    painter.add(egui::Shape::convex_polygon(triangle, colour, Stroke::NONE));
    for x in [centre.x + 2.5, centre.x + 5.5] {
        painter.rect_filled(Rect::from_min_max(pos2(x, top), pos2(x + 1.8, bottom)), 0.0, colour);
    }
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
        let backend = if self.live { media::system_backend() } else { Box::new(media::NoBackend) };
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
                pressed = self.draw(ui, rect, &tokens);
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
        let pressed = self.draw(ui, rect, &tokens);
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
        let card = Rect::from_min_size(
            rect.min + vec2(24.0, 16.0),
            vec2(380.0f32.min(rect.width() - 48.0), 170.0f32.min(rect.height() - 32.0)),
        );
        ui.painter().rect_filled(card, tokens.r(), tokens.p.bg_card);
        ui.painter().rect_stroke(card, tokens.r(), tokens.p.line(), egui::StrokeKind::Inside);
        let pressed = self.draw(ui, card, &tokens);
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
