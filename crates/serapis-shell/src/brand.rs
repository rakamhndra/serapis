//! Brand assets embedded in the shell binary.

use std::sync::{Arc, OnceLock};

use eframe::egui::{ColorImage, Context, IconData, TextureHandle, TextureOptions};

/// Edge length of the embedded RGBA application icon.
pub const ICON_WIDTH: u32 = 64;

/// Edge length of the embedded RGBA application icon.
pub const ICON_HEIGHT: u32 = 64;

/// Raw top-down RGBA pixels for the application icon.
pub const ICON_RGBA: &[u8] = include_bytes!("../../../assets/brand/serapis-icon-64.rgba");

/// Build the egui viewport icon once from the committed RGBA asset.
pub fn icon_data() -> Arc<IconData> {
    static ICON: OnceLock<Arc<IconData>> = OnceLock::new();
    Arc::clone(ICON.get_or_init(|| {
        Arc::new(IconData {
            rgba: ICON_RGBA.to_vec(),
            width: ICON_WIDTH,
            height: ICON_HEIGHT,
        })
    }))
}

/// Convert the embedded RGBA icon into an egui color image without an image decoder crate.
pub fn color_image() -> ColorImage {
    let width = usize::try_from(ICON_WIDTH).unwrap_or(64);
    let height = usize::try_from(ICON_HEIGHT).unwrap_or(64);
    ColorImage::from_rgba_unmultiplied([width, height], ICON_RGBA)
}

/// Upload the embedded brand icon once for the launcher header.
pub fn texture(ctx: &Context) -> TextureHandle {
    ctx.load_texture("serapis-brand-icon", color_image(), TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICO_BYTES: &[u8] = include_bytes!("../../../assets/brand/serapis.ico");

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

    #[test]
    fn embedded_icon_has_exact_rgba_length() {
        let expected =
            usize::try_from(ICON_WIDTH).unwrap() * usize::try_from(ICON_HEIGHT).unwrap() * 4;
        assert_eq!(ICON_RGBA.len(), expected);
    }

    #[test]
    fn embedded_icon_contains_non_transparent_pixels() {
        assert!(
            ICON_RGBA.chunks_exact(4).any(|pixel| pixel[3] != 0),
            "the icon must have visible pixels"
        );
    }

    #[test]
    fn icon_data_matches_the_embedded_asset() {
        let icon = icon_data();
        assert_eq!(icon.width, ICON_WIDTH);
        assert_eq!(icon.height, ICON_HEIGHT);
        assert_eq!(icon.rgba.as_slice(), ICON_RGBA);
        assert!(Arc::ptr_eq(&icon, &icon_data()));
    }

    #[test]
    fn ico_header_lists_every_required_frame() {
        assert_eq!(le_u16(ICO_BYTES, 0), 0);
        assert_eq!(le_u16(ICO_BYTES, 2), 1);
        assert_eq!(le_u16(ICO_BYTES, 4), 7);

        let expected = [16_u32, 24, 32, 48, 64, 128, 256];
        for (index, size) in expected.into_iter().enumerate() {
            let entry = 6 + index * 16;
            let width = if ICO_BYTES[entry] == 0 {
                256
            } else {
                u32::from(ICO_BYTES[entry])
            };
            let height = if ICO_BYTES[entry + 1] == 0 {
                256
            } else {
                u32::from(ICO_BYTES[entry + 1])
            };
            let bytes = le_u32(ICO_BYTES, entry + 8);
            let offset = le_u32(ICO_BYTES, entry + 12) as usize;
            let end = offset + usize::try_from(bytes).unwrap();

            assert_eq!(width, size, "frame {index} width");
            assert_eq!(height, size, "frame {index} height");
            assert!(end <= ICO_BYTES.len(), "frame {index} stays in the file");

            let frame = &ICO_BYTES[offset..end];
            if size == 256 {
                assert_eq!(&frame[..8], b"\x89PNG\r\n\x1a\n");
            } else {
                let header = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
                let width = u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]);
                let height = u32::from_le_bytes([frame[8], frame[9], frame[10], frame[11]]);
                let bits = u16::from_le_bytes([frame[14], frame[15]]);
                assert_eq!(header, 40, "frame {index} DIB header");
                assert_eq!(width, size, "frame {index} DIB width");
                assert_eq!(height, size * 2, "frame {index} DIB height");
                assert_eq!(bits, 32, "frame {index} DIB bits per pixel");
            }
        }
    }
}
