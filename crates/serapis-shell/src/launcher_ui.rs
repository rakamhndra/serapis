//! Material 3 Expressive landscape bento launcher. It renders state and returns intents to
//! `window.rs` without performing I/O.

mod home;
mod image_ui;
mod phone_tools_ui;
mod settings;
mod setup;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, RichText, Ui};

use crate::adb_client::{AdbDevice, AdbTransport, PhoneApp};
use crate::icons::Icon;
use crate::launcher::{LauncherBusy, LauncherPhase, PreflightSummary, action_availability};
use crate::launcher_settings::LauncherMode;
use crate::phone_setup::{PhoneToolsProgress, progress_percent};
use crate::phone_tools::ToolStatus;
use crate::theme;
use crate::ui_components::{self, ActionButton};

/// Every fixed visible launcher label, kept together for minimal-copy checks.
pub const UI_LABELS: &[&str] = &[
    "Home",
    "Settings",
    "Serapis",
    "Serapis Setup",
    "AOSP LocalVm",
    "My Phone AdbPhone",
    "LocalVm",
    "AdbPhone",
    "AdbPhone · Pairing pending",
    "LocalVm · WHPX",
    "Start Serapis",
    "Stop",
    "Refresh",
    "Stopped",
    "Booting",
    "Ready",
    "Error",
    "No session",
    "PID",
    "Profile",
    "Installed apps",
    "Refresh apps",
    "Start session",
    "Loading...",
    "No apps",
    "Launch",
    "Screenshot",
    "Package",
    "Package name",
    "Developer",
    "Not loaded",
    "Not available",
    "Preflight",
    "Checking...",
    "Not checked",
    "Checks",
    "Image size",
    "Image needed",
    "No image",
    "Image ready",
    "Image downloaded",
    "Image check failed",
    "Partial image",
    "Checking image...",
    "Check image",
    "Image files",
    "No image files",
    "Audio",
    "Volume",
    "Volume failed",
    "APK",
    "APK path",
    "Install APK",
    "Session required",
    "Session ready",
    "Installing...",
    "APK installed",
    "APK queued",
    "Device mode",
    "Appearance",
    "M3 Expressive",
    "Dark theme",
    "Light theme",
    "Show logs",
    "AOSP image",
    "Image",
    "Delete image",
    "Confirm delete",
    "Cancel",
    "Channel missing",
    "Channel invalid",
    "Partial delete",
    "Image deleted",
    "Delete failed",
    "Mode save failed",
    "Setup complete",
    "Stop session first",
    "Stop download first",
    "Diagnostics",
    "Config & bundle export",
    "Data folder",
    "Config schema",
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
    "No active windows",
    "ADB",
    "ADB connection",
    "Wireless IP:port",
    "Pairing code",
    "Connect",
    "Connecting...",
    "Pair Phone",
    "Pairing complete",
    "Pairing...",
    "Disconnect",
    "Disconnecting...",
    "Disconnected",
    "Phone connected",
    "Phone disconnected",
    "Refresh devices",
    "Devices",
    "No devices",
    "No device",
    "Connected",
    "Unauthorized",
    "Offline",
    "Unknown",
    "USB",
    "Wireless",
    "Wired",
    "Invalid address",
    "Invalid code",
    "Invalid input",
    "Pair failed",
    "Connect failed",
    "Disconnect failed",
    "Apps failed",
    "ADB failed",
    "Timed out",
    "Working...",
    "Device ready",
    "Device required",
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
    "ADB 37.0.4",
    "scrcpy 5.1",
    "Setup",
    "AOSP",
    "Recommended",
    "ADB/scrcpy pending",
    "Auto Start Menu",
    "ADB not required",
    "Select AOSP",
    "Select My Phone",
    "Continue",
    "Logs",
    "Show",
    "Hide",
    "Copy",
    "Clear",
    "No logs yet",
    "Toggle theme",
    "Setup Phone Tools",
    "Locate folder",
    "Tools folder",
    "Tools folder saved",
    "Tools folder missing",
    "Tools missing",
    "Windows only",
    "Install failed",
    "Cleanup failed",
    "Phone tools failed",
    "Setup AOSP",
    "Import image",
    "Channel URL needed",
    "Channel manifest URL",
    "Downloading...",
    "Importing...",
    "Download cancelled",
    "Import cancelled",
    "Download failed",
    "Import failed",
    "SHA-256 mismatch",
    "Phone tools ready",
    "Image imported",
    "URL saved",
    "URL cleared",
    "Invalid URL",
    "Unsafe archive",
    "Extract failed",
    "Verification failed",
    "Not enough space",
    "Picker failed",
    "Picker unavailable",
    "Save failed",
    "Image missing",
    "Invalid image",
    "Empty image",
    "Unsupported image",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdbConnectionMode {
    Wireless,
    #[default]
    Wired,
}

impl AdbConnectionMode {
    /// Concise mode button label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Wireless => "Wireless",
            Self::Wired => "Wired",
        }
    }

    /// Whether a device belongs to the selected connection mode.
    pub fn matches_transport(self, transport: AdbTransport) -> bool {
        match self {
            Self::Wireless => transport == AdbTransport::Wireless,
            Self::Wired => transport == AdbTransport::Usb,
        }
    }
}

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

/// Which image operation is currently transferring bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageTransferKind {
    Download,
    Import,
}

impl ImageTransferKind {
    /// Concise status label for the active transfer.
    pub fn label(self) -> &'static str {
        match self {
            Self::Download => "Downloading...",
            Self::Import => "Importing...",
        }
    }
}

/// Live image download or import progress shown by the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageTransferProgress {
    pub kind: ImageTransferKind,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

impl ImageTransferProgress {
    /// Percentage clamped to `0..=100`, or zero when the total is unknown.
    pub fn percent(self) -> u8 {
        progress_percent(self.downloaded_bytes, self.total_bytes)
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
    RefreshPhoneApps,
    RefreshAdbDevices,
    ConnectPhone(String),
    PairPhone { host_port: String, code: String },
    DisconnectPhone(String),
    SelectAdbDevice(String),
    SetAdbConnectionMode(AdbConnectionMode),
    SetAudioVolume(u8),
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
    SetupPhoneTools,
    CancelPhoneToolsSetup,
    LocatePhoneToolsFolder,
    SetPhoneToolsDir(PathBuf),
    SetupAospImage,
    CancelImageTransfer,
    ImportImage,
    SetChannelManifestUrl(String),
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
    pub image_files: Vec<(String, u64)>,
    pub image_check_running: bool,
    pub image_error: Option<String>,
    pub image_confirm: bool,
    pub data_dir_label: String,
    pub adb_status: Option<ToolStatus>,
    pub scrcpy_status: Option<ToolStatus>,
    pub active_windows: usize,
    pub adb_host_port_input: String,
    pub adb_pairing_code_input: String,
    pub adb_devices: Vec<AdbDevice>,
    pub adb_selected_serial: Option<String>,
    pub adb_connection_mode: AdbConnectionMode,
    pub adb_busy: bool,
    pub adb_devices_loaded: bool,
    pub adb_error: Option<String>,
    pub phone_apps: Vec<PhoneApp>,
    pub phone_apps_loading: bool,
    pub phone_apps_error: Option<String>,
    pub audio_volume: u8,
    pub audio_volume_ready: bool,
    pub audio_volume_error: Option<String>,
    pub phone_tools_dir_input: String,
    pub phone_tools_progress: Option<PhoneToolsProgress>,
    pub phone_tools_error: Option<String>,
    pub image_transfer: Option<ImageTransferProgress>,
    pub channel_manifest_url_input: String,
    pub channel_error: Option<String>,
    pub image_import_error: Option<String>,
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
            image_files: Vec::new(),
            image_check_running: false,
            image_error: None,
            image_confirm: false,
            data_dir_label: String::new(),
            adb_status: None,
            scrcpy_status: None,
            active_windows: 0,
            adb_host_port_input: String::new(),
            adb_pairing_code_input: String::new(),
            adb_devices: Vec::new(),
            adb_selected_serial: None,
            adb_connection_mode: AdbConnectionMode::default(),
            adb_busy: false,
            adb_devices_loaded: false,
            adb_error: None,
            phone_apps: Vec::new(),
            phone_apps_loading: false,
            phone_apps_error: None,
            audio_volume: 0,
            audio_volume_ready: false,
            audio_volume_error: None,
            phone_tools_dir_input: String::new(),
            phone_tools_progress: None,
            phone_tools_error: None,
            image_transfer: None,
            channel_manifest_url_input: String::new(),
            channel_error: None,
            image_import_error: None,
            logs_generation: 0,
            logs_text: String::new(),
            logs_rich: None,
            logs_cached_dark: false,
        }
    }
}

impl LauncherView {
    /// Whether the cached adb probe is ready for live My Phone operations.
    pub fn adb_ready(&self) -> bool {
        matches!(self.adb_status.as_ref(), Some(ToolStatus::Ready { .. }))
    }

    /// The currently selected ADB device, if it is still in the device list.
    pub fn selected_adb_device(&self) -> Option<&AdbDevice> {
        let serial = self.adb_selected_serial.as_deref()?;
        self.adb_devices
            .iter()
            .find(|device| device.serial == serial)
    }

    /// The selected ADB device only when it is authorized and ready.
    pub fn selected_connected_device(&self) -> Option<&AdbDevice> {
        self.selected_adb_device()
            .filter(|device| device.is_connected())
    }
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
pub fn show(ui: &mut Ui, view: &mut LauncherView, message: &str) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let availability = action_availability(view.phase, view.pid.is_some(), &view.busy);
    let mut intents = Vec::new();

    if view.setup_active {
        setup::setup_view(ui, view, message, roles, &mut intents);
        return intents;
    }

    if !message.is_empty() {
        ui.label(
            RichText::new(message)
                .font(theme::font_body_md())
                .color(roles.on_surface_variant),
        );
        ui.add_space(theme::SPACE[2]);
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

pub(super) fn display_app_label(package: &str) -> String {
    let tail = package.rsplit('.').next().unwrap_or(package);
    let mut chars = tail.chars();
    match chars.next() {
        Some(first) => {
            let mut label = first.to_uppercase().collect::<String>();
            label.push_str(chars.as_str());
            label
        }
        None => package.to_owned(),
    }
}

/// Draw the compact bottom Logs dock bar and, only when expanded, Copy/Clear and the log text.
pub fn logs_dock(ui: &mut Ui, view: &mut LauncherView) -> Vec<LauncherIntent> {
    let roles = theme::roles(view.dark);
    let dark = view.dark;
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
    if view.logs_rich.is_none() {
        view.logs_rich = Some(Arc::new(
            RichText::new(view.logs_text.clone())
                .font(theme::font_mono_sm())
                .color(roles.on_surface),
        ));
    }
    if let Some(logs) = view.logs_rich.clone() {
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
    }
    intents
}
