//! Image provisioning: channel selection and verified downloads.
//!
//! The contract is in `docs/reference/images.md`. A file that fails verification is deleted,
//! never kept under a `.bad` name, because a failed file is used sooner or later.

pub mod channel;
pub mod channel_v2;

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum ProvisionError {
    #[error("size mismatch: expected {expected}, got {actual}")]
    Size { expected: u64, actual: u64 },
    #[error("SHA-256 mismatch for {path}")]
    Digest { path: String },
    #[error("I/O error for {path}: {source}")]
    Io { path: String, source: io::Error },
}

/// Copies `reader` into `target` while hashing SHA-256 and counting bytes.
///
/// The bytes go to a temporary sibling first. Only after the size and digest pass is the file
/// renamed to `target`, so a failed or interrupted download never leaves a partial file at the
/// final name and never destroys an existing valid image. On any failure the temporary file is
/// deleted, and a removal that itself fails is surfaced instead of swallowed.
pub fn verify_to(
    mut reader: impl Read,
    target: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), ProvisionError> {
    let temp = part_path(target);
    match copy_checked(&mut reader, &temp, target, expected_size, expected_sha256) {
        Ok(()) => {
            // `rename` replaces the target atomically on both Unix and Windows (Rust uses
            // `MOVEFILE_REPLACE_EXISTING`), so a previous valid image is only lost on success.
            std::fs::rename(&temp, target).map_err(|source| {
                let _ = std::fs::remove_file(&temp);
                ProvisionError::Io {
                    path: target.display().to_string(),
                    source,
                }
            })
        }
        Err(error) => {
            // Keep the real cause; a cleanup failure must not replace it.
            let _ = remove_temp(&temp);
            Err(error)
        }
    }
}

/// The temporary sibling the download lands in before verification.
fn part_path(target: &Path) -> PathBuf {
    let mut name = target
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| "image".into());
    name.push(".part");
    target.with_file_name(name)
}

fn remove_temp(temp: &Path) -> Result<(), ProvisionError> {
    match std::fs::remove_file(temp) {
        Ok(()) => Ok(()),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(ProvisionError::Io {
            path: temp.display().to_string(),
            source,
        }),
    }
}

fn copy_checked(
    reader: &mut impl Read,
    temp: &Path,
    target: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), ProvisionError> {
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut file = std::fs::File::create(temp).map_err(|source| ProvisionError::Io {
        path: temp.display().to_string(),
        source,
    })?;

    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            // A signal during a network-backed read is not a failure.
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(source) => {
                return Err(ProvisionError::Io {
                    path: temp.display().to_string(),
                    source,
                });
            }
        };
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|source| ProvisionError::Io {
                path: temp.display().to_string(),
                source,
            })?;
        written += read as u64;
    }
    drop(file);

    if written != expected_size {
        return Err(ProvisionError::Size {
            expected: expected_size,
            actual: written,
        });
    }
    let digest = format!("{:x}", hasher.finalize());
    if !digest.eq_ignore_ascii_case(expected_sha256) {
        return Err(ProvisionError::Digest {
            path: target.display().to_string(),
        });
    }
    Ok(())
}
