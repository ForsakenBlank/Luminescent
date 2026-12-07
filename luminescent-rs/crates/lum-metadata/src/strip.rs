//! Making metadata-free copies. Pictures are rebuilt from their pixels as the Python app did (turned the right
//! way up first, JPEG at the chosen quality); GIFs and WebPs that need no turning keep their frames and only
//! lose the blocks that hold metadata, so animations stay animations without being encoded again.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};

use crate::{Error, container, extension, is_media, is_video, read, video};

/// What a copy is saved as, by the source's extension (PNG for anything else), as in Python's `_FMT`.
fn target_format(src: &Path) -> ImageFormat {
    match extension(src).as_str() {
        ".jpg" | ".jpeg" => ImageFormat::Jpeg,
        ".gif" => ImageFormat::Gif,
        ".webp" => ImageFormat::WebP,
        ".bmp" => ImageFormat::Bmp,
        ".tiff" | ".tif" => ImageFormat::Tiff,
        _ => ImageFormat::Png,
    }
}

pub fn strip_image(src: &Path, dst: &Path, jpeg_quality: u8) -> Result<(), Error> {
    let data = std::fs::read(src)?;
    let target = target_format(src);
    let source = image::guess_format(&data).ok();
    if target == ImageFormat::Gif && source == Some(ImageFormat::Gif) {
        let clean = container::gif_without_metadata(&data).ok_or(Error::Damaged)?;
        std::fs::write(dst, clean)?;
        return Ok(());
    }
    if target == ImageFormat::WebP && source == Some(ImageFormat::WebP) {
        // an animation keeps its frames as they are, as in Python, which turns only still pictures
        let turned = read::exif_of(ImageFormat::WebP, &data)
            .and_then(|e| read::orientation(&e))
            .is_some_and(|o| o != 1);
        if !turned || read::webp_is_animated(&data) {
            let clean = container::webp_without_metadata(&data).ok_or(Error::Damaged)?;
            std::fs::write(dst, clean)?;
            return Ok(());
        }
    }
    let mut decoder = ImageReader::new(Cursor::new(&data[..])).with_guessed_format()?.into_decoder()?;
    // Phone photos are usually stored sideways plus an EXIF "rotate me" tag. Bake the rotation into the
    // pixels first, or the stripped copy (no tag any more) shows up sideways.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    std::fs::write(dst, encode(picture, target, jpeg_quality)?)?;
    Ok(())
}

/// The pixels alone in `format`: the encoders write no EXIF, ICC, XMP or comments.
fn encode(picture: DynamicImage, format: ImageFormat, jpeg_quality: u8) -> Result<Vec<u8>, Error> {
    let mut out = Cursor::new(Vec::new());
    let alpha = picture.color().has_alpha();
    match format {
        ImageFormat::Jpeg => {
            let picture = match picture {
                DynamicImage::ImageLuma8(_) | DynamicImage::ImageRgb8(_) => picture,
                other => DynamicImage::ImageRgb8(other.to_rgb8()),
            };
            picture
                .write_with_encoder(JpegEncoder::new_with_quality(&mut out, jpeg_quality.clamp(1, 100)))?;
        }
        ImageFormat::Png | ImageFormat::Tiff => {
            let picture = match picture {
                DynamicImage::ImageRgb32F(_)
                | DynamicImage::ImageRgba32F(_)
                | DynamicImage::ImageLumaA16(_) => DynamicImage::ImageRgba16(picture.to_rgba16()),
                DynamicImage::ImageLumaA8(_) if format == ImageFormat::Tiff => {
                    DynamicImage::ImageRgba8(picture.to_rgba8())
                }
                other => other,
            };
            picture.write_to(&mut out, format)?;
        }
        _ => {
            let picture = if alpha {
                DynamicImage::ImageRgba8(picture.to_rgba8())
            } else {
                DynamicImage::ImageRgb8(picture.to_rgb8())
            };
            picture.write_to(&mut out, format)?;
        }
    }
    Ok(out.into_inner())
}

pub fn strip_one(src: &Path, dst: &Path, jpeg_quality: u8) -> Result<(), Error> {
    if is_video(src) { video::strip_video(src, dst) } else { strip_image(src, dst, jpeg_quality) }
}

/// Every image and video under `folder` (sub-folders too), hidden ones left out, in the order Python's
/// `os.walk` gives them: a folder's own files first, then its sub-folders, all sorted by name.
pub fn media_in(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    walk(folder, &mut out);
    out
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let is_link = entry.file_type().is_ok_and(|t| t.is_symlink());
        let Ok(meta) = std::fs::metadata(entry.path()) else {
            continue;
        };
        if meta.is_dir() {
            // os.walk lists a link to a folder but does not go into it
            if !is_link {
                dirs.push((name, entry.path()));
            }
        } else if is_media(&entry.path()) {
            files.push((name, entry.path()));
        }
    }
    files.sort();
    dirs.sort();
    out.extend(files.into_iter().map(|(_, p)| p));
    for (_, sub) in dirs {
        walk(&sub, out);
    }
}

/// `dst`, or `name_1.ext`, `name_2.ext`… when it is taken.
pub fn free_path(dst: &Path) -> PathBuf {
    let stem = dst.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = dst.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut candidate = dst.to_path_buf();
    let mut i = 1;
    while candidate.exists() {
        candidate = dst.with_file_name(format!("{stem}_{i}{ext}"));
        i += 1;
    }
    candidate
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The hidden file a picture is cleaned into before it replaces the original.
fn replacement_for(src: &Path) -> PathBuf {
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    src.with_file_name(format!(".{stem}.lumstrip{ext}"))
}

/// Strips every image and video in `folder`. Clean copies go to `out_root/<folder name>/<same sub-folders>`;
/// no `out_root` replaces the originals. Gives back the number done and one line per failure.
pub fn strip_folder(
    folder: &Path,
    out_root: Option<&Path>,
    jpeg_quality: u8,
    progress: &mut dyn FnMut(usize, usize),
) -> (usize, Vec<String>) {
    let files = media_in(folder);
    let mut done = 0;
    let mut errors = Vec::new();
    let target_root = out_root.map(|root| free_path(&root.join(folder.file_name().unwrap_or_default())));
    for (i, src) in files.iter().enumerate() {
        let result = match &target_root {
            None => {
                let tmp = replacement_for(src);
                strip_one(src, &tmp, jpeg_quality).and_then(|()| Ok(std::fs::rename(&tmp, src)?))
            }
            Some(root) => {
                let dst = root.join(src.strip_prefix(folder).unwrap_or(src));
                match dst.parent().map(std::fs::create_dir_all).transpose() {
                    Ok(_) => strip_one(src, &free_path(&dst), jpeg_quality),
                    Err(e) => Err(e.into()),
                }
            }
        };
        match result {
            Ok(()) => done += 1,
            Err(e) => {
                errors.push(format!("{}: {e}", file_name(src)));
                let _ = std::fs::remove_file(replacement_for(src));
            }
        }
        progress(i + 1, files.len());
    }
    (done, errors)
}

/// `--strip-metadata <files or folders>`: clean copies of each into `out_root`.
pub fn strip_paths(paths: &[PathBuf], out_root: &Path, jpeg_quality: u8) -> (usize, Vec<String>) {
    let mut done = 0;
    let mut errors = Vec::new();
    if let Err(e) = std::fs::create_dir_all(out_root) {
        return (0, vec![format!("{}: {e}", out_root.display())]);
    }
    for path in paths {
        if path.is_dir() {
            let (d, e) = strip_folder(path, Some(out_root), jpeg_quality, &mut |_, _| {});
            done += d;
            errors.extend(e);
        } else if is_media(path) {
            match strip_one(path, &free_path(&out_root.join(file_name(path))), jpeg_quality) {
                Ok(()) => done += 1,
                Err(e) => errors.push(format!("{}: {e}", file_name(path))),
            }
        } else {
            errors.push(format!("{}: not an image or video", file_name(path)));
        }
    }
    (done, errors)
}

/// What the command line says (and shows as a notification) when it is done.
pub fn summary(done: usize, errors: &[String], out_root: &Path) -> String {
    let mut text =
        format!("{done} file{} cleaned into {}", if done == 1 { "" } else { "s" }, out_root.display());
    if !errors.is_empty() {
        let first: Vec<&str> = errors.iter().take(3).map(String::as_str).collect();
        text.push_str(&format!("\n{} failed: {}", errors.len(), first.join("; ")));
    }
    text
}
