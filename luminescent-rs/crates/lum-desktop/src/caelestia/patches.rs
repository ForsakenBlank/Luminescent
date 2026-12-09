//! The two Caelestia files Luminescent changes in a copy of the shell: a picture in place of the lyrics on the
//! dashboard's media page, and a picture behind the lock screen. Each patch returns `None` when the file is no
//! longer the one it was written for, and the file then stays as installed.

use std::path::Path;

/// The object every patched file adds: it reads the state file and follows it when it changes.
fn reader(state: &Path) -> String {
    format!(
        "
    FileView {{
        path: \"{}\"
        watchChanges: true
        onFileChanged: reload()

        JsonAdapter {{
            id: lum

            property string lyrics_image: \"\"
            property string lock_image: \"\"
            property real lock_blur: 1
        }}
    }}
",
        state.display()
    )
}

/// Takes a file's text and the state file's path; gives the patched text.
pub type Patch = fn(&str, &Path) -> Option<String>;

pub const PATCHED: [(&str, Patch); 2] =
    [("modules/dashboard/media/LyricsAndSelector.qml", lyrics), ("modules/lock/LockSurface.qml", lock)];

fn lyrics(text: &str, state: &Path) -> Option<String> {
    let old = "        LyricList {\n            Layout.fillWidth: true\n            Layout.fillHeight: true\n        }\n";
    let new = "        LyricList {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !lum.lyrics_image
        }

        AnimatedImage {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: !!lum.lyrics_image
            source: lum.lyrics_image ? \"file://\" + lum.lyrics_image : \"\"
            fillMode: Image.PreserveAspectFit
            asynchronous: true
            playing: visible
        }
";
    let anchor = "Item {\n";
    if !text.contains(old) || !text.contains(anchor) || !text.contains("import Quickshell\n") {
        return None;
    }
    let text = text.replacen(old, new, 1);
    let text = text.replacen("import Quickshell\n", "import Quickshell\nimport Quickshell.Io\n", 1);
    Some(text.replacen(anchor, &format!("{anchor}{}", reader(state)), 1))
}

fn lock(text: &str, state: &Path) -> Option<String> {
    let loader = "            sourceComponent: Config.lock.useWallpaper ? wallpaperBackground : screencopyBackground\n";
    let blur = "            blur: 1\n";
    let comp = "    Component {\n        id: screencopyBackground\n";
    let holder = "        id: background\n";
    let all = [loader, blur, comp, holder, "import Quickshell.Wayland\n"];
    if all.iter().any(|s| !text.contains(s)) {
        return None;
    }
    let text = text.replacen(
        loader,
        "            sourceComponent: lum.lock_image ? lumBackground : \
         (Config.lock.useWallpaper ? wallpaperBackground : screencopyBackground)\n",
        1,
    );
    let text = text.replacen(blur, "            blur: lum.lock_blur\n", 1);
    let own = "    Component {
        id: lumBackground

        AnimatedImage {
            source: \"file://\" + lum.lock_image
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
        }
    }

";
    let text = text.replacen(comp, &format!("{own}{comp}"), 1);
    let text =
        text.replacen("import Quickshell.Wayland\n", "import Quickshell.Io\nimport Quickshell.Wayland\n", 1);
    let nested = reader(state).replace("\n    ", "\n        ");
    Some(text.replacen(holder, &format!("{holder}{nested}"), 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_changed_is_left_alone() {
        assert!(lyrics("Item {\n}\n", Path::new("/s.json")).is_none());
        assert!(lock("nothing here", Path::new("/s.json")).is_none());
    }

    #[test]
    fn the_lyrics_patch_adds_the_picture_and_the_reader() {
        let src = "import Quickshell\nItem {\n    ColumnLayout {\n        LyricList {\n            Layout.fillWidth: true\n            Layout.fillHeight: true\n        }\n    }\n}\n";
        let out = lyrics(src, Path::new("/state/caelestia.json")).expect("fits");
        assert!(out.contains("import Quickshell.Io"));
        assert!(out.contains("visible: !lum.lyrics_image"));
        assert!(out.contains("path: \"/state/caelestia.json\""));
    }
}
