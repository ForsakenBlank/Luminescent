//! Text grab's bits that do not need Tesseract or Windows: which languages to ask Tesseract for, how a
//! selection is prepared for it, and how its answer becomes the copied text.

use crate::Frame;

/// Tesseract's `-l`: every installed language but its `osd` and `snum` helpers, English first when it is there
/// (`eng+deu+...`). `listing` is what `tesseract --list-langs` prints (a heading line, then one per line).
///
/// `wanted` (`eng+deu`, or with commas or spaces) asks for only those; ones that are not installed are left out.
pub fn languages(listing: &str, wanted: &str) -> Result<String, String> {
    let langs: Vec<&str> = listing
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "osd" && *l != "snum")
        .collect();
    if langs.is_empty() {
        return Err("Tesseract has no language data. Run:\nsudo pacman -S tesseract-data-eng".to_owned());
    }
    let wanted: Vec<&str> =
        wanted.split(|c: char| c == '+' || c == ',' || c.is_whitespace()).filter(|w| !w.is_empty()).collect();
    if !wanted.is_empty() {
        let there: Vec<&str> = wanted.iter().copied().filter(|w| langs.contains(w)).collect();
        if there.is_empty() {
            let has = langs.join(", ");
            return Err(format!("Tesseract does not have {}. It has: {has}.", wanted.join(", ")));
        }
        return Ok(there.join("+"));
    }
    if langs.contains(&"eng") {
        let mut out = vec!["eng"];
        out.extend(langs.iter().filter(|l| **l != "eng"));
        return Ok(out.join("+"));
    }
    Ok(langs.join("+"))
}

/// The recognised lines, without blank ones, one per line or joined with spaces.
pub fn join_lines<'a>(lines: impl IntoIterator<Item = &'a str>, keep_lines: bool) -> String {
    let lines: Vec<&str> = lines.into_iter().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines.join(if keep_lines { "\n" } else { " " })
}

/// Small selections are read better when they are made bigger first: 3 times under 60 pixels high, twice
/// under 200, and nothing ends up wider or taller than 9 000 pixels. With `invert_dark`, light text on a dark ground
/// is turned into the dark on light that Tesseract was taught with.
pub fn prepare(frame: &Frame, upscale: bool, invert_dark: bool) -> Frame {
    let mut image = frame.to_image();
    if invert_dark && mostly_dark(frame) {
        image::imageops::invert(&mut image);
    }
    let (w, h) = image.dimensions();
    if upscale && h < 200 && h > 0 {
        let factor = if h < 60 { 3 } else { 2 };
        image =
            image::imageops::resize(&image, w * factor, h * factor, image::imageops::FilterType::Triangle);
    }
    let (w, h) = image.dimensions();
    if w.max(h) > 9000 {
        let k = 9000.0 / f64::from(w.max(h));
        let (nw, nh) = (((f64::from(w) * k) as u32).max(1), ((f64::from(h) * k) as u32).max(1));
        image = image::imageops::resize(&image, nw, nh, image::imageops::FilterType::Triangle);
    }
    Frame::from_image(image)
}

fn mostly_dark(frame: &Frame) -> bool {
    let luma = |p: &[u8]| u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114;
    // every few pixels is plenty to tell the ground from the letters
    let (mut dark, mut all) = (0usize, 0usize);
    for p in frame.rgba.chunks_exact(4).step_by(7) {
        all += 1;
        dark += usize::from(luma(p) < 110_000);
    }
    dark * 2 > all
}

/// A box smaller than this on either side is a slip of the mouse, not a selection.
pub const MIN_SIDE: i32 = 6;

/// The notification after copying: the text on one line, cut to 60 characters.
pub fn copied_message(text: &str) -> String {
    let flat = text.replace('\n', " ");
    let cut: String = flat.chars().take(60).collect();
    let more = if flat.chars().count() > 60 { "…" } else { "" };
    format!("Copied: {cut}{more}")
}

/// How big the review panel opens: wide enough for the longest line, tall enough for the lines, within limits.
pub fn review_size(text: &str) -> (f32, f32) {
    let lines = text.matches('\n').count() + 1;
    let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(20);
    let w = (longest * 8 + 60).clamp(380, 720);
    let h = (130 + lines * 22).min(560);
    (w as f32, h as f32)
}

/// Black text on white, the way it looks on screen: for checking an OCR engine end to end.
pub fn sample_text_picture(text: &str) -> Frame {
    let px = 20.0;
    let w = (crate::font::width(text, px) + 24.0) as u32;
    let h = (crate::font::line_height(px) + 16.0) as u32;
    let mut grey = vec![255u8; w as usize * h as usize];
    let baseline = 8.0 + crate::font::semibold_ascent(px);
    crate::font::rasterise(text, px, 12.0, baseline, |x, y, c| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let i = y as usize * w as usize + x as usize;
            grey[i] = grey[i].min((255.0 * (1.0 - c)) as u8);
        }
    });
    let rgba = grey.iter().flat_map(|&g| [g, g, g, 255]).collect();
    Frame { width: w, height: h, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lum_theme::colour::Rgb;

    #[test]
    fn english_goes_first_and_helpers_are_left_out() {
        let listing = "List of available languages in \"/usr/share/tessdata/\" (4):\ndeu\neng\nosd\nsnum\n";
        assert_eq!(languages(listing, ""), Ok("eng+deu".to_owned()));
        assert_eq!(languages("List (1):\nfra\n", ""), Ok("fra".to_owned()));
        assert!(languages("List (1):\nosd\n", "").is_err());
        assert_eq!(languages(listing, "deu"), Ok("deu".to_owned()));
        assert_eq!(languages(listing, "deu, fra"), Ok("deu".to_owned()));
        let none = languages(listing, "fra").unwrap_err();
        assert_eq!(none, "Tesseract does not have fra. It has: deu, eng.");
    }

    #[test]
    fn a_dark_selection_is_turned_round() {
        let dark = prepare(&Frame::filled(300, 300, Rgb::new(20, 20, 30)), false, true);
        assert_eq!(dark.get(5, 5), Some(Rgb::new(235, 235, 225)));
        let light = Frame::filled(300, 300, Rgb::WHITE);
        assert_eq!(prepare(&light, false, true), light);
        let off = Frame::filled(300, 300, Rgb::BLACK);
        assert_eq!(prepare(&off, false, false), off);
    }

    #[test]
    fn lines_are_kept_or_joined() {
        let raw = ["  Hello ", "", "world", "  "];
        assert_eq!(join_lines(raw, true), "Hello\nworld");
        assert_eq!(join_lines(raw, false), "Hello world");
    }

    #[test]
    fn small_boxes_are_enlarged_and_huge_ones_shrunk() {
        let small = Frame::filled(100, 40, Rgb::WHITE);
        let up = prepare(&small, true, false);
        assert_eq!((up.width, up.height), (300, 120));
        assert_eq!(prepare(&Frame::filled(100, 150, Rgb::WHITE), true, false).height, 300);
        assert_eq!(prepare(&small, false, false).height, 40);
        let wide = prepare(&Frame::filled(9500, 300, Rgb::WHITE), true, false);
        assert_eq!(wide.width, 9000);
    }

    #[test]
    fn the_message_is_one_cut_line() {
        assert_eq!(copied_message("a\nb"), "Copied: a b");
        let long = "x".repeat(70);
        assert_eq!(copied_message(&long), format!("Copied: {}…", "x".repeat(60)));
        assert_eq!(review_size("short"), (380.0, 152.0));
        assert_eq!(review_size(&"y".repeat(200)), (720.0, 152.0));
    }
}
