//! Settings screen for the launcher.

use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, WidgetType,
};

use crate::backend::{self, BackendKind};
use crate::icons::{Icon, paint_icon};
use crate::image_store::format_freed_bytes;
use crate::launcher::ActionAvailability;
use crate::theme::{self, Roles};
use crate::ui_components::{
    self, ActionButton, Tone, connected_left, connected_right, pill, switch,
};

use super::{LauncherIntent, LauncherView, image_ui, split_widths};

pub(super) fn settings_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    let dark = view.dark;
    let (left_width, gap, right_width) = split_widths(ui, 0.58);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(left_width);
            device_mode_card(ui, view, dark, roles, intents);
            ui.add_space(gap);
            aosp_image_card(ui, view, dark, roles, intents);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(right_width);
            appearance_card(ui, view, dark, roles, intents);
            ui.add_space(gap);
            diagnostics_card(ui, view, availability, dark, roles, intents);
        });
    });
}

fn mode_option(
    ui: &mut Ui,
    kind: BackendKind,
    selected: bool,
    left_slot: bool,
    width: f32,
    roles: &Roles,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 60.0), Sense::click());
    let label = match kind {
        BackendKind::LocalVm => "AOSP LocalVm",
        BackendKind::AdbPhone => "My Phone AdbPhone",
    };
    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, selected, label));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let hovered = response.hovered();
    let corners = if selected {
        pill()
    } else if left_slot {
        connected_left(theme::CORNER_SMALL)
    } else {
        connected_right(theme::CORNER_SMALL)
    };
    let (fill, foreground) = if selected {
        (roles.primary, roles.on_primary)
    } else if hovered {
        (roles.surface_container_highest, roles.on_surface)
    } else {
        (roles.surface_container_high, roles.on_surface)
    };
    let painter = ui.painter();
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            corners,
            Stroke::new(2.0_f32, roles.primary),
            StrokeKind::Outside,
        );
    }
    painter.rect_filled(rect, corners, fill);
    let icon = match kind {
        BackendKind::LocalVm => Icon::DeployedCode,
        BackendKind::AdbPhone => Icon::Smartphone,
    };
    let icon_color = if selected { foreground } else { roles.primary };
    let icon_center = egui::Pos2::new(rect.left() + 16.0 + 11.0, rect.center().y);
    paint_icon(painter, icon, icon_center, 22.0, icon_color);
    let text_x = rect.left() + 16.0 + 22.0 + 12.0;
    let title = match kind {
        BackendKind::LocalVm => "AOSP",
        BackendKind::AdbPhone => "My Phone",
    };
    let subtitle = match kind {
        BackendKind::LocalVm => "LocalVm",
        BackendKind::AdbPhone => "AdbPhone",
    };
    let title_galley = painter.layout_no_wrap(title.to_owned(), theme::font_title_md(), foreground);
    let title_height = title_galley.size().y;
    let subtitle_color = theme::with_alpha(foreground, 0.88);
    let subtitle_galley =
        painter.layout_no_wrap(subtitle.to_owned(), theme::font_mono_sm(), subtitle_color);
    let total_height = title_height + 2.0 + subtitle_galley.size().y;
    let top = rect.center().y - total_height / 2.0;
    painter.galley(egui::Pos2::new(text_x, top), title_galley, foreground);
    painter.galley(
        egui::Pos2::new(text_x, top + title_height + 2.0),
        subtitle_galley,
        subtitle_color,
    );
    let check_icon = if selected {
        Icon::CheckCircle
    } else {
        Icon::RadioUnchecked
    };
    let check_color = if selected {
        foreground
    } else {
        theme::with_alpha(foreground, 0.4)
    };
    paint_icon(
        painter,
        check_icon,
        egui::Pos2::new(rect.right() - 16.0 - 10.0, rect.center().y),
        20.0,
        check_color,
    );
    response.clicked() && !selected
}

fn device_mode_card(
    ui: &mut Ui,
    view: &LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    ui_components::card(
        ui,
        roles.surface_container_high,
        theme::CORNER_HERO_SETUP,
        16,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui_components::status_badge(
                    ui,
                    48.0,
                    roles.primary_container,
                    Some(Icon::Tune),
                    roles.on_primary_container,
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Device mode")
                            .font(theme::font_headline_md())
                            .color(roles.on_surface),
                    );
                    ui.label(
                        RichText::new("Select active runtime backend")
                            .font(theme::font_body_md())
                            .color(roles.on_surface_variant),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let fill = if dark {
                        roles.surface_container
                    } else {
                        roles.surface_container_lowest
                    };
                    ui_components::chip(
                        ui,
                        "launcher-settings.json",
                        fill,
                        roles.on_surface_variant,
                    );
                });
            });
            ui.add_space(theme::SPACE[2]);
            let group = egui::Frame::NONE
                .fill(if dark {
                    roles.surface_container
                } else {
                    roles.surface_container_low
                })
                .corner_radius(theme::corner(theme::CORNER_HERO_SETUP))
                .inner_margin(egui::Margin::same(4));
            group.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let width = ((ui.available_width() - 4.0) / 2.0).max(0.0);
                    let current = BackendKind::from_mode(view.mode);
                    for (index, kind) in BackendKind::ALL.into_iter().enumerate() {
                        let selected = current == kind;
                        if mode_option(ui, kind, selected, index == 0, width, roles) && !selected {
                            intents.push(LauncherIntent::SetMode(kind.mode()));
                        }
                    }
                });
            });
            ui.add_space(theme::SPACE[2]);
            let gap = theme::SPACE[1];
            let cell_width = ((ui.available_width() - gap * 2.0) / 3.0).max(0.0);
            let current = BackendKind::from_mode(view.mode);
            let capabilities = backend::BackendCapabilities::for_kind(current);
            let readiness = backend::readiness(current, view.image_bytes > 0);
            let cells = [
                (
                    "Backend",
                    match current {
                        BackendKind::LocalVm => "LocalVm",
                        BackendKind::AdbPhone => "AdbPhone",
                    },
                    roles.primary,
                ),
                (
                    "Shortcuts",
                    if capabilities.auto_start_menu_shortcuts {
                        "Auto-sync"
                    } else {
                        "Manual pin"
                    },
                    roles.on_surface,
                ),
                (
                    "Readiness",
                    readiness.label(),
                    readiness_color(readiness, roles),
                ),
            ];
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (index, (label, value, color)) in cells.into_iter().enumerate() {
                    if index > 0 {
                        ui.add_space(gap);
                    }
                    ui.vertical(|ui| {
                        ui.set_width(cell_width);
                        let fill = if dark {
                            roles.surface_container
                        } else {
                            roles.surface_container_lowest
                        };
                        egui::Frame::NONE
                            .fill(fill)
                            .corner_radius(theme::corner(theme::CORNER_LARGE))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    ui.label(
                                        RichText::new(label)
                                            .font(theme::font_label_md())
                                            .color(roles.on_surface_variant),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(value)
                                                    .font(theme::font_mono_sm())
                                                    .color(color),
                                            );
                                        },
                                    );
                                });
                            });
                    });
                }
            });
        },
    );
}

fn readiness_color(readiness: backend::SetupReadiness, roles: &Roles) -> Color32 {
    match readiness {
        backend::SetupReadiness::Ready => roles.primary,
        backend::SetupReadiness::NeedsImage
        | backend::SetupReadiness::PairingPending
        | backend::SetupReadiness::PendingApps => roles.secondary,
    }
}

fn aosp_image_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let image_bytes = view.image_bytes;
    let complete_bytes = image_ui::complete_image_bytes(view);
    let url_missing = view.channel_manifest_url_input.trim().is_empty();
    let image_error = view.image_error.is_some();
    let running = view.image_check_running || view.image_transfer.is_some();
    let transfer = view.image_transfer;
    let channel_error = view.channel_error.clone();
    let import_error = view.image_import_error.clone();
    let files = view.image_files.clone();
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_HERO_SETUP,
        16,
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui_components::icon_tile(
                    ui,
                    40.0,
                    theme::CORNER_MEDIUM,
                    roles.primary_container,
                    Icon::HardDrive,
                    roles.on_primary_container,
                    20.0,
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("AOSP image")
                            .font(theme::font_title_lg())
                            .color(roles.on_surface),
                    );
                    ui.label(
                        RichText::new("Channel v2")
                            .font(theme::font_mono_sm())
                            .color(roles.on_surface_variant),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (label, tone) = if let Some(transfer) = transfer {
                        (transfer.kind.label(), Tone::Primary)
                    } else if let Some(error) = channel_error.as_deref() {
                        let tone = if image_ui::channel_label_is_hint(error) {
                            Tone::Neutral
                        } else {
                            Tone::Error
                        };
                        (error, tone)
                    } else if let Some(error) = import_error.as_deref() {
                        (error, Tone::Error)
                    } else if image_error {
                        ("Image check failed", Tone::Error)
                    } else if complete_bytes > 0 {
                        ("Image ready", Tone::Primary)
                    } else if image_bytes > 0 {
                        ("Partial image", Tone::Neutral)
                    } else if url_missing {
                        ("Channel URL needed", Tone::Neutral)
                    } else {
                        ("No image", Tone::Neutral)
                    };
                    ui_components::tone_chip(ui, label, tone, roles);
                });
            });
            ui.add_space(6.0);
            if image_error {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("Error")
                            .font(theme::font_headline_lg())
                            .color(roles.error),
                    );
                    ui.label(
                        RichText::new("Image check failed")
                            .font(theme::font_body_md())
                            .color(roles.on_surface_variant),
                    );
                });
            } else if image_bytes == 0 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("No image")
                            .font(theme::font_display_lg())
                            .color(roles.on_surface),
                    );
                    ui.label(
                        RichText::new("Channel v2")
                            .font(theme::font_body_md())
                            .color(roles.on_surface_variant),
                    );
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(format_freed_bytes(image_bytes))
                            .font(theme::font_display_lg())
                            .color(roles.on_surface),
                    );
                    ui.label(
                        RichText::new("allocated on disk")
                            .font(theme::font_body_md())
                            .color(roles.on_surface_variant),
                    );
                });
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if ActionButton::primary("Setup AOSP")
                    .icon(Icon::CloudDownload)
                    .height(32.0)
                    .padding_x(12.0)
                    .show(ui, !running, dark, roles)
                {
                    intents.push(LauncherIntent::SetupAospImage);
                }
                if ActionButton::tonal("Import image")
                    .icon(Icon::InstallDesktop)
                    .height(32.0)
                    .padding_x(12.0)
                    .show(ui, !running, dark, roles)
                {
                    intents.push(LauncherIntent::ImportImage);
                }
                if image_error || image_bytes > 0 {
                    if view.image_confirm {
                        if ActionButton::error("Confirm delete")
                            .icon(Icon::DeleteForever)
                            .corners(connected_left(theme::CORNER_SMALL))
                            .height(32.0)
                            .padding_x(12.0)
                            .show(ui, !running, dark, roles)
                        {
                            intents.push(LauncherIntent::DeleteImage);
                        }
                        if ActionButton::tonal("Cancel")
                            .corners(connected_right(theme::CORNER_SMALL))
                            .height(32.0)
                            .padding_x(12.0)
                            .show(ui, true, dark, roles)
                        {
                            view.image_confirm = false;
                        }
                    } else if ActionButton::tonal("Delete image")
                        .icon(Icon::Delete)
                        .height(32.0)
                        .padding_x(12.0)
                        .show(ui, !running, dark, roles)
                    {
                        view.image_confirm = true;
                    }
                }
            });
            ui.add_space(6.0);
            if !running {
                image_ui::channel_url_field(ui, view, dark, roles, intents);
                ui.add_space(4.0);
            }
            if !image_ui::transfer_panel(ui, view, dark, roles, false, intents) {
                ui.add_space(4.0);
            }
            ui.add_space(6.0);
            let total: u64 = files.iter().map(|(_, len)| *len).sum();
            let mut segments = Vec::new();
            let mut ranked: Vec<(usize, u64)> = files
                .iter()
                .enumerate()
                .map(|(index, (_, len))| (index, *len))
                .collect();
            ranked.sort_by_key(|entry| std::cmp::Reverse(entry.1));
            let largest = ranked.first().map(|entry| entry.0);
            let second = ranked.get(1).map(|entry| entry.0);
            if total > 0 {
                for (index, (_, len)) in files.iter().enumerate() {
                    let fraction = *len as f32 / total as f32;
                    let color = if Some(index) == largest {
                        roles.primary
                    } else if Some(index) == second {
                        roles.secondary
                    } else {
                        roles.outline_variant
                    };
                    segments.push((fraction, color));
                }
            }
            ui_components::segmented_progress(ui, &segments, roles.surface_container_highest, 12.0);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if files.is_empty() {
                    ui.label(
                        RichText::new("No image files")
                            .font(theme::font_mono_sm())
                            .color(roles.on_surface_variant),
                    );
                } else {
                    for index in [largest, second].into_iter().flatten() {
                        if let Some((name, len)) = files.get(index) {
                            let dot = if Some(index) == largest {
                                roles.primary
                            } else {
                                roles.secondary
                            };
                            legend_item(
                                ui,
                                dot,
                                &format!("{name} · {}", format_freed_bytes(*len)),
                                roles,
                            );
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("Channel v2")
                            .font(theme::font_mono_sm())
                            .color(roles.on_surface_variant),
                    );
                });
            });
        },
    );
}

fn legend_item(ui: &mut Ui, color: Color32, text: &str, roles: &Roles) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
    ui.label(
        RichText::new(text)
            .font(theme::font_mono_sm())
            .color(roles.on_surface_variant),
    );
}

fn appearance_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_HERO_SETUP,
        16,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Appearance")
                            .font(theme::font_title_lg())
                            .color(roles.on_surface),
                    );
                    ui.label(
                        RichText::new("Theme & developer dock")
                            .font(theme::font_body_md())
                            .color(roles.on_surface_variant),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui_components::tone_chip(ui, "M3 Expressive", Tone::Secondary, roles);
                });
            });
            ui.add_space(theme::SPACE[2]);
            let first_corners = CornerRadius {
                nw: theme::CORNER_LARGE_INCREASED,
                ne: theme::CORNER_LARGE_INCREASED,
                sw: theme::CORNER_SMALL,
                se: theme::CORNER_SMALL,
            };
            let second_corners = CornerRadius {
                nw: theme::CORNER_SMALL,
                ne: theme::CORNER_SMALL,
                sw: theme::CORNER_LARGE_INCREASED,
                se: theme::CORNER_LARGE_INCREASED,
            };
            egui::Frame::NONE
                .fill(roles.surface_container_high)
                .corner_radius(first_corners)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui_components::icon_tile(
                            ui,
                            36.0,
                            theme::CORNER_FULL,
                            roles.primary_container,
                            Icon::DarkMode,
                            roles.on_primary_container,
                            18.0,
                        );
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Dark theme")
                                    .font(theme::font_title_md())
                                    .color(roles.on_surface),
                            );
                            ui.label(
                                RichText::new(if view.dark {
                                    "Dark tonal surface active"
                                } else {
                                    "Light tonal surface active"
                                })
                                .font(theme::font_body_md())
                                .color(roles.on_surface_variant),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut value = view.dark;
                            if switch(ui, &mut value, "Dark theme", dark, roles)
                                && value != view.dark
                            {
                                intents.push(LauncherIntent::ToggleTheme);
                            }
                        });
                    });
                });
            ui.add_space(theme::SPACE[0]);
            egui::Frame::NONE
                .fill(roles.surface_container_high)
                .corner_radius(second_corners)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui_components::icon_tile(
                            ui,
                            36.0,
                            theme::CORNER_FULL,
                            roles.surface_container_highest,
                            Icon::Terminal,
                            roles.on_surface_variant,
                            18.0,
                        );
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Show logs")
                                    .font(theme::font_title_md())
                                    .color(roles.on_surface),
                            );
                            ui.label(
                                RichText::new(if view.show_logs {
                                    "Bottom dock shown"
                                } else {
                                    "Bottom dock hidden"
                                })
                                .font(theme::font_body_md())
                                .color(roles.on_surface_variant),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            switch(ui, &mut view.show_logs, "Show logs", dark, roles);
                        });
                    });
                });
        },
    );
}

fn grouped_info_row(
    ui: &mut Ui,
    label: &str,
    value: &str,
    value_color: Color32,
    corners: CornerRadius,
    roles: &Roles,
) {
    egui::Frame::NONE
        .fill(roles.surface_container_high)
        .corner_radius(corners)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    RichText::new(label)
                        .font(theme::font_label_md())
                        .color(roles.on_surface_variant),
                );
                let remaining = (ui.available_width() - 8.0).max(0.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(remaining, 18.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(value)
                                    .font(theme::font_mono_sm())
                                    .color(value_color),
                            )
                            .truncate(),
                        );
                    },
                );
            });
        });
}

fn diagnostics_card(
    ui: &mut Ui,
    view: &LauncherView,
    availability: ActionAvailability,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_HERO_SETUP,
        16,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("Diagnostics")
                            .font(theme::font_title_lg())
                            .color(roles.on_surface),
                    );
                    ui.label(
                        RichText::new("Config & bundle export")
                            .font(theme::font_body_md())
                            .color(roles.on_surface_variant),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui_components::icon_tile(
                        ui,
                        22.0,
                        0,
                        Color32::TRANSPARENT,
                        Icon::Monitoring,
                        roles.primary,
                        22.0,
                    );
                });
            });
            ui.add_space(theme::SPACE[2]);
            let first_corners = CornerRadius {
                nw: theme::CORNER_LARGE,
                ne: theme::CORNER_LARGE,
                sw: theme::CORNER_EXTRA_SMALL,
                se: theme::CORNER_EXTRA_SMALL,
            };
            let second_corners = CornerRadius {
                nw: theme::CORNER_EXTRA_SMALL,
                ne: theme::CORNER_EXTRA_SMALL,
                sw: theme::CORNER_LARGE,
                se: theme::CORNER_LARGE,
            };
            let rows = [
                (
                    "Data folder",
                    if view.data_dir_label.is_empty() {
                        "Not available".to_owned()
                    } else {
                        view.data_dir_label.clone()
                    },
                    roles.on_surface,
                ),
                (
                    "Config schema",
                    format!("v{}", env!("CARGO_PKG_VERSION")),
                    roles.primary,
                ),
            ];
            for (index, (label, value, color)) in rows.into_iter().enumerate() {
                let corners = if index == 0 {
                    first_corners
                } else {
                    second_corners
                };
                grouped_info_row(ui, label, &value, color, corners, roles);
                if index == 0 {
                    ui.add_space(theme::SPACE[0]);
                }
            }
            ui.add_space(theme::SPACE[2]);
            let compact = ui.available_width() < 340.0;
            if compact {
                let width = ui.available_width();
                if ActionButton::primary("Collect Diagnostics")
                    .icon(Icon::BugReport)
                    .icon_size(16.0)
                    .padding_x(10.0)
                    .width(width)
                    .show(ui, availability.collect_diagnostics, dark, roles)
                {
                    intents.push(LauncherIntent::CollectDiagnostics);
                }
                ui.add_space(theme::SPACE[1]);
                if ActionButton::tonal("Open Data Folder")
                    .icon(Icon::FolderOpen)
                    .icon_size(16.0)
                    .padding_x(10.0)
                    .width(width)
                    .show(ui, availability.open_data_folder, dark, roles)
                {
                    intents.push(LauncherIntent::OpenDataFolder);
                }
            } else {
                let gap = 4.0_f32;
                let width = ((ui.available_width() - gap) / 2.0).max(0.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    if ActionButton::primary("Collect Diagnostics")
                        .icon(Icon::BugReport)
                        .icon_size(16.0)
                        .padding_x(10.0)
                        .height(36.0)
                        .width(width)
                        .corners(connected_left(theme::CORNER_SMALL))
                        .show(ui, availability.collect_diagnostics, dark, roles)
                    {
                        intents.push(LauncherIntent::CollectDiagnostics);
                    }
                    if ActionButton::tonal("Open Data Folder")
                        .icon(Icon::FolderOpen)
                        .icon_size(16.0)
                        .padding_x(10.0)
                        .height(36.0)
                        .width(width)
                        .corners(connected_right(theme::CORNER_SMALL))
                        .show(ui, availability.open_data_folder, dark, roles)
                    {
                        intents.push(LauncherIntent::OpenDataFolder);
                    }
                });
            }
        },
    );
}
