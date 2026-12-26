//! Making metadata-free copies. Only the blocks that hold metadata are taken out, so the pixels stay as they are and
//! animations stay animations. What can not be done that way is rebuilt from its pixels as the Python app did (turned
//! the right way up first, JPEG at the chosen quality), and so are JPEGs when that is asked for.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader};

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

/// How clean copies are made (Settings, Metadata Stripper).
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub jpeg_quality: u8,
    /// A clean file has the date the original was last changed.
    pub keep_dates: bool,
    /// JPEGs lose their metadata without being encoded again.
    pub lossless: bool,
    pub keep_profile: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { jpeg_quality: 95, keep_dates: true, lossless: true, keep_profile: true }
    }
}

fn strip_image(src: &Path, dst: &Path, options: &Options) -> Result<(), Error> {
    let data = std::fs::read(src)?;
    let target = target_format(src);
    let source = image::guess_format(&data).ok();
    if target == ImageFormat::Gif && source == Some(ImageFormat::Gif) {
        let clean = container::gif_without_metadata(&data).ok_or(Error::Damaged)?;
        std::fs::write(dst, clean)?;
        return Ok(());
    }
    if target == ImageFormat::Jpeg && source == Some(ImageFormat::Jpeg) && options.lossless {
        let turned = read::exif_of(ImageFormat::Jpeg, &data).and_then(|e| read::orientation(&e));
        // one that is damaged may still have pixels to save, below
        if let Some(clean) = container::jpeg_without_metadata(&data, options.keep_profile, turned) {
            std::fs::write(dst, clean)?;
            return Ok(());
        }
    }
    if target == ImageFormat::WebP && source == Some(ImageFormat::WebP) {
        // an animation keeps its frames as they are, as in Python, which turns only still pictures
        let turned = read::exif_of(ImageFormat::WebP, &data)
            .and_then(|e| read::orientation(&e))
            .is_some_and(|o| o != 1);
        if !turned || read::webp_is_animated(&data) {
            let clean =
                container::webp_without_metadata(&data, options.keep_profile).ok_or(Error::Damaged)?;
            std::fs::write(dst, clean)?;
            return Ok(());
        }
    }
    if target == ImageFormat::Png && source == Some(ImageFormat::Png) {
        let turned = read::exif_of(ImageFormat::Png, &data)
            .and_then(|e| read::orientation(&e))
            .is_some_and(|o| o != 1);
        let animated = container::png_chunks(&data).iter().any(|(kind, _)| kind == b"acTL");
        if !turned || animated {
            let clean = container::png_without_metadata(&data, options.keep_profile).ok_or(Error::Damaged)?;
            std::fs::write(dst, clean)?;
            return Ok(());
        }
    }
    if source == Some(ImageFormat::Tiff) && container::tiff_pages(&data) > 1 {
        return Err(Error::Pages);
    }
    let mut decoder = ImageReader::new(Cursor::new(&data[..])).with_guessed_format()?.into_decoder()?;
    // Phone photos are usually stored sideways plus an EXIF "rotate me" tag. Bake the rotation into the
    // pixels first, or the stripped copy (no tag any more) shows up sideways.
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let profile = decoder.icc_profile().ok().flatten().filter(|_| options.keep_profile);
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    std::fs::write(dst, encode(picture, target, options.jpeg_quality, profile)?)?;
    Ok(())
}

/// The pixels alone in `format`, with the colour profile where the format takes one: the encoders write no EXIF, XMP or
/// comments.
fn encode(
    picture: DynamicImage,
    format: ImageFormat,
    jpeg_quality: u8,
    profile: Option<Vec<u8>>,
) -> Result<Vec<u8>, Error> {
    let mut out = Cursor::new(Vec::new());
    let alpha = picture.color().has_alpha();
    match format {
        ImageFormat::Jpeg => {
            let picture = match picture {
                DynamicImage::ImageLuma8(_) | DynamicImage::ImageRgb8(_) => picture,
                other => DynamicImage::ImageRgb8(other.to_rgb8()),
            };
            let mut encoder = JpegEncoder::new_with_quality(&mut out, jpeg_quality.clamp(1, 100));
            set_profile(&mut encoder, profile);
            picture.write_with_encoder(encoder)?;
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
            if format == ImageFormat::Png {
                let mut encoder = PngEncoder::new(&mut out);
                set_profile(&mut encoder, profile);
                picture.write_with_encoder(encoder)?;
            } else {
                picture.write_to(&mut out, format)?;
            }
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

fn set_profile(encoder: &mut impl ImageEncoder, profile: Option<Vec<u8>>) {
    if let Some(profile) = profile
        && let Err(e) = encoder.set_icc_profile(profile)
    {
        tracing::info!("the colour profile was left out: {e}");
    }
}

/// Makes a clean copy of `src` as `dst`. It is written under a hidden name first and gets its own only when it is
/// whole, so a full disk or a stopped ffmpeg never leaves half a file that looks like a finished one.
pub fn strip_one(src: &Path, dst: &Path, options: &Options) -> Result<(), Error> {
    let tmp = hidden_beside(dst);
    let made = (|| {
        if is_video(src) {
            video::strip_video(src, &tmp)?;
        } else {
            strip_image(src, &tmp, options)?;
        }
        let before = std::fs::metadata(src)?;
        let file = std::fs::File::options().write(true).open(&tmp)?;
        if options.keep_dates
            && let Ok(at) = before.modified()
            && let Err(e) = file.set_modified(at)
        {
            tracing::info!("could not keep the date of {}: {e}", src.display());
        }
        // on the disk before it may take the original's place
        file.sync_all()?;
        drop(file);
        // a private photo stays private
        std::fs::set_permissions(&tmp, before.permissions())?;
        std::fs::rename(&tmp, dst)?;
        Ok(())
    })();
    if made.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    made
}

/// Replaces a file in `folder` with its clean version. A link stays one: what it points at is cleaned where it is
/// when that is in the folder, and otherwise left alone, since nobody asked for files elsewhere to be changed.
fn strip_in_place(src: &Path, folder: &Path, options: &Options) -> Result<(), Error> {
    if !std::fs::symlink_metadata(src)?.is_symlink() {
        return strip_one(src, src, options);
    }
    let target = src.canonicalize()?;
    if !target.starts_with(folder.canonicalize()?) {
        return Err(Error::Link);
    }
    strip_one(&target, &target, options)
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

/// The hidden file a clean copy is written into first. It keeps the extension, which tells ffmpeg the format.
fn hidden_beside(dst: &Path) -> PathBuf {
    let stem = dst.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = dst.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    dst.with_file_name(format!(".{stem}.lumstrip{ext}"))
}

/// Strips every image and video in `folder`. Clean copies go to `out_root/<folder name>/<same sub-folders>`;
/// no `out_root` replaces the originals. Gives back the number done and one line per failure. `progress` hears how
/// many of how many are through, and stops the rest with `false`.
pub fn strip_folder(
    folder: &Path,
    out_root: Option<&Path>,
    options: &Options,
    progress: &mut dyn FnMut(usize, usize) -> bool,
) -> (usize, Vec<String>) {
    let files = media_in(folder);
    let mut done = 0;
    let mut errors = Vec::new();
    let target_root = out_root.map(|root| free_path(&root.join(folder.file_name().unwrap_or_default())));
    for (i, src) in files.iter().enumerate() {
        let result = match &target_root {
            None => strip_in_place(src, folder, options),
            Some(root) => {
                let dst = root.join(src.strip_prefix(folder).unwrap_or(src));
                match dst.parent().map(std::fs::create_dir_all).transpose() {
                    Ok(_) => strip_one(src, &free_path(&dst), options),
                    Err(e) => Err(e.into()),
                }
            }
        };
        match result {
            Ok(()) => done += 1,
            Err(e) => errors.push(format!("{}: {e}", file_name(src))),
        }
        if !progress(i + 1, files.len()) {
            break;
        }
    }
    (done, errors)
}

/// `--strip-metadata <files or folders>`: clean copies of each into `out_root`.
pub fn strip_paths(paths: &[PathBuf], out_root: &Path, options: &Options) -> (usize, Vec<String>) {
    let mut done = 0;
    let mut errors = Vec::new();
    if let Err(e) = std::fs::create_dir_all(out_root) {
        return (0, vec![format!("{}: {e}", out_root.display())]);
    }
    for path in paths {
        if path.is_dir() {
            let (d, e) = strip_folder(path, Some(out_root), options, &mut |_, _| true);
            done += d;
            errors.extend(e);
        } else if is_media(path) {
            match strip_one(path, &free_path(&out_root.join(file_name(path))), options) {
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
