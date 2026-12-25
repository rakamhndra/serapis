//! Safe Channel v2 archive extraction and local VM image assembly.
//!
//! Setup AOSP, Import image, and `serapis init` share this module: extraction is bounded to
//! nine root vendor files, writes into a same-volume staging directory, and commits the
//! generated artifacts with the session configuration last.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serapis_core::profile::GpuMode;
use serapis_core::session::{SessionConfig, config_path};
use serapis_hypervisor::{gpt, image};
use thiserror::Error;

/// The only archive members Setup AOSP accepts, all directly under the archive root.
pub const ALLOWED_VENDOR_ENTRIES: [&str; 9] = [
    "boot.img",
    "init_boot.img",
    "vendor_boot.img",
    "super.img",
    "vbmeta.img",
    "vbmeta_system.img",
    "vbmeta_vendor_dlkm.img",
    "vbmeta_system_dlkm.img",
    "android-info.txt",
];

/// Generated artifacts committed directly under the data directory.
pub const OUTPUT_FILES: [&str; 5] = [
    "kernel.bin",
    "initramfs.img",
    "bootconfig.txt",
    "super.raw",
    "gpt.raw",
];

/// Extracted vendor image allowance before the real extracted sizes are known.
pub const EXTRACTED_BYTES_ALLOWANCE: u64 = 1_950_000_000;
/// Raw `super.raw` output size.
pub const SUPER_RAW_BYTES: u64 = 8_589_934_592;
/// Logical size of the generated GPT disk; counted conservatively for disk preflight.
pub const GPT_LOGICAL_BYTES: u64 = 12_884_901_888;
/// Filesystem headroom kept above the calculated peak.
pub const HEADROOM_BYTES: u64 = 1_073_741_824;

const STAGE_DIR: &str = ".serapis-stage";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const REPARSE_POINT_FLAG: u32 = 0x400;

/// Active phase reported by the shared setup pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupPhase {
    Verifying,
    Extracting,
    Assembling,
    Finalizing,
}

/// Progress emitted while setup verifies, extracts, or assembles an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupProgress {
    pub phase: SetupPhase,
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
}

/// Summary of a completed or already-ready local image set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledImage {
    pub artifacts: Vec<(String, u64)>,
    pub disk_bytes: u64,
    pub partitions: usize,
}

/// Whether the data directory has no image, a partial image, or a launchable set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageStatus {
    None,
    Partial,
    Ready,
}

/// Failure from safe extraction, disk preflight, assembly, or commit.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SetupError {
    #[error("setup cancelled")]
    Cancelled,
    #[error("extraction tool is missing: {0}")]
    ToolMissing(String),
    #[error("unsafe archive: {0}")]
    UnsafeArchive(String),
    #[error("invalid archive: {0}")]
    InvalidArchive(String),
    #[error("not enough disk space: need {required} bytes, have {available} bytes")]
    InsufficientSpace { required: u64, available: u64 },
    #[error("not enough disk space while writing the image")]
    NoSpace,
    #[error("partial image already exists; delete it before setting up again")]
    PartialImage,
    #[error("invalid vendor image: {0}")]
    InvalidImage(String),
    #[error("cannot build the boot disk: {0}")]
    Gpt(String),
    #[error("cannot write session config: {0}")]
    Session(String),
    #[error("I/O error for {path}: {source}")]
    Io { path: String, source: io::Error },
    #[error("disk-space calculation overflowed")]
    Overflow,
}

fn io_error(path: &Path, source: io::Error) -> SetupError {
    if is_no_space(&source) {
        SetupError::NoSpace
    } else {
        SetupError::Io {
            path: path.display().to_string(),
            source,
        }
    }
}

fn invalid_input(path: &Path, detail: &str) -> SetupError {
    SetupError::Io {
        path: path.display().to_string(),
        source: io::Error::new(io::ErrorKind::InvalidInput, detail.to_owned()),
    }
}

fn is_no_space(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(28) | Some(39) | Some(112))
}

/// Whether metadata describes a regular file, not a directory, symlink, or Windows reparse point.
pub fn metadata_is_regular_file(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.is_file()
            && !metadata.file_type().is_symlink()
            && metadata.file_attributes() & REPARSE_POINT_FLAG == 0
    }
    #[cfg(not(windows))]
    {
        metadata.is_file() && !metadata.file_type().is_symlink()
    }
}

fn is_safe_dir(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if metadata.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & REPARSE_POINT_FLAG != 0 {
            return false;
        }
    }
    metadata.is_dir()
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata_is_regular_file(&metadata))
        .unwrap_or(false)
}

fn ensure_safe_data_dir(data_dir: &Path) -> Result<(), SetupError> {
    fs::create_dir_all(data_dir).map_err(|error| io_error(data_dir, error))?;
    if !is_safe_dir(data_dir) {
        return Err(invalid_input(
            data_dir,
            "data directory is not a regular directory (symlink or reparse point)",
        ));
    }
    Ok(())
}

/// Bytes that must be free right now before archive download/assembly starts.
///
/// When the verified archive is already present, its bytes are not counted again. The extracted
/// vendor allowance is always included until extraction reports the real file sizes.
pub fn required_from_now(
    archive_size: u64,
    archive_present: bool,
    extracted_bytes: u64,
) -> Result<u64, SetupError> {
    let archive = if archive_present { 0 } else { archive_size };
    let staging = extracted_bytes.max(EXTRACTED_BYTES_ALLOWANCE);
    archive
        .checked_add(staging)
        .and_then(|total| total.checked_add(SUPER_RAW_BYTES))
        .and_then(|total| total.checked_add(GPT_LOGICAL_BYTES))
        .and_then(|total| total.checked_add(HEADROOM_BYTES))
        .ok_or(SetupError::Overflow)
}

/// Peak free-space requirement for a clean start with the current archive size.
pub fn clean_start_floor(archive_size: u64) -> Result<u64, SetupError> {
    required_from_now(archive_size, false, 0)
}

/// Peak free-space requirement when the verified archive is already on disk.
pub fn archive_present_floor(extracted_bytes: u64) -> Result<u64, SetupError> {
    required_from_now(0, true, extracted_bytes)
}

/// Bytes still needed after the extracted vendor files are already occupying their space.
pub fn remaining_assembly_floor() -> Result<u64, SetupError> {
    SUPER_RAW_BYTES
        .checked_add(GPT_LOGICAL_BYTES)
        .and_then(|total| total.checked_add(HEADROOM_BYTES))
        .ok_or(SetupError::Overflow)
}

fn check_space_available(required: u64, available_bytes: u64) -> Result<(), SetupError> {
    if available_bytes < required {
        return Err(SetupError::InsufficientSpace {
            required,
            available: available_bytes,
        });
    }
    Ok(())
}

/// Check free space on the volume holding `data_dir`.
pub fn check_space(data_dir: &Path, required: u64) -> Result<(), SetupError> {
    ensure_safe_data_dir(data_dir)?;
    let available = serapis_vmm_control::disk_free_bytes(data_dir)
        .map_err(|error| io_error(data_dir, error))?;
    check_space_available(required, available)
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn classify_bad_entry(name: &str) -> &'static str {
    if name.is_empty() {
        "empty entry name"
    } else if name.starts_with('/') || name.starts_with('\\') {
        "absolute path"
    } else if name.as_bytes().get(1) == Some(&b':') {
        "drive-prefixed path"
    } else if name == "." || name == ".." || name.starts_with("./") || name.starts_with(".\\") {
        "relative dot path"
    } else if name.contains("..") {
        "parent-directory traversal"
    } else if name.contains('/') || name.contains('\\') {
        "nested path"
    } else if name.ends_with('/') {
        "directory entry"
    } else {
        "unexpected entry"
    }
}

/// Validate an archive member listing against the exact nine-entry allowlist.
pub fn validate_archive_entries(entries: &[String]) -> Result<(), SetupError> {
    let mut seen = BTreeSet::new();
    for name in entries {
        if !ALLOWED_VENDOR_ENTRIES.contains(&name.as_str()) {
            return Err(SetupError::UnsafeArchive(format!(
                "{}: {name}",
                classify_bad_entry(name)
            )));
        }
        if !seen.insert(name.as_str()) {
            return Err(SetupError::UnsafeArchive(format!(
                "duplicate entry: {name}"
            )));
        }
    }
    if let Some(missing) = ALLOWED_VENDOR_ENTRIES
        .iter()
        .find(|name| !seen.contains(**name))
    {
        return Err(SetupError::InvalidArchive(format!(
            "missing entry: {missing}"
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn configure_hidden(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn configure_hidden(_command: &mut Command) {}

fn list_archive_entries(
    archive: &Path,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<Vec<String>, SetupError> {
    if is_cancelled() {
        return Err(SetupError::Cancelled);
    }
    let mut command = Command::new("tar");
    command
        .arg("-tf")
        .arg(archive)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    configure_hidden(&mut command);
    let output = command.output().map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            SetupError::ToolMissing("tar".to_owned())
        } else {
            io_error(Path::new("tar"), error)
        }
    })?;
    if is_cancelled() {
        return Err(SetupError::Cancelled);
    }
    if !output.status.success() {
        return Err(SetupError::InvalidArchive(format!(
            "tar -tf exited with {}",
            output.status
        )));
    }
    let listing = String::from_utf8(output.stdout)
        .map_err(|_| SetupError::InvalidArchive("entry names are not UTF-8".to_owned()))?;
    let entries: Vec<String> = listing
        .lines()
        .map(|line| line.trim_end_matches('\r').to_owned())
        .collect();
    validate_archive_entries(&entries)?;
    Ok(entries)
}

fn terminate_child(child: &mut Child, stage_error_log: &Path) -> Result<(), SetupError> {
    match child
        .try_wait()
        .map_err(|error| io_error(stage_error_log, error))?
    {
        Some(_) => {}
        None => {
            if let Err(error) = child.kill() {
                if error.kind() != io::ErrorKind::InvalidInput
                    && error.kind() != io::ErrorKind::NotFound
                {
                    return Err(io_error(stage_error_log, error));
                }
            }
            child
                .wait()
                .map_err(|error| io_error(stage_error_log, error))?;
        }
    }
    Ok(())
}

fn run_tar_extract(
    archive: &Path,
    dest: &Path,
    error_log: &Path,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<(), SetupError> {
    if is_cancelled() {
        return Err(SetupError::Cancelled);
    }
    let log_file = File::create(error_log).map_err(|error| io_error(error_log, error))?;
    let mut command = Command::new("tar");
    command
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_file));
    configure_hidden(&mut command);
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            SetupError::ToolMissing("tar".to_owned())
        } else {
            io_error(Path::new("tar"), error)
        }
    })?;
    let status = loop {
        if is_cancelled() {
            terminate_child(&mut child, error_log)?;
            return Err(SetupError::Cancelled);
        }
        match child
            .try_wait()
            .map_err(|error| io_error(error_log, error))?
        {
            Some(status) => break status,
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    if is_cancelled() {
        return Err(SetupError::Cancelled);
    }
    if !status.success() {
        let detail = fs::read_to_string(error_log)
            .map(|text| text.trim().to_owned())
            .unwrap_or_default();
        let suffix = if detail.is_empty() {
            format!("tar exited with {status}")
        } else {
            format!("tar exited with {status}: {detail}")
        };
        return Err(SetupError::InvalidArchive(suffix));
    }
    Ok(())
}

fn validate_extracted_tree(vendor_dir: &Path) -> Result<u64, SetupError> {
    if !is_safe_dir(vendor_dir) {
        return Err(SetupError::UnsafeArchive(
            "extraction directory is not a regular directory".to_owned(),
        ));
    }
    let canonical_dir =
        fs::canonicalize(vendor_dir).map_err(|error| io_error(vendor_dir, error))?;
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    let entries = fs::read_dir(vendor_dir).map_err(|error| io_error(vendor_dir, error))?;
    for entry in entries {
        let entry = entry.map_err(|error| io_error(vendor_dir, error))?;
        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else {
            return Err(SetupError::UnsafeArchive(
                "extracted entry name is not UTF-8".to_owned(),
            ));
        };
        if name == ".serapis-channel" {
            let metadata = fs::symlink_metadata(entry.path())
                .map_err(|error| io_error(&entry.path(), error))?;
            if !metadata_is_regular_file(&metadata) {
                return Err(SetupError::UnsafeArchive(
                    "channel marker is not a regular file".to_owned(),
                ));
            }
            continue;
        }
        if !ALLOWED_VENDOR_ENTRIES.contains(&name) {
            return Err(SetupError::UnsafeArchive(format!(
                "{}: {name}",
                classify_bad_entry(name)
            )));
        }
        if !seen.insert(name.to_owned()) {
            return Err(SetupError::UnsafeArchive(format!(
                "duplicate entry: {name}"
            )));
        }
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path).map_err(|error| io_error(&path, error))?;
        if metadata.file_type().is_symlink() || !metadata_is_regular_file(&metadata) {
            return Err(SetupError::UnsafeArchive(format!(
                "entry is not a regular file: {name}"
            )));
        }
        let canonical = fs::canonicalize(&path).map_err(|error| io_error(&path, error))?;
        if canonical.parent() != Some(canonical_dir.as_path()) {
            return Err(SetupError::UnsafeArchive(format!(
                "entry escapes the staging directory: {name}"
            )));
        }
        total = total
            .checked_add(metadata.len())
            .ok_or(SetupError::Overflow)?;
    }
    if let Some(missing) = ALLOWED_VENDOR_ENTRIES
        .iter()
        .find(|name| !seen.contains(**name))
    {
        return Err(SetupError::InvalidArchive(format!(
            "missing entry: {missing}"
        )));
    }
    Ok(total)
}

fn cleanup_path(path: &Path, directory: bool) {
    let result = if directory {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    if let Err(error) = result {
        if error.kind() != io::ErrorKind::NotFound {
            eprintln!("warning: cannot clean {}: {error}", path.display());
        }
    }
}

fn cleanup_stage(data_dir: &Path, stage: &Path) {
    cleanup_path(stage, true);
    let parent = data_dir.join(STAGE_DIR);
    match fs::remove_dir(&parent) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) if matches!(error.raw_os_error(), Some(39) | Some(145)) => {}
        Err(error) => eprintln!("warning: cannot clean {}: {error}", parent.display()),
    }
}

fn extract_into_new_dir(
    archive: &Path,
    dest: &Path,
    error_log: &Path,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<u64, SetupError> {
    fs::create_dir(dest).map_err(|error| io_error(dest, error))?;
    if let Err(error) = run_tar_extract(archive, dest, error_log, is_cancelled) {
        cleanup_path(dest, true);
        return Err(error);
    }
    match validate_extracted_tree(dest) {
        Ok(bytes) => Ok(bytes),
        Err(error) => {
            cleanup_path(dest, true);
            Err(error)
        }
    }
}

fn unique_sibling(parent: &Path, prefix: &str) -> Result<PathBuf, SetupError> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    for attempt in 0u128..32u128 {
        let candidate = parent.join(format!("{prefix}-{pid}-{nanos}-{attempt}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(invalid_input(
        parent,
        "cannot allocate a unique staging directory",
    ))
}

/// Safely extract the exact nine vendor files from `archive` into a new `dest` directory.
///
/// `dest` must not exist; the caller removes an incomplete directory first when retrying.
pub fn safe_extract_archive(
    archive: &Path,
    dest: &Path,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(SetupProgress),
) -> Result<u64, SetupError> {
    if !is_regular_file(archive) {
        return Err(SetupError::InvalidArchive(
            "archive is missing or not a regular file".to_owned(),
        ));
    }
    list_archive_entries(archive, is_cancelled)?;
    on_progress(SetupProgress {
        phase: SetupPhase::Extracting,
        done_bytes: 0,
        total_bytes: None,
    });
    let parent = dest
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_safe_data_dir(parent)?;
    let temp = unique_sibling(parent, ".serapis-extract")?;
    let error_log = parent.join(format!(
        "{}.tar.stderr",
        temp.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("serapis-extract")
    ));
    let result = extract_into_new_dir(archive, &temp, &error_log, is_cancelled);
    let bytes = match result {
        Ok(bytes) => bytes,
        Err(error) => {
            cleanup_path(&error_log, false);
            return Err(error);
        }
    };
    cleanup_path(&error_log, false);
    if is_cancelled() {
        cleanup_path(&temp, true);
        return Err(SetupError::Cancelled);
    }
    if let Err(error) = fs::rename(&temp, dest) {
        cleanup_path(&temp, true);
        return Err(io_error(dest, error));
    }
    on_progress(SetupProgress {
        phase: SetupPhase::Extracting,
        done_bytes: bytes,
        total_bytes: Some(bytes),
    });
    Ok(bytes)
}

fn create_stage(data_dir: &Path, sha256: &str) -> Result<PathBuf, SetupError> {
    ensure_safe_data_dir(data_dir)?;
    let parent = data_dir.join(STAGE_DIR);
    match fs::create_dir(&parent) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(io_error(&parent, error)),
    }
    if !is_safe_dir(&parent) {
        return Err(invalid_input(
            &parent,
            "staging path is not a regular directory",
        ));
    }
    let stage = unique_sibling(&parent, sha256)?;
    fs::create_dir(&stage).map_err(|error| io_error(&stage, error))?;
    Ok(stage)
}

fn remove_if_exists(path: &Path) -> Result<(), SetupError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(path, error)),
    }
}

fn old_path(data_dir: &Path, name: &str) -> PathBuf {
    data_dir.join(format!("{name}.import.old"))
}

fn part_path(data_dir: &Path, name: &str) -> PathBuf {
    data_dir.join(format!("{name}.import.part"))
}

#[derive(Debug, Clone, Copy)]
struct CommitEntry {
    name: &'static str,
    had_old: bool,
    backed_up: bool,
    committed: bool,
}

fn rollback_entries(data_dir: &Path, entries: &[CommitEntry]) {
    for entry in entries {
        let target = data_dir.join(entry.name);
        let old = old_path(data_dir, entry.name);
        let part = part_path(data_dir, entry.name);
        if entry.backed_up {
            if entry.had_old {
                if is_regular_file(&old) {
                    if let Err(error) = fs::remove_file(&target) {
                        if error.kind() != io::ErrorKind::NotFound {
                            eprintln!(
                                "warning: cannot remove failed commit {}: {error}",
                                target.display()
                            );
                        }
                    }
                    if let Err(error) = fs::rename(&old, &target) {
                        eprintln!("warning: cannot restore {}: {error}", target.display());
                    }
                }
            } else if entry.committed && is_regular_file(&target) {
                cleanup_path(&target, false);
            }
        }
        cleanup_path(&part, false);
    }
}

fn restore_session_config(path: &Path, previous: Option<&[u8]>) {
    let result = match previous {
        Some(bytes) => fs::write(path, bytes),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        },
    };
    if let Err(error) = result {
        eprintln!(
            "warning: cannot restore session config {}: {error}",
            path.display()
        );
    }
}

fn commit_outputs(
    out_dir: &Path,
    data_dir: &Path,
    profile: &str,
    session_file: &Path,
) -> Result<(), SetupError> {
    let previous_config = match fs::symlink_metadata(session_file) {
        Ok(metadata) if metadata_is_regular_file(&metadata) => {
            Some(fs::read(session_file).map_err(|error| SetupError::Session(error.to_string()))?)
        }
        Ok(_) => {
            return Err(SetupError::Session(
                "session.json is not a regular file".to_owned(),
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(SetupError::Session(error.to_string())),
    };

    let mut entries: Vec<CommitEntry> = Vec::with_capacity(OUTPUT_FILES.len());
    for name in OUTPUT_FILES {
        let staged = out_dir.join(name);
        if !is_regular_file(&staged) {
            return Err(SetupError::InvalidImage(format!(
                "staged artifact is missing: {name}"
            )));
        }
        let part = part_path(data_dir, name);
        if let Err(error) = remove_if_exists(&part)
            .and_then(|()| fs::rename(&staged, &part).map_err(|io| io_error(&part, io)))
        {
            for moved in &entries {
                cleanup_path(&part_path(data_dir, moved.name), false);
            }
            cleanup_path(&part, false);
            return Err(error);
        }
        entries.push(CommitEntry {
            name,
            had_old: false,
            backed_up: false,
            committed: false,
        });
    }

    let result = (|| -> Result<(), SetupError> {
        for entry in &mut entries {
            let target = data_dir.join(entry.name);
            let old = old_path(data_dir, entry.name);
            remove_if_exists(&old)?;
            match fs::symlink_metadata(&target) {
                Ok(metadata) if metadata_is_regular_file(&metadata) => {
                    fs::rename(&target, &old).map_err(|error| io_error(&old, error))?;
                    entry.had_old = true;
                    entry.backed_up = true;
                }
                Ok(_) => {
                    return Err(invalid_input(&target, "image target is not a regular file"));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    entry.had_old = false;
                    entry.backed_up = true;
                }
                Err(error) => return Err(io_error(&target, error)),
            }
        }
        for entry in &mut entries {
            let target = data_dir.join(entry.name);
            let part = part_path(data_dir, entry.name);
            fs::rename(&part, &target).map_err(|error| io_error(&target, error))?;
            entry.committed = true;
        }
        let config = SessionConfig {
            profile: profile.to_owned(),
            memory_mb: 3072,
            gpu_mode: GpuMode::Guest,
            session: "serapis".to_owned(),
            image_dir: data_dir.to_path_buf(),
            disk: data_dir.join("gpt.raw"),
        };
        config
            .write(session_file)
            .map_err(|error| SetupError::Session(error.to_string()))
    })();

    match result {
        Ok(()) => {
            for entry in &entries {
                if entry.had_old {
                    cleanup_path(&old_path(data_dir, entry.name), false);
                }
            }
            Ok(())
        }
        Err(error) => {
            rollback_entries(data_dir, &entries);
            restore_session_config(session_file, previous_config.as_deref());
            Err(error)
        }
    }
}

fn output_sizes(data_dir: &Path) -> Result<Vec<(String, u64)>, SetupError> {
    let mut artifacts = Vec::with_capacity(OUTPUT_FILES.len());
    for name in OUTPUT_FILES {
        let path = data_dir.join(name);
        let metadata = fs::symlink_metadata(&path).map_err(|error| io_error(&path, error))?;
        if !metadata_is_regular_file(&metadata) {
            return Err(SetupError::InvalidImage(format!(
                "artifact is not a regular file: {name}"
            )));
        }
        artifacts.push((name.to_owned(), metadata.len()));
    }
    Ok(artifacts)
}

fn assembled_summary(data_dir: &Path) -> Result<AssembledImage, SetupError> {
    let artifacts = output_sizes(data_dir)?;
    let disk_bytes = artifacts
        .iter()
        .find(|(name, _)| name == "gpt.raw")
        .map(|(_, bytes)| *bytes)
        .ok_or_else(|| SetupError::InvalidImage("gpt.raw is missing".to_owned()))?;
    Ok(AssembledImage {
        artifacts,
        disk_bytes,
        partitions: 0,
    })
}

fn has_output_artifacts(data_dir: &Path) -> bool {
    OUTPUT_FILES.iter().any(|name| {
        let target = data_dir.join(name);
        is_regular_file(&target)
            || is_regular_file(&part_path(data_dir, name))
            || is_regular_file(&old_path(data_dir, name))
    })
}

fn has_archive_files(data_dir: &Path) -> bool {
    let images = data_dir.join("images");
    if !is_safe_dir(&images) {
        return false;
    }
    let Ok(entries) = fs::read_dir(&images) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return false;
        };
        let stem = name
            .strip_suffix(".zip")
            .or_else(|| name.strip_suffix(".zip.part"))
            .or_else(|| name.strip_suffix(".zip.part.download"));
        stem.is_some_and(is_sha256_hex)
    })
}

/// Whether `session.json` describes a launchable set with regular kernel, initramfs, and disk files.
pub fn launchable_image(data_dir: &Path) -> bool {
    let session_file = config_path(data_dir);
    if !is_regular_file(&session_file) {
        return false;
    }
    let Ok(config) = SessionConfig::read(&session_file) else {
        return false;
    };
    is_regular_file(&config.image_dir.join("kernel.bin"))
        && is_regular_file(&config.image_dir.join("initramfs.img"))
        && is_regular_file(&config.disk)
}

/// Classify the local image state for Setup and Settings.
pub fn image_status(data_dir: &Path) -> ImageStatus {
    if launchable_image(data_dir) {
        ImageStatus::Ready
    } else if has_output_artifacts(data_dir) || has_archive_files(data_dir) {
        ImageStatus::Partial
    } else {
        ImageStatus::None
    }
}

/// Remove stale staging and finish or restore interrupted `.import` commits.
pub fn recover_stale_staging(data_dir: &Path) -> Result<(), SetupError> {
    let stage_parent = data_dir.join(STAGE_DIR);
    match fs::symlink_metadata(&stage_parent) {
        Ok(metadata) if metadata.is_dir() && is_safe_dir(&stage_parent) => {
            fs::remove_dir_all(&stage_parent).map_err(|error| io_error(&stage_parent, error))?;
        }
        Ok(_) => {
            return Err(invalid_input(
                &stage_parent,
                "staging path is not a regular directory",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error(&stage_parent, error)),
    }
    for name in OUTPUT_FILES {
        let target = data_dir.join(name);
        let old = old_path(data_dir, name);
        let part = part_path(data_dir, name);
        let target_exists = is_regular_file(&target);
        let old_exists = is_regular_file(&old);
        if !target_exists && old_exists {
            fs::rename(&old, &target).map_err(|error| io_error(&target, error))?;
        } else if target_exists && old_exists {
            remove_if_exists(&old)?;
        }
        remove_if_exists(&part)?;
    }
    let session_tmp = data_dir.join("session.json.tmp");
    if is_regular_file(&session_tmp) {
        remove_if_exists(&session_tmp)?;
    }
    Ok(())
}

fn build_from_vendor(
    data_dir: &Path,
    vendor_dir: &Path,
    profile: &str,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(SetupProgress),
) -> Result<AssembledImage, SetupError> {
    let stage = create_stage(data_dir, "build")?;
    let out_dir = stage.join("out");
    let result = (|| -> Result<AssembledImage, SetupError> {
        fs::create_dir(&out_dir).map_err(|error| io_error(&out_dir, error))?;
        image::build_with_progress(vendor_dir, &out_dir, None, is_cancelled, &mut |progress| {
            on_progress(SetupProgress {
                phase: SetupPhase::Assembling,
                done_bytes: progress.done_bytes,
                total_bytes: progress.total_bytes,
            });
        })
        .map_err(|error| match error {
            image::BuildError::Cancelled => SetupError::Cancelled,
            image::BuildError::Io { source, .. } if is_no_space(&source) => SetupError::NoSpace,
            other => SetupError::InvalidImage(other.to_string()),
        })?;
        let super_raw = out_dir.join("super.raw");
        let gpt_raw = out_dir.join("gpt.raw");
        let rows = gpt::build_gpt_disk_with_progress(
            vendor_dir,
            &super_raw,
            &gpt_raw,
            gpt::DEFAULT_SIZE,
            "serapis",
            is_cancelled,
            &mut |progress| {
                on_progress(SetupProgress {
                    phase: SetupPhase::Assembling,
                    done_bytes: progress.done_bytes,
                    total_bytes: Some(progress.total_bytes.max(1)),
                });
            },
        )
        .map_err(|error| match error {
            gpt::GptError::Cancelled => SetupError::Cancelled,
            gpt::GptError::Io(error) if is_no_space(&error) => SetupError::NoSpace,
            gpt::GptError::Io(error) => SetupError::Gpt(error.to_string()),
        })?;
        if is_cancelled() {
            return Err(SetupError::Cancelled);
        }
        let artifacts = output_sizes(&out_dir)?;
        let disk_bytes = artifacts
            .iter()
            .find(|(name, _)| name == "gpt.raw")
            .map(|(_, bytes)| *bytes)
            .ok_or_else(|| SetupError::InvalidImage("gpt.raw was not staged".to_owned()))?;
        on_progress(SetupProgress {
            phase: SetupPhase::Finalizing,
            done_bytes: 0,
            total_bytes: None,
        });
        commit_outputs(&out_dir, data_dir, profile, &config_path(data_dir))?;
        Ok(AssembledImage {
            artifacts,
            disk_bytes,
            partitions: rows.len(),
        })
    })();
    cleanup_stage(data_dir, &stage);
    result
}

/// Validate an extracted vendor directory and commit its boot artifacts and session config.
pub fn assemble_from_vendor_dir(
    data_dir: &Path,
    vendor_dir: &Path,
    profile: &str,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(SetupProgress),
) -> Result<AssembledImage, SetupError> {
    if image_status(data_dir) == ImageStatus::Ready {
        return assembled_summary(data_dir);
    }
    if has_output_artifacts(data_dir) {
        return Err(SetupError::PartialImage);
    }
    ensure_safe_data_dir(data_dir)?;
    validate_extracted_tree(vendor_dir)?;
    check_space(data_dir, remaining_assembly_floor()?)?;
    build_from_vendor(data_dir, vendor_dir, profile, is_cancelled, on_progress)
}

/// Extract and assemble an archive if the data directory has no final output artifacts yet.
pub fn assemble_from_archive(
    data_dir: &Path,
    archive: &Path,
    sha256: &str,
    profile: &str,
    is_cancelled: &dyn Fn() -> bool,
    on_progress: &mut dyn FnMut(SetupProgress),
) -> Result<AssembledImage, SetupError> {
    if !is_sha256_hex(sha256) {
        return Err(SetupError::InvalidArchive(
            "archive digest is not 64 hexadecimal characters".to_owned(),
        ));
    }
    if !is_regular_file(archive) {
        return Err(SetupError::InvalidArchive(
            "archive is missing or not a regular file".to_owned(),
        ));
    }
    if image_status(data_dir) == ImageStatus::Ready {
        return assembled_summary(data_dir);
    }
    if has_output_artifacts(data_dir) {
        return Err(SetupError::PartialImage);
    }
    ensure_safe_data_dir(data_dir)?;
    let required = archive_present_floor(0)?;
    check_space(data_dir, required)?;
    list_archive_entries(archive, is_cancelled)?;

    let stage = create_stage(data_dir, sha256)?;
    let vendor_partial = stage.join("vendor.partial");
    let vendor_ready = stage.join("vendor.ready");
    let error_log = stage.join("tar.stderr");
    let result = (|| -> Result<AssembledImage, SetupError> {
        on_progress(SetupProgress {
            phase: SetupPhase::Extracting,
            done_bytes: 0,
            total_bytes: None,
        });
        let _extracted = extract_into_new_dir(archive, &vendor_partial, &error_log, is_cancelled)?;
        check_space(data_dir, remaining_assembly_floor()?)?;
        if is_cancelled() {
            return Err(SetupError::Cancelled);
        }
        fs::rename(&vendor_partial, &vendor_ready)
            .map_err(|error| io_error(&vendor_ready, error))?;
        build_from_vendor(data_dir, &vendor_ready, profile, is_cancelled, on_progress)
    })();
    cleanup_stage(data_dir, &stage);
    result
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code"
)]
mod tests {
    use super::*;

    fn names() -> Vec<String> {
        ALLOWED_VENDOR_ENTRIES
            .iter()
            .map(|name| (*name).to_owned())
            .collect()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("serapis-image-setup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn exact_nine_entries_are_accepted() {
        assert!(validate_archive_entries(&names()).is_ok());
    }

    #[test]
    fn traversal_absolute_nested_and_duplicate_entries_are_rejected() {
        for bad in [
            "../boot.img",
            "/boot.img",
            "C:\\boot.img",
            "./boot.img",
            "dir/boot.img",
            "boot.img\\..\\x",
            "extra.img",
            "",
        ] {
            let mut entries = names();
            entries.push(bad.to_owned());
            let error = validate_archive_entries(&entries).unwrap_err();
            assert!(
                matches!(error, SetupError::UnsafeArchive(_)),
                "{bad}: {error}"
            );
        }
        let mut duplicate = names();
        duplicate.push("boot.img".to_owned());
        assert!(matches!(
            validate_archive_entries(&duplicate).unwrap_err(),
            SetupError::UnsafeArchive(_)
        ));
    }

    #[test]
    fn missing_entry_is_rejected() {
        let mut entries = names();
        entries.pop();
        assert!(matches!(
            validate_archive_entries(&entries).unwrap_err(),
            SetupError::InvalidArchive(_)
        ));
    }

    #[test]
    fn disk_floor_matches_the_contract() {
        let clean = clean_start_floor(1_134_945_108).unwrap();
        assert_eq!(clean, 25_633_523_412);
        let present = archive_present_floor(0).unwrap();
        assert_eq!(present, 24_498_578_304);
        assert_eq!(remaining_assembly_floor().unwrap(), 22_548_578_304);
        assert_eq!(
            required_from_now(u64::MAX, false, 0)
                .unwrap_err()
                .to_string(),
            "disk-space calculation overflowed"
        );
    }

    #[test]
    fn disk_floor_boundary_is_exact() {
        let required = 24_498_578_304u64;
        let below = required - 1;
        let above = required + 1;
        assert!(check_space_available(required, required).is_ok());
        assert!(check_space_available(required, above).is_ok());
        let error = check_space_available(required, below).unwrap_err();
        assert!(matches!(
            error,
            SetupError::InsufficientSpace { required: got_required, available }
                if got_required == required && available == below
        ));
        assert!(check_space_available(0, 0).is_ok());
    }

    #[test]
    fn extracted_tree_rejects_links_and_extra_files() {
        let dir = temp_dir("tree");
        let vendor = dir.join("vendor");
        fs::create_dir(&vendor).unwrap();
        for name in ALLOWED_VENDOR_ENTRIES {
            fs::write(vendor.join(name), b"x").unwrap();
        }
        assert_eq!(
            validate_extracted_tree(&vendor).unwrap(),
            ALLOWED_VENDOR_ENTRIES.len() as u64
        );
        fs::write(vendor.join("extra.img"), b"x").unwrap();
        assert!(matches!(
            validate_extracted_tree(&vendor).unwrap_err(),
            SetupError::UnsafeArchive(_)
        ));
        fs::remove_file(vendor.join("extra.img")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(vendor.join("boot.img"), vendor.join("link")).unwrap();
            assert!(matches!(
                validate_extracted_tree(&vendor).unwrap_err(),
                SetupError::UnsafeArchive(_)
            ));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_restores_old_artifact_and_removes_stale_stage() {
        let dir = temp_dir("recovery");
        let target = dir.join("gpt.raw");
        let old = dir.join("gpt.raw.import.old");
        let part = dir.join("gpt.raw.import.part");
        fs::write(&old, b"old").unwrap();
        fs::write(&part, b"part").unwrap();
        fs::create_dir_all(dir.join(STAGE_DIR).join("stale")).unwrap();
        recover_stale_staging(&dir).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert!(!old.exists());
        assert!(!part.exists());
        assert!(!dir.join(STAGE_DIR).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    fn staged_out(dir: &Path) -> PathBuf {
        let out = dir.join("out");
        fs::create_dir_all(&out).unwrap();
        for name in OUTPUT_FILES {
            fs::write(out.join(name), format!("new-{name}")).unwrap();
        }
        out
    }

    #[test]
    fn commit_writes_outputs_and_session_config() {
        let dir = temp_dir("commit");
        let out = staged_out(&dir);
        let session = config_path(&dir);
        commit_outputs(&out, &dir, "phone", &session).unwrap();
        for name in OUTPUT_FILES {
            assert_eq!(
                fs::read(dir.join(name)).unwrap(),
                format!("new-{name}").as_bytes()
            );
        }
        assert!(launchable_image(&dir));
        assert_eq!(image_status(&dir), ImageStatus::Ready);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn commit_rolls_back_when_session_write_fails() {
        let dir = temp_dir("rollback");
        let old_gpt = dir.join("gpt.raw");
        fs::write(&old_gpt, b"old-gpt").unwrap();
        let out = staged_out(&dir);
        let session = config_path(&dir);
        let session_temp = session.with_extension("json.tmp");
        fs::create_dir(&session_temp).unwrap();
        let error = commit_outputs(&out, &dir, "phone", &session).unwrap_err();
        assert!(matches!(error, SetupError::Session(_)));
        assert_eq!(fs::read(&old_gpt).unwrap(), b"old-gpt");
        for name in OUTPUT_FILES {
            assert!(!part_path(&dir, name).exists());
            assert!(!old_path(&dir, name).exists());
            if name != "gpt.raw" {
                assert!(!dir.join(name).exists());
            }
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn launchable_classifier_requires_session_and_artifacts() {
        let dir = temp_dir("classifier");
        assert_eq!(image_status(&dir), ImageStatus::None);
        let out = staged_out(&dir);
        fs::remove_dir_all(&out).unwrap();
        let session = config_path(&dir);
        let config = SessionConfig {
            profile: "phone".to_owned(),
            memory_mb: 3072,
            gpu_mode: GpuMode::Guest,
            session: "serapis".to_owned(),
            image_dir: dir.clone(),
            disk: dir.join("gpt.raw"),
        };
        for name in OUTPUT_FILES {
            fs::write(dir.join(name), b"x").unwrap();
        }
        config.write(&session).unwrap();
        assert!(launchable_image(&dir));
        fs::remove_file(dir.join("gpt.raw")).unwrap();
        assert_eq!(image_status(&dir), ImageStatus::Partial);
        fs::remove_file(&session).unwrap();
        fs::remove_file(dir.join("kernel.bin")).unwrap();
        fs::remove_file(dir.join("initramfs.img")).unwrap();
        fs::remove_file(dir.join("bootconfig.txt")).unwrap();
        fs::remove_file(dir.join("super.raw")).unwrap();
        assert_eq!(image_status(&dir), ImageStatus::None);
        let _ = fs::remove_dir_all(&dir);
    }
}
