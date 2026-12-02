//! App preferences, saved next to the vault as `settings.json`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Terminal font size in points.
    pub font_size: f32,
    /// Copy the selection to the clipboard as soon as a drag-selection ends.
    pub copy_on_select: bool,
    /// Ask before closing a tab whose connection is still open.
    pub confirm_close: bool,
    /// Look for new releases on GitHub soon after start and every few hours.
    pub check_updates: bool,
    /// Offer pre-releases (`v1.2.0-rc.1`) as well.
    pub prerelease_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { font_size: 14.0, copy_on_select: false, confirm_close: true, check_updates: true, prerelease_updates: false }
    }
}

impl Settings {
    pub const MIN_FONT: f32 = 8.0;
    pub const MAX_FONT: f32 = 32.0;

    fn path() -> std::path::PathBuf {
        sshrr_core::paths::config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }
}
