//! Metadata Stripper: shows and removes EXIF and other metadata from pictures and videos, like
//! `modules/metadata.py`. Pictures are read and cleaned here; videos go through `ffprobe` and `ffmpeg` when
//! they are on PATH. A whole folder can be cleaned at once, into copies or in place.

use std::collections::BTreeMap;
use std::path::Path;

pub mod container;
pub mod personal;
mod pyfmt;
pub mod read;
pub mod strip;
pub mod video;

pub use strip::{Options, free_path, media_in, strip_folder, strip_one, strip_paths, summary};

/// Key to value, sorted by key as the Python app sorted them for the table. `_error` holds what went wrong.
pub type Table = BTreeMap<String, String>;

pub const IMAGES: [&str; 8] = [".jpg", ".jpeg", ".png", ".gif", ".webp", ".bmp", ".tiff", ".tif"];
pub const VIDEOS: [&str; 7] = [".mp4", ".mov", ".avi", ".mkv", ".webm", ".flv", ".wmv"];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Image(#[from] image::ImageError),
    #[error("the file is damaged")]
    Damaged,
    #[error("it has several pages and only the first would be left, so it was left alone")]
    Pages,
    #[error("a link to a file outside the folder, left alone")]
    Link,
    #[error("{0}")]
    Tool(String),
}

/// The extension in lower case with its dot, as Python's `Path.suffix.lower()`.
pub fn extension(path: &Path) -> String {
    path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default()
}

pub fn is_video(path: &Path) -> bool {
    VIDEOS.contains(&extension(path).as_str())
}

pub fn is_media(path: &Path) -> bool {
    let ext = extension(path);
    IMAGES.contains(&ext.as_str()) || VIDEOS.contains(&ext.as_str())
}

/// The metadata table of a picture or a video (this runs ffprobe for videos, so keep it off the UI thread).
pub fn table(path: &Path) -> Table {
    if is_video(path) { video::video_table(path) } else { read::image_table(path) }
}

/// The table as text, one `key: value` a line.
pub fn as_text(table: &Table) -> String {
    table.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n")
}

/// The number of real fields (not the error).
pub fn field_count(table: &Table) -> usize {
    table.keys().filter(|k| !k.starts_with('_')).count()
}
