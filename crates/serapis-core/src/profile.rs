//! Device profiles: one JSON file per device shape.
//!
//! The schema and its rules are in `profiles/README.md`. A profile never stores a host path, so
//! the same file works on any machine; unknown keys are rejected for the same reason.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub refresh: u32,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Resources {
    pub vcpus: u8,
    pub memory_mb: u32,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub display: Display,
    pub resources: Resources,
    pub gpu_mode: GpuMode,
    pub snapshot_ok: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GpuMode {
    Host,
    Guest,
    None,
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("invalid profile JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("cannot read profile {path:?}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("profile named {name:?} breaks a rule: {reason}")]
    Rule { name: String, reason: &'static str },
}

impl Profile {
    /// Parse and validate a profile from a JSON string.
    ///
    /// The rule "the name must match the file name" cannot be checked here because there is no
    /// file name. [`Profile::from_file`] is the production entry point and enforces it.
    pub fn from_json(json: &str) -> Result<Self, ProfileError> {
        let profile: Profile = serde_json::from_str(json)?;
        profile.check()?;
        Ok(profile)
    }

    /// Read a profile from disk and enforce every rule, including the file-name rule.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, ProfileError> {
        let path = path.as_ref();
        let json = fs::read_to_string(path).map_err(|source| ProfileError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let profile: Profile = Self::from_json(&json)?;
        profile.check_file_name(path)?;
        Ok(profile)
    }

    fn check(&self) -> Result<(), ProfileError> {
        let valid = !self.name.is_empty()
            && self
                .name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
        if !valid {
            return Err(ProfileError::Rule {
                name: self.name.clone(),
                reason: "name must use lowercase letters, digits, '-' or '_'",
            });
        }
        if self.snapshot_ok && self.gpu_mode != GpuMode::Guest {
            return Err(ProfileError::Rule {
                name: self.name.clone(),
                reason: "snapshot is valid only with gpu_mode=guest (ADR-0005)",
            });
        }
        if self.resources.vcpus == 0 {
            return Err(ProfileError::Rule {
                name: self.name.clone(),
                reason: "vcpus must not be zero",
            });
        }
        Ok(())
    }

    fn check_file_name(&self, path: &Path) -> Result<(), ProfileError> {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if stem == self.name {
            return Ok(());
        }
        Err(ProfileError::Rule {
            name: self.name.clone(),
            reason: "name must match the file name (profiles/README.md rule 1)",
        })
    }

    /// The legal file name for this profile.
    pub fn file_name(&self) -> String {
        format!("{}.json", self.name)
    }
}
