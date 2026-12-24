//! Serapis-owned custom AOSP image files, exact usage calculation, and safe deletion.

use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Only these direct children of the data root may be measured or deleted.
pub const IMAGE_FILES: [&str; 5] = [
    "kernel.bin",
    "initramfs.img",
    "bootconfig.txt",
    "super.raw",
    "gpt.raw",
];

const CORE_IMAGE_FILES: [&str; 3] = ["kernel.bin", "initramfs.img", "gpt.raw"];

/// Measured image usage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImageUsage {
    pub bytes: u64,
}

/// Result of an image deletion, including any per-file failure after partial progress.
#[derive(Debug)]
pub struct DeleteOutcome {
    pub freed_bytes: u64,
    pub error: Option<ImageStoreError>,
}

/// Why an image path or operation was refused.
#[derive(Debug)]
pub enum ImageStoreError {
    NotAllowed(String),
    OutsideRoot(String),
    Symlink(String),
    Overflow,
    Io { path: String, source: io::Error },
}

impl fmt::Display for ImageStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAllowed(name) => write!(formatter, "image file is not allowlisted: {name}"),
            Self::OutsideRoot(path) => {
                write!(formatter, "image path {path} is outside the data root")
            }
            Self::Symlink(path) => write!(formatter, "image path {path} is a symlink"),
            Self::Overflow => formatter.write_str("image size calculation overflowed"),
            Self::Io { path, source } => write!(formatter, "I/O error for {path}: {source}"),
        }
    }
}

impl std::error::Error for ImageStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

fn is_sha256_stem(stem: &str) -> bool {
    stem.len() == 64 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_channel_archive_name(name: &str) -> bool {
    let stem = name
        .strip_suffix(".zip")
        .or_else(|| name.strip_suffix(".zip.part"))
        .or_else(|| name.strip_suffix(".zip.part.download"));
    stem.is_some_and(is_sha256_stem)
}

fn import_artifact_base(name: &str) -> Option<&str> {
    let (base, suffix) = name.rsplit_once(".import")?;
    matches!(suffix, ".part" | ".old").then_some(base)
}

fn is_root_import_artifact_name(name: &str) -> bool {
    import_artifact_base(name).is_some_and(|base| IMAGE_FILES.contains(&base))
}

fn is_channel_import_artifact_name(name: &str) -> bool {
    matches!(name, ".import.part" | ".import.old")
        || import_artifact_base(name)
            .is_some_and(|base| base.strip_suffix(".zip").is_some_and(is_sha256_stem))
}

fn allowed_image_paths(data_root: &Path) -> Result<Vec<PathBuf>, ImageStoreError> {
    let mut paths = Vec::new();
    for name in IMAGE_FILES {
        for candidate in [
            name.to_owned(),
            format!("{name}.import.part"),
            format!("{name}.import.old"),
        ] {
            let path = data_root.join(&candidate);
            validate_image_path(data_root, &path)?;
            match std::fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.file_type().is_file() => paths.push(path),
                Ok(_) => return Err(ImageStoreError::NotAllowed(candidate)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(ImageStoreError::Io {
                        path: path.display().to_string(),
                        source,
                    });
                }
            }
        }
    }
    let images = data_root.join("images");
    match std::fs::symlink_metadata(&images) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(ImageStoreError::Symlink(images.display().to_string()));
        }
        Ok(metadata) if metadata.is_dir() => {
            let entries = std::fs::read_dir(&images).map_err(|source| ImageStoreError::Io {
                path: images.display().to_string(),
                source,
            })?;
            for entry in entries {
                let entry = entry.map_err(|source| ImageStoreError::Io {
                    path: images.display().to_string(),
                    source,
                })?;
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                if !is_channel_archive_name(name) && !is_channel_import_artifact_name(name) {
                    continue;
                }
                let path = entry.path();
                validate_image_path(data_root, &path)?;
                if let Ok(metadata) = std::fs::symlink_metadata(&path) {
                    if metadata.file_type().is_file() {
                        paths.push(path);
                    }
                }
            }
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(ImageStoreError::Io {
                path: images.display().to_string(),
                source,
            });
        }
    }
    Ok(paths)
}

/// Exact per-file sizes for allowlisted image files under the data root.
pub fn image_file_sizes(data_root: &Path) -> Result<Vec<(String, u64)>, ImageStoreError> {
    let mut sizes = Vec::new();
    for path in allowed_image_paths(data_root)? {
        let metadata = std::fs::symlink_metadata(&path).map_err(|source| ImageStoreError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        sizes.push((name.to_owned(), metadata.len()));
    }
    Ok(sizes)
}

/// Compute exact total bytes of allowlisted image files under the data root.
pub fn image_usage(data_root: &Path) -> Result<ImageUsage, ImageStoreError> {
    let mut bytes = 0_u64;
    for (_, len) in image_file_sizes(data_root)? {
        bytes = bytes.checked_add(len).ok_or(ImageStoreError::Overflow)?;
    }
    Ok(ImageUsage { bytes })
}

/// Delete only allowlisted image files and report exact freed bytes and any partial failure.
pub fn delete_image_files(data_root: &Path) -> Result<DeleteOutcome, ImageStoreError> {
    let paths = allowed_image_paths(data_root)?;
    let mut outcome = DeleteOutcome {
        freed_bytes: 0,
        error: None,
    };
    for path in paths {
        let len = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata.len(),
            Err(source) => {
                outcome.error.get_or_insert(ImageStoreError::Io {
                    path: path.display().to_string(),
                    source,
                });
                continue;
            }
        };
        match std::fs::remove_file(&path) {
            Ok(()) => {
                outcome.freed_bytes = outcome
                    .freed_bytes
                    .checked_add(len)
                    .ok_or(ImageStoreError::Overflow)?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                outcome.error.get_or_insert(ImageStoreError::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        }
    }
    Ok(outcome)
}

/// Refuse non-allowlisted names, paths outside the data root, and symlinks.
pub fn validate_image_path(data_root: &Path, path: &Path) -> Result<(), ImageStoreError> {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Err(ImageStoreError::NotAllowed(path.display().to_string()));
    };
    let root_match = path.parent() == Some(data_root)
        && (IMAGE_FILES.contains(&name) || is_root_import_artifact_name(name));
    let images = data_root.join("images");
    let archive_match = path.parent() == Some(images.as_path())
        && (is_channel_archive_name(name) || is_channel_import_artifact_name(name));
    if !root_match && !archive_match {
        if IMAGE_FILES.contains(&name)
            || is_channel_archive_name(name)
            || is_root_import_artifact_name(name)
            || is_channel_import_artifact_name(name)
        {
            return Err(ImageStoreError::OutsideRoot(path.display().to_string()));
        }
        return Err(ImageStoreError::NotAllowed(name.to_owned()));
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err(ImageStoreError::Symlink(path.display().to_string()))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(ImageStoreError::Io {
            path: path.display().to_string(),
            source,
        }),
    }
}

/// Whether the core local custom AOSP image files exist without symlinks.
pub fn has_local_image(data_root: &Path) -> bool {
    CORE_IMAGE_FILES.iter().all(|name| {
        let path = data_root.join(name);
        validate_image_path(data_root, &path).is_ok() && path.is_file()
    })
}

/// Format a byte count with one decimal in decimal units, or exact bytes below 1 KB.
pub fn format_freed_bytes(bytes: u64) -> String {
    const GB: u64 = 1_000_000_000;
    const MB: u64 = 1_000_000;
    const KB: u64 = 1_000;
    if bytes == 0 {
        return "0 B".to_owned();
    }
    if bytes >= GB {
        let tenths = bytes / 100_000_000;
        return format!("{}.{} GB", tenths / 10, tenths % 10);
    }
    if bytes >= MB {
        let tenths = bytes / 100_000;
        return format!("{}.{} MB", tenths / 10, tenths % 10);
    }
    if bytes >= KB {
        let tenths = bytes / 100;
        return format!("{}.{} KB", tenths / 10, tenths % 10);
    }
    format!("{bytes} B")
}

/// Result of importing a local image file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageImportOutcome {
    pub target: PathBuf,
    pub bytes: u64,
}

/// Live byte progress for importing a local image file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageImportProgress {
    pub copied_bytes: u64,
    pub total_bytes: u64,
}

/// Why importing a local image file was refused or stopped.
#[derive(Debug)]
pub enum ImageImportError {
    Missing,
    Directory,
    Symlink,
    Empty,
    Unsupported,
    Cancelled,
    Io { path: String, source: io::Error },
    Message(String),
}

impl fmt::Display for ImageImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => formatter.write_str("image file is missing"),
            Self::Directory => formatter.write_str("image path is a directory"),
            Self::Symlink => formatter.write_str("image path is a symlink"),
            Self::Empty => formatter.write_str("image file is empty"),
            Self::Unsupported => formatter.write_str("image file is unsupported"),
            Self::Cancelled => formatter.write_str("image import cancelled"),
            Self::Io { path, source } => write!(formatter, "I/O error for {path}: {source}"),
            Self::Message(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ImageImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Validate a local image file before importing it: regular, non-symlink, non-empty.
pub fn validate_import_source(path: &Path) -> Result<u64, ImageImportError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(ImageImportError::Missing);
        }
        Err(source) => {
            return Err(ImageImportError::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };
    if metadata.file_type().is_symlink() {
        return Err(ImageImportError::Symlink);
    }
    if metadata.is_dir() {
        return Err(ImageImportError::Directory);
    }
    if !metadata.is_file() {
        return Err(ImageImportError::Unsupported);
    }
    if metadata.len() == 0 {
        return Err(ImageImportError::Empty);
    }
    Ok(metadata.len())
}

fn import_temp_path(target: &Path) -> PathBuf {
    let mut name = target
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "image.import".into());
    name.push(".import.part");
    target.with_file_name(name)
}

fn import_backup_path(target: &Path) -> PathBuf {
    let mut name = target
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "image.import".into());
    name.push(".import.old");
    target.with_file_name(name)
}

fn commit_import(temp: &Path, target: &Path) -> Result<(), ImageImportError> {
    let backup = import_backup_path(target);
    match std::fs::remove_file(&backup) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(ImageImportError::Io {
                path: backup.display().to_string(),
                source,
            });
        }
    }
    let had_existing = match std::fs::symlink_metadata(target) {
        Ok(metadata) if metadata.file_type().is_file() => true,
        Ok(_) => {
            return Err(ImageImportError::Message(format!(
                "image target is not a regular file: {}",
                target.display()
            )));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(source) => {
            return Err(ImageImportError::Io {
                path: target.display().to_string(),
                source,
            });
        }
    };
    if had_existing {
        std::fs::rename(target, &backup).map_err(|source| ImageImportError::Io {
            path: target.display().to_string(),
            source,
        })?;
    }
    match std::fs::rename(temp, target) {
        Ok(()) => {
            if had_existing {
                if let Err(error) = std::fs::remove_file(&backup) {
                    crate::shell_log!("import backup cleanup failed: {error}");
                }
            }
            Ok(())
        }
        Err(source) => {
            if had_existing {
                if let Err(error) = std::fs::rename(&backup, target) {
                    crate::shell_log!("import backup restore failed: {error}");
                }
            }
            Err(ImageImportError::Io {
                path: target.display().to_string(),
                source,
            })
        }
    }
}

/// Copy a validated local image into the allowlisted image location with progress and cancellation.
pub fn import_image_with_progress<F, C>(
    data_dir: &Path,
    source: &Path,
    mut on_progress: F,
    is_cancelled: C,
) -> Result<ImageImportOutcome, ImageImportError>
where
    F: FnMut(ImageImportProgress),
    C: Fn() -> bool,
{
    let size = validate_import_source(source)?;
    let Some(source_name) = source.file_name().and_then(|name| name.to_str()) else {
        return Err(ImageImportError::Unsupported);
    };
    let root_image = IMAGE_FILES.contains(&source_name);
    let zip_archive = !root_image
        && source
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
    if !root_image && !zip_archive {
        return Err(ImageImportError::Unsupported);
    }
    let images_dir = data_dir.join("images");
    let (temp, known_target) = if root_image {
        std::fs::create_dir_all(data_dir).map_err(|source| ImageImportError::Io {
            path: data_dir.display().to_string(),
            source,
        })?;
        let target = data_dir.join(source_name);
        validate_image_path(data_dir, &target)
            .map_err(|error| ImageImportError::Message(error.to_string()))?;
        (import_temp_path(&target), Some(target))
    } else {
        std::fs::create_dir_all(&images_dir).map_err(|source| ImageImportError::Io {
            path: images_dir.display().to_string(),
            source,
        })?;
        match std::fs::symlink_metadata(&images_dir) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(ImageImportError::Symlink);
            }
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                return Err(ImageImportError::Message(
                    "images path is not a directory".to_owned(),
                ));
            }
            Err(source) => {
                return Err(ImageImportError::Io {
                    path: images_dir.display().to_string(),
                    source,
                });
            }
        }
        (images_dir.join(".import.part"), None)
    };
    match std::fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            return Err(ImageImportError::Io {
                path: temp.display().to_string(),
                source,
            });
        }
    }
    on_progress(ImageImportProgress {
        copied_bytes: 0,
        total_bytes: size,
    });
    let copy_result = copy_import_file(source, &temp, size, &mut on_progress, &is_cancelled);
    if let Err(error) = copy_result {
        return Err(cleanup_temp(&temp, error));
    }
    let target = match known_target {
        Some(target) => target,
        None => {
            if is_cancelled() {
                return Err(cleanup_temp(&temp, ImageImportError::Cancelled));
            }
            let sha = match serapis_provision::channel_v2::sha256_file(&temp) {
                Ok(sha) => sha,
                Err(error) => {
                    return Err(cleanup_temp(
                        &temp,
                        ImageImportError::Message(error.to_string()),
                    ));
                }
            };
            if is_cancelled() {
                return Err(cleanup_temp(&temp, ImageImportError::Cancelled));
            }
            let target = images_dir.join(format!("{sha}.zip"));
            if let Err(error) = validate_image_path(data_dir, &target) {
                return Err(cleanup_temp(
                    &temp,
                    ImageImportError::Message(error.to_string()),
                ));
            }
            target
        }
    };
    if let Err(error) = commit_import(&temp, &target) {
        return Err(cleanup_temp(&temp, error));
    }
    on_progress(ImageImportProgress {
        copied_bytes: size,
        total_bytes: size,
    });
    Ok(ImageImportOutcome {
        target,
        bytes: size,
    })
}

fn copy_import_file<F, C>(
    source: &Path,
    temp: &Path,
    expected_size: u64,
    on_progress: &mut F,
    is_cancelled: &C,
) -> Result<(), ImageImportError>
where
    F: FnMut(ImageImportProgress),
    C: Fn() -> bool,
{
    let mut reader = std::fs::File::open(source).map_err(|source_error| ImageImportError::Io {
        path: source.display().to_string(),
        source: source_error,
    })?;
    let mut writer = std::fs::File::create(temp).map_err(|source_error| ImageImportError::Io {
        path: temp.display().to_string(),
        source: source_error,
    })?;
    let mut buffer = [0_u8; 256 * 1024];
    let mut copied = 0_u64;
    let mut reported = 0_u64;
    let progress_step = (expected_size / 100).max(1);
    loop {
        if is_cancelled() {
            return Err(ImageImportError::Cancelled);
        }
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(source_error) => {
                return Err(ImageImportError::Io {
                    path: source.display().to_string(),
                    source: source_error,
                });
            }
        };
        let chunk = buffer.get(..read).ok_or_else(|| {
            ImageImportError::Message("read exceeded the import buffer".to_owned())
        })?;
        writer
            .write_all(chunk)
            .map_err(|source_error| ImageImportError::Io {
                path: temp.display().to_string(),
                source: source_error,
            })?;
        let read_u64 = u64::try_from(read)
            .map_err(|_| ImageImportError::Message("import read size overflowed".to_owned()))?;
        copied = copied
            .checked_add(read_u64)
            .ok_or_else(|| ImageImportError::Message("import size overflowed".to_owned()))?;
        if copied > expected_size {
            return Err(ImageImportError::Message(
                "source image changed during import".to_owned(),
            ));
        }
        if copied.saturating_sub(reported) >= progress_step || copied == expected_size {
            on_progress(ImageImportProgress {
                copied_bytes: copied,
                total_bytes: expected_size,
            });
            reported = copied;
        }
    }
    writer
        .flush()
        .and_then(|()| writer.sync_all())
        .map_err(|source_error| ImageImportError::Io {
            path: temp.display().to_string(),
            source: source_error,
        })?;
    if copied != expected_size {
        return Err(ImageImportError::Message(
            "source image changed during import".to_owned(),
        ));
    }
    Ok(())
}

fn cleanup_temp(temp: &Path, primary: ImageImportError) -> ImageImportError {
    match std::fs::remove_file(temp) {
        Ok(()) => primary,
        Err(error) if error.kind() == io::ErrorKind::NotFound => primary,
        Err(error) => {
            crate::shell_log!("image import temp cleanup failed: {error}");
            primary
        }
    }
}

#[cfg(any(windows, test))]
const IMAGE_PICKER_FILTER: &str =
    "Image files|kernel.bin;initramfs.img;bootconfig.txt;super.raw;gpt.raw;*.zip|All files|*.*";
#[cfg(any(windows, test))]
const APK_PICKER_FILTER: &str = "APK files|*.apk";

/// Reject only characters that could break the PowerShell single-quoted filter literal.
#[cfg(any(windows, test))]
fn picker_filter_is_safe(filter: &str) -> bool {
    !filter.contains(['\'', '"', '`', '\0', '\r', '\n'])
}

/// Open the native file picker for a local image file.
pub fn pick_image_file() -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        pick_windows_file(IMAGE_PICKER_FILTER)
    }
    #[cfg(not(windows))]
    {
        Err("Picker unavailable".to_owned())
    }
}

/// Open the native file picker filtered to Android APK files.
pub fn pick_apk_file() -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        pick_windows_file(APK_PICKER_FILTER)
    }
    #[cfg(not(windows))]
    {
        Err("Picker unavailable".to_owned())
    }
}

#[cfg(windows)]
fn pick_windows_file(filter: &str) -> Result<Option<PathBuf>, String> {
    use std::os::windows::process::CommandExt;
    let Some(powershell) = crate::phone_tools::resolve_windows_system_tool("powershell.exe") else {
        return Err("Picker failed".to_owned());
    };
    if !picker_filter_is_safe(filter) {
        return Err("Picker failed".to_owned());
    }
    let script = format!(
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; $d.Filter = '{filter}'; $d.CheckFileExists = $true; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ [Console]::Out.Write($d.FileName) }}"
    );
    let mut command = std::process::Command::new(powershell);
    command.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", &script]);
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
    let output = command
        .output()
        .map_err(|error| format!("cannot run file picker: {error}"))?;
    if !output.status.success() {
        return Err("Picker failed".to_owned());
    }
    let selected = String::from_utf8_lossy(&output.stdout)
        .trim_end_matches(['\r', '\n'])
        .to_owned();
    if selected.is_empty() {
        return Ok(None);
    }
    Ok(Some(PathBuf::from(selected)))
}

/// Allowlisted root image paths under the data root.
pub fn image_paths(data_root: &Path) -> Vec<PathBuf> {
    IMAGE_FILES
        .iter()
        .map(|name| data_root.join(name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_picker_filters_are_safe_for_powershell() {
        assert!(picker_filter_is_safe(IMAGE_PICKER_FILTER));
        assert!(picker_filter_is_safe(APK_PICKER_FILTER));
        assert!(APK_PICKER_FILTER.contains("*.apk"));
        assert!(!picker_filter_is_safe("bad'filter"));
        assert!(!picker_filter_is_safe("bad\nfilter"));
    }
}
