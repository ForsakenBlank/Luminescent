//! What Hyprland had before a theme or the glass changed it, on disk for as long as this Hyprland runs. It goes back
//! when Luminescent quits; after a crash the next start finds it here. Without it that start took the theme's own
//! borders and blur for yours, and a theme without any "put back" the last one's.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// Which Hyprland these are from: another one started with your config as it is.
    pub hyprland: String,
    #[serde(default)]
    pub borders: BTreeMap<String, String>,
    #[serde(default)]
    pub decoration: BTreeMap<String, f64>,
}

fn file(hypr: &lum_hypr::Hypr) -> Option<PathBuf> {
    Some(hypr.names().fifo.parent()?.join("desktop-before.json"))
}

pub fn read(hypr: &lum_hypr::Hypr) -> Kept {
    let text = file(hypr).and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let kept: Kept = serde_json::from_str(&text).unwrap_or_default();
    if kept.hyprland == hypr.instance() { kept } else { Kept::default() }
}

/// Writes it, or takes the file away when there is nothing to remember.
pub fn write(hypr: &lum_hypr::Hypr, kept: &Kept) {
    let Some(path) = file(hypr) else { return };
    let done = if kept.borders.is_empty() && kept.decoration.is_empty() {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    } else {
        let text = serde_json::to_string(kept).unwrap_or_default();
        path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, text))
    };
    if let Err(e) = done {
        tracing::warn!("could not keep what Hyprland had in {}: {e}", path.display());
    }
}
