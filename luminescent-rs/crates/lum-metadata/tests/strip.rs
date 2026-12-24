//! The stripper on pictures made here: a JPEG with an EXIF block built by hand (camera, a "rotate me" tag and
//! a location), and folders cleaned into copies and in place. `tools/check_metadata_python.py` compares the
//! same against the Python app on pictures Pillow makes.

#![allow(clippy::unwrap_used)]

use std::io::Cursor;
use std::path::Path;

use image::{DynamicImage, ImageFormat, RgbImage};
use lum_metadata::Options;

fn options(jpeg_quality: u8) -> Options {
    Options { jpeg_quality, lossless: false, keep_profile: false, ..Options::default() }
}

/// A little-endian TIFF block: Make, Orientation 6 and a GPS block saying "N".
fn exif_block() -> Vec<u8> {
    let mut t = b"II*\0".to_vec();
    t.extend_from_slice(&8u32.to_le_bytes());
    // IFD0 at 8: three entries, then the next-IFD offset, then Make's text
    let make_at = 8 + 2 + 3 * 12 + 4;
    let gps_at = make_at + 8;
    t.extend_from_slice(&3u16.to_le_bytes());
    let entry = |t: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: u32| {
        t.extend_from_slice(&tag.to_le_bytes());
        t.extend_from_slice(&kind.to_le_bytes());
        t.extend_from_slice(&count.to_le_bytes());
        t.extend_from_slice(&value.to_le_bytes());
    };
    entry(&mut t, 0x010F, 2, 8, make_at as u32);
    entry(&mut t, 0x0112, 3, 1, 6);
    entry(&mut t, 0x8825, 4, 1, gps_at as u32);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(b"PhoneCo\0");
    // the GPS block: GPSLatitudeRef "N"
    t.extend_from_slice(&1u16.to_le_bytes());
    entry(&mut t, 0x0001, 2, 2, u32::from(b'N'));
    t.extend_from_slice(&0u32.to_le_bytes());
    t
}

/// A 40 x 20 JPEG with the EXIF block put in after the start marker.
fn photo(path: &Path) {
    let mut jpeg = Vec::new();
    let picture = RgbImage::from_fn(40, 20, |x, _| image::Rgb([(x * 6) as u8, 80, 160]));
    DynamicImage::ImageRgb8(picture).write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg).unwrap();
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&exif_block());
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&app1);
    out.extend_from_slice(&jpeg[2..]);
    std::fs::write(path, out).unwrap();
}

fn png(path: &Path) {
    DynamicImage::ImageRgb8(RgbImage::new(8, 8)).save(path).unwrap();
}

#[test]
fn a_photo_shows_its_camera_and_place_and_its_copy_has_neither() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("photo.jpg");
    photo(&src);
    let table = lum_metadata::table(&src);
    assert_eq!(table["Image:format"], "JPEG");
    assert_eq!(table["Image:size"], "40x20");
    assert_eq!(table["Image:mode"], "RGB");
    assert_eq!(table["EXIF:Make"], "PhoneCo");
    assert_eq!(table["EXIF:Orientation"], "6");
    assert_eq!(table["GPS:GPSLatitudeRef"], "N");
    assert_eq!(table["EXIF:GPSInfo"], "58");
    assert!(table["Image:exif"].ends_with(" bytes>"));
    assert!(lum_metadata::as_text(&table).contains("EXIF:Make: PhoneCo\n"));

    let dst = dir.path().join("clean.jpg");
    lum_metadata::strip_one(&src, &dst, &options(90)).unwrap();
    let clean = lum_metadata::table(&dst);
    assert!(!clean.keys().any(|k| k.starts_with("EXIF:") || k.starts_with("GPS:") || k == "Image:exif"));
    // turned the way the tag said, so it still shows the right way up without it
    assert_eq!(clean["Image:size"], "20x40");
}

#[test]
fn rubbish_and_missing_files_say_why() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad.png");
    std::fs::write(&bad, b"not a picture").unwrap();
    let table = lum_metadata::table(&bad);
    assert!(table["_error"].starts_with("cannot identify image file"));
    assert_eq!(lum_metadata::field_count(&table), 0);
    assert!(lum_metadata::strip_one(&bad, &dir.path().join("out.png"), &options(95)).is_err());
    assert!(lum_metadata::table(&dir.path().join("gone.jpg")).contains_key("_error"));
}

#[test]
fn a_folder_is_copied_with_its_sub_folders_and_hidden_files_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Trip");
    std::fs::create_dir_all(folder.join("day 2")).unwrap();
    std::fs::create_dir_all(folder.join(".cache")).unwrap();
    photo(&folder.join("b.jpg"));
    png(&folder.join("a.png"));
    png(&folder.join("day 2/c.png"));
    png(&folder.join(".hidden.png"));
    png(&folder.join(".cache/d.png"));
    std::fs::write(folder.join("notes.txt"), "x").unwrap();
    let found: Vec<_> = lum_metadata::media_in(&folder)
        .iter()
        .map(|p| p.strip_prefix(&folder).unwrap().to_path_buf())
        .collect();
    assert_eq!(found, [Path::new("a.png"), Path::new("b.jpg"), Path::new("day 2/c.png")]);

    let out = dir.path().join("out");
    std::fs::create_dir_all(out.join("Trip")).unwrap();
    let mut steps = Vec::new();
    let (done, errors) = lum_metadata::strip_folder(&folder, Some(&out), &options(95), &mut |i, n| {
        steps.push((i, n));
        true
    });
    assert_eq!((done, errors.len()), (3, 0));
    assert_eq!(steps.last(), Some(&(3, 3)));
    // "Trip" was taken, so the copies went next to it
    assert!(out.join("Trip_1/day 2/c.png").is_file());
    assert!(!lum_metadata::table(&out.join("Trip_1/b.jpg")).contains_key("EXIF:Make"));
    assert!(lum_metadata::table(&folder.join("b.jpg")).contains_key("EXIF:Make"), "originals untouched");

    let (done, errors) = lum_metadata::strip_folder(&folder, None, &options(95), &mut |_, _| true);
    assert_eq!((done, errors.len()), (3, 0));
    assert!(!lum_metadata::table(&folder.join("b.jpg")).contains_key("EXIF:Make"), "replaced in place");
    let leftovers: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains("lumstrip"))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn the_command_line_cleans_into_one_folder_and_says_how_it_went() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("photo.jpg");
    photo(&src);
    let text = dir.path().join("readme.txt");
    std::fs::write(&text, "x").unwrap();
    let out = dir.path().join("MetaStripped");
    let (done, errors) = lum_metadata::strip_paths(&[src.clone(), src.clone(), text], &out, &options(95));
    assert_eq!(done, 2);
    assert_eq!(errors, ["readme.txt: not an image or video"]);
    assert!(out.join("photo.jpg").is_file() && out.join("photo_1.jpg").is_file());
    let summary = lum_metadata::summary(done, &errors, &out);
    assert_eq!(
        summary,
        format!("2 files cleaned into {}\n1 failed: readme.txt: not an image or video", out.display())
    );
    assert_eq!(lum_metadata::summary(1, &[], &out), format!("1 file cleaned into {}", out.display()));
}

/// A PNG chunk; nothing here looks at the checksum.
fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = (body.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out.extend_from_slice(&[0; 4]);
    out
}

#[test]
fn an_animated_png_keeps_its_frames_and_loses_its_text() {
    let dir = tempfile::tempdir().unwrap();
    let (src, dst) = (dir.path().join("a.png"), dir.path().join("b.png"));
    png(&src);
    let still = std::fs::read(&src).unwrap();
    // after the signature and IHDR
    let (head, rest) = still.split_at(8 + 25);
    let mut animated = head.to_vec();
    animated.extend(chunk(b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]));
    animated.extend(chunk(b"tEXt", b"Author\0Somebody"));
    let (idat, end) = rest.split_at(rest.len() - 12);
    animated.extend_from_slice(idat);
    animated.extend(chunk(b"fcTL", &[1; 26]));
    animated.extend(chunk(b"fdAT", &[2; 30]));
    animated.extend_from_slice(end);
    animated.extend_from_slice(b"more after the end");
    std::fs::write(&src, animated).unwrap();
    lum_metadata::strip_one(&src, &dst, &options(95)).unwrap();
    let clean = std::fs::read(&dst).unwrap();
    let kinds: Vec<_> = lum_metadata::container::png_chunks(&clean).iter().map(|(k, _)| *k).collect();
    assert!(kinds.contains(b"acTL") && kinds.contains(b"fcTL") && kinds.contains(b"fdAT"));
    assert!(!kinds.contains(b"tEXt") && clean.ends_with(&still[still.len() - 12..]));
}

#[test]
fn a_tiff_with_several_pages_is_left_alone() {
    // two pages of one entry each; the second one's kind says whether it is only a preview of the first
    let tiff = |second_kind: u32| {
        let mut t = b"II*\0".to_vec();
        t.extend_from_slice(&8u32.to_le_bytes());
        for (kind, next) in [(0u32, 26u32), (second_kind, 0)] {
            t.extend_from_slice(&1u16.to_le_bytes());
            t.extend_from_slice(&254u16.to_le_bytes());
            t.extend_from_slice(&4u16.to_le_bytes());
            t.extend_from_slice(&1u32.to_le_bytes());
            t.extend_from_slice(&kind.to_le_bytes());
            t.extend_from_slice(&next.to_le_bytes());
        }
        t
    };
    assert_eq!(lum_metadata::container::tiff_pages(&tiff(2)), 2);
    assert_eq!(lum_metadata::container::tiff_pages(&tiff(1)), 1);
    assert_eq!(lum_metadata::container::tiff_pages(b"II*\0"), 0);
    let dir = tempfile::tempdir().unwrap();
    let scan = dir.path().join("scan.tiff");
    std::fs::write(&scan, tiff(2)).unwrap();
    let (done, errors) = lum_metadata::strip_folder(dir.path(), None, &options(95), &mut |_, _| true);
    assert_eq!(done, 0);
    assert!(errors[0].starts_with("scan.tiff: it has several pages"), "{errors:?}");
    assert_eq!(std::fs::read(&scan).unwrap(), tiff(2));
}

#[test]
fn a_failure_leaves_nothing_in_the_save_folder() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let (bad, video) = (dir.path().join("bad.jpg"), dir.path().join("bad.mp4"));
    std::fs::write(&bad, b"not a picture").unwrap();
    std::fs::write(&video, b"not a video").unwrap();
    let (done, errors) = lum_metadata::strip_paths(&[bad, video], &out, &options(95));
    assert_eq!((done, errors.len()), (0, 2));
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
}

#[test]
fn a_folder_can_be_stopped_half_way() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.png", "b.png", "c.png"] {
        png(&dir.path().join(name));
    }
    let (done, _) = lum_metadata::strip_folder(dir.path(), None, &options(95), &mut |i, _| i < 2);
    assert_eq!(done, 2);
}

#[cfg(unix)]
#[test]
fn links_permissions_and_dates_stay() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Trip");
    std::fs::create_dir(&folder).unwrap();
    let (inside, outside) = (folder.join("b.jpg"), dir.path().join("elsewhere.jpg"));
    photo(&inside);
    photo(&outside);
    std::fs::set_permissions(&inside, std::fs::Permissions::from_mode(0o600)).unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    std::fs::File::options().write(true).open(&inside).unwrap().set_modified(old).unwrap();
    symlink(&inside, folder.join("a.jpg")).unwrap();
    symlink(&outside, folder.join("c.jpg")).unwrap();

    let (done, errors) = lum_metadata::strip_folder(&folder, None, &options(95), &mut |_, _| true);
    assert_eq!(done, 2);
    assert_eq!(errors, ["c.jpg: a link to a file outside the folder, left alone"]);
    for link in ["a.jpg", "c.jpg"] {
        assert!(std::fs::symlink_metadata(folder.join(link)).unwrap().is_symlink(), "{link}");
    }
    assert!(!lum_metadata::table(&inside).contains_key("EXIF:Make"));
    assert!(lum_metadata::table(&outside).contains_key("EXIF:Make"));
    let meta = std::fs::metadata(&inside).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    assert_eq!(meta.modified().unwrap(), old);

    let copy = dir.path().join("copy.jpg");
    lum_metadata::strip_one(&inside, &copy, &Options { keep_dates: false, ..Options::default() }).unwrap();
    assert!(std::fs::metadata(&copy).unwrap().modified().unwrap() > old);
}

/// Everything a phone puts into a JPEG: a profile in two parts, a comment, a film behind the picture.
fn phone_photo(path: &Path) -> Vec<u8> {
    photo(path);
    let plain = std::fs::read(path).unwrap();
    let mut out = plain[..2].to_vec();
    let mut segment = |marker: u8, body: &[u8]| {
        out.extend_from_slice(&[0xFF, marker]);
        out.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(body);
    };
    segment(0xE2, b"ICC_PROFILE\0\x01\x01the colours");
    segment(0xE2, b"MPF\0other sizes");
    segment(0xFE, b"made by Ada");
    segment(0xED, b"Photoshop 3.0\0Berlin");
    out.extend_from_slice(&plain[2..]);
    out.extend_from_slice(b"ftypmp42 a small film with the place in it");
    std::fs::write(path, &out).unwrap();
    out
}

#[test]
fn a_jpeg_loses_its_metadata_and_none_of_its_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let (src, dst) = (dir.path().join("phone.jpg"), dir.path().join("clean.jpg"));
    let before = phone_photo(&src);
    lum_metadata::strip_one(&src, &dst, &Options::default()).unwrap();
    let after = std::fs::read(&dst).unwrap();
    assert!(after.len() < before.len());
    for gone in [&b"PhoneCo"[..], b"MPF", b"Ada", b"Berlin", b"film"] {
        assert!(!after.windows(gone.len()).any(|w| w == gone), "{}", String::from_utf8_lossy(gone));
    }
    let decoded = |bytes: &[u8]| image::load_from_memory(bytes).unwrap().to_rgb8();
    assert_eq!(decoded(&before), decoded(&after));
    // the profile stays, and which way up it is
    let table = lum_metadata::table(&dst);
    assert!(table.contains_key("Image:icc_profile"), "{table:?}");
    assert_eq!(table["EXIF:Orientation"], "6");
    assert!(!table.keys().any(|k| k.starts_with("GPS:")));
    // cleaning a clean one changes nothing
    let again = dir.path().join("again.jpg");
    lum_metadata::strip_one(&dst, &again, &Options::default()).unwrap();
    assert_eq!(std::fs::read(&again).unwrap(), after);
    let bare = Options { keep_profile: false, ..Options::default() };
    lum_metadata::strip_one(&src, &again, &bare).unwrap();
    assert!(!lum_metadata::table(&again).contains_key("Image:icc_profile"));
}

#[test]
fn a_profile_goes_along_when_the_picture_is_made_anew() {
    let dir = tempfile::tempdir().unwrap();
    let (src, dst) = (dir.path().join("phone.jpg"), dir.path().join("clean.jpg"));
    phone_photo(&src);
    let anew = Options { lossless: false, ..Options::default() };
    lum_metadata::strip_one(&src, &dst, &anew).unwrap();
    let table = lum_metadata::table(&dst);
    assert_eq!(table["Image:size"], "20x40");
    assert!(table.contains_key("Image:icc_profile") && !table.contains_key("EXIF:Orientation"));
}
