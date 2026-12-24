use eframe::egui::{Color32, Context, FontFamily, TextStyle, Vec2};

use serapis_shell::theme::{
    self, DARK, LIGHT, MOTION_EFFECTS_DEFAULT, MOTION_EFFECTS_FAST, MOTION_EFFECTS_SLOW,
    MOTION_SPATIAL_DEFAULT, MOTION_SPATIAL_FAST, MOTION_SPATIAL_SLOW, MotionSpring, SpringState,
    spring_step,
};
use serapis_shell::ui_components;

fn assert_pairs(name: &str, pairs: &[(&str, Color32, Color32)]) {
    for (pair, foreground, background) in pairs {
        let ratio = theme::contrast_ratio(*foreground, *background);
        assert!(
            ratio >= 4.5,
            "{name} {pair} contrast {ratio:.2} is below 4.5:1"
        );
    }
}

fn assert_ui_pairs(name: &str, pairs: &[(&str, Color32, Color32)]) {
    for (pair, foreground, background) in pairs {
        let ratio = theme::contrast_ratio(*foreground, *background);
        assert!(
            ratio >= 3.0,
            "{name} {pair} contrast {ratio:.2} is below 3:1"
        );
    }
}

#[test]
fn light_roles_match_design_tokens() {
    assert_eq!(LIGHT.primary, Color32::from_rgb(0x00, 0x6D, 0x3B));
    assert_eq!(LIGHT.on_primary, Color32::from_rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(LIGHT.primary_container, Color32::from_rgb(0x8C, 0xF8, 0xB9));
    assert_eq!(
        LIGHT.on_primary_container,
        Color32::from_rgb(0x00, 0x21, 0x0F)
    );
    assert_eq!(LIGHT.secondary, Color32::from_rgb(0x2B, 0x6A, 0x48));
    assert_eq!(
        LIGHT.secondary_container,
        Color32::from_rgb(0xC9, 0xF2, 0xD7)
    );
    assert_eq!(LIGHT.surface, Color32::from_rgb(0xF5, 0xFA, 0xF7));
    assert_eq!(LIGHT.on_surface, Color32::from_rgb(0x11, 0x1A, 0x15));
    assert_eq!(
        LIGHT.on_surface_variant,
        Color32::from_rgb(0x3B, 0x4A, 0x42)
    );
    assert_eq!(
        LIGHT.surface_container_low,
        Color32::from_rgb(0xEF, 0xF6, 0xF2)
    );
    assert_eq!(LIGHT.surface_container, Color32::from_rgb(0xE8, 0xF1, 0xEC));
    assert_eq!(
        LIGHT.surface_container_high,
        Color32::from_rgb(0xE0, 0xEB, 0xE5)
    );
    assert_eq!(
        LIGHT.surface_container_highest,
        Color32::from_rgb(0xD7, 0xE4, 0xDD)
    );
    assert_eq!(LIGHT.outline, Color32::from_rgb(0x55, 0x66, 0x5D));
    assert_eq!(LIGHT.outline_variant, Color32::from_rgb(0xBC, 0xCA, 0xC2));
}

#[test]
fn dark_roles_match_design_tokens() {
    assert_eq!(DARK.primary, Color32::from_rgb(0x5D, 0xF2, 0xA5));
    assert_eq!(DARK.on_primary, Color32::from_rgb(0x00, 0x39, 0x1C));
    assert_eq!(DARK.on_secondary, Color32::from_rgb(0x07, 0x38, 0x1F));
    assert_eq!(DARK.secondary, Color32::from_rgb(0x8C, 0xD7, 0xA8));
    assert_eq!(DARK.surface, Color32::from_rgb(0x07, 0x0B, 0x09));
    assert_eq!(DARK.on_surface, Color32::from_rgb(0xF0, 0xF6, 0xF2));
    assert_eq!(
        DARK.surface_container_highest,
        Color32::from_rgb(0x22, 0x30, 0x29)
    );
    assert_eq!(DARK.outline, Color32::from_rgb(0x7A, 0x8E, 0x83));
}

#[test]
fn all_intended_text_pairs_meet_wcag_aa() {
    for (scheme, name) in [(&LIGHT, "light"), (&DARK, "dark")] {
        assert_pairs(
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
                    "on-surface/surface-container-highest",
                    scheme.on_surface,
                    scheme.surface_container_highest,
                ),
                (
                    "on-surface/surface-container-high",
                    scheme.on_surface,
                    scheme.surface_container_high,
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
                    "on-surface-variant/surface-variant",
                    scheme.on_surface_variant,
                    scheme.surface_variant,
                ),
                (
                    "on-surface-variant/surface-container-highest",
                    scheme.on_surface_variant,
                    scheme.surface_container_highest,
                ),
                (
                    "on-surface-variant/surface-container-high",
                    scheme.on_surface_variant,
                    scheme.surface_container_high,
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
fn essential_ui_and_large_text_pairs_meet_three_to_one() {
    for (scheme, name) in [(&LIGHT, "light"), (&DARK, "dark")] {
        assert_ui_pairs(
            name,
            &[
                ("primary/surface", scheme.primary, scheme.surface),
                ("secondary/surface", scheme.secondary, scheme.surface),
                ("outline/surface", scheme.outline, scheme.surface),
                ("error/surface", scheme.error, scheme.surface),
                (
                    "error/surface-container",
                    scheme.error,
                    scheme.surface_container,
                ),
                (
                    "error/error-container",
                    scheme.on_error_container,
                    scheme.error_container,
                ),
            ],
        );
    }
}

#[test]
fn high_contrast_pairs_documented_in_design_md_hold() {
    assert!(theme::contrast_ratio(DARK.primary, DARK.surface) >= 12.0);
    assert!(theme::contrast_ratio(DARK.secondary, DARK.surface) >= 10.0);
    assert!(theme::contrast_ratio(LIGHT.on_surface, LIGHT.surface) >= 15.0);
    assert!(theme::contrast_ratio(DARK.on_surface, DARK.surface) >= 15.0);
    assert!(theme::contrast_ratio(LIGHT.primary, LIGHT.surface) >= 5.0);
    assert!(theme::contrast_ratio(LIGHT.on_surface_variant, LIGHT.surface_container_high) >= 7.0);
    assert!(theme::contrast_ratio(DARK.on_surface_variant, DARK.surface_container_high) >= 7.0);
}

#[test]
fn contrast_ratio_is_symmetric_and_bounded() {
    assert!((theme::contrast_ratio(Color32::WHITE, Color32::WHITE) - 1.0).abs() < 1e-9);
    assert!((theme::contrast_ratio(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 1e-9);
    assert!(
        (theme::contrast_ratio(LIGHT.primary, LIGHT.surface)
            - theme::contrast_ratio(LIGHT.surface, LIGHT.primary))
        .abs()
            < 1e-9
    );
}

#[test]
fn nested_radius_never_goes_negative() {
    assert_eq!(theme::nested_radius(32, 12), 20);
    assert_eq!(theme::nested_radius(16, 4), 12);
    assert_eq!(theme::nested_radius(4, 12), 0);
    assert_eq!(theme::nested_radius(0, 0), 0);
    assert_eq!(theme::nested_radius(48, 20), 28);
}

#[test]
fn shape_tokens_match_the_m3_scale() {
    assert_eq!(theme::CORNER_NONE, 0);
    assert_eq!(theme::CORNER_EXTRA_SMALL, 4);
    assert_eq!(theme::CORNER_SMALL, 8);
    assert_eq!(theme::CORNER_MEDIUM, 12);
    assert_eq!(theme::CORNER_LARGE, 16);
    assert_eq!(theme::CORNER_LARGE_INCREASED, 20);
    assert_eq!(theme::CORNER_EXTRA_LARGE, 28);
    assert_eq!(theme::CORNER_EXTRA_LARGE_INCREASED, 32);
    assert_eq!(theme::CORNER_EXTRA_EXTRA_LARGE, 48);
    assert_eq!(theme::CORNER_FULL, u8::MAX);
    assert_eq!(theme::CORNER_HERO_SETUP, 32);
    assert_eq!(theme::CORNER_SECONDARY_CARD, 16);
    assert_eq!(theme::CORNER_INPUT, 12);
    assert_eq!(theme::CORNER_PRIMARY_ACTION, u8::MAX);
}

#[test]
fn roboto_static_weights_are_embedded_and_registered() {
    for bytes in [
        theme::ROBOTO_REGULAR,
        theme::ROBOTO_MEDIUM,
        theme::ROBOTO_BOLD,
    ] {
        assert!(bytes.len() > 100_000, "font file is unexpectedly small");
        assert_eq!(
            &bytes[..4],
            &[0, 1, 0, 0],
            "expected a static TrueType font"
        );
    }

    let fonts = theme::font_definitions();
    for key in [theme::FONT_REGULAR, theme::FONT_MEDIUM, theme::FONT_BOLD] {
        assert!(fonts.font_data.contains_key(key), "missing {key}");
    }
    assert_eq!(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .and_then(|family| family.first())
            .map(String::as_str),
        Some(theme::FONT_REGULAR)
    );
    let medium = FontFamily::Name(theme::FAMILY_MEDIUM.into());
    let bold = FontFamily::Name(theme::FAMILY_BOLD.into());
    assert_eq!(
        fonts
            .families
            .get(&medium)
            .and_then(|family| family.first())
            .map(String::as_str),
        Some(theme::FONT_MEDIUM)
    );
    assert_eq!(
        fonts
            .families
            .get(&bold)
            .and_then(|family| family.first())
            .map(String::as_str),
        Some(theme::FONT_BOLD)
    );
}

#[test]
fn type_scale_uses_roboto_weights() {
    let styles = theme::text_styles();
    let medium = FontFamily::Name(theme::FAMILY_MEDIUM.into());
    let bold = FontFamily::Name(theme::FAMILY_BOLD.into());

    let heading = &styles[&TextStyle::Heading];
    assert_eq!(heading.size, 28.0);
    assert_eq!(heading.family, bold);
    let body = &styles[&TextStyle::Body];
    assert_eq!(body.size, 16.0);
    assert_eq!(body.family, FontFamily::Proportional);
    let button = &styles[&TextStyle::Button];
    assert_eq!(button.size, 14.0);
    assert_eq!(button.family, bold);
    let small = &styles[&TextStyle::Small];
    assert_eq!(small.size, 12.0);
    assert_eq!(small.family, medium);
    assert_eq!(theme::font_family_medium(), medium);
    assert_eq!(theme::font_family_bold(), bold);
}

#[test]
fn visuals_expose_readable_roles_focus_strokes_and_corners() {
    for (scheme, dark) in [(&LIGHT, false), (&DARK, true)] {
        let visuals = theme::visuals(scheme, dark);
        assert_eq!(visuals.panel_fill, scheme.surface);
        assert_eq!(visuals.window_fill, scheme.surface);
        assert_eq!(
            visuals.window_corner_radius,
            theme::corner(theme::CORNER_EXTRA_LARGE)
        );
        assert_eq!(visuals.weak_text_color, Some(scheme.on_surface_variant));
        assert_eq!(visuals.selection.bg_fill, scheme.primary_container);
        assert_eq!(visuals.selection.stroke.color, scheme.primary);
        assert!(visuals.selection.stroke.width >= 1.0);

        let widgets = &visuals.widgets;
        assert_eq!(
            widgets.inactive.corner_radius,
            theme::corner(theme::CORNER_INPUT)
        );
        assert_eq!(widgets.inactive.fg_stroke.color, scheme.on_surface_variant);
        assert!(widgets.inactive.bg_stroke.width >= 1.0);
        assert_eq!(widgets.hovered.bg_fill, scheme.primary_container);
        assert_eq!(widgets.hovered.fg_stroke.color, scheme.on_primary_container);
        assert_eq!(widgets.active.bg_fill, scheme.primary_container);
        assert_eq!(widgets.active.fg_stroke.color, scheme.on_primary_container);
        assert!(
            widgets.active.bg_stroke.width >= 2.0,
            "focus stroke must be visible"
        );
        assert_eq!(widgets.active.bg_stroke.color, scheme.primary);
    }
}

#[test]
fn expressive_motion_spring_tokens_match_material_3() {
    assert_eq!(
        MOTION_SPATIAL_FAST,
        MotionSpring {
            stiffness: 800.0,
            damping_ratio: 0.6,
        }
    );
    assert_eq!(
        MOTION_SPATIAL_DEFAULT,
        MotionSpring {
            stiffness: 380.0,
            damping_ratio: 0.8,
        }
    );
    assert_eq!(
        MOTION_SPATIAL_SLOW,
        MotionSpring {
            stiffness: 200.0,
            damping_ratio: 0.8,
        }
    );
    assert_eq!(
        MOTION_EFFECTS_FAST,
        MotionSpring {
            stiffness: 3800.0,
            damping_ratio: 1.0,
        }
    );
    assert_eq!(
        MOTION_EFFECTS_DEFAULT,
        MotionSpring {
            stiffness: 1600.0,
            damping_ratio: 1.0,
        }
    );
    assert_eq!(
        MOTION_EFFECTS_SLOW,
        MotionSpring {
            stiffness: 800.0,
            damping_ratio: 1.0,
        }
    );
}

#[test]
fn damped_spring_steps_stay_finite_bounded_and_converge() {
    for spring in [
        MOTION_SPATIAL_FAST,
        MOTION_SPATIAL_DEFAULT,
        MOTION_SPATIAL_SLOW,
        MOTION_EFFECTS_FAST,
        MOTION_EFFECTS_DEFAULT,
        MOTION_EFFECTS_SLOW,
    ] {
        let mut state = SpringState::new(0.0);
        for _ in 0..600 {
            let value = spring_step(&mut state, 1.0, spring, 1.0 / 60.0);
            assert!(value.is_finite(), "{spring:?}: {value}");
            assert!(
                (theme::MOTION_VALUE_MIN..=theme::MOTION_VALUE_MAX).contains(&value),
                "{spring:?}: {value}"
            );
        }
        assert!(
            (state.value - 1.0).abs() < 0.002,
            "{spring:?} did not converge: {state:?}"
        );
        assert!(
            state.velocity.abs() < 0.02,
            "{spring:?} kept velocity: {state:?}"
        );
        assert!(state.is_settled(1.0), "{spring:?}: {state:?}");
    }
}

#[test]
fn critically_damped_effects_springs_do_not_overshoot() {
    for spring in [
        MOTION_EFFECTS_FAST,
        MOTION_EFFECTS_DEFAULT,
        MOTION_EFFECTS_SLOW,
    ] {
        let mut state = SpringState::new(0.0);
        for _ in 0..300 {
            let value = spring_step(&mut state, 1.0, spring, 1.0 / 120.0);
            assert!(value <= 1.0 + 0.0001, "{spring:?} overshot to {value}");
            assert!(value >= 0.0, "{spring:?} undershot to {value}");
        }
    }
}

#[test]
fn spring_step_clamps_large_and_invalid_dt() {
    let mut state = SpringState::new(0.0);
    let large = spring_step(&mut state, 1.0, MOTION_SPATIAL_DEFAULT, 10.0);
    assert!(large.is_finite());
    assert!((0.0..=theme::MOTION_VALUE_MAX).contains(&large));

    let mut state = SpringState::new(0.0);
    assert_eq!(
        spring_step(&mut state, 1.0, MOTION_SPATIAL_FAST, f32::NAN),
        0.0
    );
    let mut state = SpringState::new(0.0);
    for _ in 0..40 {
        let value = spring_step(&mut state, 1.0, MOTION_EFFECTS_FAST, 10.0);
        assert!(value.is_finite());
    }
    assert!(state.is_settled(1.0), "{state:?}");
}

#[test]
fn motion_spring_effective_duration_is_bounded() {
    for spring in [
        MOTION_SPATIAL_FAST,
        MOTION_SPATIAL_DEFAULT,
        MOTION_SPATIAL_SLOW,
        MOTION_EFFECTS_FAST,
        MOTION_EFFECTS_DEFAULT,
        MOTION_EFFECTS_SLOW,
    ] {
        let duration = theme::spring_effective_duration(spring);
        assert!(duration.is_finite(), "{spring:?}");
        assert!((0.02..=0.5).contains(&duration), "{spring:?}: {duration}");
    }
}

#[test]
fn apply_installs_theme_and_preserves_monospace() {
    let ctx = Context::default();
    assert!(
        ctx.style().text_styles.contains_key(&TextStyle::Monospace),
        "egui ships a default monospace style"
    );

    theme::install_fonts(&ctx);
    theme::apply(&ctx, false);

    assert_eq!(ctx.style().visuals.panel_fill, LIGHT.surface);
    assert_eq!(
        ctx.style().spacing.item_spacing,
        Vec2::new(theme::SPACE[1], theme::SPACE[1])
    );
    assert!(ctx.style().animation_time > 0.0);
    assert!(ctx.style().animation_time <= 0.2);
    assert!(
        ctx.style().text_styles.contains_key(&TextStyle::Monospace),
        "the theme must not drop the default monospace style"
    );
}

#[test]
fn loading_indicator_renders_animating_shapes_in_both_themes() {
    for (scheme, dark) in [(&LIGHT, false), (&DARK, true)] {
        let ctx = Context::default();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, dark);
        let output = ctx.run(eframe::egui::RawInput::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                let rect = ui_components::loading_indicator(ui, scheme);
                assert!(rect.width() > 100.0, "{rect:?}");
                assert!(rect.height() > 0.0, "{rect:?}");
            });
        });
        assert!(!output.shapes.is_empty());
    }
}

#[test]
fn preinstalled_fonts_support_first_frame_named_families() {
    let ctx = Context::default();
    theme::install_fonts(&ctx);
    theme::apply(&ctx, false);
    let output = ctx.run(eframe::egui::RawInput::default(), |ctx| {
        eframe::egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Serapis");
            let _ = ui.button("Start Serapis");
        });
    });
    assert!(!output.shapes.is_empty());
}
