//! The one host window: the guest surface plus pointer mapping.

/// Guest surface size the window maps onto. This is the `--gpu` window size
/// (`displays=[[mode=windowed[720,1280]]]`), not the profile resolution: the `phone` profile is
/// 1080x2400, and deriving the surface from the profile is part of the shell transport work.
pub const GUEST_WIDTH: u16 = 720;
pub const GUEST_HEIGHT: u16 = 1280;

/// Default landscape launcher window size.
pub const LAUNCHER_DEFAULT_SIZE: [f32; 2] = [1024.0, 680.0];
/// Minimum landscape launcher window size, narrow enough for snapped layouts.
pub const LAUNCHER_MIN_SIZE: [f32; 2] = [640.0, 520.0];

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

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use serapis_agent_protocol::rpc::parse_launch_task_id;
use serapis_agent_protocol::window::{
    AppIcon, CloseState, FocusState, ResizeState, parse_app_icon, parse_close_state,
    parse_focus_state, parse_resize_state,
};
use serapis_cli::image_setup::{self, ImageStatus, SetupError, SetupPhase, SetupProgress};
use serapis_core::session::{SessionConfig, SessionRecord, config_path, state_path};
use serapis_core::state::State;
use serapis_provision::channel_v2::{
    ChannelV2Manifest, DEFAULT_CHANNEL_V2_MANIFEST_URL, DownloadError, ManifestError,
    download_resumable_with_progress, verify_file,
};

use crate::adb_client::{self, AdbDevice, AdbError, PhoneApp};
use crate::apk_dedup::ApkDedup;
use crate::audio_volume::{self, AudioVolumeError};
use crate::image_store::{
    ImageImportError, ImageImportOutcome, delete_image_files, format_freed_bytes, has_local_image,
    image_file_sizes, image_usage, import_image_with_progress, pick_image_file,
};
use crate::launcher::{
    DiagnosticsOutput, LauncherCommand, LauncherPhase, PreflightSummary, cli_command_spec,
    current_target_os, folder_open_command, is_apk_path, parse_app_list, parse_diagnostics_output,
};
use crate::launcher_settings::{LauncherMode, LauncherSettings, validate_channel_manifest_url};
use crate::launcher_ui::{
    AdbConnectionMode, ImageTransferKind, ImageTransferProgress, LauncherIntent, LauncherTab,
    LauncherView,
};
use crate::native::Attachment;
use crate::phone_setup::{
    PhoneToolsProgress, pick_phone_tools_folder, setup_phone_tools, validate_tools_folder,
};
use crate::phone_tools::{ToolKind, ToolStatus, probe_phone_tools_in_dir};
use crate::scrcpy_runner::{self, ScrcpyOrchestrator};
use crate::shortcuts::{ShortcutLocation, ShortcutManifest};
use crate::shortcuts_win::{self, ShortcutApplyOutcome, ShortcutFsError};
use crate::single_instance::IpcCommand;
use crate::tasks::{
    BASE_DPI, FocusAction, FocusCoordinator, RESIZE_DEBOUNCE_MS, ResizeTarget, ResizeTracker,
    TaskRegistry,
};

const MAX_RESIZE_RETRIES: u8 = 2;
const PENDING_PHONE_LAUNCH_TIMEOUT: Duration = Duration::from_secs(60);

fn resize_retry_allowed(attempts: u8) -> bool {
    attempts < MAX_RESIZE_RETRIES
}

struct LaunchOutcome {
    package: String,
    display_id: u32,
    result: Result<Option<u64>, String>,
}

type FocusResult = Result<FocusState, String>;
type PendingFocus = (Option<u64>, std::sync::mpsc::Receiver<FocusResult>);
type IconOutcome = Result<AppIcon, String>;

#[derive(Debug)]
enum LauncherEvent {
    Preflight(PreflightSummary),
    Start(Result<(), String>),
    Stop(Result<(), String>),
    Apps(Result<Vec<String>, String>),
    Install(Result<String, String>),
    Diagnostics(Result<DiagnosticsOutput, String>),
    PhoneTools((ToolStatus, ToolStatus)),
    PhoneToolsProgress(PhoneToolsProgress),
    PhoneToolsSetup(Result<(PathBuf, ToolStatus, ToolStatus), String>),
    PhoneToolsFolderPicked(Result<Option<PathBuf>, String>),
    AdbDevices(Result<Vec<AdbDevice>, AdbError>),
    AdbPair(Result<String, AdbError>),
    AdbConnect(Result<String, AdbError>),
    AdbDisconnect(Result<String, AdbError>),
    PhoneApps {
        serial: String,
        result: Result<Vec<PhoneApp>, AdbError>,
    },
    PhoneInstall(Result<String, AdbError>),
    AudioVolume(Result<u8, AudioVolumeError>),
    AudioVolumeSet(Result<(), AudioVolumeError>),
    ImageDownload(ImageDownloadResult),
    ImageTransferProgress(ImageTransferProgress),
    ImageImport(ImageImportResult),
    ApkPicked(Result<Option<PathBuf>, String>),
    Shortcuts(ShortcutJobEvent),
}

#[derive(Debug)]
enum ShortcutJobKind {
    PhonePin {
        package: String,
        location: ShortcutLocation,
        pinned: bool,
    },
    AospSync,
    AospCleanup,
}

#[derive(Debug)]
struct ShortcutJobEvent {
    kind: ShortcutJobKind,
    result: Result<ShortcutApplyOutcome, ShortcutFsError>,
}

#[derive(Debug, Clone)]
struct PendingLaunchApp {
    package: String,
    backend: LauncherMode,
    started: Instant,
}

#[derive(Debug)]
enum ImageDownloadResult {
    Present,
    Ready,
    Cancelled(String),
    Failed { label: String, detail: String },
}

#[derive(Debug)]
enum ImageImportResult {
    Imported(ImageImportOutcome),
    Cancelled(String),
    Failed { label: String, detail: String },
}

#[derive(Debug)]
struct ResizeJob {
    control: PathBuf,
    task_id: u64,
    display_id: u32,
    target: ResizeTarget,
    ctx: egui::Context,
}

#[derive(Debug)]
struct ResizeOutcome {
    task_id: u64,
    display_id: u32,
    target: ResizeTarget,
    result: Result<ResizeState, String>,
}

#[derive(Debug)]
struct CloseOutcome {
    result: Result<CloseState, String>,
    fallback: bool,
}

#[derive(Debug)]
struct ResizeWorker {
    sender: std::sync::mpsc::Sender<ResizeJob>,
    receiver: std::sync::mpsc::Receiver<ResizeOutcome>,
}

/// One persistent non-blocking worker for resize RPCs; the UI thread only sends and polls.
fn spawn_resize_worker() -> ResizeWorker {
    let (sender, jobs) = std::sync::mpsc::channel::<ResizeJob>();
    let (outcomes, receiver) = std::sync::mpsc::channel::<ResizeOutcome>();
    std::thread::spawn(move || {
        while let Ok(job) = jobs.recv() {
            let result = match serapis_cli::commands::resize_request(
                8,
                job.task_id,
                job.target.width,
                job.target.height,
                job.target.dpi,
            ) {
                Ok(request) => match serapis_cli::client::call(&job.control, &request) {
                    Ok(response) if response.ok => parse_resize_state(response.result.as_deref()),
                    Ok(response) => {
                        Err(response.error.unwrap_or_else(|| "resize failed".to_owned()))
                    }
                    Err(error) => Err(error.to_string()),
                },
                Err(error) => Err(error),
            };
            let _ = outcomes.send(ResizeOutcome {
                task_id: job.task_id,
                display_id: job.display_id,
                target: job.target,
                result,
            });
            job.ctx.request_repaint();
        }
    });
    ResizeWorker { sender, receiver }
}

/// The shell app: a management window plus one native viewport per shell-launched task.
#[derive(Debug)]
pub struct App {
    data_dir: PathBuf,
    settings: LauncherSettings,
    theme_applied: bool,
    dark: bool,
    state: Option<SessionRecord>,
    profile: Option<String>,
    package: String,
    message: String,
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
    resize: ResizeTracker,
    resize_worker: ResizeWorker,
    resize_in_flight: HashSet<u64>,
    resize_retries: HashMap<u64, u8>,
    resize_clock: Instant,
    child_sizes: HashMap<u64, (i32, i32)>,
    closing: HashSet<u64>,
    close_pending: HashMap<u64, std::sync::mpsc::Receiver<CloseOutcome>>,
    focus_handoff: Option<u64>,
    /// Taskbar icons created for task windows; the shell is their only owner.
    icons: HashMap<u64, crate::native::IconHandle>,
    icon_pending: HashMap<u64, std::sync::mpsc::Receiver<IconOutcome>>,
    launcher: LauncherView,
    launcher_events: std::sync::mpsc::Sender<LauncherEvent>,
    launcher_receiver: std::sync::mpsc::Receiver<LauncherEvent>,
    launcher_polled: Instant,
    apk_dedup: ApkDedup,
    install_in_flight: Option<String>,
    ipc_receiver: Option<std::sync::mpsc::Receiver<IpcCommand>>,
    logs_notifier_active: bool,
    image_check_running: bool,
    phone_tools_running: bool,
    phone_tools_setup_cancel: Option<Arc<AtomicBool>>,
    phone_tools_picker_running: bool,
    image_transfer_cancel: Option<Arc<AtomicBool>>,
    audio_volume_started: bool,
    apk_picker_running: bool,
    last_launch_error: Option<String>,
    last_runtime_log: Option<String>,
    scrcpy: ScrcpyOrchestrator,
    pending_launch_app: Option<PendingLaunchApp>,
}

impl Default for App {
    fn default() -> Self {
        Self::with_launches(serapis_cli::commands::default_data_dir(), Vec::new())
    }
}

impl App {
    pub fn with_launches(data_dir: PathBuf, launches: Vec<String>) -> Self {
        Self::with_launches_and_apk(data_dir, launches, None)
    }

    pub fn with_launches_and_apk(
        data_dir: PathBuf,
        launches: Vec<String>,
        install_apk: Option<PathBuf>,
    ) -> Self {
        Self::with_ipc_receiver(data_dir, launches, install_apk, None)
    }

    pub fn with_ipc_receiver(
        data_dir: PathBuf,
        launches: Vec<String>,
        install_apk: Option<PathBuf>,
        ipc_receiver: Option<std::sync::mpsc::Receiver<IpcCommand>>,
    ) -> Self {
        Self::with_ipc_receiver_and_setup(data_dir, launches, install_apk, ipc_receiver, false)
    }

    pub fn with_ipc_receiver_and_setup(
        data_dir: PathBuf,
        launches: Vec<String>,
        install_apk: Option<PathBuf>,
        ipc_receiver: Option<std::sync::mpsc::Receiver<IpcCommand>>,
        setup: bool,
    ) -> Self {
        Self::with_ipc_receiver_setup_and_launch(
            data_dir,
            launches,
            install_apk,
            ipc_receiver,
            setup,
            None,
            None,
        )
    }

    pub fn with_ipc_receiver_setup_and_launch(
        data_dir: PathBuf,
        launches: Vec<String>,
        install_apk: Option<PathBuf>,
        ipc_receiver: Option<std::sync::mpsc::Receiver<IpcCommand>>,
        setup: bool,
        launch_app: Option<String>,
        launch_backend: Option<LauncherMode>,
    ) -> Self {
        let (launcher_events, launcher_receiver) = std::sync::mpsc::channel();
        let settings = LauncherSettings::load(&data_dir);
        let mut launcher = LauncherView::default();
        let effective_mode = if launch_app.is_some() {
            launch_backend.unwrap_or(settings.mode)
        } else {
            settings.mode
        };
        launcher.mode = settings.mode;
        launcher.setup_choice = settings.mode;
        launcher.setup_active = setup;
        launcher.data_dir_label = display_data_dir(&data_dir);
        launcher.phone_tools_dir_input = settings
            .phone_tools_dir
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        match ShortcutManifest::load(&data_dir) {
            Ok(manifest) => launcher.pinned_shortcuts = manifest.entries,
            Err(error) => crate::shell_log!("shortcut manifest load failed: {error}"),
        }
        let pending_launch_app = launch_app.map(|package| PendingLaunchApp {
            package,
            backend: effective_mode,
            started: Instant::now(),
        });
        if let Err(error) = image_setup::recover_stale_staging(&data_dir) {
            crate::shell_log!("image staging recovery failed: {error}");
        }
        let mut app = Self {
            data_dir,
            settings,
            theme_applied: false,
            dark: true,
            state: None,
            profile: None,
            package: String::new(),
            message: String::new(),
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
            resize: ResizeTracker::default(),
            resize_worker: spawn_resize_worker(),
            resize_in_flight: HashSet::new(),
            resize_retries: HashMap::new(),
            resize_clock: Instant::now(),
            child_sizes: HashMap::new(),
            closing: HashSet::new(),
            close_pending: HashMap::new(),
            focus_handoff: None,
            icons: HashMap::new(),
            icon_pending: HashMap::new(),
            launcher,
            launcher_events,
            launcher_receiver,
            launcher_polled: Instant::now(),
            apk_dedup: ApkDedup::default(),
            install_in_flight: None,
            ipc_receiver,
            logs_notifier_active: false,
            image_check_running: false,
            phone_tools_running: false,
            phone_tools_setup_cancel: None,
            phone_tools_picker_running: false,
            image_transfer_cancel: None,
            audio_volume_started: false,
            apk_picker_running: false,
            last_launch_error: None,
            last_runtime_log: None,
            scrcpy: ScrcpyOrchestrator::new(),
            pending_launch_app,
        };
        app.refresh_image_usage();
        if let Some(path) = install_apk {
            app.queue_apk_request(path, "startup");
        }
        app
    }

    fn queue_apk_request(&mut self, path: PathBuf, source: &str) {
        if !is_apk_path(&path) {
            let message = format!("{} is not an APK", path.display());
            self.report_error("Action failed", message);
            return;
        }
        if self.launcher.busy.install {
            crate::shell_log!(
                "APK request ignored ({source}, install in progress): {}",
                path.display()
            );
            return;
        }
        if !self.apk_dedup.accept(&path, Instant::now()) {
            crate::shell_log!(
                "APK request ignored ({source}, duplicate): {}",
                path.display()
            );
            self.message = "Duplicate APK ignored".to_owned();
            return;
        }
        self.launcher.install_path = path.display().to_string();
        self.message = "APK queued".to_owned();
        crate::shell_log!("APK queued ({source}): {}", path.display());
    }

    fn refresh_image_usage(&mut self) {
        match image_usage(&self.data_dir) {
            Ok(usage) => {
                self.launcher.image_bytes = usage.bytes;
                self.launcher.image_files = image_file_sizes(&self.data_dir).unwrap_or_default();
                self.launcher.image_ready =
                    image_setup::image_status(&self.data_dir) == ImageStatus::Ready;
                self.launcher.image_error = None;
            }
            Err(error) => {
                crate::shell_log!("image usage check failed: {error}");
                self.launcher.image_files.clear();
                self.launcher.image_error = Some(error.to_string());
                self.report_error("Action failed", error.to_string());
            }
        }
    }

    fn persist_mode(&mut self, mode: LauncherMode) -> bool {
        let previous = self.settings.mode;
        self.settings.mode = mode;
        match self.settings.save(&self.data_dir) {
            Ok(()) => {
                crate::shell_log!("launcher mode saved: {}", mode.as_str());
                true
            }
            Err(error) => {
                self.settings.mode = previous;
                crate::shell_log!("launcher mode save failed: {error}");
                self.report_error("Save failed", format!("cannot save launcher mode: {error}"));
                false
            }
        }
    }

    fn finish_setup(&mut self, ctx: &egui::Context, mode: LauncherMode) {
        if !self.persist_mode(mode) {
            return;
        }
        self.launcher.mode = mode;
        self.launcher.setup_choice = mode;
        self.launcher.setup_active = false;
        self.launcher.tab = LauncherTab::Home;
        self.message = match mode {
            LauncherMode::CustomAosp => "Setup complete".to_owned(),
            LauncherMode::MyPhone => "Phone mode active".to_owned(),
        };
        self.refresh_image_usage();
        if mode == LauncherMode::MyPhone {
            self.cleanup_aosp_shortcuts(ctx);
        }
        if mode == LauncherMode::CustomAosp && !has_local_image(&self.data_dir) {
            self.start_image_download(ctx);
        }
        ctx.request_repaint();
    }

    fn set_mode(&mut self, ctx: &egui::Context, mode: LauncherMode) {
        if mode == self.launcher.mode {
            self.launcher.setup_choice = mode;
            return;
        }
        let previous = self.launcher.mode;
        if !self.persist_mode(mode) {
            ctx.request_repaint();
            return;
        }
        self.launcher.mode = mode;
        self.launcher.setup_choice = mode;
        self.package.clear();
        if previous == LauncherMode::CustomAosp && mode == LauncherMode::MyPhone {
            self.cleanup_aosp_shortcuts(ctx);
        }
        if mode == LauncherMode::CustomAosp && !has_local_image(&self.data_dir) {
            self.start_image_download(ctx);
        }
        ctx.request_repaint();
    }

    fn delete_image(&mut self, ctx: &egui::Context) {
        if self.launcher.phase != LauncherPhase::Stopped {
            crate::shell_log!("image delete refused while session is active");
            self.report_error("Action failed", "Stop session first");
            self.launcher.image_confirm = false;
            ctx.request_repaint();
            return;
        }
        if self.image_check_running || self.image_transfer_cancel.is_some() {
            crate::shell_log!("image delete refused while image setup is running");
            self.report_error("Action failed", "Stop image setup first");
            self.launcher.image_confirm = false;
            ctx.request_repaint();
            return;
        }
        match delete_image_files(&self.data_dir) {
            Ok(outcome) => {
                if outcome.freed_bytes > 0 {
                    crate::shell_log!("image deleted: {}", format_freed_bytes(outcome.freed_bytes));
                }
                match outcome.error {
                    Some(error) => {
                        crate::shell_log!("image delete incomplete: {error}");
                        let message = if outcome.freed_bytes > 0 {
                            format!("Partial delete: {error}")
                        } else {
                            error.to_string()
                        };
                        self.report_error("Delete failed", message);
                    }
                    None => {
                        self.message = "Image deleted".to_owned();
                    }
                }
            }
            Err(error) => {
                crate::shell_log!("image delete failed: {error}");
                self.report_error("Delete failed", error.to_string());
            }
        }
        self.launcher.image_confirm = false;
        self.launcher.channel_error = None;
        self.launcher.image_import_error = None;
        self.refresh_image_usage();
        if !has_local_image(&self.data_dir) {
            self.cleanup_aosp_shortcuts(ctx);
        }
        ctx.request_repaint();
    }

    fn refresh_phone_tools(&mut self, ctx: &egui::Context) {
        if self.phone_tools_running {
            return;
        }
        self.phone_tools_running = true;
        self.launcher.adb_status = None;
        self.launcher.scrcpy_status = None;
        self.launcher.adb_devices_loaded = false;
        self.launcher.adb_error = None;
        crate::shell_log!("checking configured phone tools");
        let custom_dir = self.settings.phone_tools_dir.clone();
        self.spawn_launcher_job(ctx, move || {
            LauncherEvent::PhoneTools(probe_phone_tools_in_dir(custom_dir.as_deref()))
        });
    }

    fn apply_phone_tools_status(&mut self, adb: ToolStatus, scrcpy: ToolStatus) {
        if matches!(&adb, ToolStatus::Ready { .. }) {
            self.launcher.adb_devices_loaded = false;
        } else {
            self.launcher.adb_devices.clear();
            self.launcher.adb_selected_serial = None;
            self.launcher.adb_busy = false;
            self.launcher.adb_error = None;
            self.launcher.phone_apps.clear();
            self.launcher.phone_apps_loading = false;
            self.launcher.phone_apps_error = None;
        }
        self.launcher.adb_status = Some(adb);
        self.launcher.scrcpy_status = Some(scrcpy);
    }

    fn refresh_adb_devices(&mut self, ctx: &egui::Context) {
        if self.launcher.adb_busy {
            return;
        }
        self.launcher.adb_busy = true;
        self.launcher.adb_error = None;
        let custom_dir = self.settings.phone_tools_dir.clone();
        crate::shell_log!("refreshing ADB devices");
        self.spawn_launcher_job(ctx, move || {
            let result = adb_client::resolve_adb_path(custom_dir.as_deref())
                .and_then(|adb| adb_client::list_devices(&adb));
            LauncherEvent::AdbDevices(result)
        });
    }

    fn connect_phone(&mut self, ctx: &egui::Context, host_port: String) {
        if self.launcher.adb_busy {
            return;
        }
        self.launcher.adb_busy = true;
        self.launcher.adb_error = None;
        self.message = "Connecting...".to_owned();
        let host_port = host_port.trim().to_owned();
        let custom_dir = self.settings.phone_tools_dir.clone();
        crate::shell_log!("ADB connect requested");
        self.spawn_launcher_job(ctx, move || {
            let result = adb_client::resolve_adb_path(custom_dir.as_deref())
                .and_then(|adb| adb_client::connect_device(&adb, &host_port));
            LauncherEvent::AdbConnect(result)
        });
    }

    fn pair_phone(&mut self, ctx: &egui::Context, host_port: String, code: String) {
        if self.launcher.adb_busy {
            return;
        }
        self.launcher.adb_busy = true;
        self.launcher.adb_error = None;
        self.message = "Pairing...".to_owned();
        let host_port = host_port.trim().to_owned();
        let code = code.trim().to_owned();
        let custom_dir = self.settings.phone_tools_dir.clone();
        crate::shell_log!("ADB pair requested");
        self.spawn_launcher_job(ctx, move || {
            let result = adb_client::resolve_adb_path(custom_dir.as_deref())
                .and_then(|adb| adb_client::pair_device(&adb, &host_port, &code));
            LauncherEvent::AdbPair(result)
        });
    }

    fn disconnect_phone(&mut self, ctx: &egui::Context, serial: String) {
        if self.launcher.adb_busy {
            return;
        }
        self.launcher.adb_busy = true;
        self.launcher.adb_error = None;
        self.message = "Disconnecting...".to_owned();
        let serial = serial.trim().to_owned();
        let custom_dir = self.settings.phone_tools_dir.clone();
        crate::shell_log!("ADB disconnect requested");
        self.spawn_launcher_job(ctx, move || {
            let result = adb_client::resolve_adb_path(custom_dir.as_deref())
                .and_then(|adb| adb_client::disconnect_device(&adb, &serial));
            LauncherEvent::AdbDisconnect(result)
        });
    }

    fn select_adb_device(&mut self, ctx: &egui::Context, serial: String) {
        if self.launcher.adb_selected_serial.as_deref() == Some(serial.as_str()) {
            return;
        }
        let Some(device) = self
            .launcher
            .adb_devices
            .iter()
            .find(|device| device.serial == serial)
            .cloned()
        else {
            return;
        };
        self.launcher.adb_selected_serial = Some(device.serial.clone());
        self.launcher.phone_apps.clear();
        self.launcher.phone_apps_error = None;
        self.launcher.phone_apps_loading = false;
        self.launcher.adb_error = None;
        if device.is_connected() {
            self.refresh_phone_apps(ctx);
        }
        ctx.request_repaint();
    }

    fn refresh_phone_apps(&mut self, ctx: &egui::Context) {
        if self.launcher.phone_apps_loading {
            return;
        }
        let Some(device) = self.launcher.selected_connected_device().cloned() else {
            self.launcher.phone_apps.clear();
            self.launcher.phone_apps_error = None;
            return;
        };
        self.launcher.phone_apps_loading = true;
        self.launcher.phone_apps_error = None;
        let serial = device.serial;
        let custom_dir = self.settings.phone_tools_dir.clone();
        crate::shell_log!("refreshing phone apps");
        self.spawn_launcher_job(ctx, move || {
            let result = adb_client::resolve_adb_path(custom_dir.as_deref())
                .and_then(|adb| adb_client::list_user_packages(&adb, &serial));
            LauncherEvent::PhoneApps { serial, result }
        });
    }

    fn refresh_audio_volume(&mut self, ctx: &egui::Context) {
        crate::shell_log!("checking host playback volume");
        self.spawn_launcher_job(ctx, || {
            let result = audio_volume::current_volume();
            LauncherEvent::AudioVolume(result)
        });
    }

    fn set_audio_volume(&mut self, ctx: &egui::Context, percent: u8) {
        let percent = percent.min(100);
        self.launcher.audio_volume = percent;
        crate::shell_log!("setting host playback volume: {percent}%");
        self.spawn_launcher_job(ctx, move || {
            let result = audio_volume::set_volume(percent);
            LauncherEvent::AudioVolumeSet(result)
        });
    }

    fn report_error(&mut self, title: impl Into<String>, message: impl Into<String>) {
        let title = title.into();
        let message = message.into();
        crate::shell_log!("{title}: {message}");
        self.launcher.open_error_dialog(title, message);
    }

    fn log_runtime_error(&mut self, message: &str) {
        if self.last_runtime_log.as_deref() != Some(message) {
            crate::shell_log!("{message}");
            self.last_runtime_log = Some(message.to_owned());
        }
    }

    fn sync_scrcpy_windows(&mut self) {
        let windows = self.scrcpy.windows();
        if self.launcher.active_phone_windows.as_slice() != windows {
            self.launcher.active_phone_windows = windows.to_vec();
        }
    }

    fn set_phone_shortcut(
        &mut self,
        ctx: &egui::Context,
        package: String,
        label: String,
        location: ShortcutLocation,
        pinned: bool,
    ) {
        crate::shell_log!(
            "shortcut {} requested: {package} ({})",
            if pinned { "pin" } else { "unpin" },
            location.as_str()
        );
        let data_dir = self.data_dir.clone();
        let kind = ShortcutJobKind::PhonePin {
            package: package.clone(),
            location,
            pinned,
        };
        self.spawn_launcher_job(ctx, move || {
            let result =
                shortcuts_win::set_phone_shortcut(&data_dir, location, &package, &label, pinned);
            LauncherEvent::Shortcuts(ShortcutJobEvent { kind, result })
        });
    }

    fn sync_aosp_shortcuts(&mut self, ctx: &egui::Context) {
        if !shortcuts_win::is_supported() {
            crate::shell_log!("AOSP shortcut sync skipped: Windows only");
            return;
        }
        let apps = aosp_shortcut_desired_apps(&self.launcher.apps);
        crate::shell_log!("syncing {} AOSP Start Menu shortcuts", apps.len());
        let data_dir = self.data_dir.clone();
        self.spawn_launcher_job(ctx, move || {
            let desired: Vec<(&str, &str)> = apps
                .iter()
                .map(|(package, label)| (package.as_str(), label.as_str()))
                .collect();
            let result = shortcuts_win::sync_aosp_shortcuts(&data_dir, &desired);
            LauncherEvent::Shortcuts(ShortcutJobEvent {
                kind: ShortcutJobKind::AospSync,
                result,
            })
        });
    }

    fn cleanup_aosp_shortcuts(&mut self, ctx: &egui::Context) {
        if !shortcuts_win::is_supported() {
            crate::shell_log!("AOSP shortcut cleanup skipped: Windows only");
            return;
        }
        crate::shell_log!("cleaning up Custom AOSP Start Menu shortcuts");
        let data_dir = self.data_dir.clone();
        self.spawn_launcher_job(ctx, move || {
            let result = shortcuts_win::cleanup_aosp_shortcuts(&data_dir);
            LauncherEvent::Shortcuts(ShortcutJobEvent {
                kind: ShortcutJobKind::AospCleanup,
                result,
            })
        });
    }

    fn drive_pending_launch_app(&mut self, ctx: &egui::Context) {
        let Some(request) = self.pending_launch_app.clone() else {
            return;
        };
        if self.launcher.mode != request.backend {
            let previous = self.launcher.mode;
            if !self.persist_mode(request.backend) {
                self.pending_launch_app = None;
                ctx.request_repaint();
                return;
            }
            self.launcher.mode = request.backend;
            self.launcher.setup_choice = request.backend;
            if previous == LauncherMode::CustomAosp && request.backend == LauncherMode::MyPhone {
                self.cleanup_aosp_shortcuts(ctx);
            }
        }
        match request.backend {
            LauncherMode::CustomAosp => match self.launcher.phase {
                LauncherPhase::Stopped | LauncherPhase::Error => {
                    if !self.launcher.busy.start_stop {
                        self.start_session(ctx);
                    }
                }
                LauncherPhase::Ready => {
                    self.pending_launch_app = None;
                    self.package = request.package;
                    self.launch(ctx);
                }
                LauncherPhase::Booting => {}
            },
            LauncherMode::MyPhone => {
                let timed_out = request.started.elapsed() >= PENDING_PHONE_LAUNCH_TIMEOUT;
                if self.launcher.adb_status.is_none() || self.launcher.scrcpy_status.is_none() {
                    if timed_out {
                        self.pending_launch_app = None;
                        self.report_error("Action failed", "Timed out");
                    }
                    return;
                }
                if !self.launcher.adb_ready() {
                    let label = match self.launcher.adb_status.as_ref() {
                        Some(status) => status.label(ToolKind::Adb).to_owned(),
                        None => return,
                    };
                    self.pending_launch_app = None;
                    self.report_error("Action failed", label);
                    return;
                }
                if !self.launcher.scrcpy_ready() {
                    let label = match self.launcher.scrcpy_status.as_ref() {
                        Some(status) => status.label(ToolKind::Scrcpy).to_owned(),
                        None => return,
                    };
                    self.pending_launch_app = None;
                    self.report_error("Action failed", label);
                    return;
                }
                if let Some(device) = self.launcher.selected_connected_device().cloned() {
                    self.pending_launch_app = None;
                    let label = crate::launcher_ui::display_app_label(&request.package);
                    self.launch_phone_app(ctx, device.serial, request.package, label);
                } else if self.launcher.adb_devices_loaded && !self.launcher.adb_busy {
                    self.pending_launch_app = None;
                    self.report_error("Action failed", "Device required");
                } else if timed_out {
                    self.pending_launch_app = None;
                    self.report_error("Action failed", "Timed out");
                }
            }
        }
    }

    fn launch_phone_app(
        &mut self,
        ctx: &egui::Context,
        serial: String,
        package: String,
        label: String,
    ) {
        let connected = self
            .launcher
            .adb_devices
            .iter()
            .any(|device| device.serial == serial && device.is_connected());
        if !connected {
            self.report_error("Action failed", "Device required");
            ctx.request_repaint();
            return;
        }
        let scrcpy_path =
            match scrcpy_runner::resolve_scrcpy_path(self.settings.phone_tools_dir.as_deref()) {
                Ok(path) => path,
                Err(error) => {
                    crate::shell_log!("scrcpy path resolution failed: {error}");
                    self.report_error("Action failed", error.to_string());
                    ctx.request_repaint();
                    return;
                }
            };
        let label = if label.trim().is_empty() {
            crate::launcher_ui::display_app_label(&package)
        } else {
            label
        };
        match self.scrcpy.launch(&scrcpy_path, &serial, &package, &label) {
            Ok(window) => {
                crate::shell_log!(
                    "scrcpy window {} launched for {} (media owner: {})",
                    window.id,
                    package,
                    window.is_media_owner
                );
                self.message = "Window launched".to_owned();
                self.sync_scrcpy_windows();
            }
            Err(error) => {
                crate::shell_log!("scrcpy launch failed for {package}: {error}");
                self.report_error("Action failed", error.to_string());
            }
        }
        ctx.request_repaint();
    }

    fn close_phone_window(&mut self, ctx: &egui::Context, id: u64) {
        match self.scrcpy.close(id) {
            Ok(()) => {
                crate::shell_log!("scrcpy window {id} closed");
                self.message = "Window closed".to_owned();
                self.sync_scrcpy_windows();
            }
            Err(error) => {
                crate::shell_log!("scrcpy close failed for window {id}: {error}");
                self.report_error("Action failed", error.to_string());
            }
        }
        ctx.request_repaint();
    }

    fn browse_apk(&mut self, ctx: &egui::Context) {
        if self.apk_picker_running {
            return;
        }
        self.apk_picker_running = true;
        let sender = self.launcher_events.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let event = LauncherEvent::ApkPicked(crate::image_store::pick_apk_file());
            if sender.send(event).is_err() {
                crate::shell_log!("APK picker result was not delivered");
            }
            ctx.request_repaint();
        });
    }

    fn set_adb_connection_mode(&mut self, ctx: &egui::Context, mode: AdbConnectionMode) {
        if self.launcher.adb_connection_mode == mode {
            return;
        }
        self.launcher.adb_connection_mode = mode;
        self.launcher.adb_error = None;
        let next = self
            .launcher
            .adb_devices
            .iter()
            .filter(|device| mode.matches_transport(device.transport))
            .find(|device| device.is_connected())
            .or_else(|| {
                self.launcher
                    .adb_devices
                    .iter()
                    .find(|device| mode.matches_transport(device.transport))
            })
            .map(|device| device.serial.clone());
        let next_connected = next
            .as_deref()
            .and_then(|serial| {
                self.launcher
                    .adb_devices
                    .iter()
                    .find(|device| device.serial == serial)
            })
            .is_some_and(AdbDevice::is_connected);
        let changed = self.launcher.adb_selected_serial != next;
        self.launcher.adb_selected_serial = next;
        if changed {
            self.launcher.phone_apps.clear();
            self.launcher.phone_apps_error = None;
            self.launcher.phone_apps_loading = false;
            if next_connected {
                self.refresh_phone_apps(ctx);
            }
        }
        ctx.request_repaint();
    }

    fn apply_phone_tools_dir(&mut self, ctx: &egui::Context, directory: PathBuf) {
        match validate_tools_folder(&directory) {
            Ok(()) => {
                let previous = self.settings.phone_tools_dir.clone();
                self.settings.phone_tools_dir = Some(directory.clone());
                match self.settings.save(&self.data_dir) {
                    Ok(()) => {
                        crate::shell_log!("phone tools folder saved");
                        self.launcher.phone_tools_dir_input = directory.display().to_string();
                        self.launcher.phone_tools_error = None;
                        self.launcher.adb_status = None;
                        self.launcher.scrcpy_status = None;
                        self.message = "Tools folder saved".to_owned();
                        self.refresh_phone_tools(ctx);
                    }
                    Err(error) => {
                        self.settings.phone_tools_dir = previous;
                        crate::shell_log!("phone tools folder save failed: {error}");
                        self.launcher.phone_tools_error = Some("Save failed".to_owned());
                        self.report_error(
                            "Save failed",
                            format!("cannot save tools folder: {error}"),
                        );
                    }
                }
            }
            Err(error) => {
                crate::shell_log!("phone tools folder rejected: {error}");
                self.launcher.phone_tools_error = Some(error.clone());
                self.report_error("Action failed", error);
            }
        }
        ctx.request_repaint();
    }

    fn locate_phone_tools_folder(&mut self, ctx: &egui::Context) {
        if self.phone_tools_picker_running {
            return;
        }
        self.phone_tools_picker_running = true;
        let sender = self.launcher_events.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let event = LauncherEvent::PhoneToolsFolderPicked(pick_phone_tools_folder());
            if sender.send(event).is_err() {
                crate::shell_log!("phone tools folder picker result was not delivered");
            }
            ctx.request_repaint();
        });
    }

    fn start_phone_tools_setup(&mut self, ctx: &egui::Context) {
        if self.phone_tools_setup_cancel.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.phone_tools_setup_cancel = Some(Arc::clone(&cancel));
        self.launcher.phone_tools_progress = Some(PhoneToolsProgress {
            downloaded_bytes: 0,
            total_bytes: None,
        });
        self.launcher.phone_tools_error = None;
        self.message.clear();
        crate::shell_log!("starting scrcpy v5.1 download");
        let sender = self.launcher_events.clone();
        let ctx = ctx.clone();
        let data_dir = self.data_dir.clone();
        std::thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress_ctx = ctx.clone();
            let result = setup_phone_tools(&data_dir, &cancel, move |progress| {
                if progress_sender
                    .send(LauncherEvent::PhoneToolsProgress(progress))
                    .is_err()
                {
                    crate::shell_log!("phone tools progress was not delivered");
                }
                progress_ctx.request_repaint();
            });
            let event = match result {
                Ok(directory) => {
                    let (adb, scrcpy) = probe_phone_tools_in_dir(Some(&directory));
                    LauncherEvent::PhoneToolsSetup(Ok((directory, adb, scrcpy)))
                }
                Err(error) => LauncherEvent::PhoneToolsSetup(Err(error)),
            };
            if sender.send(event).is_err() {
                crate::shell_log!("phone tools setup result was not delivered");
            }
            ctx.request_repaint();
        });
    }

    fn cancel_phone_tools_setup(&mut self) {
        if let Some(cancel) = &self.phone_tools_setup_cancel {
            cancel.store(true, Ordering::SeqCst);
            crate::shell_log!("phone tools setup cancel requested");
        }
    }

    fn start_image_download(&mut self, ctx: &egui::Context) {
        if self.image_check_running || self.image_transfer_cancel.is_some() {
            crate::shell_log!("image download already running");
            return;
        }
        let url = match validate_channel_manifest_url(DEFAULT_CHANNEL_V2_MANIFEST_URL) {
            Ok(url) => url,
            Err(error) => {
                crate::shell_log!("built-in channel manifest URL rejected: {error}");
                self.launcher.channel_error = Some("Channel invalid".to_owned());
                self.report_error(
                    "Action failed",
                    format!("built-in channel manifest URL rejected: {error}"),
                );
                return;
            }
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.image_transfer_cancel = Some(Arc::clone(&cancel));
        self.image_check_running = true;
        self.launcher.image_check_running = true;
        self.launcher.image_transfer = Some(ImageTransferProgress {
            kind: ImageTransferKind::Download,
            downloaded_bytes: 0,
            total_bytes: 0,
            cancellable: true,
        });
        self.launcher.channel_error = None;
        self.launcher.image_import_error = None;
        self.message = "Downloading...".to_owned();
        crate::shell_log!("starting channel v2 image setup");
        let sender = self.launcher_events.clone();
        let ctx = ctx.clone();
        let data_dir = self.data_dir.clone();
        std::thread::spawn(move || {
            if image_setup::image_status(&data_dir) == ImageStatus::Ready {
                if sender
                    .send(LauncherEvent::ImageDownload(ImageDownloadResult::Present))
                    .is_err()
                {
                    crate::shell_log!("image download result was not delivered");
                }
                ctx.request_repaint();
                return;
            }
            let manifest = match ChannelV2Manifest::load(&url) {
                Ok(manifest) => manifest,
                Err(error) => {
                    crate::shell_log!("channel manifest load failed: {error}");
                    let label = manifest_error_label(&error).to_owned();
                    let detail = error.to_string();
                    if sender
                        .send(LauncherEvent::ImageDownload(ImageDownloadResult::Failed {
                            label,
                            detail,
                        }))
                        .is_err()
                    {
                        crate::shell_log!("image download result was not delivered");
                    }
                    ctx.request_repaint();
                    return;
                }
            };
            if let Err(error) = image_setup::clean_start_floor(manifest.size)
                .and_then(|required| image_setup::check_space(&data_dir, required))
            {
                let label = setup_error_label(&error).to_owned();
                let detail = error.to_string();
                if sender
                    .send(LauncherEvent::ImageDownload(ImageDownloadResult::Failed {
                        label,
                        detail,
                    }))
                    .is_err()
                {
                    crate::shell_log!("image download result was not delivered");
                }
                ctx.request_repaint();
                return;
            }
            let target = data_dir
                .join("images")
                .join(format!("{}.zip", manifest.sha256));
            let mut archive_ready = false;
            if target.is_file() {
                let verify_event = ImageTransferProgress {
                    kind: ImageTransferKind::Verify,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    cancellable: true,
                };
                if sender
                    .send(LauncherEvent::ImageTransferProgress(verify_event))
                    .is_err()
                {
                    crate::shell_log!("image progress was not delivered");
                }
                ctx.request_repaint();
                match verify_file(&target, manifest.size, &manifest.sha256) {
                    Ok(()) => archive_ready = true,
                    Err(DownloadError::DigestMismatch) => {
                        if let Err(error) = std::fs::remove_file(&target) {
                            if error.kind() != std::io::ErrorKind::NotFound {
                                crate::shell_log!("cannot remove stale image: {error}");
                                let label = "Download failed".to_owned();
                                let detail = format!("cannot remove stale archive: {error}");
                                if sender
                                    .send(LauncherEvent::ImageDownload(
                                        ImageDownloadResult::Failed { label, detail },
                                    ))
                                    .is_err()
                                {
                                    crate::shell_log!("image download result was not delivered");
                                }
                                ctx.request_repaint();
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        crate::shell_log!("existing image verification failed: {error}");
                        let label = "Download failed".to_owned();
                        let detail = error.to_string();
                        if sender
                            .send(LauncherEvent::ImageDownload(ImageDownloadResult::Failed {
                                label,
                                detail,
                            }))
                            .is_err()
                        {
                            crate::shell_log!("image download result was not delivered");
                        }
                        ctx.request_repaint();
                        return;
                    }
                }
            }
            if !archive_ready {
                let progress_sender = sender.clone();
                let progress_ctx = ctx.clone();
                let cancel_for_download = Arc::clone(&cancel);
                let result = download_resumable_with_progress(
                    &manifest,
                    &target,
                    move |progress| {
                        let event = LauncherEvent::ImageTransferProgress(ImageTransferProgress {
                            kind: ImageTransferKind::Download,
                            downloaded_bytes: progress.downloaded_bytes,
                            total_bytes: progress.total_bytes,
                            cancellable: true,
                        });
                        if progress_sender.send(event).is_err() {
                            crate::shell_log!("image download progress was not delivered");
                        }
                        progress_ctx.request_repaint();
                    },
                    move || cancel_for_download.load(Ordering::SeqCst),
                );
                match result {
                    Ok(()) => {
                        crate::shell_log!("channel v2 image downloaded and verified");
                    }
                    Err(DownloadError::Cancelled) => {
                        crate::shell_log!("channel v2 image download cancelled");
                        let outcome =
                            ImageDownloadResult::Cancelled("Download cancelled".to_owned());
                        if sender.send(LauncherEvent::ImageDownload(outcome)).is_err() {
                            crate::shell_log!("image download result was not delivered");
                        }
                        ctx.request_repaint();
                        return;
                    }
                    Err(DownloadError::DigestMismatch) => {
                        crate::shell_log!("channel v2 image download failed: digest mismatch");
                        let outcome = ImageDownloadResult::Failed {
                            label: "SHA-256 mismatch".to_owned(),
                            detail: "the downloaded archive did not match the channel SHA-256"
                                .to_owned(),
                        };
                        if sender.send(LauncherEvent::ImageDownload(outcome)).is_err() {
                            crate::shell_log!("image download result was not delivered");
                        }
                        ctx.request_repaint();
                        return;
                    }
                    Err(error) => {
                        crate::shell_log!("channel v2 image download failed: {error}");
                        let outcome = ImageDownloadResult::Failed {
                            label: download_error_label(&error).to_owned(),
                            detail: error.to_string(),
                        };
                        if sender.send(LauncherEvent::ImageDownload(outcome)).is_err() {
                            crate::shell_log!("image download result was not delivered");
                        }
                        ctx.request_repaint();
                        return;
                    }
                }
            }
            let progress_sender = sender.clone();
            let progress_ctx = ctx.clone();
            let cancel_for_setup = Arc::clone(&cancel);
            let mut on_progress = move |progress: SetupProgress| {
                let event = LauncherEvent::ImageTransferProgress(transfer_from_setup(progress));
                if progress_sender.send(event).is_err() {
                    crate::shell_log!("image setup progress was not delivered");
                }
                progress_ctx.request_repaint();
            };
            let result = image_setup::assemble_from_archive(
                &data_dir,
                &target,
                &manifest.sha256,
                "phone",
                &|| cancel_for_setup.load(Ordering::SeqCst),
                &mut on_progress,
            );
            let outcome = match result {
                Ok(_) => {
                    crate::shell_log!("channel v2 image extracted, assembled, and ready");
                    ImageDownloadResult::Ready
                }
                Err(SetupError::Cancelled) => {
                    crate::shell_log!("channel v2 image setup cancelled");
                    ImageDownloadResult::Cancelled("Setup cancelled".to_owned())
                }
                Err(error) => {
                    crate::shell_log!("channel v2 image setup failed: {error}");
                    ImageDownloadResult::Failed {
                        label: setup_error_label(&error).to_owned(),
                        detail: error.to_string(),
                    }
                }
            };
            if sender.send(LauncherEvent::ImageDownload(outcome)).is_err() {
                crate::shell_log!("image download result was not delivered");
            }
            ctx.request_repaint();
        });
    }

    fn start_image_import(&mut self, ctx: &egui::Context) {
        if self.image_check_running || self.image_transfer_cancel.is_some() {
            crate::shell_log!("image import already running");
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.image_transfer_cancel = Some(Arc::clone(&cancel));
        self.image_check_running = true;
        self.launcher.image_check_running = true;
        self.launcher.image_transfer = Some(ImageTransferProgress {
            kind: ImageTransferKind::Import,
            downloaded_bytes: 0,
            total_bytes: 0,
            cancellable: true,
        });
        self.launcher.channel_error = None;
        self.launcher.image_import_error = None;
        self.message = "Importing...".to_owned();
        let sender = self.launcher_events.clone();
        let ctx = ctx.clone();
        let data_dir = self.data_dir.clone();
        std::thread::spawn(move || {
            let event = match pick_image_file() {
                Err(error) => {
                    crate::shell_log!("image file picker failed: {error}");
                    let label = if error == "Picker unavailable" {
                        "Picker unavailable"
                    } else {
                        "Picker failed"
                    };
                    LauncherEvent::ImageImport(ImageImportResult::Failed {
                        label: label.to_owned(),
                        detail: error,
                    })
                }
                Ok(None) => LauncherEvent::ImageImport(ImageImportResult::Cancelled(
                    "Import cancelled".to_owned(),
                )),
                Ok(Some(path)) => {
                    if cancel.load(Ordering::SeqCst) {
                        LauncherEvent::ImageImport(ImageImportResult::Cancelled(
                            "Import cancelled".to_owned(),
                        ))
                    } else {
                        crate::shell_log!("starting local image import");
                        let progress_sender = sender.clone();
                        let progress_ctx = ctx.clone();
                        let result = import_image_with_progress(
                            &data_dir,
                            &path,
                            move |progress| {
                                let event =
                                    LauncherEvent::ImageTransferProgress(ImageTransferProgress {
                                        kind: ImageTransferKind::Import,
                                        downloaded_bytes: progress.copied_bytes,
                                        total_bytes: progress.total_bytes,
                                        cancellable: true,
                                    });
                                if progress_sender.send(event).is_err() {
                                    crate::shell_log!("image import progress was not delivered");
                                }
                                progress_ctx.request_repaint();
                            },
                            || cancel.load(Ordering::SeqCst),
                        );
                        match result {
                            Ok(outcome) => {
                                let name = outcome
                                    .target
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| "image".to_owned());
                                crate::shell_log!(
                                    "image imported: {name} ({} bytes)",
                                    outcome.bytes
                                );
                                let is_zip = outcome
                                    .target
                                    .extension()
                                    .and_then(|extension| extension.to_str())
                                    .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
                                if !is_zip {
                                    LauncherEvent::ImageImport(ImageImportResult::Imported(outcome))
                                } else {
                                    let sha = outcome
                                        .target
                                        .file_stem()
                                        .and_then(|stem| stem.to_str())
                                        .unwrap_or("")
                                        .to_owned();
                                    let progress_sender = sender.clone();
                                    let progress_ctx = ctx.clone();
                                    let cancel_for_setup = Arc::clone(&cancel);
                                    let mut on_progress = move |progress: SetupProgress| {
                                        let event = LauncherEvent::ImageTransferProgress(
                                            transfer_from_setup(progress),
                                        );
                                        if progress_sender.send(event).is_err() {
                                            crate::shell_log!(
                                                "image setup progress was not delivered"
                                            );
                                        }
                                        progress_ctx.request_repaint();
                                    };
                                    let assembled = image_setup::assemble_from_archive(
                                        &data_dir,
                                        &outcome.target,
                                        &sha,
                                        "phone",
                                        &|| cancel_for_setup.load(Ordering::SeqCst),
                                        &mut on_progress,
                                    );
                                    match assembled {
                                        Ok(_) => {
                                            crate::shell_log!(
                                                "imported archive extracted and assembled"
                                            );
                                            LauncherEvent::ImageImport(ImageImportResult::Imported(
                                                outcome,
                                            ))
                                        }
                                        Err(SetupError::Cancelled) => {
                                            crate::shell_log!("imported archive setup cancelled");
                                            LauncherEvent::ImageImport(
                                                ImageImportResult::Cancelled(
                                                    "Setup cancelled".to_owned(),
                                                ),
                                            )
                                        }
                                        Err(error) => {
                                            crate::shell_log!(
                                                "imported archive setup failed: {error}"
                                            );
                                            LauncherEvent::ImageImport(ImageImportResult::Failed {
                                                label: setup_error_label(&error).to_owned(),
                                                detail: error.to_string(),
                                            })
                                        }
                                    }
                                }
                            }
                            Err(ImageImportError::Cancelled) => {
                                crate::shell_log!("image import cancelled");
                                LauncherEvent::ImageImport(ImageImportResult::Cancelled(
                                    "Import cancelled".to_owned(),
                                ))
                            }
                            Err(error) => {
                                crate::shell_log!("image import failed: {error}");
                                let label = match &error {
                                    ImageImportError::Missing => "Image missing",
                                    ImageImportError::Directory => "Invalid image",
                                    ImageImportError::Symlink => "Invalid image",
                                    ImageImportError::Empty => "Empty image",
                                    ImageImportError::Unsupported => "Unsupported image",
                                    ImageImportError::Cancelled => "Import cancelled",
                                    ImageImportError::Io { source, .. }
                                        if matches!(
                                            source.raw_os_error(),
                                            Some(28) | Some(39) | Some(112)
                                        ) =>
                                    {
                                        "Not enough space"
                                    }
                                    ImageImportError::Io { .. } | ImageImportError::Message(_) => {
                                        if error.to_string().contains("SHA-256") {
                                            "SHA-256 mismatch"
                                        } else {
                                            "Import failed"
                                        }
                                    }
                                };
                                LauncherEvent::ImageImport(ImageImportResult::Failed {
                                    label: label.to_owned(),
                                    detail: error.to_string(),
                                })
                            }
                        }
                    }
                }
            };
            if sender.send(event).is_err() {
                crate::shell_log!("image import result was not delivered");
            }
            ctx.request_repaint();
        });
    }

    fn cancel_image_transfer(&mut self) {
        if let Some(cancel) = &self.image_transfer_cancel {
            cancel.store(true, Ordering::SeqCst);
            crate::shell_log!("image transfer cancel requested");
        }
    }

    fn poll_ipc(&mut self, ctx: &egui::Context) {
        loop {
            let command = match self
                .ipc_receiver
                .as_ref()
                .map(std::sync::mpsc::Receiver::try_recv)
            {
                Some(Ok(command)) => command,
                Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => break,
                Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                    self.ipc_receiver = None;
                    break;
                }
            };
            match command {
                IpcCommand::Focus => {
                    crate::shell_log!("focus requested by another instance");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                IpcCommand::Setup => {
                    crate::shell_log!("setup requested by another instance");
                    self.launcher.setup_active = true;
                    self.launcher.setup_choice = self.launcher.mode;
                    self.launcher.tab = LauncherTab::Home;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.request_repaint();
                }
                IpcCommand::InstallApk(path) => {
                    crate::shell_log!("APK requested by another instance: {}", path.display());
                    self.queue_apk_request(path, "ipc");
                }
            }
        }
    }
}

fn focus_handoff_survivor(registry: &TaskRegistry, closing: &HashSet<u64>) -> Option<u64> {
    registry
        .tasks()
        .find(|entry| {
            entry.state == crate::tasks::WindowState::Attached && !closing.contains(&entry.task_id)
        })
        .map(|entry| entry.task_id)
}

impl Drop for App {
    fn drop(&mut self) {
        crate::log_buffer::set_repaint_notifier(None);
        if let Err(error) = self.scrcpy.shutdown() {
            crate::shell_log!("scrcpy shutdown failed: {error}");
        }
        self.cleanup_tasks();
    }
}

impl App {
    fn refresh(&mut self) {
        let dir = self.data_dir.clone();
        self.state = SessionRecord::read(&state_path(&dir)).ok();
        self.profile = SessionConfig::read(&config_path(&dir))
            .ok()
            .map(|config| config.profile);
        self.launcher.phase = LauncherPhase::from_record(self.state.as_ref());
        self.launcher.pid = self.state.as_ref().map(|record| record.pid);
        self.launcher.profile = self.profile.clone();
        if self.launcher.phase != LauncherPhase::Ready {
            self.launcher.apps.clear();
            self.launcher.apps_error = None;
            self.launcher.apps_loading = false;
        }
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
                    if self.last_launch_error.as_deref() != Some(message.as_str()) {
                        crate::shell_log!("{message}");
                        self.last_launch_error = Some(message);
                    }
                    self.launch_queue.push_front(package);
                    return;
                }
            }
        }
        self.last_launch_error = None;
        let Some(scanout_limit) = self.guest_windows.as_ref().map(Vec::len) else {
            self.launch_queue.push_front(package);
            return;
        };
        let Some(slot) = self.registry.next_free_slot_within(scanout_limit).cloned() else {
            let message = "no free display scanout remains in this session".to_owned();
            if self.last_launch_error.as_deref() != Some(message.as_str()) {
                crate::shell_log!("{message}");
                self.last_launch_error = Some(message.clone());
                self.report_error("Action failed", message);
            }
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
        crate::shell_log!("shell launch worker started for {package} on display {display_id}");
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
                self.report_error(
                    "Action failed",
                    "the launch worker stopped before answering",
                );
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
                        crate::shell_log!(
                            "registered {} as task {task_id} on display {}",
                            outcome.package,
                            outcome.display_id
                        );
                        self.message = format!(
                            "launched {} as task {task_id} on display {}",
                            outcome.package, outcome.display_id
                        );
                        self.attach_errors.remove(&task_id);
                    }
                    Err(error) => {
                        self.last_launch_error = None;
                        crate::shell_log!("registration failed: {error}");
                        self.report_error("Action failed", error.to_string());
                    }
                }
            }
            Ok(None) => {
                crate::shell_log!("launch returned no task_id for {}", outcome.package);
                self.report_error(
                    "Action failed",
                    format!(
                        "{} launched without a task_id; a newer guest agent is required",
                        outcome.package
                    ),
                );
            }
            Err(error) => {
                crate::shell_log!("launch failed for {}: {error}", outcome.package);
                self.report_error("Action failed", error);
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

    fn handle_close_requests(&mut self, ctx: &egui::Context, requests: Vec<u64>) {
        for task_id in requests {
            if self.closing.contains(&task_id) {
                continue;
            }
            let Some(entry) = self.registry.task(task_id).cloned() else {
                continue;
            };
            if entry.state != crate::tasks::WindowState::Attached
                || !self.attached.contains_key(&task_id)
            {
                self.finish_close(task_id);
                continue;
            }
            let package = entry.package.clone();
            let display_id = entry.display_id;
            let control = self.control();
            let request = match serapis_cli::commands::close_request(9, task_id) {
                Ok(request) => request,
                Err(error) => {
                    self.report_error(
                        "Action failed",
                        format!("close failed for task {task_id}: {error}"),
                    );
                    continue;
                }
            };
            let (sender, receiver) = std::sync::mpsc::channel();
            let worker_ctx = ctx.clone();
            crate::shell_log!("shell close worker started for task {task_id} ({package})");
            std::thread::spawn(move || {
                let outcome = match serapis_cli::client::call(&control, &request) {
                    Ok(response) if response.ok => parse_close_state(response.result.as_deref()),
                    Ok(response) => {
                        Err(response.error.unwrap_or_else(|| "close failed".to_owned()))
                    }
                    Err(error) => Err(error.to_string()),
                };
                let (result, fallback) = match outcome {
                    Ok(state) => (Ok(state), false),
                    Err(close_error) => {
                        crate::shell_log!(
                            "closeTask failed for task {task_id}: {close_error}; falling back to stopApp"
                        );
                        let stop = serapis_cli::commands::stop_request(10, &package);
                        match serapis_cli::client::call(&control, &stop) {
                            Ok(response) if response.ok => (
                                Ok(CloseState {
                                    task_id,
                                    display_id,
                                    cleared: false,
                                    stopped: true,
                                }),
                                true,
                            ),
                            Ok(response) => (
                                Err(format!(
                                    "{close_error}; stop fallback failed: {}",
                                    response.error.unwrap_or_else(|| "stop failed".to_owned())
                                )),
                                false,
                            ),
                            Err(error) => (
                                Err(format!("{close_error}; stop fallback failed: {error}")),
                                false,
                            ),
                        }
                    }
                };
                let _ = sender.send(CloseOutcome { result, fallback });
                worker_ctx.request_repaint();
            });
            self.closing.insert(task_id);
            self.close_pending.insert(task_id, receiver);
            self.forget_task_resize(task_id);
            ctx.request_repaint();
        }
    }

    fn poll_close_outcomes(&mut self) {
        let pending: Vec<u64> = self.close_pending.keys().copied().collect();
        for task_id in pending {
            let outcome = match self
                .close_pending
                .get(&task_id)
                .map(std::sync::mpsc::Receiver::try_recv)
            {
                Some(Ok(outcome)) => outcome,
                Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => continue,
                Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => {
                    self.close_pending.remove(&task_id);
                    self.closing.remove(&task_id);
                    let message =
                        format!("the close worker for task {task_id} stopped before answering");
                    crate::shell_log!("{message}");
                    self.report_error("Action failed", message);
                    continue;
                }
            };
            self.close_pending.remove(&task_id);
            match outcome.result {
                Ok(state) => {
                    let matches = self.registry.task(task_id).is_some_and(|entry| {
                        entry.task_id == state.task_id && entry.display_id == state.display_id
                    });
                    if !matches {
                        self.closing.remove(&task_id);
                        let message = format!(
                            "close reply for task {task_id} did not match the registered task"
                        );
                        crate::shell_log!("{message}");
                        self.report_error("Action failed", message);
                        continue;
                    }
                    if outcome.fallback {
                        crate::shell_log!(
                            "closed task {task_id} through the stopApp fallback without display cleanup"
                        );
                    }
                    self.finish_close(task_id);
                }
                Err(error) => {
                    self.closing.remove(&task_id);
                    let message = format!("close failed for task {task_id}: {error}");
                    crate::shell_log!("{message}");
                    self.report_error("Action failed", message);
                }
            }
        }
    }

    fn finish_close(&mut self, task_id: u64) {
        let host = self
            .registry
            .task(task_id)
            .and_then(|entry| entry.host_window);
        let was_focused =
            self.focus.host_task() == Some(task_id) || self.focus.guest_task() == Some(task_id);
        let mut warnings = Vec::new();
        if let Some(attachment) = self.attached.remove(&task_id) {
            let guest = attachment.guest_window;
            if let Err(error) = attachment.detach() {
                warnings.push(format!("detach failed: {error}"));
            }
            if let Err(error) = crate::native::hide_window(guest) {
                warnings.push(format!("hide failed: {error}"));
            }
        }
        self.registry.remove(task_id);
        self.attach_errors.remove(&task_id);
        self.icon_pending.remove(&task_id);
        if let Some(icon) = self.icons.remove(&task_id) {
            if let Err(error) = crate::native::clear_window_icon(icon) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    warnings.push(format!("icon clear failed: {error}"));
                }
            }
        }
        crate::shell_log!(
            "task {task_id} icon released; icons_remaining={}",
            self.icons.len()
        );
        self.forget_task_resize(task_id);
        self.focus.forget(task_id);
        self.closing.remove(&task_id);
        self.close_pending.remove(&task_id);
        if host.is_some() && self.last_foreground == host {
            self.last_foreground = None;
        }
        if was_focused {
            if let Some(survivor) = focus_handoff_survivor(&self.registry, &self.closing) {
                self.focus_handoff = Some(survivor);
            }
        }
        if warnings.is_empty() {
            crate::shell_log!("closed task {task_id}");
            self.message = format!("closed task {task_id}");
        } else {
            let warning = warnings.join("; ");
            crate::shell_log!("closed task {task_id} with window cleanup warnings: {warning}");
            self.report_error(
                "Action failed",
                format!("closed task {task_id} ({warning})"),
            );
        }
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
                    crate::shell_log!("captured {} crosvm scanout windows", windows.len());
                    self.guest_windows = Some(windows);
                }
                Err(error) => crate::shell_log!("guest window enumeration failed: {error}"),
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
                        let host = attachment.host_window;
                        let guest = attachment.guest_window;
                        crate::shell_log!(
                            "attached task {task_id} to host {host} and guest {guest}"
                        );
                        self.attached.insert(*task_id, attachment);
                        self.attach_errors.remove(task_id);
                        let package = self
                            .registry
                            .task(*task_id)
                            .map(|entry| entry.package.clone())
                            .unwrap_or_default();
                        self.apply_task_identity(ctx, *task_id, host, &package);
                        let now_ms = self.resize_now_ms();
                        match crate::native::client_size(host) {
                            Ok((width, height)) if width > 0 && height > 0 => {
                                if self
                                    .resize
                                    .register(
                                        *task_id,
                                        width as u32,
                                        height as u32,
                                        BASE_DPI,
                                        now_ms,
                                    )
                                    .is_none()
                                {
                                    crate::shell_log!(
                                        "resize tracking registration was rejected for task {task_id}"
                                    );
                                }
                                crate::shell_log!(
                                    "pinned scanout {scanout} guest {guest} for task {task_id} baseline {width}x{height}"
                                );
                            }
                            Ok(_) => crate::shell_log!(
                                "task {task_id} host client size is not positive; resize tracking skipped"
                            ),
                            Err(error) => {
                                crate::shell_log!(
                                    "cannot read task {task_id} host client size: {error}"
                                )
                            }
                        }
                    }
                }
                Err(error) => {
                    if self.attach_errors.get(task_id) != Some(&error.to_string()) {
                        crate::shell_log!("attach failed for task {task_id}: {error}");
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

    /// Gives an attached task window its own taskbar button and starts its icon fetch.
    ///
    /// The identity and the icon are best-effort: a failure is logged once and the window keeps
    /// the default shell identity or icon, so the task still appears and stays usable.
    fn apply_task_identity(
        &mut self,
        ctx: &egui::Context,
        task_id: u64,
        host: isize,
        package: &str,
    ) {
        match crate::native::set_app_user_model_id(host, package) {
            Ok(()) => {
                crate::shell_log!("task {task_id} uses taskbar identity Serapis.App.{package}")
            }
            Err(error) => {
                crate::shell_log!("task {task_id} keeps the default taskbar identity: {error}")
            }
        }
        if self.icon_pending.contains_key(&task_id) || self.icons.contains_key(&task_id) {
            return;
        }
        let request = match serapis_cli::commands::app_icon_request(12, package) {
            Ok(request) => request,
            Err(error) => {
                crate::shell_log!("task {task_id} keeps the default icon: {error}");
                return;
            }
        };
        let control = self.control();
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_ctx = ctx.clone();
        std::thread::spawn(move || {
            let outcome = match serapis_cli::client::call(&control, &request) {
                Ok(response) if response.ok => parse_app_icon(response.result.as_deref()),
                Ok(response) => Err(response
                    .error
                    .unwrap_or_else(|| "the icon request failed".to_owned())),
                Err(error) => Err(error.to_string()),
            };
            let _ = sender.send(outcome);
            worker_ctx.request_repaint();
        });
        self.icon_pending.insert(task_id, receiver);
    }

    /// Applies a fetched icon to its still-attached task window on the UI thread.
    fn poll_icon_outcomes(&mut self) {
        let pending: Vec<u64> = self.icon_pending.keys().copied().collect();
        for task_id in pending {
            let outcome = match self
                .icon_pending
                .get(&task_id)
                .map(std::sync::mpsc::Receiver::try_recv)
            {
                Some(Ok(outcome)) => outcome,
                Some(Err(std::sync::mpsc::TryRecvError::Empty)) => continue,
                Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) | None => {
                    self.icon_pending.remove(&task_id);
                    crate::shell_log!(
                        "the icon worker for task {task_id} stopped before answering"
                    );
                    continue;
                }
            };
            self.icon_pending.remove(&task_id);
            let Some(host) = self
                .registry
                .task(task_id)
                .and_then(|entry| entry.host_window)
            else {
                continue;
            };
            match outcome {
                Ok(icon) => {
                    match crate::native::set_window_icon(host, &icon.bgra, icon.width, icon.height)
                    {
                        Ok(owned) => {
                            if let Some(previous) = self.icons.insert(task_id, owned) {
                                let _ = crate::native::clear_window_icon(previous);
                            }
                        }
                        Err(error) => {
                            crate::shell_log!("task {task_id} keeps the default icon: {error}");
                        }
                    }
                }
                Err(error) => crate::shell_log!("task {task_id} keeps the default icon: {error}"),
            }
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
            self.log_runtime_error(&message);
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
                self.log_runtime_error("the focus worker stopped before answering");
                return;
            }
        };
        let (requested, _) = self.focus_pending.take().unwrap_or((None, {
            let (_, receiver) = std::sync::mpsc::channel();
            receiver
        }));
        match outcome {
            Ok(state) => {
                if !self.registry.is_attached(state.task_id)
                    || self.closing.contains(&state.task_id)
                {
                    crate::shell_log!(
                        "ignoring focus result for task {} that is no longer attached",
                        state.task_id
                    );
                } else if let Some(task_id) = requested {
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
                            crate::shell_log!(
                                "keyboard focus handoff failed for task {task_id}: {error}"
                            );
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
                self.log_runtime_error(&message);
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
                    .find(|entry| {
                        entry.host_window == Some(handle) && !self.closing.contains(&entry.task_id)
                    })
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
                                crate::shell_log!(
                                    "keyboard focus handoff failed for task {task_id}: {error}"
                                );
                            }
                        }
                        self.dispatch_focus(ctx, Some(target));
                    }
                }
            }
        }
        let has_attached = self.registry.tasks().any(|entry| {
            entry.state == crate::tasks::WindowState::Attached
                && !self.closing.contains(&entry.task_id)
        });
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

    fn apply_focus_handoff(&mut self, ctx: &egui::Context) {
        if self.focus_pending.is_some() {
            return;
        }
        let Some(target) = self.focus_handoff.take() else {
            return;
        };
        let survivor = if self.registry.is_attached(target) && !self.closing.contains(&target) {
            Some(target)
        } else {
            focus_handoff_survivor(&self.registry, &self.closing)
        };
        if let Some(task_id) = survivor {
            crate::shell_log!("focus handoff to surviving task {task_id}");
            self.dispatch_focus(ctx, Some(task_id));
        }
    }

    fn resize_now_ms(&self) -> u64 {
        u64::try_from(self.resize_clock.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn poll_resize_outcomes(&mut self, ctx: &egui::Context) {
        let mut outcomes = Vec::new();
        let mut disconnected = false;
        loop {
            match self.resize_worker.receiver.try_recv() {
                Ok(outcome) => outcomes.push(outcome),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        for outcome in outcomes {
            self.apply_resize_outcome(ctx, outcome);
        }
        if disconnected {
            self.log_runtime_error("the resize worker stopped before answering");
            let now = self.resize_now_ms();
            self.recover_closed_resize_worker(now);
        }
    }

    fn recover_closed_resize_worker(&mut self, now_ms: u64) {
        let in_flight: Vec<u64> = self.resize_in_flight.drain().collect();
        for task_id in in_flight {
            self.resize.requeue(task_id, now_ms);
        }
        self.resize_worker = spawn_resize_worker();
    }

    fn retry_resize(&mut self, task_id: u64) {
        let attempts = self.resize_retries.entry(task_id).or_insert(0);
        if !resize_retry_allowed(*attempts) {
            crate::shell_log!(
                "resize for task {task_id} stopped after {MAX_RESIZE_RETRIES} retries"
            );
            return;
        }
        *attempts += 1;
        let now = self.resize_now_ms();
        self.resize.requeue(task_id, now);
    }

    fn forget_task_resize(&mut self, task_id: u64) {
        self.resize.remove(task_id);
        self.resize_in_flight.remove(&task_id);
        self.resize_retries.remove(&task_id);
        self.child_sizes.remove(&task_id);
    }

    fn apply_resize_outcome(&mut self, ctx: &egui::Context, outcome: ResizeOutcome) {
        self.resize_in_flight.remove(&outcome.task_id);
        let attached = self.registry.task(outcome.task_id).is_some_and(|entry| {
            entry.state == crate::tasks::WindowState::Attached
                && entry.display_id == outcome.display_id
        });
        if !attached {
            self.forget_task_resize(outcome.task_id);
            crate::shell_log!(
                "ignoring stale resize reply for detached task {} display {}",
                outcome.task_id,
                outcome.display_id
            );
            return;
        }
        if self.resize.desired(outcome.task_id) != Some(outcome.target) {
            crate::shell_log!(
                "ignoring stale resize reply for task {} display {}",
                outcome.task_id,
                outcome.display_id
            );
            return;
        }
        match outcome.result {
            Ok(state) => {
                if state.task_id != outcome.task_id
                    || state.display_id != outcome.display_id
                    || state.width != outcome.target.width
                    || state.height != outcome.target.height
                    || state.dpi != outcome.target.dpi
                {
                    crate::shell_log!(
                        "ignoring mismatched resize reply for task {}: {state:?}",
                        outcome.task_id
                    );
                    self.retry_resize(outcome.task_id);
                    ctx.request_repaint();
                    return;
                }
                self.resize_retries.remove(&outcome.task_id);
                crate::shell_log!(
                    "resized task {} on display {} to {}x{} @ {} dpi",
                    state.task_id,
                    state.display_id,
                    state.width,
                    state.height,
                    state.dpi
                );
            }
            Err(error) => {
                let message = format!("resize failed for task {}: {error}", outcome.task_id);
                self.log_runtime_error(&message);
                self.retry_resize(outcome.task_id);
            }
        }
        ctx.request_repaint();
    }

    fn track_host_sizes(&mut self) {
        let task_ids: Vec<u64> = self
            .registry
            .tasks()
            .filter(|entry| {
                entry.state == crate::tasks::WindowState::Attached
                    && !self.closing.contains(&entry.task_id)
            })
            .map(|entry| entry.task_id)
            .collect();
        let now = self.resize_now_ms();
        for task_id in task_ids {
            let Some((host, guest)) = self
                .registry
                .task(task_id)
                .and_then(|entry| entry.host_window.zip(entry.guest_window))
            else {
                continue;
            };
            match crate::native::client_size(host) {
                Ok((width, height)) if width > 0 && height > 0 => {
                    if self.child_sizes.get(&task_id).copied() != Some((width, height)) {
                        match crate::native::resize_child(guest, width, height) {
                            Ok(()) => {
                                self.child_sizes.insert(task_id, (width, height));
                                crate::shell_log!(
                                    "moved guest child for task {task_id} to {width}x{height}"
                                );
                            }
                            Err(error) => {
                                let message =
                                    format!("child resize failed for task {task_id}: {error}");
                                self.log_runtime_error(&message);
                            }
                        }
                    }
                    let before = self.resize.desired(task_id);
                    if before.is_none()
                        && self
                            .resize
                            .register(task_id, width as u32, height as u32, BASE_DPI, now)
                            .is_none()
                    {
                        crate::shell_log!(
                            "resize tracking registration was rejected for task {task_id}"
                        );
                    }
                    let observed = self
                        .resize
                        .observe(task_id, width as u32, height as u32, now);
                    if before.is_some() && observed != before {
                        self.resize_retries.remove(&task_id);
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    let message = format!("client size failed for task {task_id}: {error}");
                    self.log_runtime_error(&message);
                }
            }
        }
    }

    fn dispatch_due_resizes(&mut self, ctx: &egui::Context) {
        let now = self.resize_now_ms();
        let due = self.resize.due(now);
        for (task_id, target) in due {
            if self.resize_in_flight.contains(&task_id) || self.closing.contains(&task_id) {
                continue;
            }
            let attached = self
                .registry
                .task(task_id)
                .is_some_and(|entry| entry.state == crate::tasks::WindowState::Attached);
            if !attached {
                self.forget_task_resize(task_id);
                continue;
            }
            let Some(entry) = self.registry.task(task_id) else {
                continue;
            };
            let display_id = entry.display_id;
            let job = ResizeJob {
                control: self.control(),
                task_id,
                display_id,
                target,
                ctx: ctx.clone(),
            };
            match self.resize_worker.sender.send(job) {
                Ok(()) => {
                    self.resize.mark_sent(task_id, target);
                    self.resize_in_flight.insert(task_id);
                    crate::shell_log!(
                        "resize queued task {task_id} display {display_id} {}x{} @ {} dpi",
                        target.width,
                        target.height,
                        target.dpi
                    );
                }
                Err(_) => {
                    self.log_runtime_error("the resize worker stopped before accepting a resize");
                    self.recover_closed_resize_worker(now);
                    break;
                }
            }
        }
        if self.resize.pending() || !self.resize_in_flight.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(RESIZE_DEBOUNCE_MS));
        }
    }

    fn sync_resizes(&mut self, ctx: &egui::Context) {
        self.poll_resize_outcomes(ctx);
        self.track_host_sizes();
        self.dispatch_due_resizes(ctx);
    }

    fn cleanup_tasks(&mut self) {
        for (_, attachment) in self.attached.drain() {
            if let Err(error) = attachment.detach() {
                crate::shell_log!("task window detach failed: {error}");
            }
        }
        self.registry.clear();
        self.attach_errors.clear();
        self.guest_windows = None;
        self.icon_pending.clear();
        for (_, icon) in self.icons.drain() {
            if let Err(error) = crate::native::clear_window_icon(icon) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    crate::shell_log!("task icon clear failed: {error}");
                }
            }
        }
        crate::shell_log!("task icons released; icons_remaining={}", self.icons.len());
        self.focus = FocusCoordinator::default();
        self.focus_pending = None;
        self.last_foreground = None;
        self.resize.clear();
        self.resize_in_flight.clear();
        self.resize_retries.clear();
        self.child_sizes.clear();
        self.closing.clear();
        self.close_pending.clear();
        self.focus_handoff = None;
    }

    fn refresh_launcher_state(&mut self, ctx: &egui::Context) {
        let previous = self.launcher.phase;
        self.refresh();
        self.launcher_polled = Instant::now();
        if self.launcher.phase == LauncherPhase::Ready
            && previous != LauncherPhase::Ready
            && !self.launcher.busy.apps
        {
            self.fetch_apps(ctx);
        }
    }

    fn spawn_launcher_job<F>(&self, ctx: &egui::Context, work: F)
    where
        F: FnOnce() -> LauncherEvent + Send + 'static,
    {
        let sender = self.launcher_events.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let event = work();
            if sender.send(event).is_err() {
                crate::shell_log!("launcher job result was not delivered");
            }
            ctx.request_repaint();
        });
    }

    fn dispatch_preflight(&mut self, ctx: &egui::Context) {
        if self.launcher.busy.preflight {
            return;
        }
        self.launcher.busy.preflight = true;
        self.launcher.preflight_running = true;
        let data_dir = self.data_dir.clone();
        self.spawn_launcher_job(ctx, move || {
            LauncherEvent::Preflight(run_preflight(&data_dir))
        });
    }

    fn start_session(&mut self, ctx: &egui::Context) {
        if self.launcher.busy.start_stop {
            return;
        }
        if self.image_check_running || self.image_transfer_cancel.is_some() {
            self.report_error("Action failed", "Image setup in progress");
            return;
        }
        self.launcher.busy.start_stop = true;
        self.message = "starting Serapis...".to_owned();
        let data_dir = self.data_dir.clone();
        self.spawn_launcher_job(ctx, move || {
            let result = run_launcher_command(LauncherCommand::Start, &data_dir).map(|_| ());
            LauncherEvent::Start(result)
        });
    }

    fn stop_session(&mut self, ctx: &egui::Context) {
        if self.launcher.busy.start_stop {
            return;
        }
        self.launcher.busy.start_stop = true;
        self.message = "stopping Serapis...".to_owned();
        let data_dir = self.data_dir.clone();
        self.spawn_launcher_job(ctx, move || {
            let result = run_launcher_command(LauncherCommand::Stop, &data_dir).map(|_| ());
            LauncherEvent::Stop(result)
        });
    }

    fn fetch_apps(&mut self, ctx: &egui::Context) {
        if self.launcher.busy.apps || self.launcher.phase != LauncherPhase::Ready {
            return;
        }
        self.launcher.busy.apps = true;
        self.launcher.apps_loading = true;
        self.launcher.apps_error = None;
        let data_dir = self.data_dir.clone();
        self.spawn_launcher_job(ctx, move || {
            let result = run_launcher_command(LauncherCommand::AppList, &data_dir)
                .and_then(|output| parse_app_list(&output));
            LauncherEvent::Apps(result)
        });
    }

    fn collect_diagnostics(&mut self, ctx: &egui::Context) {
        if self.launcher.busy.diagnostics {
            return;
        }
        self.launcher.busy.diagnostics = true;
        self.message = "collecting diagnostics...".to_owned();
        let data_dir = absolute_data_dir(&self.data_dir);
        self.spawn_launcher_job(ctx, move || {
            let result = (|| {
                std::fs::create_dir_all(&data_dir)
                    .map_err(|error| format!("cannot create data folder: {error}"))?;
                let output = run_launcher_command(LauncherCommand::LogsCollect, &data_dir)?;
                parse_diagnostics_output(&output)
            })();
            LauncherEvent::Diagnostics(result)
        });
    }

    fn install_apk(&mut self, ctx: &egui::Context, apk: PathBuf) {
        if self.launcher.busy.install || !is_apk_path(&apk) {
            return;
        }
        if self.launcher.mode == LauncherMode::MyPhone {
            let Some(device) = self.launcher.selected_connected_device().cloned() else {
                crate::shell_log!("phone APK install blocked: no connected device");
                self.report_error("Action failed", "Device required");
                ctx.request_repaint();
                return;
            };
            self.launcher.busy.install = true;
            self.message = format!("installing {}...", apk.display());
            self.install_in_flight = Some(self.apk_dedup.mark_pending_key(&apk, Instant::now()));
            crate::shell_log!("phone APK install started: {}", apk.display());
            let serial = device.serial;
            let custom_dir = self.settings.phone_tools_dir.clone();
            self.spawn_launcher_job(ctx, move || {
                let result = adb_client::resolve_adb_path(custom_dir.as_deref())
                    .and_then(|adb| adb_client::install_apk(&adb, &serial, &apk));
                LauncherEvent::PhoneInstall(result)
            });
            return;
        }
        self.launcher.busy.install = true;
        self.message = format!("installing {}...", apk.display());
        self.install_in_flight = Some(self.apk_dedup.mark_pending_key(&apk, Instant::now()));
        crate::shell_log!("APK install started: {}", apk.display());
        let data_dir = self.data_dir.clone();
        self.spawn_launcher_job(ctx, move || {
            let result = (|| {
                std::fs::create_dir_all(&data_dir)
                    .map_err(|error| format!("cannot create data folder: {error}"))?;
                run_launcher_command(LauncherCommand::InstallApk(apk), &data_dir)
            })();
            LauncherEvent::Install(result)
        });
    }

    fn open_data_folder(&mut self) {
        let dir = absolute_data_dir(&self.data_dir);
        if let Err(error) = std::fs::create_dir_all(&dir)
            .map_err(|error| format!("cannot create data folder: {error}"))
            .and_then(|()| {
                let spec = folder_open_command(current_target_os(), &dir);
                ProcessCommand::new(&spec.program)
                    .args(&spec.args)
                    .spawn()
                    .map(|_| ())
                    .map_err(|error| format!("cannot open data folder: {error}"))
            })
        {
            self.report_error("Action failed", error);
        }
    }

    fn handle_launcher_intent(&mut self, ctx: &egui::Context, intent: LauncherIntent) {
        match intent {
            LauncherIntent::Start => self.start_session(ctx),
            LauncherIntent::Stop => self.stop_session(ctx),
            LauncherIntent::CollectDiagnostics => self.collect_diagnostics(ctx),
            LauncherIntent::OpenDataFolder => self.open_data_folder(),
            LauncherIntent::RecheckPreflight => self.dispatch_preflight(ctx),
            LauncherIntent::RefreshApps => self.fetch_apps(ctx),
            LauncherIntent::RefreshPhoneApps => self.refresh_phone_apps(ctx),
            LauncherIntent::RefreshAdbDevices => self.refresh_adb_devices(ctx),
            LauncherIntent::ConnectPhone(host_port) => self.connect_phone(ctx, host_port),
            LauncherIntent::PairPhone { host_port, code } => {
                self.pair_phone(ctx, host_port, code);
            }
            LauncherIntent::DisconnectPhone(serial) => self.disconnect_phone(ctx, serial),
            LauncherIntent::SelectAdbDevice(serial) => self.select_adb_device(ctx, serial),
            LauncherIntent::SetAdbConnectionMode(mode) => {
                self.set_adb_connection_mode(ctx, mode);
            }
            LauncherIntent::SetAudioVolume(percent) => self.set_audio_volume(ctx, percent),
            LauncherIntent::InstallApk(apk) => self.install_apk(ctx, apk),
            LauncherIntent::LaunchApp(package) => {
                self.package = package;
                self.launch(ctx);
            }
            LauncherIntent::LaunchPhoneApp {
                serial,
                package,
                label,
            } => self.launch_phone_app(ctx, serial, package, label),
            LauncherIntent::SetPhoneShortcut {
                package,
                label,
                location,
                pinned,
            } => self.set_phone_shortcut(ctx, package, label, location, pinned),
            LauncherIntent::ClosePhoneWindow(id) => self.close_phone_window(ctx, id),
            LauncherIntent::BrowseApk => self.browse_apk(ctx),
            LauncherIntent::ToggleTheme => {
                self.launcher.dark = !self.launcher.dark;
                self.dark = self.launcher.dark;
                crate::theme::apply(ctx, self.dark);
            }
            LauncherIntent::CopyLogs => {
                let text = crate::log_buffer::snapshot_text();
                if !text.is_empty() {
                    ctx.copy_text(text);
                    crate::shell_log!("logs copied");
                    self.message = "logs copied".to_owned();
                }
            }
            LauncherIntent::ClearLogs => {
                crate::log_buffer::clear();
            }
            LauncherIntent::SetupContinue(mode) => self.finish_setup(ctx, mode),
            LauncherIntent::SetupCancel => {
                self.launcher.setup_active = false;
                self.launcher.setup_choice = self.launcher.mode;
                self.launcher.tab = LauncherTab::Home;
                self.message.clear();
                crate::shell_log!("setup cancelled");
                ctx.request_repaint();
            }
            LauncherIntent::SetMode(mode) => self.set_mode(ctx, mode),
            LauncherIntent::DeleteImage => self.delete_image(ctx),
            LauncherIntent::RefreshPhoneTools => self.refresh_phone_tools(ctx),
            LauncherIntent::SetupPhoneTools => self.start_phone_tools_setup(ctx),
            LauncherIntent::CancelPhoneToolsSetup => self.cancel_phone_tools_setup(),
            LauncherIntent::LocatePhoneToolsFolder => self.locate_phone_tools_folder(ctx),
            LauncherIntent::SetPhoneToolsDir(path) => self.apply_phone_tools_dir(ctx, path),
            LauncherIntent::SetupAospImage => self.start_image_download(ctx),
            LauncherIntent::CancelImageTransfer => self.cancel_image_transfer(),
            LauncherIntent::ImportImage => self.start_image_import(ctx),
        }
    }

    fn poll_launcher_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.launcher_receiver.try_recv() {
            match event {
                LauncherEvent::Preflight(summary) => {
                    self.launcher.busy.preflight = false;
                    self.launcher.preflight_running = false;
                    self.launcher.preflight = Some(summary);
                }
                LauncherEvent::Start(result) => {
                    self.launcher.busy.start_stop = false;
                    match result {
                        Ok(()) => {
                            crate::shell_log!("session start requested");
                            self.message = "session start requested".to_owned();
                            self.refresh_launcher_state(ctx);
                        }
                        Err(error) => {
                            crate::shell_log!("session start failed: {error}");
                            if self.pending_launch_app.is_some() {
                                crate::shell_log!(
                                    "pending shortcut launch cleared after session start failure"
                                );
                                self.pending_launch_app = None;
                            }
                            let title = action_error_title(&error);
                            self.report_error(title, error);
                        }
                    }
                }
                LauncherEvent::Stop(result) => {
                    self.launcher.busy.start_stop = false;
                    match result {
                        Ok(()) => {
                            crate::shell_log!("session stopped");
                            self.message = "session stopped".to_owned();
                            self.refresh_launcher_state(ctx);
                        }
                        Err(error) => {
                            crate::shell_log!("session stop failed: {error}");
                            let title = action_error_title(&error);
                            self.report_error(title, error);
                        }
                    }
                }
                LauncherEvent::Apps(result) => {
                    self.launcher.busy.apps = false;
                    self.launcher.apps_loading = false;
                    match result {
                        Ok(apps) => {
                            self.launcher.apps = apps;
                            self.launcher.apps_error = None;
                            if self.launcher.mode == LauncherMode::CustomAosp {
                                self.sync_aosp_shortcuts(ctx);
                            }
                        }
                        Err(error) => {
                            self.launcher.apps_error = Some(error.clone());
                            self.report_error("Action failed", error);
                        }
                    }
                }
                LauncherEvent::Install(result) => {
                    self.launcher.busy.install = false;
                    if let Some(key) = self.install_in_flight.take() {
                        self.apk_dedup.release_key(&key);
                    }
                    match result {
                        Ok(_) => {
                            crate::shell_log!("APK installed");
                            self.message = "APK installed".to_owned();
                            self.fetch_apps(ctx);
                        }
                        Err(error) => {
                            crate::shell_log!("APK install failed: {error}");
                            self.report_error("Install failed", error);
                        }
                    }
                }
                LauncherEvent::Diagnostics(result) => {
                    self.launcher.busy.diagnostics = false;
                    match result {
                        Ok(output) => {
                            self.message = format!(
                                "saved {} ({} bytes)",
                                output.output.display(),
                                output.archive_bytes
                            );
                        }
                        Err(error) => self.report_error("Action failed", error),
                    }
                }
                LauncherEvent::PhoneTools((adb, scrcpy)) => {
                    self.phone_tools_running = false;
                    crate::shell_log!(
                        "phone tools: {} / {}",
                        adb.label(ToolKind::Adb),
                        scrcpy.label(ToolKind::Scrcpy)
                    );
                    self.apply_phone_tools_status(adb, scrcpy);
                }
                LauncherEvent::PhoneToolsProgress(progress) => {
                    self.launcher.phone_tools_progress = Some(progress);
                }
                LauncherEvent::PhoneToolsSetup(result) => {
                    self.phone_tools_setup_cancel = None;
                    self.launcher.phone_tools_progress = None;
                    match result {
                        Ok((directory, adb, scrcpy)) => {
                            crate::shell_log!("phone tools installed into managed folder");
                            let previous = self.settings.phone_tools_dir.clone();
                            self.settings.phone_tools_dir = Some(directory.clone());
                            match self.settings.save(&self.data_dir) {
                                Ok(()) => {
                                    self.launcher.phone_tools_error = None;
                                    self.launcher.phone_tools_dir_input =
                                        directory.to_string_lossy().into_owned();
                                    self.message = "Phone tools ready".to_owned();
                                }
                                Err(error) => {
                                    self.settings.phone_tools_dir = previous;
                                    crate::shell_log!("phone tools settings save failed: {error}");
                                    self.launcher.phone_tools_error =
                                        Some("Save failed".to_owned());
                                    self.report_error(
                                        "Save failed",
                                        format!("cannot save tools folder: {error}"),
                                    );
                                }
                            }
                            self.apply_phone_tools_status(adb, scrcpy);
                        }
                        Err(error) => {
                            if error == "Download cancelled" {
                                crate::shell_log!("phone tools setup cancelled");
                                self.launcher.phone_tools_error = None;
                                self.message = error;
                            } else {
                                crate::shell_log!("phone tools setup failed: {error}");
                                self.launcher.phone_tools_error = Some(error.clone());
                                self.report_error("Phone tools failed", error);
                            }
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::PhoneToolsFolderPicked(result) => {
                    self.phone_tools_picker_running = false;
                    match result {
                        Ok(Some(path)) => self.apply_phone_tools_dir(ctx, path),
                        Ok(None) => {}
                        Err(error) => {
                            crate::shell_log!("phone tools folder picker failed: {error}");
                            self.launcher.phone_tools_error = Some(error.clone());
                            let title = if error == "Picker unavailable" {
                                "Picker unavailable"
                            } else {
                                "Picker failed"
                            };
                            self.report_error(title, error);
                            ctx.request_repaint();
                        }
                    }
                }
                LauncherEvent::AdbDevices(result) => {
                    self.launcher.adb_busy = false;
                    self.launcher.adb_devices_loaded = true;
                    match result {
                        Ok(devices) => {
                            let mode = self.launcher.adb_connection_mode;
                            let previous = self.launcher.adb_selected_serial.clone();
                            let previous_matches = previous.as_deref().is_some_and(|serial| {
                                self.launcher.adb_devices.iter().any(|device| {
                                    device.serial == serial
                                        && mode.matches_transport(device.transport)
                                })
                            });
                            let previous_connected = previous
                                .as_deref()
                                .filter(|_| previous_matches)
                                .and_then(|serial| {
                                    self.launcher
                                        .adb_devices
                                        .iter()
                                        .find(|device| device.serial == serial)
                                })
                                .is_some_and(AdbDevice::is_connected);
                            let previous = if previous_matches { previous } else { None };
                            self.launcher.adb_devices = devices;
                            let next = previous
                                .as_deref()
                                .filter(|serial| {
                                    self.launcher.adb_devices.iter().any(|device| {
                                        device.serial == *serial
                                            && mode.matches_transport(device.transport)
                                    })
                                })
                                .map(str::to_owned)
                                .or_else(|| {
                                    self.launcher
                                        .adb_devices
                                        .iter()
                                        .find(|device| {
                                            mode.matches_transport(device.transport)
                                                && device.is_connected()
                                        })
                                        .map(|device| device.serial.clone())
                                })
                                .or_else(|| {
                                    self.launcher
                                        .adb_devices
                                        .iter()
                                        .find(|device| mode.matches_transport(device.transport))
                                        .map(|device| device.serial.clone())
                                });
                            let next_connected = next
                                .as_deref()
                                .and_then(|serial| {
                                    self.launcher
                                        .adb_devices
                                        .iter()
                                        .find(|device| device.serial == serial)
                                })
                                .is_some_and(AdbDevice::is_connected);
                            let changed = next != previous;
                            self.launcher.adb_selected_serial = next;
                            self.launcher.adb_error = None;
                            crate::shell_log!(
                                "ADB devices refreshed: {}",
                                self.launcher.adb_devices.len()
                            );
                            if changed || (next_connected && !previous_connected) {
                                self.launcher.phone_apps.clear();
                                self.launcher.phone_apps_error = None;
                                self.launcher.phone_apps_loading = false;
                                if next_connected {
                                    self.refresh_phone_apps(ctx);
                                }
                            }
                        }
                        Err(error) => {
                            let label = adb_error_label(&error, "ADB failed");
                            crate::shell_log!("ADB device list failed: {error}");
                            self.launcher.adb_error = Some(label.to_owned());
                            self.report_error(label, error.to_string());
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::AdbPair(result) => {
                    self.launcher.adb_busy = false;
                    match result {
                        Ok(output) => {
                            self.launcher.adb_error = None;
                            self.launcher.adb_pairing_code_input.clear();
                            self.message = "Pairing complete".to_owned();
                            crate::shell_log!("ADB pair succeeded: {}", log_excerpt(&output));
                        }
                        Err(error) => {
                            let label = adb_error_label(&error, "Pair failed");
                            crate::shell_log!("ADB pair failed: {error}");
                            self.launcher.adb_error = Some(label.to_owned());
                            self.report_error(label, error.to_string());
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::AdbConnect(result) => {
                    self.launcher.adb_busy = false;
                    match result {
                        Ok(output) => {
                            self.launcher.adb_error = None;
                            self.message = "Phone connected".to_owned();
                            crate::shell_log!("ADB connect succeeded: {}", log_excerpt(&output));
                            self.refresh_adb_devices(ctx);
                        }
                        Err(error) => {
                            let label = adb_error_label(&error, "Connect failed");
                            crate::shell_log!("ADB connect failed: {error}");
                            self.launcher.adb_error = Some(label.to_owned());
                            self.report_error(label, error.to_string());
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::AdbDisconnect(result) => {
                    self.launcher.adb_busy = false;
                    match result {
                        Ok(output) => {
                            self.launcher.adb_error = None;
                            self.launcher.adb_selected_serial = None;
                            self.launcher.phone_apps.clear();
                            self.launcher.phone_apps_error = None;
                            self.launcher.phone_apps_loading = false;
                            self.message = "Phone disconnected".to_owned();
                            crate::shell_log!("ADB disconnect succeeded: {}", log_excerpt(&output));
                            self.refresh_adb_devices(ctx);
                        }
                        Err(error) => {
                            let label = adb_error_label(&error, "Disconnect failed");
                            crate::shell_log!("ADB disconnect failed: {error}");
                            self.launcher.adb_error = Some(label.to_owned());
                            self.report_error(label, error.to_string());
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::PhoneApps { serial, result } => {
                    if self.launcher.adb_selected_serial.as_deref() != Some(serial.as_str()) {
                        crate::shell_log!("ignoring stale phone apps result");
                    } else {
                        self.launcher.phone_apps_loading = false;
                        match result {
                            Ok(apps) => {
                                self.launcher.phone_apps = apps;
                                self.launcher.phone_apps_error = None;
                                crate::shell_log!(
                                    "phone apps refreshed: {}",
                                    self.launcher.phone_apps.len()
                                );
                            }
                            Err(error) => {
                                let label = adb_error_label(&error, "Apps failed");
                                crate::shell_log!("phone apps refresh failed: {error}");
                                self.launcher.phone_apps_error = Some(label.to_owned());
                                self.report_error(label, error.to_string());
                            }
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::PhoneInstall(result) => {
                    self.launcher.busy.install = false;
                    if let Some(key) = self.install_in_flight.take() {
                        self.apk_dedup.release_key(&key);
                    }
                    match result {
                        Ok(output) => {
                            crate::shell_log!("phone APK installed: {}", log_excerpt(&output));
                            self.message = "APK installed".to_owned();
                            self.refresh_phone_apps(ctx);
                        }
                        Err(error) => {
                            let label = adb_error_label(&error, "Install failed");
                            crate::shell_log!("phone APK install failed: {error}");
                            self.report_error(label, error.to_string());
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::AudioVolume(result) => {
                    match result {
                        Ok(percent) => {
                            self.launcher.audio_volume = percent;
                            self.launcher.audio_volume_ready = true;
                            self.launcher.audio_volume_error = None;
                            crate::shell_log!("host playback volume: {percent}%");
                        }
                        Err(error) => {
                            let label = audio_volume_error_label(&error);
                            self.launcher.audio_volume_ready = false;
                            self.launcher.audio_volume_error = Some(label.to_owned());
                            self.report_error(label, error.to_string());
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::AudioVolumeSet(result) => {
                    match result {
                        Ok(()) => {
                            self.launcher.audio_volume_error = None;
                            crate::shell_log!(
                                "host playback volume set: {}%",
                                self.launcher.audio_volume
                            );
                        }
                        Err(error) => {
                            let label = audio_volume_error_label(&error);
                            self.launcher.audio_volume_error = Some(label.to_owned());
                            self.report_error(label, error.to_string());
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::ImageDownload(result) => {
                    self.image_check_running = false;
                    self.image_transfer_cancel = None;
                    self.launcher.image_check_running = false;
                    self.launcher.image_transfer = None;
                    match result {
                        ImageDownloadResult::Present => {
                            crate::shell_log!("channel v2 image already ready");
                            self.launcher.channel_error = None;
                            self.launcher.image_import_error = None;
                            self.message = "Image ready".to_owned();
                        }
                        ImageDownloadResult::Ready => {
                            crate::shell_log!("channel v2 image ready");
                            self.launcher.channel_error = None;
                            self.launcher.image_import_error = None;
                            self.message = "Image ready".to_owned();
                        }
                        ImageDownloadResult::Cancelled(message) => {
                            crate::shell_log!("channel v2 image setup cancelled: {message}");
                            self.launcher.channel_error = None;
                            self.launcher.image_import_error = None;
                            self.message = message;
                        }
                        ImageDownloadResult::Failed { label, detail } => {
                            crate::shell_log!("channel v2 image failed ({label}): {detail}");
                            self.launcher.channel_error = Some(label.clone());
                            self.report_error(label, detail);
                        }
                    }
                    self.refresh_image_usage();
                    ctx.request_repaint();
                }
                LauncherEvent::ImageTransferProgress(progress) => {
                    self.launcher.image_transfer = Some(progress);
                }
                LauncherEvent::ImageImport(result) => {
                    self.image_check_running = false;
                    self.image_transfer_cancel = None;
                    self.launcher.image_check_running = false;
                    self.launcher.image_transfer = None;
                    match result {
                        ImageImportResult::Imported(outcome) => {
                            crate::shell_log!("image import complete ({} bytes)", outcome.bytes);
                            self.launcher.channel_error = None;
                            self.launcher.image_import_error = None;
                            self.message = "Image imported".to_owned();
                        }
                        ImageImportResult::Cancelled(message) => {
                            crate::shell_log!("image import cancelled: {message}");
                            self.launcher.channel_error = None;
                            self.launcher.image_import_error = None;
                            self.message = message;
                        }
                        ImageImportResult::Failed { label, detail } => {
                            crate::shell_log!("image import failed ({label}): {detail}");
                            self.launcher.image_import_error = Some(label.clone());
                            self.report_error(label, detail);
                        }
                    }
                    self.refresh_image_usage();
                    ctx.request_repaint();
                }
                LauncherEvent::ApkPicked(result) => {
                    self.apk_picker_running = false;
                    match result {
                        Ok(Some(path)) => {
                            if is_apk_path(&path) {
                                self.launcher.install_path = path.display().to_string();
                                self.message = "APK selected".to_owned();
                                crate::shell_log!("APK path selected");
                            } else {
                                crate::shell_log!("APK picker returned a non-APK path");
                                self.report_error("Action failed", "Selected file is not an APK");
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            crate::shell_log!("APK file picker failed: {error}");
                            let title = if error == "Picker unavailable" {
                                "Picker unavailable"
                            } else {
                                "Picker failed"
                            };
                            self.report_error(title, error);
                        }
                    }
                    ctx.request_repaint();
                }
                LauncherEvent::Shortcuts(event) => {
                    match event.result {
                        Ok(outcome) => {
                            let ShortcutApplyOutcome {
                                report,
                                manifest,
                                failures,
                            } = outcome;
                            self.launcher.pinned_shortcuts = manifest.entries;
                            let summary = format!(
                                "created={} removed={} skipped={}",
                                report.created, report.removed, report.skipped
                            );
                            match event.kind {
                                ShortcutJobKind::PhonePin {
                                    package,
                                    location,
                                    pinned,
                                } => {
                                    crate::shell_log!(
                                        "phone shortcut {}: {package} ({}) {summary}",
                                        if pinned { "pinned" } else { "unpinned" },
                                        location.as_str()
                                    );
                                }
                                ShortcutJobKind::AospSync => {
                                    crate::shell_log!("AOSP shortcuts synced: {summary}");
                                }
                                ShortcutJobKind::AospCleanup => {
                                    crate::shell_log!("AOSP shortcuts cleaned up: {summary}");
                                }
                            }
                            if !failures.is_empty() {
                                let detail = failures.join("; ");
                                crate::shell_log!("shortcut failures: {detail}");
                                self.report_error("Shortcut failed", detail);
                            }
                        }
                        Err(error) => match event.kind {
                            ShortcutJobKind::PhonePin {
                                package,
                                location,
                                pinned,
                            } => {
                                crate::shell_log!(
                                    "phone shortcut {} failed for {package} ({}): {error}",
                                    if pinned { "pin" } else { "unpin" },
                                    location.as_str()
                                );
                                let title =
                                    if matches!(&error, ShortcutFsError::UnsupportedPlatform) {
                                        "Windows only"
                                    } else {
                                        "Shortcut failed"
                                    };
                                self.report_error(title, error.to_string());
                            }
                            ShortcutJobKind::AospSync | ShortcutJobKind::AospCleanup => {
                                if matches!(&error, ShortcutFsError::UnsupportedPlatform) {
                                    crate::shell_log!("shortcut sync skipped: Windows only");
                                } else {
                                    crate::shell_log!("shortcut sync failed: {error}");
                                    self.report_error("Shortcut failed", error.to_string());
                                }
                            }
                        },
                    }
                    ctx.request_repaint();
                }
            }
        }
    }
}

fn run_launcher_command(command: LauncherCommand, data_dir: &Path) -> Result<String, String> {
    let spec = cli_command_spec(&command, data_dir)?;
    run_cli(&spec)
}

fn absolute_data_dir(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

fn display_data_dir(path: &Path) -> String {
    let absolute = absolute_data_dir(path);
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        if let Ok(relative) = absolute.strip_prefix(PathBuf::from(local)) {
            let relative = relative.to_string_lossy().replace('/', "\\");
            return if relative.is_empty() {
                "%LOCALAPPDATA%".to_owned()
            } else {
                format!("%LOCALAPPDATA%\\{relative}")
            };
        }
    }
    absolute
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| absolute.display().to_string())
}

fn sibling_cli() -> Result<PathBuf, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("cannot find the shell binary: {error}"))?;
    let parent = executable
        .parent()
        .ok_or_else(|| "the shell binary has no parent directory".to_owned())?;
    let name = if cfg!(windows) {
        "serapis.exe"
    } else {
        "serapis"
    };
    let path = parent.join(name);
    if !path.is_file() {
        return Err(format!(
            "serapis CLI not found beside the shell at {}",
            path.display()
        ));
    }
    Ok(path)
}

fn run_cli(spec: &crate::launcher::CliCommandSpec) -> Result<String, String> {
    let cli = sibling_cli()?;
    let mut command = ProcessCommand::new(cli);
    command.args(&spec.args);
    if let Some(directory) = &spec.working_dir {
        command.current_dir(directory);
    }
    hide_child_console(&mut command);
    let output = command
        .output()
        .map_err(|error| format!("cannot run serapis: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        if !stderr.trim().is_empty() {
            Err(stderr.trim().to_owned())
        } else if !stdout.trim().is_empty() {
            Err(stdout.trim().to_owned())
        } else {
            Err(format!("serapis exited with {}", output.status))
        }
    }
}

fn preflight_script() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SERAPIS_PREFLIGHT") {
        return Some(PathBuf::from(path));
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            let candidate = parent.join("preflight-windows.ps1");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let candidate = PathBuf::from("tools")
        .join("windows")
        .join("preflight-windows.ps1");
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

fn run_preflight(data_dir: &Path) -> PreflightSummary {
    if !cfg!(windows) {
        return PreflightSummary::unavailable("preflight is available on Windows only");
    }
    let Some(script) = preflight_script() else {
        return PreflightSummary::unavailable("preflight-windows.ps1 not found");
    };
    let mut command = ProcessCommand::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .arg("-DataDir")
        .arg(data_dir);
    hide_child_console(&mut command);
    match command.output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let summary = PreflightSummary::parse(&stdout);
            if summary.available {
                summary
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let reason = if stderr.trim().is_empty() {
                    "preflight script produced no checks".to_owned()
                } else {
                    stderr.trim().to_owned()
                };
                PreflightSummary::unavailable(reason)
            }
        }
        Err(error) => PreflightSummary::unavailable(format!("cannot run preflight: {error}")),
    }
}

fn transfer_from_setup(progress: SetupProgress) -> ImageTransferProgress {
    let (kind, cancellable) = match progress.phase {
        SetupPhase::Verifying => (ImageTransferKind::Verify, true),
        SetupPhase::Extracting => (ImageTransferKind::Extract, true),
        SetupPhase::Assembling => (ImageTransferKind::Assemble, true),
        SetupPhase::Finalizing => (ImageTransferKind::Assemble, false),
    };
    ImageTransferProgress {
        kind,
        downloaded_bytes: progress.done_bytes,
        total_bytes: progress.total_bytes.unwrap_or(0),
        cancellable,
    }
}

fn setup_error_label(error: &SetupError) -> &'static str {
    match error {
        SetupError::Cancelled => "Setup cancelled",
        SetupError::ToolMissing(_) => "Extract tool missing",
        SetupError::UnsafeArchive(_) => "Unsafe archive",
        SetupError::InvalidArchive(_) => "Invalid archive",
        SetupError::InsufficientSpace { .. } | SetupError::NoSpace => "Not enough space",
        SetupError::PartialImage => "Partial image",
        SetupError::InvalidImage(_) => "Invalid image",
        SetupError::Gpt(_) | SetupError::Session(_) | SetupError::Io { .. } => "Setup failed",
        SetupError::Overflow => "Setup failed",
        _ => "Setup failed",
    }
}

fn manifest_error_label(error: &ManifestError) -> &'static str {
    if error.is_unavailable() {
        return "Channel unavailable";
    }
    match error {
        ManifestError::Fetch(_) => "Download failed",
        _ => "Channel invalid",
    }
}

fn download_error_label(error: &DownloadError) -> &'static str {
    if error.is_unavailable() {
        return "Image unavailable";
    }
    match error {
        DownloadError::DigestMismatch => "SHA-256 mismatch",
        _ => "Download failed",
    }
}

fn audio_volume_error_label(error: &AudioVolumeError) -> &'static str {
    match error {
        AudioVolumeError::Unsupported => "Windows only",
        AudioVolumeError::Timeout => "Timed out",
        AudioVolumeError::Unavailable | AudioVolumeError::Failed(_) => "Volume failed",
    }
}

fn action_error_title(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("session config")
        || lower.contains("serapis init")
        || lower.contains("no session")
    {
        "Session missing"
    } else {
        "Action failed"
    }
}

fn aosp_shortcut_desired_apps(packages: &[String]) -> Vec<(String, String)> {
    let mut seen_packages = HashSet::new();
    let mut used_labels = HashSet::new();
    let mut desired = Vec::new();
    for package in packages {
        if !seen_packages.insert(package.as_str()) {
            continue;
        }
        if crate::shortcuts::app_user_model_id(package).is_err() {
            crate::shell_log!("skipping invalid AOSP shortcut package: {package}");
            continue;
        }
        let display = crate::launcher_ui::display_app_label(package);
        let candidates = [
            display.clone(),
            format!("{display} ({package})"),
            package.clone(),
        ];
        for candidate in candidates {
            if crate::shortcuts::build_shortcut_launch_spec(
                crate::shortcuts::ShortcutOwner::CustomAosp,
                package,
                &candidate,
            )
            .is_err()
            {
                continue;
            }
            if used_labels.insert(candidate.to_lowercase()) {
                desired.push((package.clone(), candidate));
                break;
            }
        }
    }
    desired
}

fn adb_error_label(error: &AdbError, operation: &'static str) -> &'static str {
    match error {
        AdbError::MissingAdb => "ADB missing",
        AdbError::Timeout => "Timed out",
        AdbError::InvalidInput(_) => "Invalid input",
        AdbError::Spawn(_) | AdbError::Failed(_) => operation,
    }
}

fn log_excerpt(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut excerpt: String = collapsed.chars().take(200).collect();
    if collapsed.chars().count() > 200 {
        excerpt.push_str("...");
    }
    excerpt
}

fn hide_child_console(command: &mut ProcessCommand) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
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
            self.refresh_launcher_state(ctx);
        }
        let show_logs = self.launcher.show_logs;
        if show_logs != self.logs_notifier_active {
            self.logs_notifier_active = show_logs;
            if show_logs {
                let ctx = ctx.clone();
                crate::log_buffer::set_repaint_notifier(Some(std::sync::Arc::new(move || {
                    ctx.request_repaint();
                })));
            } else {
                crate::log_buffer::set_repaint_notifier(None);
            }
        }
        self.poll_launcher_events(ctx);
        self.poll_ipc(ctx);
        self.drive_pending_launch_app(ctx);
        for window in self.scrcpy.reap_exited() {
            crate::shell_log!("scrcpy window {} ({}) closed", window.id, window.package);
            if window.is_media_owner {
                crate::shell_log!("scrcpy audio and clipboard ownership released");
            }
            if self.message.is_empty() {
                self.message = "Window closed".to_owned();
            }
        }
        if self.scrcpy.active_count() > 0 {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
        if !self.audio_volume_started {
            self.audio_volume_started = true;
            self.refresh_audio_volume(ctx);
        }
        if (self.launcher.mode == LauncherMode::MyPhone || self.launcher.setup_active)
            && self.launcher.adb_status.is_none()
            && !self.phone_tools_running
        {
            self.refresh_phone_tools(ctx);
        }
        if self.launcher.mode == LauncherMode::MyPhone
            && self.launcher.adb_ready()
            && !self.launcher.adb_devices_loaded
            && !self.launcher.adb_busy
        {
            self.refresh_adb_devices(ctx);
        }
        if self.launcher.preflight.is_none() && !self.launcher.busy.preflight {
            self.dispatch_preflight(ctx);
        }
        if self.launcher.phase == LauncherPhase::Booting
            && self.launcher_polled.elapsed() >= Duration::from_secs(1)
        {
            self.refresh_launcher_state(ctx);
        }
        if self.launcher.phase == LauncherPhase::Booting {
            ctx.request_repaint_after(Duration::from_secs(1));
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
        self.start_next_launch(ctx);
        let (tasks, close_requests) = self.show_task_viewports(ctx);
        self.handle_close_requests(ctx, close_requests);
        self.poll_close_outcomes();
        self.apply_focus_handoff(ctx);
        self.try_attach_pending(ctx, &tasks);
        self.poll_icon_outcomes();
        self.sync_resizes(ctx);
        self.sync_focus(ctx);
        if !self.close_pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.launch_pending.is_some() || !self.launch_queue.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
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
            self.handle_launcher_intent(ctx, intent);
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

    #[test]
    fn focus_handoff_picks_a_surviving_attached_task() {
        let mut registry = crate::tasks::TaskRegistry::with_displays(vec![0, 2, 3]);
        registry.register(13, "com.android.settings", 0).unwrap();
        registry.register(14, "dev.serapis.fixture.two", 2).unwrap();
        registry
            .register(15, "dev.serapis.fixture.three", 3)
            .unwrap();
        registry.set_attached(13, 101, 201).unwrap();
        registry.set_attached(14, 102, 202).unwrap();
        registry.set_attached(15, 103, 203).unwrap();
        let mut closing = HashSet::from([14, 15]);
        assert_eq!(
            focus_handoff_survivor(&registry, &closing),
            Some(13),
            "a closing task is not a handoff target"
        );
        registry.remove(13);
        closing.remove(&14);
        assert_eq!(focus_handoff_survivor(&registry, &closing), Some(14));
        closing.insert(14);
        assert_eq!(focus_handoff_survivor(&registry, &closing), None);
    }

    #[test]
    fn resize_retries_are_bounded() {
        assert!(resize_retry_allowed(0));
        assert!(resize_retry_allowed(MAX_RESIZE_RETRIES - 1));
        assert!(!resize_retry_allowed(MAX_RESIZE_RETRIES));
    }

    #[test]
    fn manifest_and_download_errors_map_to_honest_unavailable_labels() {
        assert_eq!(
            manifest_error_label(&ManifestError::ManifestForbidden),
            "Channel unavailable"
        );
        assert_eq!(
            manifest_error_label(&ManifestError::ManifestNotFound),
            "Channel unavailable"
        );
        assert_eq!(
            manifest_error_label(&ManifestError::Fetch("timeout".to_owned())),
            "Download failed"
        );
        assert_eq!(
            manifest_error_label(&ManifestError::InvalidSha256),
            "Channel invalid"
        );
        assert_eq!(
            download_error_label(&DownloadError::HttpStatus(403)),
            "Image unavailable"
        );
        assert_eq!(
            download_error_label(&DownloadError::HttpStatus(404)),
            "Image unavailable"
        );
        assert_eq!(
            download_error_label(&DownloadError::HttpStatus(500)),
            "Download failed"
        );
        assert_eq!(
            download_error_label(&DownloadError::Cancelled),
            "Download failed"
        );
    }

    #[test]
    fn a_relative_data_dir_is_absolute_for_child_working_directory() {
        let resolved = absolute_data_dir(Path::new("data"));
        assert!(resolved.is_absolute(), "{}", resolved.display());
        assert!(resolved.ends_with("data"), "{}", resolved.display());
    }

    #[test]
    fn aosp_shortcut_labels_disambiguate_collisions_and_skip_invalid_packages() {
        let packages = vec![
            "com.foo.Phone".to_owned(),
            "com.bar.Phone".to_owned(),
            "invalid".to_owned(),
            "com.foo.Phone".to_owned(),
            "com.example.CON".to_owned(),
        ];
        let desired = aosp_shortcut_desired_apps(&packages);
        assert_eq!(desired.len(), 3);
        assert_eq!(desired[0], ("com.foo.Phone".to_owned(), "Phone".to_owned()));
        assert_eq!(
            desired[1],
            (
                "com.bar.Phone".to_owned(),
                "Phone (com.bar.Phone)".to_owned()
            )
        );
        assert_eq!(
            desired[2],
            (
                "com.example.CON".to_owned(),
                "CON (com.example.CON)".to_owned()
            )
        );
    }

    #[test]
    fn setup_progress_maps_to_ui_stages() {
        let stages = [
            (SetupPhase::Verifying, ImageTransferKind::Verify, true),
            (SetupPhase::Extracting, ImageTransferKind::Extract, true),
            (SetupPhase::Assembling, ImageTransferKind::Assemble, true),
            (SetupPhase::Finalizing, ImageTransferKind::Assemble, false),
        ];
        for (phase, kind, cancellable) in stages {
            let progress = transfer_from_setup(SetupProgress {
                phase,
                done_bytes: 7,
                total_bytes: Some(10),
            });
            assert_eq!(progress.kind, kind);
            assert_eq!(progress.kind.label(), kind.label());
            assert!(progress.cancellable == cancellable);
            assert_eq!(progress.downloaded_bytes, 7);
            assert_eq!(progress.total_bytes, 10);
        }
    }

    #[test]
    fn setup_errors_map_to_actionable_labels() {
        assert_eq!(
            setup_error_label(&SetupError::ToolMissing("tar".to_owned())),
            "Extract tool missing"
        );
        assert_eq!(
            setup_error_label(&SetupError::UnsafeArchive("entry".to_owned())),
            "Unsafe archive"
        );
        assert_eq!(
            setup_error_label(&SetupError::InvalidArchive("zip".to_owned())),
            "Invalid archive"
        );
        assert_eq!(
            setup_error_label(&SetupError::InsufficientSpace {
                required: 10,
                available: 1
            }),
            "Not enough space"
        );
        assert_eq!(
            setup_error_label(&SetupError::InvalidImage("boot".to_owned())),
            "Invalid image"
        );
        assert_eq!(setup_error_label(&SetupError::Cancelled), "Setup cancelled");
    }
}
