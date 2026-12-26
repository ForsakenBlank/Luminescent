//! Walking the blocks of the picture formats far enough to find their metadata: JPEG segments, PNG chunks,
//! WebP (RIFF) chunks and GIF extension blocks. Each walker stops quietly at the first thing it does not
//! understand; a damaged file then simply shows less.

/// The JPEG segments before the picture data: (marker, payload without the length).
pub fn jpeg_segments(data: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    if !data.starts_with(&[0xFF, 0xD8]) {
        return out;
    }
    let mut at = 2;
    while at + 1 < data.len() {
        if data[at] != 0xFF {
            break;
        }
        let marker = data[at + 1];
        at += 2;
        match marker {
            // fill bytes before a marker
            0xFF => at -= 1,
            0xD0..=0xD7 | 0x01 => {}
            // start of scan or end of image: the metadata is all in front of it
            0xDA | 0xD9 => break,
            _ => {
                let Some(len) = data.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize)
                else {
                    break;
                };
                let Some(payload) = len.checked_sub(2).and_then(|n| data.get(at + 2..at + 2 + n)) else {
                    break;
                };
                out.push((marker, payload));
                at += len;
            }
        }
    }
    out
}

/// The JPEG with its metadata taken out and its picture data copied byte for byte. What stays is what a decoder
/// needs, the colour profile if `keep_profile`, and which way up it is: `orientation` goes into a block of its own that
/// says nothing else. `None` when the file is damaged.
pub fn jpeg_without_metadata(data: &[u8], keep_profile: bool, orientation: Option<u32>) -> Option<Vec<u8>> {
    if !data.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut out = vec![0xFF, 0xD8];
    let mut turn = orientation.filter(|o| (2..=8).contains(o)).map(orientation_block);
    let mut at = 2;
    let mut scanned = false;
    loop {
        let marker = loop {
            if *data.get(at)? != 0xFF {
                return None;
            }
            match *data.get(at + 1)? {
                // fill bytes before a marker
                0xFF => at += 1,
                marker => break marker,
            }
        };
        if marker == 0xD9 {
            // the end. Phones put more behind it: a small film, a depth map, other sizes of the picture
            out.extend_from_slice(&[0xFF, 0xD9]);
            return scanned.then_some(out);
        }
        if matches!(marker, 0xD0..=0xD7 | 0x01) {
            out.extend_from_slice(&data[at..at + 2]);
            at += 2;
            continue;
        }
        let len = usize::from(u16::from_be_bytes([*data.get(at + 2)?, *data.get(at + 3)?]));
        let whole = data.get(at..at + 2 + len)?;
        let payload = whole.get(4..)?;
        let needed = match marker {
            0xE0 => payload.starts_with(b"JFIF\0"),
            0xE2 => keep_profile && payload.starts_with(b"ICC_PROFILE\0"),
            // Adobe's block says how the colours are stored: without it some pictures turn out green
            0xEE => payload.starts_with(b"Adobe"),
            0xE1..=0xEF | 0xFE => false,
            _ => true,
        };
        if marker != 0xE0
            && let Some(turn) = turn.take()
        {
            out.extend_from_slice(&turn);
        }
        if needed {
            out.extend_from_slice(whole);
        }
        at += whole.len();
        if marker == 0xDA {
            scanned = true;
            // the picture itself, up to the next marker that is not part of it
            let start = at;
            while !(*data.get(at)? == 0xFF && !matches!(*data.get(at + 1)?, 0x00 | 0xD0..=0xD7)) {
                at += 1;
            }
            out.extend_from_slice(&data[start..at]);
        }
    }
}

/// An EXIF segment with only the Orientation tag in it.
fn orientation_block(orientation: u32) -> Vec<u8> {
    let mut tiff = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    tiff.extend_from_slice(b"\x12\x01\x03\0\x01\0\0\0");
    tiff.extend_from_slice(&orientation.to_le_bytes());
    tiff.extend_from_slice(&[0; 4]);
    let mut out = vec![0xFF, 0xE1];
    out.extend_from_slice(&((tiff.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&tiff);
    out
}

pub const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The PNG chunks: (type, data).
pub fn png_chunks(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    if !data.starts_with(PNG_SIGNATURE) {
        return out;
    }
    let mut at = PNG_SIGNATURE.len();
    while let Some(head) = data.get(at..at + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind = [head[4], head[5], head[6], head[7]];
        let Some(body) = data.get(at + 8..at + 8 + len) else {
            break;
        };
        out.push((kind, body));
        at += 12 + len;
        if &kind == b"IEND" {
            break;
        }
    }
    out
}

/// The chunks a PNG needs to look the same: its pixels, its colours and the frames of an animation. Anything else
/// (text, EXIF, the time) is left out.
const PNG_KEPT: [&[u8; 4]; 15] = [
    b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"bKGD", b"sBIT", b"gAMA", b"cHRM", b"sRGB", b"cICP",
    b"acTL", b"fcTL", b"fdAT", b"mDCV",
];

/// The PNG without its metadata, pixels and frames untouched (an animation stays one). `None` when it is damaged.
pub fn png_without_metadata(data: &[u8], keep_profile: bool) -> Option<Vec<u8>> {
    if !data.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let mut out = PNG_SIGNATURE.to_vec();
    let mut at = PNG_SIGNATURE.len();
    loop {
        let head = data.get(at..at + 8)?;
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        // with its length, type and checksum
        let whole = data.get(at..at.checked_add(len)?.checked_add(12)?)?;
        let profile = keep_profile && &head[4..8] == b"iCCP";
        if profile || PNG_KEPT.iter().any(|kind| head[4..8] == kind[..]) {
            out.extend_from_slice(whole);
        }
        if &head[4..8] == b"IEND" {
            return Some(out);
        }
        at += whole.len();
    }
}

/// How many pages a TIFF has, small previews of a page not counted.
pub fn tiff_pages(data: &[u8]) -> usize {
    let little = data.starts_with(b"II");
    let number = |at: usize, bytes: usize| -> Option<usize> {
        let raw = data.get(at..at.checked_add(bytes)?)?;
        let add = |n: usize, b: &u8| (n << 8) | usize::from(*b);
        Some(if little { raw.iter().rev().fold(0, add) } else { raw.iter().fold(0, add) })
    };
    // BigTIFF has wider numbers in the same places
    let big = number(2, 2) == Some(43);
    let (count, entry, offset) = if big { (8, 20, 8) } else { (2, 12, 4) };
    let mut next = number(if big { 8 } else { 4 }, offset);
    let mut pages = 0;
    let mut seen = Vec::new();
    while let Some(at) = next.filter(|at| *at != 0 && !seen.contains(at)) {
        seen.push(at);
        let Some(entries) = number(at, count) else { break };
        if entries > data.len() / entry {
            break;
        }
        let first = at + count;
        // NewSubfileType, whose lowest bit marks a smaller version of another page
        let is_preview = (0..entries).map(|i| first + i * entry).any(|e| {
            number(e, 2) == Some(254) && number(e + entry - offset, 4).is_some_and(|flags| flags & 1 == 1)
        });
        if !is_preview {
            pages += 1;
        }
        next = number(first + entries * entry, offset);
    }
    pages
}

/// The chunks of a WebP file: (fourcc, data).
pub fn webp_chunks(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return out;
    }
    let mut at = 12;
    while let Some(head) = data.get(at..at + 8) {
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let kind = [head[0], head[1], head[2], head[3]];
        let Some(body) = data.get(at + 8..at + 8 + len) else {
            break;
        };
        out.push((kind, body));
        at += 8 + len + (len & 1);
    }
    out
}

/// The flags of a WebP file's VP8X chunk that say which metadata chunks follow.
const VP8X_ICC: u8 = 0x20;
const VP8X_EXIF: u8 = 0x08;
const VP8X_XMP: u8 = 0x04;
pub const VP8X_ANIMATION: u8 = 0x02;

/// The WebP file without its EXIF and XMP chunks (and its colour profile, unless `keep_profile`), frames untouched (an animation stays one).
pub fn webp_without_metadata(data: &[u8], keep_profile: bool) -> Option<Vec<u8>> {
    let chunks = webp_chunks(data);
    if chunks.is_empty() {
        return None;
    }
    let mut body = b"WEBP".to_vec();
    for (kind, chunk) in chunks {
        if matches!(&kind, b"EXIF" | b"XMP ") || (&kind == b"ICCP" && !keep_profile) {
            continue;
        }
        body.extend_from_slice(&kind);
        body.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        if &kind == b"VP8X" && !chunk.is_empty() {
            let profile = if keep_profile { 0 } else { VP8X_ICC };
            body.push(chunk[0] & !(profile | VP8X_EXIF | VP8X_XMP));
            body.extend_from_slice(&chunk[1..]);
        } else {
            body.extend_from_slice(chunk);
        }
        if chunk.len() & 1 == 1 {
            body.push(0);
        }
    }
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Some(out)
}

/// One block of a GIF after the header and the global colour table.
#[derive(Debug, PartialEq)]
pub enum GifBlock<'a> {
    /// An extension: its label, the first sub-block (an application's name) and every sub-block joined.
    Extension {
        label: u8,
        first: &'a [u8],
        data: Vec<u8>,
    },
    Image,
}

/// The GIF's header facts and its blocks, with the byte range each block covers.
pub struct Gif<'a> {
    pub version: &'a [u8],
    pub background: u8,
    pub blocks: Vec<(GifBlock<'a>, std::ops::Range<usize>)>,
    /// Where the blocks start (after the header and the global colour table).
    pub start: usize,
    /// Where the trailer is, when the file has one.
    pub end: usize,
}

fn colour_table(flags: u8) -> usize {
    if flags & 0x80 != 0 { 3 << ((flags & 0x07) + 1) } else { 0 }
}

/// Skips sub-blocks from `at`; gives back where they end and the first one.
fn sub_blocks(
    data: &[u8],
    mut at: usize,
    joined: Option<&mut Vec<u8>>,
) -> Option<(usize, std::ops::Range<usize>)> {
    let mut first = at..at;
    let mut joined = joined;
    let mut seen = false;
    loop {
        let len = *data.get(at)? as usize;
        at += 1;
        if len == 0 {
            return Some((at, first));
        }
        let block = data.get(at..at + len)?;
        if !seen {
            first = at..at + len;
            seen = true;
        }
        if let Some(joined) = joined.as_deref_mut() {
            joined.extend_from_slice(block);
        }
        at += len;
    }
}

pub fn gif(data: &[u8]) -> Option<Gif<'_>> {
    if data.len() < 13 || !(data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")) {
        return None;
    }
    let start = 13 + colour_table(data[10]);
    let mut at = start;
    let mut blocks = Vec::new();
    loop {
        match *data.get(at)? {
            0x21 => {
                let label = *data.get(at + 1)?;
                let mut joined = Vec::new();
                let (end, first) = sub_blocks(data, at + 2, Some(&mut joined))?;
                blocks.push((GifBlock::Extension { label, first: &data[first], data: joined }, at..end));
                at = end;
            }
            0x2C => {
                let flags = *data.get(at + 9)?;
                let lzw = at + 10 + colour_table(flags);
                data.get(lzw)?;
                let (end, _) = sub_blocks(data, lzw + 1, None)?;
                blocks.push((GifBlock::Image, at..end));
                at = end;
            }
            0x3B => break,
            _ => return None,
        }
    }
    Some(Gif { version: &data[..6], background: data[11], blocks, start, end: at })
}

/// Application extensions that are about playing the animation, not about the picture's history.
fn keeps_application(name: &[u8]) -> bool {
    name.starts_with(b"NETSCAPE2.0") || name.starts_with(b"ANIMEXTS1.0")
}

/// The GIF without comments and without application blocks other than the loop count (XMP and ICC live in
/// those), frames and timing untouched.
pub fn gif_without_metadata(data: &[u8]) -> Option<Vec<u8>> {
    let parsed = gif(data)?;
    let mut out = data[..parsed.start].to_vec();
    for (block, range) in &parsed.blocks {
        let drop = match block {
            GifBlock::Extension { label: 0xFE, .. } => true,
            GifBlock::Extension { label: 0xFF, first, .. } => !keeps_application(first),
            _ => false,
        };
        if !drop {
            out.extend_from_slice(&data[range.clone()]);
        }
    }
    out.push(0x3B);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif_with_comment() -> Vec<u8> {
        let mut g = b"GIF89a".to_vec();
        g.extend_from_slice(&[1, 0, 1, 0, 0x80, 0, 0]); // 1x1, a two-colour global table
        g.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
        g.extend_from_slice(&[0x21, 0xFF, 11]);
        g.extend_from_slice(b"NETSCAPE2.0");
        g.extend_from_slice(&[3, 1, 0, 0, 0]);
        g.extend_from_slice(&[0x21, 0xFE, 5]);
        g.extend_from_slice(b"hello");
        g.push(0);
        g.extend_from_slice(&[0x21, 0xFF, 11]);
        g.extend_from_slice(b"XMP DataXMP");
        g.extend_from_slice(&[2, b'<', b'x', 0]);
        g.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x4C, 0x01, 0]);
        g.push(0x3B);
        g
    }

    #[test]
    fn gif_comments_and_xmp_go_and_the_loop_stays() {
        let data = gif_with_comment();
        let parsed = gif(&data).expect("a gif");
        assert_eq!(parsed.blocks.len(), 4);
        let clean = gif_without_metadata(&data).expect("cleaned");
        let after = gif(&clean).expect("still a gif");
        assert_eq!(after.blocks.len(), 2);
        assert!(matches!(after.blocks[0].0, GifBlock::Extension { label: 0xFF, first: b"NETSCAPE2.0", .. }));
        assert!(matches!(after.blocks[1].0, GifBlock::Image));
        assert!(image::load_from_memory(&clean).is_ok());
    }

    #[test]
    fn rubbish_is_not_walked() {
        assert!(jpeg_segments(b"nope").is_empty());
        assert!(png_chunks(b"nope").is_empty());
        assert!(webp_chunks(b"RIFF\0\0\0\0WEBQ").is_empty());
        assert!(gif(b"GIF89a").is_none());
        assert!(webp_without_metadata(b"nope", false).is_none());
    }
}
