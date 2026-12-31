//! Host-side Android APK identity extraction with `apk-info`.

use std::fmt;
use std::io::Cursor;

use apk_info::structs::{ResTableEntry, ResourceValue, ResourceValueType};
use apk_info::{ARSC, AXML, ZipEntry};

use crate::app_identity::{CachedIcon, write_fallback_icon_cache, write_png_icon_cache};

const ANDROID_MANIFEST_PATH: &str = "AndroidManifest.xml";
const RESOURCE_TABLE_PATH: &str = "resources.arsc";
const MAX_ICON_BYTES: usize = 8 * 1024 * 1024;
const MAX_ALIAS_DEPTH: u8 = 8;

/// Why an APK identity could not be extracted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PhoneIdentityError {
    Zip(String),
    Manifest(String),
    MissingLabel,
}

impl fmt::Display for PhoneIdentityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Zip(message) => write!(formatter, "cannot read APK archive: {message}"),
            Self::Manifest(message) => write!(formatter, "cannot read APK manifest: {message}"),
            Self::MissingLabel => formatter.write_str("APK has no application label or package"),
        }
    }
}

impl std::error::Error for PhoneIdentityError {}

/// Encoding of an extracted raster icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconFormat {
    Png,
    WebP,
}

/// One raster icon selected from the APK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedIcon {
    pub path: String,
    pub format: IconFormat,
    pub bytes: Vec<u8>,
}

/// Application label and optional raster icon extracted from an APK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkIdentity {
    pub label: String,
    pub icon: Option<EncodedIcon>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IconCandidate {
    path: String,
    density: u16,
    format: IconFormat,
}

fn format_from_path(path: &str) -> Option<IconFormat> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some(IconFormat::Png)
    } else if lower.ends_with(".webp") {
        Some(IconFormat::WebP)
    } else {
        None
    }
}

fn detect_icon_format(bytes: &[u8]) -> Option<IconFormat> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(IconFormat::Png);
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()) {
        return Some(IconFormat::WebP);
    }
    None
}

fn format_rank(format: IconFormat) -> u8 {
    match format {
        IconFormat::Png => 0,
        IconFormat::WebP => 1,
    }
}

fn rank_icon_candidates(candidates: &[IconCandidate]) -> Vec<IconCandidate> {
    let mut ranked = candidates.to_vec();
    ranked.sort_by(|left, right| {
        right
            .density
            .cmp(&left.density)
            .then_with(|| format_rank(left.format).cmp(&format_rank(right.format)))
            .then_with(|| left.path.cmp(&right.path))
    });
    ranked.dedup_by(|left, right| {
        left.path.eq_ignore_ascii_case(&right.path) && left.format == right.format
    });
    ranked
}

fn fallback_label(package: &str) -> String {
    package
        .rsplit('.')
        .next()
        .filter(|segment| !segment.is_empty())
        .unwrap_or(package)
        .to_owned()
}

fn resource_id_for_attr(arsc: &ARSC, attr: &str) -> Option<u32> {
    let name = attr.strip_prefix('@')?;
    if name.starts_with("android:") {
        return None;
    }
    if let Some(id) = arsc.get_resource_id(name) {
        return Some(id);
    }
    let hex = name
        .strip_prefix("0x")
        .or_else(|| name.strip_prefix("0X"))
        .unwrap_or(name);
    if hex.len() == 8 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return u32::from_str_radix(hex, 16).ok();
    }
    None
}

fn collect_icon_candidates(arsc: &ARSC, id: u32, depth: u8, out: &mut Vec<IconCandidate>) {
    if depth >= MAX_ALIAS_DEPTH {
        return;
    }
    let Ok(package_id) = u8::try_from(id >> 24) else {
        return;
    };
    let Ok(type_id) = u8::try_from((id >> 16) & 0xff) else {
        return;
    };
    let Ok(entry_id) = u16::try_from(id & 0xffff) else {
        return;
    };
    for package in arsc
        .packages()
        .filter(|package| (package.header.id & 0xff) == u32::from(package_id))
    {
        for (config, type_map) in &package.resources {
            let Some(entries) = type_map.get(&type_id) else {
                continue;
            };
            let Some(entry) = entries.find(entry_id) else {
                continue;
            };
            let (_, _, density) = config.get_orientation_touchscreen_density();
            match entry {
                ResTableEntry::Default(default) => match default.value.data_type {
                    ResourceValueType::String => {
                        push_path_candidate(arsc, &default.value, density, out);
                    }
                    ResourceValueType::Reference | ResourceValueType::DynamicReference => {
                        collect_icon_candidates(arsc, default.value.data, depth + 1, out);
                    }
                    _ => {}
                },
                ResTableEntry::Compact(compact) => {
                    let Ok(type_byte) = u8::try_from(compact.flags >> 8) else {
                        continue;
                    };
                    let data_type = ResourceValueType::from(type_byte);
                    let value = ResourceValue {
                        size: 8,
                        res: 0,
                        data_type,
                        data: compact.data,
                    };
                    match value.data_type {
                        ResourceValueType::String => {
                            push_path_candidate(arsc, &value, density, out);
                        }
                        ResourceValueType::Reference | ResourceValueType::DynamicReference => {
                            collect_icon_candidates(arsc, compact.data, depth + 1, out);
                        }
                        _ => {}
                    }
                }
                ResTableEntry::Complex(_) | ResTableEntry::NoEntry => {}
            }
        }
    }
}

fn push_path_candidate(
    arsc: &ARSC,
    value: &ResourceValue,
    density: u16,
    out: &mut Vec<IconCandidate>,
) {
    let path = arsc.value_to_string(value);
    let Some(format) = format_from_path(&path) else {
        return;
    };
    out.push(IconCandidate {
        path,
        density,
        format,
    });
}

fn read_selected_icon(zip: &ZipEntry, candidates: &[IconCandidate]) -> Option<EncodedIcon> {
    for candidate in rank_icon_candidates(candidates) {
        let path = candidate.path.trim_start_matches('/');
        if path.is_empty() {
            continue;
        }
        let Ok((bytes, _)) = zip.read(path) else {
            continue;
        };
        if bytes.is_empty() || bytes.len() > MAX_ICON_BYTES {
            continue;
        }
        let Some(format) = detect_icon_format(&bytes) else {
            continue;
        };
        return Some(EncodedIcon {
            path: path.to_owned(),
            format,
            bytes,
        });
    }
    None
}

fn parse_apk_identity(zip: &ZipEntry) -> Result<ApkIdentity, PhoneIdentityError> {
    let (manifest, _) = zip
        .read(ANDROID_MANIFEST_PATH)
        .map_err(|error| PhoneIdentityError::Zip(error.to_string()))?;
    // A corrupt resource table is treated as absent, matching apk-info's own APK reader.
    let arsc = match zip.read(RESOURCE_TABLE_PATH) {
        Ok((data, _)) => {
            let mut slice = data.as_slice();
            ARSC::new(&mut slice).ok()
        }
        Err(_) => None,
    };
    let mut manifest_slice = manifest.as_slice();
    let axml = AXML::new(&mut manifest_slice, arsc.as_ref())
        .map_err(|error| PhoneIdentityError::Manifest(error.to_string()))?;
    let package = axml.get_attribute_value("manifest", "package", arsc.as_ref());
    let label = match axml.get_attribute_value("application", "label", arsc.as_ref()) {
        Some(label) if !label.trim().is_empty() => label.trim().to_owned(),
        _ => package
            .as_deref()
            .filter(|package| !package.is_empty())
            .map(fallback_label)
            .ok_or(PhoneIdentityError::MissingLabel)?,
    };

    let mut candidates = Vec::new();
    if let Some(application) = axml
        .root
        .descendants()
        .find(|element| element.name() == "application")
        && let Some(icon_attr) = application.attr("icon")
    {
        if icon_attr.starts_with('@') {
            if let Some(arsc) = arsc.as_ref()
                && let Some(id) = resource_id_for_attr(arsc, icon_attr)
            {
                collect_icon_candidates(arsc, id, 0, &mut candidates);
            }
        } else if let Some(format) = format_from_path(icon_attr) {
            candidates.push(IconCandidate {
                path: icon_attr.to_owned(),
                density: 0,
                format,
            });
        }
    }
    if candidates.is_empty()
        && let Some(resolved) = axml.get_attribute_value("application", "icon", arsc.as_ref())
        && let Some(format) = format_from_path(&resolved)
    {
        candidates.push(IconCandidate {
            path: resolved,
            density: 0,
            format,
        });
    }

    let icon = read_selected_icon(zip, &candidates);
    Ok(ApkIdentity { label, icon })
}

/// Extract the application label and best raster icon from APK bytes.
pub fn extract_apk_identity(bytes: &[u8]) -> Result<ApkIdentity, PhoneIdentityError> {
    if bytes.is_empty() {
        return Err(PhoneIdentityError::Zip("empty APK".to_owned()));
    }
    let zip = ZipEntry::from_reader(Cursor::new(bytes.to_vec()))
        .map_err(|error| PhoneIdentityError::Zip(error.to_string()))?;
    parse_apk_identity(&zip)
}

/// Write the extracted PNG icon, or the neutral fallback for WebP/vector/missing icons.
pub fn write_apk_icon_cache(
    data_dir: &std::path::Path,
    package: &str,
    identity: &ApkIdentity,
) -> std::io::Result<CachedIcon> {
    match identity.icon.as_ref() {
        Some(icon) if icon.format == IconFormat::Png => {
            write_png_icon_cache(data_dir, package, &icon.bytes)
        }
        _ => write_fallback_icon_cache(data_dir, package),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]
mod tests {
    use super::*;

    #[test]
    fn format_from_path_accepts_png_and_webp_only() {
        assert_eq!(format_from_path("res/a.PNG"), Some(IconFormat::Png));
        assert_eq!(format_from_path("res/a.webp"), Some(IconFormat::WebP));
        assert_eq!(format_from_path("res/a.xml"), None);
        assert_eq!(format_from_path("res/a.png.xml"), None);
    }

    #[test]
    fn detect_icon_format_checks_magic_bytes() {
        assert_eq!(
            detect_icon_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            Some(IconFormat::Png)
        );
        assert_eq!(
            detect_icon_format(b"RIFF\0\0\0\0WEBP"),
            Some(IconFormat::WebP)
        );
        assert_eq!(detect_icon_format(b"GIF89a"), None);
    }

    #[test]
    fn ranking_prefers_density_then_png_then_path() {
        let candidates = vec![
            IconCandidate {
                path: "res/b.webp".to_owned(),
                density: 640,
                format: IconFormat::WebP,
            },
            IconCandidate {
                path: "res/hdpi.png".to_owned(),
                density: 240,
                format: IconFormat::Png,
            },
            IconCandidate {
                path: "res/z.png".to_owned(),
                density: 640,
                format: IconFormat::Png,
            },
            IconCandidate {
                path: "res/a.png".to_owned(),
                density: 640,
                format: IconFormat::Png,
            },
            IconCandidate {
                path: "res/a.png".to_owned(),
                density: 640,
                format: IconFormat::Png,
            },
        ];
        let ranked = rank_icon_candidates(&candidates);
        let paths: Vec<&str> = ranked.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(
            paths,
            vec!["res/a.png", "res/z.png", "res/b.webp", "res/hdpi.png"]
        );
    }

    #[test]
    fn fallback_label_uses_last_package_segment() {
        assert_eq!(fallback_label("com.example.notes"), "notes");
        assert_eq!(fallback_label("single"), "single");
    }

    #[test]
    fn extraction_rejects_empty_and_non_zip_bytes() {
        assert!(matches!(
            extract_apk_identity(&[]),
            Err(PhoneIdentityError::Zip(_))
        ));
        assert!(matches!(
            extract_apk_identity(b"not an apk"),
            Err(PhoneIdentityError::Zip(_))
        ));
    }

    #[test]
    fn apk_icon_cache_writes_png_or_neutral_fallback() {
        let dir = std::env::temp_dir().join(format!(
            "serapis-phone-identity-{}-cache",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let png = crate::app_identity::encode_png(&[255u8; 4 * 4 * 4], 4).unwrap();
        let png_identity = ApkIdentity {
            label: "Phone App".to_owned(),
            icon: Some(EncodedIcon {
                path: "res/icon.png".to_owned(),
                format: IconFormat::Png,
                bytes: png.clone(),
            }),
        };
        let cached = write_apk_icon_cache(&dir, "com.example.phone", &png_identity).unwrap();
        assert_eq!(std::fs::read(&cached.png).unwrap(), png);

        let webp_identity = ApkIdentity {
            label: "Phone App".to_owned(),
            icon: Some(EncodedIcon {
                path: "res/icon.webp".to_owned(),
                format: IconFormat::WebP,
                bytes: b"RIFF\0\0\0\0WEBP".to_vec(),
            }),
        };
        let fallback = write_apk_icon_cache(&dir, "com.example.webp", &webp_identity).unwrap();
        assert_eq!(
            std::fs::read(&fallback.png).unwrap(),
            std::fs::read(
                write_fallback_icon_cache(&dir, "com.example.other")
                    .unwrap()
                    .png
            )
            .unwrap()
        );
        let no_icon = ApkIdentity {
            label: "No Icon".to_owned(),
            icon: None,
        };
        assert!(write_apk_icon_cache(&dir, "com.example.none", &no_icon).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
