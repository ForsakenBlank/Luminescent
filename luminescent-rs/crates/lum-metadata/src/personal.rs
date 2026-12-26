//! Which metadata says something about you: where you were, with what, when, and who you are. The rest is about the
//! file (its size, its colours) and would only hide that.

use crate::Table;

/// One line of the table, for people: "Camera model", "Pixel 9".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sorted {
    /// What says something about you, places first.
    pub personal: Vec<Row>,
    pub facts: Vec<Row>,
    /// It says where it was taken.
    pub place: bool,
}

impl Sorted {
    /// "3 of 9 fields say something about you."
    pub fn summary(&self) -> String {
        let (n, all) = (self.personal.len(), self.personal.len() + self.facts.len());
        match (n, all) {
            (_, 0) => "No metadata found.".into(),
            (0, 1) => "The 1 field says nothing about you.".into(),
            (0, _) => format!("None of the {all} fields says anything about you."),
            (1, _) => format!("1 of {all} fields says something about you."),
            _ => format!("{n} of {all} fields say something about you."),
        }
    }
}

/// The groups of what is personal, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Place,
    Camera,
    Date,
    Author,
    Software,
    /// Written into the file by hand or by an app, whatever it is.
    Text,
    /// A block of its own that can hold any of these.
    Block,
}

/// What a picture always has or that only says how it is stored. Any other `Image:` row is text somebody put there.
const IMAGE_FACTS: [&str; 25] = [
    "format",
    "size",
    "mode",
    "exif",
    "jfif",
    "jfif_version",
    "jfif_unit",
    "jfif_density",
    "dpi",
    "resolution",
    "aspect",
    "gamma",
    "srgb",
    "transparency",
    "icc_profile",
    "adobe",
    "adobe_transform",
    "progressive",
    "progression",
    "compression",
    "version",
    "background",
    "duration",
    "loop",
    "extension",
];

fn group_of(key: &str) -> Option<Group> {
    let (section, name) = key.split_once(':').unwrap_or(("", key));
    let lower = name.to_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|p| lower.contains(p));
    match section {
        "GPS" => {
            // the version, the map grid and the letters that go with a number say nothing on their own
            let plain = lower.ends_with("ref") || has(&["versionid", "mapdatum", "measuremode", "gpsdop"]);
            return (!plain).then_some(Group::Place);
        }
        "Image" if IMAGE_FACTS.contains(&lower.as_str()) => return None,
        "Image" if has(&["xmp", "photoshop"]) => return Some(Group::Block),
        // of a video only what it is tagged with: `start_time` is no date
        s if (s == "Format" || s.starts_with("Stream")) && !lower.starts_with("tag:") => return None,
        _ => {}
    }
    if name == "GPSInfo" || lower == "exifoffset" {
        return None;
    }
    if has(&["location", "gps"]) {
        Some(Group::Place)
    } else if has(&["makernote", "xmlpacket", "iptcnaa", "imageresources"]) {
        Some(Group::Block)
    } else if has(&["serial", "hostcomputer", "camera"])
        || lower.starts_with("lens")
        || ["make", "model"].iter().any(|m| lower == *m || lower.ends_with(&format!(".{m}")))
    {
        Some(Group::Camera)
    } else if has(&["date", "creation time", "creation_time", "creationtime", "offsettime"]) {
        Some(Group::Date)
    } else if has(&["artist", "author", "copyright", "owner", "creator", "performer", "composer"]) {
        Some(Group::Author)
    } else if has(&["software", "encoder", "encoded_by", "com.android.version"]) {
        Some(Group::Software)
    } else if section == "Image"
        || has(&[
            "comment",
            "description",
            "title",
            "subject",
            "keyword",
            "imageuniqueid",
            "album",
            "synopsis",
        ])
    {
        Some(Group::Text)
    } else {
        None
    }
}

/// `GPS:GPSLatitude` as "GPS latitude", `EXIF:Make` as "Camera make".
fn label_of(key: &str) -> String {
    let name = key.split_once(':').map_or(key, |(_, name)| name);
    let name = name.strip_prefix("tag:").unwrap_or(name);
    let known = match name {
        "Make" => "Camera make",
        "Model" => "Camera model",
        "BodySerialNumber" => "Camera serial number",
        "HostComputer" => "Computer",
        "DateTimeOriginal" => "Taken",
        "DateTimeDigitized" => "Digitised",
        "DateTime" => "Changed",
        "Artist" => "Author",
        "exif" => "EXIF block",
        "xmp" => "XMP block",
        "photoshop" => "Photoshop block",
        "icc_profile" => "Colour profile",
        "dpi" => "DPI",
        "creation_time" => "Created",
        "com.apple.quicktime.location.ISO6709" => "Location",
        _ => "",
    };
    if known.is_empty() { spaced(name) } else { known.to_owned() }
}

/// "GPSDateStamp" as "GPS date stamp" and "jfif_unit" as "Jfif unit".
fn spaced(name: &str) -> String {
    let chars: Vec<char> = name.chars().map(|c| if c == '_' { ' ' } else { c }).collect();
    let lower = |i: usize| chars.get(i).is_some_and(|c| c.is_lowercase());
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let after = i.checked_sub(1).map(|b| chars[b]);
        let starts = c.is_uppercase()
            && after
                .is_some_and(|b| b.is_lowercase() || b.is_numeric() || (b.is_uppercase() && lower(i + 1)));
        if starts {
            out.push(' ');
        }
        if i == 0 {
            out.extend(c.to_uppercase());
        } else if (starts || after == Some(' ')) && lower(i + 1) {
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `(52.0, 30.0, 15.2)` with its `N` as `52° 30' 15.2" N`; anything else as it is.
fn degrees(value: &str, side: Option<&String>) -> String {
    let inside = value.strip_prefix('(').and_then(|v| v.strip_suffix(')')).unwrap_or_default();
    let parts: Option<Vec<f64>> = inside.split(',').map(|n| n.trim().parse().ok()).collect();
    match parts.as_deref() {
        Some([d, m, s]) => {
            let side = side.map(|s| format!(" {s}")).unwrap_or_default();
            format!("{d}° {m}' {s}\"{side}")
        }
        _ => value.to_owned(),
    }
}

/// The table in two parts, what is personal first by what it tells. The error row is in neither.
pub fn sort(table: &Table) -> Sorted {
    let mut personal = Vec::new();
    let mut facts = Vec::new();
    for (key, value) in table.iter().filter(|(k, _)| !k.starts_with('_')) {
        let value = match key.as_str() {
            "GPS:GPSLatitude" | "GPS:GPSLongitude" => degrees(value, table.get(&format!("{key}Ref"))),
            _ => value.clone(),
        };
        let row = Row { label: label_of(key), value };
        match group_of(key) {
            Some(group) => personal.push((group, row)),
            None => facts.push(row),
        }
    }
    let place = personal.iter().any(|(group, _)| *group == Group::Place);
    // stable: the alphabet within a group
    personal.sort_by_key(|(group, _)| *group);
    Sorted { personal: personal.into_iter().map(|(_, row)| row).collect(), facts, place }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[(&str, &str)]) -> Table {
        rows.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn labels(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.label.as_str()).collect()
    }

    #[test]
    fn a_phone_photo_says_where_with_what_and_when() {
        let sorted = sort(&table(&[
            ("EXIF:Software", "HDR+ 1.0"),
            ("EXIF:Make", "Google"),
            ("EXIF:BodySerialNumber", "12345"),
            ("EXIF:DateTimeOriginal", "2026:12:01 10:00:00"),
            ("EXIF:ExposureTime", "0.01"),
            ("EXIF:GPSInfo", "842"),
            ("EXIF:Orientation", "1"),
            ("EXIF:XResolution", "72.0"),
            ("GPS:GPSLatitude", "(52.0, 30.0, 15.2)"),
            ("GPS:GPSLatitudeRef", "N"),
            ("GPS:GPSVersionID", "b'\\x02'"),
            ("Image:jfif_unit", "0"),
            ("Image:size", "40x20"),
        ]));
        assert_eq!(
            labels(&sorted.personal),
            ["GPS latitude", "Camera serial number", "Camera make", "Taken", "Software"]
        );
        assert_eq!(sorted.personal[0].value, "52° 30' 15.2\" N");
        assert!(sorted.place);
        assert!(labels(&sorted.facts).contains(&"Exposure time"));
        assert!(labels(&sorted.facts).contains(&"Jfif unit"));
        assert_eq!(sorted.summary(), "5 of 13 fields say something about you.");
    }

    #[test]
    fn text_somebody_put_into_a_picture_is_personal_whatever_it_is_called() {
        let sorted = sort(&table(&[
            ("Image:format", "PNG"),
            ("Image:parameters", "a cat, by Ada"),
            ("Image:Creation Time", "today"),
            ("Image:xmp", "<900 bytes>"),
        ]));
        assert_eq!(labels(&sorted.personal), ["Creation time", "Parameters", "XMP block"]);
        assert!(!sorted.place);
    }

    #[test]
    fn a_video_is_judged_by_its_tags() {
        let sorted = sort(&table(&[
            ("Format:duration", "3.0"),
            ("Format:tag:com.apple.quicktime.location.ISO6709", "+52.5+013.4/"),
            ("Format:tag:com.apple.quicktime.model", "iPhone"),
            ("Format:tag:creation_time", "2026"),
            ("Format:tag:major_brand", "qt"),
            ("Stream0:start_time", "0"),
            ("Stream0:tag:handler_name", "VideoHandler"),
        ]));
        assert_eq!(sorted.personal.len(), 3);
        assert_eq!(sorted.personal[0].label, "Location");
        assert_eq!(sorted.facts.len(), 4);
    }

    #[test]
    fn the_summary_counts_in_words_that_fit() {
        assert_eq!(sort(&table(&[("_error", "x")])).summary(), "No metadata found.");
        assert_eq!(sort(&table(&[("Image:size", "x")])).summary(), "The 1 field says nothing about you.");
        let two = [("Image:size", "x"), ("Image:mode", "x")];
        assert_eq!(sort(&table(&two)).summary(), "None of the 2 fields says anything about you.");
        let one = [("Image:size", "x"), ("EXIF:Make", "x")];
        assert_eq!(sort(&table(&one)).summary(), "1 of 2 fields says something about you.");
    }
}
