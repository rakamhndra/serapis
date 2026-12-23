//! Setup flow screens for `--setup`.

use eframe::egui::{
    self, CornerRadius, CursorIcon, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    WidgetType,
};

use crate::backend::{BackendCapabilities, BackendKind, SetupReadiness};
use crate::icons::{Icon, paint_icon};
use crate::image_store::format_freed_bytes;
use crate::launcher_settings::LauncherMode;
use crate::phone_tools::{MIN_ADB_VERSION, MIN_SCRCPY_VERSION};
use crate::theme::{self, Roles};
use crate::ui_components::{
    self, ActionButton, ProgressState, connected_left, connected_right, pill,
};

use super::{LauncherIntent, LauncherView, image_ui, phone_tools_ui, split_widths};

pub(super) fn setup_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    message: &str,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let dark = view.dark;
    if ui.available_width() < super::STACK_BREAKPOINT {
        ui.vertical(|ui| {
            setup_aosp_card(ui, view, dark, roles, intents);
            ui.add_space(theme::SPACE[2]);
            setup_phone_card(ui, view, dark, roles, intents);
        });
    } else {
        let (left_width, gap, right_width) = split_widths(ui, 0.58);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.vertical(|ui| {
                ui.set_width(left_width);
                setup_aosp_card(ui, view, dark, roles, intents);
            });
            ui.add_space(gap);
            ui.vertical(|ui| {
                ui.set_width(right_width);
                setup_phone_card(ui, view, dark, roles, intents);
            });
        });
    }
    ui.add_space(theme::SPACE[2]);
    let footer = egui::Frame::NONE
        .fill(roles.surface_container)
        .corner_radius(theme::corner(theme::CORNER_LARGE_INCREASED))
        .inner_margin(egui::Margin::symmetric(16, 8));
    footer.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let status = if message.is_empty() { "Setup" } else { message };
            ui.label(
                RichText::new(status)
                    .font(theme::font_mono_sm())
                    .color(roles.on_surface_variant),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if ActionButton::primary("Continue")
                    .trailing_icon(Icon::ArrowForward)
                    .corners(connected_right(theme::CORNER_SMALL))
                    .height(36.0)
                    .padding_x(18.0)
                    .show(ui, true, dark, roles)
                {
                    intents.push(LauncherIntent::SetupContinue(view.setup_choice));
                }
                if ActionButton::elevated("Cancel")
                    .corners(connected_left(theme::CORNER_SMALL))
                    .height(36.0)
                    .padding_x(16.0)
                    .show(ui, true, dark, roles)
                {
                    intents.push(LauncherIntent::SetupCancel);
                }
            });
        });
    });
}

fn selected_card_style(
    selected: bool,
    dark: bool,
    roles: &Roles,
) -> (egui::Color32, egui::Color32, Stroke) {
    if selected {
        if dark {
            (
                roles.surface_container_high,
                roles.on_surface,
                Stroke::new(1.0_f32, theme::with_alpha(roles.outline_variant, 0.45)),
            )
        } else {
            (
                roles.primary_container,
                roles.on_primary_container,
                Stroke::new(1.0_f32, theme::with_alpha(roles.primary, 0.30)),
            )
        }
    } else {
        (roles.surface_container, roles.on_surface, Stroke::NONE)
    }
}

fn select_pill(ui: &mut Ui, label: &str, selected: bool, dark: bool, roles: &Roles) -> bool {
    let font = theme::font_label_md();
    let measure =
        ui.painter()
            .layout_no_wrap(label.to_owned(), font.clone(), egui::Color32::PLACEHOLDER);
    let icon_size = 20.0_f32;
    let gap = 8.0_f32;
    let padding_x = 12.0_f32;
    let width = measure.size().x + padding_x * 2.0 + gap + icon_size;
    let height = 30.0_f32;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, label));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let hover_t = ui_components::animate_state(
        ui.ctx(),
        response.id.with("hover"),
        hovered && !selected,
        theme::MOTION_SHORT3,
    );
    let select_t = ui_components::animate_state(
        ui.ctx(),
        response.id.with("selected"),
        selected,
        theme::MOTION_SHORT4,
    );
    let selected_fill = if dark {
        roles.surface_container_highest
    } else {
        roles.surface_container_lowest
    };
    let fill = ui_components::mix(
        ui_components::mix(
            roles.surface_container_high,
            roles.surface_container_highest,
            hover_t,
        ),
        selected_fill,
        select_t,
    );
    let label_color = if selected && !dark {
        roles.on_primary_container
    } else {
        roles.on_surface
    };
    let icon_color = ui_components::mix(roles.on_surface_variant, roles.primary, select_t);
    let painter = ui.painter();
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            pill(),
            Stroke::new(2.0_f32, roles.primary),
            StrokeKind::Outside,
        );
    }
    painter.rect_filled(rect, pill(), fill);
    let galley = painter.layout_no_wrap(label.to_owned(), font, label_color);
    painter.galley(
        egui::Pos2::new(
            rect.left() + padding_x,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        label_color,
    );
    let icon = if selected {
        Icon::RadioChecked
    } else {
        Icon::RadioUnchecked
    };
    paint_icon(
        painter,
        icon,
        egui::Pos2::new(rect.right() - padding_x - icon_size / 2.0, rect.center().y),
        icon_size,
        icon_color,
    );
    response.clicked()
}

fn soft_divider(ui: &mut Ui, roles: &Roles) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::ZERO,
        theme::with_alpha(roles.outline, 0.2),
    );
}

fn setup_aosp_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let selected = view.setup_choice == LauncherMode::CustomAosp;
    let (fill, foreground, stroke) = selected_card_style(selected, dark, roles);
    let image_bytes = view.image_bytes;
    let complete_bytes = image_ui::complete_image_bytes(view);
    let url_missing = view.channel_manifest_url_input.trim().is_empty();
    let image_error = view.image_error.is_some();
    let checking = view.image_check_running || view.image_transfer.is_some();
    let channel_error = view
        .channel_error
        .clone()
        .or_else(|| view.image_import_error.clone());
    let subtitle_color = if selected {
        if dark {
            roles.primary
        } else {
            roles.on_primary_container
        }
    } else {
        roles.on_surface_variant
    };
    let elevated = selected && dark;
    ui_components::card_with_stroke(ui, fill, theme::CORNER_HERO_SETUP, 16, stroke, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.set_min_height(228.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui_components::status_badge(
                ui,
                48.0,
                roles.primary,
                Some(Icon::Memory),
                roles.on_primary,
            );
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("AOSP")
                        .font(theme::font_headline_lg())
                        .color(foreground),
                );
                ui.label(
                    RichText::new("LocalVm · WHPX")
                        .font(theme::font_mono_sm())
                        .color(subtitle_color),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if select_pill(ui, "Select AOSP", selected, dark, roles) && !selected {
                    view.setup_choice = LauncherMode::CustomAosp;
                }
            });
        });
        ui.add_space(theme::SPACE[2]);
        soft_divider(ui, roles);
        ui.add_space(theme::SPACE[2]);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if ActionButton::primary("Setup AOSP")
                .icon(Icon::CloudDownload)
                .corners(connected_left(theme::CORNER_SMALL))
                .height(36.0)
                .padding_x(14.0)
                .show(ui, !checking, dark, roles)
            {
                intents.push(LauncherIntent::SetupAospImage);
            }
            let import_kind = if elevated {
                ActionButton::elevated("Import image")
            } else {
                ActionButton::tonal("Import image")
            };
            if import_kind
                .icon(Icon::InstallDesktop)
                .corners(connected_right(theme::CORNER_SMALL))
                .height(36.0)
                .padding_x(14.0)
                .show(ui, !checking, dark, roles)
            {
                intents.push(LauncherIntent::ImportImage);
            }
        });
        ui.add_space(theme::SPACE[1]);
        if !checking {
            image_ui::channel_url_field(ui, view, dark, roles, intents);
            ui.add_space(theme::SPACE[1]);
        }
        if !image_ui::transfer_panel(ui, view, dark, roles, elevated, intents) {
            let panel_fill = if dark {
                roles.surface_container_lowest
            } else {
                roles.surface
            };
            egui::Frame::NONE
                .fill(panel_fill)
                .corner_radius(theme::corner(theme::CORNER_LARGE_INCREASED))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let (status_label, status_color, detail, progress) =
                        if let Some(error) = channel_error.as_deref() {
                            let color = if image_ui::channel_label_is_hint(error) {
                                roles.on_surface_variant
                            } else {
                                roles.error
                            };
                            (error, color, String::new(), 0.0_f32)
                        } else if image_error {
                            ("Image check failed", roles.error, String::new(), 0.0_f32)
                        } else if complete_bytes > 0 {
                            (
                                "Image ready",
                                roles.primary,
                                format_freed_bytes(complete_bytes),
                                1.0_f32,
                            )
                        } else if image_bytes > 0 {
                            (
                                "Partial image",
                                roles.on_surface_variant,
                                format_freed_bytes(image_bytes),
                                0.0_f32,
                            )
                        } else if url_missing {
                            (
                                "Channel URL needed",
                                roles.on_surface_variant,
                                String::new(),
                                0.0_f32,
                            )
                        } else {
                            ("No image", roles.on_surface, String::new(), 0.0_f32)
                        };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        ui.label(
                            RichText::new(status_label)
                                .font(theme::font_headline_md())
                                .color(status_color),
                        );
                        if !detail.is_empty() {
                            ui.label(
                                RichText::new(detail)
                                    .font(theme::font_mono_sm())
                                    .color(roles.on_surface_variant),
                            );
                        }
                    });
                    ui.add_space(theme::SPACE[1]);
                    ui_components::wavy_progress(
                        ui,
                        ProgressState::Determinate(progress),
                        theme::with_alpha(roles.on_surface, 0.22),
                        roles.primary,
                    );
                });
        }
    });
}

fn setup_phone_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let selected = view.setup_choice == LauncherMode::MyPhone;
    let (fill, foreground, stroke) = selected_card_style(selected, dark, roles);
    let subtitle_color = if selected && !dark {
        roles.on_primary_container
    } else {
        roles.secondary
    };
    let tile_fill = if selected && dark {
        roles.surface_container_highest
    } else {
        roles.surface_container_high
    };
    ui_components::card_with_stroke(ui, fill, theme::CORNER_LARGE, 16, stroke, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.set_min_height(228.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("My Phone")
                        .font(theme::font_headline_md())
                        .color(foreground),
                );
                ui.label(
                    RichText::new(format!(
                        "AdbPhone · {}",
                        SetupReadiness::PairingPending.label()
                    ))
                    .font(theme::font_mono_sm())
                    .color(subtitle_color),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if select_pill(ui, "Select My Phone", selected, dark, roles) && !selected {
                    view.setup_choice = LauncherMode::MyPhone;
                }
            });
        });
        ui.add_space(theme::SPACE[2]);
        let gap = theme::SPACE[1];
        let width = ((ui.available_width() - gap) / 2.0).max(0.0);
        let capabilities = BackendCapabilities::for_kind(BackendKind::AdbPhone);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let tile = |ui: &mut Ui, label: &str, value: String| {
                ui.vertical(|ui| {
                    ui.set_width(width);
                    egui::Frame::NONE
                        .fill(tile_fill)
                        .corner_radius(theme::corner(theme::CORNER_MEDIUM))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(label)
                                    .font(theme::font_mono_sm())
                                    .color(roles.on_surface_variant),
                            );
                            ui.label(
                                RichText::new(value)
                                    .font(theme::font_mono_sm())
                                    .color(roles.on_surface),
                            );
                        });
                });
            };
            tile(
                ui,
                "scrcpy",
                format!("scrcpy {}.{}", MIN_SCRCPY_VERSION.0, MIN_SCRCPY_VERSION.1),
            );
            ui.add_space(gap);
            tile(
                ui,
                "adb",
                format!(
                    "ADB {}.{}.{}",
                    MIN_ADB_VERSION.0, MIN_ADB_VERSION.1, MIN_ADB_VERSION.2
                ),
            );
        });
        ui.add_space(theme::SPACE[2]);
        if capabilities.max_concurrent_windows.is_none() {
            ui.label(
                RichText::new("Windows unlimited")
                    .font(theme::font_mono_sm())
                    .color(subtitle_color),
            );
        }
        ui.add_space(theme::SPACE[2]);
        soft_divider(ui, roles);
        ui.add_space(theme::SPACE[2]);
        phone_tools_ui::phone_tools_controls(
            ui,
            view,
            dark,
            roles,
            selected && dark,
            true,
            intents,
        );
    });
}
