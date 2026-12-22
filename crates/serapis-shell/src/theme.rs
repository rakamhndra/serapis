//! Material 3 Expressive theme for the host UI.
//!
//! Tokens are defined in [`DESIGN.md`](../../../DESIGN.md): fixed light and dark
//! colour roles, the shape scale, spacing steps, and static Roboto typography.
//! The UI framework is `egui`, so tokens are applied through a custom theme.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{
    Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Margin, Stroke, TextStyle, Vec2, Visuals,
};

/// Roboto Regular (Apache-2.0, static TrueType, weight 400).
pub const ROBOTO_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");
/// Roboto Medium (Apache-2.0, static TrueType, weight 500).
pub const ROBOTO_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Medium.ttf");
/// Roboto Bold (Apache-2.0, static TrueType, weight 700).
pub const ROBOTO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Bold.ttf");

/// Key and primary family name for Roboto Regular.
pub const FONT_REGULAR: &str = "Roboto Regular";
/// Key for Roboto Medium.
pub const FONT_MEDIUM: &str = "Roboto Medium";
/// Key for Roboto Bold.
pub const FONT_BOLD: &str = "Roboto Bold";
/// Named family for emphasized medium-weight roles.
pub const FAMILY_MEDIUM: &str = "Roboto Medium";
/// Named family for emphasized bold-weight roles.
pub const FAMILY_BOLD: &str = "Roboto Bold";

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// M3-style colour roles used by the host UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Roles {
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub secondary: Color32,
    pub on_secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub surface: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub surface_variant: Color32,
    pub surface_container_lowest: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub error: Color32,
    pub on_error: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,
}

/// Light scheme: Nile Teal, Saffron, and warm paper.
pub const LIGHT: Roles = Roles {
    primary: rgb(0x006B5F),
    on_primary: rgb(0xFFFFFF),
    primary_container: rgb(0x9CF2E2),
    on_primary_container: rgb(0x00201C),
    secondary: rgb(0x7A5900),
    on_secondary: rgb(0xFFFFFF),
    secondary_container: rgb(0xFFDF9E),
    on_secondary_container: rgb(0x271900),
    surface: rgb(0xFBF8F2),
    on_surface: rgb(0x1A1C1B),
    on_surface_variant: rgb(0x3F4946),
    surface_variant: rgb(0xDAE5E1),
    surface_container_lowest: rgb(0xFFFFFF),
    surface_container_low: rgb(0xF5F1EA),
    surface_container: rgb(0xEFEAE2),
    surface_container_high: rgb(0xE9E4DC),
    surface_container_highest: rgb(0xE3DED6),
    outline: rgb(0x5A6663),
    outline_variant: rgb(0xC0C9C5),
    error: rgb(0xBA1A1A),
    on_error: rgb(0xFFFFFF),
    error_container: rgb(0xFFDAD6),
    on_error_container: rgb(0x410002),
};

/// Dark scheme: luminous teal, warm saffron, and near-black green paper.
pub const DARK: Roles = Roles {
    primary: rgb(0x80D5C6),
    on_primary: rgb(0x003731),
    primary_container: rgb(0x005048),
    on_primary_container: rgb(0x9CF2E2),
    secondary: rgb(0xF2C14E),
    on_secondary: rgb(0x3F2E00),
    secondary_container: rgb(0x5A4300),
    on_secondary_container: rgb(0xFFDF9E),
    surface: rgb(0x101412),
    on_surface: rgb(0xE1E3E0),
    on_surface_variant: rgb(0xBEC9C5),
    surface_variant: rgb(0x3F4946),
    surface_container_lowest: rgb(0x0B0F0D),
    surface_container_low: rgb(0x181C1A),
    surface_container: rgb(0x1C201E),
    surface_container_high: rgb(0x262B28),
    surface_container_highest: rgb(0x313633),
    outline: rgb(0x899391),
    outline_variant: rgb(0x3F4946),
    error: rgb(0xFFB4AB),
    on_error: rgb(0x690005),
    error_container: rgb(0x93000A),
    on_error_container: rgb(0xFFDAD6),
};

/// The 4 px spacing grid.
pub const SPACE: [f32; 6] = [4.0, 8.0, 12.0, 16.0, 24.0, 32.0];

/// M3 shape scale values in logical pixels.
pub const CORNER_NONE: u8 = 0;
pub const CORNER_EXTRA_SMALL: u8 = 4;
pub const CORNER_SMALL: u8 = 8;
pub const CORNER_MEDIUM: u8 = 12;
pub const CORNER_LARGE: u8 = 16;
pub const CORNER_LARGE_INCREASED: u8 = 20;
pub const CORNER_EXTRA_LARGE: u8 = 28;
pub const CORNER_EXTRA_LARGE_INCREASED: u8 = 32;
pub const CORNER_EXTRA_EXTRA_LARGE: u8 = 48;
pub const CORNER_FULL: u8 = u8::MAX;

/// Setup hero card (DESIGN.md shape role).
pub const CORNER_HERO_SETUP: u8 = CORNER_EXTRA_LARGE_INCREASED;
/// Secondary mode and content cards.
pub const CORNER_SECONDARY_CARD: u8 = CORNER_LARGE;
/// Inputs and standard controls.
pub const CORNER_INPUT: u8 = CORNER_MEDIUM;
/// Primary actions and selection indicators.
pub const CORNER_PRIMARY_ACTION: u8 = CORNER_FULL;

/// Pick the colour roles for a mode.
pub fn roles(dark: bool) -> &'static Roles {
    if dark { &DARK } else { &LIGHT }
}

/// Convert a shape token to an egui corner radius.
pub fn corner(radius: u8) -> CornerRadius {
    CornerRadius::same(radius)
}

/// Compute the optical inner radius: `inner = (outer - padding).max(0)`.
pub fn nested_radius(outer: u8, padding: u8) -> u8 {
    outer.saturating_sub(padding)
}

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
pub fn relative_luminance(color: Color32) -> f64 {
    debug_assert_eq!(
        color.a(),
        255,
        "contrast is only defined for opaque colours"
    );
    0.2126 * linear_channel(color.r())
        + 0.7152 * linear_channel(color.g())
        + 0.0722 * linear_channel(color.b())
}

/// WCAG contrast ratio between two opaque colours.
pub fn contrast_ratio(a: Color32, b: Color32) -> f64 {
    let a = relative_luminance(a);
    let b = relative_luminance(b);
    let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

/// The medium-weight Roboto family.
pub fn font_family_medium() -> FontFamily {
    FontFamily::Name(FAMILY_MEDIUM.into())
}

/// The bold-weight Roboto family.
pub fn font_family_bold() -> FontFamily {
    FontFamily::Name(FAMILY_BOLD.into())
}

/// Build the font definitions that register static Roboto weights.
pub fn font_definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        FONT_REGULAR.to_owned(),
        Arc::new(FontData::from_static(ROBOTO_REGULAR)),
    );
    fonts.font_data.insert(
        FONT_MEDIUM.to_owned(),
        Arc::new(FontData::from_static(ROBOTO_MEDIUM)),
    );
    fonts.font_data.insert(
        FONT_BOLD.to_owned(),
        Arc::new(FontData::from_static(ROBOTO_BOLD)),
    );

    let fallbacks: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name != "Ubuntu-Light")
        .collect();
    let family = |primary: &str| {
        let mut names = vec![primary.to_owned()];
        names.extend(fallbacks.iter().cloned());
        names
    };

    fonts
        .families
        .insert(FontFamily::Proportional, family(FONT_REGULAR));
    fonts
        .families
        .insert(FontFamily::Name(FAMILY_MEDIUM.into()), family(FONT_MEDIUM));
    fonts
        .families
        .insert(FontFamily::Name(FAMILY_BOLD.into()), family(FONT_BOLD));
    fonts
}

/// Build the `egui` visuals for a mode with explicit strokes and readable roles.
pub fn visuals(roles: &Roles, dark: bool) -> Visuals {
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = dark;
    visuals.panel_fill = roles.surface;
    visuals.window_fill = roles.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, roles.outline_variant);
    visuals.window_corner_radius = corner(CORNER_EXTRA_LARGE);
    visuals.menu_corner_radius = corner(CORNER_MEDIUM);
    visuals.faint_bg_color = roles.surface_container_low;
    visuals.extreme_bg_color = roles.surface_container_lowest;
    visuals.text_edit_bg_color = Some(roles.surface_container_lowest);
    visuals.code_bg_color = roles.surface_container_high;
    visuals.override_text_color = Some(roles.on_surface);
    visuals.weak_text_color = Some(roles.on_surface_variant);
    visuals.hyperlink_color = roles.primary;
    visuals.warn_fg_color = roles.secondary;
    visuals.error_fg_color = roles.error;
    visuals.button_frame = true;
    visuals.interact_cursor = Some(CursorIcon::PointingHand);

    visuals.selection.bg_fill = roles.primary_container;
    visuals.selection.stroke = Stroke::new(1.0_f32, roles.primary);

    let widgets = &mut visuals.widgets;
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = corner(CORNER_INPUT);
        widget.fg_stroke = Stroke::new(1.0_f32, roles.on_surface);
    }

    widgets.noninteractive.bg_fill = roles.surface;
    widgets.noninteractive.weak_bg_fill = roles.surface;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, roles.outline_variant);

    widgets.inactive.bg_fill = roles.surface_container;
    widgets.inactive.weak_bg_fill = roles.surface_container;
    widgets.inactive.bg_stroke = Stroke::new(1.0_f32, roles.outline_variant);
    widgets.inactive.fg_stroke = Stroke::new(1.0_f32, roles.on_surface_variant);

    widgets.hovered.bg_fill = roles.primary_container;
    widgets.hovered.weak_bg_fill = roles.primary_container;
    widgets.hovered.bg_stroke = Stroke::new(1.0_f32, roles.primary);
    widgets.hovered.fg_stroke = Stroke::new(1.0_f32, roles.on_primary_container);

    widgets.active.bg_fill = roles.primary_container;
    widgets.active.weak_bg_fill = roles.primary_container;
    widgets.active.bg_stroke = Stroke::new(2.0_f32, roles.primary);
    widgets.active.fg_stroke = Stroke::new(1.0_f32, roles.on_primary_container);

    widgets.open.bg_fill = roles.surface_container_high;
    widgets.open.weak_bg_fill = roles.surface_container_high;
    widgets.open.bg_stroke = Stroke::new(1.0_f32, roles.outline_variant);
    widgets.open.fg_stroke = Stroke::new(1.0_f32, roles.on_surface);

    visuals
}

/// The Material 3 type scale mapped to `egui` text styles using Roboto weights.
pub fn text_styles() -> BTreeMap<TextStyle, FontId> {
    let mut styles = BTreeMap::new();
    styles.insert(TextStyle::Heading, FontId::new(28.0, font_family_bold()));
    styles.insert(TextStyle::Body, FontId::new(16.0, FontFamily::Proportional));
    styles.insert(TextStyle::Button, FontId::new(14.0, font_family_bold()));
    styles.insert(TextStyle::Small, FontId::new(12.0, font_family_medium()));
    styles
}

/// Install the static Roboto font definitions once per context.
pub fn install_fonts(ctx: &Context) {
    ctx.set_fonts(font_definitions());
}

/// Apply the mode-dependent theme: visuals, type scale, spacing, and restrained motion.
pub fn apply(ctx: &Context, dark: bool) {
    ctx.set_visuals(visuals(roles(dark), dark));

    let mut style = (*ctx.style()).clone();
    // Extend, not replace: the guest-coordinates readout may use the default monospace style.
    style.text_styles.extend(text_styles());
    style.spacing.item_spacing = Vec2::new(SPACE[1], SPACE[1]);
    style.spacing.button_padding = Vec2::new(SPACE[2], SPACE[1]);
    style.spacing.window_margin = Margin::same(SPACE[2] as i8);
    // Short time-based easing; DESIGN.md explicitly avoids a hand-rolled spring engine.
    style.animation_time = 0.16;
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_constants_match_design_md() {
        assert_eq!(LIGHT.primary, rgb(0x006B5F));
        assert_eq!(DARK.primary, rgb(0x80D5C6));
        assert_eq!(LIGHT.surface, rgb(0xFBF8F2));
        assert_eq!(DARK.surface, rgb(0x101412));
        assert_eq!(LIGHT.secondary, rgb(0x7A5900));
        assert_eq!(DARK.secondary, rgb(0xF2C14E));
    }

    #[test]
    fn the_visuals_use_the_warm_surface_and_teal_selection() {
        let visuals = visuals(&LIGHT, false);
        assert_eq!(visuals.panel_fill, LIGHT.surface);
        assert_eq!(visuals.selection.bg_fill, LIGHT.primary_container);
        assert_eq!(visuals.selection.stroke.color, LIGHT.primary);
        assert_eq!(visuals.window_corner_radius, corner(CORNER_EXTRA_LARGE));
    }

    #[test]
    fn the_type_scale_has_body_button_and_heading_styles() {
        let styles = text_styles();
        assert_eq!(styles[&TextStyle::Body].size, 16.0);
        assert_eq!(styles[&TextStyle::Button].size, 14.0);
        assert_eq!(styles[&TextStyle::Heading].size, 28.0);
        assert_eq!(styles[&TextStyle::Heading].family, font_family_bold());
    }

    #[test]
    fn the_spacing_follows_the_four_px_grid() {
        for step in SPACE {
            assert_eq!(step % 4.0, 0.0, "{step} is off the 4 px grid");
        }
    }

    #[test]
    fn apply_preserves_the_default_monospace_style() {
        let ctx = Context::default();
        assert!(
            ctx.style().text_styles.contains_key(&TextStyle::Monospace),
            "egui ships a default monospace style"
        );

        apply(&ctx, true);

        assert!(
            ctx.style().text_styles.contains_key(&TextStyle::Monospace),
            "the theme must not drop the default monospace style"
        );
        assert_eq!(ctx.style().visuals.panel_fill, DARK.surface);
    }
}
