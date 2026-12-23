//! Shared Channel v2 and image-import controls for Setup and Settings.

use eframe::egui::{self, RichText, Ui};

use crate::icons::Icon;
use crate::image_store::format_freed_bytes;
use crate::theme::{self, Roles};
use crate::ui_components::{self, ActionButton, ProgressState, text_field};

use super::{LauncherIntent, LauncherView};

/// Sum of completed image files, excluding resumable and import artifacts.
pub(super) fn complete_image_bytes(view: &LauncherView) -> u64 {
    view.image_files
        .iter()
        .filter(|(name, _)| !name.contains(".part") && !name.contains(".import."))
        .fold(0_u64, |total, (_, len)| total.saturating_add(*len))
}

/// Channel manifest URL field; pressing Enter saves and validates the URL.
pub(super) fn channel_url_field(
    ui: &mut Ui,
    view: &mut LauncherView,
    dark: bool,
    roles: &Roles,
    intents: &mut Vec<LauncherIntent>,
) {
    let response = text_field(
        ui,
        "channel_manifest_url",
        &mut view.channel_manifest_url_input,
        "Channel manifest URL",
        dark,
        roles,
    );
    if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        intents.push(LauncherIntent::SetChannelManifestUrl(
            view.channel_manifest_url_input.trim().to_owned(),
        ));
    }
}

/// Map validation hints to neutral styling instead of error styling.
pub(super) fn channel_label_is_hint(label: &str) -> bool {
    matches!(label, "Channel URL needed" | "Invalid URL")
}

/// Render the live download or import progress panel; returns true when shown.
pub(super) fn transfer_panel(
    ui: &mut Ui,
    view: &LauncherView,
    dark: bool,
    roles: &Roles,
    elevated: bool,
    intents: &mut Vec<LauncherIntent>,
) -> bool {
    let Some(transfer) = view.image_transfer else {
        return false;
    };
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
                let percent = transfer.percent();
                let headline = if transfer.total_bytes > 0 {
                    format!("{percent}%")
                } else {
                    transfer.kind.label().to_owned()
                };
                ui.label(
                    RichText::new(headline)
                        .font(theme::font_headline_md())
                        .color(roles.primary),
                );
                let detail = if transfer.total_bytes > 0 {
                    format!(
                        "{} / {}",
                        format_freed_bytes(transfer.downloaded_bytes),
                        format_freed_bytes(transfer.total_bytes)
                    )
                } else {
                    format_freed_bytes(transfer.downloaded_bytes)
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
                        intents.push(LauncherIntent::CancelImageTransfer);
                    }
                });
            });
            ui.add_space(6.0);
            let state = if transfer.total_bytes > 0 {
                ProgressState::Determinate(f32::from(transfer.percent()) / 100.0)
            } else {
                ProgressState::Indeterminate
            };
            ui_components::wavy_progress(
                ui,
                state,
                theme::with_alpha(roles.on_surface, 0.22),
                roles.primary,
            );
        });
    true
}
