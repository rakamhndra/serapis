//! egui adapter for the toolkit-neutral controller in `window.rs`.

use super::*;
use eframe::egui;

/// Map a point inside the surface rectangle to a guest screen pixel.
///
/// Returns `None` when the point is outside `rect`, so a click on the surrounding frame is
/// rejected instead of clamped silently onto the guest.
pub fn map_pointer(pos: egui::Pos2, rect: egui::Rect, screen: (u16, u16)) -> Option<(u16, u16)> {
    let (width, height) = screen;
    if width == 0 || height == 0 {
        return None;
    }
    if pos.x < rect.min.x || pos.x >= rect.max.x || pos.y < rect.min.y || pos.y >= rect.max.y {
        return None;
    }
    let fx = (pos.x - rect.min.x) / rect.width();
    let fy = (pos.y - rect.min.y) / rect.height();
    let x = (fx * f32::from(width))
        .floor()
        .clamp(0.0, f32::from(width - 1)) as u16;
    let y = (fy * f32::from(height))
        .floor()
        .clamp(0.0, f32::from(height - 1)) as u16;
    Some((x, y))
}

impl App {
    fn apply_launcher_effect(&mut self, ctx: &egui::Context, effect: LauncherUiEffect) {
        match effect {
            LauncherUiEffect::ApplyTheme => crate::theme::apply(ctx, self.dark),
            LauncherUiEffect::CopyToClipboard(text) => {
                ctx.copy_text(text);
                crate::shell_log!("logs copied");
            }
        }
    }

    fn show_task_viewports(&self, ctx: &egui::Context) -> (Vec<(u64, String, usize)>, Vec<u64>) {
        let mut pending = Vec::new();
        let mut close_requests = Vec::new();
        for entry in self.registry.tasks() {
            if entry.state == crate::tasks::WindowState::Detached {
                continue;
            }
            pending.push((entry.task_id, entry.title.clone(), entry.scanout));
            let viewport = egui::ViewportId::from_hash_of(("serapis-task", entry.task_id));
            let title = entry.title.clone();
            let mut close_requested = false;
            ctx.show_viewport_immediate(
                viewport,
                egui::ViewportBuilder::default()
                    .with_title(title)
                    .with_inner_size([536.0, 960.0])
                    .with_min_inner_size([320.0, 480.0])
                    .with_icon(crate::brand::icon_data()),
                |ctx, _class| {
                    if ctx.input(|input| input.viewport().close_requested()) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                        close_requested = true;
                    }
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.allocate_space(ui.available_size());
                    });
                },
            );
            if close_requested {
                close_requests.push(entry.task_id);
            }
        }
        (pending, close_requests)
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_applied {
            match crate::native::set_launcher_app_user_model_id() {
                Ok(()) => crate::shell_log!(
                    "launcher uses taskbar identity {}",
                    crate::launcher::LAUNCHER_APP_USER_MODEL_ID
                ),
                Err(error) => {
                    crate::shell_log!("launcher keeps the default taskbar identity: {error}")
                }
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            crate::theme::apply(ctx, self.dark);
            self.theme_applied = true;
            self.refresh_launcher_state();
        }
        let show_logs = self.launcher.show_logs;
        if show_logs != self.logs_notifier_active {
            self.logs_notifier_active = show_logs;
            if show_logs {
                let wake = self.wake.clone();
                crate::log_buffer::set_repaint_notifier(Some(std::sync::Arc::new(move || {
                    wake.wake();
                })));
            } else {
                crate::log_buffer::set_repaint_notifier(None);
            }
        }
        self.poll_launcher_events();
        let ipc_effects = self.poll_ipc();
        for effect in ipc_effects {
            match effect {
                IpcUiEffect::ShowLauncher => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
        }
        self.drive_pending_launch_app();
        for window in self.scrcpy.reap_exited() {
            crate::shell_log!("scrcpy window {} ({}) closed", window.id, window.package);
            if window.is_media_owner {
                crate::shell_log!("scrcpy audio and clipboard ownership released");
            }
        }
        if self.scrcpy.active_count() > 0 {
            self.wake.wake_after(Duration::from_millis(300));
        }
        if !self.audio_volume_started {
            self.audio_volume_started = true;
            self.refresh_audio_volume();
        }
        if (self.launcher.mode == LauncherMode::MyPhone || self.launcher.setup_active)
            && self.launcher.adb_status.is_none()
            && !self.phone_tools_running
        {
            self.refresh_phone_tools();
        }
        if self.launcher.mode == LauncherMode::MyPhone
            && self.launcher.adb_ready()
            && !self.launcher.adb_devices_loaded
            && !self.launcher.adb_busy
        {
            self.refresh_adb_devices();
        }
        if self.launcher.preflight.is_none() && !self.launcher.busy.preflight {
            self.dispatch_preflight();
        }
        if self.launcher.phase == LauncherPhase::Booting
            && self.launcher_polled.elapsed() >= Duration::from_secs(1)
        {
            self.refresh_launcher_state();
        }
        if self.launcher.phase == LauncherPhase::Booting {
            self.wake.wake_after(Duration::from_secs(1));
        }
        let dropped_apk = ctx.input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .find(|path| is_apk_path(path))
        });
        if let Some(path) = dropped_apk {
            self.queue_apk_request(path, "drop");
        }
        self.poll_launch();
        self.start_next_launch();
        let (tasks, close_requests) = self.show_task_viewports(ctx);
        self.handle_close_requests(close_requests);
        self.poll_close_outcomes();
        self.apply_focus_handoff();
        self.try_attach_pending(&tasks);
        self.poll_icon_outcomes();
        self.sync_resizes();
        self.sync_focus();
        if !self.close_pending.is_empty() {
            self.wake.wake_after(Duration::from_millis(100));
        }
        if self.launch_pending.is_some() || !self.launch_queue.is_empty() {
            self.wake.wake_after(Duration::from_millis(100));
        }

        self.launcher.image_check_running = self.image_check_running;
        self.launcher.data_dir_label = display_data_dir(&self.data_dir);
        self.sync_scrcpy_windows();
        let mut intents = Vec::new();
        egui::TopBottomPanel::top("top_nav")
            .frame(
                egui::Frame::NONE
                    .fill(crate::theme::roles(self.dark).surface)
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 16,
                        top: 8,
                        bottom: 8,
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    intents.extend(crate::launcher_ui::top_navigation(ui, &mut self.launcher));
                });
            });

        let show_logs = self.launcher.show_logs;
        let roles = crate::theme::roles(self.dark);
        if show_logs {
            egui::TopBottomPanel::bottom("logs_dock_expanded")
                .resizable(true)
                .default_height(220.0)
                .min_height(120.0)
                .max_height(360.0)
                .frame(
                    egui::Frame::NONE
                        .fill(roles.surface_container_low)
                        .inner_margin(egui::Margin {
                            left: 16,
                            right: 16,
                            top: 8,
                            bottom: 8,
                        }),
                )
                .show(ctx, |ui| {
                    intents.extend(crate::launcher_ui::logs_dock(ui, &mut self.launcher));
                });
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(crate::theme::roles(self.dark).surface)
                    .inner_margin(egui::Margin {
                        left: 16,
                        right: 16,
                        top: 8,
                        bottom: 8,
                    }),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    intents.extend(crate::launcher_ui::show(ui, &mut self.launcher));
                });
            });
        if let Some(action) = crate::launcher_ui::error_dialog(ctx, &mut self.launcher) {
            match action {
                crate::launcher_ui::ErrorDialogAction::Copy(text) => {
                    ctx.copy_text(text);
                    crate::shell_log!("error dialog text copied");
                }
                crate::launcher_ui::ErrorDialogAction::Dismiss => {
                    self.launcher.dismiss_error_dialog();
                    crate::shell_log!("error dialog dismissed");
                }
            }
        }
        for intent in intents {
            if let Some(effect) = self.handle_launcher_intent(intent) {
                self.apply_launcher_effect(ctx, effect);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Rect, pos2};

    fn surface() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(720.0, 1280.0))
    }

    #[test]
    fn the_center_maps_to_the_middle_of_the_guest() {
        assert_eq!(
            map_pointer(pos2(360.0, 640.0), surface(), (720, 1280)),
            Some((360, 640))
        );
    }

    #[test]
    fn the_top_left_corner_maps_to_the_origin() {
        assert_eq!(
            map_pointer(pos2(0.0, 0.0), surface(), (720, 1280)),
            Some((0, 0))
        );
    }

    #[test]
    fn the_bottom_right_interior_maps_to_the_last_pixel() {
        assert_eq!(
            map_pointer(pos2(719.0, 1279.0), surface(), (720, 1280)),
            Some((719, 1279))
        );
    }

    #[test]
    fn a_point_outside_the_surface_is_rejected() {
        assert_eq!(map_pointer(pos2(-1.0, 10.0), surface(), (720, 1280)), None);
        assert_eq!(map_pointer(pos2(10.0, -1.0), surface(), (720, 1280)), None);
        assert_eq!(map_pointer(pos2(720.0, 10.0), surface(), (720, 1280)), None);
        assert_eq!(
            map_pointer(pos2(10.0, 1280.0), surface(), (720, 1280)),
            None
        );
    }

    #[test]
    fn an_offset_surface_maps_relative_to_its_origin() {
        let rect = Rect::from_min_max(pos2(10.0, 20.0), pos2(730.0, 1300.0));
        assert_eq!(
            map_pointer(pos2(10.0, 20.0), rect, (720, 1280)),
            Some((0, 0))
        );
        assert_eq!(
            map_pointer(pos2(370.0, 660.0), rect, (720, 1280)),
            Some((360, 640))
        );
    }
}
