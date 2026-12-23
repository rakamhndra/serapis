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

/// Validate an HTTPS manifest URL for the optional Channel v2 source.
pub fn validate_channel_manifest_url(input: &str) -> Result<String, String> {
    if input.is_empty() {
        return Err("channel URL is required".to_owned());
    }
    if input.chars().any(char::is_whitespace) {
        return Err("channel URL must not contain whitespace".to_owned());
    }
    if !input
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
    {
        return Err("channel URL must use HTTPS".to_owned());
    }
    let authority = input
        .get(8..)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or("");
    if authority.is_empty() {
        return Err("channel URL needs a host".to_owned());
    }
    if authority.contains(['@', '?', '#', '\\']) {
        return Err("channel URL needs a host".to_owned());
    }
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = bracketed.split_once(']') else {
            return Err("channel URL has invalid IPv6 host".to_owned());
        };
        if ipv6.parse::<std::net::Ipv6Addr>().is_err() {
            return Err("channel URL has invalid IPv6 host".to_owned());
        }
        if !tail.is_empty() {
            let Some(port) = tail.strip_prefix(':') else {
                return Err("channel URL has invalid port".to_owned());
            };
            if !valid_https_port(port) {
                return Err("channel URL has invalid port".to_owned());
            }
        }
        return Ok(input.to_owned());
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if port.is_some_and(|port| !valid_https_port(port)) {
            return Err("channel URL has invalid port".to_owned());
        }
        host
    };
    if host.is_empty()
        || host.len() > 253
        || host.split('.').any(|label| {
            label.is_empty()
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return Err("channel URL needs a host".to_owned());
    }
    Ok(input.to_owned())
}

fn valid_https_port(port: &str) -> bool {
    !port.is_empty()
        && port.bytes().all(|byte| byte.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|parsed| parsed != 0)
}

/// Persisted launcher settings.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LauncherSettings {
    pub mode: LauncherMode,
    pub phone_tools_dir: Option<PathBuf>,
    pub channel_manifest_url: Option<String>,
}

impl LauncherSettings {
    /// Path of the launcher settings file.
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(LAUNCHER_SETTINGS_FILE)
    }

    /// Load settings, falling back to defaults for a missing or invalid file.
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
        let phone_tools_dir = value
            .get("phone_tools_dir")
            .and_then(serde_json::Value::as_str)
            .filter(|path| !path.trim().is_empty())
            .map(PathBuf::from);
        let channel_manifest_url = value
            .get("channel_manifest_url")
            .and_then(serde_json::Value::as_str)
            .and_then(|url| validate_channel_manifest_url(url).ok());
        Self {
            mode,
            phone_tools_dir,
            channel_manifest_url,
        }
    }

    /// Persist settings atomically under the data directory.
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(data_dir)
            .map_err(|error| format!("cannot create data folder: {error}"))?;
        let path = Self::path(data_dir);
        let mut value = serde_json::json!({
            "mode": self.mode.as_str(),
        });
        if let Some(dir) = &self.phone_tools_dir {
            let Some(dir_text) = dir.to_str() else {
                return Err("phone tools folder is not valid Unicode".to_owned());
            };
            value["phone_tools_dir"] = serde_json::json!(dir_text);
        }
        if let Some(url) = &self.channel_manifest_url {
            value["channel_manifest_url"] = serde_json::json!(url);
        }
        let bytes = serde_json::to_vec_pretty(&value)
            .map_err(|error| format!("cannot encode settings: {error}"))?;
        let temp = data_dir.join(format!("{LAUNCHER_SETTINGS_FILE}.tmp"));
        std::fs::write(&temp, bytes).map_err(|error| format!("cannot write settings: {error}"))?;
        std::fs::rename(&temp, &path).map_err(|error| format!("cannot save settings: {error}"))
    }
}
