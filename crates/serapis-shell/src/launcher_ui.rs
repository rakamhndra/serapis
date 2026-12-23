//! Material 3 Expressive landscape bento launcher. It renders state and returns intents to
//! `window.rs` without performing I/O.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, RichText, Sense, Ui};

use crate::backend::{self, AppItem, BackendCapabilities, BackendKind, SetupReadiness};
use crate::image_store::format_freed_bytes;
use crate::launcher::{
    ActionAvailability, LauncherBusy, LauncherPhase, PreflightSummary, action_availability,
};
use crate::launcher_settings::LauncherMode;
use crate::phone_tools::{MIN_ADB_VERSION, MIN_SCRCPY_VERSION, ToolKind, ToolStatus};
use crate::theme;

/// Every fixed visible launcher label, kept together for minimal-copy checks.
pub const UI_LABELS: &[&str] = &[
    "Home",
    "Settings",
    "Serapis",
    "Serapis Setup",
    "Session",
    "AOSP LocalVm",
    "My Phone AdbPhone",
    "AdbPhone",
    "Start Serapis",
    "Stop",
    "Refresh",
    "Stopped",
    "Booting",
    "Ready",
    "Error",
    "PID",
    "Profile",
    "Installed apps",
    "Refresh apps",
    "Start session",
    "Loading...",
    "No apps",
    "Launch",
    "Not loaded",
    "Not available",
    "Preflight",
    "Recheck",
    "Checking...",
    "Not checked",
    "Checks",
    "PASS",
    "WARN",
    "FAIL",
    "Image size",
    "Image needed",
    "No image",
    "Image check failed",
    "Audio",
    "Playback only",
    "APK",
    "APK path",
    "Install APK",
    "Session required",
    "Installing...",
    "Device mode",
    "Appearance",
    "Dark theme",
    "Light theme",
    "Show logs",
    "AOSP image",
    "Image",
    "Delete image",
    "Confirm delete",
    "Cancel",
    "Image ready",
    "Image downloaded",
    "Channel missing",
    "Channel invalid",
    "Partial delete",
    "Image deleted",
    "Delete failed",
    "Mode saved",
    "Mode save failed",
    "Setup complete",
    "Checking image...",
    "Stop session first",
    "Stop download first",
    "Diagnostics",
    "Collect Diagnostics",
    "Open Data Folder",
    "My Phone",
    "Phone mode active",
    "Phone apps",
    "Phone tools",
    "Phone setup",
    "Apps pending",
    "Pairing pending",
    "APK install pending",
    "Active windows",
    "Audio owner",
    "ADB",
    "scrcpy",
    "ADB ready",
    "ADB missing",
    "ADB outdated",
    "scrcpy ready",
    "scrcpy missing",
    "scrcpy outdated",
    "Tool check failed",
    "Refresh tools",
    "Minimum tools",
    "Windows unlimited",
    "Manual pins only",
    "ADB 37.0.4",
    "scrcpy 5.1",
    "Setup",
    "AOSP",
    "Local VM",
    "Recommended",
    "ADB/scrcpy pending",
    "Auto Start Menu",
    "ADB not required",
    "Select AOSP",
    "Select My Phone",
    "Continue ->",
    "Logs",
    "Show",
    "Hide",
    "Copy",
    "Clear",
    "No logs yet",
];

/// The two launcher navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LauncherTab {
    #[default]
    Home,
    Settings,
}

impl LauncherTab {
    /// Concise tab label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Settings => "Settings",
        }
    }
}

/// A user action requested by the launcher panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherIntent {
    Start,
    Stop,
    CollectDiagnostics,
    OpenDataFolder,
    RecheckPreflight,
    RefreshStatus,
    RefreshApps,
    InstallApk(PathBuf),
    LaunchApp(String),
    ToggleTheme,
    CopyLogs,
    ClearLogs,
    SetupContinue(LauncherMode),
    SetupCancel,
    SetMode(LauncherMode),
    DeleteImage,
    RefreshPhoneTools,
}

/// Everything the launcher panel draws, owned by the shell app.
#[derive(Debug, Clone)]
pub struct LauncherView {
    pub phase: LauncherPhase,
    pub pid: Option<u32>,
    pub profile: Option<String>,
    pub preflight: Option<PreflightSummary>,
    pub preflight_running: bool,
    pub apps: Vec<String>,
    pub apps_error: Option<String>,
    pub apps_loading: bool,
    pub install_path: String,
    pub busy: LauncherBusy,
    pub dark: bool,
    pub show_logs: bool,
    pub tab: LauncherTab,
    pub setup_active: bool,
    pub setup_choice: LauncherMode,
    pub mode: LauncherMode,
    pub image_bytes: u64,
    pub image_error: Option<String>,
    pub image_confirm: bool,
    pub adb_status: Option<ToolStatus>,
    pub scrcpy_status: Option<ToolStatus>,
    pub active_windows: usize,
    logs_generation: u64,
    logs_text: String,
    logs_rich: Option<Arc<RichText>>,
    logs_cached_dark: bool,
}

impl Default for LauncherView {
    fn default() -> Self {
        Self {
            phase: LauncherPhase::Stopped,
            pid: None,
            profile: None,
            preflight: None,
            preflight_running: false,
            apps: Vec::new(),
            apps_error: None,
            apps_loading: false,
            install_path: String::new(),
            busy: LauncherBusy::default(),
            dark: true,
            show_logs: false,
            tab: LauncherTab::Home,
            setup_active: false,
            setup_choice: LauncherMode::CustomAosp,
            mode: LauncherMode::CustomAosp,
            image_bytes: 0,
            image_error: None,
            image_confirm: false,
            adb_status: None,
            scrcpy_status: None,
            active_windows: 0,
            logs_generation: 0,
            logs_text: String::new(),
            logs_rich: None,
            logs_cached_dark: false,
        }
    }
}

/// Draw the top navigation bar content after the brand icon: pill tabs and theme toggle,
/// or the setup pill while the setup flow is open.
pub fn top_navigation(ui: &mut Ui, view: &mut LauncherView) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let mut intents = Vec::new();
    if view.setup_active {
        badge(
            ui,
            "Serapis Setup",
            roles.surface_container,
            roles.on_surface,
            roles,
        );
        return intents;
    }

    let frame = egui::Frame::NONE
        .fill(roles.surface_container)
        .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION))
        .inner_margin(egui::Margin::symmetric(4, 4));
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for tab in [LauncherTab::Home, LauncherTab::Settings] {
                let selected = view.tab == tab;
                let fill = if selected {
                    roles.primary
                } else {
                    roles.surface_container
                };
                let color = if selected {
                    roles.on_primary
                } else {
                    roles.on_surface_variant
                };
                let button = egui::Button::new(
                    RichText::new(tab.label())
                        .font(egui::FontId::new(14.0, theme::font_family_medium()))
                        .color(color),
                )
                .fill(fill)
                .stroke(egui::Stroke::NONE)
                .min_size(egui::vec2(84.0, 32.0))
                .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION));
                if ui.add(button).clicked() {
                    view.tab = tab;
                    view.image_confirm = false;
                }
            }
        });
    });
    ui.add_space(theme::SPACE[1]);
    let theme_label = if view.dark {
        "Light theme"
    } else {
        "Dark theme"
    };
    if surface_button(ui, true, theme_label, roles) {
        intents.push(LauncherIntent::ToggleTheme);
    }
    intents
}

/// Draw the launcher panel and return the requested actions without performing I/O.
pub fn show(ui: &mut Ui, view: &mut LauncherView, message: &str) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let availability = action_availability(view.phase, view.pid.is_some(), &view.busy);
    let mut intents = Vec::new();

    if view.setup_active {
        setup_view(ui, view, message, roles, &mut intents);
        return intents;
    }

    if !message.is_empty() {
        ui.label(RichText::new(message).color(roles.on_surface_variant));
        ui.add_space(theme::SPACE[2]);
    }

    match view.tab {
        LauncherTab::Home => {
            if view.mode == LauncherMode::MyPhone {
                phone_home_view(ui, view, roles, &mut intents);
            } else {
                aosp_home_view(ui, view, roles, availability, &mut intents);
            }
        }
        LauncherTab::Settings => {
            settings_view(ui, view, roles, availability, &mut intents);
        }
    }

    intents
}

fn split_widths(ui: &Ui, left_fraction: f32) -> (f32, f32, f32) {
    let gap = theme::SPACE[2];
    let total = ui.available_width();
    let usable = (total - gap).max(0.0);
    let left = (usable * left_fraction).floor();
    let right = (usable - left).max(0.0);
    (left, gap, right)
}

fn card(ui: &mut Ui, fill: egui::Color32, radius: u8, padding: i8, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(fill)
        .corner_radius(theme::corner(radius))
        .inner_margin(egui::Margin::same(padding))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn badge(
    ui: &mut Ui,
    label: &str,
    fill: egui::Color32,
    color: egui::Color32,
    _unused: &theme::Roles,
) {
    egui::Frame::NONE
        .fill(fill)
        .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION))
        .inner_margin(egui::Margin::symmetric(12, 4))
        .show(ui, |ui| {
            ui.label(
                RichText::new(label)
                    .font(egui::FontId::new(12.0, theme::font_family_medium()))
                    .color(color),
            );
        });
}

fn section_title(ui: &mut Ui, label: &str, roles: &theme::Roles) {
    ui.label(
        RichText::new(label)
            .font(egui::FontId::new(16.0, theme::font_family_medium()))
            .color(roles.on_surface_variant),
    );
}

fn scalloped_badge(ui: &mut Ui, fill: egui::Color32, mark: egui::Color32) {
    let size = 48.0_f32;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), Sense::hover());
    let center = rect.center();
    theme::paint_scalloped_badge(ui.painter(), center, size * 0.5, fill);
    ui.painter().circle_filled(center, 5.0, mark);
}

fn pill_button(
    ui: &mut Ui,
    enabled: bool,
    label: &str,
    roles: &theme::Roles,
    _unused: &theme::Roles,
) -> bool {
    let fill = if enabled {
        roles.primary
    } else {
        roles.surface_container_highest
    };
    let color = if enabled {
        roles.on_primary
    } else {
        roles.on_surface_variant
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(label)
                .font(egui::FontId::new(14.0, theme::font_family_bold()))
                .color(color),
        )
        .fill(fill)
        .stroke(egui::Stroke::NONE)
        .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION)),
    )
    .clicked()
}

fn tonal_button(ui: &mut Ui, enabled: bool, label: &str, roles: &theme::Roles) -> bool {
    let fill = if enabled {
        roles.surface_container_high
    } else {
        roles.surface_container_low
    };
    let color = if enabled {
        roles.on_surface
    } else {
        roles.on_surface_variant
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(label)
                .font(egui::FontId::new(14.0, theme::font_family_medium()))
                .color(color),
        )
        .fill(fill)
        .stroke(egui::Stroke::NONE)
        .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION)),
    )
    .clicked()
}

fn hero_tonal_button(ui: &mut Ui, enabled: bool, label: &str, roles: &theme::Roles) -> bool {
    let fill = if enabled {
        roles.surface_container
    } else {
        roles.surface_container_low
    };
    let color = if enabled {
        roles.on_surface
    } else {
        roles.on_surface_variant
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(label)
                .font(egui::FontId::new(14.0, theme::font_family_medium()))
                .color(color),
        )
        .fill(fill)
        .stroke(egui::Stroke::NONE)
        .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION)),
    )
    .clicked()
}

fn surface_button(ui: &mut Ui, enabled: bool, label: &str, roles: &theme::Roles) -> bool {
    let fill = if enabled {
        roles.surface_container
    } else {
        roles.surface_container_low
    };
    let color = if enabled {
        roles.on_surface
    } else {
        roles.on_surface_variant
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(label)
                .font(egui::FontId::new(14.0, theme::font_family_medium()))
                .color(color),
        )
        .fill(fill)
        .stroke(egui::Stroke::NONE)
        .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION)),
    )
    .clicked()
}

fn danger_button(ui: &mut Ui, label: &str, roles: &theme::Roles) -> bool {
    ui.add(
        egui::Button::new(RichText::new(label).strong().color(roles.on_error))
            .fill(roles.error)
            .stroke(egui::Stroke::NONE)
            .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION)),
    )
    .clicked()
}

fn switch_row(ui: &mut Ui, label: &str, value: &mut bool, roles: &theme::Roles) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(roles.on_surface));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let size = egui::vec2(52.0, 32.0);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            if response.clicked() {
                *value = !*value;
                changed = true;
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *value, label)
            });
            if response.has_focus() {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    theme::corner(theme::CORNER_PRIMARY_ACTION),
                    egui::Stroke::new(2.0_f32, roles.primary),
                    egui::StrokeKind::Outside,
                );
            }
            let track = if *value {
                roles.primary
            } else {
                roles.surface_container_highest
            };
            let knob = if *value {
                roles.on_primary
            } else {
                roles.outline
            };
            ui.painter()
                .rect_filled(rect, theme::corner(theme::CORNER_PRIMARY_ACTION), track);
            let knob_radius = rect.height() * 0.375;
            let knob_x = if *value {
                rect.right() - rect.height() * 0.5
            } else {
                rect.left() + rect.height() * 0.5
            };
            ui.painter()
                .circle_filled(egui::pos2(knob_x, rect.center().y), knob_radius, knob);
        });
    });
    changed
}

fn aosp_home_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    let (left_width, gap, right_width) = split_widths(ui, 0.58);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(left_width);
            aosp_hero(ui, view, roles, availability, intents);
            ui.add_space(theme::SPACE[2]);
            apps_card(
                ui,
                view,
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
            ui.add_space(theme::SPACE[2]);
            install_card(ui, view, roles, availability.install_apk, intents);
        });
    });
}

fn aosp_hero(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    card(
        ui,
        roles.surface_container_high,
        theme::CORNER_HERO_SETUP,
        24,
        |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "Session", roles);
                badge(
                    ui,
                    BackendKind::LocalVm.label(),
                    roles.primary_container,
                    roles.on_primary_container,
                    roles,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if hero_tonal_button(ui, true, "Refresh", roles) {
                        intents.push(LauncherIntent::RefreshStatus);
                    }
                });
            });
            ui.add_space(theme::SPACE[2]);
            let phase_color = match view.phase {
                LauncherPhase::Error => roles.error,
                LauncherPhase::Ready => roles.primary,
                LauncherPhase::Stopped | LauncherPhase::Booting => roles.on_surface,
            };
            ui.horizontal(|ui| {
                scalloped_badge(ui, roles.primary, roles.on_primary);
                ui.add_space(theme::SPACE[2]);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(view.phase.label())
                            .font(egui::FontId::new(32.0, theme::font_family_bold()))
                            .color(phase_color),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if let Some(pid) = view.pid {
                            ui.label(
                                RichText::new(format!("PID {pid}")).color(roles.on_surface_variant),
                            );
                        }
                        if let Some(profile) = &view.profile {
                            ui.label(
                                RichText::new(format!("Profile {profile}"))
                                    .color(roles.on_surface_variant),
                            );
                        }
                    });
                });
            });
            ui.add_space(theme::SPACE[3]);
            let frame = egui::Frame::NONE
                .fill(roles.surface_container)
                .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION))
                .inner_margin(egui::Margin::same(4));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if pill_button(ui, availability.start, "Start Serapis", roles, roles) {
                        intents.push(LauncherIntent::Start);
                    }
                    if pill_button(ui, availability.stop, "Stop", roles, roles) {
                        intents.push(LauncherIntent::Stop);
                    }
                });
            });
        },
    );
}

fn metric_tile(
    ui: &mut Ui,
    label: &str,
    value: &str,
    roles: &theme::Roles,
    add: impl FnOnce(&mut Ui),
) {
    card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        12,
        |ui| {
            ui.set_min_height(104.0);
            ui.label(
                RichText::new(label)
                    .font(egui::FontId::new(12.0, theme::font_family_medium()))
                    .color(roles.on_surface_variant),
            );
            ui.label(
                RichText::new(value)
                    .font(egui::FontId::new(20.0, theme::font_family_bold()))
                    .color(roles.on_surface),
            );
            add(ui);
        },
    );
}

fn aosp_metrics(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let gap = theme::SPACE[2];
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
    let preflight_value = if view.preflight_running {
        "Checking...".to_owned()
    } else {
        match &view.preflight {
            None => "Not checked".to_owned(),
            Some(summary) if !summary.available => "Not available".to_owned(),
            Some(summary) => format!(
                "{} PASS, {} WARN, {} FAIL",
                summary.passed, summary.warnings, summary.failed
            ),
        }
    };
    let image_value = if view.image_error.is_some() {
        "Image check failed".to_owned()
    } else if view.image_bytes == 0 {
        "No image".to_owned()
    } else {
        format_freed_bytes(view.image_bytes)
    };

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(tile_width);
            metric_tile(ui, "Installed apps", &apps_value, roles, |_ui| {});
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(tile_width);
            metric_tile(ui, "Preflight", &preflight_value, roles, |ui| {
                if tonal_button(ui, !view.preflight_running, "Recheck", roles) {
                    intents.push(LauncherIntent::RecheckPreflight);
                }
            });
        });
    });
    ui.add_space(gap);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(tile_width);
            metric_tile(ui, "Image size", &image_value, roles, |_ui| {});
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(tile_width);
            metric_tile(ui, "Audio", "Playback only", roles, |_ui| {});
        });
    });
}

fn apps_card(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    list_enabled: bool,
    launch_enabled: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "Installed apps", roles);
                if view.phase == LauncherPhase::Ready && !view.apps.is_empty() {
                    badge(
                        ui,
                        &format!("{} apps", view.apps.len()),
                        roles.primary_container,
                        roles.on_primary_container,
                        roles,
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if tonal_button(ui, list_enabled, "Refresh apps", roles) {
                        intents.push(LauncherIntent::RefreshApps);
                    }
                });
            });
            ui.add_space(theme::SPACE[2]);
            if view.phase != LauncherPhase::Ready {
                ui.label(RichText::new("Start session").color(roles.on_surface_variant));
                return;
            }
            if view.apps_loading {
                ui.label(RichText::new("Loading...").color(roles.on_surface_variant));
                return;
            }
            if let Some(error) = &view.apps_error {
                ui.colored_label(roles.error, error);
                return;
            }
            if view.apps.is_empty() {
                ui.label(RichText::new("No apps").color(roles.on_surface_variant));
                return;
            }
            let gap = theme::SPACE[2];
            let tile_width = ((ui.available_width() - gap) / 2.0).max(0.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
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
                                    let item = AppItem::local_vm(package);
                                    card(
                                        ui,
                                        roles.surface_container_high,
                                        theme::CORNER_LARGE,
                                        12,
                                        |ui| {
                                            ui.set_min_height(34.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&item.label)
                                                        .color(roles.on_surface),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        if pill_button(
                                                            ui,
                                                            launch_enabled,
                                                            "Launch",
                                                            roles,
                                                            roles,
                                                        ) {
                                                            intents.push(
                                                                LauncherIntent::LaunchApp(
                                                                    item.package.clone(),
                                                                ),
                                                            );
                                                        }
                                                    },
                                                );
                                            });
                                        },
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

fn install_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    install_enabled: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            section_title(ui, "Install APK", roles);
            ui.add_space(theme::SPACE[1]);
            ui.add(
                egui::TextEdit::singleline(&mut view.install_path)
                    .hint_text("APK path")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(theme::SPACE[2]);
            let can_install = install_enabled && !view.install_path.trim().is_empty();
            if pill_button(ui, can_install, "Install APK", roles, roles) {
                intents.push(LauncherIntent::InstallApk(PathBuf::from(
                    view.install_path.trim(),
                )));
            }
            if view.phase != LauncherPhase::Ready {
                ui.label(RichText::new("Session required").color(roles.on_surface_variant));
            } else if view.busy.install {
                ui.label(RichText::new("Installing...").color(roles.on_surface_variant));
            }
        },
    );
}

fn tool_status_color(status: &ToolStatus, roles: &theme::Roles) -> egui::Color32 {
    match status {
        ToolStatus::Ready { .. } => roles.primary,
        ToolStatus::TooOld { .. } => roles.secondary,
        ToolStatus::Missing | ToolStatus::Failed => roles.error,
    }
}

fn phone_home_view(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let (left_width, gap, right_width) = split_widths(ui, 0.58);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(left_width);
            phone_hero(ui, view, roles, intents);
            ui.add_space(theme::SPACE[2]);
            phone_apps_card(ui, roles);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(right_width);
            phone_setup_card(ui, view, roles);
            ui.add_space(theme::SPACE[2]);
            phone_requirements_card(ui, roles);
        });
    });
}

fn phone_hero(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(
        ui,
        roles.surface_container_high,
        theme::CORNER_HERO_SETUP,
        24,
        |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "My Phone", roles);
                badge(
                    ui,
                    "AdbPhone",
                    roles.primary_container,
                    roles.on_primary_container,
                    roles,
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if hero_tonal_button(ui, true, "Refresh tools", roles) {
                        intents.push(LauncherIntent::RefreshPhoneTools);
                    }
                });
            });
            ui.add_space(theme::SPACE[2]);
            ui.horizontal(|ui| {
                scalloped_badge(ui, roles.primary, roles.on_primary);
                ui.add_space(theme::SPACE[2]);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(SetupReadiness::PairingPending.label())
                            .font(egui::FontId::new(32.0, theme::font_family_bold()))
                            .color(roles.on_surface),
                    );
                    ui.horizontal_wrapped(|ui| {
                        match &view.adb_status {
                            Some(status) => {
                                ui.label(
                                    RichText::new(status.label(ToolKind::Adb))
                                        .color(tool_status_color(status, roles)),
                                );
                            }
                            None => {
                                ui.label(
                                    RichText::new("Checking...").color(roles.on_surface_variant),
                                );
                            }
                        }
                        match &view.scrcpy_status {
                            Some(status) => {
                                ui.add_space(theme::SPACE[2]);
                                ui.label(
                                    RichText::new(status.label(ToolKind::Scrcpy))
                                        .color(tool_status_color(status, roles)),
                                );
                            }
                            None => {
                                ui.add_space(theme::SPACE[2]);
                                ui.label(
                                    RichText::new("Checking...").color(roles.on_surface_variant),
                                );
                            }
                        }
                    });
                });
            });
            ui.add_space(theme::SPACE[3]);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Active windows").color(roles.on_surface_variant));
                ui.add_space(theme::SPACE[0]);
                ui.label(
                    RichText::new(view.active_windows.to_string())
                        .font(egui::FontId::new(16.0, theme::font_family_bold()))
                        .color(roles.on_surface),
                );
                ui.add_space(theme::SPACE[3]);
                ui.label(RichText::new("Audio owner").color(roles.on_surface_variant));
                ui.add_space(theme::SPACE[0]);
                ui.label(
                    RichText::new(backend::AUDIO_CLIPBOARD_OWNERS.to_string())
                        .font(egui::FontId::new(16.0, theme::font_family_bold()))
                        .color(roles.on_surface),
                );
            });
        },
    );
}

fn phone_apps_card(ui: &mut Ui, roles: &theme::Roles) {
    card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "Phone apps", roles);
                badge(
                    ui,
                    "Apps pending",
                    roles.primary_container,
                    roles.on_primary_container,
                    roles,
                );
            });
            ui.add_space(theme::SPACE[2]);
            ui.label(RichText::new("Pairing pending").color(roles.on_surface_variant));
            ui.label(RichText::new("APK install pending").color(roles.on_surface_variant));
        },
    );
}

fn phone_setup_card(ui: &mut Ui, view: &LauncherView, roles: &theme::Roles) {
    card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            ui.horizontal(|ui| {
                section_title(ui, "Phone setup", roles);
                badge(
                    ui,
                    "Setup",
                    roles.surface_container_high,
                    roles.on_surface,
                    roles,
                );
            });
            ui.add_space(theme::SPACE[2]);
            tool_status_row(ui, "ADB", ToolKind::Adb, view.adb_status.as_ref(), roles);
            tool_status_row(
                ui,
                "scrcpy",
                ToolKind::Scrcpy,
                view.scrcpy_status.as_ref(),
                roles,
            );
            ui.add_space(theme::SPACE[1]);
            ui.label(RichText::new("Pairing pending").color(roles.on_surface_variant));
            ui.label(RichText::new("Apps pending").color(roles.on_surface_variant));
        },
    );
}

fn tool_status_row(
    ui: &mut Ui,
    name: &str,
    kind: ToolKind,
    status: Option<&ToolStatus>,
    roles: &theme::Roles,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).color(roles.on_surface));
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| match status {
                Some(status) => {
                    ui.label(
                        RichText::new(status.label(kind)).color(tool_status_color(status, roles)),
                    );
                }
                None => {
                    ui.label(RichText::new("Checking...").color(roles.on_surface_variant));
                }
            },
        );
    });
}

fn phone_requirements_card(ui: &mut Ui, roles: &theme::Roles) {
    let capabilities = BackendCapabilities::for_kind(BackendKind::AdbPhone);
    card(
        ui,
        roles.surface_container,
        theme::CORNER_LARGE_INCREASED,
        16,
        |ui| {
            section_title(ui, "Minimum tools", roles);
            ui.add_space(theme::SPACE[2]);
            let adb = format!(
                "ADB {}.{}.{}",
                MIN_ADB_VERSION.0, MIN_ADB_VERSION.1, MIN_ADB_VERSION.2
            );
            let scrcpy = format!("scrcpy {}.{}", MIN_SCRCPY_VERSION.0, MIN_SCRCPY_VERSION.1);
            for label in [adb, scrcpy] {
                egui::Frame::NONE
                    .fill(roles.surface_container_high)
                    .corner_radius(theme::corner(theme::CORNER_MEDIUM))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(label).color(roles.on_surface));
                    });
                ui.add_space(theme::SPACE[1]);
            }
            if capabilities.max_concurrent_windows.is_none() {
                ui.label(RichText::new("Windows unlimited").color(roles.on_surface_variant));
            }
            if capabilities.manual_pin_shortcuts {
                ui.label(RichText::new("Manual pins only").color(roles.on_surface_variant));
            }
        },
    );
}

fn settings_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    let (left_width, gap, right_width) = split_widths(ui, 0.58);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(left_width);
            device_mode_card(ui, view, roles, intents);
            ui.add_space(theme::SPACE[2]);
            aosp_image_card(ui, view, roles, intents);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(right_width);
            appearance_card(ui, view, roles, intents);
            ui.add_space(theme::SPACE[2]);
            diagnostics_card(ui, availability, roles, intents);
        });
    });
}

fn device_mode_card(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(
        ui,
        roles.surface_container_high,
        theme::CORNER_HERO_SETUP,
        20,
        |ui| {
            ui.set_min_height(158.0);
            ui.horizontal(|ui| {
                section_title(ui, "Device mode", roles);
                badge(
                    ui,
                    BackendKind::from_mode(view.mode).label(),
                    roles.primary_container,
                    roles.on_primary_container,
                    roles,
                );
            });
            ui.add_space(theme::SPACE[2]);
            let frame = egui::Frame::NONE
                .fill(roles.surface_container)
                .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION))
                .inner_margin(egui::Margin::same(4));
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let width = ((ui.available_width() - 4.0) / 2.0).max(0.0);
                    for kind in BackendKind::ALL {
                        let selected = BackendKind::from_mode(view.mode) == kind;
                        let fill = if selected {
                            roles.primary
                        } else {
                            roles.surface_container
                        };
                        let color = if selected {
                            roles.on_primary
                        } else {
                            roles.on_surface_variant
                        };
                        let button = egui::Button::new(
                            RichText::new(kind.label())
                                .font(egui::FontId::new(14.0, theme::font_family_medium()))
                                .color(color),
                        )
                        .fill(fill)
                        .stroke(egui::Stroke::NONE)
                        .min_size(egui::vec2(width, 44.0))
                        .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION));
                        if ui.add(button).clicked() && !selected {
                            intents.push(LauncherIntent::SetMode(kind.mode()));
                        }
                    }
                });
            });
            ui.add_space(theme::SPACE[2]);
            let kind = BackendKind::from_mode(view.mode);
            let readiness = backend::readiness(kind, view.image_bytes > 0);
            ui.label(RichText::new(readiness.label()).color(roles.on_surface_variant));
        },
    );
}

fn aosp_image_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(
        ui,
        roles.surface_container,
        theme::CORNER_HERO_SETUP,
        20,
        |ui| {
            ui.set_min_height(148.0);
            section_title(ui, "AOSP image", roles);
            ui.add_space(theme::SPACE[2]);
            if view.image_error.is_some() {
                ui.label(RichText::new("Image check failed").color(roles.error));
            } else if view.image_bytes == 0 {
                ui.label(RichText::new("No image").color(roles.on_surface_variant));
            } else {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Image size").color(roles.on_surface_variant));
                    ui.label(
                        RichText::new(format_freed_bytes(view.image_bytes))
                            .font(egui::FontId::new(20.0, theme::font_family_bold()))
                            .color(roles.on_surface),
                    );
                });
            }
            ui.add_space(theme::SPACE[2]);
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 16.0), Sense::hover());
            ui.painter().rect_filled(
                rect,
                theme::corner(theme::CORNER_SMALL),
                roles.surface_container_highest,
            );
            if view.image_bytes > 0 {
                let inner = rect.shrink2(egui::vec2(0.0, 4.0));
                ui.painter().rect_filled(
                    inner,
                    theme::corner(theme::CORNER_EXTRA_SMALL),
                    roles.secondary,
                );
            }
            let has_image_action = view.image_error.is_some() || view.image_bytes > 0;
            if !has_image_action {
                return;
            }
            ui.add_space(theme::SPACE[3]);
            if view.image_confirm {
                ui.horizontal_wrapped(|ui| {
                    if danger_button(ui, "Confirm delete", roles) {
                        intents.push(LauncherIntent::DeleteImage);
                    }
                    if tonal_button(ui, true, "Cancel", roles) {
                        view.image_confirm = false;
                    }
                });
            } else if tonal_button(ui, true, "Delete image", roles) {
                view.image_confirm = true;
            }
        },
    );
}

fn appearance_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(
        ui,
        roles.surface_container,
        theme::CORNER_HERO_SETUP,
        20,
        |ui| {
            ui.set_min_height(158.0);
            section_title(ui, "Appearance", roles);
            ui.add_space(theme::SPACE[2]);
            let mut dark = view.dark;
            if switch_row(ui, "Dark theme", &mut dark, roles) && dark != view.dark {
                intents.push(LauncherIntent::ToggleTheme);
            }
            ui.add_space(theme::SPACE[2]);
            let _ = switch_row(ui, "Show logs", &mut view.show_logs, roles);
        },
    );
}

fn diagnostics_card(
    ui: &mut Ui,
    availability: ActionAvailability,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(
        ui,
        roles.surface_container,
        theme::CORNER_HERO_SETUP,
        20,
        |ui| {
            ui.set_min_height(148.0);
            section_title(ui, "Diagnostics", roles);
            ui.add_space(theme::SPACE[2]);
            ui.horizontal_wrapped(|ui| {
                if pill_button(
                    ui,
                    availability.collect_diagnostics,
                    "Collect Diagnostics",
                    roles,
                    roles,
                ) {
                    intents.push(LauncherIntent::CollectDiagnostics);
                }
                if tonal_button(ui, availability.open_data_folder, "Open Data Folder", roles) {
                    intents.push(LauncherIntent::OpenDataFolder);
                }
            });
        },
    );
}

fn setup_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    message: &str,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let (left_width, gap, right_width) = split_widths(ui, 0.58);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.vertical(|ui| {
            ui.set_width(left_width);
            setup_aosp_card(ui, view, roles);
        });
        ui.add_space(gap);
        ui.vertical(|ui| {
            ui.set_width(right_width);
            setup_phone_card(ui, view, roles);
        });
    });
    ui.add_space(theme::SPACE[3]);
    let frame = egui::Frame::NONE
        .fill(roles.surface_container)
        .corner_radius(theme::corner(theme::CORNER_LARGE_INCREASED))
        .inner_margin(egui::Margin::symmetric(16, 12));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            if !message.is_empty() {
                ui.label(RichText::new(message).color(roles.on_surface_variant));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill_button(ui, true, "Continue ->", roles, roles) {
                    intents.push(LauncherIntent::SetupContinue(view.setup_choice));
                }
                if tonal_button(ui, true, "Cancel", roles) {
                    intents.push(LauncherIntent::SetupCancel);
                }
            });
        });
    });
}

fn setup_aosp_card(ui: &mut Ui, view: &mut LauncherView, roles: &theme::Roles) {
    let selected = view.setup_choice == LauncherMode::CustomAosp;
    let mut frame = egui::Frame::NONE
        .fill(roles.surface_container_high)
        .corner_radius(theme::corner(theme::CORNER_HERO_SETUP))
        .inner_margin(egui::Margin::same(24));
    if selected {
        frame = frame.stroke(egui::Stroke::new(2.0_f32, roles.primary));
    }
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(200.0);
        ui.horizontal(|ui| {
            scalloped_badge(ui, roles.primary, roles.on_primary);
            ui.add_space(theme::SPACE[2]);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("AOSP")
                        .font(egui::FontId::new(32.0, theme::font_family_bold()))
                        .color(roles.on_surface),
                );
                ui.label(RichText::new("Local VM").color(roles.on_surface_variant));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                badge(
                    ui,
                    "Recommended",
                    roles.surface_container_highest,
                    roles.on_surface,
                    roles,
                );
            });
        });
        ui.add_space(theme::SPACE[3]);
        let capabilities = BackendCapabilities::for_kind(BackendKind::LocalVm);
        let shortcut_label = if capabilities.auto_start_menu_shortcuts {
            "Auto Start Menu"
        } else {
            "Manual pins only"
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let width = ((ui.available_width() - theme::SPACE[1]) / 2.0).max(0.0);
            for (index, label) in [shortcut_label, "ADB not required"].into_iter().enumerate() {
                if index > 0 {
                    ui.add_space(theme::SPACE[1]);
                }
                ui.vertical(|ui| {
                    ui.set_width(width);
                    egui::Frame::NONE
                        .fill(roles.surface_container)
                        .corner_radius(theme::corner(theme::CORNER_MEDIUM))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(label).color(roles.on_surface));
                        });
                });
            }
        });
        ui.add_space(theme::SPACE[3]);
        ui.radio_value(
            &mut view.setup_choice,
            LauncherMode::CustomAosp,
            "Select AOSP",
        );
    });
}

fn setup_phone_card(ui: &mut Ui, view: &mut LauncherView, roles: &theme::Roles) {
    let selected = view.setup_choice == LauncherMode::MyPhone;
    let mut frame = egui::Frame::NONE
        .fill(roles.surface_container)
        .corner_radius(theme::corner(theme::CORNER_LARGE))
        .inner_margin(egui::Margin::same(20));
    if selected {
        frame = frame.stroke(egui::Stroke::new(2.0_f32, roles.primary));
    }
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(200.0);
        ui.horizontal(|ui| {
            scalloped_badge(ui, roles.primary_container, roles.on_primary_container);
            ui.add_space(theme::SPACE[2]);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("My Phone")
                        .font(egui::FontId::new(24.0, theme::font_family_bold()))
                        .color(roles.on_surface),
                );
                ui.label(RichText::new("ADB/scrcpy pending").color(roles.on_surface_variant));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                badge(
                    ui,
                    "AdbPhone",
                    roles.surface_container_high,
                    roles.on_surface,
                    roles,
                );
            });
        });
        ui.add_space(theme::SPACE[3]);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let width = ((ui.available_width() - theme::SPACE[1]) / 2.0).max(0.0);
            for (index, label) in ["ADB 37.0.4", "scrcpy 5.1"].into_iter().enumerate() {
                if index > 0 {
                    ui.add_space(theme::SPACE[1]);
                }
                ui.vertical(|ui| {
                    ui.set_width(width);
                    egui::Frame::NONE
                        .fill(roles.surface_container_high)
                        .corner_radius(theme::corner(theme::CORNER_MEDIUM))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(label).color(roles.on_surface));
                        });
                });
            }
        });
        ui.add_space(theme::SPACE[3]);
        ui.radio_value(
            &mut view.setup_choice,
            LauncherMode::MyPhone,
            "Select My Phone",
        );
    });
}

/// Draw the compact bottom Logs dock bar and, only when expanded, Copy/Clear and the log text.
pub fn logs_dock(ui: &mut Ui, view: &mut LauncherView) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let mut intents = Vec::new();
    if view.show_logs {
        if let Some((generation, text)) =
            crate::log_buffer::snapshot_if_changed(view.logs_generation)
        {
            view.logs_generation = generation;
            view.logs_text = text;
            view.logs_rich = None;
        }
        if view.logs_cached_dark != view.dark {
            view.logs_cached_dark = view.dark;
            view.logs_rich = None;
        }
    }
    let has_logs = !view.logs_text.is_empty();
    let expanded = view.show_logs;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Logs")
                .font(egui::FontId::new(14.0, theme::font_family_bold()))
                .color(roles.on_surface),
        );
        if expanded {
            if tonal_button(ui, has_logs, "Copy", roles) {
                intents.push(LauncherIntent::CopyLogs);
            }
            if tonal_button(ui, has_logs, "Clear", roles) {
                intents.push(LauncherIntent::ClearLogs);
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if expanded { "Hide" } else { "Show" };
            if tonal_button(ui, true, label, roles) {
                view.show_logs = !view.show_logs;
            }
        });
    });
    if !expanded {
        return intents;
    }
    if !has_logs {
        ui.label(RichText::new("No logs yet").color(roles.on_surface_variant));
        return intents;
    }
    if view.logs_rich.is_none() {
        view.logs_rich = Some(Arc::new(
            RichText::new(view.logs_text.clone())
                .monospace()
                .color(roles.on_surface),
        ));
    }
    if let Some(logs) = view.logs_rich.clone() {
        egui::Frame::NONE
            .fill(roles.surface_container_lowest)
            .corner_radius(theme::corner(theme::CORNER_INPUT))
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(logs).selectable(true).wrap());
                    });
            });
    }
    intents
}
