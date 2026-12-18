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

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, TextEdit};
use serapis_agent_protocol::rpc::{Method, Request, parse_launch_task_id};
use serapis_agent_protocol::window::{FocusState, parse_focus_state};
use serapis_core::session::{SessionConfig, SessionRecord, config_path, state_path};
use serapis_core::state::State;

use crate::native::Attachment;
use crate::tasks::{FocusAction, FocusCoordinator, TaskRegistry};

struct LaunchOutcome {
    package: String,
    display_id: u32,
    result: Result<Option<u64>, String>,
}

type FocusResult = Result<FocusState, String>;
type PendingFocus = (Option<u64>, std::sync::mpsc::Receiver<FocusResult>);

/// The shell app: a management window plus one native viewport per shell-launched task.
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
    registry: TaskRegistry,
    launch_queue: VecDeque<String>,
    launch_pending: Option<std::sync::mpsc::Receiver<LaunchOutcome>>,
    attached: HashMap<u64, Attachment>,
    attach_errors: HashMap<u64, String>,
    guest_windows: Option<Vec<isize>>,
    focus: FocusCoordinator,
    focus_pending: Option<PendingFocus>,
    last_focus_poll: Instant,
    last_foreground: Option<isize>,
}

impl Default for App {
    fn default() -> Self {
        Self::with_launches(serapis_cli::commands::default_data_dir(), Vec::new())
    }
}

impl App {
    pub fn with_launches(data_dir: PathBuf, launches: Vec<String>) -> Self {
        Self {
            data_dir,
            theme_applied: false,
            dark: false,
            state: None,
            profile: None,
            package: String::new(),
            message: String::new(),
            pending: None,
            registry: TaskRegistry::default(),
            launch_queue: launches.into(),
            launch_pending: None,
            attached: HashMap::new(),
            attach_errors: HashMap::new(),
            guest_windows: None,
            focus: FocusCoordinator::default(),
            focus_pending: None,
            last_focus_poll: Instant::now(),
            last_foreground: None,
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.cleanup_tasks();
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
        let inactive = match self.state.as_ref() {
            None => true,
            Some(record) => matches!(
                record.state,
                State::Unprovisioned | State::Cold | State::ShuttingDown | State::Failed
            ),
        };
        if inactive && !self.attached.is_empty() {
            self.cleanup_tasks();
        }
    }

    fn control(&self) -> PathBuf {
        serapis_cli::commands::control_path_for_data_dir(&self.data_dir)
    }

    fn launch(&mut self, ctx: &egui::Context) {
        if self.package.trim().is_empty() {
            return;
        }
        self.launch_queue
            .push_back(std::mem::take(&mut self.package));
        self.message = "launch queued".to_owned();
        ctx.request_repaint();
    }

    fn start_next_launch(&mut self, ctx: &egui::Context) {
        if self.launch_pending.is_some() {
            return;
        }
        let Some(package) = self.launch_queue.pop_front() else {
            return;
        };
        if self.guest_windows.is_none() {
            match crate::native::guest_windows() {
                Ok(windows) => self.guest_windows = Some(windows),
                Err(error) => {
                    let message = format!("cannot enumerate guest scanouts: {error}");
                    if self.message != message {
                        eprintln!("{message}");
                        self.message = message;
                    }
                    self.launch_queue.push_front(package);
                    return;
                }
            }
        }
        let Some(scanout_limit) = self.guest_windows.as_ref().map(Vec::len) else {
            self.launch_queue.push_front(package);
            return;
        };
        let Some(slot) = self.registry.next_free_slot_within(scanout_limit).cloned() else {
            self.message = "no free display scanout remains in this session".to_owned();
            if self.registry.tasks().count() < scanout_limit {
                self.launch_queue.push_front(package);
            }
            return;
        };
        let control = self.control();
        let display_id = slot.display_id;
        let request = serapis_cli::commands::launch_request(1, &package, Some(display_id));
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_ctx = ctx.clone();
        eprintln!("shell launch worker started for {package} on display {display_id}");
        std::thread::spawn(move || {
            let result = match serapis_cli::client::call(&control, &request) {
                Ok(response) if response.ok => parse_launch_task_id(response.result.as_deref()),
                Ok(response) => Err(response.error.unwrap_or_else(|| "launch failed".to_owned())),
                Err(error) => Err(error.to_string()),
            };
            let _ = sender.send(LaunchOutcome {
                package,
                display_id,
                result,
            });
            worker_ctx.request_repaint();
        });
        self.launch_pending = Some(receiver);
        self.message = format!("launching on display {display_id}...");
    }

    fn poll_launch(&mut self) {
        let outcome = match self
            .launch_pending
            .as_ref()
            .map(|receiver| receiver.try_recv())
        {
            Some(Ok(outcome)) => outcome,
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => return,
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.launch_pending = None;
                self.message = "the launch worker stopped before answering".to_owned();
                return;
            }
        };
        self.launch_pending = None;
        match outcome.result {
            Ok(Some(task_id)) => {
                match self
                    .registry
                    .register(task_id, &outcome.package, outcome.display_id)
                {
                    Ok(_) => {
                        eprintln!(
                            "registered {} as task {task_id} on display {}",
                            outcome.package, outcome.display_id
                        );
                        self.message = format!(
                            "launched {} as task {task_id} on display {}",
                            outcome.package, outcome.display_id
                        );
                        self.attach_errors.remove(&task_id);
                    }
                    Err(error) => {
                        eprintln!("registration failed: {error}");
                        self.message = error.to_string();
                    }
                }
            }
            Ok(None) => {
                eprintln!("launch returned no task_id for {}", outcome.package);
                self.message = format!(
                    "{} launched without a task_id; a newer guest agent is required",
                    outcome.package
                );
            }
            Err(error) => {
                eprintln!("launch failed for {}: {error}", outcome.package);
                self.message = error;
            }
        }
    }

    fn show_task_viewports(&self, ctx: &egui::Context) -> Vec<(u64, String, usize)> {
        let mut pending = Vec::new();
        for entry in self.registry.tasks() {
            if entry.state == crate::tasks::WindowState::Detached {
                continue;
            }
            pending.push((entry.task_id, entry.title.clone(), entry.scanout));
            let viewport = egui::ViewportId::from_hash_of(("serapis-task", entry.task_id));
            let title = entry.title.clone();
            ctx.show_viewport_immediate(
                viewport,
                egui::ViewportBuilder::default()
                    .with_title(title)
                    .with_inner_size([536.0, 960.0])
                    .with_min_inner_size([320.0, 480.0]),
                |ctx, _class| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.allocate_space(ui.available_size());
                    });
                },
            );
        }
        pending
    }

    fn try_attach_pending(&mut self, ctx: &egui::Context, tasks: &[(u64, String, usize)]) {
        if self.guest_windows.is_none()
            && self
                .registry
                .tasks()
                .any(|entry| entry.state == crate::tasks::WindowState::Pending)
        {
            match crate::native::guest_windows() {
                Ok(windows) => {
                    eprintln!("captured {} crosvm scanout windows", windows.len());
                    self.guest_windows = Some(windows);
                }
                Err(error) => eprintln!("guest window enumeration failed: {error}"),
            }
        }
        for (task_id, title, scanout) in tasks {
            if self
                .registry
                .task(*task_id)
                .is_some_and(|entry| entry.state != crate::tasks::WindowState::Pending)
            {
                continue;
            }
            let guest = match self
                .guest_windows
                .as_ref()
                .and_then(|windows| windows.get(*scanout))
                .copied()
            {
                Some(guest) => guest,
                None => {
                    self.attach_errors.insert(
                        *task_id,
                        "the requested crosvm scanout window is not present".to_owned(),
                    );
                    continue;
                }
            };
            match crate::native::attach(title, guest) {
                Ok(attachment) => {
                    if let Err(error) = self.registry.set_attached(
                        *task_id,
                        attachment.host_window,
                        attachment.guest_window,
                    ) {
                        self.attach_errors.insert(*task_id, error.to_string());
                        if let Err(detach) = attachment.detach() {
                            self.attach_errors
                                .insert(*task_id, format!("{error}; detach failed: {detach}"));
                        }
                    } else {
                        eprintln!(
                            "attached task {task_id} to host {} and guest {}",
                            attachment.host_window, attachment.guest_window
                        );
                        self.attached.insert(*task_id, attachment);
                        self.attach_errors.remove(task_id);
                    }
                }
                Err(error) => {
                    if self.attach_errors.get(task_id) != Some(&error.to_string()) {
                        eprintln!("attach failed for task {task_id}: {error}");
                    }
                    self.attach_errors.insert(*task_id, error.to_string());
                }
            }
        }
        if self
            .registry
            .tasks()
            .any(|entry| entry.state == crate::tasks::WindowState::Pending)
        {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn dispatch_focus(&mut self, ctx: &egui::Context, task_id: Option<u64>) {
        if self.focus_pending.is_some() {
            return;
        }
        let control = self.control();
        let request = serapis_cli::commands::focus_request(7, task_id);
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match serapis_cli::client::call(&control, &request) {
                Ok(response) if response.ok => parse_focus_state(response.result.as_deref()),
                Ok(response) => Err(response.error.unwrap_or_else(|| "focus failed".to_owned())),
                Err(error) => Err(error.to_string()),
            };
            let _ = sender.send(result);
            worker_ctx.request_repaint();
        });
        self.focus_pending = Some((task_id, receiver));
    }

    fn activate_task(&mut self, task_id: u64) {
        let Some((host, guest)) = self
            .registry
            .task(task_id)
            .and_then(|entry| entry.host_window.zip(entry.guest_window))
        else {
            return;
        };
        if let Err(error) = crate::native::activate_window(host, guest) {
            let message = format!("cannot activate task {task_id}: {error}");
            if self.message != message {
                eprintln!("{message}");
                self.message = message;
            }
        }
    }

    fn poll_focus(&mut self, ctx: &egui::Context) {
        let outcome = match self
            .focus_pending
            .as_ref()
            .map(|(_, receiver)| receiver.try_recv())
        {
            Some(Ok(outcome)) => outcome,
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => return,
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                self.focus_pending = None;
                self.message = "the focus worker stopped before answering".to_owned();
                return;
            }
        };
        let (requested, _) = self.focus_pending.take().unwrap_or((None, {
            let (_, receiver) = std::sync::mpsc::channel();
            receiver
        }));
        match outcome {
            Ok(state) => {
                if let Some(task_id) = requested {
                    if let Some(FocusAction::ActivateHost(task)) =
                        self.focus.focus_confirmed(state.task_id)
                    {
                        self.activate_task(task);
                    }
                    if let Some(guest) = self
                        .registry
                        .task(task_id)
                        .and_then(|entry| entry.guest_window)
                    {
                        if let Err(error) = crate::native::focus_child(guest) {
                            eprintln!("keyboard focus handoff failed for task {task_id}: {error}");
                        }
                    }
                } else {
                    let host_changed = self.focus.host_task() != Some(state.task_id);
                    if let Some(FocusAction::ActivateHost(task)) =
                        self.focus.guest_reported(state.task_id, host_changed)
                    {
                        self.activate_task(task);
                    }
                }
            }
            Err(error) => {
                let message = format!("focus sync failed: {error}");
                if self.message != message {
                    eprintln!("{message}");
                    self.message = message;
                }
            }
        }
        ctx.request_repaint();
    }

    fn sync_focus(&mut self, ctx: &egui::Context) {
        self.poll_focus(ctx);
        let foreground = crate::native::foreground_window();
        if foreground != self.last_foreground && self.focus_pending.is_none() {
            self.last_foreground = foreground;
            if let Some(handle) = foreground {
                let task = self
                    .registry
                    .tasks()
                    .find(|entry| entry.host_window == Some(handle))
                    .map(|entry| entry.task_id);
                if let Some(task_id) = task {
                    if let Some(FocusAction::SendFocus(target)) =
                        self.focus.foreground_changed(task_id)
                    {
                        if let Some(guest) = self
                            .registry
                            .task(task_id)
                            .and_then(|entry| entry.guest_window)
                        {
                            if let Err(error) = crate::native::focus_child(guest) {
                                eprintln!(
                                    "keyboard focus handoff failed for task {task_id}: {error}"
                                );
                            }
                        }
                        self.dispatch_focus(ctx, Some(target));
                    }
                }
            }
        }
        let has_attached = self
            .registry
            .tasks()
            .any(|entry| entry.state == crate::tasks::WindowState::Attached);
        if has_attached {
            if self.focus_pending.is_none()
                && self.last_focus_poll.elapsed() >= Duration::from_millis(700)
            {
                self.last_focus_poll = Instant::now();
                self.dispatch_focus(ctx, None);
            }
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn cleanup_tasks(&mut self) {
        for (_, attachment) in self.attached.drain() {
            if let Err(error) = attachment.detach() {
                self.message = format!("task window detach failed: {error}");
            }
        }
        self.registry.clear();
        self.attach_errors.clear();
        self.guest_windows = None;
        self.focus = FocusCoordinator::default();
        self.focus_pending = None;
        self.last_foreground = None;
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
        self.poll_launch();
        self.start_next_launch(ctx);
        let tasks = self.show_task_viewports(ctx);
        self.try_attach_pending(ctx, &tasks);
        self.sync_focus(ctx);
        if self.launch_pending.is_some() || !self.launch_queue.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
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
