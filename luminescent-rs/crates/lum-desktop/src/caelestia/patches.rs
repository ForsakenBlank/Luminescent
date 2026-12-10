//! The Caelestia files Luminescent changes in a copy of the shell: a picture in place of the lyrics on the
//! dashboard's media page, a picture behind the lock screen (both played at the GIF speed), and a glow in the
//! theme's colour around the bar, the panels, the launcher and the notifications. Each patch returns `None` when
//! the file is no longer the one it was written for, and the file then stays as installed.

use std::path::Path;

use regex::Regex;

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
            property real gif_speed: 1
            property bool glow: false
            property string glow_colour: \"#000000\"
            property real glow_strength: 0.5
        }}
    }}
",
        state.display()
    )
}

/// The reader with its first line at `indent` (it is made for four spaces).
fn reader_at(state: &Path, indent: &str) -> String {
    reader(state).replace("\n    ", &format!("\n{indent}"))
}

/// Takes a file's text and the state file's path; gives the patched text.
pub type Patch = fn(&str, &Path) -> Option<String>;

/// What each patch is for, the file it changes and how. A part can be in one of several files (Caelestia moved
/// its drawers' background from `Drawers.qml` to `ContentWindow.qml`); one of them fitting is enough.
pub const PATCHED: [(&str, &str, Patch); 4] = [
    ("lyrics", "modules/dashboard/media/LyricsAndSelector.qml", lyrics),
    ("lock", "modules/lock/LockSurface.qml", lock),
    ("glow", "modules/drawers/Drawers.qml", glow),
    ("glow", "modules/drawers/ContentWindow.qml", glow),
];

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
            playing: visible && lum.gif_speed > 0
            speed: lum.gif_speed > 0 ? lum.gif_speed : 1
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
            playing: lum.gif_speed > 0
            speed: lum.gif_speed > 0 ? lum.gif_speed : 1
        }
    }

";
    let text = text.replacen(comp, &format!("{own}{comp}"), 1);
    let text =
        text.replacen("import Quickshell.Wayland\n", "import Quickshell.Io\nimport Quickshell.Wayland\n", 1);
    let nested = reader_at(state, "        ");
    Some(text.replacen(holder, &format!("{holder}{nested}"), 1))
}

/// Caelestia draws a soft shadow under its bar, panels, launcher and notifications with one `MultiEffect`; with the
/// glow on, that shadow takes the theme's glow colour and spreads further (no offset, so it is all round).
fn glow(text: &str, state: &Path) -> Option<String> {
    let shadow = Regex::new(
        r"(?m)^([ \t]*)blurMax: 15\n([ \t]*)shadowColor: Qt\.alpha\(Colours\.palette\.m3shadow, ([^\n]+)\)\n",
    )
    .expect("a fixed pattern");
    let found = shadow.captures(text)?;
    if !text.contains("import Quickshell\n") {
        return None;
    }
    let whole = found.get(0)?;
    let (indent, alpha) = (found.get(1)?.as_str(), found.get(3)?.as_str());
    let effect = text[..whole.start()].rfind("layer.effect: MultiEffect {")?;
    let line_start = text[..effect].rfind('\n').map_or(0, |i| i + 1);
    let outer = &text[line_start..effect];
    if !outer.chars().all(|c| c == ' ' || c == '\t') {
        return None;
    }
    let new_shadow = format!(
        "{indent}blurMax: lum.glow ? Math.round(15 + 45 * lum.glow_strength) : 15\n\
         {indent}shadowColor: lum.glow ? Qt.alpha(lum.glow_colour, (0.35 + 0.6 * lum.glow_strength) * Math.min(1, ({alpha}) / 0.7)) : Qt.alpha(Colours.palette.m3shadow, {alpha})\n"
    );
    let mut out = String::with_capacity(text.len() + 600);
    out.push_str(&text[..line_start]);
    out.push_str(reader_at(state, outer).trim_start_matches('\n'));
    out.push('\n');
    out.push_str(&text[line_start..whole.start()]);
    out.push_str(&new_shadow);
    out.push_str(&text[whole.end()..]);
    Some(out.replacen("import Quickshell\n", "import Quickshell\nimport Quickshell.Io\n", 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_changed_is_left_alone() {
        assert!(lyrics("Item {\n}\n", Path::new("/s.json")).is_none());
        assert!(lock("nothing here", Path::new("/s.json")).is_none());
        assert!(glow("import Quickshell\nItem {\n}\n", Path::new("/s.json")).is_none());
    }

    /// The drawers of Caelestia 1.x (`Drawers.qml`) and of newer versions (`ContentWindow.qml`), cut down.
    const OLD_DRAWERS: &str = "import Quickshell\nimport QtQuick.Effects\n\nVariants {\n    Scope {\n        StyledWindow {\n            Item {\n                anchors.fill: parent\n                layer.enabled: true\n                layer.effect: MultiEffect {\n                    shadowEnabled: true\n                    blurMax: 15\n                    shadowColor: Qt.alpha(Colours.palette.m3shadow, 0.7)\n                }\n\n                Border {}\n            }\n        }\n    }\n}\n";
    const NEW_CONTENT: &str = "import QtQuick.Effects\nimport Quickshell\nimport Quickshell.Hyprland\n\nStyledWindow {\n    id: root\n\n    Item {\n        anchors.fill: parent\n        layer.enabled: true\n        layer.effect: MultiEffect {\n            shadowEnabled: true\n            blurMax: 15\n            shadowColor: Qt.alpha(Colours.palette.m3shadow, Math.max(0, root.shadowOpacity))\n        }\n    }\n}\n";

    #[test]
    fn the_glow_fits_old_and_new_drawers() {
        for src in [OLD_DRAWERS, NEW_CONTENT] {
            let out = glow(src, Path::new("/state/caelestia.json")).expect("fits");
            assert!(out.contains("import Quickshell\nimport Quickshell.Io\n"), "{out}");
            assert!(
                out.contains("blurMax: lum.glow ? Math.round(15 + 45 * lum.glow_strength) : 15"),
                "{out}"
            );
            assert!(out.contains("path: \"/state/caelestia.json\""), "{out}");
            assert!(out.contains("property bool glow: false"), "{out}");
            assert_eq!(out.matches("layer.effect: MultiEffect {").count(), 1);
            // the reader sits in the item that has the effect, at the effect's indent
            let reader = out.find("FileView {").expect("a reader");
            assert!(reader < out.find("layer.effect").expect("the effect"));
        }
        let new = glow(NEW_CONTENT, Path::new("/s.json")).expect("fits");
        assert!(new.contains("Math.min(1, (Math.max(0, root.shadowOpacity)) / 0.7)"), "{new}");
        assert!(
            new.contains(": Qt.alpha(Colours.palette.m3shadow, Math.max(0, root.shadowOpacity))"),
            "{new}"
        );
        assert!(new.contains("\n        FileView {\n            path:"), "{new}");
    }

    #[test]
    fn pictures_follow_the_gif_speed() {
        let src = "import Quickshell\nItem {\n    ColumnLayout {\n        LyricList {\n            Layout.fillWidth: true\n            Layout.fillHeight: true\n        }\n    }\n}\n";
        let out = lyrics(src, Path::new("/s.json")).expect("fits");
        assert!(out.contains("speed: lum.gif_speed > 0 ? lum.gif_speed : 1"));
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
