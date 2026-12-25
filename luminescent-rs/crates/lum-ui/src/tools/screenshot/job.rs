//! What happens to a screenshot once it is chosen: put together, copied, saved and kept, all on a worker thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lum_screen::shot::{self, Cover};
use lum_screen::{Frame, IRect};

use crate::tools::frozen::Shot;

/// A part of the picture that is blurred or pixelated, in the screen's real pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hidden {
    pub area: IRect,
    pub how: Cover,
    pub strength: i32,
}

impl Hidden {
    /// The covered part by itself.
    pub fn picture(&self, frame: &Frame) -> Frame {
        let mut part = frame.crop(self.area);
        let whole = IRect::new(0, 0, part.width as i32, part.height as i32);
        shot::cover(&mut part, whole, self.how, self.strength);
        part
    }
}

/// Everything the finished picture is made of.
#[derive(Debug, Clone)]
pub struct Parts {
    pub shots: Arc<Vec<Shot>>,
    pub screen: usize,
    /// In real pixels.
    pub area: IRect,
    /// How round its corners are, in real pixels; 0 keeps them.
    pub round: f32,
    pub hidden: Vec<Hidden>,
    /// The drawing over the whole screen, premultiplied, and how wide it is.
    pub drawing: Option<(Vec<u8>, u32)>,
}

impl Parts {
    pub fn build(&self) -> Frame {
        let Some(shot) = self.shots.get(self.screen) else {
            return Frame { width: 0, height: 0, rgba: Vec::new() };
        };
        let mut out = shot.frame.crop(self.area);
        for hidden in &self.hidden {
            let (x, y) = (hidden.area.x.max(0) - self.area.x, hidden.area.y.max(0) - self.area.y);
            out.paste(&hidden.picture(&shot.frame), x, y);
        }
        if let Some((drawing, width)) = &self.drawing {
            shot::draw_over(&mut out, drawing, *width, self.area);
        }
        shot::round_corners(&mut out, self.round);
        out
    }
}

/// Where a finished picture goes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct To {
    pub clipboard: bool,
    pub file: Option<Name>,
    /// The folder of the last ones and how many stay there.
    pub history: Option<(PathBuf, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Name {
    /// This very file (Save as).
    Exact(PathBuf),
    /// A folder and the pattern of the name in it.
    Pattern(PathBuf, String),
}

/// Copies and saves `picture`; what to tell about it, and whether all of it worked.
pub fn put_away(picture: &Frame, to: &To) -> (String, bool) {
    let size = format!("{} x {}", picture.width, picture.height);
    let (mut said, mut fine) = (Vec::new(), true);
    if to.clipboard {
        let clip = lum_platform::clipboard::Picture {
            width: picture.width as usize,
            height: picture.height as usize,
            rgba: picture.rgba.clone(),
        };
        match lum_platform::clipboard::set_picture(&clip) {
            Ok(()) => said.push(format!("{size}, copied.")),
            Err(e) => {
                fine = false;
                said.push(format!("Could not copy it: {e}"));
            }
        }
    }
    if to.file.is_some() || to.history.is_some() {
        match picture.png() {
            Ok(png) => {
                if let Some(name) = &to.file {
                    match save(&png, name) {
                        Ok(path) => said.push(format!("Saved as {}", lum_core::paths::display(&path))),
                        Err(e) => {
                            fine = false;
                            said.push(format!("Could not save it: {e}"));
                        }
                    }
                }
                if let Some((folder, most)) = &to.history
                    && let Err(e) = keep(&png, folder, *most)
                {
                    tracing::warn!("could not keep the screenshot: {e}");
                }
            }
            Err(e) => {
                fine = false;
                said.push(format!("Could not make a PNG of it: {e}"));
            }
        }
    }
    (said.join("\n"), fine)
}

fn save(png: &[u8], name: &Name) -> Result<PathBuf, String> {
    let path = match name {
        Name::Exact(path) if path.extension().is_none() => path.with_extension("png"),
        Name::Exact(path) => path.clone(),
        Name::Pattern(folder, pattern) => {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            shot::free_path(folder, &shot::file_name(pattern, jiff::ZonedDateTime::now().datetime()))
        }
    };
    // first under another name: a disk that fills up leaves no half picture behind
    let part = path.with_extension("png.part");
    let written = std::fs::write(&part, png).and_then(|()| std::fs::rename(&part, &path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{}: {e}", path.display()));
    }
    Ok(path)
}

fn keep(png: &[u8], folder: &Path, most: usize) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let now = jiff::Timestamp::now().as_millisecond();
    std::fs::write(folder.join(format!("{now}.png")), png)?;
    prune(folder, most);
    Ok(())
}

/// The screenshots kept in `folder`, the newest first.
pub fn kept(folder: &Path) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut out: Vec<(i64, PathBuf)> = dir
        .flatten()
        .map(|e| e.path())
        // only files named by us: anything else in there is not ours to list or to delete
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.parse().ok()?, p)))
        .collect();
    out.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    out.into_iter().map(|(_, p)| p).collect()
}

/// Deletes all but the newest `most`.
pub fn prune(folder: &Path, most: usize) {
    for old in kept(folder).into_iter().skip(most) {
        if let Err(e) = std::fs::remove_file(&old) {
            tracing::warn!("could not delete {}: {e}", old.display());
        }
    }
}

/// When a kept screenshot was taken, from its name.
pub fn taken(path: &Path) -> Option<jiff::ZonedDateTime> {
    let ms: i64 = path.file_stem()?.to_str()?.parse().ok()?;
    Some(jiff::Timestamp::from_millisecond(ms).ok()?.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

/// A picture from a file (a kept screenshot).
pub fn read(path: &Path) -> Result<Frame, String> {
    image::open(path).map(|i| Frame::from_image(i.to_rgba8())).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::Screen;
    use egui::{Rect, pos2, vec2};
    use lum_theme::colour::Rgb;

    fn parts(area: IRect) -> Parts {
        let screen = Screen::new("A", Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 30.0)));
        let m = screen.monitor();
        let frame = lum_platform::capture::Fake::frame(0, &m);
        Parts {
            shots: Arc::new(vec![Shot { screen, frame }]),
            screen: 0,
            area,
            round: 0.0,
            hidden: Vec::new(),
            drawing: None,
        }
    }

    #[test]
    fn the_picture_is_exactly_that_part_of_the_screen() {
        let mut p = parts(IRect::new(5, 6, 20, 10));
        let whole = p.shots[0].frame.clone();
        let out = p.build();
        assert_eq!((out.width, out.height), (20, 10));
        assert_eq!(out.get(3, 2), whole.get(8, 8));
        // a covered part that sticks out of it, and a drawing on top
        p.hidden = vec![Hidden { area: IRect::new(0, 0, 10, 10), how: Cover::Pixelate, strength: 10 }];
        let mut drawing = vec![0u8; 40 * 30 * 4];
        drawing[(8 * 40 + 20) * 4..][..4].copy_from_slice(&[255, 0, 0, 255]);
        p.drawing = Some((drawing, 40));
        let out = p.build();
        assert_eq!(out.get(0, 0), out.get(4, 3), "one square");
        assert_eq!(out.get(15, 2), Some(Rgb::new(255, 0, 0)));
        assert_eq!(out.get(12, 8), whole.get(17, 14));
    }

    #[test]
    fn saving_keeps_the_newest_and_says_what_went_wrong() {
        let dir = tempfile::tempdir().expect("a folder");
        let folder = dir.path().join("kept");
        let picture = Frame::filled(4, 3, Rgb::new(1, 2, 3));
        for _ in 0..4 {
            let to = To { history: Some((folder.clone(), 2)), ..To::default() };
            assert!(put_away(&picture, &to).1);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert_eq!(kept(&folder).len(), 2);
        assert_eq!(read(&kept(&folder)[0]).expect("a picture"), picture);
        assert!(taken(&kept(&folder)[0]).is_some());
        std::fs::write(folder.join("holiday.png"), "x").expect("written");
        prune(&folder, 0);
        assert!(kept(&folder).is_empty() && folder.join("holiday.png").exists());

        let to = |name| To { file: Some(name), ..To::default() };
        let (said, fine) = put_away(&picture, &to(Name::Pattern(dir.path().join("a/b"), "shot".into())));
        assert!(fine && said.contains("shot.png"), "{said}");
        std::fs::write(dir.path().join("file"), "x").expect("written");
        let (said, fine) = put_away(&picture, &to(Name::Pattern(dir.path().join("file/b"), "shot".into())));
        assert!(!fine && said.starts_with("Could not save it"), "{said}");
    }
}
