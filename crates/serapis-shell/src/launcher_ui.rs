//! Material 3 Expressive landscape bento launcher. It renders state and returns intents to
//! `window.rs` without performing I/O.

mod home;
mod image_ui;
mod phone_tools_ui;
mod settings;
mod setup;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, RichText, Ui};

use crate::adb_client::{AdbDevice, AdbTransport, PhoneApp};
use crate::icons::Icon;
use crate::launcher::{LauncherBusy, LauncherPhase, PreflightSummary, action_availability};
use crate::launcher_settings::LauncherMode;
use crate::phone_setup::{PhoneToolsProgress, progress_percent};
use crate::phone_tools::ToolStatus;
use crate::scrcpy_runner::ScrcpyWindowInfo;
use crate::shortcuts::{ShortcutEntry, ShortcutLocation, ShortcutOwner};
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
    "OK",
    "Action failed",
    "Session missing",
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
    CancelPhoneToolsSetup,
    LocatePhoneToolsFolder,
    SetPhoneToolsDir(PathBuf),
    SetupAospImage,
    CancelImageTransfer,
    ImportImage,
}

const ERROR_DIALOG_QUEUE_LIMIT: usize = 8;

/// One dismissible Material 3 AlertDialog error message.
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

/// Outcome of one frame of the Material 3 error dialog.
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
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return apps.iter().map(String::as_str).collect();
    }
    apps.iter()
        .map(String::as_str)
        .filter(|package| matches_needle(&display_app_label(package), package, &needle))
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
    pub phone_tools_progress: Option<PhoneToolsProgress>,
    pub phone_tools_error: Option<String>,
    pub image_transfer: Option<ImageTransferProgress>,
    pub channel_error: Option<String>,
    pub image_import_error: Option<String>,
    pub error_dialog: Option<ErrorDialog>,
    error_dialog_queue: VecDeque<ErrorDialog>,
    pub app_search_input: String,
    pub phone_app_search_input: String,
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
            phone_tools_progress: None,
            phone_tools_error: None,
            image_transfer: None,
            channel_error: None,
            image_import_error: None,
            error_dialog: None,
            error_dialog_queue: VecDeque::new(),
            app_search_input: String::new(),
            phone_app_search_input: String::new(),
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

    /// Open a dismissible Material 3 error dialog for an action failure.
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
