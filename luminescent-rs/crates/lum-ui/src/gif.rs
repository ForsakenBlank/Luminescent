//! Animated GIFs the app plays itself: picture boxes on the dashboard and the theme's background picture. The
//! frames are decoded on a thread of their own and shown by the clock, so a GIF only asks for frames while it
//! is drawn (the overlay is up). Settings → Appearance → GIF speed (and a picture box's own speed) scales each
//! frame's delay; Paused shows the first frame and asks for no repaints at all.

use std::collections::HashMap;
use std::io::BufReader;
use std::sync::mpsc::{Receiver, Sender, channel};

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions, Vec2};
use image::AnimationDecoder;

/// A GIF longer than this many frames stops there, which keeps a huge one from filling memory.
const MAX_FRAMES: usize = 400;
/// The decoded frames of one GIF stop at this many bytes, so a long one at a big size does not fill memory either.
const MAX_BYTES: usize = 256 * 1024 * 1024;
/// Frames of a picture box are shrunk to fit this many pixels on the longer side.
pub const BOX_LARGEST: u32 = 1024;
/// A frame with no delay (or a tiny one) is shown this long, as browsers do. Speeding a GIF up stops here too.
pub const MIN_DELAY: f64 = 0.02;

/// The speeds the settings and a picture box's menu offer: the value stored (0 is Paused) and its label.
pub const SPEEDS: [(f64, &str); 9] = [
    (0.0, "Paused"),
    (0.25, "0.25x (very slow)"),
    (0.5, "0.5x (slow)"),
    (0.75, "0.75x"),
    (1.0, "1x (as made)"),
    (1.5, "1.5x"),
    (2.0, "2x (fast)"),
    (3.0, "3x"),
    (4.0, "4x (very fast)"),
];

/// Anything stored becomes a speed that can be played: Paused (0) or 0.25x to 4x.
pub fn clean_speed(speed: f64) -> f64 {
    if !speed.is_finite() {
        1.0
    } else if speed <= 0.0 {
        0.0
    } else {
        speed.clamp(0.25, 4.0)
    }
}

/// How long a frame that was made to last `delay` seconds lasts at `speed` (not Paused).
pub fn delay_at(delay: f64, speed: f64) -> f64 {
    (delay / speed).max(MIN_DELAY)
}

type Decoded = Option<Vec<(ColorImage, f64)>>;

enum Slot {
    Loading,
    Playing {
        frames: Vec<(TextureHandle, f64)>,
    },
    /// Not an animation, or it would not decode: the still picture is shown instead.
    Still,
}

pub struct Gifs {
    largest: u32,
    slots: HashMap<String, Slot>,
    tx: Sender<(String, Decoded)>,
    rx: Receiver<(String, Decoded)>,
}

impl std::fmt::Debug for Gifs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gifs").field("known", &self.slots.len()).finish()
    }
}

impl Default for Gifs {
    fn default() -> Gifs {
        let (tx, rx) = channel();
        Gifs { largest: BOX_LARGEST, slots: HashMap::new(), tx, rx }
    }
}

impl Gifs {
    /// Frames shrunk to fit `px` on their longer side (a backdrop wants more than a box does).
    pub fn with_largest(px: u32) -> Gifs {
        Gifs { largest: px.max(16), ..Gifs::default() }
    }

    /// The frame of the GIF at `path` to show now at `speed` (0 is Paused), with its size. `None` while it loads
    /// and for a file that is not an animation, so the caller shows the still picture.
    pub fn frame(&mut self, ctx: &Context, path: &str, speed: f64) -> Option<(TextureId, Vec2)> {
        while let Ok((done, frames)) = self.rx.try_recv() {
            let slot = match frames {
                Some(frames) if frames.len() > 1 => {
                    let frames = frames
                        .into_iter()
                        .enumerate()
                        .map(|(n, (image, delay))| {
                            (
                                ctx.load_texture(format!("gif:{done}:{n}"), image, TextureOptions::LINEAR),
                                delay,
                            )
                        })
                        .collect();
                    Slot::Playing { frames }
                }
                _ => Slot::Still,
            };
            self.slots.insert(done, slot);
        }
        if !self.slots.contains_key(path) {
            self.slots.insert(path.to_owned(), Slot::Loading);
            let (tx, ctx, key, largest) = (self.tx.clone(), ctx.clone(), path.to_owned(), self.largest);
            let name = key.clone();
            let started = std::thread::Builder::new().name("gif-decode".into()).spawn(move || {
                let frames = decode(&key, largest);
                let _ = tx.send((key, frames));
                ctx.request_repaint();
            });
            if started.is_err() {
                self.slots.insert(name, Slot::Still);
            }
        }
        let Some(Slot::Playing { frames }) = self.slots.get(path) else { return None };
        let first = frames.first().map(|(t, _)| (t.id(), t.size_vec2()));
        if speed <= 0.0 {
            return first;
        }
        let total: f64 = frames.iter().map(|(_, d)| delay_at(*d, speed)).sum();
        let now = ctx.input(|i| i.time) % total;
        let mut at = 0.0;
        for (texture, delay) in frames {
            let delay = delay_at(*delay, speed);
            if now < at + delay {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((at + delay - now).max(0.005)));
                return Some((texture.id(), texture.size_vec2()));
            }
            at += delay;
        }
        first
    }

    /// Lets go of every GIF but these.
    pub fn keep(&mut self, paths: &[&str]) {
        self.slots.retain(|have, _| paths.contains(&have.as_str()));
    }

    /// Reads the file again next time (the box was given another picture).
    pub fn forget(&mut self, path: &str) {
        self.slots.remove(path);
    }
}

fn decode(path: &str, largest: u32) -> Decoded {
    let file = std::fs::File::open(path).ok()?;
    let decoder = image::codecs::gif::GifDecoder::new(BufReader::new(file)).ok()?;
    let mut out = Vec::new();
    let mut bytes = 0;
    for frame in decoder.into_frames().take(MAX_FRAMES) {
        let frame = frame.ok()?;
        let (num, den) = frame.delay().numer_denom_ms();
        let delay = (f64::from(num) / f64::from(den.max(1)) / 1000.0).max(MIN_DELAY);
        let mut buffer = image::DynamicImage::ImageRgba8(frame.into_buffer());
        if buffer.width() > largest || buffer.height() > largest {
            buffer = buffer.resize(largest, largest, image::imageops::FilterType::Triangle);
        }
        let rgba = buffer.to_rgba8();
        bytes += rgba.as_raw().len();
        if bytes > MAX_BYTES && out.len() > 1 {
            break;
        }
        out.push((
            ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            ),
            delay,
        ));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Frame, RgbaImage, codecs::gif::GifEncoder};

    fn write_gif(path: &std::path::Path) {
        let frames: Vec<Frame> = [[255, 0, 0, 255], [0, 0, 255, 255]]
            .into_iter()
            .map(|rgba| {
                let image = RgbaImage::from_pixel(32, 24, image::Rgba(rgba));
                Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1))
            })
            .collect();
        GifEncoder::new(std::fs::File::create(path).unwrap()).encode_frames(frames).unwrap();
    }

    fn frame_at(
        ctx: &Context,
        gifs: &mut Gifs,
        path: &str,
        time: f64,
        speed: f64,
    ) -> Option<(TextureId, Vec2)> {
        let mut got = None;
        let input = egui::RawInput { time: Some(time), ..Default::default() };
        let _ = crate::headless_pass(ctx, input, |ui| got = gifs.frame(ui.ctx(), path, speed));
        got
    }

    /// Writes the two-frame test GIF and waits for its frames to be decoded; gives the first frame's texture.
    fn loaded(dir_name: &str) -> (std::path::PathBuf, String, Context, Gifs, TextureId) {
        let dir = std::env::temp_dir().join(format!("{dir_name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("blink.gif");
        write_gif(&path);
        let path = path.to_string_lossy().into_owned();
        let ctx = Context::default();
        let mut gifs = Gifs::default();
        assert!(frame_at(&ctx, &mut gifs, &path, 0.0, 1.0).is_none(), "nothing while it decodes");
        let mut first = None;
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            first = frame_at(&ctx, &mut gifs, &path, 0.01, 1.0);
            if first.is_some() {
                break;
            }
        }
        let (first, size) = first.expect("the frames came in");
        assert_eq!(size, Vec2::new(32.0, 24.0));
        (dir, path, ctx, gifs, first)
    }

    #[test]
    fn the_frame_follows_the_clock() {
        let (dir, path, ctx, mut gifs, first) = loaded("lum-gif");
        let (second, _) = frame_at(&ctx, &mut gifs, &path, 0.15, 1.0).unwrap();
        let (again, _) = frame_at(&ctx, &mut gifs, &path, 0.21, 1.0).unwrap();
        assert_ne!(first, second, "the next frame after 100 ms");
        assert_eq!(first, again, "and it loops after 200 ms");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn speed_scales_every_frames_delay() {
        let (dir, path, ctx, mut gifs, first) = loaded("lum-gif-speed");
        let at = |gifs: &mut Gifs, time: f64, speed: f64| frame_at(&ctx, gifs, &path, time, speed).unwrap().0;
        // at 2x each frame lasts 50 ms: 70 ms is already the second, and it loops at 100 ms
        assert_ne!(at(&mut gifs, 0.07, 2.0), first);
        assert_eq!(at(&mut gifs, 0.11, 2.0), first);
        // at 0.5x each lasts 200 ms: 150 ms is still the first
        assert_eq!(at(&mut gifs, 0.15, 0.5), first);
        assert_ne!(at(&mut gifs, 0.25, 0.5), first);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn paused_shows_the_first_frame_and_asks_for_no_repaints() {
        let (dir, path, ctx, mut gifs, first) = loaded("lum-gif-paused");
        let mut asked = true;
        let input = egui::RawInput { time: Some(0.15), ..Default::default() };
        let mut shown = None;
        let output = crate::headless_pass(&ctx, input, |ui| {
            shown = gifs.frame(ui.ctx(), &path, 0.0).map(|f| f.0);
            asked = ui.ctx().has_requested_repaint();
        });
        drop(output);
        assert_eq!(shown, Some(first), "the first frame, though the clock is on the second");
        assert!(!asked, "nothing wakes the app for a paused GIF");
        // the same pass with the GIF playing does ask, so the check above can tell
        let input = egui::RawInput { time: Some(0.15), ..Default::default() };
        let _ = crate::headless_pass(&ctx, input, |ui| {
            gifs.frame(ui.ctx(), &path, 1.0);
            asked = ui.ctx().has_requested_repaint();
        });
        assert!(asked, "a playing GIF asks for its next frame");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn delays_keep_their_floor_and_odd_speeds_are_cleaned() {
        assert!((delay_at(0.1, 2.0) - 0.05).abs() < 1e-9);
        assert!((delay_at(0.1, 4.0) - 0.025).abs() < 1e-9);
        assert_eq!(delay_at(0.04, 4.0), MIN_DELAY, "no faster than 20 ms a frame");
        assert_eq!(clean_speed(f64::NAN), 1.0);
        assert_eq!(clean_speed(-3.0), 0.0);
        assert_eq!(clean_speed(0.01), 0.25);
        assert_eq!(clean_speed(9.0), 4.0);
        assert_eq!(clean_speed(1.5), 1.5);
    }
}
