//! Material 3 Expressive landscape bento launcher. It renders state and returns intents to
//! `window.rs` without performing I/O.

mod home;
mod image_ui;
mod phone_tools_ui;
mod settings;
mod setup;

use eframe::egui::{self, RichText, Ui};

use crate::icons::Icon;
use crate::launcher::action_availability;
use crate::launcher_settings::LauncherMode;
use crate::theme;
use crate::ui_components::{self, ActionButton};

pub use crate::launcher_state::*;

/// Draw the centered Material 3 AlertDialog over a subtle scrim and return any action.
pub fn error_dialog(ctx: &egui::Context, view: &mut LauncherView) -> Option<ErrorDialogAction> {
    view.error_dialog.as_ref()?;
    let spring_id = egui::Id::new("serapis_error_dialog_spring");
    if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        theme::forget_spring(ctx, spring_id);
        return Some(ErrorDialogAction::Dismiss);
    }
    let dialog = view.error_dialog.as_ref()?;
    let dark = view.dark;
    let roles = theme::roles(dark);
    let screen = ctx.screen_rect();
    let open_t = theme::animate_spring_with_initial(
        ctx,
        spring_id,
        true,
        theme::MOTION_SPATIAL_DEFAULT,
        0.0,
    )
    .clamp(0.0, 1.0);
    let alpha = (0.45 * open_t * 255.0).round().clamp(0.0, 255.0) as u8;
    egui::Area::new(egui::Id::new("serapis_error_dialog_scrim"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
            ui.painter().rect_filled(
                rect,
                egui::CornerRadius::ZERO,
                egui::Color32::from_rgba_unmultiplied(0, 0, 0, alpha),
            );
        });
    let width = (screen.width() * 0.9).clamp(280.0, 480.0);
    let offset = egui::Vec2::new(0.0, (1.0 - open_t) * 12.0);
    let mut action = None;
    egui::Area::new(egui::Id::new("serapis_error_dialog"))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_CENTER, offset)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(roles.surface_container_high)
                .corner_radius(theme::corner(theme::CORNER_EXTRA_LARGE))
                .stroke(egui::Stroke::new(1.0_f32, roles.outline_variant))
                .inner_margin(egui::Margin::same(24))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(
                        RichText::new(&dialog.title)
                            .font(theme::font_title_lg())
                            .color(roles.on_surface),
                    );
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&dialog.message)
                                        .font(theme::font_body_md())
                                        .color(roles.on_surface_variant),
                                )
                                .selectable(true)
                                .wrap(),
                            );
                        });
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui_components::ActionButton::primary("OK")
                            .height(34.0)
                            .padding_x(16.0)
                            .show(ui, true, dark, roles)
                        {
                            action = Some(ErrorDialogAction::Dismiss);
                        }
                        if ui_components::ActionButton::tonal("Copy")
                            .height(34.0)
                            .padding_x(14.0)
                            .show(ui, true, dark, roles)
                        {
                            action = Some(ErrorDialogAction::Copy(dialog.copy_text()));
                        }
                    });
                });
        });
    if matches!(action, Some(ErrorDialogAction::Dismiss)) {
        theme::forget_spring(ctx, spring_id);
    }
    action
}

/// Draw the top navigation bar: pill tabs plus theme button, or the setup version chip.
pub fn top_navigation(ui: &mut Ui, view: &mut LauncherView) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let dark = view.dark;
    let mut intents = Vec::new();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if view.setup_active {
            let version = format!("v{}", env!("CARGO_PKG_VERSION"));
            ui_components::chip(
                ui,
                &version,
                roles.surface_container_high,
                roles.on_surface_variant,
            );
        } else {
            let labels = [LauncherTab::Home.label(), LauncherTab::Settings.label()];
            let selected = match view.tab {
                LauncherTab::Home => 0,
                LauncherTab::Settings => 1,
            };
            if let Some(index) = ui_components::pill_tabs(ui, &labels, selected, dark, roles) {
                view.tab = if index == 0 {
                    LauncherTab::Home
                } else {
                    LauncherTab::Settings
                };
                view.image_confirm = false;
            }
        }
        if ui_components::icon_button(ui, Icon::Contrast, "Toggle theme", dark, roles) {
            intents.push(LauncherIntent::ToggleTheme);
        }
    });
    intents
}

/// Draw the launcher panel and return the requested actions without performing I/O.
pub fn show(ui: &mut Ui, view: &mut LauncherView) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let mut availability = action_availability(view.phase, view.pid.is_some(), &view.busy);
    if view.image_check_running {
        availability.start = false;
    }
    let mut intents = Vec::new();

    if view.setup_active {
        setup::setup_view(ui, view, roles, &mut intents);
        return intents;
    }

    match view.tab {
        LauncherTab::Home => {
            if view.mode == LauncherMode::MyPhone {
                home::phone_home_view(ui, view, roles, availability, &mut intents);
            } else {
                home::aosp_home_view(ui, view, roles, availability, &mut intents);
            }
        }
        LauncherTab::Settings => {
            settings::settings_view(ui, view, roles, availability, &mut intents);
        }
    }

    intents
}

/// Width below which two-column launcher layouts stack into one column.
pub(super) const STACK_BREAKPOINT: f32 = 760.0;

pub(super) fn split_widths(ui: &Ui, left_fraction: f32) -> (f32, f32, f32) {
    let gap = theme::SPACE[2];
    let total = ui.available_width();
    let usable = (total - gap).max(0.0);
    let left = (usable * left_fraction).floor();
    let right = (usable - left).max(0.0);
    (left, gap, right)
}

/// Draw the compact bottom Logs dock bar and, only when expanded, Copy/Clear and the log text.
pub fn logs_dock(ui: &mut Ui, view: &mut LauncherView) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let dark = view.dark;
    let mut intents = Vec::new();
    if view.show_logs
        && let Some((generation, text)) =
            crate::log_buffer::snapshot_if_changed(view.logs_generation)
    {
        view.logs_generation = generation;
        view.logs_text = text;
    }
    let has_logs = !view.logs_text.is_empty();
    let expanded = view.show_logs;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new("Logs")
                .font(theme::font_title_md())
                .color(roles.on_surface),
        );
        let toggle_label = if expanded { "Hide" } else { "Show" };
        if ActionButton::tonal(toggle_label)
            .height(28.0)
            .padding_x(12.0)
            .font(theme::font_label_md())
            .show(ui, true, dark, roles)
        {
            view.show_logs = !view.show_logs;
        }
        if expanded {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ActionButton::tonal("Clear")
                    .height(28.0)
                    .padding_x(12.0)
                    .show(ui, has_logs, dark, roles)
                {
                    intents.push(LauncherIntent::ClearLogs);
                }
                if ActionButton::tonal("Copy")
                    .height(28.0)
                    .padding_x(12.0)
                    .show(ui, has_logs, dark, roles)
                {
                    intents.push(LauncherIntent::CopyLogs);
                }
            });
        }
    });
    if !expanded {
        return intents;
    }
    ui.add_space(theme::SPACE[1]);
    if !has_logs {
        ui.label(
            RichText::new("No logs yet")
                .font(theme::font_body_md())
                .color(roles.on_surface_variant),
        );
        return intents;
    }
    let logs = RichText::new(view.logs_text.as_str())
        .font(theme::font_mono_sm())
        .color(roles.on_surface);
    egui::Frame::NONE
        .fill(roles.surface_container_lowest)
        .corner_radius(theme::corner(theme::CORNER_MEDIUM))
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
    intents
}
