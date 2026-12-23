//! Persistent launcher settings shared by `--setup` and the Settings tab.

use std::path::{Path, PathBuf};

/// File name under the data directory.
pub const LAUNCHER_SETTINGS_FILE: &str = "launcher-settings.json";

/// The user's selected launcher mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LauncherMode {
    #[default]
    CustomAosp,
    MyPhone,
}

/// Backward-compatible alias for the persisted launcher mode.
pub type DeviceMode = LauncherMode;

impl LauncherMode {
    /// Stable persistence value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CustomAosp => "custom_aosp",
            Self::MyPhone => "my_phone",
        }
    }

    /// Parse a persisted value, returning `None` for unknown strings.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "custom_aosp" => Some(Self::CustomAosp),
            "my_phone" => Some(Self::MyPhone),
            _ => None,
        }
    }

    /// Concise card label.
    pub fn label(self) -> &'static str {
        match self {
            Self::CustomAosp => "Custom AOSP",
            Self::MyPhone => "My Phone",
        }
    }
}

/// Persisted launcher settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LauncherSettings {
    pub mode: LauncherMode,
}

impl LauncherSettings {
    /// Path of the launcher settings file.
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(LAUNCHER_SETTINGS_FILE)
    }

    /// Load settings, falling back to `Custom AOSP` for a missing or invalid file.
    pub fn load(data_dir: &Path) -> Self {
        let Ok(text) = std::fs::read_to_string(Self::path(data_dir)) else {
            return Self::default();
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return Self::default();
        };
        let mode = value
            .get("mode")
            .and_then(serde_json::Value::as_str)
            .and_then(LauncherMode::parse)
            .unwrap_or_default();
        Self { mode }
    }

    /// Persist settings atomically under the data directory.
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(data_dir)
            .map_err(|error| format!("cannot create data folder: {error}"))?;
        let path = Self::path(data_dir);
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "mode": self.mode.as_str(),
        }))
        .map_err(|error| format!("cannot encode settings: {error}"))?;
        let temp = data_dir.join(format!("{LAUNCHER_SETTINGS_FILE}.tmp"));
        std::fs::write(&temp, bytes).map_err(|error| format!("cannot write settings: {error}"))?;
        std::fs::rename(&temp, &path).map_err(|error| format!("cannot save settings: {error}"))
    }
}
