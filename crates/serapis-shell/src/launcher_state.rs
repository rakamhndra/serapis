//! Toolkit-neutral launcher state and pure helpers.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use crate::adb_client::{AdbDevice, AdbTransport, PhoneApp};
use crate::launcher::{LauncherBusy, LauncherPhase, PreflightSummary};
use crate::launcher_settings::LauncherMode;
use crate::phone_setup::{PhoneToolsProgress, progress_percent};
use crate::phone_tools::ToolStatus;
use crate::scrcpy_runner::ScrcpyWindowInfo;
use crate::shortcuts::{ShortcutEntry, ShortcutLocation, ShortcutOwner};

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
    "Profile",
    "Installed apps",
    "Refresh apps",
    "Search apps",
    "Search phone apps",
    "No matches",
    "Start session",
    "Loading...",
    "No apps",
    "Launch",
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
    "Active windows",
    "No active windows",
    "Close",
    "Window launched",
    "Window closed",
    "APK",
    "APK path",
    "Browse",
    "APK selected",
    "Install APK",
    "Session required",
    "Session ready",
    "Installing...",
    "APK installed",
    "APK queued",
    "Device mode",
    "Appearance",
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
    "Channel unavailable",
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
    "ADB",
    "ADB connection",
    "Wireless IP:port",
    "Pairing code",
    "Connect",
    "Connecting...",
    "Pair phone",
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
    "OK",
    "Action failed",
    "Session missing",
    "No logs yet",
    "Toggle theme",
    "Setup phone tools",
    "Delete phone tools",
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
    "Downloading...",
    "Importing...",
    "Verifying...",
    "Extracting...",
    "Assembling VM disk...",
    "Download cancelled",
    "Import cancelled",
    "Setup cancelled",
    "Download failed",
    "Import failed",
    "SHA-256 mismatch",
    "Invalid archive",
    "Extract tool missing",
    "Setup failed",
    "Phone tools ready",
    "Image imported",
    "Unsafe archive",
    "Extract failed",
    "Verification failed",
    "Not enough space",
    "Picker failed",
    "Picker unavailable",
    "Save failed",
    "Image missing",
    "Image unavailable",
    "Invalid image",
    "Empty image",
    "Unsupported image",
    "Add to Start Menu",
    "Add to Desktop",
    "Remove",
    "Shortcut failed",
    "Open setup",
    "Open settings",
    "Open launcher",
    "Apply",
    "Cancel transfer",
    "Refresh phone",
    "Close phone",
    "No session configured",
    "Check shell log",
    "Not an APK",
    "File not found",
    "Image setup in progress",
    "Stop image setup first",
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
    Verify,
    Extract,
    Assemble,
}

impl ImageTransferKind {
    /// Concise status label for the active transfer.
    pub fn label(self) -> &'static str {
        match self {
            Self::Download => "Downloading...",
            Self::Import => "Importing...",
            Self::Verify => "Verifying...",
            Self::Extract => "Extracting...",
            Self::Assemble => "Assembling VM disk...",
        }
    }
}

/// Live image download or import progress shown by the launcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageTransferProgress {
    pub kind: ImageTransferKind,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub cancellable: bool,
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
    RefreshApps,
    RefreshPhoneApps,
    RefreshAdbDevices,
    ConnectPhone(String),
    PairPhone {
        host_port: String,
        code: String,
    },
    DisconnectPhone(String),
    SelectAdbDevice(String),
    SetAdbConnectionMode(AdbConnectionMode),
    SetAudioVolume(u8),
    InstallApk(PathBuf),
    LaunchApp(String),
    LaunchPhoneApp {
        serial: String,
        package: String,
        label: String,
    },
    SetPhoneShortcut {
        package: String,
        label: String,
        location: ShortcutLocation,
        pinned: bool,
    },
    ClosePhoneWindow(u64),
    BrowseApk,
    ToggleTheme,
    CopyLogs,
    ClearLogs,
    SetupContinue(LauncherMode),
    SetupCancel,
    SetMode(LauncherMode),
    DeleteImage,
    RefreshPhoneTools,
    SetupPhoneTools,
    DeletePhoneTools,
    CancelPhoneToolsSetup,
    LocatePhoneToolsFolder,
    SetPhoneToolsDir(PathBuf),
    SetupAospImage,
    CancelImageTransfer,
    ImportImage,
}

const ERROR_DIALOG_QUEUE_LIMIT: usize = 8;

/// One dismissible error dialog message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorDialog {
    pub title: String,
    pub message: String,
}

impl ErrorDialog {
    /// Build an error dialog with a concise title and selectable body text.
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
        }
    }

    /// Text placed on the clipboard by the dialog Copy action.
    pub fn copy_text(&self) -> String {
        self.message.clone()
    }
}

/// Outcome of one frame of the error dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorDialogAction {
    Copy(String),
    Dismiss,
}

/// Case-insensitive live app search across display label and package name.
///
/// An empty or whitespace-only query matches every app.
pub fn app_matches_query(label: &str, package: &str, query: &str) -> bool {
    let needle = query.trim().to_lowercase();
    matches_needle(label, package, &needle)
}

fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let haystack_bytes = haystack.as_bytes();
        let needle = needle_lower.as_bytes();
        if needle.len() > haystack_bytes.len() {
            return false;
        }
        return haystack_bytes.windows(needle.len()).any(|window| {
            window
                .iter()
                .zip(needle)
                .all(|(left, right)| left.to_ascii_lowercase() == *right)
        });
    }
    haystack.to_lowercase().contains(needle_lower)
}

fn matches_needle(label: &str, package: &str, needle_lower: &str) -> bool {
    needle_lower.is_empty()
        || contains_ignore_case(label, needle_lower)
        || contains_ignore_case(package, needle_lower)
}

/// Filter installed AOSP packages by their display label or package name.
pub fn filter_aosp_apps<'a>(apps: &'a [String], query: &str) -> Vec<&'a str> {
    filter_aosp_apps_with_labels(apps, &HashMap::new(), query)
}

/// Filter installed AOSP packages using cached real labels with the package-tail fallback.
pub fn filter_aosp_apps_with_labels<'a>(
    apps: &'a [String],
    labels: &HashMap<String, String>,
    query: &str,
) -> Vec<&'a str> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return apps.iter().map(String::as_str).collect();
    }
    apps.iter()
        .map(String::as_str)
        .filter(|package| matches_needle(&app_label_from(labels, package), package, &needle))
        .collect()
}

/// Filter phone apps by their display label or package name.
pub fn filter_phone_apps<'a>(apps: &'a [PhoneApp], query: &str) -> Vec<&'a PhoneApp> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return apps.iter().collect();
    }
    apps.iter()
        .filter(|app| matches_needle(&app.label, &app.package, &needle))
        .collect()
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
    pub app_labels: HashMap<String, String>,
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
    pub image_ready: bool,
    pub image_check_running: bool,
    pub image_error: Option<String>,
    pub image_confirm: bool,
    pub data_dir_label: String,
    pub adb_status: Option<ToolStatus>,
    pub scrcpy_status: Option<ToolStatus>,
    pub active_phone_windows: Vec<ScrcpyWindowInfo>,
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
    pub pinned_shortcuts: Vec<ShortcutEntry>,
    pub audio_volume: u8,
    pub audio_volume_ready: bool,
    pub audio_volume_error: Option<String>,
    pub phone_tools_dir_input: String,
    pub phone_tools_dir: Option<PathBuf>,
    pub phone_tools_progress: Option<PhoneToolsProgress>,
    pub phone_tools_error: Option<String>,
    pub image_transfer: Option<ImageTransferProgress>,
    pub channel_error: Option<String>,
    pub image_import_error: Option<String>,
    pub notice: Option<String>,
    pub error_dialog: Option<ErrorDialog>,
    error_dialog_queue: VecDeque<ErrorDialog>,
    pub app_search_input: String,
    pub phone_app_search_input: String,
    #[expect(
        dead_code,
        reason = "the WinUI 3 logs dock adapter lands in the next slice"
    )]
    pub(crate) logs_generation: u64,
    #[expect(
        dead_code,
        reason = "the WinUI 3 logs dock adapter lands in the next slice"
    )]
    pub(crate) logs_text: String,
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
            app_labels: HashMap::new(),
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
            image_ready: false,
            image_check_running: false,
            image_error: None,
            image_confirm: false,
            data_dir_label: String::new(),
            adb_status: None,
            scrcpy_status: None,
            active_phone_windows: Vec::new(),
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
            pinned_shortcuts: Vec::new(),
            audio_volume: 0,
            audio_volume_ready: false,
            audio_volume_error: None,
            phone_tools_dir_input: String::new(),
            phone_tools_dir: None,
            phone_tools_progress: None,
            phone_tools_error: None,
            image_transfer: None,
            channel_error: None,
            image_import_error: None,
            notice: None,
            error_dialog: None,
            error_dialog_queue: VecDeque::new(),
            app_search_input: String::new(),
            phone_app_search_input: String::new(),
            logs_generation: 0,
            logs_text: String::new(),
        }
    }
}

impl LauncherView {
    /// Cached real label for one AOSP package, falling back to the package-tail heuristic.
    pub fn app_label(&self, package: &str) -> String {
        app_label_from(&self.app_labels, package)
    }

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

    /// Whether the manifest currently pins this My Phone package at a location.
    pub fn is_phone_pinned(&self, package: &str, location: ShortcutLocation) -> bool {
        self.pinned_shortcuts.iter().any(|entry| {
            entry.owner == ShortcutOwner::MyPhone
                && entry.location == location
                && entry.package == package
        })
    }

    /// Whether the cached scrcpy probe is ready to spawn virtual-display windows.
    pub fn scrcpy_ready(&self) -> bool {
        matches!(self.scrcpy_status.as_ref(), Some(ToolStatus::Ready { .. }))
    }

    /// Open a dismissible error dialog for an action failure.
    pub fn open_error_dialog(&mut self, title: impl Into<String>, message: impl Into<String>) {
        let dialog = ErrorDialog::new(title, message);
        if self.error_dialog.as_ref() == Some(&dialog) || self.error_dialog_queue.contains(&dialog)
        {
            return;
        }
        if self.error_dialog.is_some() {
            if self.error_dialog_queue.len() >= ERROR_DIALOG_QUEUE_LIMIT
                && let Some(dropped) = self.error_dialog_queue.pop_front()
            {
                crate::shell_log!("error dialog queue full; dropped older {}", dropped.title);
            }
            self.error_dialog_queue.push_back(dialog);
        } else {
            self.error_dialog = Some(dialog);
        }
    }

    /// Copyable body text for the open error dialog.
    pub fn error_dialog_copy_text(&self) -> Option<String> {
        self.error_dialog.as_ref().map(ErrorDialog::copy_text)
    }

    /// Dismiss the open error dialog and show the next queued failure, if any.
    pub fn dismiss_error_dialog(&mut self) {
        self.error_dialog = self.error_dialog_queue.pop_front();
    }

    /// Clear the dismissible success notice.
    pub fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    /// Dismiss the error dialog when Escape is pressed; returns whether it closed.
    pub fn handle_error_dialog_escape(&mut self, escape_pressed: bool) -> bool {
        if escape_pressed && self.error_dialog.is_some() {
            self.dismiss_error_dialog();
            true
        } else {
            false
        }
    }
}

/// Cached real app label, or the package-tail heuristic when the cache has none.
pub fn app_label_from(labels: &HashMap<String, String>, package: &str) -> String {
    labels
        .get(package)
        .map(String::as_str)
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| display_app_label(package))
}

pub fn display_app_label(package: &str) -> String {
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
