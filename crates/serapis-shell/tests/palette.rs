use serapis_shell::palette::{self, DARK, LIGHT, Rgb, contrast_ratio};

fn assert_text_pairs(name: &str, pairs: &[(&str, Rgb, Rgb)]) {
    for (pair, foreground, background) in pairs {
        let ratio = contrast_ratio(*foreground, *background);
        assert!(
            ratio >= 4.5,
            "{name} {pair} contrast {ratio:.2} is below 4.5:1"
        );
    }
}

#[test]
fn light_and_dark_roles_match_design_md() {
    assert_eq!(LIGHT.primary, Rgb::new(0x00, 0x6D, 0x3B));
    assert_eq!(LIGHT.surface, Rgb::new(0xF5, 0xFA, 0xF7));
    assert_eq!(LIGHT.on_surface, Rgb::new(0x11, 0x1A, 0x15));
    assert_eq!(DARK.primary, Rgb::new(0x5D, 0xF2, 0xA5));
    assert_eq!(DARK.surface, Rgb::new(0x07, 0x0B, 0x09));
    assert_eq!(DARK.on_surface, Rgb::new(0xF0, 0xF6, 0xF2));
    assert_eq!(DARK.outline, Rgb::new(0x7A, 0x8E, 0x83));
}

#[test]
fn rgb_helpers_and_fields_agree() {
    let rgb = Rgb::new(0x12, 0x34, 0x56);
    assert_eq!((rgb.r, rgb.g, rgb.b), (0x12, 0x34, 0x56));
    assert_eq!(Rgb::from_hex(0x123456), rgb);
    assert_eq!(
        Rgb {
            r: 0x12,
            g: 0x34,
            b: 0x56
        },
        rgb
    );
}

#[test]
fn contrast_ratio_matches_design_md_values() {
    let dark_primary = contrast_ratio(DARK.primary, DARK.surface);
    assert!(dark_primary >= 4.5);
    assert!((dark_primary - 13.87).abs() < 0.02, "{dark_primary}");

    let light_primary = contrast_ratio(LIGHT.primary, LIGHT.surface);
    assert!((light_primary - 6.12).abs() < 0.02, "{light_primary}");

    assert!((contrast_ratio(DARK.primary, DARK.primary) - 1.0).abs() < 1e-9);
    assert!(
        (contrast_ratio(LIGHT.primary, LIGHT.surface)
            - contrast_ratio(LIGHT.surface, LIGHT.primary))
        .abs()
            < 1e-9
    );
}

#[test]
fn all_intended_text_pairs_meet_wcag_aa() {
    for (scheme, name) in [(&LIGHT, "light"), (&DARK, "dark")] {
        assert_text_pairs(
            name,
            &[
                ("primary/on-primary", scheme.on_primary, scheme.primary),
                (
                    "on-primary-container/primary-container",
                    scheme.on_primary_container,
                    scheme.primary_container,
                ),
                (
                    "secondary/on-secondary",
                    scheme.on_secondary,
                    scheme.secondary,
                ),
                (
                    "on-secondary-container/secondary-container",
                    scheme.on_secondary_container,
                    scheme.secondary_container,
                ),
                ("error/on-error", scheme.on_error, scheme.error),
                (
                    "on-error-container/error-container",
                    scheme.on_error_container,
                    scheme.error_container,
                ),
                ("on-surface/surface", scheme.on_surface, scheme.surface),
                (
                    "on-surface/surface-container-lowest",
                    scheme.on_surface,
                    scheme.surface_container_lowest,
                ),
                (
                    "on-surface/surface-container-low",
                    scheme.on_surface,
                    scheme.surface_container_low,
                ),
                (
                    "on-surface/surface-container",
                    scheme.on_surface,
                    scheme.surface_container,
                ),
                (
                    "on-surface/surface-container-high",
                    scheme.on_surface,
                    scheme.surface_container_high,
                ),
                (
                    "on-surface/surface-container-highest",
                    scheme.on_surface,
                    scheme.surface_container_highest,
                ),
                (
                    "on-surface-variant/surface",
                    scheme.on_surface_variant,
                    scheme.surface,
                ),
                (
                    "on-surface-variant/surface-container-lowest",
                    scheme.on_surface_variant,
                    scheme.surface_container_lowest,
                ),
                (
                    "on-surface-variant/surface-container-low",
                    scheme.on_surface_variant,
                    scheme.surface_container_low,
                ),
                (
                    "on-surface-variant/surface-container",
                    scheme.on_surface_variant,
                    scheme.surface_container,
                ),
                (
                    "on-surface-variant/surface-container-high",
                    scheme.on_surface_variant,
                    scheme.surface_container_high,
                ),
                (
                    "on-surface-variant/surface-container-highest",
                    scheme.on_surface_variant,
                    scheme.surface_container_highest,
                ),
                (
                    "on-surface-variant/surface-variant",
                    scheme.on_surface_variant,
                    scheme.surface_variant,
                ),
                ("outline/surface", scheme.outline, scheme.surface),
                (
                    "outline/surface-container",
                    scheme.outline,
                    scheme.surface_container,
                ),
                (
                    "outline/surface-container-high",
                    scheme.outline,
                    scheme.surface_container_high,
                ),
                (
                    "primary/surface-container",
                    scheme.primary,
                    scheme.surface_container,
                ),
                (
                    "primary/surface-container-high",
                    scheme.primary,
                    scheme.surface_container_high,
                ),
            ],
        );
    }
}

#[test]
fn palette_consts_are_reexported_without_framework_types() {
    let _: fn(Rgb, Rgb) -> f64 = palette::contrast_ratio;
}
