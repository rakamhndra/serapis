//! Home screens for the AOSP and My Phone backends.

use eframe::egui::{self, RichText, Ui, Vec2};

use crate::adb_client::{AdbDevice, AdbDeviceState, AdbTransport, PhoneApp};
use crate::backend::AppItem;
use crate::icons::{Icon, paint_icon};
use crate::image_store::format_freed_bytes;
use crate::launcher::{ActionAvailability, LauncherPhase};
use crate::phone_tools::{
    MIN_ADB_VERSION, MIN_SCRCPY_VERSION, ToolKind, ToolStatus, parse_host_port,
    validate_pairing_code,
};
use crate::shortcuts::ShortcutLocation;
use crate::theme::{self, Roles};
use crate::ui_components::{
    self, ActionButton, HERO_ACTION_HEIGHT, Tone, connected_left, connected_right, text_field,
};

use super::{
    AdbConnectionMode, LauncherIntent, LauncherView, display_app_label, filter_aosp_apps,
    filter_phone_apps, phone_tools_ui, split_widths,
};

fn card_heading(ui: &mut Ui, label: &str, roles: &Roles) {
    ui.label(
        RichText::new(label)
            .font(theme::font_title_lg())
            .color(roles.on_surface),
    );
}

fn app_icon(package: &str) -> Icon {
    let lower = package.to_ascii_lowercase();
    if lower.contains("settings") {
        Icon::Tune
    } else if lower.contains("termux") {
        Icon::Terminal
    } else if lower.contains("documents") || lower.contains("files") {
        Icon::FolderOpen
    } else {
        Icon::Apps
    }
}

pub(super) fn aosp_home_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    let dark = view.dark;
    let (status, status_color) = aosp_install_status(view, roles);
    let install_status = InstallStatus {
        text: status,
        color: status_color,
    };
    if ui.available_width() < super::STACK_BREAKPOINT {
        ui.vertical(|ui| {
            aosp_hero(ui, view, dark, roles, availability, intents);
            ui.add_space(theme::SPACE[2]);
            apps_card(
                ui,
                view,
                dark,
                roles,
                availability.list_apps,
                availability.launch_app,
                intents,
            );
            ui.add_space(theme::SPACE[2]);
            aosp_metrics(ui, view, roles, intents);
            ui.add_space(theme::SPACE[2]);
            install_card(
                ui,
                view,
                dark,
                roles,
                availability.install_apk,
                install_status,
                intents,
            );
        });
        return;
    }
    let (left_width, gap, right_width) = split_widths(ui, 0.58);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(left_width);
            aosp_hero(ui, view, dark, roles, availability, intents);
            ui.add_space(gap);
            apps_card(
                ui,
                view,
                dark,
                roles,
                availability.list_apps,
                availability.launch_app,
                intents,
            );
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(right_width);
            aosp_metrics(ui, view, roles, intents);
            ui.add_space(gap);
            install_card(
                ui,
                view,
                dark,
                roles,
                availability.install_apk,
                install_status,
                intents,
            );
        });
    });
}

fn aosp_hero(
    ui: &mut Ui,
    view: &LauncherView,
    dark: bool,
    roles: &Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    ui_components::card(
        ui,
        roles.surface_container_high,
        theme::CORNER_HERO_SETUP,
        16,
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let compact = ui.available_width() < 560.0;
            let phase = |ui: &mut Ui| {
                ui_components::status_badge(
                    ui,
                    56.0,
                    roles.primary,
                    Some(Icon::PlayArrow),
                    roles.on_primary,
                );
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    let phase_color = match view.phase {
                        LauncherPhase::Error => roles.error,
                        LauncherPhase::Stopped | LauncherPhase::Booting | LauncherPhase::Ready => {
                            roles.on_surface
                        }
                    };
                    ui.label(
                        RichText::new(view.phase.label())
                            .font(theme::font_headline_lg())
                            .color(phase_color),
                    );
                    if let Some(profile) = &view.profile {
                        ui.label(
                            RichText::new(format!("Profile {profile}"))
                                .font(theme::font_body_md())
                                .color(roles.on_surface_variant),
                        );
                    }
                });
            };
            if compact {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    phase(ui);
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if ActionButton::primary("Start Serapis")
                        .icon(Icon::Rocket)
                        .corners(connected_left(theme::CORNER_SMALL))
                        .height(HERO_ACTION_HEIGHT)
                        .padding_x(12.0)
                        .show(ui, availability.start, dark, roles)
                    {
                        intents.push(LauncherIntent::Start);
                    }
                    if ActionButton::secondary("Stop")
                        .icon(Icon::StopCircle)
                        .corners(connected_right(theme::CORNER_SMALL))
                        .height(HERO_ACTION_HEIGHT)
                        .padding_x(12.0)
                        .show(ui, availability.stop, dark, roles)
                    {
                        intents.push(LauncherIntent::Stop);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    phase(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if ActionButton::secondary("Stop")
                            .icon(Icon::StopCircle)
                            .corners(connected_right(theme::CORNER_SMALL))
                            .height(HERO_ACTION_HEIGHT)
                            .padding_x(12.0)
                            .show(ui, availability.stop, dark, roles)
                        {
                            intents.push(LauncherIntent::Stop);
                        }
                        if ActionButton::primary("Start Serapis")
                            .icon(Icon::Rocket)
                            .corners(connected_left(theme::CORNER_SMALL))
                            .height(HERO_ACTION_HEIGHT)
                            .padding_x(12.0)
                            .show(ui, availability.start, dark, roles)
                        {
                            intents.push(LauncherIntent::Start);
                        }
                    });
                });
            }
        },
    );
}

struct MetricTile<'a> {
    label: &'a str,
    value: &'a str,
    sub: Option<&'a str>,
    value_font: egui::FontId,
    value_color: egui::Color32,
    icon: Icon,
    icon_color: egui::Color32,
}

impl MetricTile<'_> {
    fn show(self, ui: &mut Ui, roles: &Roles) {
        ui_components::card(
            ui,
            roles.surface_container,
            theme::CORNER_LARGE_INCREASED,
            12,
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_min_height(78.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(
                        RichText::new(self.label)
                            .font(theme::font_label_md())
                            .color(roles.on_surface_variant),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui_components::icon_tile(
                            ui,
                            18.0,
                            0,
                            egui::Color32::TRANSPARENT,
                            self.icon,
                            self.icon_color,
                            18.0,
                        );
                    });
                });
                ui.label(
                    RichText::new(self.value)
                        .font(self.value_font)
                        .color(self.value_color),
                );
                if let Some(sub) = self.sub {
                    ui.label(
                        RichText::new(sub)
                            .font(theme::font_mono_sm())
                            .color(roles.on_surface_variant),
                    );
                }
            },
        );
    }
}

fn aosp_metrics(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let gap = theme::SPACE[1];
    let tile_width = ((ui.available_width() - gap) / 2.0).max(0.0);
    let apps_value = if view.phase != LauncherPhase::Ready {
        "Not loaded".to_owned()
    } else if view.apps_loading {
        "Loading...".to_owned()
    } else if view.apps_error.is_some() {
        "Error".to_owned()
    } else {
        view.apps.len().to_string()
    };
    let (preflight_value, preflight_sub, preflight_color) = if view.preflight_running {
        ("Checking...".to_owned(), None, roles.on_surface)
    } else {
        match &view.preflight {
            None => ("Not checked".to_owned(), None, roles.on_surface),
            Some(summary) if !summary.available => {
                ("Not available".to_owned(), None, roles.on_surface)
            }
            Some(summary) => {
                let total = summary.passed + summary.warnings + summary.failed;
                let color = if summary.failed == 0 && summary.warnings == 0 {
                    roles.primary
                } else {
                    roles.on_surface
                };
                (
                    format!("{} / {total}", summary.passed),
                    Some(format!("{total} checks")),
                    color,
                )
            }
        }
    };
    let (image_value, image_sub, image_color, image_font) = if view.image_error.is_some() {
        (
            "Error".to_owned(),
            Some("Image check failed".to_owned()),
            roles.error,
            theme::font_title_lg(),
        )
    } else if view.image_bytes == 0 {
        (
            "No image".to_owned(),
            None,
            roles.on_surface,
            theme::font_title_lg(),
        )
    } else {
        (
            format_freed_bytes(view.image_bytes),
            None,
            roles.on_surface,
            theme::font_headline_md(),
        )
    };

    let preflight_sub = preflight_sub.as_deref();
    let image_sub = image_sub.as_deref();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(tile_width);
            MetricTile {
                label: "Installed apps",
                value: &apps_value,
                sub: None,
                value_font: theme::font_headline_lg(),
                value_color: if apps_value == "Error" {
                    roles.error
                } else {
                    roles.on_surface
                },
                icon: Icon::Apps,
                icon_color: roles.primary,
            }
            .show(ui, roles);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(tile_width);
            MetricTile {
                label: "Preflight",
                value: &preflight_value,
                sub: preflight_sub,
                value_font: theme::font_title_lg(),
                value_color: preflight_color,
                icon: Icon::Verified,
                icon_color: roles.primary,
            }
            .show(ui, roles);
        });
    });
    ui.add_space(gap);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(tile_width);
            MetricTile {
                label: "Image size",
                value: &image_value,
                sub: image_sub,
                value_font: image_font,
                value_color: image_color,
                icon: Icon::HardDrive,
                icon_color: roles.secondary,
            }
            .show(ui, roles);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(tile_width);
            audio_volume_tile(ui, view, roles, intents);
        });
    });
}

fn audio_volume_tile(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        12,
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.set_min_height(78.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new("Audio")
                        .font(theme::font_label_md())
                        .color(roles.on_surface_variant),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui_components::icon_tile(
                        ui,
                        18.0,
                        0,
                        egui::Color32::TRANSPARENT,
                        Icon::GraphicEq,
                        roles.primary,
                        18.0,
                    );
                });
            });
            if view.audio_volume_ready {
                ui.add_space(4.0);
                let mut volume = view.audio_volume;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let percent_text = format!("{volume}%");
                    let percent_width =
                        ui_components::text_width(ui, &percent_text, theme::font_label_md());
                    let slider_width = (ui.available_width() - percent_width - 8.0).max(60.0);
                    let response =
                        ui_components::m3_slider(ui, &mut volume, slider_width, "Volume", roles);
                    if response.changed() {
                        view.audio_volume = volume;
                    }
                    if response.drag_stopped() || (response.changed() && !response.dragged()) {
                        intents.push(LauncherIntent::SetAudioVolume(view.audio_volume));
                    }
                    ui.label(
                        RichText::new(format!("{}%", view.audio_volume))
                            .font(theme::font_label_md())
                            .color(roles.on_surface_variant),
                    );
                });
                if let Some(error) = &view.audio_volume_error {
                    ui.label(
                        RichText::new(error)
                            .font(theme::font_label_md())
                            .color(roles.error),
                    );
                }
            } else if let Some(error) = &view.audio_volume_error {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(error)
                        .font(theme::font_title_md())
                        .color(roles.error),
                );
            } else {
                ui.add_space(8.0);
                ui_components::loading_indicator(ui, roles);
            }
        },
    );
}

fn apps_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    list_enabled: bool,
    launch_enabled: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                card_heading(ui, "Installed apps", roles);
                if view.phase == LauncherPhase::Ready && !view.apps.is_empty() {
                    ui_components::chip(
                        ui,
                        &format!("{} apps", view.apps.len()),
                        roles.primary_container,
                        roles.on_primary_container,
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ActionButton::tonal("Refresh apps")
                        .icon(Icon::Sync)
                        .height(32.0)
                        .padding_x(12.0)
                        .show(ui, list_enabled, dark, roles)
                    {
                        intents.push(LauncherIntent::RefreshApps);
                    }
                });
            });
            ui.add_space(6.0);
            if view.phase != LauncherPhase::Ready {
                ui.label(
                    RichText::new("Start session")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            if view.apps_loading {
                ui.add_space(4.0);
                ui_components::loading_indicator(ui, roles);
                return;
            }
            if let Some(error) = &view.apps_error {
                ui.label(RichText::new(error).color(roles.error));
                return;
            }
            if view.apps.is_empty() {
                ui.label(
                    RichText::new("No apps")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            ui.add_space(4.0);
            text_field(
                ui,
                "aosp_apps_search",
                &mut view.app_search_input,
                "Search apps",
                dark,
                roles,
            );
            ui.add_space(4.0);
            let filtered = filter_aosp_apps(&view.apps, &view.app_search_input);
            if filtered.is_empty() {
                ui.label(
                    RichText::new("No matches")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            let gap = theme::SPACE[1];
            let tile_width = ((ui.available_width() - gap) / 2.0).max(0.0);
            egui::ScrollArea::vertical()
                .max_height(212.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for row in filtered.chunks(2) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (index, package) in row.iter().enumerate() {
                                if index > 0 {
                                    ui.add_space(gap);
                                }
                                ui.vertical(|ui| {
                                    ui.set_width(tile_width);
                                    app_tile(
                                        ui,
                                        package,
                                        tile_width,
                                        dark,
                                        roles,
                                        launch_enabled,
                                        intents,
                                    );
                                });
                            }
                        });
                        ui.add_space(gap);
                    }
                });
        },
    );
}

fn app_tile(
    ui: &mut Ui,
    package: &str,
    tile_width: f32,
    dark: bool,
    roles: &Roles,
    launch_enabled: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    let item = AppItem::local_vm(package);
    ui_components::card(
        ui,
        roles.surface_container_high,
        theme::CORNER_LARGE,
        8,
        |ui| {
            ui.set_min_height(44.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui_components::icon_tile(
                    ui,
                    36.0,
                    theme::CORNER_MEDIUM,
                    roles.primary_container,
                    app_icon(package),
                    roles.on_primary_container,
                    18.0,
                );
                let text_width = (tile_width - 16.0 - 36.0 - 8.0 - 8.0 - 64.0).max(40.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_max_width(text_width);
                    ui.add(
                        egui::Label::new(
                            RichText::new(display_app_label(package))
                                .font(theme::font_title_md())
                                .color(roles.on_surface),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(package)
                                .font(theme::font_mono_sm())
                                .color(roles.on_surface_variant),
                        )
                        .truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ActionButton::primary("Launch")
                        .height(28.0)
                        .padding_x(12.0)
                        .font(theme::font_label_md())
                        .show(ui, launch_enabled, dark, roles)
                    {
                        intents.push(LauncherIntent::LaunchApp(item.package.clone()));
                    }
                });
            });
        },
    );
}

struct InstallStatus {
    text: &'static str,
    color: egui::Color32,
}

fn install_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    install_enabled: bool,
    status: InstallStatus,
    intents: &mut Vec<LauncherIntent>,
) {
    let status_text = status.text;
    let status_color = status.color;
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                card_heading(ui, "Install APK", roles);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(status_text)
                            .font(theme::font_label_md())
                            .color(status_color),
                    );
                });
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new("APK path")
                    .font(theme::font_label_md())
                    .color(roles.on_surface_variant),
            );
            ui.add_space(2.0);
            let gap = 8.0_f32;
            let browse_width =
                ui_components::text_width(ui, "Browse", theme::font_label_lg()) + 18.0 + 8.0 + 24.0;
            let field_width = (ui.available_width() - gap - browse_width).max(120.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(
                    Vec2::new(field_width, 36.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.set_width(field_width);
                        text_field(
                            ui,
                            "install_apk_path",
                            &mut view.install_path,
                            "APK path",
                            dark,
                            roles,
                        );
                    },
                );
                if ActionButton::tonal("Browse")
                    .icon(Icon::FolderOpen)
                    .height(34.0)
                    .padding_x(12.0)
                    .show(ui, true, dark, roles)
                {
                    intents.push(LauncherIntent::BrowseApk);
                }
            });
            ui.add_space(8.0);
            let can_install = install_enabled && !view.install_path.trim().is_empty();
            let width = ui.available_width();
            if ActionButton::primary("Install APK")
                .icon(Icon::InstallDesktop)
                .width(width)
                .show(ui, can_install, dark, roles)
            {
                intents.push(LauncherIntent::InstallApk(std::path::PathBuf::from(
                    view.install_path.trim(),
                )));
            }
        },
    );
}

fn tool_status(
    status: Option<&ToolStatus>,
    kind: ToolKind,
    roles: &Roles,
) -> (String, egui::Color32) {
    match status {
        Some(status) => (
            status.label(kind).to_owned(),
            match status {
                ToolStatus::Ready { .. } => roles.primary,
                ToolStatus::TooOld { .. } => roles.secondary,
                ToolStatus::Missing | ToolStatus::Failed => roles.error,
            },
        ),
        None => ("Checking...".to_owned(), roles.on_surface_variant),
    }
}

pub(super) fn phone_home_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &Roles,
    _availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    let dark = view.dark;
    let (status, status_color) = phone_install_status(view, roles);
    let install_status = InstallStatus {
        text: status,
        color: status_color,
    };
    let install_enabled =
        view.adb_ready() && view.selected_connected_device().is_some() && !view.busy.install;
    if ui.available_width() < super::STACK_BREAKPOINT {
        ui.vertical(|ui| {
            phone_hero(ui, view, dark, roles, intents);
            ui.add_space(theme::SPACE[2]);
            phone_apps_card(ui, view, dark, roles, intents);
            ui.add_space(theme::SPACE[2]);
            phone_tools_card(ui, view, dark, roles, intents);
            ui.add_space(theme::SPACE[2]);
            adb_connection_card(ui, view, dark, roles, intents);
            ui.add_space(theme::SPACE[2]);
            active_windows_card(ui, view, roles, intents);
            ui.add_space(theme::SPACE[2]);
            install_card(
                ui,
                view,
                dark,
                roles,
                install_enabled,
                install_status,
                intents,
            );
        });
        return;
    }
    let (left_width, gap, right_width) = split_widths(ui, 0.58);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(left_width);
            phone_hero(ui, view, dark, roles, intents);
            ui.add_space(gap);
            phone_apps_card(ui, view, dark, roles, intents);
            ui.add_space(gap);
            phone_tools_card(ui, view, dark, roles, intents);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(right_width);
            adb_connection_card(ui, view, dark, roles, intents);
            ui.add_space(gap);
            active_windows_card(ui, view, roles, intents);
            ui.add_space(gap);
            install_card(
                ui,
                view,
                dark,
                roles,
                install_enabled,
                install_status,
                intents,
            );
        });
    });
}

fn phone_hero(
    ui: &mut Ui,
    view: &LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let headline = phone_hero_headline(view);
    ui_components::card(
        ui,
        roles.surface_container_high,
        theme::CORNER_HERO_SETUP,
        16,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui_components::status_badge_with_icon_size(
                    ui,
                    56.0,
                    roles.primary,
                    Some(Icon::Smartphone),
                    roles.on_primary,
                    20.0,
                );
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(headline)
                            .font(theme::font_headline_lg())
                            .color(roles.on_surface),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ActionButton::surface("Refresh tools")
                        .icon(Icon::Refresh)
                        .height(32.0)
                        .padding_x(12.0)
                        .show(ui, true, dark, roles)
                    {
                        intents.push(LauncherIntent::RefreshPhoneTools);
                    }
                });
            });
        },
    );
}

fn phone_apps_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let can_refresh =
        view.adb_ready() && view.selected_connected_device().is_some() && !view.phone_apps_loading;
    let unavailable = if view.selected_connected_device().is_some() {
        None
    } else {
        Some(
            match view.selected_adb_device().map(|device| device.state) {
                Some(AdbDeviceState::Unauthorized) => "Unauthorized",
                Some(AdbDeviceState::Offline) => "Offline",
                Some(AdbDeviceState::Unknown) => "Unknown",
                Some(AdbDeviceState::Device) | None => "No device",
            },
        )
    };
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                card_heading(ui, "Phone apps", roles);
                if !view.phone_apps.is_empty() {
                    ui_components::chip(
                        ui,
                        &format!("{} apps", view.phone_apps.len()),
                        roles.primary_container,
                        roles.on_primary_container,
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ActionButton::tonal("Refresh apps")
                        .icon(Icon::Sync)
                        .height(32.0)
                        .padding_x(12.0)
                        .show(ui, can_refresh, dark, roles)
                    {
                        intents.push(LauncherIntent::RefreshPhoneApps);
                    }
                });
            });
            ui.add_space(6.0);
            if let Some(message) = unavailable {
                ui.label(
                    RichText::new(message)
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            if view.phone_apps_loading {
                ui.add_space(4.0);
                ui_components::loading_indicator(ui, roles);
                return;
            }
            if let Some(error) = &view.phone_apps_error {
                ui.label(RichText::new(error).color(roles.error));
                return;
            }
            if view.phone_apps.is_empty() {
                ui.label(
                    RichText::new("No apps")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            ui.add_space(4.0);
            text_field(
                ui,
                "phone_apps_search",
                &mut view.phone_app_search_input,
                "Search phone apps",
                dark,
                roles,
            );
            ui.add_space(4.0);
            let filtered = filter_phone_apps(&view.phone_apps, &view.phone_app_search_input);
            if filtered.is_empty() {
                ui.label(
                    RichText::new("No matches")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            let gap = theme::SPACE[1];
            let tile_width = ((ui.available_width() - gap) / 2.0).max(0.0);
            let serial = view
                .selected_connected_device()
                .map(|device| device.serial.clone());
            let style = PhoneTileStyle {
                dark,
                roles,
                launch_enabled: view.scrcpy_ready() && serial.is_some(),
                serial: serial.as_deref(),
                shortcuts_enabled: crate::shortcuts_win::is_supported(),
            };
            egui::ScrollArea::vertical()
                .max_height(212.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for row in filtered.chunks(2) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (index, app) in row.iter().enumerate() {
                                if index > 0 {
                                    ui.add_space(gap);
                                }
                                let pinned_start =
                                    view.is_phone_pinned(&app.package, ShortcutLocation::StartMenu);
                                let pinned_desktop =
                                    view.is_phone_pinned(&app.package, ShortcutLocation::Desktop);
                                ui.vertical(|ui| {
                                    ui.set_width(tile_width);
                                    phone_app_tile(
                                        ui,
                                        app,
                                        tile_width,
                                        &style,
                                        pinned_start,
                                        pinned_desktop,
                                        intents,
                                    );
                                });
                            }
                        });
                        ui.add_space(gap);
                    }
                });
        },
    );
}

struct PhoneTileStyle<'a> {
    dark: bool,
    roles: &'a Roles,
    launch_enabled: bool,
    serial: Option<&'a str>,
    shortcuts_enabled: bool,
}

fn phone_app_tile(
    ui: &mut Ui,
    app: &PhoneApp,
    tile_width: f32,
    style: &PhoneTileStyle<'_>,
    pinned_start: bool,
    pinned_desktop: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    let roles = style.roles;
    ui_components::card(
        ui,
        roles.surface_container_high,
        theme::CORNER_LARGE,
        8,
        |ui| {
            ui.set_min_height(44.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui_components::icon_tile(
                    ui,
                    36.0,
                    theme::CORNER_MEDIUM,
                    roles.primary_container,
                    app_icon(&app.package),
                    roles.on_primary_container,
                    18.0,
                );
                let text_width = (tile_width - 16.0 - 36.0 - 8.0 - 8.0 - 64.0).max(40.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.set_max_width(text_width);
                    ui.add(
                        egui::Label::new(
                            RichText::new(&app.label)
                                .font(theme::font_title_md())
                                .color(roles.on_surface),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(&app.package)
                                .font(theme::font_mono_sm())
                                .color(roles.on_surface_variant),
                        )
                        .truncate(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ActionButton::primary("Launch")
                        .height(28.0)
                        .padding_x(12.0)
                        .font(theme::font_label_md())
                        .show(ui, style.launch_enabled, style.dark, roles)
                        && let Some(serial) = style.serial
                    {
                        intents.push(LauncherIntent::LaunchPhoneApp {
                            serial: serial.to_owned(),
                            package: app.package.clone(),
                            label: app.label.clone(),
                        });
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().item_spacing.y = 4.0;
                let start_label = if pinned_start {
                    "Remove"
                } else {
                    "Add to Start Menu"
                };
                let start_button = if pinned_start {
                    ActionButton::surface(start_label)
                } else {
                    ActionButton::tonal(start_label)
                };
                if start_button
                    .height(26.0)
                    .padding_x(10.0)
                    .font(theme::font_label_md())
                    .show(ui, style.shortcuts_enabled, style.dark, roles)
                {
                    intents.push(LauncherIntent::SetPhoneShortcut {
                        package: app.package.clone(),
                        label: app.label.clone(),
                        location: ShortcutLocation::StartMenu,
                        pinned: !pinned_start,
                    });
                }
                let desktop_label = if pinned_desktop {
                    "Remove"
                } else {
                    "Add to Desktop"
                };
                let desktop_button = if pinned_desktop {
                    ActionButton::surface(desktop_label)
                } else {
                    ActionButton::tonal(desktop_label)
                };
                if desktop_button
                    .height(26.0)
                    .padding_x(10.0)
                    .font(theme::font_label_md())
                    .show(ui, style.shortcuts_enabled, style.dark, roles)
                {
                    intents.push(LauncherIntent::SetPhoneShortcut {
                        package: app.package.clone(),
                        label: app.label.clone(),
                        location: ShortcutLocation::Desktop,
                        pinned: !pinned_desktop,
                    });
                }
            });
        },
    );
}

fn adb_connection_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let (status_label, status_tone) = adb_connection_status(view);
    let adb_ready = view.adb_ready();
    let adb_status = view.adb_status.clone();
    let scrcpy_status = view.scrcpy_status.clone();
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                card_heading(ui, "ADB connection", roles);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui_components::tone_chip(ui, status_label, status_tone, roles);
                });
            });
            if view.adb_busy {
                ui.add_space(6.0);
                ui_components::loading_indicator(ui, roles);
            }
            ui.add_space(theme::SPACE[2]);
            let gap = theme::SPACE[1];
            let width = ((ui.available_width() - gap) / 2.0).max(0.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let cell = |ui: &mut Ui,
                            name: &str,
                            status: Option<&ToolStatus>,
                            kind: ToolKind,
                            minimum: String| {
                    let cell_fill = if dark {
                        roles.surface_container_low
                    } else {
                        roles.surface_container_lowest
                    };
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        let field = egui::Frame::NONE
                            .fill(cell_fill)
                            .corner_radius(theme::corner(theme::CORNER_MEDIUM))
                            .inner_margin(egui::Margin::same(10));
                        field.show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(name)
                                    .font(theme::font_label_md())
                                    .color(roles.on_surface_variant),
                            );
                            let (label, color) = tool_status(status, kind, roles);
                            ui.label(
                                RichText::new(label)
                                    .font(theme::font_title_md())
                                    .color(color),
                            );
                            ui.label(
                                RichText::new(&minimum)
                                    .font(theme::font_mono_sm())
                                    .color(roles.on_surface_variant),
                            );
                        });
                    });
                };
                cell(
                    ui,
                    "ADB",
                    adb_status.as_ref(),
                    ToolKind::Adb,
                    format!(
                        "ADB {}.{}.{}",
                        MIN_ADB_VERSION.0, MIN_ADB_VERSION.1, MIN_ADB_VERSION.2
                    ),
                );
                ui.add_space(gap);
                cell(
                    ui,
                    "scrcpy",
                    scrcpy_status.as_ref(),
                    ToolKind::Scrcpy,
                    format!("scrcpy {}.{}", MIN_SCRCPY_VERSION.0, MIN_SCRCPY_VERSION.1),
                );
            });
            let mode = view.adb_connection_mode;
            ui.add_space(theme::SPACE[1]);
            let mode_labels = [
                AdbConnectionMode::Wired.label(),
                AdbConnectionMode::Wireless.label(),
            ];
            let selected_mode = match mode {
                AdbConnectionMode::Wired => 0,
                AdbConnectionMode::Wireless => 1,
            };
            if let Some(index) =
                ui_components::pill_tabs(ui, &mode_labels, selected_mode, dark, roles)
            {
                let next = if index == 0 {
                    AdbConnectionMode::Wired
                } else {
                    AdbConnectionMode::Wireless
                };
                if next != mode {
                    intents.push(LauncherIntent::SetAdbConnectionMode(next));
                }
            }
            ui.add_space(theme::SPACE[2]);
            let busy = view.adb_busy;
            if mode == AdbConnectionMode::Wireless {
                ui.label(
                    RichText::new("Wireless IP:port")
                        .font(theme::font_label_md())
                        .color(roles.on_surface_variant),
                );
                ui.add_space(2.0);
                text_field(
                    ui,
                    "adb_host_port",
                    &mut view.adb_host_port_input,
                    "192.168.1.5:5555",
                    dark,
                    roles,
                );
                let host_port = view.adb_host_port_input.trim().to_owned();
                let host_valid = parse_host_port(&host_port).is_ok();
                if !host_port.is_empty() && !host_valid {
                    ui.label(
                        RichText::new("Invalid address")
                            .font(theme::font_label_md())
                            .color(roles.error),
                    );
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Pairing code")
                        .font(theme::font_label_md())
                        .color(roles.on_surface_variant),
                );
                ui.add_space(2.0);
                text_field(
                    ui,
                    "adb_pairing_code",
                    &mut view.adb_pairing_code_input,
                    "123456",
                    dark,
                    roles,
                );
                let code = view.adb_pairing_code_input.trim().to_owned();
                let code_valid = validate_pairing_code(&code).is_ok();
                if !code.is_empty() && !code_valid {
                    ui.label(
                        RichText::new("Invalid code")
                            .font(theme::font_label_md())
                            .color(roles.error),
                    );
                }
                let can_connect = adb_ready && !busy && host_valid;
                let can_pair = can_connect && code_valid;
                let disconnect_serial = view
                    .selected_connected_device()
                    .filter(|device| device.transport == AdbTransport::Wireless)
                    .map(|device| device.serial.clone());
                let can_disconnect = adb_ready && !busy && disconnect_serial.is_some();
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if ActionButton::primary("Connect")
                        .icon(Icon::Wifi)
                        .height(34.0)
                        .padding_x(12.0)
                        .show(ui, can_connect, dark, roles)
                    {
                        intents.push(LauncherIntent::ConnectPhone(host_port.clone()));
                    }
                    if ActionButton::secondary("Pair Phone")
                        .icon(Icon::Link)
                        .height(34.0)
                        .padding_x(12.0)
                        .show(ui, can_pair, dark, roles)
                    {
                        intents.push(LauncherIntent::PairPhone {
                            host_port: host_port.clone(),
                            code: code.clone(),
                        });
                    }
                    if ActionButton::tonal("Disconnect")
                        .icon(Icon::LinkOff)
                        .height(34.0)
                        .padding_x(12.0)
                        .show(ui, can_disconnect, dark, roles)
                        && let Some(serial) = disconnect_serial.clone()
                    {
                        intents.push(LauncherIntent::DisconnectPhone(serial));
                    }
                });
            }
            if let Some(error) = &view.adb_error {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(error)
                        .font(theme::font_label_md())
                        .color(roles.error),
                );
            }
            if mode == AdbConnectionMode::Wireless {
                ui.add_space(theme::SPACE[2]);
            } else if view.adb_error.is_some() {
                ui.add_space(8.0);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    RichText::new("Devices")
                        .font(theme::font_label_lg())
                        .color(roles.on_surface_variant),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ActionButton::tonal("Refresh devices")
                        .icon(Icon::Refresh)
                        .height(28.0)
                        .padding_x(10.0)
                        .font(theme::font_label_md())
                        .show(ui, adb_ready && !busy, dark, roles)
                    {
                        intents.push(LauncherIntent::RefreshAdbDevices);
                    }
                });
            });
            ui.add_space(4.0);
            let mode_devices: Vec<&AdbDevice> = view
                .adb_devices
                .iter()
                .filter(|device| mode.matches_transport(device.transport))
                .collect();
            if mode_devices.is_empty() {
                ui.label(
                    RichText::new("No devices")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
            } else {
                let selected_serial = view.adb_selected_serial.clone();
                let mut selected_now = None;
                for device in mode_devices {
                    if phone_device_row(
                        ui,
                        device,
                        selected_serial.as_deref() == Some(device.serial.as_str()),
                        roles,
                    ) {
                        selected_now = Some(device.serial.clone());
                    }
                    ui.add_space(4.0);
                }
                if let Some(serial) = selected_now {
                    intents.push(LauncherIntent::SelectAdbDevice(serial));
                }
            }
        },
    );
}

fn phone_tools_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            card_heading(ui, "Phone tools", roles);
            ui.add_space(theme::SPACE[1]);
            phone_tools_ui::phone_tools_controls(ui, view, dark, roles, false, false, intents);
        },
    );
}

fn active_windows_card(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let dark = view.dark;
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(
                    RichText::new("Active windows")
                        .font(theme::font_title_md())
                        .color(roles.on_surface),
                );
                if !view.active_phone_windows.is_empty() {
                    ui_components::chip(
                        ui,
                        &format!("{} active", view.active_phone_windows.len()),
                        roles.primary_container,
                        roles.on_primary_container,
                    );
                }
            });
            ui.add_space(theme::SPACE[1]);
            if view.active_phone_windows.is_empty() {
                ui.label(
                    RichText::new("No active windows")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            for window in &view.active_phone_windows {
                egui::Frame::NONE
                    .fill(roles.surface_container_high)
                    .corner_radius(theme::corner(theme::CORNER_MEDIUM))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let font = theme::font_label_md();
                        let close_width =
                            ui_components::text_width(ui, "Close", font.clone()) + 20.0;
                        let audio_width = if window.is_media_owner {
                            ui_components::text_width(ui, "Audio", font) + 24.0 + 8.0
                        } else {
                            0.0
                        };
                        let text_width =
                            (ui.available_width() - 16.0 - audio_width - close_width).max(60.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.set_max_width(text_width);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&window.label)
                                            .font(theme::font_title_md())
                                            .color(roles.on_surface),
                                    )
                                    .truncate(),
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&window.package)
                                            .font(theme::font_mono_sm())
                                            .color(roles.on_surface_variant),
                                    )
                                    .truncate(),
                                );
                            });
                            if window.is_media_owner {
                                ui_components::tone_chip(ui, "Audio", Tone::Primary, roles);
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ActionButton::surface("Close")
                                        .height(28.0)
                                        .padding_x(10.0)
                                        .font(theme::font_label_md())
                                        .show(ui, true, dark, roles)
                                    {
                                        intents.push(LauncherIntent::ClosePhoneWindow(window.id));
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(4.0);
            }
        },
    );
}

fn aosp_install_status(view: &LauncherView, roles: &Roles) -> (&'static str, egui::Color32) {
    if view.busy.install {
        ("Installing...", roles.primary)
    } else if view.phase == LauncherPhase::Ready {
        ("Session ready", roles.primary)
    } else {
        ("Session required", roles.on_surface_variant)
    }
}

fn phone_install_status(view: &LauncherView, roles: &Roles) -> (&'static str, egui::Color32) {
    if view.busy.install {
        ("Installing...", roles.primary)
    } else if view.adb_ready() && view.selected_connected_device().is_some() {
        ("Device ready", roles.primary)
    } else {
        ("Device required", roles.on_surface_variant)
    }
}

fn phone_hero_headline(view: &LauncherView) -> &'static str {
    if view.adb_ready() && view.selected_connected_device().is_some() {
        return "Phone connected";
    }
    match view.selected_adb_device().map(|device| device.state) {
        Some(AdbDeviceState::Unauthorized) => "Unauthorized",
        Some(AdbDeviceState::Offline) => "Offline",
        Some(AdbDeviceState::Unknown) => "Unknown",
        Some(AdbDeviceState::Device) => "Pairing pending",
        None if view.adb_connection_mode == AdbConnectionMode::Wired => "No device",
        None => "Pairing pending",
    }
}

fn adb_connection_status(view: &LauncherView) -> (&'static str, Tone) {
    if view.adb_busy {
        return ("Working...", Tone::Neutral);
    }
    if view.adb_ready() && view.selected_connected_device().is_some() {
        return ("Connected", Tone::Primary);
    }
    if let Some(device) = view.selected_adb_device() {
        return match device.state {
            AdbDeviceState::Device => ("Connected", Tone::Primary),
            AdbDeviceState::Unauthorized => ("Unauthorized", Tone::Error),
            AdbDeviceState::Offline => ("Offline", Tone::Neutral),
            AdbDeviceState::Unknown => ("Unknown", Tone::Neutral),
        };
    }
    if !view.adb_ready() {
        return match view.adb_status.as_ref() {
            Some(ToolStatus::Missing) => ("ADB missing", Tone::Error),
            Some(ToolStatus::TooOld { .. }) => ("ADB outdated", Tone::Secondary),
            Some(ToolStatus::Failed) => ("Tool check failed", Tone::Error),
            Some(ToolStatus::Ready { .. }) | None => ("Checking...", Tone::Neutral),
        };
    }
    ("Disconnected", Tone::Secondary)
}

fn device_state_label(state: AdbDeviceState) -> &'static str {
    match state {
        AdbDeviceState::Device => "Connected",
        AdbDeviceState::Unauthorized => "Unauthorized",
        AdbDeviceState::Offline => "Offline",
        AdbDeviceState::Unknown => "Unknown",
    }
}

fn device_transport_label(transport: AdbTransport) -> &'static str {
    match transport {
        AdbTransport::Usb => "USB",
        AdbTransport::Wireless => "Wireless",
    }
}

fn device_transport_icon(transport: AdbTransport) -> Icon {
    match transport {
        AdbTransport::Usb => Icon::Usb,
        AdbTransport::Wireless => Icon::Wifi,
    }
}

fn phone_device_row(ui: &mut Ui, device: &AdbDevice, selected: bool, roles: &Roles) -> bool {
    let width = ui.available_width().max(0.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 48.0), egui::Sense::click());
    let title = device.display_name().to_owned();
    let subtitle = format!(
        "{} · {} · {}",
        device_transport_label(device.transport),
        device_state_label(device.state),
        device.serial
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            true,
            selected,
            device.serial.as_str(),
        )
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = response.hovered();
    let hover_t = ui_components::animate_state(
        ui.ctx(),
        response.id.with("hover"),
        hovered && !selected,
        theme::MOTION_EFFECTS_FAST,
    );
    let select_t = ui_components::animate_state(
        ui.ctx(),
        response.id.with("selected"),
        selected,
        theme::MOTION_SPATIAL_DEFAULT,
    );
    let fill = ui_components::mix(
        ui_components::mix(
            roles.surface_container_low,
            roles.surface_container_high,
            hover_t,
        ),
        roles.primary_container,
        select_t,
    );
    let foreground = ui_components::mix(roles.on_surface, roles.on_primary_container, select_t);
    let variant = ui_components::mix(
        roles.on_surface_variant,
        roles.on_primary_container,
        select_t,
    );
    let painter = ui.painter();
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            theme::corner(theme::CORNER_MEDIUM),
            egui::Stroke::new(2.0_f32, roles.primary),
            egui::StrokeKind::Outside,
        );
    }
    painter.rect_filled(rect, theme::corner(theme::CORNER_MEDIUM), fill);
    paint_icon(
        painter,
        device_transport_icon(device.transport),
        egui::Pos2::new(rect.left() + 20.0, rect.center().y),
        18.0,
        if selected { foreground } else { roles.primary },
    );
    paint_icon(
        painter,
        if selected {
            Icon::CheckCircle
        } else {
            Icon::RadioUnchecked
        },
        egui::Pos2::new(rect.right() - 18.0, rect.center().y),
        18.0,
        if selected {
            foreground
        } else {
            theme::with_alpha(foreground, 0.5)
        },
    );
    let text_clip = egui::Rect::from_min_max(
        egui::Pos2::new(rect.left() + 38.0, rect.top()),
        egui::Pos2::new(rect.right() - 34.0, rect.bottom()),
    );
    let painter = painter.with_clip_rect(text_clip);
    let title_galley = painter.layout_no_wrap(title, theme::font_title_md(), foreground);
    let title_height = title_galley.size().y;
    let subtitle_galley = painter.layout_no_wrap(subtitle, theme::font_mono_sm(), variant);
    let total_height = title_height + 2.0 + subtitle_galley.size().y;
    let top = rect.center().y - total_height / 2.0;
    painter.galley(
        egui::Pos2::new(rect.left() + 38.0, top),
        title_galley,
        foreground,
    );
    painter.galley(
        egui::Pos2::new(rect.left() + 38.0, top + title_height + 2.0),
        subtitle_galley,
        variant,
    );
    response.clicked()
}
