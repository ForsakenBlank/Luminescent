//! Thumbnails for picture and video cards, made off the UI thread. A picture is decoded with the `image` crate
//! (turned the right way up by its EXIF tag) and shrunk to fit 720 x 520; a video's first frame comes from
//! `ffmpeg` when it is installed.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

use egui::{ColorImage, Context, TextureHandle, TextureOptions, Vec2};
use image::imageops::FilterType;

const FIT: (u32, u32) = (720, 520);

/// What the worker made for one file: `None` when it could not be read.
pub struct Made {
    pub path: PathBuf,
    pub modified: Option<SystemTime>,
    pub image: Option<ColorImage>,
}

fn to_colour_image(image: image::DynamicImage) -> ColorImage {
    let image = if image.width() > FIT.0 || image.height() > FIT.1 {
        image.resize(FIT.0, FIT.1, FilterType::Triangle)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
}

/// A picture turned the right way up, as its EXIF tag says.
pub fn upright(path: &Path) -> Option<image::DynamicImage> {
    let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = image::ImageDecoder::orientation(&mut decoder).ok();
    let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Some(image)
}

fn picture(path: &Path) -> Option<ColorImage> {
    upright(path).map(to_colour_image)
}

fn video(path: &Path) -> Option<ColorImage> {
    let png = lum_platform::frame::video_frame(path)?;
    Some(to_colour_image(image::load_from_memory(&png).ok()?))
}

type Deliver = Arc<dyn Fn(Made) + Send + Sync>;

struct Job {
    path: PathBuf,
    video: bool,
    deliver: Deliver,
}

/// What is still to do, for the one thread that makes them all.
#[derive(Default)]
struct Queue {
    jobs: Mutex<(VecDeque<Job>, bool)>,
    news: Condvar,
}

impl std::fmt::Debug for Queue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Queue")
    }
}

/// More than this waiting are from folders long left.
const LONGEST: usize = 300;

impl Queue {
    fn lock(&self) -> std::sync::MutexGuard<'_, (VecDeque<Job>, bool)> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What is on view goes first. Gives back the ones that are let go for it.
    fn add(&self, jobs: Vec<Job>) -> Vec<PathBuf> {
        let mut queue = self.lock();
        for job in jobs.into_iter().rev() {
            queue.0.push_front(job);
        }
        let keep = queue.0.len().min(LONGEST);
        let gone = queue.0.split_off(keep).into_iter().map(|job| job.path).collect();
        self.news.notify_one();
        gone
    }

    fn close(&self) {
        let mut queue = self.lock();
        queue.0.clear();
        queue.1 = true;
        self.news.notify_one();
    }

    fn work(&self) {
        loop {
            let job = {
                let mut queue = self.lock();
                loop {
                    if queue.1 {
                        return;
                    }
                    if let Some(job) = queue.0.pop_front() {
                        break job;
                    }
                    queue = self.news.wait(queue).unwrap_or_else(|e| e.into_inner());
                }
            };
            let modified = std::fs::metadata(&job.path).and_then(|m| m.modified()).ok();
            let image = if job.video { video(&job.path) } else { picture(&job.path) };
            if image.is_none() {
                tracing::debug!("no thumbnail for {}", job.path.display());
            }
            (job.deliver)(Made { path: job.path, modified, image });
        }
    }
}

pub struct Thumb {
    pub modified: Option<SystemTime>,
    pub texture: TextureHandle,
    pub size: Vec2,
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Thumb").field("size", &self.size).finish_non_exhaustive()
    }
}

/// The thumbnails made so far (the pop-up and the page share them), and the ones being made.
#[derive(Debug, Default)]
pub struct Thumbs {
    made: HashMap<PathBuf, Thumb>,
    /// Asked for and not back yet.
    asked: HashSet<PathBuf>,
    /// Tried and failed, as the file was then: a video without ffmpeg was tried again for ever.
    failed: HashMap<PathBuf, Option<SystemTime>>,
    /// The thread that makes them, once there was something to make.
    queue: Option<Arc<Queue>>,
}

impl Thumbs {
    pub fn get(&self, path: &Path) -> Option<&Thumb> {
        self.made.get(path)
    }

    /// Whether this file still needs a thumbnail (none yet, or it changed since).
    pub fn wants(&self, path: &Path, modified: Option<SystemTime>) -> bool {
        !self.asked.contains(path)
            && self.made.get(path).is_none_or(|t| t.modified != modified)
            && self.failed.get(path).is_none_or(|at| *at != modified)
    }

    /// Makes thumbnails for the `jobs` that are still wanted, before what was asked for earlier.
    pub fn ask(
        &mut self,
        jobs: Vec<(PathBuf, bool, Option<SystemTime>)>,
        deliver: impl Fn(Made) + Send + Sync + 'static,
    ) {
        let deliver: Deliver = Arc::new(deliver);
        let jobs: Vec<Job> = jobs
            .into_iter()
            .filter(|(path, _, modified)| self.wants(path, *modified))
            .map(|(path, video, _)| Job { path, video, deliver: deliver.clone() })
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.asked.extend(jobs.iter().map(|job| job.path.clone()));
        let queue = self.queue.get_or_insert_with(|| {
            let queue = Arc::new(Queue::default());
            let theirs = queue.clone();
            let spawned = std::thread::Builder::new().name("thumbnails".into()).spawn(move || theirs.work());
            if let Err(e) = spawned {
                tracing::warn!("could not start the thumbnail thread: {e}");
            }
            queue
        });
        for path in queue.add(jobs) {
            self.asked.remove(&path);
        }
    }

    pub fn arrived(&mut self, ctx: &Context, made: Made) {
        self.asked.remove(&made.path);
        let Some(image) = made.image else {
            self.failed.insert(made.path, made.modified);
            return;
        };
        let size = Vec2::new(image.size[0] as f32, image.size[1] as f32);
        let texture =
            ctx.load_texture(format!("snippet {}", made.path.display()), image, TextureOptions::LINEAR);
        self.made.insert(made.path, Thumb { modified: made.modified, texture, size });
    }

    pub fn clear(&mut self) {
        if let Some(queue) = self.queue.take() {
            queue.close();
        }
        self.made.clear();
        self.asked.clear();
        self.failed.clear();
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(path: &Path, w: u32, h: u32) {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255]));
        img.save(path).expect("the picture is saved");
    }

    #[test]
    fn a_big_picture_is_shrunk_to_fit_and_keeps_its_shape() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let path = dir.path().join("big.png");
        write_png(&path, 1440, 520);
        let image = picture(&path).expect("decoded");
        assert_eq!(image.size, [720, 260]);
    }

    #[test]
    fn a_small_picture_is_left_alone() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let path = dir.path().join("small.png");
        write_png(&path, 40, 30);
        assert_eq!(picture(&path).expect("decoded").size, [40, 30]);
    }

    #[test]
    fn a_file_that_is_not_a_picture_gives_nothing() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let path = dir.path().join("liar.png");
        std::fs::write(&path, b"not a picture").expect("written");
        assert!(picture(&path).is_none());
    }

    #[test]
    fn each_file_is_made_once_and_a_bad_one_is_not_tried_again() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let (a, b) = (dir.path().join("a.png"), dir.path().join("b.png"));
        write_png(&a, 8, 8);
        std::fs::write(&b, b"bad").expect("written");
        let time = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let jobs = || vec![(a.clone(), false, time(&a)), (b.clone(), false, time(&b))];
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = Context::default();
        let mut thumbs = Thumbs::default();
        // every frame asks again while the mouse moves
        for _ in 0..20 {
            let tx = tx.clone();
            thumbs.ask(jobs(), move |m| {
                let _ = tx.send(m);
            });
        }
        let wait = std::time::Duration::from_secs(5);
        for (path, good) in [(&a, true), (&b, false)] {
            let made = rx.recv_timeout(wait).expect("it arrives");
            assert_eq!((&made.path, made.image.is_some()), (path, good));
            thumbs.arrived(&ctx, made);
        }
        assert!(thumbs.get(&a).is_some());
        assert!(jobs().iter().all(|(p, _, m)| !thumbs.wants(p, *m)));
        assert!(rx.recv_timeout(std::time::Duration::from_millis(50)).is_err(), "nothing was made twice");
        assert!(thumbs.wants(&b, None), "a changed file is tried again");
    }
}
