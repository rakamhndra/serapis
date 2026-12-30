//! Per-package app icon cache and std-only ICO/PNG encoders for BGRA pixels.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::shortcuts::app_user_model_id;

/// Directory under the data directory that holds cached app icons.
pub const APP_ICONS_DIR: &str = "app-icons";
/// Cached Windows icon file name.
pub const ICON_ICO_FILE: &str = "icon.ico";
/// Cached scrcpy window icon file name.
pub const SCRCPY_PNG_FILE: &str = "scrcpy.png";
/// Reserved directory name for the neutral fallback icon.
pub const FALLBACK_ICON_DIR: &str = "_fallback";
/// Default square icon edge in pixels.
pub const ICON_SIZE: usize = 96;

/// Why a package or icon input was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppIdentityError {
    InvalidPackage(String),
    InvalidDimensions(String),
}

impl fmt::Display for AppIdentityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPackage(message) => write!(formatter, "invalid app package: {message}"),
            Self::InvalidDimensions(message) => write!(formatter, "invalid icon pixels: {message}"),
        }
    }
}

impl std::error::Error for AppIdentityError {}

/// Paths of one cached app icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedIcon {
    pub dir: PathBuf,
    pub ico: PathBuf,
    pub png: PathBuf,
}

/// Validate an Android package with the shortcut AppUserModelID rules.
pub fn validate_package(package: &str) -> Result<(), AppIdentityError> {
    app_user_model_id(package)
        .map(|_| ())
        .map_err(|error| AppIdentityError::InvalidPackage(error.to_string()))
}

/// Per-package icon cache directory under `<data-dir>/app-icons/<package>`.
pub fn icon_dir(data_dir: &Path, package: &str) -> Result<PathBuf, AppIdentityError> {
    validate_package(package)?;
    Ok(data_dir.join(APP_ICONS_DIR).join(package))
}

/// Cached `.ico` path for one validated package.
pub fn ico_path(data_dir: &Path, package: &str) -> Result<PathBuf, AppIdentityError> {
    icon_dir(data_dir, package).map(|dir| dir.join(ICON_ICO_FILE))
}

/// Cached `scrcpy.png` path for one validated package.
pub fn png_path(data_dir: &Path, package: &str) -> Result<PathBuf, AppIdentityError> {
    icon_dir(data_dir, package).map(|dir| dir.join(SCRCPY_PNG_FILE))
}

fn validate_square(bgra: &[u8], size: u32) -> Result<usize, AppIdentityError> {
    let size_usize = usize::try_from(size)
        .map_err(|_| AppIdentityError::InvalidDimensions("size does not fit memory".to_owned()))?;
    if !(1..=256).contains(&size) {
        return Err(AppIdentityError::InvalidDimensions(format!(
            "size {size} is outside 1..=256"
        )));
    }
    let expected = size_usize
        .checked_mul(size_usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| AppIdentityError::InvalidDimensions("pixel count overflow".to_owned()))?;
    if bgra.len() != expected {
        return Err(AppIdentityError::InvalidDimensions(format!(
            "expected {expected} BGRA bytes for {size}x{size}, got {}",
            bgra.len()
        )));
    }
    Ok(size_usize)
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// Encode square BGRA pixels as a one-frame 32-bit BMP `.ico` file.
pub fn encode_ico(bgra: &[u8], size: u32) -> Result<Vec<u8>, AppIdentityError> {
    let side = validate_square(bgra, size)?;
    let row_bytes = side
        .checked_mul(4)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("row size overflow".to_owned()))?;
    let xor_len = row_bytes
        .checked_mul(side)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("pixel buffer overflow".to_owned()))?;
    let mask_stride = side
        .checked_add(31)
        .and_then(|value| value.checked_div(32))
        .and_then(|value| value.checked_mul(4))
        .ok_or_else(|| AppIdentityError::InvalidDimensions("mask size overflow".to_owned()))?;
    let mask_len = mask_stride
        .checked_mul(side)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("mask buffer overflow".to_owned()))?;
    let dib_pixels_len = xor_len
        .checked_add(mask_len)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("pixel buffer overflow".to_owned()))?;
    let frame_len = 40usize
        .checked_add(dib_pixels_len)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("frame size overflow".to_owned()))?;
    let frame_len_u32 = u32::try_from(frame_len)
        .map_err(|_| AppIdentityError::InvalidDimensions("frame too large".to_owned()))?;
    let dib_pixels_len_u32 = u32::try_from(dib_pixels_len)
        .map_err(|_| AppIdentityError::InvalidDimensions("DIB pixels too large".to_owned()))?;
    let width_u32 = u32::try_from(side)
        .map_err(|_| AppIdentityError::InvalidDimensions("width too large".to_owned()))?;
    let height_u32 = width_u32
        .checked_mul(2)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("height overflow".to_owned()))?;
    let width_byte = if side == 256 {
        0
    } else {
        u8::try_from(side)
            .map_err(|_| AppIdentityError::InvalidDimensions("width byte overflow".to_owned()))?
    };

    let mut out = Vec::with_capacity(22 + frame_len);
    push_u16(&mut out, 0);
    push_u16(&mut out, 1);
    push_u16(&mut out, 1);
    out.push(width_byte);
    out.push(width_byte);
    out.push(0);
    out.push(0);
    push_u16(&mut out, 1);
    push_u16(&mut out, 32);
    push_u32(&mut out, frame_len_u32);
    push_u32(&mut out, 22);

    push_u32(&mut out, 40);
    push_u32(&mut out, width_u32);
    push_u32(&mut out, height_u32);
    push_u16(&mut out, 1);
    push_u16(&mut out, 32);
    push_u32(&mut out, 0);
    push_u32(&mut out, dib_pixels_len_u32);
    push_u32(&mut out, 0);
    push_u32(&mut out, 0);
    push_u32(&mut out, 0);
    push_u32(&mut out, 0);

    let rows: Vec<&[u8]> = bgra.chunks_exact(row_bytes).collect();
    for row in rows.iter().rev() {
        out.extend_from_slice(row);
    }
    for row in rows.iter().rev() {
        let mut mask_row = Vec::with_capacity(mask_stride);
        for chunk in row.chunks(8 * 4) {
            let mut byte = 0u8;
            for (pixel_index, pixel) in chunk.as_chunks::<4>().0.iter().enumerate() {
                let transparent = pixel.get(3).copied() == Some(0);
                if transparent {
                    let bit = pixel_index
                        .checked_rem(8)
                        .and_then(|index| u8::try_from(index).ok())
                        .map(|index| 0x80u8 >> index)
                        .unwrap_or(0);
                    byte |= bit;
                }
            }
            mask_row.push(byte);
        }
        while mask_row.len() < mask_stride {
            mask_row.push(0);
        }
        out.extend_from_slice(&mask_row);
    }
    Ok(out)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut first = 1u32;
    let mut second = 0u32;
    for &byte in bytes {
        first = (first + u32::from(byte)) % 65_521;
        second = (second + first) % 65_521;
    }
    (second << 16) | first
}

fn zlib_stored(data: &[u8]) -> Result<Vec<u8>, AppIdentityError> {
    let mut out = vec![0x78, 0x01];
    if data.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
    } else {
        let mut chunks = data.chunks(65_535).peekable();
        while let Some(chunk) = chunks.next() {
            let final_block = u8::from(chunks.peek().is_none());
            out.push(final_block);
            let len = u16::try_from(chunk.len()).map_err(|_| {
                AppIdentityError::InvalidDimensions("deflate block too large".to_owned())
            })?;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(chunk);
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    Ok(out)
}

fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Result<(), AppIdentityError> {
    let len = u32::try_from(data.len())
        .map_err(|_| AppIdentityError::InvalidDimensions("PNG chunk too large".to_owned()))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut combined = Vec::with_capacity(kind.len() + data.len());
    combined.extend_from_slice(kind);
    combined.extend_from_slice(data);
    let crc = crc32(&combined);
    out.extend_from_slice(&crc.to_be_bytes());
    Ok(())
}

/// Encode square BGRA pixels as an RGBA PNG using stored deflate blocks.
pub fn encode_png(bgra: &[u8], size: u32) -> Result<Vec<u8>, AppIdentityError> {
    let side = validate_square(bgra, size)?;
    let row_bytes = side
        .checked_mul(4)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("row size overflow".to_owned()))?;
    let capacity = side.saturating_mul(row_bytes.saturating_add(1));
    let mut raw = Vec::with_capacity(capacity);
    for row in bgra.chunks_exact(row_bytes) {
        raw.push(0);
        for pixel in row.as_chunks::<4>().0 {
            let [blue, green, red, alpha] = *pixel;
            raw.extend_from_slice(&[red, green, blue, alpha]);
        }
    }
    let idat = zlib_stored(&raw)?;
    let width = u32::try_from(side)
        .map_err(|_| AppIdentityError::InvalidDimensions("width too large".to_owned()))?;

    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    push_chunk(&mut out, b"IHDR", &ihdr)?;
    push_chunk(&mut out, b"IDAT", &idat)?;
    push_chunk(&mut out, b"IEND", &[])?;
    Ok(out)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temp_name = path.as_os_str().to_os_string();
    temp_name.push(".tmp");
    let temp = PathBuf::from(temp_name);
    std::fs::write(&temp, bytes)?;
    match std::fs::rename(&temp, path) {
        Ok(()) => Ok(()),
        Err(first_error) => {
            if path.exists() {
                std::fs::remove_file(path)?;
                match std::fs::rename(&temp, path) {
                    Ok(()) => return Ok(()),
                    Err(second_error) => {
                        // Best-effort cleanup; the rename error is reported below.
                        if std::fs::remove_file(&temp).is_err() {
                            // The temp file is left for a later write to overwrite.
                        }
                        return Err(second_error);
                    }
                }
            }
            // Best-effort cleanup; the original rename error is reported below.
            if std::fs::remove_file(&temp).is_err() {
                // The temp file is left for a later write to overwrite.
            }
            Err(first_error)
        }
    }
}

fn write_icon_files(dir: &Path, bgra: &[u8], size: u32) -> io::Result<()> {
    let ico = encode_ico(bgra, size)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let png = encode_png(bgra, size)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    std::fs::create_dir_all(dir)?;
    write_atomic(&dir.join(ICON_ICO_FILE), &ico)?;
    write_atomic(&dir.join(SCRCPY_PNG_FILE), &png)
}

/// Write both `icon.ico` and `scrcpy.png` for one validated package.
pub fn write_icon_cache(
    data_dir: &Path,
    package: &str,
    bgra: &[u8],
    size: u32,
) -> io::Result<CachedIcon> {
    let dir = icon_dir(data_dir, package)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    write_icon_files(&dir, bgra, size)?;
    Ok(CachedIcon {
        ico: dir.join(ICON_ICO_FILE),
        png: dir.join(SCRCPY_PNG_FILE),
        dir,
    })
}

fn fallback_pixels(side: usize) -> Vec<u8> {
    let border = 4usize;
    let mut pixels = Vec::with_capacity(side.saturating_mul(side).saturating_mul(4));
    for y in 0..side {
        for x in 0..side {
            let on_border = x < border
                || y < border
                || x >= side.saturating_sub(border)
                || y >= side.saturating_sub(border);
            let [r, g, b] = if on_border {
                [0x6E, 0xBE, 0x9B]
            } else {
                [0x2E, 0x7D, 0x5B]
            };
            pixels.extend_from_slice(&[b, g, r, 0xFF]);
        }
    }
    pixels
}

/// Write the neutral fallback icon under `<data-dir>/app-icons/_fallback` and return its directory.
pub fn ensure_fallback_icon_dir(data_dir: &Path) -> io::Result<PathBuf> {
    let dir = data_dir.join(APP_ICONS_DIR).join(FALLBACK_ICON_DIR);
    let size = u32::try_from(ICON_SIZE)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "icon size overflow"))?;
    write_icon_files(&dir, &fallback_pixels(ICON_SIZE), size)?;
    Ok(dir)
}

/// Remove a cached package icon directory; a missing cache is not an error.
pub fn remove_icon_cache(data_dir: &Path, package: &str) -> io::Result<()> {
    let dir = icon_dir(data_dir, package)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
