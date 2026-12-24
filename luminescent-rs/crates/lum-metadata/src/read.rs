//! The metadata table of a picture, with the keys and value texts the Python app showed (Pillow's `info`,
//! `getexif()` and the GPS block): `Image:…` for the file's own blocks, `EXIF:…` for the main EXIF block and
//! `GPS:…` for the location.

use std::io::Cursor;
use std::path::Path;

use exif::{Context, Field, In, Value};
use image::{ImageDecoder, ImageFormat, ImageReader};

use crate::container::{self, GifBlock, VP8X_ANIMATION};
use crate::{Table, pyfmt};

const ERROR: &str = "_error";

pub fn image_table(path: &Path) -> Table {
    let mut meta = Table::new();
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) => {
            meta.insert(ERROR.into(), e.to_string());
            return meta;
        }
    };
    let Some(format) = image::guess_format(&data).ok().filter(|f| FORMATS.iter().any(|(k, _)| k == f)) else {
        meta.insert(ERROR.into(), format!("cannot identify image file '{}'", path.display()));
        return meta;
    };
    let decoder = ImageReader::with_format(Cursor::new(&data[..]), format).into_decoder();
    let (width, height, colour) = match decoder {
        Ok(d) => {
            let (w, h) = d.dimensions();
            (w, h, d.color_type())
        }
        Err(e) => {
            meta.insert(ERROR.into(), e.to_string());
            return meta;
        }
    };
    let mut name = FORMATS.iter().find(|(k, _)| *k == format).map_or("", |(_, n)| n).to_owned();
    let mut mode = mode_of(colour).to_owned();
    match format {
        ImageFormat::Jpeg => {
            if jpeg_info(&data, &mut meta) {
                name = "MPO".into();
            }
            if colour == image::ColorType::Rgb8 && jpeg_components(&data) == Some(4) {
                mode = "CMYK".into();
            }
        }
        ImageFormat::Png => {
            if let Some(png_mode) = png_info(&data, &mut meta) {
                mode = png_mode;
            }
        }
        ImageFormat::Gif => {
            gif_info(&data, &mut meta);
            mode = "P".into();
        }
        ImageFormat::WebP => webp_info(&data, &mut meta),
        ImageFormat::Bmp => bmp_info(&data, &mut meta),
        _ => {}
    }
    meta.insert("Image:format".into(), name);
    meta.insert("Image:size".into(), format!("{width}x{height}"));
    meta.insert("Image:mode".into(), mode);
    if let Some(raw) = exif_raw(format, &data)
        && let Ok(exif) = exif::Reader::new().read_raw(raw.clone())
    {
        exif_rows(&exif, &mut meta);
        for (tag, offset) in ifd0_pointers(&raw) {
            meta.insert(format!("EXIF:{}", pillow_name(tag).unwrap_or_default()), offset.to_string());
        }
        if format == ImageFormat::Tiff {
            tiff_info(&exif, &mut meta);
        }
        if format == ImageFormat::Jpeg && !meta.contains_key("Image:dpi") {
            exif_dpi(&exif, &mut meta);
        }
    }
    meta
}

const FORMATS: [(ImageFormat, &str); 6] = [
    (ImageFormat::Jpeg, "JPEG"),
    (ImageFormat::Png, "PNG"),
    (ImageFormat::Gif, "GIF"),
    (ImageFormat::WebP, "WEBP"),
    (ImageFormat::Bmp, "BMP"),
    (ImageFormat::Tiff, "TIFF"),
];

/// Pillow's name for the pixel layout.
fn mode_of(colour: image::ColorType) -> &'static str {
    use image::ColorType as C;
    match colour {
        C::L8 => "L",
        C::La8 => "LA",
        C::Rgb8 => "RGB",
        C::Rgba8 => "RGBA",
        C::L16 => "I;16",
        C::La16 | C::Rgba16 | C::Rgba32F => "RGBA",
        _ => "RGB",
    }
}

fn bytes_row(meta: &mut Table, key: &str, data: &[u8]) {
    meta.insert(format!("Image:{key}"), format!("<{} bytes>", data.len()));
}

fn text_row(meta: &mut Table, key: &str, text: String) {
    meta.insert(format!("Image:{key}"), pyfmt::cut(&text, 300));
}

fn jpeg_components(data: &[u8]) -> Option<u8> {
    container::jpeg_segments(data)
        .into_iter()
        .find(|(m, _)| matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF))
        .and_then(|(_, p)| p.get(5).copied())
}

/// Fills in the JPEG's own blocks; gives back whether it is a multi-picture file (Pillow calls those MPO).
fn jpeg_info(data: &[u8], meta: &mut Table) -> bool {
    let mut icc = Vec::new();
    let mut multi = false;
    for (marker, payload) in container::jpeg_segments(data) {
        match marker {
            0xE0 if payload.starts_with(b"JFIF\0") && payload.len() >= 12 => {
                let (major, minor) = (payload[5], payload[6]);
                let unit = payload[7];
                let x = u16::from_be_bytes([payload[8], payload[9]]);
                let y = u16::from_be_bytes([payload[10], payload[11]]);
                text_row(meta, "jfif", (u16::from(major) << 8 | u16::from(minor)).to_string());
                text_row(meta, "jfif_version", format!("({major}, {minor})"));
                text_row(meta, "jfif_unit", unit.to_string());
                text_row(meta, "jfif_density", format!("({x}, {y})"));
                match unit {
                    1 => text_row(meta, "dpi", format!("({x}, {y})")),
                    2 => text_row(
                        meta,
                        "dpi",
                        format!(
                            "({}, {})",
                            pyfmt::float(f64::from(x) * 2.54),
                            pyfmt::float(f64::from(y) * 2.54)
                        ),
                    ),
                    _ => {}
                }
            }
            0xE1 if payload.starts_with(b"Exif\0\0") => bytes_row(meta, "exif", payload),
            0xE1 if payload.starts_with(b"http://ns.adobe.com/xap/1.0/\0") => {
                bytes_row(meta, "xmp", &payload[29..]);
            }
            // the ICC profile can be split over several segments, each with a 14 byte header
            0xE2 if payload.starts_with(b"ICC_PROFILE\0") && payload.len() > 14 => {
                icc.extend_from_slice(&payload[14..]);
            }
            0xE2 if payload.starts_with(b"MPF\0") => multi = true,
            0xED => bytes_row(meta, "photoshop", payload),
            0xEE if payload.starts_with(b"Adobe") && payload.len() >= 12 => {
                text_row(meta, "adobe", u16::from_be_bytes([payload[5], payload[6]]).to_string());
                text_row(meta, "adobe_transform", payload[11].to_string());
            }
            0xFE => text_row(meta, "comment", pyfmt::bytes(payload)),
            0xC2 | 0xC6 | 0xCA | 0xCE => {
                text_row(meta, "progressive", "1".into());
                text_row(meta, "progression", "1".into());
            }
            _ => {}
        }
    }
    if !icc.is_empty() {
        bytes_row(meta, "icc_profile", &icc);
    }
    multi
}

fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_zlib(data).ok()
}

/// Fills in the PNG's own chunks; gives back Pillow's mode name when the header says more than the decoder.
fn png_info(data: &[u8], meta: &mut Table) -> Option<String> {
    let mut mode = None;
    for (kind, body) in container::png_chunks(data) {
        match &kind {
            b"IHDR" if body.len() >= 10 => {
                mode = match (body[9], body[8]) {
                    (3, _) => Some("P"),
                    (0, 1) => Some("1"),
                    (0, 16) => Some("I;16"),
                    _ => None,
                };
            }
            b"pHYs" if body.len() >= 9 => {
                let x = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                let y = u32::from_be_bytes([body[4], body[5], body[6], body[7]]);
                if body[8] == 1 {
                    let dpi = |v: u32| pyfmt::float(f64::from(v) * 0.0254);
                    text_row(meta, "dpi", format!("({}, {})", dpi(x), dpi(y)));
                } else {
                    text_row(meta, "aspect", format!("({x}, {y})"));
                }
            }
            b"gAMA" if body.len() >= 4 => {
                let g = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                text_row(meta, "gamma", pyfmt::float(f64::from(g) / 100_000.0));
            }
            b"sRGB" if !body.is_empty() => text_row(meta, "srgb", body[0].to_string()),
            b"tRNS" => {
                let colour_type = container::png_chunks(data)
                    .first()
                    .and_then(|(k, b)| (k == b"IHDR").then(|| b.get(9).copied()).flatten());
                let be =
                    |at: usize| body.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]).to_string());
                let text = match colour_type {
                    Some(3) => Some(
                        body.iter()
                            .position(|&a| a == 0)
                            .map_or_else(|| pyfmt::bytes(body), |i| i.to_string()),
                    ),
                    Some(0) => be(0),
                    Some(2) => match (be(0), be(2), be(4)) {
                        (Some(r), Some(g), Some(b)) => Some(format!("({r}, {g}, {b})")),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(text) = text {
                    text_row(meta, "transparency", text);
                }
            }
            b"iCCP" => {
                if let Some(nul) = body.iter().position(|&b| b == 0)
                    && let Some(profile) = body.get(nul + 2..).and_then(inflate)
                {
                    bytes_row(meta, "icc_profile", &profile);
                }
            }
            // Pillow puts the "Exif\0\0" header back in front
            b"eXIf" => {
                meta.insert("Image:exif".into(), format!("<{} bytes>", body.len() + 6));
            }
            b"tEXt" => {
                if let Some(nul) = body.iter().position(|&b| b == 0) {
                    text_row(meta, &latin1(&body[..nul]), latin1(&body[nul + 1..]));
                }
            }
            b"zTXt" => {
                if let Some(nul) = body.iter().position(|&b| b == 0)
                    && let Some(text) = body.get(nul + 2..).and_then(inflate)
                {
                    text_row(meta, &latin1(&body[..nul]), latin1(&text));
                }
            }
            b"iTXt" => itxt(body, meta),
            _ => {}
        }
    }
    mode.map(str::to_owned)
}

fn itxt(body: &[u8], meta: &mut Table) {
    let Some(nul) = body.iter().position(|&b| b == 0) else {
        return;
    };
    let key = latin1(&body[..nul]);
    let Some(&compressed) = body.get(nul + 1) else {
        return;
    };
    let rest = body.get(nul + 3..).unwrap_or_default();
    // the language tag and the translated keyword, each ended by a nul
    let mut parts = rest.splitn(3, |&b| b == 0);
    let (_, _, text) = (parts.next(), parts.next(), parts.next().unwrap_or_default());
    let text = if compressed == 1 { inflate(text).unwrap_or_default() } else { text.to_vec() };
    let text = String::from_utf8_lossy(&text).into_owned();
    if key == "XML:com.adobe.xmp" {
        bytes_row(meta, "xmp", text.as_bytes());
    }
    text_row(meta, &key, text);
}

fn latin1(data: &[u8]) -> String {
    data.iter().map(|&b| b as char).collect()
}

fn gif_info(data: &[u8], meta: &mut Table) {
    let Some(parsed) = container::gif(data) else {
        return;
    };
    text_row(meta, "version", pyfmt::bytes(parsed.version));
    text_row(meta, "background", parsed.background.to_string());
    // the first frame's facts, as Pillow reads them on opening
    for (block, range) in &parsed.blocks {
        match block {
            GifBlock::Extension { label: 0xF9, first, .. } if first.len() >= 4 => {
                let delay = u16::from_le_bytes([first[1], first[2]]);
                text_row(meta, "duration", (u32::from(delay) * 10).to_string());
                if first[0] & 1 == 1 {
                    text_row(meta, "transparency", first[3].to_string());
                }
            }
            GifBlock::Extension { label: 0xFF, first, data } => {
                // Pillow keeps the application's name and where its data starts
                text_row(
                    meta,
                    "extension",
                    format!("({}, {})", pyfmt::bytes(first), range.start + 3 + first.len()),
                );
                if first.starts_with(b"NETSCAPE2.0")
                    && let Some(sub) = data.get(11..14)
                    && sub[0] == 1
                {
                    text_row(meta, "loop", u16::from_le_bytes([sub[1], sub[2]]).to_string());
                }
            }
            GifBlock::Extension { label: 0xFE, data, .. } => text_row(meta, "comment", pyfmt::bytes(data)),
            GifBlock::Image => break,
            _ => {}
        }
    }
}

fn webp_info(data: &[u8], meta: &mut Table) {
    // Pillow reads every WebP through its animation decoder, which reports these for a still picture too
    text_row(meta, "background", "(255, 255, 255, 255)".into());
    text_row(meta, "loop", "1".into());
    for (kind, body) in container::webp_chunks(data) {
        match &kind {
            b"ICCP" => bytes_row(meta, "icc_profile", body),
            b"EXIF" => bytes_row(meta, "exif", body),
            b"XMP " => bytes_row(meta, "xmp", body),
            b"ANIM" if body.len() >= 6 => {
                text_row(meta, "background", format!("({}, {}, {}, {})", body[2], body[1], body[0], body[3]));
                text_row(meta, "loop", u16::from_le_bytes([body[4], body[5]]).to_string());
            }
            _ => {}
        }
    }
}

/// Whether a WebP file is an animation.
pub fn webp_is_animated(data: &[u8]) -> bool {
    container::webp_chunks(data)
        .first()
        .is_some_and(|(kind, body)| kind == b"VP8X" && body.first().is_some_and(|f| f & VP8X_ANIMATION != 0))
}

/// The EXIF block of a picture, parsed.
pub fn exif_of(format: ImageFormat, data: &[u8]) -> Option<exif::Exif> {
    exif::Reader::new().read_raw(exif_raw(format, data)?).ok()
}

/// The EXIF block of a picture as TIFF data.
fn exif_raw(format: ImageFormat, data: &[u8]) -> Option<Vec<u8>> {
    Some(match format {
        ImageFormat::Jpeg => container::jpeg_segments(data)
            .into_iter()
            .find(|(m, p)| *m == 0xE1 && p.starts_with(b"Exif\0\0"))
            .map(|(_, p)| p[6..].to_vec())?,
        ImageFormat::Png => {
            container::png_chunks(data).into_iter().find(|(k, _)| k == b"eXIf").map(|(_, b)| b.to_vec())?
        }
        ImageFormat::WebP => container::webp_chunks(data)
            .into_iter()
            .find(|(k, _)| k == b"EXIF")
            .map(|(_, b)| b.strip_prefix(b"Exif\0\0").unwrap_or(b).to_vec())?,
        ImageFormat::Tiff => data.to_vec(),
        _ => return None,
    })
}

/// The pointers to the EXIF and GPS blocks in the first IFD, which Pillow lists as ExifOffset and GPSInfo
/// (the EXIF reader follows them without listing them).
fn ifd0_pointers(raw: &[u8]) -> Vec<(u16, u32)> {
    let big = match raw.get(..2) {
        Some(b"MM") => true,
        Some(b"II") => false,
        _ => return Vec::new(),
    };
    let u16_at = |at: usize| {
        raw.get(at..at + 2)
            .map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) })
    };
    let u32_at = |at: usize| {
        raw.get(at..at + 4).map(|b| {
            let b = [b[0], b[1], b[2], b[3]];
            if big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) }
        })
    };
    let Some(ifd) = u32_at(4).map(|o| o as usize) else {
        return Vec::new();
    };
    let count = u16_at(ifd).unwrap_or(0) as usize;
    (0..count)
        .filter_map(|i| {
            let entry = ifd + 2 + i * 12;
            let tag = u16_at(entry)?;
            matches!(tag, 0x8769 | 0x8825).then_some((tag, u32_at(entry + 8)?))
        })
        .collect()
}

/// The EXIF orientation (1 to 8), when the picture has one.
pub fn orientation(exif: &exif::Exif) -> Option<u32> {
    exif.get_field(exif::Tag::Orientation, In::PRIMARY).and_then(|f| f.value.get_uint(0))
}

/// Tags Pillow knows by name that the EXIF reader does not, and the two it names differently.
fn pillow_name(number: u16) -> Option<&'static str> {
    Some(match number {
        0x8769 => "ExifOffset",
        0x8825 => "GPSInfo",
        0x02BC => "XMLPacket",
        0x4746 => "Rating",
        0x4749 => "RatingPercent",
        0x83BB => "IptcNaaInfo",
        0x8649 => "ImageResources",
        0x8773 => "InterColorProfile",
        0x9C9B => "XPTitle",
        0x9C9C => "XPComment",
        0x9C9D => "XPAuthor",
        0x9C9E => "XPKeywords",
        0x9C9F => "XPSubject",
        0xC4A5 => "PrintImageMatching",
        _ => return None,
    })
}

fn tag_name(field: &Field) -> String {
    if let Some(name) = pillow_name(field.tag.number()) {
        return name.into();
    }
    if field.tag.description().is_some() { field.tag.to_string() } else { field.tag.number().to_string() }
}

/// `str()` of the value Pillow gives back for a tag.
fn value_text(value: &Value) -> String {
    fn many<T>(items: &[T], one: impl Fn(&T) -> String) -> String {
        match items {
            [single] => one(single),
            _ => pyfmt::tuple(&items.iter().map(one).collect::<Vec<_>>()),
        }
    }
    let ratio = |n: f64, d: f64| if d == 0.0 { "nan".to_owned() } else { pyfmt::float(n / d) };
    match value {
        Value::Ascii(parts) => {
            parts.iter().map(|p| String::from_utf8_lossy(p).trim_end_matches('\0').to_owned()).collect()
        }
        Value::Byte(bytes) | Value::Undefined(bytes, _) => pyfmt::bytes(bytes),
        Value::Short(v) => many(v, u16::to_string),
        Value::Long(v) => many(v, u32::to_string),
        Value::SByte(v) => many(v, i8::to_string),
        Value::SShort(v) => many(v, i16::to_string),
        Value::SLong(v) => many(v, i32::to_string),
        Value::Rational(v) => many(v, |r| ratio(f64::from(r.num), f64::from(r.denom))),
        Value::SRational(v) => many(v, |r| ratio(f64::from(r.num), f64::from(r.denom))),
        Value::Float(v) => many(v, |f| pyfmt::float(f64::from(*f))),
        Value::Double(v) => many(v, |f| pyfmt::float(*f)),
        Value::Unknown(..) => String::new(),
    }
}

fn exif_rows(exif: &exif::Exif, meta: &mut Table) {
    let pointer = |f: &&Field| matches!(f.tag.number(), 0x8769 | 0x8825 | 0xA005);
    for field in exif.fields().filter(|f| f.ifd_num == In::PRIMARY && !pointer(f)) {
        let (prefix, limit) = match field.tag.context() {
            Context::Tiff => ("EXIF", 300),
            // Pillow leaves these out: when it was taken, the lens, the camera's serial number
            Context::Exif => ("EXIF", 300),
            Context::Gps => ("GPS", 200),
            _ => continue,
        };
        meta.insert(format!("{prefix}:{}", tag_name(field)), pyfmt::cut(&value_text(&field.value), limit));
    }
}

/// A JPEG without a JFIF density takes its dpi from the EXIF resolution, as Pillow does.
fn exif_dpi(exif: &exif::Exif, meta: &mut Table) {
    let Some(unit) = exif.get_field(exif::Tag::ResolutionUnit, In::PRIMARY).and_then(|f| f.value.get_uint(0))
    else {
        return;
    };
    let Some(Value::Rational(x)) = exif.get_field(exif::Tag::XResolution, In::PRIMARY).map(|f| &f.value)
    else {
        return;
    };
    let Some(x) = x.first().filter(|r| r.denom != 0) else {
        return;
    };
    let mut dpi = f64::from(x.num) / f64::from(x.denom);
    if unit == 3 {
        dpi *= 2.54;
    }
    let dpi = pyfmt::float(dpi);
    text_row(meta, "dpi", format!("({dpi}, {dpi})"));
}

fn bmp_info(data: &[u8], meta: &mut Table) {
    let i32_at = |at: usize| data.get(at..at + 4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let Some(header) = i32_at(14) else {
        return;
    };
    if header < 40 {
        return;
    }
    if let Some(compression) = i32_at(30) {
        text_row(meta, "compression", compression.to_string());
    }
    if let (Some(x), Some(y)) = (i32_at(38), i32_at(42)) {
        let dpi = |v: i32| pyfmt::float(f64::from(v) / 39.3701);
        text_row(meta, "dpi", format!("({}, {})", dpi(x), dpi(y)));
    }
}

/// Pillow's names for the TIFF compression numbers.
fn tiff_compression(number: u32) -> Option<&'static str> {
    Some(match number {
        1 => "raw",
        2 => "tiff_ccitt",
        3 => "group3",
        4 => "group4",
        5 => "tiff_lzw",
        6 => "tiff_jpeg",
        7 => "jpeg",
        8 => "tiff_adobe_deflate",
        32771 => "tiff_raw_16",
        32773 => "packbits",
        32809 => "tiff_thunderscan",
        32946 => "tiff_deflate",
        34676 => "tiff_sgilog",
        34677 => "tiff_sgilog24",
        34925 => "lzma",
        50000 => "zstd",
        50001 => "webp",
        _ => return None,
    })
}

/// A TIFF's compression and resolution, worked out as Pillow does.
fn tiff_info(exif: &exif::Exif, meta: &mut Table) {
    let get = |tag| exif.get_field(tag, In::PRIMARY).map(|f| &f.value);
    if let Some(name) = get(exif::Tag::Compression).and_then(|v| v.get_uint(0)).and_then(tiff_compression) {
        text_row(meta, "compression", name.into());
    }
    let resolution = |tag| match get(tag) {
        Some(Value::Rational(r)) if !r.is_empty() => {
            let r = r[0];
            Some(if r.denom == 0 { f64::NAN } else { f64::from(r.num) / f64::from(r.denom) })
        }
        Some(v) => v.get_uint(0).map(f64::from),
        None => None,
    };
    let x = resolution(exif::Tag::XResolution);
    let y = resolution(exif::Tag::YResolution);
    // a missing resolution is the whole number 1 in Pillow, a stored one a fraction
    let text = |v: Option<f64>, scale: f64| v.map_or_else(|| "1".to_owned(), |v| pyfmt::float(v * scale));
    if x.unwrap_or(1.0) == 0.0 || y.unwrap_or(1.0) == 0.0 {
        return;
    }
    let pair = |scale: f64| format!("({}, {})", text(x, scale), text(y, scale));
    match get(exif::Tag::ResolutionUnit).and_then(|v| v.get_uint(0)) {
        Some(2) => text_row(meta, "dpi", pair(1.0)),
        Some(3) => text_row(meta, "dpi", pair(2.54)),
        None => {
            text_row(meta, "dpi", pair(1.0));
            text_row(meta, "resolution", pair(1.0));
        }
        Some(_) => text_row(meta, "resolution", pair(1.0)),
    }
}
