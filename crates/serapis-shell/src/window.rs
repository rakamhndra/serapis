//! The one host window: the guest surface plus pointer mapping.

/// Guest surface size the window maps onto. This is the `--gpu` window size
/// (`displays=[[mode=windowed[720,1280]]]`), not the profile resolution: the `phone` profile is
/// 1080x2400, and deriving the surface from the profile is part of the shell transport work.
pub const GUEST_WIDTH: u16 = 720;
pub const GUEST_HEIGHT: u16 = 1280;

/// Map a point inside the surface rectangle to a guest screen pixel.
///
/// Returns `None` when the point is outside `rect`, so a click on the surrounding frame is
/// rejected instead of clamped silently onto the guest.
pub fn map_pointer(
    pos: eframe::egui::Pos2,
    rect: eframe::egui::Rect,
    screen: (u16, u16),
) -> Option<(u16, u16)> {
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

use std::path::PathBuf;

use eframe::egui::{self, TextEdit};
use serapis_agent_protocol::rpc::{Method, Request};
use serapis_core::session::{SessionConfig, SessionRecord, config_path, state_path};
use serapis_core::state::State;

/// The shell app: a Material You status and controls window beside crosvm's guest window.
///
/// crosvm owns and shows the guest surface (design W3 section 3), so this window never embeds it;
/// it reports the session and drives the app actions over the control socket.
#[derive(Debug)]
pub struct App {
    data_dir: PathBuf,
    theme_applied: bool,
    dark: bool,
    state: Option<SessionRecord>,
    profile: Option<String>,
    package: String,
    message: String,
    /// The result channel of an in-flight action, so the UI thread never blocks on the control
    /// socket (`serapis_cli::client::call` can wait up to 40 s). While this is `Some`, one action
    /// is running and the buttons are disabled.
    pending: Option<std::sync::mpsc::Receiver<String>>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            data_dir: serapis_cli::commands::default_data_dir(),
            theme_applied: false,
            dark: false,
            state: None,
            profile: None,
            package: String::new(),
            message: String::new(),
            pending: None,
        }
    }
}

/// Drain a finished action's result into `message`, once. Returns whether a result was applied.
///
/// The work runs on a worker thread and sends a single message, so the UI thread only ever polls;
/// a channel that closes without sending (the worker panicked) is reported instead of hanging.
fn poll_pending(
    pending: &mut Option<std::sync::mpsc::Receiver<String>>,
    message: &mut String,
) -> bool {
    let Some(receiver) = pending else {
        return false;
    };
    match receiver.try_recv() {
        Ok(done) => {
            *message = done;
            *pending = None;
            true
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => false,
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
            *message = "the action stopped before it answered".to_owned();
            *pending = None;
            true
        }
    }
}

impl App {
    fn refresh(&mut self) {
        let dir = self.data_dir.clone();
        self.state = SessionRecord::read(&state_path(&dir)).ok();
        self.profile = SessionConfig::read(&config_path(&dir))
            .ok()
            .map(|config| config.profile);
    }

    fn control(&self) -> PathBuf {
        serapis_cli::commands::default_control_path()
    }

    fn launch(&mut self, ctx: &egui::Context) {
        let request = Request {
            id: 2,
            method: Method::LaunchApp,
            params: serde_json::json!({ "package": self.package }).to_string(),
            deadline_ms: 30_000,
        };
        let control = self.control();
        let package = self.package.clone();
        self.message = "launching...".to_owned();
        self.run_async(ctx, move || {
            match serapis_cli::client::call(&control, &request) {
                Ok(response) if response.ok => format!("launched {package}"),
                Ok(response) => response.error.unwrap_or_else(|| "launch failed".to_owned()),
                Err(error) => error.to_string(),
            }
        });
    }

    fn shot(&mut self, ctx: &egui::Context) {
        let request = Request {
            id: 3,
            method: Method::GetScreenshot,
            params: serde_json::json!({ "package": self.package }).to_string(),
            deadline_ms: 5_000,
        };
        let control = self.control();
        let output = self.data_dir.join("shot.png");
        self.message = "capturing...".to_owned();
        self.run_async(ctx, move || {
            match serapis_cli::client::call(&control, &request) {
                Ok(response) if response.ok => {
                    match serapis_cli::commands::decode_screenshot(&response) {
                        Ok(png) => match std::fs::write(&output, &png) {
                            Ok(()) => format!("saved {} ({} bytes)", output.display(), png.len()),
                            Err(error) => format!("cannot write {}: {error}", output.display()),
                        },
                        Err(error) => error,
                    }
                }
                Ok(response) => response
                    .error
                    .unwrap_or_else(|| "screenshot failed".to_owned()),
                Err(error) => error.to_string(),
            }
        });
    }

    /// Run `work` on a worker thread and wake the UI when it finishes.
    ///
    /// `client::call` can block on the control socket for up to 40 s; running it on the UI thread
    /// would freeze the window and make it "not responding". The result comes back over a channel
    /// the frame polls ([`poll_pending`]), so the window keeps repainting while it waits.
    fn run_async<F>(&mut self, ctx: &egui::Context, work: F)
    where
        F: FnOnce() -> String + Send + 'static,
    {
        let (sender, receiver) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(work());
            // The UI only polls; this repaint is what makes the result appear.
            ctx.request_repaint();
        });
        self.pending = Some(receiver);
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_applied {
            crate::theme::apply(ctx, self.dark);
            self.theme_applied = true;
            self.refresh();
        }
        // Pick up a finished background action; the worker requested a repaint when it sent.
        poll_pending(&mut self.pending, &mut self.message);
        let error = crate::theme::roles(self.dark).error;
        let failed = self
            .state
            .as_ref()
            .is_some_and(|record| record.state == State::Failed);
        let state = self
            .state
            .as_ref()
            .map(|record| record.state.as_str())
            .unwrap_or("stopped");

        egui::TopBottomPanel::top("title").show(ctx, |ui| {
            ui.add_space(crate::theme::SPACE[2]);
            ui.heading("Serapis");
            ui.add_space(crate::theme::SPACE[1]);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label("Session");
            ui.horizontal(|ui| {
                if failed {
                    ui.colored_label(error, state);
                } else {
                    ui.strong(state);
                }
                if let Some(record) = &self.state {
                    ui.weak(format!("pid {}", record.pid));
                }
            });
            if let Some(profile) = &self.profile {
                ui.label(format!("profile: {profile}"));
            }
            if ui.button("Refresh").clicked() {
                self.refresh();
            }

            ui.add_space(crate::theme::SPACE[3]);
            ui.separator();
            ui.add_space(crate::theme::SPACE[2]);

            ui.label("Application");
            ui.add(TextEdit::singleline(&mut self.package).hint_text("package name"));
            ui.horizontal(|ui| {
                // One control call at a time: the buttons stay disabled until the worker answers.
                let can_run = !self.package.is_empty() && self.pending.is_none();
                if ui
                    .add_enabled(can_run, egui::Button::new("Launch"))
                    .clicked()
                {
                    self.launch(ctx);
                }
                if ui
                    .add_enabled(can_run, egui::Button::new("Screenshot"))
                    .clicked()
                {
                    self.shot(ctx);
                }
                if ui
                    .button(if self.dark { "Light" } else { "Dark" })
                    .clicked()
                {
                    self.dark = !self.dark;
                    crate::theme::apply(ctx, self.dark);
                }
            });

            if !self.message.is_empty() {
                ui.add_space(crate::theme::SPACE[2]);
                ui.label(&self.message);
            }

            ui.add_space(crate::theme::SPACE[4]);
            ui.weak("The Android surface is shown in crosvm's own window.");
        });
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

    #[test]
    fn a_pending_action_is_polled_once() {
        let mut pending = None;
        let mut message = String::new();
        assert!(!poll_pending(&mut pending, &mut message), "nothing pending");

        let (sender, receiver) = std::sync::mpsc::channel();
        pending = Some(receiver);
        assert!(!poll_pending(&mut pending, &mut message), "still running");
        assert!(message.is_empty());

        sender.send("launched com.example".to_owned()).unwrap();
        assert!(poll_pending(&mut pending, &mut message));
        assert_eq!(message, "launched com.example");
        assert!(pending.is_none(), "the channel is consumed once");
        assert!(
            !poll_pending(&mut pending, &mut message),
            "no second result"
        );
    }

    #[test]
    fn a_closed_worker_channel_reports_instead_of_hanging() {
        let (sender, receiver) = std::sync::mpsc::channel::<String>();
        let mut pending = Some(receiver);
        let mut message = String::new();
        drop(sender);

        assert!(poll_pending(&mut pending, &mut message));
        assert!(pending.is_none());
        assert!(message.contains("stopped"), "{message}");
    }
}
