//! Channel v2 manifest validation and resumable download helpers.
//!
//! The manifest is a single JSON object with schema version 2, provenance origin `self-built-aosp`,
//! an HTTPS URL, a 64 character SHA-256 hex digest, and a positive byte size.
//! The manifest is unsigned metadata, so origin validation checks the declared provenance field
//! and does not replace a cryptographic signature; official distribution still relies on the
//! trusted manifest source.
//! HTTP transport uses the system `curl` executable with argv only, never shell interpolation.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Required channel v2 schema version.
pub const SCHEMA_VERSION: u64 = 2;
/// Required provenance origin for official channel images.
pub const REQUIRED_ORIGIN: &str = "self-built-aosp";

/// Validated channel v2 manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelV2Manifest {
    pub schema_version: u64,
    pub origin: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

/// Manifest validation failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("invalid channel v2 JSON: {0}")]
    Json(String),
    #[error("unsupported channel schema version {0}")]
    SchemaVersion(u64),
    #[error("channel provenance is missing")]
    MissingProvenance,
    #[error("channel provenance origin is missing")]
    MissingOrigin,
    #[error("untrusted channel provenance origin: {0}")]
    UntrustedOrigin(String),
    #[error("channel download URL is missing")]
    MissingUrl,
    #[error("channel download URL is not HTTPS: {0}")]
    NotHttps(String),
    #[error("channel SHA-256 must be 64 hex characters")]
    InvalidSha256,
    #[error("channel expected size must be positive")]
    ZeroSize,
    #[error("cannot read channel manifest {path}: {reason}")]
    Read { path: String, reason: String },
    #[error("cannot fetch channel manifest: {0}")]
    Fetch(String),
}

/// Resumable download action chosen from the `.part` offset and HTTP status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResumePlan {
    Append(u64),
    Restart,
}

/// Download verification or transport failure.
#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("I/O error for {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("download transport failed: {0}")]
    Transport(String),
    #[error("download failed with HTTP status {0}")]
    HttpStatus(u16),
    #[error("download size mismatch: expected {expected}, got {actual}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("download SHA-256 mismatch")]
    DigestMismatch,
}

impl ChannelV2Manifest {
    /// Parse and validate a channel v2 manifest JSON document.
    pub fn from_json(json: &str) -> Result<Self, ManifestError> {
        let json = json.strip_prefix('\u{feff}').unwrap_or(json);
        let value: Value =
            serde_json::from_str(json).map_err(|error| ManifestError::Json(error.to_string()))?;
        let schema_version = value
            .get("schema_version")
            .and_then(Value::as_u64)
            .ok_or(ManifestError::SchemaVersion(0))?;
        if schema_version != SCHEMA_VERSION {
            return Err(ManifestError::SchemaVersion(schema_version));
        }
        let provenance = value
            .get("provenance")
            .ok_or(ManifestError::MissingProvenance)?;
        let origin = provenance
            .get("origin")
            .and_then(Value::as_str)
            .ok_or(ManifestError::MissingOrigin)?;
        if origin != REQUIRED_ORIGIN {
            return Err(ManifestError::UntrustedOrigin(origin.to_owned()));
        }
        let url = value
            .get("url")
            .and_then(Value::as_str)
            .ok_or(ManifestError::MissingUrl)?;
        if !url.to_ascii_lowercase().starts_with("https://") {
            return Err(ManifestError::NotHttps(url.to_owned()));
        }
        let sha256 = value
            .get("sha256")
            .and_then(Value::as_str)
            .ok_or(ManifestError::InvalidSha256)?;
        if !is_sha256_hex(sha256) {
            return Err(ManifestError::InvalidSha256);
        }
        let size = value
            .get("size")
            .and_then(Value::as_u64)
            .ok_or(ManifestError::ZeroSize)?;
        if size == 0 {
            return Err(ManifestError::ZeroSize);
        }
        Ok(Self {
            schema_version,
            origin: origin.to_owned(),
            url: url.to_owned(),
            sha256: sha256.to_ascii_lowercase(),
            size,
        })
    }

    /// Load a manifest from a filesystem path or HTTPS URL.
    pub fn load(reference: &str) -> Result<Self, ManifestError> {
        let json = if reference.to_ascii_lowercase().starts_with("https://") {
            fetch_with_curl(reference).map_err(ManifestError::Fetch)?
        } else if reference.contains("://") {
            return Err(ManifestError::Fetch(format!(
                "channel manifest URL is not HTTPS: {reference}"
            )));
        } else {
            std::fs::read_to_string(reference).map_err(|source| ManifestError::Read {
                path: reference.to_owned(),
                reason: source.to_string(),
            })?
        };
        Self::from_json(&json)
    }
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn fetch_with_curl(url: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args([
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--globoff",
            "--connect-timeout",
            "15",
            "--max-time",
            "60",
            "--max-filesize",
            "1048576",
        ])
        .arg(url)
        .output()
        .map_err(|error| format!("cannot run curl: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "curl exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("manifest is not UTF-8: {error}"))
}

/// Return the HTTP Range header value for a non-zero resume offset.
pub fn range_header(offset: u64) -> Option<String> {
    (offset > 0).then(|| format!("bytes={offset}-"))
}

/// Decide whether a response appends to the `.part` file or restarts it.
pub fn plan_resume(offset: u64, status: u16) -> Result<ResumePlan, DownloadError> {
    match status {
        206 if offset > 0 => Ok(ResumePlan::Append(offset)),
        200 | 206 => Ok(ResumePlan::Restart),
        other => Err(DownloadError::HttpStatus(other)),
    }
}

/// Byte offset of an existing `.part` file, or zero when absent.
pub fn existing_part_len(part: &Path) -> Result<u64, DownloadError> {
    match std::fs::metadata(part) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(source) => Err(DownloadError::Io {
            path: part.display().to_string(),
            source,
        }),
    }
}

/// Reject a final size that differs from the manifest expectation.
pub fn validate_size(expected: u64, actual: u64) -> Result<(), DownloadError> {
    if expected == actual {
        Ok(())
    } else {
        Err(DownloadError::SizeMismatch { expected, actual })
    }
}

/// Verify a completed file's size and SHA-256 digest.
pub fn verify_file(
    path: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), DownloadError> {
    let metadata = std::fs::metadata(path).map_err(|source| DownloadError::Io {
        path: path.display().to_string(),
        source,
    })?;
    validate_size(expected_size, metadata.len())?;
    let mut file = File::open(path).map_err(|source| DownloadError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(source) => {
                return Err(DownloadError::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        };
        let Some(chunk) = buffer.get(..read) else {
            return Err(DownloadError::Transport(
                "read exceeded the buffer length".to_owned(),
            ));
        };
        hasher.update(chunk);
    }
    let digest = format!("{:x}", hasher.finalize());
    if digest.eq_ignore_ascii_case(expected_sha256) {
        Ok(())
    } else {
        Err(DownloadError::DigestMismatch)
    }
}

/// Path of the resumable sibling file for `target`.
pub fn part_path(target: &Path) -> PathBuf {
    let mut name = target
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "image".into());
    name.push(".part");
    target.with_file_name(name)
}

/// Download a channel v2 image with Range resume, verify it, then rename it into `target`.
pub fn download_resumable(
    manifest: &ChannelV2Manifest,
    target: &Path,
) -> Result<(), DownloadError> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|source| DownloadError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }
    let part = part_path(target);
    let mut offset = existing_part_len(&part)?;
    if offset > manifest.size {
        remove_if_exists(&part);
        offset = 0;
    }
    if offset == manifest.size && offset > 0 {
        match verify_file(&part, manifest.size, &manifest.sha256) {
            Ok(()) => return rename_into_target(&part, target),
            Err(DownloadError::DigestMismatch) => {
                remove_if_exists(&part);
                offset = 0;
            }
            Err(error) => return Err(error),
        }
    }
    let response = response_path(&part);
    remove_if_exists(&response);
    let mut command = Command::new("curl");
    command.args([
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--globoff",
        "--connect-timeout",
        "15",
        "--speed-limit",
        "1024",
        "--speed-time",
        "30",
        "--max-time",
        "3600",
        "--max-filesize",
    ]);
    command.arg(manifest.size.to_string());
    command.args(["--output"]);
    command.arg(&response);
    command.args(["--write-out", "%{http_code}"]);
    if let Some(range) = range_header(offset) {
        command.args(["--header"]).arg(format!("Range: {range}"));
    }
    command.arg(&manifest.url);
    let output = command
        .output()
        .map_err(|error| DownloadError::Transport(format!("cannot run curl: {error}")))?;
    if !output.status.success() {
        if let Ok(status) = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<u16>()
        {
            if let Ok(plan) = plan_resume(offset, status) {
                let _ = match plan {
                    ResumePlan::Append(_) => append_file(&response, &part),
                    ResumePlan::Restart => restart_file(&response, &part),
                };
            }
        }
        remove_if_exists(&response);
        return Err(DownloadError::Transport(format!(
            "curl exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let status_text = String::from_utf8_lossy(&output.stdout);
    let status = match status_text.trim().parse::<u16>() {
        Ok(status) => status,
        Err(_) => {
            let error = DownloadError::Transport(format!("invalid HTTP status {status_text:?}"));
            remove_if_exists(&response);
            return Err(error);
        }
    };
    let plan = match plan_resume(offset, status) {
        Ok(plan) => plan,
        Err(error) => {
            remove_if_exists(&response);
            if matches!(error, DownloadError::HttpStatus(code) if (400..500).contains(&code)) {
                remove_if_exists(&part);
            }
            return Err(error);
        }
    };
    let applied = match plan {
        ResumePlan::Append(_) => append_file(&response, &part),
        ResumePlan::Restart => restart_file(&response, &part),
    };
    remove_if_exists(&response);
    applied?;
    match verify_file(&part, manifest.size, &manifest.sha256) {
        Ok(()) => rename_into_target(&part, target),
        Err(error) => {
            if matches!(error, DownloadError::DigestMismatch) {
                remove_if_exists(&part);
            }
            Err(error)
        }
    }
}

fn response_path(part: &Path) -> PathBuf {
    let mut name = part
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "image.part".into());
    name.push(".download");
    part.with_file_name(name)
}

fn append_file(response: &Path, part: &Path) -> Result<(), DownloadError> {
    let mut source = File::open(response).map_err(|source| DownloadError::Io {
        path: response.display().to_string(),
        source,
    })?;
    let mut destination = OpenOptions::new()
        .create(true)
        .append(true)
        .open(part)
        .map_err(|source| DownloadError::Io {
            path: part.display().to_string(),
            source,
        })?;
    io::copy(&mut source, &mut destination).map_err(|source| DownloadError::Io {
        path: part.display().to_string(),
        source,
    })?;
    destination.flush().map_err(|source| DownloadError::Io {
        path: part.display().to_string(),
        source,
    })
}

fn restart_file(response: &Path, part: &Path) -> Result<(), DownloadError> {
    remove_if_exists(part);
    std::fs::rename(response, part).map_err(|source| DownloadError::Io {
        path: part.display().to_string(),
        source,
    })
}

fn rename_into_target(part: &Path, target: &Path) -> Result<(), DownloadError> {
    std::fs::rename(part, target).map_err(|source| DownloadError::Io {
        path: target.display().to_string(),
        source,
    })
}

fn remove_if_exists(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        if error.kind() != io::ErrorKind::NotFound {
            // Cleanup is best effort; the caller still reports the primary operation result.
        }
    }
}
