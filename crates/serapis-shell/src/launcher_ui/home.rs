//! Home screens for the AOSP and My Phone backends.

use eframe::egui::{self, RichText, Ui, Vec2};

use crate::backend::{self, AppItem, BackendKind, SetupReadiness};
use crate::icons::Icon;
use crate::image_store::format_freed_bytes;
use crate::launcher::{ActionAvailability, LauncherPhase, PreflightLevel};
use crate::phone_tools::{MIN_ADB_VERSION, MIN_SCRCPY_VERSION, ToolKind, ToolStatus};
use crate::theme::{self, Roles};
use crate::ui_components::{
    self, ActionButton, HERO_ACTION_HEIGHT, Tone, connected_left, connected_right, text_field,
};

use super::{LauncherIntent, LauncherView, display_app_label, phone_tools_ui, split_widths};

fn section_label(ui: &mut Ui, label: &str, roles: &Roles) {
    ui.label(
        RichText::new(label)
            .font(theme::font_label_lg())
            .color(roles.on_surface_variant),
    );
}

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
            aosp_metrics(ui, view, roles);
            ui.add_space(gap);
            install_card(ui, view, dark, roles, availability.install_apk, intents);
            ui.add_space(gap);
            preflight_card(ui, view, dark, roles, intents);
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
            ui.set_min_height(176.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                section_label(ui, "Session", roles);
                ui_components::chip(
                    ui,
                    "AOSP · LocalVm",
                    roles.primary_container,
                    roles.on_primary_container,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ActionButton::surface("Refresh")
                        .icon(Icon::Refresh)
                        .height(32.0)
                        .padding_x(12.0)
                        .show(ui, true, dark, roles)
                    {
                        intents.push(LauncherIntent::RefreshStatus);
                    }
                });
            });
            ui.add_space(10.0);
            let compact = ui.available_width() < 480.0;
            let actions = |ui: &mut Ui, intents: &mut Vec<LauncherIntent>| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if ActionButton::secondary("Stop")
                    .icon(Icon::StopCircle)
                    .corners(connected_right(theme::CORNER_SMALL))
                    .height(HERO_ACTION_HEIGHT)
                    .show(ui, availability.stop, dark, roles)
                {
                    intents.push(LauncherIntent::Stop);
                }
                if ActionButton::primary("Start Serapis")
                    .icon(Icon::Rocket)
                    .corners(connected_left(theme::CORNER_SMALL))
                    .height(HERO_ACTION_HEIGHT)
                    .show(ui, availability.start, dark, roles)
                {
                    intents.push(LauncherIntent::Start);
                }
            };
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
                            .font(theme::font_display_lg())
                            .color(phase_color),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if let Some(pid) = view.pid {
                            ui.label(
                                RichText::new(format!("PID {pid}"))
                                    .font(theme::font_mono_sm())
                                    .color(roles.primary),
                            );
                        }
                        if let Some(profile) = &view.profile {
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new(format!("Profile {profile}"))
                                    .font(theme::font_body_md())
                                    .color(roles.on_surface_variant),
                            );
                        }
                        if view.pid.is_none() && view.profile.is_none() {
                            ui.label(
                                RichText::new("No session")
                                    .font(theme::font_body_md())
                                    .color(roles.on_surface_variant),
                            );
                        }
                    });
                });
            };
            if compact {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    phase(ui);
                });
                ui.add_space(theme::SPACE[2]);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if ActionButton::primary("Start Serapis")
                        .icon(Icon::Rocket)
                        .corners(connected_left(theme::CORNER_SMALL))
                        .height(HERO_ACTION_HEIGHT)
                        .show(ui, availability.start, dark, roles)
                    {
                        intents.push(LauncherIntent::Start);
                    }
                    if ActionButton::secondary("Stop")
                        .icon(Icon::StopCircle)
                        .corners(connected_right(theme::CORNER_SMALL))
                        .height(HERO_ACTION_HEIGHT)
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
                        actions(ui, intents);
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
                ui.set_min_height(70.0);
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

fn aosp_metrics(ui: &mut Ui, view: &LauncherView, roles: &Roles) {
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
            Some("Channel v2".to_owned()),
            roles.on_surface,
            theme::font_title_lg(),
        )
    } else {
        (
            format_freed_bytes(view.image_bytes),
            Some("Channel v2".to_owned()),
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
                sub: Some("Local VM"),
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
                value_font: theme::font_headline_lg(),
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
            MetricTile {
                label: "Audio",
                value: "Playback only",
                sub: Some("48 kHz stereo"),
                value_font: theme::font_title_lg(),
                value_color: roles.on_surface,
                icon: Icon::GraphicEq,
                icon_color: roles.primary,
            }
            .show(ui, roles);
        });
    });
}

fn apps_card(
    ui: &mut Ui,
    view: &LauncherView,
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
                ui.label(
                    RichText::new("Loading...")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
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
            let gap = theme::SPACE[1];
            let tile_width = ((ui.available_width() - gap) / 2.0).max(0.0);
            egui::ScrollArea::vertical()
                .max_height(212.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for row in view.apps.chunks(2) {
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

pub(super) fn install_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    install_enabled: bool,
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
                card_heading(ui, "Install APK", roles);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (text, color) = if view.busy.install {
                        ("Installing...", roles.primary)
                    } else if view.phase == LauncherPhase::Ready {
                        ("Session ready", roles.primary)
                    } else {
                        ("Session required", roles.on_surface_variant)
                    };
                    ui.label(
                        RichText::new(text)
                            .font(theme::font_label_md())
                            .color(color),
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
            text_field(
                ui,
                "install_apk_path",
                &mut view.install_path,
                "APK path",
                dark,
                roles,
            );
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

fn preflight_card(
    ui: &mut Ui,
    view: &LauncherView,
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
            ui.horizontal(|ui| {
                card_heading(ui, "Preflight", roles);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ActionButton::tonal("Recheck")
                        .height(32.0)
                        .padding_x(12.0)
                        .show(
                            ui,
                            !view.preflight_running && !view.busy.preflight,
                            dark,
                            roles,
                        )
                    {
                        intents.push(LauncherIntent::RecheckPreflight);
                    }
                });
            });
            ui.add_space(6.0);
            if view.preflight_running {
                ui.label(
                    RichText::new("Checking...")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            let Some(summary) = &view.preflight else {
                ui.label(
                    RichText::new("Not checked")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            };
            if !summary.available {
                ui.label(
                    RichText::new("Not available")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
                return;
            }
            for check in summary.checks.iter().take(3) {
                let (tag, color) = match check.level {
                    PreflightLevel::Pass => ("PASS", roles.primary),
                    PreflightLevel::Warn => ("WARN", roles.secondary),
                    PreflightLevel::Fail => ("FAIL", roles.error),
                };
                let line = format!("{tag} {}: {}", check.name, check.detail);
                ui.add(
                    egui::Label::new(RichText::new(line).font(theme::font_mono_sm()).color(color))
                        .truncate(),
                );
            }
            if summary.checks.len() > 3 {
                ui.label(
                    RichText::new(format!("+{} checks", summary.checks.len() - 3))
                        .font(theme::font_mono_sm())
                        .color(roles.on_surface_variant),
                );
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
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    let dark = view.dark;
    let (left_width, gap, right_width) = split_widths(ui, 0.58);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(left_width);
            phone_hero(ui, view, dark, roles, intents);
            ui.add_space(gap);
            phone_apps_card(ui, roles);
            ui.add_space(gap);
            phone_tools_card(ui, view, dark, roles, intents);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(right_width);
            adb_connection_card(ui, view, dark, roles);
            ui.add_space(gap);
            active_windows_card(ui, view, roles);
            ui.add_space(gap);
            install_card(ui, view, dark, roles, availability.install_apk, intents);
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
    ui_components::card(
        ui,
        roles.surface_container_high,
        theme::CORNER_HERO_SETUP,
        16,
        |ui| {
            ui.set_min_height(180.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                section_label(ui, "Phone mode", roles);
                ui_components::chip(
                    ui,
                    "AdbPhone",
                    roles.primary_container,
                    roles.on_primary_container,
                );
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
            ui.add_space(theme::SPACE[2]);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui_components::status_badge(
                    ui,
                    56.0,
                    roles.primary,
                    Some(Icon::Smartphone),
                    roles.on_primary,
                );
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(SetupReadiness::PairingPending.label())
                            .font(theme::font_headline_lg())
                            .color(roles.on_surface),
                    );
                    ui.horizontal_wrapped(|ui| {
                        let (adb_text, adb_color) =
                            tool_status(view.adb_status.as_ref(), ToolKind::Adb, roles);
                        ui.label(
                            RichText::new(adb_text)
                                .font(theme::font_label_md())
                                .color(adb_color),
                        );
                        ui.add_space(12.0);
                        let (scrcpy_text, scrcpy_color) =
                            tool_status(view.scrcpy_status.as_ref(), ToolKind::Scrcpy, roles);
                        ui.label(
                            RichText::new(scrcpy_text)
                                .font(theme::font_label_md())
                                .color(scrcpy_color),
                        );
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(170.0, 78.0),
                        egui::Layout::top_down(egui::Align::RIGHT),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new(view.active_windows.to_string())
                                    .font(theme::font_headline_lg())
                                    .color(roles.secondary),
                            );
                            ui.label(
                                RichText::new("Active windows")
                                    .font(theme::font_label_md())
                                    .color(roles.on_surface_variant),
                            );
                            ui.label(
                                RichText::new("1 audio/clipboard owner")
                                    .font(theme::font_label_md())
                                    .color(roles.on_surface_variant),
                            );
                        },
                    );
                });
            });
        },
    );
}

fn phone_apps_card(ui: &mut Ui, roles: &Roles) {
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                card_heading(ui, "Phone apps", roles);
                ui_components::chip(
                    ui,
                    "Apps pending",
                    roles.secondary_container,
                    roles.on_secondary_container,
                );
            });
            ui.add_space(theme::SPACE[2]);
            ui.label(
                RichText::new("Pairing pending")
                    .font(theme::font_title_md())
                    .color(roles.on_surface),
            );
            ui.add_space(theme::SPACE[1]);
            ui_components::divider(ui, roles);
            ui.add_space(theme::SPACE[1]);
            ui.label(
                RichText::new("APK install pending")
                    .font(theme::font_body_md())
                    .color(roles.on_surface_variant),
            );
        },
    );
}

fn adb_connection_card(ui: &mut Ui, view: &LauncherView, dark: bool, roles: &Roles) {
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
                    ui_components::tone_chip(
                        ui,
                        SetupReadiness::PairingPending.label(),
                        Tone::Primary,
                        roles,
                    );
                });
            });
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
                    view.adb_status.as_ref(),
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
                    view.scrcpy_status.as_ref(),
                    ToolKind::Scrcpy,
                    format!("scrcpy {}.{}", MIN_SCRCPY_VERSION.0, MIN_SCRCPY_VERSION.1),
                );
            });
            ui.add_space(theme::SPACE[2]);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let capabilities = backend::BackendCapabilities::for_kind(BackendKind::AdbPhone);
                if capabilities.max_concurrent_windows.is_none() {
                    ui_components::tone_chip(ui, "Windows unlimited", Tone::Neutral, roles);
                }
                if capabilities.manual_pin_shortcuts {
                    ui_components::tone_chip(ui, "Manual pins only", Tone::Neutral, roles);
                }
            });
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

fn active_windows_card(ui: &mut Ui, view: &LauncherView, roles: &Roles) {
    ui_components::card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.label(
                RichText::new("Active windows")
                    .font(theme::font_title_md())
                    .color(roles.on_surface),
            );
            ui.add_space(theme::SPACE[1]);
            if view.active_windows == 0 {
                ui.label(
                    RichText::new("No active windows")
                        .font(theme::font_body_md())
                        .color(roles.on_surface_variant),
                );
            } else {
                egui::Frame::NONE
                    .fill(roles.primary_container)
                    .corner_radius(theme::corner(theme::CORNER_MEDIUM))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{} windows", view.active_windows))
                                    .font(theme::font_title_md())
                                    .color(roles.on_primary_container),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("Audio owner")
                                            .font(theme::font_mono_sm())
                                            .color(roles.on_primary_container),
                                    );
                                },
                            );
                        });
                    });
            }
        },
    );
}
