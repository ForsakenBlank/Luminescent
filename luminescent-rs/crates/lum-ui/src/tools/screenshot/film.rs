//! Recording the screen: what is being recorded now, and the small chip with the time and the Stop button.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use egui::{
    Align, Context, Layout, Pos2, Rect, Sense, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportId, vec2,
};
use lum_core::settings::Settings;
use lum_platform::desktop::{APP_ID, marker};
use lum_platform::record::{self, Done, Film, Sound};
use lum_screen::shot;

use crate::text::Text;
use crate::theme::Tokens;
use crate::widgets::Button;
use crate::window::{Input, Layer, LayerSpec, Screen, layer};

const TITLE: &str = "Luminescent recording";
const SIZE: Vec2 = vec2(156.0, 40.0);

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    gif: bool,
    sound: Sound,
    fps: u32,
    pointer: bool,
    folder: PathBuf,
    chip: bool,
    pub stand_in: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            gif: false,
            sound: Sound::Off,
            fps: 60,
            pointer: true,
            folder: PathBuf::new(),
            chip: true,
            stand_in: None,
        }
    }
}

impl Options {
    pub fn read(s: &Settings) -> Options {
        let folder = s.get_str("screenshot.record_folder").map(str::trim).filter(|f| !f.is_empty());
        Options {
            gif: s.get_str("screenshot.record_as") == Some("gif"),
            sound: match s.get_str("screenshot.record_sound") {
                Some("desktop") => Sound::Desktop,
                Some("microphone") => Sound::Microphone,
                _ => Sound::Off,
            },
            fps: s.get_i64("screenshot.record_fps").unwrap_or(60).clamp(5, 240) as u32,
            pointer: s.get_bool("screenshot.record_cursor", true),
            folder: lum_platform::runner::expand(folder.unwrap_or("~/Videos/Recordings")).into(),
            chip: s.get_bool("screenshot.record_chip", true),
            stand_in: None,
        }
    }

    pub fn film(&self, screen: &Screen, area: Option<Rect>) -> Film {
        let area = area.map(|r| r.round()).filter(|r| *r != screen.rect);
        let name = shot::file_name("Recording %Y-%m-%d %H-%M-%S", jiff::ZonedDateTime::now().datetime());
        Film {
            monitor: screen.name.clone(),
            area: area.map(|r| (r.min.x as i32, r.min.y as i32, r.width() as i32, r.height() as i32)),
            sound: self.sound,
            fps: self.fps,
            pointer: self.pointer,
            gif: self.gif,
            to: self.folder.join(name),
            stand_in: self.stand_in.clone(),
        }
    }
}

/// A film that is being made. It ends when this goes, too.
#[derive(Debug)]
pub struct Recording {
    stop: Arc<AtomicBool>,
    since: Instant,
    /// Where the chip is, `None` without one.
    chip: Option<(Screen, Rect)>,
    number: u64,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Recording {
    /// Starts once the screens are clear of our own windows, and says how it went when it is over.
    pub fn start(
        film: Film,
        options: &Options,
        screens: &[Screen],
        number: u64,
        over: impl FnOnce(Result<Done, String>) + Send + 'static,
    ) -> Result<Recording, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let chip = options.chip.then(|| place(&film, screens)).flatten();
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("recording".into())
            .spawn(move || {
                std::thread::sleep(Duration::from_millis(250));
                over(record::record(&film, &stopped));
            })
            .map_err(|e| e.to_string())?;
        Ok(Recording { stop, since: Instant::now(), chip, number, thread: Some(thread) })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Stops it and waits until its file is finished: the app is going.
    pub fn finish(mut self) {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    pub fn is_stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The time in a red-dotted chip. True when Stop was clicked.
    pub fn show(&self, ctx: &Context) -> bool {
        let Some((screen, at)) = &self.chip else { return false };
        let secs = self.since.elapsed().as_secs();
        if !self.is_stopping() {
            let next = Duration::from_secs(secs + 1).saturating_sub(self.since.elapsed());
            ctx.request_repaint_after(next.max(Duration::from_millis(20)));
        }
        let draw = |ui: &mut Ui, rect: Rect| self.draw(ui, rect, secs);
        if ctx.embed_viewports() {
            let id = egui::Id::unique("lum-recording");
            let area = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(at.min).constrain(false);
            return area.show(ctx, |ui| draw(ui, *at)).inner;
        }
        let title = format!("{TITLE}{}", marker::NO_ACTIVATE);
        let id = ViewportId::from_hash_of(("lum-recording", self.number));
        let layered = layer(ctx, id, LayerSpec::at(screen, *at, Layer::Overlay).input(Input::Whole));
        let builder = ViewportBuilder::default()
            .with_title(title.clone())
            .with_app_id(APP_ID)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_active(false)
            .with_position(at.min)
            .with_inner_size(at.size());
        let clicked =
            ctx.show_viewport_immediate(id, builder, |ui, _| draw(ui, Rect::from_min_size(Pos2::ZERO, SIZE)));
        if !layered {
            crate::window::shown(ctx, &title, Some(at.min), false);
        }
        clicked
    }

    fn draw(&self, ui: &mut Ui, rect: Rect, secs: u64) -> bool {
        let tokens = Tokens::of(ui.ctx());
        let p = &tokens.p;
        ui.allocate_rect(rect, Sense::hover());
        ui.painter().rect(rect, rect.height() / 2.0, p.bg_base, p.line(), egui::StrokeKind::Inside);
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(vec2(14.0, 4.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        row.spacing_mut().item_spacing.x = 8.0;
        let (dot, _) = row.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
        row.painter().circle_filled(dot.center(), 5.0, p.danger);
        if self.is_stopping() {
            row.add(Text::new("Saving\u{2026}").px(12.5));
            return false;
        }
        row.add(Text::new(format!("{}:{:02}", secs / 60, secs % 60)).px(13.0).medium().mono());
        row.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(Button::ghost("Stop")).clicked())
            .inner
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Where the chip is not in the film: a corner of another screen, or one beside the area. A film of the only screen has it
/// at the top, where there is no other place.
fn place(film: &Film, screens: &[Screen]) -> Option<(Screen, Rect)> {
    let own = screens.iter().find(|s| s.name == film.monitor).or(screens.first())?;
    let filmed = film.area.map_or(own.rect, |(x, y, w, h)| {
        Rect::from_min_size(Pos2::new(x as f32, y as f32), vec2(w as f32, h as f32))
    });
    let corners = |s: &Screen| {
        let room = s.work.shrink(12.0);
        let (right, low) = (room.max.x - SIZE.x, room.max.y - SIZE.y);
        [
            Pos2::new(right, room.min.y),
            Pos2::new(room.min.x, room.min.y),
            Pos2::new(right, low),
            Pos2::new(room.min.x, low),
        ]
        .map(|at| Rect::from_min_size(at, SIZE))
    };
    let others = screens.iter().filter(|s| s.name != own.name);
    for screen in std::iter::once(own).chain(others) {
        if let Some(at) = corners(screen).into_iter().find(|r| !r.expand(4.0).intersects(filmed)) {
            return Some((screen.clone(), at));
        }
    }
    Some((own.clone(), corners(own)[0]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn the_chip_keeps_out_of_the_film() {
        let screen =
            |name: &str, x: f32| Screen::new(name, Rect::from_min_size(pos2(x, 0.0), vec2(1920.0, 1080.0)));
        let both = [screen("A", 0.0), screen("B", 1920.0)];
        let film = |area| Film {
            monitor: "A".into(),
            area,
            sound: Sound::Off,
            fps: 60,
            pointer: true,
            gif: false,
            to: PathBuf::new(),
            stand_in: None,
        };
        let at = |film: &Film, screens: &[Screen]| {
            place(film, screens).map(|(s, r)| (s.name, r.min)).expect("a place")
        };
        assert_eq!(at(&film(None), &both).0, "B");
        assert_eq!(at(&film(Some((1500, 0, 420, 600))), &both), ("A".into(), pos2(12.0, 12.0)));
        assert_eq!(at(&film(None), &both[..1]), ("A".into(), pos2(1920.0 - 12.0 - SIZE.x, 12.0)));
    }
}
