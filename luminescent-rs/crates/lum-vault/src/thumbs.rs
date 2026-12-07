//! Thumbnails for the vault window: pictures decrypted in memory, turned the right way up and cut to a small
//! square. Nothing is written to disk.

use std::io::Cursor;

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

pub fn make(bytes: &[u8]) -> Option<Thumb> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        image.apply_orientation(o);
    }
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
    }
}
