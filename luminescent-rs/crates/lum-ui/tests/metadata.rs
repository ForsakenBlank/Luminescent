//! The Metadata Stripper panel from the hotkey to a clean copy: a dropped photo shows its metadata, "Strip & save
//! file" writes a copy without it, and a dropped folder goes through "Strip a folder" into copies and then in
//! place after the confirm. With `live` off the copies go to a stand-in folder in the test's data folder.

#![allow(clippy::unwrap_used)]

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, SnapshotOptions};
use lum_core::Paths;
use lum_core::events::EventBus;
use lum_core::module::{LogNotifier, Module, ModuleCx};
use lum_core::settings::Settings;
use lum_ui::metadata::{FOLDER_BUTTON, MetadataModule, SAVE_BUTTON};
use lum_ui::{Services, Tokens, UiCx, UiModule};

struct State {
    module: MetadataModule,
    settings: Settings,
    ready: bool,
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// A 40 x 20 JPEG with a camera maker and a place in its EXIF block, put in by hand after the start marker.
fn photo(path: &Path) {
    let mut jpeg = Vec::new();
    let picture = image::RgbImage::from_fn(40, 20, |x, _| image::Rgb([(x * 6) as u8, 80, 160]));
    image::DynamicImage::ImageRgb8(picture)
        .write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
        .unwrap();
    let entry = |tag: u16, kind: u16, count: u32, value: [u8; 4]| {
        let mut e = tag.to_le_bytes().to_vec();
        e.extend_from_slice(&kind.to_le_bytes());
        e.extend_from_slice(&count.to_le_bytes());
        e.extend_from_slice(&value);
        e
    };
    let at = |offset: u32| offset.to_le_bytes();
    // the first block: the camera maker and where the GPS block is
    let mut tiff = b"II*\0\x08\0\0\0\x02\0".to_vec();
    tiff.extend(entry(0x010F, 2, 8, at(38)));
    tiff.extend(entry(0x8825, 4, 1, at(46)));
    tiff.extend(at(0));
    tiff.extend(b"PhoneCo\0");
    // the GPS block: 52 degrees 30 minutes 15.5 seconds north, and 13 degrees 24 minutes east
    tiff.extend(4u16.to_le_bytes());
    tiff.extend(entry(1, 2, 2, *b"N\0\0\0"));
    tiff.extend(entry(2, 5, 3, at(100)));
    tiff.extend(entry(3, 2, 2, *b"E\0\0\0"));
    tiff.extend(entry(4, 5, 3, at(124)));
    tiff.extend(at(0));
    for (n, of) in [(52u32, 1u32), (30, 1), (155, 10), (13, 1), (24, 1), (0, 1)] {
        tiff.extend(at(n));
        tiff.extend(at(of));
    }
    let mut app1 = b"Exif\0\0".to_vec();
    app1.extend_from_slice(&tiff);
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&((app1.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&app1);
    out.extend_from_slice(&jpeg[2..]);
    std::fs::write(path, out).unwrap();
}

fn make(dir: &Path) -> State {
    let paths = Paths::custom(dir);
    paths.create_dirs().unwrap();
    let mut settings = Settings::load(&paths);
    // the configured folder is never used with live off; this makes sure of it if that ever changed
    settings.set("metadata.save_dir", serde_json::json!(dir.join("never").to_string_lossy()));
    let services = Services::detached(paths.data.clone());
    let mut module = MetadataModule::new(&services, false);
    let events = EventBus::new();
    let mut cx =
        ModuleCx { settings: &mut settings, events: &events, notifier: &LogNotifier, safe_mode: false };
    module.start(&mut cx).unwrap();
    State { module, settings, ready: false }
}

fn harness(state: State, render: bool) -> Harness<'static, State> {
    let builder = Harness::builder().with_size([800.0, 760.0]).with_pixels_per_point(1.0);
    let builder = if render && cfg!(target_os = "linux") { builder.wgpu() } else { builder };
    builder.build_ui_state(
        |ui, state: &mut State| {
            if !state.ready {
                lum_ui::fonts::install(ui.ctx());
                lum_ui::Motion::off().install(ui.ctx());
                Tokens::dark().install(ui.ctx());
                state.ready = true;
            }
            let ctx = ui.ctx().clone();
            ui.painter().rect_filled(ui.max_rect(), 0.0, Tokens::of(&ctx).p.bg_base);
            let mut cx = UiCx::new(&ctx, &state.settings);
            state.module.show(&mut cx);
        },
        state,
    )
}

/// Steps until the status line says `starts`: the work happens on a thread of its own.
fn wait_for_status(h: &mut Harness<'_, State>, starts: &str) -> String {
    let start = Instant::now();
    loop {
        let (status, _) = h.state().module.status();
        if status.starts_with(starts) {
            return status.to_owned();
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the status never said {starts:?} (it says {status:?})"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for(h: &mut Harness<'_, State>, label: &str) {
    let start = Instant::now();
    while h.query_by_label(label).is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "{label:?} never showed");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn drop_path(h: &mut Harness<'_, State>, path: &Path) {
    h.input_mut().dropped_files.push(Arc::new(Dropped(path.to_path_buf())));
    h.step();
}

fn open_with_photo(dir: &Path, h: &mut Harness<'_, State>) {
    h.state_mut().module.bind_pressed("toggle");
    h.step();
    h.step();
    assert!(h.state().module.is_open());
    let src = dir.join("photo.jpg");
    photo(&src);
    drop_path(h, &src);
    // of format, size and mode, four JFIF rows, the EXIF block and the GPS pointer nothing is personal
    wait_for_status(h, "3 of 14 fields say something about you.");
    h.step();
}

#[test]
fn a_photo_shows_its_metadata_and_saves_a_clean_copy() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()), false);
    open_with_photo(dir.path(), &mut h);
    assert!(h.query_by_label("Camera make").is_some() && h.query_by_label("PhoneCo").is_some());
    assert!(h.query_by_label("Contains location").is_some());
    assert!(h.query_by_label("52° 30' 15.5\" N").is_some());
    // what the file is like is folded away until asked for
    assert!(h.query_by_label("40x20").is_none());
    h.get_by_label("File facts").click();
    h.step();
    h.step();
    assert!(h.query_by_label("40x20").is_some());

    h.get_by_label(SAVE_BUTTON).click();
    h.step();
    let status = wait_for_status(&mut h, "Saved clean file to: ");
    let saved = PathBuf::from(status.lines().next().unwrap().trim_start_matches("Saved clean file to: "));
    assert_eq!(saved, dir.path().join("data/smoke-metadata/photo.jpg"));
    assert!(status.contains("14 fields before, 7 left."), "{status}");
    h.step();
    assert!(h.query_by_label("Open folder").is_some());
    assert!(!lum_metadata::table(&saved).contains_key("EXIF:Make"));
    assert!(!dir.path().join("never").exists(), "the configured folder is never used with live off");

    // a file the stripper does not know
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "x").unwrap();
    h.get_by_label("← Load another file").click();
    h.step();
    drop_path(&mut h, &text);
    wait_for_status(&mut h, "Unsupported file type: .txt");
    assert!(h.state().module.status().1, "shown as an error");
}

#[test]
fn a_folder_is_copied_and_then_replaced_after_the_confirm() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Trip");
    std::fs::create_dir_all(&folder).unwrap();
    photo(&folder.join("a.jpg"));
    let mut h = harness(make(dir.path()), false);
    h.state_mut().module.bind_pressed("toggle");
    h.step();
    h.step();
    assert!(h.query_by_label(FOLDER_BUTTON).is_some());

    drop_path(&mut h, &folder);
    wait_for(&mut h, "Save clean copies");
    h.get_by_label("Save clean copies").click();
    h.step();
    let status = wait_for_status(&mut h, "Cleaned 1 file into ");
    assert!(status.ends_with("Trip."), "{status}");
    assert!(dir.path().join("data/smoke-metadata/Trip/a.jpg").is_file());
    assert!(
        lum_metadata::table(&folder.join("a.jpg")).contains_key("EXIF:Make"),
        "the original is untouched"
    );

    drop_path(&mut h, &folder);
    wait_for(&mut h, "Replace the originals");
    h.get_by_label("Replace the originals").click();
    h.step();
    wait_for(&mut h, "Replace");
    h.get_by_label("Replace").click();
    h.step();
    wait_for_status(&mut h, "Cleaned 1 file in place.");
    assert!(!lum_metadata::table(&folder.join("a.jpg")).contains_key("EXIF:Make"));

    let empty = dir.path().join("Empty");
    std::fs::create_dir_all(&empty).unwrap();
    drop_path(&mut h, &empty);
    wait_for_status(&mut h, "No images or videos in Empty.");
}

#[test]
fn several_files_are_cleaned_together() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()), true);
    h.state_mut().module.bind_pressed("toggle");
    h.step();
    h.step();
    let names = ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "notes.txt", "broken.png"];
    for name in names {
        let path = dir.path().join(name);
        if name.ends_with("jpg") {
            photo(&path)
        } else {
            std::fs::write(&path, "x").unwrap()
        }
        h.input_mut().dropped_files.push(Arc::new(Dropped(path)));
    }
    h.step();
    wait_for(&mut h, "5 files");
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        h.snapshot_options("metadata_files_dark", &options);
    }
    h.get_by_label(SAVE_BUTTON).click();
    h.step();
    wait_for_status(&mut h, "Saved 4 clean files to: ");
    h.step();
    h.step();
    assert_eq!(h.query_all_by_label("✓ 14 fields, now 7").count(), 4);
    let out = dir.path().join("data/smoke-metadata");
    for name in &names[..4] {
        assert!(!lum_metadata::table(&out.join(name)).contains_key("EXIF:Make"));
    }
}

#[test]
fn metadata_panel_dark() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(make(dir.path()), true);
    open_with_photo(dir.path(), &mut h);
    h.step();
    if cfg!(target_os = "linux") {
        let options = SnapshotOptions::new().threshold(1.5).max_failed_pixels(300);
        h.snapshot_options("metadata_panel_dark", &options);
    }
}
