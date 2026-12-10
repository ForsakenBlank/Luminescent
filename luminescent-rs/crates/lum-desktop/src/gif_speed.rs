//! GIF speed outside Luminescent: a copy of a GIF with every frame's delay divided by the speed, for wallpaper
//! programs that play GIFs as made (swww). Copies live in `~/.cache/luminescent/gif-speed` and are made once per
//! file, version of it and speed. Paused (speed 0) is the first frame only.

use std::fs;
use std::hash::{Hash, Hasher};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::{AnimationDecoder, Delay, Frame};

use crate::places::Places;

/// Browsers and most players treat delays under 20 ms as 100 ms, so a fast copy never goes below that.
const FASTEST_MS: u32 = 20;
/// A copy is never made of more frames than this (a very long GIF stays as it is).
const MAX_FRAMES: usize = 2000;

pub fn is_gif(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}

/// The speed asked for, cleaned: 1 when it is not a number, 0 to 4 otherwise.
pub fn clean(speed: f64) -> f64 {
    if speed.is_finite() { speed.clamp(0.0, 4.0) } else { 1.0 }
}

fn cache_name(source: &Path, speed: f64) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut h);
    if let Ok(m) = fs::metadata(source) {
        m.len().hash(&mut h);
        m.modified().ok().hash(&mut h);
    }
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let stem: String =
        stem.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
    format!("{stem}-{:016x}-{}.gif", h.finish(), (speed * 100.0).round() as i64)
}

/// The GIF to play for `source` at `speed`: `source` itself at 1x or when it is not a GIF, else a re-timed copy
/// (made now if there is none yet).
pub fn file_for(places: &Places, source: &Path, speed: f64) -> Result<PathBuf, String> {
    let speed = clean(speed);
    if (speed - 1.0).abs() < 1e-6 || !is_gif(source) {
        return Ok(source.to_path_buf());
    }
    let dir = places.cache.join("luminescent").join("gif-speed");
    let out = dir.join(cache_name(source, speed));
    if out.is_file() {
        return Ok(out);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = out.with_extension("lum-new");
    retime(source, &tmp, speed).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn retime(source: &Path, to: &Path, speed: f64) -> Result<(), String> {
    let file = fs::File::open(source).map_err(|e| e.to_string())?;
    let decoder = GifDecoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let mut frames = Vec::new();
    for frame in decoder.into_frames().take(MAX_FRAMES) {
        let frame = frame.map_err(|e| e.to_string())?;
        let (num, den) = frame.delay().numer_denom_ms();
        let ms = if den == 0 { 100.0 } else { num as f64 / den as f64 };
        let new_ms = if speed > 0.0 { ((ms / speed).round() as u32).max(FASTEST_MS) } else { 1000 };
        let (left, top) = (frame.left(), frame.top());
        frames.push(Frame::from_parts(frame.into_buffer(), left, top, Delay::from_numer_denom_ms(new_ms, 1)));
        if speed == 0.0 {
            break;
        }
    }
    if frames.is_empty() {
        return Err(format!("{} has no pictures", source.display()));
    }
    let out = fs::File::create(to).map_err(|e| e.to_string())?;
    let mut encoder = GifEncoder::new_with_speed(std::io::BufWriter::new(out), 10);
    encoder.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;
    encoder.encode_frames(frames).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    fn gif(path: &Path, delays: &[u32]) {
        let out = fs::File::create(path).expect("a file");
        let mut enc = GifEncoder::new(out);
        let frames = delays.iter().enumerate().map(|(i, d)| {
            let img = RgbaImage::from_pixel(4, 4, image::Rgba([i as u8 * 60, 0, 0, 255]));
            Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(*d, 1))
        });
        enc.encode_frames(frames).expect("encoded");
    }

    fn delays(path: &Path) -> Vec<u32> {
        let d = GifDecoder::new(BufReader::new(fs::File::open(path).expect("open"))).expect("a gif");
        d.into_frames()
            .map(|f| {
                let (n, d) = f.expect("a frame").delay().numer_denom_ms();
                n / d.max(1)
            })
            .collect()
    }

    #[test]
    fn a_copy_plays_at_the_speed_asked_for() {
        let root = tempfile::tempdir().expect("a temp folder");
        let places = Places::under(root.path(), root.path().join("data"));
        let src = root.path().join("loop.gif");
        gif(&src, &[200, 400, 80]);
        assert_eq!(file_for(&places, &src, 1.0).expect("as made"), src);
        let fast = file_for(&places, &src, 2.0).expect("a copy");
        assert!(fast.starts_with(places.cache.join("luminescent").join("gif-speed")));
        assert_eq!(delays(&fast), vec![100, 200, 40]);
        assert_eq!(file_for(&places, &src, 2.0).expect("the same copy"), fast);
        assert_eq!(delays(&file_for(&places, &src, 4.0).expect("faster")), vec![50, 100, 20]);
        assert_eq!(delays(&file_for(&places, &src, 0.0).expect("paused")).len(), 1);
        let png = root.path().join("still.png");
        assert_eq!(file_for(&places, &png, 2.0).expect("not a gif"), png);
    }
}
