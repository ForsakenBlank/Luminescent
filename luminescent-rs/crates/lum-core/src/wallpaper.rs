//! Which files can be a wallpaper, and picking the next one from a folder (`core/wallpaper.py`). The backends
//! that put a wallpaper on the desktop are in `lum-desktop`; the Set wallpaper node needs only this part.

use std::path::{Path, PathBuf};

pub const IMAGE_EXT: [&str; 6] = ["jpg", "jpeg", "png", "bmp", "webp", "gif"];
pub const VIDEO_EXT: [&str; 4] = ["mp4", "webm", "mkv", "mov"];

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// A picture Linux wallpaper programs take (a GIF too: swww plays it).
pub fn is_image(path: &Path) -> bool {
    IMAGE_EXT.contains(&extension(path).as_str())
}

pub fn is_video(path: &Path) -> bool {
    VIDEO_EXT.contains(&extension(path).as_str())
}

/// A wallpaper from a folder: "random" (never the same one twice in a row) or anything else for "next" (in name
/// order). `last` is the file name picked the time before and becomes the one picked now. Videos only count
/// where programs can play them (not on Windows).
pub fn pick_from_folder(folder: &Path, how: &str, last: &mut String) -> Option<PathBuf> {
    let mut files: Vec<String> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_image(Path::new(n)) || (!cfg!(windows) && is_video(Path::new(n))))
        .collect();
    files.sort_by_key(|f| f.to_lowercase());
    if files.is_empty() {
        return None;
    }
    let choice = if how == "random" {
        let others: Vec<&String> = files.iter().filter(|f| **f != *last).collect();
        let pool = if others.is_empty() { files.iter().collect() } else { others };
        pool[fastrand::usize(..pool.len())].clone()
    } else {
        match files.iter().position(|f| f == last) {
            Some(i) => files[(i + 1) % files.len()].clone(),
            None => files[0].clone(),
        }
    };
    last.clone_from(&choice);
    Some(folder.join(choice))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("a temp folder");
        for n in ["b.PNG", "a.jpg", "notes.txt", "c.mp4"] {
            std::fs::write(dir.path().join(n), "x").expect("write");
        }
        dir
    }

    #[test]
    fn next_goes_round_in_name_order() {
        let dir = folder();
        let path = dir.path().to_path_buf();
        let mut last = String::new();
        let names: Vec<String> = (0..4)
            .map(|_| {
                let p = pick_from_folder(&path, "next", &mut last).expect("a file");
                p.file_name().expect("name").to_string_lossy().into_owned()
            })
            .collect();
        // Windows has no program here that plays a video wallpaper, so the video is not one of the choices there
        let want: &[&str] = if cfg!(windows) {
            &["a.jpg", "b.PNG", "a.jpg", "b.PNG"]
        } else {
            &["a.jpg", "b.PNG", "c.mp4", "a.jpg"]
        };
        assert_eq!(names, want);
    }

    #[test]
    fn random_never_repeats_and_empty_folders_give_nothing() {
        let dir = folder();
        let path = dir.path().to_path_buf();
        let mut last = "a.jpg".to_owned();
        for _ in 0..20 {
            let before = last.clone();
            pick_from_folder(&path, "random", &mut last).expect("a file");
            assert_ne!(before, last);
        }
        let empty = tempfile::tempdir().expect("a temp folder");
        assert!(pick_from_folder(empty.path(), "next", &mut last).is_none());
    }
}
