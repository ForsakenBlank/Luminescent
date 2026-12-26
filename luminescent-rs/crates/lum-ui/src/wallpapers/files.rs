//! The wallpapers there are, their small pictures (made once and kept on the disk) and the colour each one mostly is.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use lum_core::wallpaper::{is_image, is_video};
use lum_theme::{Rgb, tones};

use crate::tools::snippets::upright;

const FIT: (u32, u32) = (360, 203);
/// More than this is a disk and not a folder of wallpapers.
const MOST: usize = 5000;
/// So many small pictures stay in memory: a few screens full.
const SHOWN: usize = 160;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wall {
    pub path: PathBuf,
    pub name: String,
}

impl Wall {
    pub fn is_video(&self) -> bool {
        is_video(&self.path)
    }

    pub fn is_gif(&self) -> bool {
        self.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
    }
}

/// Everything in these folders that can be a wallpaper, by name; `deep` goes into the folders in them as well.
pub fn list(folders: &[PathBuf], deep: bool) -> Vec<Wall> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut open: Vec<(PathBuf, usize)> = folders.iter().rev().map(|f| (f.clone(), 0)).collect();
    while let Some((folder, depth)) = open.pop() {
        // the same folder by two ways, or a link back up
        if !seen.insert(std::fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone())) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for path in entries.flatten().map(|e| e.path()) {
            let hidden = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if hidden || out.len() >= MOST {
                continue;
            }
            if path.is_dir() {
                if deep && depth < 4 {
                    open.push((path, depth + 1));
                }
            } else if is_image(&path) || (!cfg!(windows) && is_video(&path)) {
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                out.push(Wall { path, name });
            }
        }
    }
    out.sort_by_key(|w| (w.name.to_lowercase(), w.path.clone()));
    out
}

/// What a wallpaper mostly is, for the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shade {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
    Grey,
}

impl Shade {
    pub const ALL: [Shade; 8] = [
        Shade::Red,
        Shade::Orange,
        Shade::Yellow,
        Shade::Green,
        Shade::Blue,
        Shade::Purple,
        Shade::Pink,
        Shade::Grey,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Shade::Red => "Red",
            Shade::Orange => "Orange",
            Shade::Yellow => "Yellow",
            Shade::Green => "Green",
            Shade::Blue => "Blue",
            Shade::Purple => "Purple",
            Shade::Pink => "Pink",
            Shade::Grey => "No colour",
        }
    }

    pub fn dot(self) -> Rgb {
        Rgb::from_u32(match self {
            Shade::Red => 0xE5484D,
            Shade::Orange => 0xF2872F,
            Shade::Yellow => 0xEBC83D,
            Shade::Green => 0x46A758,
            Shade::Blue => 0x3E8BE0,
            Shade::Purple => 0x8E5BD9,
            Shade::Pink => 0xE05BA8,
            Shade::Grey => 0x8B8D98,
        })
    }

    pub fn of(colour: Rgb) -> Shade {
        let (_, chroma, hue) = tones::oklch(colour);
        if chroma < 0.045 {
            return Shade::Grey;
        }
        match hue {
            h if !(12.0..345.0).contains(&h) => Shade::Pink,
            h if h < 40.0 => Shade::Red,
            h if h < 75.0 => Shade::Orange,
            h if h < 115.0 => Shade::Yellow,
            h if h < 185.0 => Shade::Green,
            h if h < 280.0 => Shade::Blue,
            h if h < 318.0 => Shade::Purple,
            _ => Shade::Pink,
        }
    }
}

/// The small picture of a file and its main colour, `None` when it can not be read.
type Small = Option<(ColorImage, Rgb)>;

/// Where the small picture of this file is kept: its place and when it was changed are its name.
fn kept_at(cache: &Path, path: &Path) -> Option<PathBuf> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let changed = std::fs::metadata(path).ok()?.modified().ok()?;
    let mut h = DefaultHasher::new();
    (path, changed).hash(&mut h);
    Some(cache.join(format!("{:016x}.jpg", h.finish())))
}

fn colour_of(image: &image::RgbaImage) -> Rgb {
    let step = (image.len() / 4 / 2000).max(1);
    let pixels: Vec<[u8; 4]> = image.pixels().step_by(step).map(|p| p.0).collect();
    // the colour that fills most of it, unless something colourful is nearly as big
    tones::from_picture(&pixels, 4).first().copied().unwrap_or(Rgb::BLACK)
}

fn small(cache: &Path, path: &Path) -> Small {
    let kept = kept_at(cache, path)?;
    let image = match image::open(&kept) {
        Ok(image) => image,
        Err(_) => {
            let whole = if is_video(path) {
                image::load_from_memory(&lum_platform::frame::video_frame(path)?).ok()?
            } else {
                upright(path)?
            };
            let image = whole.resize_to_fill(FIT.0, FIT.1, image::imageops::FilterType::Triangle);
            let saved = std::fs::create_dir_all(cache)
                .map_err(image::ImageError::IoError)
                .and_then(|()| image.to_rgb8().save(&kept));
            if let Err(e) = saved {
                tracing::debug!("could not keep the small picture of {}: {e}", path.display());
            }
            image
        }
    };
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some((ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()), colour_of(&rgba)))
}

/// Small pictures of files that are gone or changed go when there are far more than there are wallpapers.
pub fn tidy(cache: &Path, walls: &[Wall]) {
    let Ok(entries) = std::fs::read_dir(cache) else { return };
    let files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    if files.len() < walls.len() + 300 {
        return;
    }
    let wanted: HashSet<PathBuf> = walls.iter().filter_map(|w| kept_at(cache, &w.path)).collect();
    for file in files.iter().filter(|f| f.extension().is_some_and(|e| e == "jpg") && !wanted.contains(*f)) {
        let _ = std::fs::remove_file(file);
    }
}

#[derive(Default)]
struct Queue {
    /// The last one asked for is made first: it is on screen now.
    jobs: Mutex<(Vec<PathBuf>, bool)>,
    news: Condvar,
}

enum Slot {
    Loading,
    /// It was made and let go again; only its colour is known.
    Known,
    Ready(TextureHandle),
    Broken,
}

/// The small pictures on screen and the ones on their way. Two threads make them.
pub struct Thumbs {
    slots: HashMap<PathBuf, (Slot, u64)>,
    pub colours: HashMap<PathBuf, Rgb>,
    queue: Arc<Queue>,
    rx: std::sync::mpsc::Receiver<(PathBuf, Small)>,
    pass: u64,
}

impl std::fmt::Debug for Thumbs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumbs").field("slots", &self.slots.len()).finish()
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        let mut jobs = self.queue.jobs.lock().unwrap_or_else(|e| e.into_inner());
        *jobs = (Vec::new(), true);
        self.queue.news.notify_all();
    }
}

pub enum Seen<'a> {
    Picture(&'a TextureHandle),
    Coming,
    Broken,
}

impl Thumbs {
    pub fn new(ctx: &Context, cache: PathBuf) -> Thumbs {
        let queue = Arc::new(Queue::default());
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 0..2 {
            let (queue, tx, ctx, cache) = (queue.clone(), tx.clone(), ctx.clone(), cache.clone());
            let work = move || loop {
                let path = {
                    let mut jobs = queue.jobs.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if jobs.1 {
                            return;
                        }
                        if let Some(path) = jobs.0.pop() {
                            break path;
                        }
                        jobs = queue.news.wait(jobs).unwrap_or_else(|e| e.into_inner());
                    }
                };
                let made = small(&cache, &path);
                if tx.send((path, made)).is_err() {
                    return;
                }
                ctx.request_repaint();
            };
            if let Err(e) = std::thread::Builder::new().name("wallpapers".into()).spawn(work) {
                tracing::warn!("could not start making small pictures: {e}");
            }
        }
        Thumbs { slots: HashMap::new(), colours: HashMap::new(), queue, rx, pass: 0 }
    }

    pub fn counts(&self) -> (usize, usize) {
        let count = |f: fn(&Slot) -> bool| self.slots.values().filter(|(slot, _)| f(slot)).count();
        (count(|s| matches!(s, Slot::Ready(_))), count(|s| matches!(s, Slot::Broken)))
    }

    /// Takes in what was made, and lets go of what has not been on screen for the longest.
    pub fn arrived(&mut self, ctx: &Context) {
        self.pass += 1;
        // a few each pass: the graphics card gets each one
        for (path, made) in self.rx.try_iter().take(24).collect::<Vec<_>>() {
            let slot = match made {
                Some((image, colour)) => {
                    self.colours.insert(path.clone(), colour);
                    let wanted = self.slots.get(&path).is_some_and(|(_, seen)| self.pass - seen < 3);
                    if wanted {
                        let name = format!("wallpaper:{}", path.display());
                        Slot::Ready(ctx.load_texture(name, image, TextureOptions::LINEAR))
                    } else {
                        Slot::Known
                    }
                }
                None => Slot::Broken,
            };
            let seen = self.slots.get(&path).map_or(0, |(_, seen)| *seen);
            self.slots.insert(path, (slot, seen));
        }
        let mut ready: Vec<(u64, PathBuf)> = self
            .slots
            .iter()
            .filter(|(_, (slot, _))| matches!(slot, Slot::Ready(_)))
            .map(|(path, (_, seen))| (*seen, path.clone()))
            .collect();
        if ready.len() > SHOWN {
            ready.sort();
            for (_, path) in ready.iter().take(ready.len() - SHOWN) {
                if let Some((slot, _)) = self.slots.get_mut(path) {
                    *slot = Slot::Known;
                }
            }
        }
    }

    fn ask(&self, path: &Path) {
        let mut jobs = self.queue.jobs.lock().unwrap_or_else(|e| e.into_inner());
        jobs.0.push(path.to_path_buf());
        self.queue.news.notify_one();
    }

    /// The small picture of a file that is on screen now.
    pub fn get(&mut self, path: &Path) -> Seen<'_> {
        let ask = !matches!(self.slots.get(path), Some((Slot::Loading | Slot::Ready(_) | Slot::Broken, _)));
        if ask {
            self.ask(path);
            self.slots.insert(path.to_path_buf(), (Slot::Loading, self.pass));
        }
        match self.slots.get_mut(path) {
            Some((slot, seen)) => {
                *seen = self.pass;
                match slot {
                    Slot::Ready(texture) => Seen::Picture(texture),
                    Slot::Broken => Seen::Broken,
                    _ => Seen::Coming,
                }
            }
            None => Seen::Coming,
        }
    }

    /// Finds out the colour of each of these that is not known yet, without a picture of it. How many are still to do.
    pub fn learn(&mut self, walls: &[Wall]) -> usize {
        let mut left = 0;
        for w in walls.iter().rev().filter(|w| !self.colours.contains_key(&w.path)) {
            match self.slots.get(&w.path) {
                Some((Slot::Broken, _)) => continue,
                Some(_) => {}
                None => {
                    self.ask(&w.path);
                    self.slots.insert(w.path.clone(), (Slot::Loading, 0));
                }
            }
            left += 1;
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_listed_once_and_a_small_picture_is_kept() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let walls = dir.path().join("walls");
        std::fs::create_dir_all(walls.join("Nature/.hidden")).expect("made");
        let picture = |path: PathBuf, colour: [u8; 3]| {
            image::RgbImage::from_pixel(800, 300, image::Rgb(colour)).save(path).expect("saved");
        };
        picture(walls.join("Blue sea.png"), [20, 90, 200]);
        picture(walls.join("Nature/autumn.jpg"), [230, 120, 30]);
        picture(walls.join("Nature/.hidden/x.png"), [0, 0, 0]);
        std::fs::write(walls.join("notes.txt"), "x").expect("written");
        std::fs::write(walls.join("broken.png"), "x").expect("written");
        let names = |deep| {
            let all = list(&[walls.clone(), walls.join("Nature"), walls.clone()], deep);
            all.into_iter().map(|w| w.name).collect::<Vec<_>>()
        };
        assert_eq!(names(true), ["autumn", "Blue sea", "broken"]);
        assert_eq!(list(std::slice::from_ref(&walls), false).len(), 2);

        let cache = dir.path().join("cache");
        let (image, colour) = small(&cache, &walls.join("Blue sea.png")).expect("a picture");
        assert_eq!((image.size, Shade::of(colour)), ([360, 203], Shade::Blue));
        assert_eq!(std::fs::read_dir(&cache).expect("made").count(), 1);
        let again = small(&cache, &walls.join("Blue sea.png")).expect("from the disk");
        assert_eq!((again.0.size, Shade::of(again.1)), ([360, 203], Shade::Blue));
        assert!(small(&cache, &walls.join("broken.png")).is_none());
        assert_eq!(Shade::of(Rgb::new(230, 120, 30)), Shade::Orange);
        assert_eq!(Shade::of(Rgb::new(90, 92, 91)), Shade::Grey);
    }
}
