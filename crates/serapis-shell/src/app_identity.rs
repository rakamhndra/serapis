//! Per-package app icon cache and std-only ICO/PNG encoders for BGRA pixels.

use std::collections::{BTreeMap, BTreeSet, HashMap};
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
/// Marker recorded after a phone icon extraction attempt completed.
pub const ICON_READY_FILE: &str = "identity.ready";
/// Reserved directory name for the neutral fallback icon.
pub const FALLBACK_ICON_DIR: &str = "_fallback";
/// Persistent app label and icon metadata file under the app-icons directory.
pub const APP_CACHE_FILE: &str = "apps.json";
/// Current app cache schema version.
pub const APP_CACHE_SCHEMA_VERSION: u32 = 1;
/// Default square icon edge in pixels.
pub const ICON_SIZE: usize = 96;
/// Maximum accepted encoded icon payload.
const MAX_ENCODED_ICON_BYTES: usize = 8 * 1024 * 1024;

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

fn png_dimensions(png: &[u8]) -> Result<(u32, u32), AppIdentityError> {
    const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if png.len() < 33 || png[..8] != PNG_SIGNATURE {
        return Err(AppIdentityError::InvalidDimensions(
            "icon is not a PNG image".to_owned(),
        ));
    }
    let ihdr_len = u32::from_be_bytes([png[8], png[9], png[10], png[11]]);
    if ihdr_len != 13 || &png[12..16] != b"IHDR" {
        return Err(AppIdentityError::InvalidDimensions(
            "PNG icon has no valid IHDR chunk".to_owned(),
        ));
    }
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return Err(AppIdentityError::InvalidDimensions(format!(
            "PNG icon dimensions {width}x{height} are outside 1..=256"
        )));
    }
    Ok((width, height))
}

/// Embed an encoded PNG icon as a one-frame PNG-compressed `.ico` file.
pub fn encode_ico_from_png(png: &[u8]) -> Result<Vec<u8>, AppIdentityError> {
    if png.len() > MAX_ENCODED_ICON_BYTES {
        return Err(AppIdentityError::InvalidDimensions(
            "PNG icon exceeds the size cap".to_owned(),
        ));
    }
    let (width, height) = png_dimensions(png)?;
    let width_byte = if width == 256 {
        0
    } else {
        u8::try_from(width)
            .map_err(|_| AppIdentityError::InvalidDimensions("width byte overflow".to_owned()))?
    };
    let height_byte = if height == 256 {
        0
    } else {
        u8::try_from(height)
            .map_err(|_| AppIdentityError::InvalidDimensions("height byte overflow".to_owned()))?
    };
    let png_len = u32::try_from(png.len())
        .map_err(|_| AppIdentityError::InvalidDimensions("PNG icon too large".to_owned()))?;
    let mut out = Vec::with_capacity(22 + png.len());
    push_u16(&mut out, 0);
    push_u16(&mut out, 1);
    push_u16(&mut out, 1);
    out.push(width_byte);
    out.push(height_byte);
    out.push(0);
    out.push(0);
    push_u16(&mut out, 1);
    push_u16(&mut out, 32);
    push_u32(&mut out, png_len);
    push_u32(&mut out, 22);
    out.extend_from_slice(png);
    Ok(out)
}

/// Write a PNG icon directly as `scrcpy.png` plus a PNG-compressed `.ico` frame.
pub fn write_png_icon_cache(data_dir: &Path, package: &str, png: &[u8]) -> io::Result<CachedIcon> {
    let dir = icon_dir(data_dir, package)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let ico = encode_ico_from_png(png)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    std::fs::create_dir_all(&dir)?;
    write_atomic(&dir.join(ICON_ICO_FILE), &ico)?;
    write_atomic(&dir.join(SCRCPY_PNG_FILE), png)?;
    Ok(CachedIcon {
        ico: dir.join(ICON_ICO_FILE),
        png: dir.join(SCRCPY_PNG_FILE),
        dir,
    })
}

/// Decode a 32-bit BGRA BMP (such as `serapis app icon -o`) into top-down pixels.
pub fn decode_bmp_bgra(bytes: &[u8]) -> Result<(u32, Vec<u8>), AppIdentityError> {
    if bytes.len() < 54 || &bytes[..2] != b"BM" {
        return Err(AppIdentityError::InvalidDimensions(
            "icon is not a BITMAPFILEHEADER BMP".to_owned(),
        ));
    }
    let le_u32 = |offset: usize| -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let le_i32 = |offset: usize| -> i32 {
        i32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let pixel_offset = usize::try_from(le_u32(10))
        .map_err(|_| AppIdentityError::InvalidDimensions("BMP offset overflow".to_owned()))?;
    let dib_size = le_u32(14);
    let width = le_i32(18);
    let height = le_i32(22);
    let planes = u16::from_le_bytes([bytes[26], bytes[27]]);
    let bpp = u16::from_le_bytes([bytes[28], bytes[29]]);
    let compression = le_u32(30);
    if dib_size < 40 || planes != 1 || bpp != 32 || compression != 0 {
        return Err(AppIdentityError::InvalidDimensions(
            "BMP icon must be an uncompressed 32-bit BGRA bitmap".to_owned(),
        ));
    }
    if width <= 0 || height == 0 {
        return Err(AppIdentityError::InvalidDimensions(
            "BMP icon has invalid dimensions".to_owned(),
        ));
    }
    let width_u32 = u32::try_from(width)
        .map_err(|_| AppIdentityError::InvalidDimensions("BMP width overflow".to_owned()))?;
    let width_usize = usize::try_from(width)
        .map_err(|_| AppIdentityError::InvalidDimensions("BMP width overflow".to_owned()))?;
    let height_abs = height.unsigned_abs();
    let height_usize = usize::try_from(height_abs)
        .map_err(|_| AppIdentityError::InvalidDimensions("BMP height overflow".to_owned()))?;
    if width_usize != height_usize || !(1..=256).contains(&width_u32) {
        return Err(AppIdentityError::InvalidDimensions(
            "BMP icon must be a square between 1 and 256 pixels".to_owned(),
        ));
    }
    let stride = width_usize
        .checked_mul(4)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("BMP stride overflow".to_owned()))?;
    let pixel_len = stride
        .checked_mul(height_usize)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("BMP pixel overflow".to_owned()))?;
    let end = pixel_offset
        .checked_add(pixel_len)
        .ok_or_else(|| AppIdentityError::InvalidDimensions("BMP size overflow".to_owned()))?;
    if pixel_offset < 54 || end > bytes.len() {
        return Err(AppIdentityError::InvalidDimensions(
            "BMP pixel data is out of bounds".to_owned(),
        ));
    }
    let pixels = &bytes[pixel_offset..end];
    let mut bgra = Vec::with_capacity(pixel_len);
    if height > 0 {
        for row in pixels.chunks_exact(stride).rev() {
            bgra.extend_from_slice(row);
        }
    } else {
        bgra.extend_from_slice(pixels);
    }
    Ok((width_u32, bgra))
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

fn write_fallback_files(dir: &Path) -> io::Result<()> {
    let size = u32::try_from(ICON_SIZE)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "icon size overflow"))?;
    write_icon_files(dir, &fallback_pixels(ICON_SIZE), size)
}

/// Write the neutral fallback icon under `<data-dir>/app-icons/_fallback` and return its directory.
pub fn ensure_fallback_icon_dir(data_dir: &Path) -> io::Result<PathBuf> {
    let dir = data_dir.join(APP_ICONS_DIR).join(FALLBACK_ICON_DIR);
    write_fallback_files(&dir)?;
    Ok(dir)
}

/// Write the neutral fallback icon into one package's cache directory.
pub fn write_fallback_icon_cache(data_dir: &Path, package: &str) -> io::Result<CachedIcon> {
    let dir = icon_dir(data_dir, package)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    write_fallback_files(&dir)?;
    Ok(CachedIcon {
        ico: dir.join(ICON_ICO_FILE),
        png: dir.join(SCRCPY_PNG_FILE),
        dir,
    })
}

/// Mark one package's cached icon as the result of a completed extraction attempt.
pub fn mark_phone_icon_ready(data_dir: &Path, package: &str) -> io::Result<()> {
    let dir = icon_dir(data_dir, package)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    write_atomic(&dir.join(ICON_READY_FILE), b"1")
}

/// Whether a phone icon extraction attempt already completed for this package.
pub fn phone_icon_ready(data_dir: &Path, package: &str) -> bool {
    icon_dir(data_dir, package)
        .map(|dir| dir.join(ICON_READY_FILE).is_file())
        .unwrap_or(false)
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

/// One cached package identity entry: real label and optional cached `.ico` path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppCacheEntry {
    pub label: Option<String>,
    pub icon: Option<String>,
}

/// Persistent label and icon metadata for the local AOSP app cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppCache {
    pub apps: BTreeMap<String, AppCacheEntry>,
}

fn cache_icon_value(package: &str) -> String {
    format!("{package}/{ICON_ICO_FILE}")
}

impl AppCache {
    /// Path of the persistent app cache file under `<data-dir>/app-icons`.
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(APP_ICONS_DIR).join(APP_CACHE_FILE)
    }

    /// Load the app cache; a missing file yields an empty cache and corruption is an error.
    pub fn load(data_dir: &Path) -> io::Result<Self> {
        let path = Self::path(data_dir);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let invalid = |message: String| io::Error::new(io::ErrorKind::InvalidData, message);
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| invalid(format!("cannot parse app cache JSON: {error}")))?;
        let object = value
            .as_object()
            .ok_or_else(|| invalid("app cache root must be an object".to_owned()))?;
        let version = object
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| invalid("app cache schema_version must be an integer".to_owned()))?;
        if version != u64::from(APP_CACHE_SCHEMA_VERSION) {
            return Err(invalid(format!(
                "unsupported app cache schema_version {version}"
            )));
        }
        let raw_apps = object
            .get("apps")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| invalid("app cache apps must be an object".to_owned()))?;
        let mut apps = BTreeMap::new();
        for (package, raw) in raw_apps {
            if validate_package(package).is_err() {
                continue;
            }
            let Some(entry) = raw.as_object() else {
                continue;
            };
            let label = entry
                .get("label")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|label| !label.is_empty())
                .map(str::to_owned);
            let expected_icon = cache_icon_value(package);
            let icon = entry
                .get("icon")
                .and_then(serde_json::Value::as_str)
                .filter(|icon| *icon == expected_icon)
                .map(str::to_owned);
            if label.is_none() && icon.is_none() {
                continue;
            }
            apps.insert(package.clone(), AppCacheEntry { label, icon });
        }
        Ok(Self { apps })
    }

    /// Persist the app cache atomically under `<data-dir>/app-icons/apps.json`.
    pub fn save(&self, data_dir: &Path) -> io::Result<()> {
        let mut apps = serde_json::Map::new();
        for (package, entry) in &self.apps {
            if validate_package(package).is_err() {
                continue;
            }
            let mut object = serde_json::Map::new();
            if let Some(label) = entry
                .label
                .as_deref()
                .map(str::trim)
                .filter(|label| !label.is_empty())
            {
                object.insert(
                    "label".to_owned(),
                    serde_json::Value::String(label.to_owned()),
                );
            }
            let expected_icon = cache_icon_value(package);
            if entry.icon.as_deref() == Some(expected_icon.as_str()) {
                object.insert("icon".to_owned(), serde_json::Value::String(expected_icon));
            }
            if object.is_empty() {
                continue;
            }
            apps.insert(package.clone(), serde_json::Value::Object(object));
        }
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "schema_version": APP_CACHE_SCHEMA_VERSION,
            "apps": apps,
        }))
        .map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("cannot encode app cache JSON: {error}"),
            )
        })?;
        let dir = data_dir.join(APP_ICONS_DIR);
        std::fs::create_dir_all(&dir)?;
        write_atomic(&Self::path(data_dir), &bytes)
    }

    /// Store one real label, returning whether the cache changed.
    pub fn set_label(&mut self, package: &str, label: &str) -> bool {
        if validate_package(package).is_err() {
            return false;
        }
        let label = label.trim();
        if label.is_empty() {
            return false;
        }
        let entry = self.apps.entry(package.to_owned()).or_default();
        if entry.label.as_deref() == Some(label) {
            return false;
        }
        entry.label = Some(label.to_owned());
        true
    }

    /// Record whether a package's cached `.ico` exists, returning whether the cache changed.
    pub fn set_icon(&mut self, package: &str, present: bool) -> bool {
        if validate_package(package).is_err() {
            return false;
        }
        let wanted = present.then(|| cache_icon_value(package));
        let entry = self.apps.entry(package.to_owned()).or_default();
        if entry.icon == wanted {
            return false;
        }
        entry.icon = wanted;
        true
    }

    /// Cached real label for one package, when known.
    pub fn label(&self, package: &str) -> Option<&str> {
        self.apps.get(package)?.label.as_deref()
    }

    /// Cached `.ico` path when the entry records an icon and the file exists.
    pub fn icon_path(&self, data_dir: &Path, package: &str) -> Option<PathBuf> {
        let entry = self.apps.get(package)?;
        let expected = cache_icon_value(package);
        if entry.icon.as_deref() != Some(expected.as_str()) {
            return None;
        }
        let path = ico_path(data_dir, package).ok()?;
        path.is_file().then_some(path)
    }

    /// All cached real labels as a package-to-label map.
    pub fn labels(&self) -> HashMap<String, String> {
        self.apps
            .iter()
            .filter_map(|(package, entry)| {
                entry
                    .label
                    .as_ref()
                    .map(|label| (package.clone(), label.clone()))
            })
            .collect()
    }

    /// Remove entries that are not in `keep` and return the removed packages.
    pub fn prune_to(&mut self, keep: &BTreeSet<String>) -> Vec<String> {
        let mut removed = Vec::new();
        self.apps.retain(|package, _| {
            if keep.contains(package) {
                true
            } else {
                removed.push(package.clone());
                false
            }
        });
        removed
    }
}
