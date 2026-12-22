//! The Linux wallpaper backends, against stand-in programs that write down how they were called.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use lum_desktop::wallpaper::{Options, Wallpapers};
use lum_desktop::{Places, Tools};

struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    fn new(programs: &[&str]) -> Rig {
        let dir = tempfile::tempdir().expect("a temp folder");
        fs::create_dir(dir.path().join("bin")).expect("bin folder");
        let rig = Rig { dir };
        for p in programs {
            rig.program(p, 0);
        }
        rig
    }

    /// A program that writes its name and arguments to `calls.log` and ends with `code`.
    fn program(&self, name: &str, code: i32) {
        let log = self.dir.path().join("calls.log");
        let script = format!("#!/bin/sh\necho \"{name} $*\" >> '{}'\nexit {code}\n", log.display());
        let path = self.dir.path().join("bin").join(name);
        fs::write(&path, script).expect("write the stand-in");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("make it runnable");
    }

    fn wallpapers(&self) -> Wallpapers {
        let places = Places::under(self.dir.path().join("home"), self.dir.path().join("data"));
        Wallpapers::new(places, Tools::in_dirs(vec![self.dir.path().join("bin")]))
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.dir.path().join("calls.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn file(&self, name: &str) -> String {
        let path = self.dir.path().join(name);
        fs::write(&path, "x").expect("write a file");
        path.to_string_lossy().into_owned()
    }
}

#[test]
fn a_picture_goes_to_the_first_program_that_answers() {
    let rig = Rig::new(&["swww", "swaybg"]);
    let pic = rig.file("a.png");
    let got = rig.wallpapers().apply(&pic, &Options::default());
    assert_eq!(got, Ok("swww".to_owned()));
    assert_eq!(rig.calls(), [format!("swww img {pic}")]);
}

#[test]
fn a_program_that_fails_hands_over_to_the_next() {
    let rig = Rig::new(&["noctalia", "swww"]);
    rig.program("noctalia", 1);
    let pic = rig.file("a.jpg");
    assert_eq!(rig.wallpapers().apply(&pic, &Options::default()), Ok("swww".to_owned()));
    assert_eq!(rig.calls(), [format!("noctalia msg wallpaper-set {pic}"), format!("swww img {pic}")]);
}

#[test]
fn hyprpaper_needs_both_commands() {
    let rig = Rig::new(&["hyprctl"]);
    let pic = rig.file("a.webp");
    assert_eq!(rig.wallpapers().apply(&pic, &Options::default()), Ok("hyprpaper".to_owned()));
    assert_eq!(
        rig.calls(),
        [format!("hyprctl hyprpaper preload {pic}"), format!("hyprctl hyprpaper wallpaper ,{pic}")]
    );
}

#[test]
fn nothing_installed_says_so_and_a_missing_file_says_that() {
    let rig = Rig::new(&[]);
    let pic = rig.file("a.png");
    let err = rig.wallpapers().apply(&pic, &Options::default()).expect_err("no program");
    assert!(err.starts_with("No wallpaper program answered"), "{err}");
    let err = rig.wallpapers().apply("/nowhere/x.png", &Options::default()).expect_err("no file");
    assert_eq!(err, "/nowhere/x.png does not exist");
}

#[test]
fn caelestia_goes_first_when_its_shell_draws_the_background() {
    let rig = Rig::new(&["caelestia", "swww"]);
    let pic = rig.file("a.png");
    let fake = lum_hypr::fake::FakeHyprland::start();
    fake.answer(|c| {
        c.starts_with("j/layers").then(|| {
            r#"{"DP-1": {"levels": {"0": [{"namespace": "caelestia-background"}], "2": []}}}"#.to_owned()
        })
    });
    let walls = rig.wallpapers().with_hypr(Some(fake.hypr()));
    assert!(walls.caelestia_draws());
    assert_eq!(walls.apply(&pic, &Options::default()), Ok("Caelestia".to_owned()));
    assert_eq!(rig.calls(), [format!("caelestia wallpaper -f {pic}")]);

    // without that layer on screen it is not asked
    fake.answer(|c| c.starts_with("j/layers").then(|| "{}".to_owned()));
    assert_eq!(walls.apply(&pic, &Options::default()), Ok("swww".to_owned()));
}

#[test]
fn a_video_starts_mpvpaper_for_every_screen() {
    let rig = Rig::new(&["mpvpaper"]);
    let video = rig.file("v.mp4");
    let fake = lum_hypr::fake::FakeHyprland::start();
    fake.set_monitors(r#"[{"name": "DP-1"}, {"name": "HDMI-A-1"}]"#);
    let walls = rig.wallpapers().with_hypr(Some(fake.hypr()));
    assert_eq!(walls.apply(&video, &Options::default()), Ok("mpvpaper".to_owned()));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while rig.calls().len() < 2 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut calls = rig.calls();
    calls.sort();
    assert_eq!(
        calls,
        [
            format!("mpvpaper -o no-audio --loop DP-1 {video}"),
            format!("mpvpaper -o no-audio --loop HDMI-A-1 {video}")
        ]
    );
}

#[test]
fn videos_without_mpvpaper_and_projects_without_the_engine_explain_themselves() {
    let rig = Rig::new(&[]);
    let video = rig.file("v.webm");
    let err = rig.wallpapers().apply(&video, &Options::default()).expect_err("no mpvpaper");
    assert!(err.contains("mpvpaper"), "{err}");
    let project = rig.dir.path().join("proj");
    fs::create_dir(&project).expect("project folder");
    let err = rig.wallpapers().apply(&project.to_string_lossy(), &Options::default()).expect_err("no engine");
    assert!(err.contains("linux-wallpaperengine was not found"), "{err}");
}

#[test]
fn a_wallpaper_engine_project_is_started_with_its_folder() {
    let rig = Rig::new(&["linux-wallpaperengine"]);
    let project = rig.dir.path().join("proj");
    fs::create_dir(&project).expect("project folder");
    fs::write(project.join("project.json"), r#"{"title": "Rain"}"#).expect("write");
    let walls = rig.wallpapers();
    assert!(walls.apply(&project.join("scene.pkg").to_string_lossy(), &Options::default()).is_err());
    fs::write(project.join("scene.pkg"), "x").expect("write");
    assert_eq!(
        walls.apply(&project.join("scene.pkg").to_string_lossy(), &Options::default()),
        Ok("linux-wallpaperengine".to_owned())
    );
    let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while rig.calls().is_empty() && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(rig.calls(), [format!("linux-wallpaperengine --bg {}", project.display())]);

    // a folder with no project.json is refused
    let bare = rig.dir.path().join("bare");
    fs::create_dir(&bare).expect("folder");
    let err = walls.apply(&bare.to_string_lossy(), &Options::default()).expect_err("no project.json");
    assert!(err.ends_with("has no project.json"), "{err}");
}

#[test]
fn your_own_command_replaces_everything_and_quotes_the_file() {
    let rig = Rig::new(&["swww"]);
    rig.program("mytool", 0);
    let log = rig.dir.path().join("own.log");
    let pic = rig.file("my pic.png");
    let opts =
        Options { custom_command: format!("echo {{file}} >> '{}'", log.display()), ..Options::default() };
    assert_eq!(rig.wallpapers().apply(&pic, &opts), Ok("your own command".to_owned()));
    assert_eq!(fs::read_to_string(&log).expect("the command ran").trim(), pic);
    assert!(rig.calls().is_empty(), "swww must not be asked");

    // the file is put on the end; bash's `exit` complains about it where dash's does not, `false` never does
    let failing = Options { custom_command: "echo nope >&2; false".into(), ..Options::default() };
    assert_eq!(rig.wallpapers().apply(&pic, &failing), Err("nope".to_owned()));
    let _ = Path::new("");
}

#[test]
fn a_gif_wallpaper_plays_at_the_gif_speed() {
    let rig = Rig::new(&["swww"]);
    let pic = rig.dir.path().join("loop.gif");
    let frames = (0..2).map(|i| {
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([i * 90, 0, 0, 255]));
        image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(100, 1))
    });
    let file = fs::File::create(&pic).expect("a gif");
    image::codecs::gif::GifEncoder::new(file).encode_frames(frames).expect("encoded");
    let opts = Options { gif_speed: Some(2.0), ..Options::default() };
    assert_eq!(rig.wallpapers().apply(&pic.to_string_lossy(), &opts), Ok("swww".to_owned()));
    let calls = rig.calls();
    let cache = rig.dir.path().join("home").join(".cache").join("luminescent").join("gif-speed");
    assert!(calls[0].starts_with(&format!("swww img {}", cache.display())), "{calls:?}");
    let as_made = Options { gif_speed: Some(1.0), ..Options::default() };
    assert_eq!(rig.wallpapers().apply(&pic.to_string_lossy(), &as_made), Ok("swww".to_owned()));
    assert_eq!(rig.calls()[1], format!("swww img {}", pic.display()));
}
