//! Material You launcher panel. It renders state and returns intents to `window.rs`.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, RichText, Ui};

use crate::launcher::{
    LauncherBusy, LauncherPhase, PreflightLevel, PreflightSummary, action_availability,
};
use crate::theme;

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

    status_card(ui, view, roles, &mut intents);

    ui.add_space(theme::SPACE[3]);
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(availability.start, egui::Button::new("Start Serapis"))
            .clicked()
        {
            intents.push(LauncherIntent::Start);
        }
        if ui
            .add_enabled(availability.stop, egui::Button::new("Stop"))
            .clicked()
        {
            intents.push(LauncherIntent::Stop);
        }
        if ui
            .add_enabled(
                availability.collect_diagnostics,
                egui::Button::new("Collect Diagnostics"),
            )
            .clicked()
        {
            intents.push(LauncherIntent::CollectDiagnostics);
        }
        if ui
            .add_enabled(
                availability.open_data_folder,
                egui::Button::new("Open Data Folder"),
            )
            .clicked()
        {
            intents.push(LauncherIntent::OpenDataFolder);
        }
    });

    if !message.is_empty() {
        ui.add_space(theme::SPACE[2]);
        ui.label(message);
    }

    ui.add_space(theme::SPACE[3]);
    preflight_card(ui, view, roles, &mut intents);

    ui.add_space(theme::SPACE[3]);
    apps_card(
        ui,
        view,
        roles,
        availability.list_apps,
        availability.launch_app,
        &mut intents,
    );

    ui.add_space(theme::SPACE[3]);
    install_card(ui, view, availability.install_apk, &mut intents);

    ui.add_space(theme::SPACE[3]);
    settings_section(ui, view, &mut intents);

    intents
}

fn settings_section(ui: &mut Ui, view: &mut LauncherView, intents: &mut Vec<LauncherIntent>) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Settings").strong());
        ui.checkbox(&mut view.show_logs, "Show logs");
        if ui
            .button(if view.dark { "Light" } else { "Dark" })
            .clicked()
        {
            intents.push(LauncherIntent::ToggleTheme);
        }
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
        if ui
            .add_enabled(has_logs, egui::Button::new("Copy"))
            .clicked()
        {
            intents.push(LauncherIntent::CopyLogs);
        }
        if ui
            .add_enabled(has_logs, egui::Button::new("Clear"))
            .clicked()
        {
            intents.push(LauncherIntent::ClearLogs);
        }
    });
    if !has_logs {
        ui.weak("No logs yet");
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

fn card(dark: bool) -> egui::Frame {
    let roles = theme::roles(dark);
    egui::Frame::NONE
        .fill(roles.surface_variant)
        .corner_radius(theme::corner(theme::CORNER_SECONDARY_CARD))
        .inner_margin(egui::Margin::same(theme::SPACE[3] as i8))
}

fn status_card(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(view.dark).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Session").strong());
            if ui.button("Refresh").clicked() {
                intents.push(LauncherIntent::RefreshStatus);
            }
        });
        if view.phase == LauncherPhase::Error {
            ui.colored_label(roles.error, view.phase.label());
        } else {
            ui.label(RichText::new(view.phase.label()).strong());
        }
        if let Some(pid) = view.pid {
            ui.weak(format!("pid {pid}"));
        }
        if let Some(profile) = &view.profile {
            ui.weak(format!("profile: {profile}"));
        }
    });
}

fn preflight_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    roles: &theme::Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    card(view.dark).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Preflight").strong());
            if ui
                .add_enabled(!view.preflight_running, egui::Button::new("Recheck"))
                .clicked()
            {
                intents.push(LauncherIntent::RecheckPreflight);
            }
        });
        if view.preflight_running {
            ui.weak("Checking...");
            return;
        }
        let Some(summary) = &view.preflight else {
            ui.weak("Preflight has not run yet.");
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

fn apps_card(
    ui: &mut Ui,
    view: &LauncherView,
    roles: &theme::Roles,
    list_enabled: bool,
    launch_enabled: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    card(view.dark).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new("Installed apps").strong());
            if ui
                .add_enabled(list_enabled, egui::Button::new("Refresh apps"))
                .clicked()
            {
                intents.push(LauncherIntent::RefreshApps);
            }
        });
        if view.phase != LauncherPhase::Ready {
            ui.weak("Start Serapis to list installed apps.");
            return;
        }
        if view.apps_loading {
            ui.weak("Loading apps...");
            return;
        }
        if let Some(error) = &view.apps_error {
            ui.colored_label(roles.error, error);
            return;
        }
        if view.apps.is_empty() {
            ui.weak("No apps reported.");
            return;
        }
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                for package in &view.apps {
                    ui.horizontal(|ui| {
                        ui.label(package);
                        if ui
                            .add_enabled(launch_enabled, egui::Button::new("Launch"))
                            .clicked()
                        {
                            intents.push(LauncherIntent::LaunchApp(package.clone()));
                        }
                    });
                }
            });
    });
}

fn install_card(
    ui: &mut Ui,
    view: &mut LauncherView,
    install_enabled: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    card(view.dark).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Install APK").strong());
        ui.add(
            egui::TextEdit::singleline(&mut view.install_path)
                .hint_text("path to .apk (or drop an APK here)"),
        );
        let can_install = install_enabled && !view.install_path.trim().is_empty();
        if ui
            .add_enabled(can_install, egui::Button::new("Install APK"))
            .clicked()
        {
            intents.push(LauncherIntent::InstallApk(PathBuf::from(
                view.install_path.trim(),
            )));
        }
        if view.phase != LauncherPhase::Ready {
            ui.weak("APK installation needs a ready session.");
        } else if view.busy.install {
            ui.weak("Installing...");
        }
    });
}
