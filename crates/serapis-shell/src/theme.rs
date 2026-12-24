//! Material 3 Expressive theme for the host UI.
//!
//! Tokens are defined in [`DESIGN.md`](../../../DESIGN.md): fixed emerald/mint
//! light and dark colour roles, the shape scale, spacing steps, the scalloped
//! badge and wavy progress painter geometry, static Roboto typography, and
//! official Material Symbols Rounded icons.
//! The UI framework is `egui`, so tokens are applied through a custom theme.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui::{
    Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily, FontId,
    Margin, Painter, Pos2, Rect, Stroke, TextStyle, Vec2, Visuals,
};

/// Roboto Regular (Apache-2.0, static TrueType, weight 400).
pub const ROBOTO_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");
/// Roboto Medium (Apache-2.0, static TrueType, weight 500).
pub const ROBOTO_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Medium.ttf");
/// Roboto Bold (Apache-2.0, static TrueType, weight 700).
pub const ROBOTO_BOLD: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Bold.ttf");
/// Material Symbols Rounded (Apache-2.0, static subset of the official variable font).
pub const MATERIAL_SYMBOLS: &[u8] =
    include_bytes!("../../../assets/fonts/MaterialSymbolsRounded.ttf");

/// Key and primary family name for Roboto Regular.
pub const FONT_REGULAR: &str = "Roboto Regular";
/// Key for Roboto Medium.
pub const FONT_MEDIUM: &str = "Roboto Medium";
/// Key for Roboto Bold.
pub const FONT_BOLD: &str = "Roboto Bold";
/// Key and family name for the Material Symbols Rounded icon font.
pub const FONT_ICONS: &str = "Material Symbols Rounded";
/// Named family for Material Symbols Rounded glyphs.
pub const FAMILY_ICONS: &str = "Material Symbols Rounded";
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

/// Light scheme: Stitch emerald, mint, and soft mint paper.
pub const LIGHT: Roles = Roles {
    primary: rgb(0x006D3B),
    on_primary: rgb(0xFFFFFF),
    primary_container: rgb(0x8CF8B9),
    on_primary_container: rgb(0x00210F),
    secondary: rgb(0x2B6A48),
    on_secondary: rgb(0xFFFFFF),
    secondary_container: rgb(0xC9F2D7),
    on_secondary_container: rgb(0x072113),
    surface: rgb(0xF5FAF7),
    on_surface: rgb(0x111A15),
    on_surface_variant: rgb(0x3B4A42),
    surface_variant: rgb(0xD3E2DA),
    surface_container_lowest: rgb(0xFFFFFF),
    surface_container_low: rgb(0xEFF6F2),
    surface_container: rgb(0xE8F1EC),
    surface_container_high: rgb(0xE0EBE5),
    surface_container_highest: rgb(0xD7E4DD),
    outline: rgb(0x55665D),
    outline_variant: rgb(0xBCCAC2),
    error: rgb(0xBA1A1A),
    on_error: rgb(0xFFFFFF),
    error_container: rgb(0xFFDAD6),
    on_error_container: rgb(0x410002),
};

/// Dark scheme: Stitch mint on deep charcoal.
pub const DARK: Roles = Roles {
    primary: rgb(0x5DF2A5),
    on_primary: rgb(0x00391C),
    primary_container: rgb(0x064E2B),
    on_primary_container: rgb(0x8CF8B9),
    secondary: rgb(0x8CD7A8),
    on_secondary: rgb(0x07381F),
    secondary_container: rgb(0x144029),
    on_secondary_container: rgb(0xC9F2D7),
    surface: rgb(0x070B09),
    on_surface: rgb(0xF0F6F2),
    on_surface_variant: rgb(0xB4C5BC),
    surface_variant: rgb(0x2B3B33),
    surface_container_lowest: rgb(0x030504),
    surface_container_low: rgb(0x0D1310),
    surface_container: rgb(0x121A16),
    surface_container_high: rgb(0x19241E),
    surface_container_highest: rgb(0x223029),
    outline: rgb(0x7A8E83),
    outline_variant: rgb(0x2B3B33),
    error: rgb(0xFFB4AB),
    on_error: rgb(0x690005),
    error_container: rgb(0x93000A),
    on_error_container: rgb(0xFFDAD6),
};

/// Material 3 motion duration short3 (150 ms) for compact state changes.
pub const MOTION_SHORT3: f32 = 0.15;
/// Material 3 motion duration short4 (200 ms) for selection and container changes.
pub const MOTION_SHORT4: f32 = 0.2;

fn bezier_component(t: f32, p1: f32, p2: f32) -> f32 {
    let inverse = 1.0 - t;
    3.0 * inverse * inverse * t * p1 + 3.0 * inverse * t * t * p2 + t * t * t
}

/// Material 3 emphasized easing, `cubic-bezier(0.2, 0, 0, 1)`.
pub fn emphasized_ease(input: f32) -> f32 {
    let x = input.clamp(0.0, 1.0);
    let mut low = 0.0_f32;
    let mut high = 1.0_f32;
    for _ in 0..24 {
        let mid = (low + high) * 0.5;
        if bezier_component(mid, 0.2, 0.0) < x {
            low = mid;
        } else {
            high = mid;
        }
    }
    bezier_component((low + high) * 0.5, 0.0, 1.0).clamp(0.0, 1.0)
}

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

/// Apply an alpha fraction to an opaque role colour.
pub fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    let clamped = if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        1.0
    };
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (clamped * 255.0).round() as u8,
    )
}

/// Sample the Stitch M3 Expressive eight-sided cookie badge path into `rect`.
pub fn cookie_points(rect: Rect) -> Vec<Pos2> {
    const SEGMENTS: [(f32, f32, f32, f32, f32, f32); 8] = [
        (54.6, 22.6, 63.5, 32.0, 54.6, 41.4),
        (54.6, 41.4, 54.3, 54.3, 41.4, 54.6),
        (41.4, 54.6, 32.0, 63.5, 22.6, 54.6),
        (22.6, 54.6, 9.7, 54.3, 9.4, 41.4),
        (9.4, 41.4, 0.5, 32.0, 9.4, 22.6),
        (9.4, 22.6, 9.7, 9.7, 22.6, 9.4),
        (22.6, 9.4, 32.0, 0.5, 41.4, 9.4),
        (41.4, 9.4, 54.3, 9.7, 54.6, 22.6),
    ];
    let scale = rect.width().min(rect.height()) / 64.0;
    let to_pos = |x: f32, y: f32| Pos2::new(rect.left() + x * scale, rect.top() + y * scale);
    let mut points = Vec::with_capacity(SEGMENTS.len() * 6);
    for (start_x, start_y, control_x, control_y, end_x, end_y) in SEGMENTS {
        let start = Pos2::new(start_x, start_y);
        let control = Pos2::new(control_x, control_y);
        let end = Pos2::new(end_x, end_y);
        for step in 0..6 {
            let t = step as f32 / 6.0;
            let inverse = 1.0 - t;
            let x = inverse * inverse * start.x + 2.0 * inverse * t * control.x + t * t * end.x;
            let y = inverse * inverse * start.y + 2.0 * inverse * t * control.y + t * t * end.y;
            points.push(to_pos(x, y));
        }
    }
    points
}

/// Paint the M3 Expressive eight-sided cookie shape on `rect`.
pub fn paint_cookie_badge(painter: &Painter, rect: Rect, fill: Color32) {
    painter.add(eframe::egui::Shape::convex_polygon(
        cookie_points(rect),
        fill,
        Stroke::NONE,
    ));
}

/// Centre and radius of the core disc and each lobe of a scalloped badge.
///
/// The returned circles share one fill colour, so painting them in order yields
/// the M3 Expressive scalloped silhouette in pure `egui::Painter` geometry.
pub fn scallop_circles(center: Pos2, radius: f32, lobes: u8) -> Vec<(Pos2, f32)> {
    let count = usize::from(lobes.max(3));
    let lobe_radius = radius * 0.24;
    let distance = radius - lobe_radius;
    let core_radius = radius * 0.70;
    let mut circles = Vec::with_capacity(count.saturating_add(1));
    circles.push((center, core_radius));
    for index in 0..count {
        let angle = std::f32::consts::TAU * (index as f32) / (count as f32);
        let offset = Vec2::new(angle.cos(), angle.sin()) * distance;
        circles.push((center + offset, lobe_radius));
    }
    circles
}

/// Paint an eight-lobe scalloped M3 Expressive status badge.
pub fn paint_scalloped_badge(painter: &Painter, center: Pos2, radius: f32, fill: Color32) {
    for (circle_center, circle_radius) in scallop_circles(center, radius, 8) {
        painter.circle_filled(circle_center, circle_radius, fill);
    }
}

/// Points of a horizontal wave train across `rect`, used by progress indicators.
pub fn wave_points(rect: Rect, amplitude: f32, cycles: f32, segments: u32) -> Vec<Pos2> {
    let steps = segments.max(2);
    let mut points = Vec::with_capacity(usize::try_from(steps).unwrap_or(0).saturating_add(1));
    let middle = rect.center().y;
    for index in 0..=steps {
        let t = index as f32 / steps as f32;
        let x = rect.left() + rect.width() * t;
        let y = middle + (t * cycles * std::f32::consts::TAU).sin() * amplitude;
        points.push(Pos2::new(x, y));
    }
    points
}

/// Paint a wavy progress indicator; `progress` is clamped to `0.0..=1.0`.
pub fn paint_wavy_progress(
    painter: &Painter,
    rect: Rect,
    progress: f32,
    track: Color32,
    fill: Color32,
) {
    let cycles = rect.width() / 36.0;
    let segments = ((cycles * 8.0).ceil() as u32).max(64);
    let points = wave_points(rect, rect.height() * 0.25, cycles, segments);
    painter.add(eframe::egui::Shape::line(
        points.clone(),
        Stroke::new(4.0_f32, track),
    ));
    let clamped = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cutoff = rect.left() + rect.width() * clamped;
    let filled: Vec<Pos2> = points
        .into_iter()
        .take_while(|point| point.x <= cutoff)
        .collect();
    if filled.len() >= 2 {
        painter.add(eframe::egui::Shape::line(
            filled,
            Stroke::new(4.0_f32, fill),
        ));
    }
}

/// Display large: 57 px Bold 700 (Stitch `display-lg`).
pub fn font_display_lg() -> FontId {
    FontId::new(57.0, font_family_bold())
}

/// Headline large: 32 px Bold 700 (Stitch `headline-lg`).
pub fn font_headline_lg() -> FontId {
    FontId::new(32.0, font_family_bold())
}

/// Headline medium: 28 px Bold 700 (Stitch `headline-md`).
pub fn font_headline_md() -> FontId {
    FontId::new(28.0, font_family_bold())
}

/// Title large: 22 px Bold 700 (Stitch `title-lg`).
pub fn font_title_lg() -> FontId {
    FontId::new(22.0, font_family_bold())
}

/// Title medium: 16 px Bold 700 (Stitch `title-md`).
pub fn font_title_md() -> FontId {
    FontId::new(16.0, font_family_bold())
}

/// Body large: 16 px Regular 400 (Stitch `body-lg`).
pub fn font_body_lg() -> FontId {
    FontId::new(16.0, FontFamily::Proportional)
}

/// Body medium: 14 px Regular 400 (Stitch `body-md`).
pub fn font_body_md() -> FontId {
    FontId::new(14.0, FontFamily::Proportional)
}

/// Label large: 14 px Bold 700 (Stitch `label-lg`).
pub fn font_label_lg() -> FontId {
    FontId::new(14.0, font_family_bold())
}

/// Label medium: 12 px Medium 500 (Stitch `label-md`).
pub fn font_label_md() -> FontId {
    FontId::new(12.0, font_family_medium())
}

/// Mono small: 12 px monospace metadata (Stitch `mono-sm`, default monospace fallback).
pub fn font_mono_sm() -> FontId {
    FontId::new(12.0, FontFamily::Monospace)
}

/// The medium-weight Roboto family.
pub fn font_family_medium() -> FontFamily {
    FontFamily::Name(FAMILY_MEDIUM.into())
}

/// The bold-weight Roboto family.
pub fn font_family_bold() -> FontFamily {
    FontFamily::Name(FAMILY_BOLD.into())
}

/// The Material Symbols Rounded icon family.
pub fn font_family_icons() -> FontFamily {
    FontFamily::Name(FAMILY_ICONS.into())
}

/// A Material Symbols Rounded glyph size.
pub fn font_icon(size: f32) -> FontId {
    FontId::new(size, font_family_icons())
}

/// Build the font definitions that register static Roboto weights and Material Symbols icons.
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
    fonts.font_data.insert(
        FONT_ICONS.to_owned(),
        Arc::new(FontData::from_static(MATERIAL_SYMBOLS)),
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
        .families
        .insert(font_family_icons(), vec![FONT_ICONS.to_owned()]);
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
    // Material 3 Expressive motion: short4 (200 ms) with emphasized easing; no spring engine.
    style.animation_time = MOTION_SHORT4;
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_constants_match_design_md() {
        assert_eq!(LIGHT.primary, rgb(0x006D3B));
        assert_eq!(DARK.primary, rgb(0x5DF2A5));
        assert_eq!(LIGHT.surface, rgb(0xF5FAF7));
        assert_eq!(DARK.surface, rgb(0x070B09));
        assert_eq!(LIGHT.secondary, rgb(0x2B6A48));
        assert_eq!(DARK.secondary, rgb(0x8CD7A8));
        assert_eq!(DARK.on_secondary, rgb(0x07381F));
    }

    #[test]
    fn the_visuals_use_the_emerald_surface_and_mint_selection() {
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
    fn emphasized_easing_matches_material_motion_endpoints_and_midpoint_shape() {
        assert!(emphasized_ease(0.0).abs() < 1e-5);
        assert!((emphasized_ease(1.0) - 1.0).abs() < 1e-5);
        assert!(emphasized_ease(0.5) > 0.5);
        assert!(emphasized_ease(0.25) > 0.25);
        let mut previous = 0.0;
        for step in 0..=20 {
            let value = emphasized_ease(step as f32 / 20.0);
            assert!(value >= previous, "easing must be monotonic");
            previous = value;
        }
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

    #[test]
    fn scallop_and_wave_geometry_stay_within_their_bounds() {
        let circles = scallop_circles(Pos2::new(50.0, 50.0), 20.0, 8);
        assert_eq!(circles.len(), 9);
        for (center, radius) in &circles {
            assert!(*radius > 0.0);
            let distance = center.distance(Pos2::new(50.0, 50.0));
            assert!(distance + radius <= 20.0 + 0.001);
        }

        let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(120.0, 16.0));
        let points = wave_points(rect, 4.0, 3.0, 24);
        assert_eq!(points.len(), 25);
        assert!(points.iter().all(|point| {
            point.x >= rect.left() - 0.001
                && point.x <= rect.right() + 0.001
                && point.y >= rect.center().y - 4.001
                && point.y <= rect.center().y + 4.001
        }));

        let badge = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(56.0, 56.0));
        let cookie = cookie_points(badge);
        assert_eq!(cookie.len(), 48);
        assert!(
            cookie
                .iter()
                .all(|point| badge.expand(0.001).contains(*point))
        );
    }
}
