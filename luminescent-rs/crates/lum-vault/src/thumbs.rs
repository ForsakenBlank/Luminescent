//! Thumbnails for the vault window: pictures decrypted in memory, turned the right way up and cut to a small
//! square. Nothing is written to disk.

use std::io::Cursor;

use zeroize::Zeroizing;

use image::{DynamicImage, ImageDecoder, ImageReader, imageops::FilterType};

/// The square's side in pixels: twice the card's 40 px icon, for sharp edges on high-DPI screens.
pub const SIDE: u32 = 80;

/// Pictures the window asks thumbnails for, by extension (lower case, with the dot).
pub const PICTURES: [&str; 6] = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"];

#[derive(Debug, Clone, PartialEq)]
pub struct Thumb {
    pub side: u32,
    /// Unpremultiplied RGBA, `side * side * 4` bytes.
    pub rgba: Vec<u8>,
}

/// A file opened for looking at, in memory.
#[derive(PartialEq)]
pub enum Look {
    /// Unpremultiplied RGBA, the right way up and no larger than [`LARGEST`].
    Picture { size: [usize; 2], rgba: Vec<u8> },
    /// The start of a text, and whether that is all of it.
    Text(Zeroizing<String>, bool),
    /// Neither.
    Other,
}

impl std::fmt::Debug for Look {
    /// Never what is in the file: this ends up in logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Look::Picture { .. } => "Picture",
            Look::Text(..) => "Text",
            Look::Other => "Other",
        })
    }
}

/// The longest side of a picture in the window; more is not seen there.
const LARGEST: u32 = 2048;
/// The most of a text that is shown.
const TEXT: usize = 200_000;

pub fn look(bytes: Zeroizing<Vec<u8>>) -> Look {
    if let Some(image) = upright(&bytes) {
        let image = if image.width().max(image.height()) > LARGEST {
            image.resize(LARGEST, LARGEST, FilterType::Triangle)
        } else {
            image
        };
        let image = image.into_rgba8();
        let size = [image.width() as usize, image.height() as usize];
        return Look::Picture { size, rgba: image.into_raw() };
    }
    let start = &bytes[..bytes.len().min(TEXT)];
    let text = match std::str::from_utf8(start) {
        Ok(text) => text,
        // only the cut may be in the middle of a letter
        Err(e) if bytes.len() > TEXT && e.error_len().is_none() => {
            std::str::from_utf8(&start[..e.valid_up_to()]).unwrap_or_default()
        }
        Err(_) => return Look::Other,
    };
    if text.contains('\0') {
        return Look::Other;
    }
    Look::Text(Zeroizing::new(text.to_owned()), bytes.len() <= TEXT)
}

fn upright(bytes: &[u8]) -> Option<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
    Some(image)
}

pub fn make(bytes: &[u8]) -> Option<Thumb> {
    let image = upright(bytes)?;
    let square = image.resize_to_fill(SIDE, SIDE, FilterType::Triangle).into_rgba8();
    Some(Thumb { side: square.width(), rgba: square.into_raw() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_becomes_a_square_and_rubbish_does_not() {
        let mut png = Vec::new();
        let picture = image::RgbaImage::from_pixel(300, 120, image::Rgba([200, 10, 10, 255]));
        DynamicImage::ImageRgba8(picture)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encoded");
        let thumb = make(&png).expect("a thumbnail");
        assert_eq!(thumb.side, SIDE);
        assert_eq!(thumb.rgba.len(), (SIDE * SIDE * 4) as usize);
        assert_eq!(&thumb.rgba[..4], &[200, 10, 10, 255]);
        assert!(make(b"not a picture").is_none());
        let looked = |bytes: &[u8]| look(Zeroizing::new(bytes.to_vec()));
        assert!(matches!(looked(&png), Look::Picture { size: [300, 120], .. }));
        assert_eq!(looked(b"some words"), Look::Text(Zeroizing::new("some words".into()), true));
        assert_eq!(looked(b"\xff\xfe\0"), Look::Other);
        let long = looked("ü".repeat(TEXT).as_bytes());
        assert!(matches!(&long, Look::Text(t, false) if t.len() <= TEXT));
        assert_eq!(format!("{long:?}"), "Text");
    }
}
