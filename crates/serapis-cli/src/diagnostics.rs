//! Host-side diagnostics bundle collection and stored-ZIP writing.
//!
//! The bundle is intentionally host-only: it never contacts the supervisor or the guest.
//! It collects a small allow-list of logs and metadata from one data directory, redacts local
//! path prefixes in UTF-8 text, and writes one deterministic stored-ZIP archive atomically.

use std::collections::HashSet;
use std::fmt;
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum bytes kept from one collected file.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum number of collected files, excluding `summary.txt`.
pub const MAX_FILES: usize = 4096;
/// Maximum total stored bytes across collected files, excluding `summary.txt`.
pub const MAX_TOTAL_BYTES: u64 = 128 * 1024 * 1024;

const SUMMARY_NAME: &str = "summary.txt";
const ROOT_FILES: [&str; 12] = [
    "crosvm.err.log",
    "crosvm.err.log.1",
    "state.json",
    "session.json",
    "serial.log",
    "hvc0.log",
    "hvc1.log",
    "hvc2.log",
    "hvc3.log",
    "hvc4.log",
    "shell.log",
    "shell.log.1",
];
const REQUIRED_ROOT_FILES: [&str; 4] = [
    "crosvm.err.log",
    "crosvm.err.log.1",
    "state.json",
    "session.json",
];
const SAFE_SUBDIRS: [&str; 3] = ["logs", "run", "out"];
const ZIP_VERSION: u16 = 20;
const ZIP_FLAGS: u16 = 0x0800;
const ZIP_DOS_TIME: u16 = 0;
const ZIP_DOS_DATE: u16 = 0x0021;

/// Resource limits applied while collecting host files for a diagnostics bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Maximum bytes stored from one file.
    pub max_file_bytes: u64,
    /// Maximum number of collected files, excluding `summary.txt`.
    pub max_files: usize,
    /// Maximum total stored bytes across collected files, excluding `summary.txt`.
    pub max_total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: MAX_FILE_BYTES,
            max_files: MAX_FILES,
            max_total_bytes: MAX_TOTAL_BYTES,
        }
    }
}

/// Inputs that influence collection and make tests deterministic.
#[derive(Debug, Clone)]
pub struct CollectOptions {
    /// Size and file-count caps.
    pub limits: Limits,
    /// Generation time used for the summary and the default filename.
    pub now: SystemTime,
    /// User home prefix to redact; `None` reads the process environment.
    pub home: Option<PathBuf>,
}

impl Default for CollectOptions {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            now: SystemTime::now(),
            home: None,
        }
    }
}

/// One file stored in the diagnostics archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectedFile {
    /// Archive-relative path using forward slashes.
    pub path: String,
    /// Original source file size in bytes.
    pub original_bytes: u64,
    /// Stored payload size in bytes after redaction and truncation.
    pub stored_bytes: u64,
    /// Whether the stored payload was truncated by a cap.
    pub truncated: bool,
}

/// One missing or skipped path and the reason recorded in `summary.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileIssue {
    /// Archive-relative path or allow-list pattern.
    pub path: String,
    /// Human-readable reason.
    pub reason: String,
}

/// Result of a successful diagnostics collection.
#[derive(Debug, Clone)]
pub struct BundleReport {
    /// Final archive path after the atomic rename.
    pub output: PathBuf,
    /// Size of the final ZIP archive in bytes.
    pub archive_bytes: u64,
    /// UTC generation timestamp recorded in the summary.
    pub timestamp_utc: String,
    /// Collected files in archive order.
    pub collected: Vec<CollectedFile>,
    /// Expected files or the data directory that were not found.
    pub missing: Vec<FileIssue>,
    /// Files or directories deliberately skipped.
    pub skipped: Vec<FileIssue>,
    /// Total stored bytes across collected files.
    pub stored_bytes: u64,
}

/// A diagnostics collection failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticsError {
    message: String,
}

impl DiagnosticsError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for DiagnosticsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DiagnosticsError {}

/// Collect a host diagnostics bundle with default limits and the current time.
pub fn collect_host_bundle(
    data_dir: &Path,
    output: &Path,
) -> Result<BundleReport, DiagnosticsError> {
    collect_host_bundle_with(data_dir, output, &CollectOptions::default())
}

/// Collect a host diagnostics bundle with explicit limits, time, and home prefix.
pub fn collect_host_bundle_with(
    data_dir: &Path,
    output: &Path,
    options: &CollectOptions,
) -> Result<BundleReport, DiagnosticsError> {
    let redactor = Redactor::new(data_dir, options.home.as_deref());
    let temp = temporary_sibling(output)?;
    let outcome = write_archive(&temp, data_dir, options, &redactor);
    let archive = match outcome {
        Ok(archive) => archive,
        Err(error) => {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
    };
    if let Err(error) = fs::rename(&temp, output) {
        let _ = fs::remove_file(&temp);
        return Err(DiagnosticsError::new(format!(
            "cannot replace diagnostics archive {}: {error}",
            output.display()
        )));
    }
    Ok(BundleReport {
        output: output.to_path_buf(),
        archive_bytes: archive.archive_bytes,
        timestamp_utc: archive.timestamp_utc,
        collected: archive.collected,
        missing: archive.missing,
        skipped: archive.skipped,
        stored_bytes: archive.stored_bytes,
    })
}

/// Default archive filename for a generation time: `serapis-diag-<UTC timestamp>.zip`.
pub fn default_output_filename(now: SystemTime) -> String {
    let compact: String = utc_timestamp(now)
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect();
    format!("serapis-diag-{compact}.zip")
}

fn utc_timestamp(now: SystemTime) -> String {
    let seconds = now
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = seconds / 86_400;
    let remainder = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600;
    let minute = (remainder % 3_600) / 60;
    let second = remainder % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Converts days since 1970-01-01 to a proleptic Gregorian `(year, month, day)`.
fn civil_from_days(days: u64) -> (u64, u32, u32) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let corrected_year = if month <= 2 { year + 1 } else { year };
    (
        corrected_year,
        u32::try_from(month).unwrap_or(0),
        u32::try_from(day).unwrap_or(0),
    )
}

struct ArchiveOutcome {
    archive_bytes: u64,
    timestamp_utc: String,
    collected: Vec<CollectedFile>,
    missing: Vec<FileIssue>,
    skipped: Vec<FileIssue>,
    stored_bytes: u64,
}

fn temporary_sibling(output: &Path) -> Result<PathBuf, DiagnosticsError> {
    let name = output
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| DiagnosticsError::new("output path has no UTF-8 file name"))?;
    Ok(output.with_file_name(format!(".{name}.tmp-{}", std::process::id())))
}

fn write_archive(
    path: &Path,
    data_dir: &Path,
    options: &CollectOptions,
    redactor: &Redactor,
) -> Result<ArchiveOutcome, DiagnosticsError> {
    let file = File::create(path).map_err(|error| {
        DiagnosticsError::new(format!("cannot create diagnostics archive: {error}"))
    })?;
    let mut zip = StoredZip::new(BufWriter::new(file));
    let mut issues = Issues::default();
    let candidates = discover_candidates(data_dir, &mut issues);
    let mut collected = Vec::new();
    let mut stored_bytes = 0u64;

    for candidate in candidates {
        if collected.len() >= options.limits.max_files {
            issues.skipped.push(FileIssue {
                path: candidate.archive_path,
                reason: "file cap reached".to_owned(),
            });
            continue;
        }
        let remaining = options.limits.max_total_bytes.saturating_sub(stored_bytes);
        let cap = options.limits.max_file_bytes.min(remaining);
        match collect_file(&candidate, cap, redactor) {
            Collected::Data {
                bytes,
                original_bytes,
                truncated,
            } => {
                let stored_bytes_for_file = u64::try_from(bytes.len())
                    .map_err(|_| DiagnosticsError::new("collected file is too large"))?;
                stored_bytes = stored_bytes
                    .checked_add(stored_bytes_for_file)
                    .ok_or_else(|| DiagnosticsError::new("diagnostics size overflow"))?;
                zip.add_stored(&candidate.archive_path, &bytes)?;
                collected.push(CollectedFile {
                    path: candidate.archive_path,
                    original_bytes,
                    stored_bytes: stored_bytes_for_file,
                    truncated,
                });
            }
            Collected::Skipped(reason) => issues.skipped.push(FileIssue {
                path: candidate.archive_path,
                reason,
            }),
        }
    }

    issues.missing.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then(left.reason.cmp(&right.reason))
    });
    issues.skipped.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then(left.reason.cmp(&right.reason))
    });

    let timestamp = utc_timestamp(options.now);
    let summary = render_summary(
        env!("CARGO_PKG_VERSION"),
        &timestamp,
        &options.limits,
        &collected,
        &issues.missing,
        &issues.skipped,
        stored_bytes,
    );
    zip.add_stored(SUMMARY_NAME, summary.as_bytes())?;
    let archive_bytes = zip.finish()?;
    Ok(ArchiveOutcome {
        archive_bytes,
        timestamp_utc: timestamp,
        collected,
        missing: issues.missing,
        skipped: issues.skipped,
        stored_bytes,
    })
}

#[derive(Default)]
struct Issues {
    missing: Vec<FileIssue>,
    skipped: Vec<FileIssue>,
}

#[derive(Debug)]
struct Candidate {
    archive_path: String,
    source: PathBuf,
}

fn discover_candidates(data_dir: &Path, issues: &mut Issues) -> Vec<Candidate> {
    if !data_dir.is_dir() {
        issues.missing.push(FileIssue {
            path: "<data-dir>".to_owned(),
            reason: "data directory not found or not a directory".to_owned(),
        });
        return Vec::new();
    }
    let entries = match fs::read_dir(data_dir) {
        Ok(entries) => entries,
        Err(error) => {
            issues.missing.push(FileIssue {
                path: "<data-dir>".to_owned(),
                reason: format!("data directory cannot be read: {error}"),
            });
            return Vec::new();
        }
    };
    let mut candidates = Vec::new();
    let mut seen_names = HashSet::new();
    let mut supervisor_found = false;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                issues.skipped.push(FileIssue {
                    path: "<data-dir>".to_owned(),
                    reason: format!("directory entry cannot be read: {error}"),
                });
                continue;
            }
        };
        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else {
            issues.skipped.push(FileIssue {
                path: "<non-UTF-8 entry>".to_owned(),
                reason: "non-UTF-8 file name".to_owned(),
            });
            continue;
        };
        let name = name.to_owned();
        let path = entry.path();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                issues.skipped.push(FileIssue {
                    path: name,
                    reason: format!("cannot inspect path: {error}"),
                });
                continue;
            }
        };
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            issues.skipped.push(FileIssue {
                path: name,
                reason: "symlink not followed".to_owned(),
            });
            continue;
        }
        if file_type.is_dir() {
            if SAFE_SUBDIRS.contains(&name.as_str()) {
                walk_safe_subdir(&path, &name, &mut candidates, issues);
            } else {
                issues.skipped.push(FileIssue {
                    path: name,
                    reason: "directory not in allow-list".to_owned(),
                });
            }
            continue;
        }
        if !file_type.is_file() {
            issues.skipped.push(FileIssue {
                path: name,
                reason: "not a regular file".to_owned(),
            });
            continue;
        }
        let lower = name.to_ascii_lowercase();
        seen_names.insert(lower.clone());
        if is_root_file_allowed(&lower) {
            if is_supervisor_log(&lower) {
                supervisor_found = true;
            }
            candidates.push(Candidate {
                archive_path: name,
                source: path,
            });
        } else {
            issues.skipped.push(FileIssue {
                path: name.clone(),
                reason: root_skip_reason(&lower),
            });
        }
    }

    for required in REQUIRED_ROOT_FILES {
        if !seen_names.contains(required) {
            issues.missing.push(FileIssue {
                path: required.to_owned(),
                reason: "file not found".to_owned(),
            });
        }
    }
    if !supervisor_found {
        issues.missing.push(FileIssue {
            path: "supervisor*.log".to_owned(),
            reason: "file not found".to_owned(),
        });
    }
    candidates.sort_by(|left, right| left.archive_path.cmp(&right.archive_path));
    candidates.dedup_by(|left, right| left.archive_path == right.archive_path);
    candidates
}

fn walk_safe_subdir(
    dir: &Path,
    prefix: &str,
    candidates: &mut Vec<Candidate>,
    issues: &mut Issues,
) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            issues.skipped.push(FileIssue {
                path: prefix.to_owned(),
                reason: format!("cannot read directory: {error}"),
            });
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                issues.skipped.push(FileIssue {
                    path: prefix.to_owned(),
                    reason: format!("directory entry cannot be read: {error}"),
                });
                continue;
            }
        };
        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else {
            issues.skipped.push(FileIssue {
                path: format!("{prefix}/<non-UTF-8>"),
                reason: "non-UTF-8 file name".to_owned(),
            });
            continue;
        };
        let archive_path = format!("{prefix}/{name}");
        let path = entry.path();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) => {
                issues.skipped.push(FileIssue {
                    path: archive_path,
                    reason: format!("cannot inspect path: {error}"),
                });
                continue;
            }
        };
        let file_type = metadata.file_type();
        if file_type.is_symlink() {
            issues.skipped.push(FileIssue {
                path: archive_path,
                reason: "symlink not followed".to_owned(),
            });
            continue;
        }
        if file_type.is_dir() {
            walk_safe_subdir(&path, &archive_path, candidates, issues);
            continue;
        }
        if !file_type.is_file() {
            issues.skipped.push(FileIssue {
                path: archive_path,
                reason: "not a regular file".to_owned(),
            });
            continue;
        }
        if is_credential_name(name) {
            issues.skipped.push(FileIssue {
                path: archive_path,
                reason: "credential or token file; not collected".to_owned(),
            });
            continue;
        }
        let extension = Path::new(name)
            .extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase);
        if matches!(extension.as_deref(), Some("log" | "txt" | "json")) {
            candidates.push(Candidate {
                archive_path,
                source: path,
            });
        } else {
            issues.skipped.push(FileIssue {
                path: archive_path,
                reason: "not an allow-listed .log/.txt/.json file".to_owned(),
            });
        }
    }
}

fn is_root_file_allowed(lower_name: &str) -> bool {
    ROOT_FILES.contains(&lower_name) || is_supervisor_log(lower_name)
}

fn is_supervisor_log(lower_name: &str) -> bool {
    lower_name.starts_with("supervisor") && lower_name.ends_with(".log")
}

fn is_credential_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let extension = Path::new(&lower)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    lower == "control.json"
        || lower == "control.sock"
        || matches!(extension, "pem" | "key" | "p12" | "pfx")
        || lower.contains("secret")
        || lower.contains("token")
        || lower.contains("private_key")
}

fn root_skip_reason(lower_name: &str) -> String {
    let extension = Path::new(lower_name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    if matches!(extension, "raw" | "img" | "qcow2" | "vhdx")
        || matches!(lower_name, "kernel.bin" | "initramfs.img")
    {
        return "guest disk image or image artifact; not collected".to_owned();
    }
    if matches!(extension, "pem" | "key" | "p12" | "pfx")
        || lower_name.contains("secret")
        || lower_name.contains("token")
    {
        return "credential or key file; not collected".to_owned();
    }
    if lower_name == "control.json" || lower_name == "control.sock" {
        return "control endpoint or token file; not collected".to_owned();
    }
    "not in allow-list; not collected".to_owned()
}

enum Collected {
    Data {
        bytes: Vec<u8>,
        original_bytes: u64,
        truncated: bool,
    },
    Skipped(String),
}

fn collect_file(candidate: &Candidate, cap: u64, redactor: &Redactor) -> Collected {
    if cap == 0 {
        return Collected::Skipped("size cap reached".to_owned());
    }
    let metadata = match fs::symlink_metadata(&candidate.source) {
        Ok(metadata) => metadata,
        Err(error) => {
            return Collected::Skipped(format!("cannot inspect file: {error}"));
        }
    };
    let original_bytes = metadata.len();
    let Ok(cap_usize) = usize::try_from(cap) else {
        return Collected::Skipped("size cap is too large for this platform".to_owned());
    };
    let file = match File::open(&candidate.source) {
        Ok(file) => file,
        Err(error) => return Collected::Skipped(format!("cannot read file: {error}")),
    };
    let mut bytes = Vec::new();
    let read_limit = cap.saturating_add(4);
    if let Err(error) = file.take(read_limit).read_to_end(&mut bytes) {
        return Collected::Skipped(format!("cannot read file: {error}"));
    }
    let mut truncated = original_bytes > cap;
    if bytes.len() > cap_usize {
        bytes.truncate(cap_usize);
        truncated = true;
    }
    if !valid_utf8_prefix(&mut bytes) || bytes.contains(&0) {
        return Collected::Skipped("binary or non-UTF-8 content; not collected".to_owned());
    }
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(_) => {
            return Collected::Skipped("binary or non-UTF-8 content; not collected".to_owned());
        }
    };
    let mut stored = redactor.redact(&text).into_bytes();
    if stored.len() > cap_usize {
        truncate_utf8(&mut stored, cap_usize);
        truncated = true;
    }
    Collected::Data {
        bytes: stored,
        original_bytes,
        truncated,
    }
}

/// Accepts valid UTF-8, or trims an incomplete trailing code point left by a byte cap.
fn valid_utf8_prefix(bytes: &mut Vec<u8>) -> bool {
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(error) if error.error_len().is_none() => {
            bytes.truncate(error.valid_up_to());
            true
        }
        Err(_) => false,
    }
}

fn truncate_utf8(bytes: &mut Vec<u8>, limit: usize) {
    if bytes.len() <= limit {
        return;
    }
    let valid = match std::str::from_utf8(&bytes[..limit]) {
        Ok(_) => limit,
        Err(error) => error.valid_up_to(),
    };
    bytes.truncate(valid);
}

struct Redactor {
    pairs: Vec<(String, String)>,
}

impl Redactor {
    fn new(data_dir: &Path, home: Option<&Path>) -> Self {
        let mut pairs = Vec::new();
        add_path_pairs(&mut pairs, &absolute_path(data_dir), "<data-dir>");
        let home = home.map(Path::to_path_buf).or_else(default_home);
        if let Some(home) = home {
            add_path_pairs(&mut pairs, &absolute_path(&home), "<user-home>");
        }
        Self { pairs }
    }

    fn redact(&self, text: &str) -> String {
        let mut redacted = text.to_owned();
        for (pattern, replacement) in &self.pairs {
            redacted = replace_path(&redacted, pattern, replacement);
        }
        redacted
    }
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

fn default_home() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn add_path_pairs(pairs: &mut Vec<(String, String)>, path: &Path, placeholder: &str) {
    let raw = path.to_string_lossy().into_owned();
    if raw.is_empty() {
        return;
    }
    let mut variants = vec![raw.clone()];
    if raw.contains('\\') {
        variants.push(raw.replace('\\', "/"));
        variants.push(raw.replace('\\', "\\\\"));
    }
    if raw.contains('/') {
        variants.push(raw.replace('/', "\\"));
        variants.push(raw.replace('/', "\\\\"));
    }
    variants.sort_by(|left, right| right.len().cmp(&left.len()).then_with(|| left.cmp(right)));
    variants.dedup();
    for variant in variants {
        if !variant.is_empty() {
            pairs.push((variant, placeholder.to_owned()));
        }
    }
}

fn replace_path(text: &str, pattern: &str, replacement: &str) -> String {
    let pattern_bytes = pattern.as_bytes();
    if pattern_bytes.is_empty() {
        return text.to_owned();
    }
    let haystack = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut position = 0usize;
    let mut copied_until = 0usize;
    while position < haystack.len() {
        let end = position + pattern_bytes.len();
        let matches = end <= haystack.len()
            && bytes_match(&haystack[position..end], pattern_bytes)
            && text.is_char_boundary(position)
            && text.is_char_boundary(end)
            && (end == haystack.len()
                || matches!(
                    haystack[end],
                    b'\\'
                        | b'/'
                        | b' '
                        | b'\t'
                        | b'\r'
                        | b'\n'
                        | b'"'
                        | b'\''
                        | b'<'
                        | b'>'
                        | b')'
                        | b']'
                        | b','
                        | b';'
                        | b':'
                ));
        if matches {
            output.push_str(&text[copied_until..position]);
            output.push_str(replacement);
            position += pattern_bytes.len();
            copied_until = position;
        } else {
            let Some(character) = text[position..].chars().next() else {
                break;
            };
            position += character.len_utf8();
        }
    }
    output.push_str(&text[copied_until..]);
    output
}

fn bytes_match(haystack: &[u8], pattern: &[u8]) -> bool {
    if cfg!(windows) {
        haystack.eq_ignore_ascii_case(pattern)
    } else {
        haystack == pattern
    }
}

fn render_summary(
    version: &str,
    timestamp: &str,
    limits: &Limits,
    collected: &[CollectedFile],
    missing: &[FileIssue],
    skipped: &[FileIssue],
    stored_bytes: u64,
) -> String {
    let mut summary = String::new();
    let _ = writeln!(summary, "Serapis diagnostics bundle");
    let _ = writeln!(summary, "serapis_version: {version}");
    let _ = writeln!(summary, "os: {}", std::env::consts::OS);
    let _ = writeln!(summary, "arch: {}", std::env::consts::ARCH);
    let _ = writeln!(summary, "generated_utc: {timestamp}");
    let _ = writeln!(summary, "limits:");
    let _ = writeln!(summary, "  max_file_bytes: {}", limits.max_file_bytes);
    let _ = writeln!(summary, "  max_files: {}", limits.max_files);
    let _ = writeln!(summary, "  max_total_bytes: {}", limits.max_total_bytes);
    let _ = writeln!(summary, "collected_files: {}", collected.len());
    let _ = writeln!(summary, "collected_bytes: {stored_bytes}");
    let _ = writeln!(summary, "files:");
    for file in collected {
        let _ = writeln!(summary, "  - path: {}", printable(&file.path));
        let _ = writeln!(summary, "    original_bytes: {}", file.original_bytes);
        let _ = writeln!(summary, "    stored_bytes: {}", file.stored_bytes);
        let _ = writeln!(summary, "    truncated: {}", file.truncated);
    }
    let _ = writeln!(summary, "missing_files: {}", missing.len());
    let _ = writeln!(summary, "missing:");
    for issue in missing {
        let _ = writeln!(summary, "  - path: {}", printable(&issue.path));
        let _ = writeln!(summary, "    reason: {}", printable(&issue.reason));
    }
    let _ = writeln!(summary, "skipped_files: {}", skipped.len());
    let _ = writeln!(summary, "skipped:");
    for issue in skipped {
        let _ = writeln!(summary, "  - path: {}", printable(&issue.path));
        let _ = writeln!(summary, "    reason: {}", printable(&issue.reason));
    }
    let _ = writeln!(summary, "notes:");
    let _ = writeln!(
        summary,
        "  - Live guest collection (logcat, tombstones, dumpsys over hvc) is deferred to a follow-up PR."
    );
    let _ = writeln!(
        summary,
        "  - Collected UTF-8 text logs have exact local user-home and data-dir path prefixes replaced with <user-home> and <data-dir>."
    );
    summary
}

fn printable(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                '?'
            } else {
                character
            }
        })
        .collect()
}

struct ZipEntry {
    name: String,
    crc: u32,
    size: u32,
    offset: u32,
}

struct StoredZip<W: Write> {
    writer: W,
    entries: Vec<ZipEntry>,
    offset: u64,
}

impl<W: Write> StoredZip<W> {
    fn new(writer: W) -> Self {
        Self {
            writer,
            entries: Vec::new(),
            offset: 0,
        }
    }

    fn add_stored(&mut self, name: &str, data: &[u8]) -> Result<(), DiagnosticsError> {
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| DiagnosticsError::new("ZIP entry name is too long"))?;
        let size = u32::try_from(data.len())
            .map_err(|_| DiagnosticsError::new("ZIP entry is too large"))?;
        let offset = u32::try_from(self.offset)
            .map_err(|_| DiagnosticsError::new("ZIP archive is too large"))?;
        let crc = crc32(data);
        let mut local = Vec::with_capacity(30 + name_bytes.len());
        local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        local.extend_from_slice(&ZIP_VERSION.to_le_bytes());
        local.extend_from_slice(&ZIP_FLAGS.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&ZIP_DOS_TIME.to_le_bytes());
        local.extend_from_slice(&ZIP_DOS_DATE.to_le_bytes());
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&size.to_le_bytes());
        local.extend_from_slice(&name_len.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(name_bytes);
        self.writer
            .write_all(&local)
            .and_then(|()| self.writer.write_all(data))
            .map_err(write_error)?;
        self.offset = self
            .offset
            .checked_add(u64::try_from(local.len()).unwrap_or(0))
            .and_then(|value| value.checked_add(u64::try_from(data.len()).unwrap_or(0)))
            .ok_or_else(|| DiagnosticsError::new("ZIP archive size overflow"))?;
        self.entries.push(ZipEntry {
            name: name.to_owned(),
            crc,
            size,
            offset,
        });
        Ok(())
    }

    fn finish(mut self) -> Result<u64, DiagnosticsError> {
        let central_offset = u32::try_from(self.offset)
            .map_err(|_| DiagnosticsError::new("ZIP archive is too large"))?;
        let mut central = Vec::new();
        for entry in &self.entries {
            let name_bytes = entry.name.as_bytes();
            let name_len = u16::try_from(name_bytes.len())
                .map_err(|_| DiagnosticsError::new("ZIP entry name is too long"))?;
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&ZIP_VERSION.to_le_bytes());
            central.extend_from_slice(&ZIP_VERSION.to_le_bytes());
            central.extend_from_slice(&ZIP_FLAGS.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&ZIP_DOS_TIME.to_le_bytes());
            central.extend_from_slice(&ZIP_DOS_DATE.to_le_bytes());
            central.extend_from_slice(&entry.crc.to_le_bytes());
            central.extend_from_slice(&entry.size.to_le_bytes());
            central.extend_from_slice(&entry.size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&entry.offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let count = u16::try_from(self.entries.len())
            .map_err(|_| DiagnosticsError::new("too many ZIP entries"))?;
        let central_size = u32::try_from(central.len())
            .map_err(|_| DiagnosticsError::new("ZIP central directory is too large"))?;
        let mut end = Vec::with_capacity(22);
        end.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        end.extend_from_slice(&0u16.to_le_bytes());
        end.extend_from_slice(&0u16.to_le_bytes());
        end.extend_from_slice(&count.to_le_bytes());
        end.extend_from_slice(&count.to_le_bytes());
        end.extend_from_slice(&central_size.to_le_bytes());
        end.extend_from_slice(&central_offset.to_le_bytes());
        end.extend_from_slice(&0u16.to_le_bytes());
        self.writer
            .write_all(&central)
            .and_then(|()| self.writer.write_all(&end))
            .and_then(|()| self.writer.flush())
            .map_err(write_error)?;
        self.offset
            .checked_add(u64::try_from(central.len()).unwrap_or(0))
            .and_then(|value| value.checked_add(u64::try_from(end.len()).unwrap_or(0)))
            .ok_or_else(|| DiagnosticsError::new("ZIP archive size overflow"))
    }
}

fn write_error(error: std::io::Error) -> DiagnosticsError {
    DiagnosticsError::new(format!("cannot write diagnostics archive: {error}"))
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut value = u32::try_from(index).unwrap_or(0);
        for _ in 0..8 {
            value = if value & 1 != 0 {
                (value >> 1) ^ 0xedb8_8320
            } else {
                value >> 1
            };
        }
        *slot = value;
    }
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        let index = usize::try_from((crc ^ u32::from(byte)) & 0xff).unwrap_or(0);
        crc = (crc >> 8) ^ table[index];
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn crc32_matches_the_standard_check_vector() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn epoch_timestamp_and_default_name_are_utc() {
        assert_eq!(utc_timestamp(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        assert_eq!(
            default_output_filename(UNIX_EPOCH),
            "serapis-diag-19700101T000000Z.zip"
        );
        assert_eq!(
            utc_timestamp(UNIX_EPOCH + Duration::from_secs(1_797_744_000)),
            "2026-12-20T05:20:00Z"
        );
    }

    #[test]
    fn redaction_replaces_exact_prefixes_and_keeps_other_text() {
        let redactor = Redactor {
            pairs: vec![
                (r"C:\Users\Alice".to_owned(), "<user-home>".to_owned()),
                (r"C:\data".to_owned(), "<data-dir>".to_owned()),
            ],
        };
        let text = r"home=C:\Users\Alice\logs data=C:\data\state.json other=C:\database";
        let redacted = redactor.redact(text);
        assert!(redacted.contains("home=<user-home>\\logs"));
        assert!(redacted.contains("data=<data-dir>\\state.json"));
        assert!(redacted.contains("other=C:\\database"));
    }
}
