//! Shared phone-tool setup controls for Setup and the My Phone screen.

use std::path::PathBuf;

use eframe::egui::{self, RichText, Ui};

use crate::icons::Icon;
use crate::image_store::format_freed_bytes;
use crate::phone_setup::PhoneToolsProgress;
use crate::phone_tools::{ToolKind, ToolStatus};
use crate::theme::{self, Roles};
use crate::ui_components::{
    self, ActionButton, ProgressState, connected_left, connected_right, text_field,
};

use super::{LauncherIntent, LauncherView};

pub(super) fn phone_tools_controls(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    elevated: bool,
    show_status: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let response = text_field(
        ui,
        "phone_tools_dir",
        &mut view.phone_tools_dir_input,
        "Tools folder",
        dark,
        roles,
    );
    if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        let value = view.phone_tools_dir_input.trim();
        if !value.is_empty() {
            view.phone_tools_error = None;
            intents.push(LauncherIntent::SetPhoneToolsDir(PathBuf::from(value)));
        }
    }
    if let Some(error) = &view.phone_tools_error {
        ui.label(
            RichText::new(error)
                .font(theme::font_label_md())
                .color(roles.error),
        );
    }
    let probing = !show_status
        && view.phone_tools_progress.is_none()
        && (view.adb_status.is_none() || view.scrcpy_status.is_none());
    if probing {
        ui.add_space(4.0);
        ui_components::loading_indicator(ui, roles);
    }
    if show_status && (view.adb_status.is_some() || view.scrcpy_status.is_some()) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let statuses = [
                (view.adb_status.as_ref(), ToolKind::Adb),
                (view.scrcpy_status.as_ref(), ToolKind::Scrcpy),
            ];
            for (status, kind) in statuses {
                let (label, color) = match status {
                    Some(status) => (
                        status.label(kind),
                        match status {
                            ToolStatus::Ready { .. } => roles.primary,
                            ToolStatus::TooOld { .. } => roles.secondary,
                            ToolStatus::Missing | ToolStatus::Failed => roles.error,
                        },
                    ),
                    None => ("Checking...", roles.on_surface_variant),
                };
                ui.label(
                    RichText::new(label)
                        .font(theme::font_label_md())
                        .color(color),
                );
            }
        });
    }
    ui.add_space(theme::SPACE[0]);
    if let Some(progress) = view.phone_tools_progress {
        phone_progress_panel(ui, progress, dark, roles, elevated, intents);
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if ActionButton::secondary("Setup Phone Tools")
            .icon(Icon::Download)
            .corners(connected_left(theme::CORNER_SMALL))
            .height(34.0)
            .padding_x(12.0)
            .show(ui, true, dark, roles)
        {
            intents.push(LauncherIntent::SetupPhoneTools);
        }
        let locate_kind = if elevated {
            ActionButton::elevated("Locate folder")
        } else {
            ActionButton::tonal("Locate folder")
        };
        if locate_kind
            .icon(Icon::FolderOpen)
            .corners(connected_right(theme::CORNER_SMALL))
            .height(34.0)
            .padding_x(12.0)
            .show(ui, true, dark, roles)
        {
            intents.push(LauncherIntent::LocatePhoneToolsFolder);
        }
    });
}

fn phone_progress_panel(
    ui: &mut Ui,
    progress: PhoneToolsProgress,
    dark: bool,
    roles: &Roles,
    elevated: bool,
    intents: &mut Vec<LauncherIntent>,
) {
    let panel_fill = if dark {
        roles.surface_container_lowest
    } else {
        roles.surface
    };
    egui::Frame::NONE
        .fill(panel_fill)
        .corner_radius(theme::corner(theme::CORNER_MEDIUM))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                let percent = progress.percent();
                let headline = match progress.total_bytes {
                    Some(total) if total > 0 => format!("{percent}%"),
                    _ => "Downloading...".to_owned(),
                };
                ui.label(
                    RichText::new(headline)
                        .font(theme::font_headline_md())
                        .color(roles.primary),
                );
                let detail = match progress.total_bytes {
                    Some(total) if total > 0 => format!(
                        "{} / {}",
                        format_freed_bytes(progress.downloaded_bytes),
                        format_freed_bytes(total)
                    ),
                    _ => format_freed_bytes(progress.downloaded_bytes),
                };
                ui.label(
                    RichText::new(detail)
                        .font(theme::font_mono_sm())
                        .color(roles.on_surface_variant),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cancel = if elevated {
                        ActionButton::elevated("Cancel")
                    } else {
                        ActionButton::tonal("Cancel")
                    };
                    if cancel
                        .icon(Icon::Close)
                        .height(28.0)
                        .padding_x(10.0)
                        .font(theme::font_label_md())
                        .show(ui, true, dark, roles)
                    {
                        intents.push(LauncherIntent::CancelPhoneToolsSetup);
                    }
                });
            });
            ui.add_space(6.0);
            let state = match progress.total_bytes {
                Some(total) if total > 0 => ProgressState::Determinate(
                    (f32::from(progress.percent()) / 100.0).clamp(0.0, 1.0),
                ),
                _ => ProgressState::Indeterminate,
            };
            ui_components::wavy_progress(
                ui,
                state,
                theme::with_alpha(roles.on_surface, 0.22),
                roles.primary,
            );
        });
}
