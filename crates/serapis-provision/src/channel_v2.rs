//! Channel v2 manifest validation and resumable download helpers.
//!
//! The manifest is a single JSON object with schema version 2, an allowed provenance origin
//! (`self-built-aosp` or `aosp-ci-mirror`), an HTTPS URL, a 64 character SHA-256 hex digest, and
//! a positive byte size.
//! The manifest is unsigned metadata, so origin validation checks the declared provenance fields
//! and does not replace a cryptographic signature; official distribution still relies on the
//! trusted manifest source.
//! HTTP transport uses the system `curl` executable with argv only, never shell interpolation.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Required channel v2 schema version.
pub const SCHEMA_VERSION: u64 = 2;
/// Provenance origin for in-house AOSP builds.
pub const REQUIRED_ORIGIN: &str = "self-built-aosp";
/// Provenance origin for mirrored AOSP CI vendor image archives.
pub const MIRROR_ORIGIN: &str = "aosp-ci-mirror";
/// Provenance origins accepted by the official channel v2 manifest.
pub const ALLOWED_ORIGINS: &[&str] = &[REQUIRED_ORIGIN, MIRROR_ORIGIN];
/// Built-in GitHub Releases Channel v2 manifest endpoint used by the launcher.
///
/// This single repository-owned release URL replaces user-supplied manifest input in Setup
/// and Settings. Update this one line when the live repository or manifest path moves.
pub const DEFAULT_CHANNEL_V2_MANIFEST_URL: &str =
    "https://github.com/rakamhndra/serapis-images/releases/latest/download/channel-v2.json";

/// Validated channel v2 manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelV2Manifest {
    pub schema_version: u64,
    pub origin: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub aosp_build_id: Option<String>,
    pub aosp_target: Option<String>,
    pub upstream_url: Option<String>,
    pub kernel_source: Option<String>,
    pub ci_branch: Option<String>,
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
    #[error("aosp-ci-mirror provenance requires aosp_build_id")]
    MissingAospBuildId,
    #[error("aosp-ci-mirror aosp_build_id must be a digits-only string: {0}")]
    InvalidAospBuildId(String),
    #[error("aosp-ci-mirror provenance requires aosp_target")]
    MissingAospTarget,
    #[error("aosp-ci-mirror provenance requires upstream_url")]
    MissingUpstreamUrl,
    #[error("aosp-ci-mirror upstream_url is not HTTPS: {0}")]
    NotHttpsUpstreamUrl(String),
    #[error("aosp-ci-mirror provenance requires kernel_source")]
    MissingKernelSource,
    #[error("aosp-ci-mirror kernel_source is not HTTPS: {0}")]
    NotHttpsKernelSource(String),
    #[error("aosp-ci-mirror ci_branch must be a non-empty string")]
    InvalidCiBranch,
    #[error("channel manifest is unavailable (HTTP 403)")]
    ManifestForbidden,
    #[error("channel manifest is unavailable (HTTP 404)")]
    ManifestNotFound,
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

impl ManifestError {
    /// Whether a manifest fetch failed because the remote channel or image is unavailable.
    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::ManifestForbidden | Self::ManifestNotFound)
    }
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
    #[error("download cancelled")]
    Cancelled,
}

impl DownloadError {
    /// Whether the download failed because the remote image is unavailable.
    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::HttpStatus(403 | 404))
    }
}

/// Live byte progress for resumable image downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

impl DownloadProgress {
    /// Percentage clamped to `0..=100`, or zero when the total is unknown.
    pub fn percent(&self) -> u8 {
        progress_percent(self.downloaded_bytes, self.total_bytes)
    }
}

/// Percentage clamped to `0..=100`, or zero when the total is unknown.
pub fn progress_percent(downloaded: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    if downloaded >= total {
        return 100;
    }
    let numerator = u128::from(downloaded).saturating_mul(100);
    let value = numerator / u128::from(total);
    u8::try_from(value).unwrap_or(100)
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
        let (aosp_build_id, aosp_target, upstream_url, kernel_source, ci_branch) = match origin {
            REQUIRED_ORIGIN => (None, None, None, None, None),
            MIRROR_ORIGIN => {
                let mirror = validate_mirror_provenance(provenance)?;
                (
                    Some(mirror.aosp_build_id),
                    Some(mirror.aosp_target),
                    Some(mirror.upstream_url),
                    Some(mirror.kernel_source),
                    mirror.ci_branch,
                )
            }
            _ => return Err(ManifestError::UntrustedOrigin(origin.to_owned())),
        };
        let url = value
            .get("url")
            .and_then(Value::as_str)
            .ok_or(ManifestError::MissingUrl)?;
        if !is_https_url(url) {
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
            aosp_build_id,
            aosp_target,
            upstream_url,
            kernel_source,
            ci_branch,
        })
    }

    /// Load a manifest from a filesystem path or HTTPS URL.
    pub fn load(reference: &str) -> Result<Self, ManifestError> {
        let json = if reference.to_ascii_lowercase().starts_with("https://") {
            fetch_with_curl(reference)?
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

fn is_https_url(value: &str) -> bool {
    if value.chars().any(char::is_whitespace) {
        return false;
    }
    let lower = value.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.is_empty()
}

struct MirrorProvenance {
    aosp_build_id: String,
    aosp_target: String,
    upstream_url: String,
    kernel_source: String,
    ci_branch: Option<String>,
}

fn validate_mirror_provenance(provenance: &Value) -> Result<MirrorProvenance, ManifestError> {
    let build_id = match provenance.get("aosp_build_id") {
        None | Some(Value::Null) => return Err(ManifestError::MissingAospBuildId),
        Some(value) => value
            .as_str()
            .ok_or_else(|| ManifestError::InvalidAospBuildId("not a string".to_owned()))?,
    };
    if build_id.is_empty() || !build_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ManifestError::InvalidAospBuildId(build_id.to_owned()));
    }
    let aosp_target = provenance
        .get("aosp_target")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or(ManifestError::MissingAospTarget)?;
    let upstream_url = provenance
        .get("upstream_url")
        .and_then(Value::as_str)
        .ok_or(ManifestError::MissingUpstreamUrl)?;
    if upstream_url.trim().is_empty() {
        return Err(ManifestError::MissingUpstreamUrl);
    }
    if !is_https_url(upstream_url) {
        return Err(ManifestError::NotHttpsUpstreamUrl(upstream_url.to_owned()));
    }
    let kernel_source = provenance
        .get("kernel_source")
        .and_then(Value::as_str)
        .ok_or(ManifestError::MissingKernelSource)?;
    if kernel_source.trim().is_empty() {
        return Err(ManifestError::MissingKernelSource);
    }
    if !is_https_url(kernel_source) {
        return Err(ManifestError::NotHttpsKernelSource(
            kernel_source.to_owned(),
        ));
    }
    let ci_branch = match provenance.get("ci_branch") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.to_owned()),
        Some(_) => return Err(ManifestError::InvalidCiBranch),
    };
    Ok(MirrorProvenance {
        aosp_build_id: build_id.to_owned(),
        aosp_target: aosp_target.to_owned(),
        upstream_url: upstream_url.to_owned(),
        kernel_source: kernel_source.to_owned(),
        ci_branch,
    })
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn fetch_with_curl(url: &str) -> Result<String, ManifestError> {
    let mut command = Command::new("curl");
    command
        .args([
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
            "--write-out",
            "\n%{http_code}",
        ])
        .arg(url);
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|error| ManifestError::Fetch(format!("cannot run curl: {error}")))?;
    if !output.status.success() {
        return Err(ManifestError::Fetch(format!(
            "curl exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let stdout = String::from_utf8(output.stdout)
        .map_err(|error| ManifestError::Fetch(format!("manifest is not UTF-8: {error}")))?;
    let (body, status) = stdout
        .rsplit_once('\n')
        .ok_or_else(|| ManifestError::Fetch("missing HTTP status from curl".to_owned()))?;
    let status = status
        .trim()
        .parse::<u16>()
        .map_err(|_| ManifestError::Fetch(format!("invalid HTTP status from curl: {status:?}")))?;
    classify_manifest_response(status, body)
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command) {}

fn classify_manifest_response(status: u16, body: &str) -> Result<String, ManifestError> {
    match status {
        403 => Err(ManifestError::ManifestForbidden),
        404 => Err(ManifestError::ManifestNotFound),
        200..=299 => Ok(body.to_owned()),
        other => Err(ManifestError::Fetch(format!(
            "manifest returned HTTP status {other}"
        ))),
    }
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
    verify_sha256(path, expected_sha256)
}

/// Compute a file's lowercase hex SHA-256 digest.
pub fn sha256_file(path: &Path) -> Result<String, DownloadError> {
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
    Ok(format!("{:x}", hasher.finalize()))
}

/// Verify a file's SHA-256 digest without checking a size.
pub fn verify_sha256(path: &Path, expected_sha256: &str) -> Result<(), DownloadError> {
    let digest = sha256_file(path)?;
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
    download_resumable_with_progress(manifest, target, |_| {}, || false)
}

/// Download a channel v2 image with live byte progress and cancellation.
///
/// Cancellation stops curl and folds any received response bytes into the `.part` file when the
/// response status is known, so a later call resumes from the saved Range offset.
pub fn download_resumable_with_progress<F, C>(
    manifest: &ChannelV2Manifest,
    target: &Path,
    mut on_progress: F,
    is_cancelled: C,
) -> Result<(), DownloadError>
where
    F: FnMut(DownloadProgress),
    C: Fn() -> bool,
{
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|source| DownloadError::Io {
            path: parent.display().to_string(),
            source,
        })?;
    }
    let part = part_path(target);
    let mut offset = existing_part_len(&part)?;
    if offset > manifest.size {
        remove_required(&part)?;
        offset = 0;
    }
    if offset == manifest.size && offset > 0 {
        match verify_file(&part, manifest.size, &manifest.sha256) {
            Ok(()) => {
                on_progress(DownloadProgress {
                    downloaded_bytes: manifest.size,
                    total_bytes: manifest.size,
                });
                return rename_into_target(&part, target);
            }
            Err(DownloadError::DigestMismatch) => {
                remove_required(&part)?;
                offset = 0;
            }
            Err(error) => return Err(error),
        }
    }
    on_progress(DownloadProgress {
        downloaded_bytes: offset,
        total_bytes: manifest.size,
    });
    if is_cancelled() {
        return Err(DownloadError::Cancelled);
    }
    let response = response_path(&part);
    let headers = headers_path(&response);
    remove_required(&response)?;
    remove_required(&headers)?;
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
    command.args(["--dump-header"]);
    command.arg(&headers);
    command.args(["--write-out", "%{http_code}"]);
    if let Some(range) = range_header(offset) {
        command.args(["--header"]).arg(format!("Range: {range}"));
    }
    command.arg(&manifest.url);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_console(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| DownloadError::Transport(format!("cannot run curl: {error}")))?;
    let stdout_handle = child.stdout.take().map(spawn_reader);
    let stderr_handle = child.stderr.take().map(spawn_reader);
    let exit = loop {
        if is_cancelled() {
            let stop = terminate_child(&mut child);
            drop(stdout_handle);
            drop(stderr_handle);
            let preserve = preserve_partial_response(&response, &headers, &part, offset);
            let cleanup = remove_required(&headers);
            stop?;
            preserve?;
            cleanup?;
            return Err(DownloadError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(exit)) => break exit,
            Ok(None) => {
                let status = read_http_status(&headers);
                let base = match status {
                    Some(206) if offset > 0 => offset,
                    Some(_) => 0,
                    None => offset,
                };
                let received = match response_len(&response) {
                    Ok(received) => received,
                    Err(error) => {
                        let stop = terminate_child(&mut child);
                        drop(stdout_handle);
                        drop(stderr_handle);
                        let cleanup =
                            remove_required(&response).and_then(|()| remove_required(&headers));
                        stop?;
                        cleanup?;
                        return Err(error);
                    }
                };
                let downloaded = base.saturating_add(received).min(manifest.size);
                on_progress(DownloadProgress {
                    downloaded_bytes: downloaded,
                    total_bytes: manifest.size,
                });
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => {
                let stop = terminate_child(&mut child);
                drop(stdout_handle);
                drop(stderr_handle);
                let cleanup = remove_required(&response).and_then(|()| remove_required(&headers));
                stop?;
                cleanup?;
                return Err(DownloadError::Transport(format!(
                    "cannot poll curl: {error}"
                )));
            }
        }
    };
    let stdout = collect_reader(stdout_handle)?;
    let stderr = collect_reader(stderr_handle)?;
    if !exit.success() {
        let preserve = preserve_partial_response(&response, &headers, &part, offset);
        let cleanup = remove_required(&headers);
        preserve?;
        cleanup?;
        return Err(DownloadError::Transport(format!(
            "curl exited with {exit}: {}",
            String::from_utf8_lossy(&stderr).trim()
        )));
    }
    let status_text = String::from_utf8_lossy(&stdout);
    let status = match status_text.trim().parse::<u16>() {
        Ok(status) => status,
        Err(_) => {
            let cleanup = remove_required(&response).and_then(|()| remove_required(&headers));
            cleanup?;
            return Err(DownloadError::Transport(format!(
                "invalid HTTP status {status_text:?}"
            )));
        }
    };
    let plan = match plan_resume(offset, status) {
        Ok(plan) => plan,
        Err(error) => {
            let cleanup = remove_required(&response)
                .and_then(|()| remove_required(&headers))
                .and_then(|()| {
                    if matches!(error, DownloadError::HttpStatus(code) if (400..500).contains(&code))
                    {
                        remove_required(&part)
                    } else {
                        Ok(())
                    }
                });
            cleanup?;
            return Err(error);
        }
    };
    if is_cancelled() {
        let stop = preserve_partial_response(&response, &headers, &part, offset);
        let cleanup = remove_required(&headers);
        stop?;
        cleanup?;
        return Err(DownloadError::Cancelled);
    }
    let applied = match plan {
        ResumePlan::Append(_) => append_file(&response, &part),
        ResumePlan::Restart => restart_file(&response, &part),
    };
    let cleanup = remove_required(&response).and_then(|()| remove_required(&headers));
    cleanup?;
    applied?;
    on_progress(DownloadProgress {
        downloaded_bytes: manifest.size,
        total_bytes: manifest.size,
    });
    match verify_file(&part, manifest.size, &manifest.sha256) {
        Ok(()) => rename_into_target(&part, target),
        Err(error) => {
            if matches!(
                error,
                DownloadError::DigestMismatch | DownloadError::SizeMismatch { .. }
            ) {
                remove_required(&part)?;
            }
            Err(error)
        }
    }
}

fn spawn_reader(
    mut reader: impl Read + Send + 'static,
) -> std::thread::JoinHandle<io::Result<Vec<u8>>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        Ok(bytes)
    })
}

fn collect_reader(
    handle: Option<std::thread::JoinHandle<io::Result<Vec<u8>>>>,
) -> Result<Vec<u8>, DownloadError> {
    let Some(handle) = handle else {
        return Ok(Vec::new());
    };
    match handle.join() {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(error)) => Err(DownloadError::Transport(format!(
            "cannot read curl output: {error}"
        ))),
        Err(_) => Err(DownloadError::Transport(
            "curl output reader stopped unexpectedly".to_owned(),
        )),
    }
}

fn terminate_child(child: &mut std::process::Child) -> Result<(), DownloadError> {
    match child.kill() {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {}
        Err(error) => {
            return Err(DownloadError::Transport(format!(
                "cannot stop curl: {error}"
            )));
        }
    }
    child
        .wait()
        .map_err(|error| DownloadError::Transport(format!("cannot wait for curl: {error}")))?;
    Ok(())
}

fn headers_path(response: &Path) -> PathBuf {
    let mut name = response
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "image.download.headers".into());
    name.push(".headers");
    response.with_file_name(name)
}

fn read_http_status(headers: &Path) -> Option<u16> {
    let text = std::fs::read_to_string(headers).ok()?;
    let mut status = None;
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("HTTP/") {
            status = rest
                .split_whitespace()
                .nth(1)
                .and_then(|code| code.parse::<u16>().ok());
        }
    }
    status
}

fn response_len(response: &Path) -> Result<u64, DownloadError> {
    match std::fs::metadata(response) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(source) => Err(DownloadError::Io {
            path: response.display().to_string(),
            source,
        }),
    }
}

fn preserve_partial_response(
    response: &Path,
    headers: &Path,
    part: &Path,
    offset: u64,
) -> Result<(), DownloadError> {
    let received = response_len(response)?;
    if received == 0 {
        return remove_required(response);
    }
    match read_http_status(headers) {
        Some(206) if offset > 0 => {
            append_file(response, part)?;
            remove_required(response)
        }
        Some(200) | Some(206) => restart_file(response, part),
        _ => remove_required(response),
    }
}

fn remove_required(path: &Path) -> Result<(), DownloadError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(DownloadError::Io {
            path: path.display().to_string(),
            source,
        }),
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
    remove_required(part)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "serapis-channel-v2-unit-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn read_http_status_parses_http_1_and_http_2_headers() {
        let dir = temp_dir("status");
        let headers = dir.join("headers");
        std::fs::write(
            &headers,
            b"HTTP/1.1 302 Found\r\nLocation: https://example.invalid/x\r\n\r\nHTTP/2 206\r\ncontent-range: bytes 10-99/100\r\n",
        )
        .unwrap();
        assert_eq!(read_http_status(&headers), Some(206));
        std::fs::write(&headers, b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n").unwrap();
        assert_eq!(read_http_status(&headers), Some(200));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_manifest_response_maps_403_and_404_to_named_unavailable_errors() {
        assert_eq!(
            classify_manifest_response(403, "forbidden"),
            Err(ManifestError::ManifestForbidden)
        );
        assert_eq!(
            classify_manifest_response(404, "missing"),
            Err(ManifestError::ManifestNotFound)
        );
        assert_eq!(
            classify_manifest_response(500, "server error"),
            Err(ManifestError::Fetch(
                "manifest returned HTTP status 500".to_owned()
            ))
        );
        assert_eq!(classify_manifest_response(200, "{}"), Ok("{}".to_owned()));
    }

    #[test]
    fn preserve_partial_response_appends_206_and_restarts_on_200() {
        let dir = temp_dir("partial");
        let response = dir.join("response");
        let headers = dir.join("headers");
        let part = dir.join("image.zip.part");
        std::fs::write(&part, [1_u8; 10]).unwrap();
        std::fs::write(&response, [2_u8; 5]).unwrap();
        std::fs::write(&headers, b"HTTP/2 206 Partial Content\r\n").unwrap();
        preserve_partial_response(&response, &headers, &part, 10).unwrap();
        let mut expected = vec![1_u8; 10];
        expected.extend([2_u8; 5]);
        assert_eq!(std::fs::read(&part).unwrap(), expected);
        assert!(!response.exists());
        std::fs::write(&response, [3_u8; 4]).unwrap();
        std::fs::write(&headers, b"HTTP/1.1 200 OK\r\n").unwrap();
        preserve_partial_response(&response, &headers, &part, 10).unwrap();
        assert_eq!(std::fs::read(&part).unwrap(), vec![3_u8; 4]);
        assert!(!response.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn hidden_child_uses_create_no_window_flag() {
        assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
        let mut command = Command::new("cmd");
        command.args(["/C", "exit", "0"]);
        hide_console(&mut command);
        let status = command.status().unwrap();
        assert!(status.success());
    }
}
