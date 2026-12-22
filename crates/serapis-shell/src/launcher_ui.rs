//! Material 3 Expressive launcher panel. It renders state and returns intents to `window.rs`.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, RichText, Ui};

use crate::image_store::format_freed_bytes;
use crate::launcher::{
    ActionAvailability, LauncherBusy, LauncherPhase, PreflightLevel, PreflightSummary,
    action_availability,
};
use crate::launcher_settings::DeviceMode;
use crate::phone_tools::{ToolKind, ToolStatus};
use crate::theme;

/// Every fixed visible launcher label, kept together for minimal-copy checks.
pub const UI_LABELS: &[&str] = &[
    "Home",
    "Settings",
    "Serapis Setup",
    "Session",
    "Refresh",
    "Start Serapis",
    "Stop",
    "PID",
    "Profile",
    "APK",
    "APK path",
    "Install APK",
    "Session required",
    "Installing...",
    "Installed apps",
    "Refresh apps",
    "Start session",
    "Loading...",
    "No apps",
    "Launch",
    "Preflight",
    "Recheck",
    "Checking...",
    "Not checked",
    "Checks",
    "PASS",
    "WARN",
    "FAIL",
    "Appearance",
    "Dark theme",
    "Light theme",
    "Show logs",
    "Actions",
    "Collect Diagnostics",
    "Open Data Folder",
    "Mode",
    "Custom AOSP",
    "My Phone",
    "Local VM",
    "ADB/scrcpy pending",
    "Select Custom AOSP",
    "Select My Phone",
    "Continue",
    "Phone mode active",
    "ADB setup pending",
    "ADB ready",
    "ADB missing",
    "ADB outdated",
    "scrcpy ready",
    "scrcpy missing",
    "scrcpy outdated",
    "Tool check failed",
    "Refresh tools",
    "Image",
    "No image",
    "Delete image",
    "Confirm delete",
    "Cancel",
    "Image ready",
    "Image downloaded",
    "Channel missing",
    "Channel invalid",
    "Image check failed",
    "Partial delete",
    "Image deleted",
    "Delete failed",
    "Mode saved",
    "Mode save failed",
    "Setup complete",
    "Checking image...",
    "Stop session first",
    "Stop download first",
    "Logs",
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
    SetupContinue(DeviceMode),
    SetupCancel,
    SetMode(DeviceMode),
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
    pub setup_choice: DeviceMode,
    pub mode: DeviceMode,
    pub image_bytes: u64,
    pub image_error: Option<String>,
    pub image_confirm: bool,
    pub adb_status: Option<ToolStatus>,
    pub scrcpy_status: Option<ToolStatus>,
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
            dark: false,
            show_logs: false,
            tab: LauncherTab::Home,
            setup_active: false,
            setup_choice: DeviceMode::CustomAosp,
            mode: DeviceMode::CustomAosp,
            image_bytes: 0,
            image_error: None,
            image_confirm: false,
            adb_status: None,
            scrcpy_status: None,
            logs_generation: 0,
            logs_text: String::new(),
            logs_rich: None,
            logs_cached_dark: false,
        }
    }
}

/// Draw the launcher panel and return the requested actions without performing I/O.
pub fn show(ui: &mut Ui, view: &mut LauncherView, message: &str) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let availability = action_availability(view.phase, view.pid.is_some(), &view.busy);
    let mut intents = Vec::new();

    if view.setup_active {
        if !message.is_empty() {
            ui.add_space(theme::SPACE[2]);
            ui.label(RichText::new(message).color(roles.on_surface_variant));
        }
        ui.add_space(theme::SPACE[3]);
        setup_view(ui, view, roles, &mut intents);
        return intents;
    }

    navigation(ui, view, roles);

    if !message.is_empty() {
        ui.add_space(theme::SPACE[2]);
        ui.label(RichText::new(message).color(roles.on_surface_variant));
    }

    ui.add_space(theme::SPACE[4]);
    match view.tab {
        LauncherTab::Home => {
            home_view(ui, view, roles, availability, &mut intents);
        }
        LauncherTab::Settings => {
            settings_view(ui, view, roles, availability, &mut intents);
        }
    }

    intents
}

fn setup_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    mode_card(
        ui,
        view,
        roles,
        DeviceMode::CustomAosp,
        "Custom AOSP",
        "Local VM",
        true,
    );
    ui.add_space(theme::SPACE[3]);
    mode_card(
        ui,
        view,
        roles,
        DeviceMode::MyPhone,
        "My Phone",
        "ADB/scrcpy pending",
        false,
    );
    ui.add_space(theme::SPACE[4]);
    ui.horizontal_wrapped(|ui| {
        if pill_button(ui, true, "Continue", roles.primary, roles.on_primary, roles) {
            intents.push(LauncherIntent::SetupContinue(view.setup_choice));
        }
        if tonal_button(ui, true, "Cancel", roles) {
            intents.push(LauncherIntent::SetupCancel);
        }
    });
}

fn mode_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    mode: DeviceMode,
    title: &str,
    subtitle: &str,
    hero: bool,
) {
    let selected = view.setup_choice == mode;
    let fill = if selected {
        roles.primary_container
    } else if hero {
        roles.surface_container_high
    } else {
        roles.surface_container
    };
    let title_color = if selected {
        roles.on_primary_container
    } else {
        roles.on_surface
    };
    let subtitle_color = if selected {
        roles.on_primary_container
    } else {
        roles.on_surface_variant
    };
    let mut frame = egui::Frame::NONE
        .fill(fill)
        .corner_radius(theme::corner(if hero {
            theme::CORNER_HERO_SETUP
        } else {
            theme::CORNER_SECONDARY_CARD
        }))
        .inner_margin(egui::Margin::same(if hero {
            theme::SPACE[4] as i8
        } else {
            theme::SPACE[3] as i8
        }));
    if selected {
        frame = frame.stroke(egui::Stroke::new(2.0_f32, roles.primary));
    }
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(if hero { 88.0 } else { 56.0 });
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(title)
                        .font(egui::FontId::new(
                            if hero { 28.0 } else { 20.0 },
                            theme::font_family_bold(),
                        ))
                        .color(title_color),
                );
                ui.label(RichText::new(subtitle).color(subtitle_color));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let select_label = match mode {
                    DeviceMode::CustomAosp => "Select Custom AOSP",
                    DeviceMode::MyPhone => "Select My Phone",
                };
                ui.radio_value(&mut view.setup_choice, mode, select_label);
            });
        });
    });
}

fn navigation(ui: &mut Ui, view: &mut LauncherView, roles: &theme::Roles) {
    ui.horizontal(|ui| {
        for tab in [LauncherTab::Home, LauncherTab::Settings] {
            let selected = view.tab == tab;
            let fill = if selected {
                roles.primary_container
            } else {
                roles.surface_container_low
            };
            let color = if selected {
                roles.on_primary_container
            } else {
                roles.on_surface_variant
            };
            let stroke = if selected {
                egui::Stroke::new(2.0_f32, roles.primary)
            } else {
                egui::Stroke::new(1.0_f32, roles.outline_variant)
            };
            let button = egui::Button::new(RichText::new(tab.label()).strong().color(color))
                .fill(fill)
                .stroke(stroke)
                .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION));
            if ui.add(button).clicked() {
                view.tab = tab;
                view.image_confirm = false;
            }
        }
    });
}

fn home_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    hero_surface(ui, view, roles, availability, intents);
    if view.mode == DeviceMode::MyPhone {
        ui.add_space(theme::SPACE[3]);
        phone_mode_card(ui, view, roles, intents);
    }
    ui.add_space(theme::SPACE[4]);
    install_card(ui, view, roles, availability.install_apk, intents);
    ui.add_space(theme::SPACE[3]);
    apps_card(
        ui,
        view,
        roles,
        availability.list_apps,
        availability.launch_app,
        intents,
    );
    ui.add_space(theme::SPACE[3]);
    preflight_card(ui, view, roles, intents);
}

fn tool_status_color(status: &ToolStatus, roles: &theme::Roles) -> egui::Color32 {
    match status {
        ToolStatus::Ready { .. } => roles.primary,
        ToolStatus::TooOld { .. } => roles.secondary,
        ToolStatus::Missing | ToolStatus::Failed => roles.error,
    }
}

fn phone_mode_card(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(ui, roles, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Phone mode active")
                    .strong()
                    .color(roles.on_surface),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if tonal_button(ui, true, "Refresh tools", roles) {
                    intents.push(LauncherIntent::RefreshPhoneTools);
                }
            });
        });
        ui.add_space(theme::SPACE[1]);
        if view.adb_status.is_none() || view.scrcpy_status.is_none() {
            ui.label(RichText::new("Checking...").color(roles.on_surface_variant));
            return;
        }
        if let Some(status) = &view.adb_status {
            ui.label(
                RichText::new(status.label(ToolKind::Adb)).color(tool_status_color(status, roles)),
            );
        }
        if let Some(status) = &view.scrcpy_status {
            ui.label(
                RichText::new(status.label(ToolKind::Scrcpy))
                    .color(tool_status_color(status, roles)),
            );
        }
    });
}

fn section_label(ui: &mut Ui, label: &str, roles: &theme::Roles) {
    ui.label(
        RichText::new(label)
            .strong()
            .color(roles.on_surface_variant),
    );
}

fn settings_view(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    section_label(ui, "Mode", roles);
    ui.add_space(theme::SPACE[1]);
    let mut selected_mode = view.mode;
    let mut mode_changed = false;
    card(ui, roles, |ui| {
        ui.horizontal_wrapped(|ui| {
            mode_changed |= ui
                .radio_value(&mut selected_mode, DeviceMode::CustomAosp, "Custom AOSP")
                .changed();
            mode_changed |= ui
                .radio_value(&mut selected_mode, DeviceMode::MyPhone, "My Phone")
                .changed();
        });
        if selected_mode == DeviceMode::MyPhone {
            ui.label(RichText::new("ADB setup pending").color(roles.on_surface_variant));
        }
    });
    if mode_changed {
        intents.push(LauncherIntent::SetMode(selected_mode));
    }

    ui.add_space(theme::SPACE[4]);
    section_label(ui, "Appearance", roles);
    ui.add_space(theme::SPACE[1]);
    card(ui, roles, |ui| {
        ui.horizontal_wrapped(|ui| {
            let theme_label = if view.dark {
                "Light theme"
            } else {
                "Dark theme"
            };
            if tonal_button(ui, true, theme_label, roles) {
                intents.push(LauncherIntent::ToggleTheme);
            }
            ui.checkbox(&mut view.show_logs, "Show logs");
        });
    });

    ui.add_space(theme::SPACE[4]);
    section_label(ui, "Image", roles);
    ui.add_space(theme::SPACE[1]);
    card(ui, roles, |ui| {
        let has_image_action = view.image_error.is_some() || view.image_bytes > 0;
        if view.image_error.is_some() {
            ui.label(RichText::new("Image check failed").color(roles.error));
        } else if view.image_bytes == 0 {
            ui.label(RichText::new("No image").color(roles.on_surface_variant));
        } else {
            ui.label(
                RichText::new(format!("Image {}", format_freed_bytes(view.image_bytes)))
                    .strong()
                    .color(roles.on_surface),
            );
        }
        if !has_image_action {
            return;
        }
        ui.add_space(theme::SPACE[2]);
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
    });

    ui.add_space(theme::SPACE[4]);
    section_label(ui, "Actions", roles);
    ui.add_space(theme::SPACE[1]);
    card(ui, roles, |ui| {
        ui.horizontal_wrapped(|ui| {
            if tonal_button(
                ui,
                availability.collect_diagnostics,
                "Collect Diagnostics",
                roles,
            ) {
                intents.push(LauncherIntent::CollectDiagnostics);
            }
            if tonal_button(ui, availability.open_data_folder, "Open Data Folder", roles) {
                intents.push(LauncherIntent::OpenDataFolder);
            }
        });
    });
}

fn card(ui: &mut Ui, roles: &theme::Roles, add: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE
        .fill(roles.surface_container)
        .corner_radius(theme::corner(theme::CORNER_SECONDARY_CARD))
        .inner_margin(egui::Margin::same(theme::SPACE[3] as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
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
        egui::Button::new(RichText::new(label).color(color))
            .fill(fill)
            .corner_radius(theme::corner(theme::CORNER_INPUT)),
    )
    .clicked()
}

fn danger_button(ui: &mut Ui, label: &str, roles: &theme::Roles) -> bool {
    ui.add(
        egui::Button::new(RichText::new(label).strong().color(roles.on_error))
            .fill(roles.error)
            .corner_radius(theme::corner(theme::CORNER_INPUT)),
    )
    .clicked()
}

fn pill_button(
    ui: &mut Ui,
    enabled: bool,
    label: &str,
    enabled_fill: egui::Color32,
    enabled_text: egui::Color32,
    roles: &theme::Roles,
) -> bool {
    let fill = if enabled {
        enabled_fill
    } else {
        roles.surface_container_highest
    };
    let color = if enabled {
        enabled_text
    } else {
        roles.on_surface_variant
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).strong().color(color))
            .fill(fill)
            .corner_radius(theme::corner(theme::CORNER_PRIMARY_ACTION)),
    )
    .clicked()
}

fn hero_surface(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    availability: ActionAvailability,
    intents: &mut Vec<LauncherIntent>,
) {
    egui::Frame::NONE
        .fill(roles.surface_container_high)
        .corner_radius(theme::corner(theme::CORNER_HERO_SETUP))
        .inner_margin(egui::Margin::same(theme::SPACE[4] as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Session")
                        .strong()
                        .color(roles.on_surface_variant),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if tonal_button(ui, true, "Refresh", roles) {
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
            ui.label(
                RichText::new(view.phase.label())
                    .font(egui::FontId::new(32.0, theme::font_family_bold()))
                    .color(phase_color),
            );
            ui.add_space(theme::SPACE[1]);
            ui.horizontal_wrapped(|ui| {
                if let Some(pid) = view.pid {
                    ui.label(RichText::new(format!("PID {pid}")).color(roles.on_surface_variant));
                }
                if let Some(profile) = &view.profile {
                    ui.label(
                        RichText::new(format!("Profile {profile}")).color(roles.on_surface_variant),
                    );
                }
            });
            ui.add_space(theme::SPACE[4]);
            ui.horizontal_wrapped(|ui| {
                if pill_button(
                    ui,
                    availability.start,
                    "Start Serapis",
                    roles.primary,
                    roles.on_primary,
                    roles,
                ) {
                    intents.push(LauncherIntent::Start);
                }
                if pill_button(
                    ui,
                    availability.stop,
                    "Stop",
                    roles.secondary_container,
                    roles.on_secondary_container,
                    roles,
                ) {
                    intents.push(LauncherIntent::Stop);
                }
            });
        });
}

fn install_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    install_enabled: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    card(ui, roles, |ui| {
        ui.label(RichText::new("APK").strong());
        ui.add_space(theme::SPACE[1]);
        ui.add(egui::TextEdit::singleline(&mut view.install_path).hint_text("APK path"));
        ui.add_space(theme::SPACE[2]);
        let can_install = install_enabled && !view.install_path.trim().is_empty();
        if pill_button(
            ui,
            can_install,
            "Install APK",
            roles.primary,
            roles.on_primary,
            roles,
        ) {
            intents.push(LauncherIntent::InstallApk(PathBuf::from(
                view.install_path.trim(),
            )));
        }
        if view.phase != LauncherPhase::Ready {
            ui.label(RichText::new("Session required").color(roles.on_surface_variant));
        } else if view.busy.install {
            ui.label(RichText::new("Installing...").color(roles.on_surface_variant));
        }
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
    card(ui, roles, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Installed apps").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if tonal_button(ui, list_enabled, "Refresh apps", roles) {
                    intents.push(LauncherIntent::RefreshApps);
                }
            });
        });
        ui.add_space(theme::SPACE[1]);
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
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                for package in &view.apps {
                    ui.horizontal(|ui| {
                        ui.label(package);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if tonal_button(ui, launch_enabled, "Launch", roles) {
                                intents.push(LauncherIntent::LaunchApp(package.clone()));
                            }
                        });
                    });
                }
            });
    });
}

fn preflight_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(ui, roles, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Preflight").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if tonal_button(ui, !view.preflight_running, "Recheck", roles) {
                    intents.push(LauncherIntent::RecheckPreflight);
                }
            });
        });
        ui.add_space(theme::SPACE[1]);
        if view.preflight_running {
            ui.label(RichText::new("Checking...").color(roles.on_surface_variant));
            return;
        }
        let Some(summary) = &view.preflight else {
            ui.label(RichText::new("Not checked").color(roles.on_surface_variant));
            return;
        };
        if !summary.available {
            if let Some(error) = &summary.error {
                ui.colored_label(roles.error, error);
            }
            return;
        }
        ui.label(format!(
            "{} PASS, {} WARN, {} FAIL",
            summary.passed, summary.warnings, summary.failed
        ));
        egui::CollapsingHeader::new("Checks")
            .default_open(summary.failed > 0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for check in &summary.checks {
                            let color = match check.level {
                                PreflightLevel::Pass => roles.on_surface,
                                PreflightLevel::Warn => roles.on_surface_variant,
                                PreflightLevel::Fail => roles.error,
                            };
                            let tag = match check.level {
                                PreflightLevel::Pass => "PASS",
                                PreflightLevel::Warn => "WARN",
                                PreflightLevel::Fail => "FAIL",
                            };
                            ui.colored_label(
                                color,
                                format!("{tag} {}: {}", check.name, check.detail),
                            );
                        }
                    });
            });
    });
}

/// Draw the flat monospace Logs pane that sits in its own bottom panel.
pub fn logs_pane(ui: &mut Ui, view: &mut LauncherView) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let mut intents = Vec::new();
    if let Some((generation, text)) = crate::log_buffer::snapshot_if_changed(view.logs_generation) {
        view.logs_generation = generation;
        view.logs_text = text;
        view.logs_rich = None;
    }
    if view.logs_cached_dark != view.dark {
        view.logs_cached_dark = view.dark;
        view.logs_rich = None;
    }
    let has_logs = !view.logs_text.is_empty();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Logs").strong());
        if tonal_button(ui, has_logs, "Copy", roles) {
            intents.push(LauncherIntent::CopyLogs);
        }
        if tonal_button(ui, has_logs, "Clear", roles) {
            intents.push(LauncherIntent::ClearLogs);
        }
    });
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
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.add(egui::Label::new(logs).selectable(true).wrap());
            });
    }
    intents
}
