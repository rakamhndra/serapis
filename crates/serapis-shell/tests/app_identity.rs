use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serapis_shell::app_identity::{
    APP_CACHE_FILE, AppCache, AppIdentityError, ICON_ICO_FILE, SCRCPY_PNG_FILE, decode_bmp_bgra,
    encode_ico, encode_ico_from_png, encode_png, ensure_fallback_icon_dir, ico_path, icon_dir,
    mark_phone_icon_ready, phone_icon_ready, png_path, remove_icon_cache,
    write_fallback_icon_cache, write_icon_cache, write_png_icon_cache,
};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

fn temp_data_dir(name: &str) -> PathBuf {
    let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "serapis-app-identity-{}-{id}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn le_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn le_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn be_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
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

fn decode_stored_png(png: &[u8]) -> (u32, u32, Vec<u8>) {
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut offset = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut idat = Vec::new();
    while offset < png.len() {
        let len = be_u32(png, offset) as usize;
        let kind = &png[offset + 4..offset + 8];
        let data = &png[offset + 8..offset + 8 + len];
        let stored_crc = be_u32(png, offset + 8 + len);
        assert_eq!(stored_crc, crc32(&png[offset + 4..offset + 8 + len]));
        match kind {
            b"IHDR" => {
                width = be_u32(data, 0);
                height = be_u32(data, 4);
                assert_eq!(data[8], 8);
                assert_eq!(data[9], 6);
                assert_eq!(&data[10..], &[0, 0, 0]);
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => assert!(data.is_empty()),
            _ => {}
        }
        offset += 12 + len;
    }
    assert_eq!(offset, png.len());
    assert_eq!(idat[0], 0x78);
    assert_eq!(idat[1], 0x01);
    let mut cursor = 2usize;
    let mut raw = Vec::new();
    loop {
        let final_block = idat[cursor] & 1;
        assert_eq!(idat[cursor] & 0xFE, 0);
        cursor += 1;
        let len = le_u16(&idat, cursor) as usize;
        cursor += 2;
        assert_eq!(le_u16(&idat, cursor), !(len as u16));
        cursor += 2;
        raw.extend_from_slice(&idat[cursor..cursor + len]);
        cursor += len;
        if final_block == 1 {
            break;
        }
    }
    let stored_adler = be_u32(&idat, cursor);
    assert_eq!(stored_adler, adler32(&raw));
    assert_eq!(cursor + 4, idat.len());
    let row_len = (width as usize) * 4 + 1;
    let mut rgba = Vec::new();
    for row in raw.chunks_exact(row_len) {
        assert_eq!(row[0], 0);
        rgba.extend_from_slice(&row[1..]);
    }
    (width, height, rgba)
}

#[test]
fn icon_paths_validate_package_and_reject_traversal() {
    let data_dir = PathBuf::from("data");
    let package = "com.example.app";
    let dir = icon_dir(&data_dir, package).unwrap();
    assert_eq!(dir, data_dir.join("app-icons").join(package));
    assert_eq!(
        ico_path(&data_dir, package).unwrap(),
        dir.join(ICON_ICO_FILE)
    );
    assert_eq!(
        png_path(&data_dir, package).unwrap(),
        dir.join(SCRCPY_PNG_FILE)
    );
    for bad in [
        "",
        "nodot",
        "../escape",
        "com..x",
        "com/../x",
        "1com.example",
    ] {
        assert!(
            matches!(
                icon_dir(&data_dir, bad),
                Err(AppIdentityError::InvalidPackage(_))
            ),
            "{bad:?} must be rejected"
        );
    }
}

#[test]
fn ico_encoder_writes_valid_single_frame_bmp_with_transparent_mask() {
    // 2x2 BGRA: top-left opaque red, top-right transparent, bottom-left green, bottom-right blue.
    let bgra = [0, 0, 255, 255, 0, 0, 0, 0, 0, 255, 0, 255, 255, 0, 0, 255];
    let ico = encode_ico(&bgra, 2).unwrap();
    assert_eq!(&ico[..6], &[0, 0, 1, 0, 1, 0]);
    assert_eq!(ico[6], 2);
    assert_eq!(ico[7], 2);
    assert_eq!(ico[8], 0);
    assert_eq!(ico[9], 0);
    assert_eq!(le_u16(&ico, 10), 1);
    assert_eq!(le_u16(&ico, 12), 32);
    let frame_len = le_u32(&ico, 14) as usize;
    let frame_offset = le_u32(&ico, 18) as usize;
    assert_eq!(frame_offset, 22);
    assert_eq!(frame_offset + frame_len, ico.len());
    assert!(frame_len <= 256 * 256 * 4 + 256 * 32 + 40);

    let dib = &ico[frame_offset..];
    assert_eq!(le_u32(dib, 0), 40);
    assert_eq!(le_u32(dib, 4), 2);
    assert_eq!(le_u32(dib, 8), 4, "ICO DIB height doubles for XOR + AND");
    assert_eq!(le_u16(dib, 12), 1);
    assert_eq!(le_u16(dib, 14), 32);
    assert_eq!(le_u32(dib, 16), 0, "BI_RGB");

    let xor = &dib[40..40 + 16];
    // Bottom-up: bottom row first (green, blue), then top row (red, transparent).
    assert_eq!(&xor[0..4], &[0, 255, 0, 255]);
    assert_eq!(&xor[4..8], &[255, 0, 0, 255]);
    assert_eq!(&xor[8..12], &[0, 0, 255, 255]);
    assert_eq!(xor[15], 0, "transparent pixel alpha is preserved");

    let and_row_stride = 4;
    let and = &dib[40 + 16..];
    assert_eq!(and.len(), and_row_stride * 2);
    // Bottom row has no transparent pixels; top-right pixel is bit 6 of the first byte.
    assert_eq!(and[and_row_stride], 0b0100_0000);
}

#[test]
fn png_encoder_emits_rgba_png_with_valid_crcs_and_bytes() {
    let bgra = [
        10, 20, 30, 255, 40, 50, 60, 0, 70, 80, 90, 128, 100, 110, 120, 255,
    ];
    let png = encode_png(&bgra, 2).unwrap();
    let (width, height, rgba) = decode_stored_png(&png);
    assert_eq!((width, height), (2, 2));
    assert_eq!(
        rgba,
        vec![
            30, 20, 10, 255, 60, 50, 40, 0, 90, 80, 70, 128, 120, 110, 100, 255
        ]
    );
    assert_eq!(png, encode_png(&bgra, 2).unwrap());
}

#[test]
fn encoders_reject_non_square_or_wrong_length_pixels() {
    assert!(matches!(
        encode_ico(&[0; 4], 0),
        Err(AppIdentityError::InvalidDimensions(_))
    ));
    assert!(matches!(
        encode_ico(&[0; 4], 2),
        Err(AppIdentityError::InvalidDimensions(_))
    ));
    assert!(matches!(
        encode_png(&[0; 3], 1),
        Err(AppIdentityError::InvalidDimensions(_))
    ));
    assert!(matches!(
        encode_png(&[0; 4], 257),
        Err(AppIdentityError::InvalidDimensions(_))
    ));
    assert!(encode_png(&[0u8; 4 * 4 * 4], 4).is_ok());
}

#[test]
fn app_cache_round_trips_labels_icons_and_prunes_stale_packages() {
    let data_dir = temp_data_dir("cache");
    let mut cache = AppCache::default();
    assert!(cache.set_label("com.example.app", "Example App"));
    assert!(!cache.set_label("com.example.app", "Example App"));
    assert!(!cache.set_label("../escape", "Bad"));
    assert!(cache.set_icon("com.example.app", true));
    cache.save(&data_dir).unwrap();
    assert!(AppCache::path(&data_dir).is_file());
    assert_eq!(
        AppCache::path(&data_dir),
        data_dir.join("app-icons").join(APP_CACHE_FILE)
    );
    let mut loaded = AppCache::load(&data_dir).unwrap();
    assert_eq!(loaded, cache);
    assert_eq!(loaded.label("com.example.app"), Some("Example App"));
    assert_eq!(
        loaded.labels().get("com.example.app").map(String::as_str),
        Some("Example App")
    );
    // The cache records the path, but icon_path only returns it when the file exists.
    assert_eq!(loaded.icon_path(&data_dir, "com.example.app"), None);
    let written = write_icon_cache(&data_dir, "com.example.app", &[255u8; 4 * 4 * 4], 4).unwrap();
    assert_eq!(
        loaded.icon_path(&data_dir, "com.example.app"),
        Some(written.ico)
    );

    loaded.set_label("com.example.stale", "Stale App");
    loaded.save(&data_dir).unwrap();
    let mut reloaded = AppCache::load(&data_dir).unwrap();
    assert_eq!(reloaded.apps.len(), 2);
    let keep = BTreeSet::from(["com.example.app".to_owned()]);
    let removed = reloaded.prune_to(&keep);
    assert_eq!(removed, vec!["com.example.stale".to_owned()]);
    assert_eq!(reloaded.apps.len(), 1);
    reloaded.save(&data_dir).unwrap();
    let after_prune = AppCache::load(&data_dir).unwrap();
    assert_eq!(after_prune.apps.len(), 1);
    assert!(after_prune.apps.contains_key("com.example.app"));
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn app_cache_handles_missing_corrupt_and_invalid_entries_cleanly() {
    let data_dir = temp_data_dir("cache-invalid");
    assert_eq!(AppCache::load(&data_dir).unwrap(), AppCache::default());
    let path = AppCache::path(&data_dir);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();

    std::fs::write(&path, b"{ not json").unwrap();
    assert!(AppCache::load(&data_dir).is_err());
    std::fs::write(&path, br#"{"schema_version":99,"apps":{}}"#).unwrap();
    assert!(AppCache::load(&data_dir).is_err());
    std::fs::write(
        &path,
        br#"{"schema_version":1,"apps":{
            "com.example.good":{"label":"Good","icon":"com.example.good/icon.ico"},
            "com.example.traversal":{"label":"Bad","icon":"../escape/icon.ico"},
            "../evil":{"label":"Evil"},
            "com.example.empty":{},
            "com.example.notobj":7
        }}"#,
    )
    .unwrap();
    let loaded = AppCache::load(&data_dir).unwrap();
    assert_eq!(loaded.apps.len(), 2);
    assert_eq!(loaded.label("com.example.good"), Some("Good"));
    assert_eq!(
        loaded.apps["com.example.good"].icon.as_deref(),
        Some("com.example.good/icon.ico")
    );
    assert_eq!(loaded.label("com.example.traversal"), Some("Bad"));
    assert_eq!(loaded.apps["com.example.traversal"].icon, None);
    assert!(!loaded.apps.contains_key("../evil"));
    assert!(!loaded.apps.contains_key("com.example.empty"));
    assert!(!loaded.apps.contains_key("com.example.notobj"));
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn png_in_ico_helper_embeds_png_frame_and_handles_256_icons() {
    let bgra = vec![128u8; 4 * 4 * 4];
    let png = encode_png(&bgra, 4).unwrap();
    let ico = encode_ico_from_png(&png).unwrap();
    assert_eq!(&ico[..6], &[0, 0, 1, 0, 1, 0]);
    assert_eq!(ico[6], 4);
    assert_eq!(ico[7], 4);
    assert_eq!(ico[8], 0);
    assert_eq!(ico[9], 0);
    assert_eq!(le_u16(&ico, 10), 1);
    assert_eq!(le_u16(&ico, 12), 32);
    assert_eq!(le_u32(&ico, 14) as usize, png.len());
    assert_eq!(le_u32(&ico, 18), 22);
    assert_eq!(&ico[22..], png.as_slice());

    let png_256 = encode_png(&[255u8; 256 * 256 * 4], 256).unwrap();
    let ico_256 = encode_ico_from_png(&png_256).unwrap();
    assert_eq!(ico_256[6], 0);
    assert_eq!(ico_256[7], 0);
    assert_eq!(le_u32(&ico_256, 14) as usize, png_256.len());

    assert!(matches!(
        encode_ico_from_png(b"not a png"),
        Err(AppIdentityError::InvalidDimensions(_))
    ));
}

#[test]
fn png_cache_writes_scrcpy_png_and_ico_and_fallback_marks_cache_ready() {
    let data_dir = temp_data_dir("png-cache");
    let bgra = vec![200u8; 4 * 4 * 4];
    let png = encode_png(&bgra, 4).unwrap();
    let cached = write_png_icon_cache(&data_dir, "com.example.phone", &png).unwrap();
    assert_eq!(std::fs::read(&cached.png).unwrap(), png);
    assert_eq!(
        std::fs::read(&cached.ico).unwrap(),
        encode_ico_from_png(&png).unwrap()
    );
    let fallback = write_fallback_icon_cache(&data_dir, "com.example.webp").unwrap();
    assert!(fallback.ico.is_file());
    assert!(fallback.png.is_file());
    assert!(!phone_icon_ready(&data_dir, "com.example.webp"));
    mark_phone_icon_ready(&data_dir, "com.example.webp").unwrap();
    assert!(phone_icon_ready(&data_dir, "com.example.webp"));
    let _ = std::fs::remove_dir_all(&data_dir);
}

fn bmp_32(width: i32, height: i32, pixels: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 54];
    out[..2].copy_from_slice(b"BM");
    let file_size = (54 + pixels.len()) as u32;
    out[2..6].copy_from_slice(&file_size.to_le_bytes());
    out[10..14].copy_from_slice(&54u32.to_le_bytes());
    out[14..18].copy_from_slice(&40u32.to_le_bytes());
    out[18..22].copy_from_slice(&width.to_le_bytes());
    out[22..26].copy_from_slice(&height.to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes());
    out[28..30].copy_from_slice(&32u16.to_le_bytes());
    out[34..38].copy_from_slice(&(pixels.len() as u32).to_le_bytes());
    out.extend_from_slice(pixels);
    out
}

#[test]
fn bmp_decoder_returns_top_down_bgra_for_bottom_up_and_top_down_files() {
    let top_row = [1u8, 2, 3, 4, 5, 6, 7, 8];
    let bottom_row = [9u8, 10, 11, 12, 13, 14, 15, 16];
    let mut bottom_up_pixels = Vec::new();
    bottom_up_pixels.extend_from_slice(&bottom_row);
    bottom_up_pixels.extend_from_slice(&top_row);
    let (size, bgra) = decode_bmp_bgra(&bmp_32(2, 2, &bottom_up_pixels)).unwrap();
    assert_eq!(size, 2);
    let mut expected = Vec::new();
    expected.extend_from_slice(&top_row);
    expected.extend_from_slice(&bottom_row);
    assert_eq!(bgra, expected);

    let mut top_down_pixels = Vec::new();
    top_down_pixels.extend_from_slice(&top_row);
    top_down_pixels.extend_from_slice(&bottom_row);
    let (size, bgra) = decode_bmp_bgra(&bmp_32(2, -2, &top_down_pixels)).unwrap();
    assert_eq!(size, 2);
    assert_eq!(bgra, expected);
    assert!(decode_bmp_bgra(b"not a bmp").is_err());
    assert!(decode_bmp_bgra(&bmp_32(2, 1, &bottom_up_pixels)).is_err());
}

#[test]
fn write_icon_cache_writes_both_files_and_cleanup_removes_only_that_package() {
    let data_dir = temp_data_dir("write");
    let pixels = vec![255u8; 8 * 8 * 4];
    let cached = write_icon_cache(&data_dir, "com.example.app", &pixels, 8).unwrap();
    assert_eq!(
        cached.dir,
        data_dir.join("app-icons").join("com.example.app")
    );
    assert!(cached.ico.is_file());
    assert!(cached.png.is_file());
    assert_eq!(
        std::fs::read(&cached.ico).unwrap(),
        encode_ico(&pixels, 8).unwrap()
    );
    assert_eq!(
        std::fs::read(&cached.png).unwrap(),
        encode_png(&pixels, 8).unwrap()
    );
    let fallback = ensure_fallback_icon_dir(&data_dir).unwrap();
    assert!(fallback.join(SCRCPY_PNG_FILE).is_file());
    assert!(fallback.join(ICON_ICO_FILE).is_file());
    let fallback_png = std::fs::read(fallback.join(SCRCPY_PNG_FILE)).unwrap();
    let (width, height, _) = decode_stored_png(&fallback_png);
    assert_eq!((width, height), (96, 96));

    remove_icon_cache(&data_dir, "com.example.app").unwrap();
    assert!(!cached.dir.exists());
    assert!(fallback.exists());
    remove_icon_cache(&data_dir, "com.example.app").unwrap();
    assert!(matches!(
        write_icon_cache(&data_dir, "../evil", &pixels, 8),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput
    ));
    assert!(matches!(
        remove_icon_cache(&data_dir, "../evil"),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
}
