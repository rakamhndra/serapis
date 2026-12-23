//! Serapis-owned custom AOSP image files, exact usage calculation, and safe deletion.

use std::fmt;
use std::io;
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

fn is_channel_archive_name(name: &str) -> bool {
    let stem = name
        .strip_suffix(".zip")
        .or_else(|| name.strip_suffix(".zip.part"))
        .or_else(|| name.strip_suffix(".zip.part.download"));
    stem.is_some_and(|stem| stem.len() == 64 && stem.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn allowed_image_paths(data_root: &Path) -> Result<Vec<PathBuf>, ImageStoreError> {
    let mut paths = Vec::new();
    for name in IMAGE_FILES {
        let path = data_root.join(name);
        validate_image_path(data_root, &path)?;
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_file() => paths.push(path),
            Ok(_) => return Err(ImageStoreError::NotAllowed(name.to_owned())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(ImageStoreError::Io {
                    path: path.display().to_string(),
                    source,
                });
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
                if !is_channel_archive_name(name) {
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
    let root_match = path.parent() == Some(data_root) && IMAGE_FILES.contains(&name);
    let images = data_root.join("images");
    let archive_match = path.parent() == Some(images.as_path()) && is_channel_archive_name(name);
    if !root_match && !archive_match {
        if IMAGE_FILES.contains(&name) || is_channel_archive_name(name) {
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

/// Allowlisted root image paths under the data root.
pub fn image_paths(data_root: &Path) -> Vec<PathBuf> {
    IMAGE_FILES
        .iter()
        .map(|name| data_root.join(name))
        .collect()
}
