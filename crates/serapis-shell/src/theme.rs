//! The Material You theme for the host UI.
//!
//! Tokens are from `docs/design/2026-12-07-material-you.md`: the Material 3 colour roles, the
//! type scale, the shape and spacing steps. The UI framework is `egui`, so the tokens are applied
//! through a custom theme, not a Material component library.

use std::collections::BTreeMap;

use eframe::egui::{
    Color32, Context, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Vec2, Visuals,
};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The Material 3 colour roles this UI uses.
#[derive(Debug, Clone, Copy)]
pub struct Roles {
    pub primary: Color32,
    pub primary_container: Color32,
    pub surface: Color32,
    pub surface_variant: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub error: Color32,
}

pub const LIGHT: Roles = Roles {
    primary: rgb(0x6750A4),
    primary_container: rgb(0xEADDFF),
    surface: rgb(0xFEF7FF),
    surface_variant: rgb(0xE7E0EC),
    on_surface: rgb(0x1D1B20),
    on_surface_variant: rgb(0x49454F),
    outline: rgb(0x79747E),
    error: rgb(0xB3261E),
};

pub const DARK: Roles = Roles {
    primary: rgb(0xD0BCFF),
    primary_container: rgb(0x4F378B),
    surface: rgb(0x141218),
    surface_variant: rgb(0x49454F),
    on_surface: rgb(0xE6E0E9),
    on_surface_variant: rgb(0xCAC4D0),
    outline: rgb(0x938F99),
    error: rgb(0xF2B8B5),
};

/// The 4 px spacing grid.
pub const SPACE: [f32; 6] = [4.0, 8.0, 12.0, 16.0, 24.0, 32.0];

/// Corner tokens (extra-small 4, small 8, medium 12, large 16).
pub const CORNER_SMALL: u8 = 8;
pub const CORNER_MEDIUM: u8 = 12;
pub const CORNER_LARGE: u8 = 16;

/// Pick the colour roles for a mode.
pub fn roles(dark: bool) -> &'static Roles {
    if dark { &DARK } else { &LIGHT }
}

/// The `egui` visuals for a mode (design section 4).
pub fn visuals(roles: &Roles, dark: bool) -> Visuals {
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = roles.surface;
    visuals.window_fill = roles.surface;
    visuals.faint_bg_color = roles.surface_variant;
    visuals.override_text_color = Some(roles.on_surface);
    visuals.hyperlink_color = roles.primary;
    visuals.warn_fg_color = roles.error;
    visuals.error_fg_color = roles.error;
    visuals.window_corner_radius = CornerRadius::same(CORNER_LARGE);

    visuals.selection.bg_fill = roles.primary_container;
    visuals.selection.stroke = Stroke::new(1.0_f32, roles.primary);

    let widgets = &mut visuals.widgets;
    for w in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        w.corner_radius = CornerRadius::same(CORNER_MEDIUM);
        w.fg_stroke = Stroke::new(1.0_f32, roles.on_surface);
    }
    widgets.noninteractive.bg_fill = roles.surface;
    widgets.inactive.bg_fill = roles.surface_variant;
    widgets.inactive.weak_bg_fill = roles.surface_variant;
    widgets.inactive.fg_stroke = Stroke::new(1.0_f32, roles.on_surface_variant);
    widgets.hovered.bg_fill = roles.primary_container;
    widgets.hovered.weak_bg_fill = roles.primary_container;
    widgets.hovered.fg_stroke = Stroke::new(1.0_f32, roles.on_surface);

    visuals
}

/// The Material 3 type scale mapped to `egui` text styles.
pub fn text_styles() -> BTreeMap<TextStyle, FontId> {
    let sans = FontFamily::Proportional;
    let mut styles = BTreeMap::new();
    styles.insert(TextStyle::Heading, FontId::new(28.0, sans.clone())); // headline-medium
    styles.insert(TextStyle::Body, FontId::new(16.0, sans.clone())); // body-large
    styles.insert(TextStyle::Button, FontId::new(14.0, sans.clone())); // label-large
    styles.insert(TextStyle::Small, FontId::new(12.0, sans)); // label-medium
    styles
}

/// Apply the theme: visuals, type scale and the spacing grid.
pub fn apply(ctx: &Context, dark: bool) {
    let roles = roles(dark);
    ctx.set_visuals(visuals(roles, dark));

    let mut style = (*ctx.style()).clone();
    // Extend, not replace: the guest-coordinates readout may use `TextStyle::Monospace`, which is
    // a default egui style that `text_styles()` does not list (design section 2).
    style.text_styles.extend(text_styles());
    style.spacing.item_spacing = Vec2::new(SPACE[1], SPACE[1]);
    style.spacing.button_padding = Vec2::new(SPACE[2], SPACE[1]);
    style.spacing.window_margin = Margin::same(SPACE[2] as i8);
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roles_match_the_reference() {
        assert_eq!(LIGHT.primary, rgb(0x6750A4));
        assert_eq!(DARK.primary, rgb(0xD0BCFF));
        assert_eq!(LIGHT.surface, rgb(0xFEF7FF));
        assert_eq!(DARK.surface, rgb(0x141218));
    }

    #[test]
    fn the_visuals_use_the_surface_and_the_primary_container() {
        let visuals = visuals(&LIGHT, false);
        assert_eq!(visuals.panel_fill, LIGHT.surface);
        assert_eq!(visuals.selection.bg_fill, LIGHT.primary_container);
        assert_eq!(
            visuals.window_corner_radius,
            CornerRadius::same(CORNER_LARGE)
        );
    }

    #[test]
    fn the_type_scale_has_the_body_and_label_styles() {
        let styles = text_styles();
        assert_eq!(styles[&TextStyle::Body].size, 16.0);
        assert_eq!(styles[&TextStyle::Button].size, 14.0);
        assert_eq!(styles[&TextStyle::Heading].size, 28.0);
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

        apply(&ctx, false);

        assert!(
            ctx.style().text_styles.contains_key(&TextStyle::Monospace),
            "the theme must not drop the default monospace style"
        );
    }
}
