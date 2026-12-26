use lum_core::version;
use serde_json::Value;

use crate::net::{Net, NetError};

/// The download for this system, with the name the 1.9.x releases used.
pub const ASSET: &str = if cfg!(windows) { "Luminescent-windows.zip" } else { "Luminescent-linux.tar.gz" };

/// One published release, as the Settings list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Release {
    pub tag: String,
    pub name: String,
    /// `2026-12-10`
    pub date: String,
    pub notes: String,
    /// The download for this system, empty when the release has none.
    pub asset: String,
    /// The SHA-256 GitHub has for that download, empty for an old release.
    pub sha256: String,
    pub url: String,
    pub pre: bool,
}

impl Release {
    fn from_json(d: &Value, asset_name: &str) -> Option<Release> {
        let text = |key: &str| d.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let tag = text("tag_name");
        if tag.is_empty() || d.get("draft").and_then(Value::as_bool).unwrap_or(false) {
            return None;
        }
        let name = Some(text("name")).filter(|n| !n.is_empty()).unwrap_or_else(|| tag.clone());
        let url = Some(text("html_url")).filter(|u| !u.is_empty()).unwrap_or_else(crate::release_page);
        Some(Release {
            name,
            date: text("published_at").chars().take(10).collect(),
            notes: text("body"),
            asset: asset_text(d, asset_name, "browser_download_url"),
            sha256: asset_text(d, asset_name, "digest")
                .strip_prefix("sha256:")
                .unwrap_or_default()
                .to_owned(),
            url,
            pre: d.get("prerelease").and_then(Value::as_bool).unwrap_or(false),
            tag,
        })
    }
}

fn asset_text(release: &Value, asset_name: &str, key: &str) -> String {
    release
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(asset_name))
        .and_then(|a| a.get(key).and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned()
}

/// GitHub's answer for the latest release. `None` when it has no tag.
pub fn parse_latest(body: &[u8], asset_name: &str) -> Result<Option<Release>, NetError> {
    let d: Value = serde_json::from_slice(body).map_err(|e| NetError::Answer(e.to_string()))?;
    Ok(Release::from_json(&d, asset_name))
}

/// GitHub's list of releases, drafts left out, newest version first.
pub fn parse_list(body: &[u8], asset_name: &str) -> Result<Vec<Release>, NetError> {
    let d: Value = serde_json::from_slice(body).map_err(|e| NetError::Answer(e.to_string()))?;
    let mut out: Vec<Release> =
        d.as_array().into_iter().flatten().filter_map(|r| Release::from_json(r, asset_name)).collect();
    out.sort_by_key(|r| std::cmp::Reverse(version::parts(&r.tag)));
    Ok(out)
}

/// Asks for the latest release and returns it when it is newer than `current`. Blocks for up to 15 s, so it
/// runs on a worker thread.
pub fn latest(net: &dyn Net, current: &str) -> Result<Option<Release>, NetError> {
    let release = parse_latest(&net.get(&crate::latest_api())?, ASSET)?;
    Ok(release.filter(|r| version::newer(&r.tag, current)))
}

/// Every published release, newest first. Blocks for up to 15 s.
pub fn list(net: &dyn Net) -> Result<Vec<Release>, NetError> {
    parse_list(&net.get(&crate::all_api())?, ASSET)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[
        {"tag_name": "v1.9.20", "name": "Luminescent v1.9.20", "published_at": "2026-10-01T10:00:00Z",
         "body": "older", "html_url": "https://example.invalid/v1.9.20",
         "assets": [{"name": "Luminescent-linux.tar.gz", "browser_download_url": "https://dl.invalid/old.tar.gz"}]},
        {"tag_name": "v2.0.0", "name": "", "published_at": "2026-12-10T10:00:00Z", "body": "**Rust**",
         "assets": [{"name": "Luminescent-windows.zip", "browser_download_url": "https://dl.invalid/new.zip"},
                    {"name": "Luminescent-linux.tar.gz", "browser_download_url": "https://dl.invalid/new.tar.gz",
                     "digest": "sha256:ab12"}]},
        {"tag_name": "v2.1.0", "draft": true},
        {"tag_name": "v1.9.21", "prerelease": true}
    ]"#;

    #[test]
    fn the_list_is_newest_first_without_drafts() {
        let list = parse_list(LIST.as_bytes(), "Luminescent-linux.tar.gz").unwrap();
        let tags: Vec<&str> = list.iter().map(|r| r.tag.as_str()).collect();
        assert_eq!(tags, ["v2.0.0", "v1.9.21", "v1.9.20"]);
        assert_eq!(list[0].name, "v2.0.0");
        assert_eq!(list[0].date, "2026-12-10");
        assert_eq!(list[0].asset, "https://dl.invalid/new.tar.gz");
        assert_eq!((list[0].sha256.as_str(), list[2].sha256.as_str()), ("ab12", ""));
        assert!(list[0].url.ends_with("/releases/latest"));
        assert!(list[1].pre && list[1].asset.is_empty());
        assert_eq!(list[2].url, "https://example.invalid/v1.9.20");
    }

    #[test]
    fn the_asset_is_the_one_for_this_system() {
        let one = r#"{"tag_name": "v2.0.0", "assets": [
            {"name": "Luminescent-windows.zip", "browser_download_url": "https://dl.invalid/new.zip"}]}"#;
        let release = parse_latest(one.as_bytes(), "Luminescent-windows.zip").unwrap().unwrap();
        assert_eq!(release.asset, "https://dl.invalid/new.zip");
        assert!(parse_latest(one.as_bytes(), "Luminescent-linux.tar.gz").unwrap().unwrap().asset.is_empty());
        assert_eq!(parse_latest(b"{}", ASSET).unwrap(), None);
        assert!(parse_latest(b"<html>", ASSET).is_err());
    }
}
