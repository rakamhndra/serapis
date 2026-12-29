//! Framework-neutral emerald/mint palette and WCAG contrast math.
//!
//! Colour roles match [`DESIGN.md`](../../../DESIGN.md) and are converted to
//! `egui::Color32` by the `theme` module.

/// An opaque 8-bit sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Build an opaque colour from 8-bit sRGB channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Build an opaque colour from a `0xRRGGBB` literal.
    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: (hex >> 16) as u8,
            g: (hex >> 8) as u8,
            b: hex as u8,
        }
    }
}

/// M3-style colour roles used by the host UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Roles {
    pub primary: Rgb,
    pub on_primary: Rgb,
    pub primary_container: Rgb,
    pub on_primary_container: Rgb,
    pub secondary: Rgb,
    pub on_secondary: Rgb,
    pub secondary_container: Rgb,
    pub on_secondary_container: Rgb,
    pub surface: Rgb,
    pub on_surface: Rgb,
    pub on_surface_variant: Rgb,
    pub surface_variant: Rgb,
    pub surface_container_lowest: Rgb,
    pub surface_container_low: Rgb,
    pub surface_container: Rgb,
    pub surface_container_high: Rgb,
    pub surface_container_highest: Rgb,
    pub outline: Rgb,
    pub outline_variant: Rgb,
    pub error: Rgb,
    pub on_error: Rgb,
    pub error_container: Rgb,
    pub on_error_container: Rgb,
}

/// Light scheme: Stitch emerald, mint, and soft mint paper.
pub const LIGHT: Roles = Roles {
    primary: Rgb::from_hex(0x006D3B),
    on_primary: Rgb::from_hex(0xFFFFFF),
    primary_container: Rgb::from_hex(0x8CF8B9),
    on_primary_container: Rgb::from_hex(0x00210F),
    secondary: Rgb::from_hex(0x2B6A48),
    on_secondary: Rgb::from_hex(0xFFFFFF),
    secondary_container: Rgb::from_hex(0xC9F2D7),
    on_secondary_container: Rgb::from_hex(0x072113),
    surface: Rgb::from_hex(0xF5FAF7),
    on_surface: Rgb::from_hex(0x111A15),
    on_surface_variant: Rgb::from_hex(0x3B4A42),
    surface_variant: Rgb::from_hex(0xD3E2DA),
    surface_container_lowest: Rgb::from_hex(0xFFFFFF),
    surface_container_low: Rgb::from_hex(0xEFF6F2),
    surface_container: Rgb::from_hex(0xE8F1EC),
    surface_container_high: Rgb::from_hex(0xE0EBE5),
    surface_container_highest: Rgb::from_hex(0xD7E4DD),
    outline: Rgb::from_hex(0x55665D),
    outline_variant: Rgb::from_hex(0xBCCAC2),
    error: Rgb::from_hex(0xBA1A1A),
    on_error: Rgb::from_hex(0xFFFFFF),
    error_container: Rgb::from_hex(0xFFDAD6),
    on_error_container: Rgb::from_hex(0x410002),
};

/// Dark scheme: Stitch mint on deep charcoal.
pub const DARK: Roles = Roles {
    primary: Rgb::from_hex(0x5DF2A5),
    on_primary: Rgb::from_hex(0x00391C),
    primary_container: Rgb::from_hex(0x064E2B),
    on_primary_container: Rgb::from_hex(0x8CF8B9),
    secondary: Rgb::from_hex(0x8CD7A8),
    on_secondary: Rgb::from_hex(0x07381F),
    secondary_container: Rgb::from_hex(0x144029),
    on_secondary_container: Rgb::from_hex(0xC9F2D7),
    surface: Rgb::from_hex(0x070B09),
    on_surface: Rgb::from_hex(0xF0F6F2),
    on_surface_variant: Rgb::from_hex(0xB4C5BC),
    surface_variant: Rgb::from_hex(0x2B3B33),
    surface_container_lowest: Rgb::from_hex(0x030504),
    surface_container_low: Rgb::from_hex(0x0D1310),
    surface_container: Rgb::from_hex(0x121A16),
    surface_container_high: Rgb::from_hex(0x19241E),
    surface_container_highest: Rgb::from_hex(0x223029),
    outline: Rgb::from_hex(0x7A8E83),
    outline_variant: Rgb::from_hex(0x2B3B33),
    error: Rgb::from_hex(0xFFB4AB),
    on_error: Rgb::from_hex(0x690005),
    error_container: Rgb::from_hex(0x93000A),
    on_error_container: Rgb::from_hex(0xFFDAD6),
};

/// Linearize one sRGB channel for WCAG relative luminance.
fn linear_channel(channel: u8) -> f64 {
    let value = f64::from(channel) / 255.0;
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance of an opaque colour.
fn relative_luminance(color: Rgb) -> f64 {
    0.2126 * linear_channel(color.r)
        + 0.7152 * linear_channel(color.g)
        + 0.0722 * linear_channel(color.b)
}

/// WCAG contrast ratio between two opaque colours.
pub fn contrast_ratio(foreground: Rgb, background: Rgb) -> f64 {
    let a = relative_luminance(foreground);
    let b = relative_luminance(background);
    let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}
