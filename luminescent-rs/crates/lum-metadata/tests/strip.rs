//! The stripper on pictures made here: a JPEG with an EXIF block built by hand (camera, a "rotate me" tag and
//! a location), and folders cleaned into copies and in place. `tools/check_metadata_python.py` compares the
//! same against the Python app on pictures Pillow makes.

#![allow(clippy::unwrap_used)]

use std::io::Cursor;
use std::path::Path;

use image::{DynamicImage, ImageFormat, RgbImage};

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
    lum_metadata::strip_one(&src, &dst, 90).unwrap();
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
    assert!(lum_metadata::strip_one(&bad, &dir.path().join("out.png"), 95).is_err());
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
    let (done, errors) = lum_metadata::strip_folder(&folder, Some(&out), 95, &mut |i, n| steps.push((i, n)));
    assert_eq!((done, errors.len()), (3, 0));
    assert_eq!(steps.last(), Some(&(3, 3)));
    // "Trip" was taken, so the copies went next to it
    assert!(out.join("Trip_1/day 2/c.png").is_file());
    assert!(!lum_metadata::table(&out.join("Trip_1/b.jpg")).contains_key("EXIF:Make"));
    assert!(lum_metadata::table(&folder.join("b.jpg")).contains_key("EXIF:Make"), "originals untouched");

    let (done, errors) = lum_metadata::strip_folder(&folder, None, 95, &mut |_, _| {});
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
    let (done, errors) = lum_metadata::strip_paths(&[src.clone(), src.clone(), text], &out, 95);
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
