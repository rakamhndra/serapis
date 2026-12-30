use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serapis_shell::app_identity::{
    AppIdentityError, ICON_ICO_FILE, SCRCPY_PNG_FILE, encode_ico, encode_png,
    ensure_fallback_icon_dir, ico_path, icon_dir, png_path, remove_icon_cache, write_icon_cache,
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
