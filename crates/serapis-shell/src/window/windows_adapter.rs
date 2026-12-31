//! WinUI 3 host adapter for the launcher controller.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows_pickers::OpenFilePicker;
use windows_reactor::*;

use crate::adb_client::{AdbDevice, AdbDeviceState, AdbTransport, PhoneApp};
use crate::hint::{DEFAULT_HOVER_HINT_DELAY, DelayedHover};
use crate::image_store::format_freed_bytes;
use crate::launcher::{
    ActionAvailability, LauncherBusy, LauncherPhase, action_availability, is_apk_path,
};
use crate::launcher_settings::LauncherMode;
use crate::launcher_state::{
    AdbConnectionMode, ErrorDialog, ImageTransferProgress, LauncherIntent, LauncherTab,
    LauncherView, app_label_from, filter_phone_apps,
};
use crate::palette::{DARK, Rgb};
use crate::phone_setup::PhoneToolsProgress;
use crate::phone_tools::{ToolKind, ToolStatus, parse_host_port, validate_pairing_code};
use crate::scrcpy_runner::ScrcpyWindowInfo;
use crate::shortcuts::{ShortcutEntry, ShortcutLocation, ShortcutOwner};
use crate::wake::AtomicWake;

use super::{App, IpcUiEffect, LauncherUiEffect};

const TICK_INTERVAL: Duration = Duration::from_millis(100);
const WINDOW_WIDTH: f64 = 800.0;
const WINDOW_HEIGHT: f64 = 600.0;
const SURFACE: Color = role_color(DARK.surface);
const CARD: Color = role_color(DARK.surface_container);
const MUTED: Color = role_color(DARK.on_surface_variant);
const PRIMARY: Color = role_color(DARK.primary);
const ON_PRIMARY: Color = role_color(DARK.on_primary);

const fn role_color(role: Rgb) -> Color {
    Color::rgb(role.r, role.g, role.b)
}

const ERROR_TEXT: Color = role_color(DARK.error);
const OK_TEXT: Color = role_color(DARK.secondary);

fn accent_resources() -> ResourceOverrides {
    ResourceOverrides::new()
        .set("AccentButtonBackground", PRIMARY)
        .set(
            "AccentButtonBackgroundPointerOver",
            role_color(DARK.secondary),
        )
        .set(
            "AccentButtonBackgroundPressed",
            role_color(DARK.primary_container),
        )
        .set(
            "AccentButtonBackgroundDisabled",
            role_color(DARK.surface_container_highest),
        )
        .set("AccentButtonForeground", ON_PRIMARY)
        .set(
            "AccentButtonForegroundPointerOver",
            role_color(DARK.on_secondary),
        )
        .set(
            "AccentButtonForegroundPressed",
            role_color(DARK.on_primary_container),
        )
        .set("AccentButtonForegroundDisabled", MUTED)
        .set("AccentButtonBorderBrush", PRIMARY)
        .set(
            "AccentButtonBorderBrushPointerOver",
            role_color(DARK.secondary),
        )
        .set(
            "AccentButtonBorderBrushPressed",
            role_color(DARK.primary_container),
        )
        .set(
            "AccentButtonBorderBrushDisabled",
            role_color(DARK.outline_variant),
        )
}

type SharedShell = Rc<RefCell<App>>;

#[derive(Clone)]
struct ShellHandle {
    app: SharedShell,
    window: Rc<Cell<isize>>,
    ui_wake: AtomicWake,
    start_hidden: bool,
    icon_path: Rc<str>,
    tray_refresh: Rc<RefCell<Option<Callback<()>>>>,
    quit: Rc<RefCell<Option<Callback<()>>>>,
}

impl ShellHandle {
    fn new(app: App, ui_wake: AtomicWake, start_hidden: bool, icon_path: Rc<str>) -> Self {
        Self {
            app: Rc::new(RefCell::new(app)),
            window: Rc::new(Cell::new(0)),
            ui_wake,
            start_hidden,
            icon_path,
            tray_refresh: Rc::new(RefCell::new(None)),
            quit: Rc::new(RefCell::new(None)),
        }
    }
}

impl PartialEq for ShellHandle {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.app, &other.app)
    }
}

fn restore_launcher_window(handle: isize) {
    if handle == 0 {
        return;
    }
    if let Err(error) = crate::native::show_window(handle) {
        crate::shell_log!("cannot show launcher window: {error}");
    }
    match crate::native::set_foreground(handle) {
        Ok(true) => {}
        Ok(false) => crate::shell_log!("launcher foreground request was refused"),
        Err(error) => crate::shell_log!("cannot focus launcher window: {error}"),
    }
}

fn hide_launcher_window(handle: isize) {
    if handle == 0 {
        return;
    }
    if let Err(error) = crate::native::hide_window(handle) {
        crate::shell_log!("cannot hide launcher window: {error}");
    }
}

struct ShellAppInput {
    shell: ShellHandle,
    icon_path: String,
}

fn ensure_icon(data_dir: &Path) -> Result<PathBuf, String> {
    let directory = data_dir.join("shell");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("cannot create icon folder: {error}"))?;
    let path = directory.join("serapis.ico");
    let current = std::fs::read(&path).ok();
    if current.as_deref() != Some(crate::brand::ICON_ICO) {
        std::fs::write(&path, crate::brand::ICON_ICO)
            .map_err(|error| format!("cannot write icon: {error}"))?;
    }
    std::path::absolute(&path).map_err(|error| format!("cannot resolve icon path: {error}"))
}

/// Run the WinUI 3 application until every window and the tray icon close.
pub fn run(app: App, ui_wake: AtomicWake, start_hidden: bool) -> Result<(), String> {
    crate::log_buffer::set_log_file(app.data_dir.join("shell.log"));
    let icon_path = ensure_icon(&app.data_dir)?;
    let icon_string = icon_path.to_string_lossy().into_owned();
    let shell = ShellHandle::new(app, ui_wake, start_hidden, Rc::from(icon_string.as_str()));
    let input = ShellAppInput {
        shell,
        icon_path: icon_string,
    };
    windows_reactor::App::run_application::<ShellApplication>(input)
        .map_err(|error| error.to_string())
}

#[derive(Clone)]
enum AppMessage {
    OpenLauncher,
    RefreshTray,
    Quit,
    Menu(Key),
}

struct ShellApplication {
    shell: ShellHandle,
    icon_path: String,
    tray_label: &'static str,
}

impl ShellApplication {
    fn quit(&mut self, context: &ApplicationContext<Self>) {
        {
            let mut app = self.shell.app.borrow_mut();
            app.shutdown_all();
        }
        let handle = self.shell.window.get();
        if handle != 0
            && let Err(error) = crate::native::allow_window_close(handle)
        {
            crate::shell_log!("cannot allow launcher close: {error}");
        }
        context.exit();
    }
}

impl Application for ShellApplication {
    type Input = ShellAppInput;
    type Message = AppMessage;

    fn create(input: &ShellAppInput, context: &ApplicationContext<Self>) -> Self {
        context.show_window("main");
        let tray_label = input.shell.app.borrow().tray_label();
        Self {
            shell: input.shell.clone(),
            icon_path: input.icon_path.clone(),
            tray_label,
        }
    }

    fn update(&mut self, message: AppMessage, context: &ApplicationContext<Self>) {
        match message {
            AppMessage::OpenLauncher => {
                restore_launcher_window(self.shell.window.get());
                context.show_window("main");
            }
            AppMessage::RefreshTray => {
                self.tray_label = self.shell.app.borrow().tray_label();
            }
            AppMessage::Quit => self.quit(context),
            AppMessage::Menu(key) => match key.as_str() {
                Some("open") => {
                    restore_launcher_window(self.shell.window.get());
                    context.show_window("main");
                }
                Some("toggle") => {
                    let mut app = self.shell.app.borrow_mut();
                    app.toggle_tray();
                    self.tray_label = app.tray_label();
                }
                Some("quit") => self.quit(context),
                _ => {}
            },
        }
    }

    fn view(
        &self,
        _input: &ShellAppInput,
        context: &ApplicationViewContext<Self>,
    ) -> ApplicationView {
        *self.shell.tray_refresh.borrow_mut() = Some(context.message(AppMessage::RefreshTray));
        *self.shell.quit.borrow_mut() = Some(context.message(AppMessage::Quit));
        ApplicationView::new()
            .window::<Launcher>("main", self.shell.clone())
            .notify_icon(
                "tray",
                NotifyIcon::new(self.icon_path.clone())
                    .tooltip(crate::launcher::LAUNCHER_WINDOW_TITLE)
                    .on_activate(context.callback(|_: ScreenPoint| AppMessage::OpenLauncher))
                    .menu(Menu::new(
                        [
                            MenuItem::item("open", "Open launcher"),
                            MenuItem::separator("separator"),
                            MenuItem::item("toggle", self.tray_label),
                            MenuItem::separator("separator2"),
                            MenuItem::item("quit", "Quit"),
                        ],
                        context.callback(AppMessage::Menu),
                    )),
            )
    }
}

#[derive(Clone, Debug)]
struct Snapshot {
    phase: LauncherPhase,
    has_pid: bool,
    busy: LauncherBusy,
    apps: Vec<String>,
    app_labels: HashMap<String, String>,
    apps_loading: bool,
    apps_error: bool,
    install_path: String,
    setup_active: bool,
    setup_choice: LauncherMode,
    mode: LauncherMode,
    image_ready: bool,
    image_check_running: bool,
    image_error: Option<String>,
    image_transfer: Option<ImageTransferProgress>,
    data_dir_label: String,
    notice: Option<String>,
    error_dialog: Option<ErrorDialog>,
    adb_status: Option<ToolStatus>,
    scrcpy_status: Option<ToolStatus>,
    adb_host_port_input: String,
    adb_pairing_code_input: String,
    adb_devices: Vec<AdbDevice>,
    adb_selected_serial: Option<String>,
    adb_connection_mode: AdbConnectionMode,
    adb_busy: bool,
    adb_devices_loaded: bool,
    adb_error: Option<String>,
    phone_apps: Vec<PhoneApp>,
    phone_apps_loading: bool,
    phone_apps_error: Option<String>,
    phone_app_search_input: String,
    active_phone_windows: Vec<ScrcpyWindowInfo>,
    pinned_shortcuts: Vec<ShortcutEntry>,
    phone_tools_dir_input: String,
    phone_tools_dir: Option<PathBuf>,
    phone_tools_progress: Option<PhoneToolsProgress>,
    phone_tools_error: Option<String>,
}

impl Snapshot {
    fn from_view(view: &LauncherView) -> Self {
        Self {
            phase: view.phase,
            has_pid: view.pid.is_some(),
            busy: view.busy,
            apps: view.apps.clone(),
            app_labels: view.app_labels.clone(),
            apps_loading: view.apps_loading,
            apps_error: view.apps_error.is_some(),
            install_path: view.install_path.clone(),
            setup_active: view.setup_active,
            setup_choice: view.setup_choice,
            mode: view.mode,
            image_ready: view.image_ready,
            image_check_running: view.image_check_running,
            image_error: view
                .channel_error
                .clone()
                .or_else(|| view.image_import_error.clone())
                .or_else(|| view.image_error.clone()),
            image_transfer: view.image_transfer,
            data_dir_label: view.data_dir_label.clone(),
            notice: view.notice.clone(),
            error_dialog: view.error_dialog.clone(),
            adb_status: view.adb_status.clone(),
            scrcpy_status: view.scrcpy_status.clone(),
            adb_host_port_input: view.adb_host_port_input.clone(),
            adb_pairing_code_input: view.adb_pairing_code_input.clone(),
            adb_devices: view.adb_devices.clone(),
            adb_selected_serial: view.adb_selected_serial.clone(),
            adb_connection_mode: view.adb_connection_mode,
            adb_busy: view.adb_busy,
            adb_devices_loaded: view.adb_devices_loaded,
            adb_error: view.adb_error.clone(),
            phone_apps: view.phone_apps.clone(),
            phone_apps_loading: view.phone_apps_loading,
            phone_apps_error: view.phone_apps_error.clone(),
            phone_app_search_input: view.phone_app_search_input.clone(),
            active_phone_windows: view.active_phone_windows.clone(),
            pinned_shortcuts: view.pinned_shortcuts.clone(),
            phone_tools_dir_input: view.phone_tools_dir_input.clone(),
            phone_tools_dir: view.phone_tools_dir.clone(),
            phone_tools_progress: view.phone_tools_progress,
            phone_tools_error: view.phone_tools_error.clone(),
        }
    }

    fn from_controller(app: &App) -> Self {
        Self::from_view(&app.launcher)
    }

    fn availability(&self) -> ActionAvailability {
        action_availability(self.phase, self.has_pid, &self.busy)
    }

    fn adb_ready(&self) -> bool {
        matches!(self.adb_status.as_ref(), Some(ToolStatus::Ready { .. }))
    }

    fn scrcpy_ready(&self) -> bool {
        matches!(self.scrcpy_status.as_ref(), Some(ToolStatus::Ready { .. }))
    }

    fn shows_delete_phone_tools(&self) -> bool {
        self.phone_tools_dir.is_some() && self.adb_ready() && self.scrcpy_ready()
    }

    fn selected_adb_device(&self) -> Option<&AdbDevice> {
        let serial = self.adb_selected_serial.as_deref()?;
        self.adb_devices
            .iter()
            .find(|device| device.serial == serial)
    }

    fn selected_connected_device(&self) -> Option<&AdbDevice> {
        self.selected_adb_device()
            .filter(|device| device.is_connected())
    }

    fn is_phone_pinned(&self, package: &str, location: ShortcutLocation) -> bool {
        self.pinned_shortcuts.iter().any(|entry| {
            entry.owner == ShortcutOwner::MyPhone
                && entry.location == location
                && entry.package == package
        })
    }

    fn adb_tool_blocker(&self) -> Option<&'static str> {
        match self.adb_status.as_ref() {
            Some(ToolStatus::Ready { .. }) => None,
            Some(ToolStatus::Missing) => Some("ADB missing"),
            Some(ToolStatus::TooOld { .. }) => Some("ADB outdated"),
            Some(ToolStatus::Failed) => Some("Tool check failed"),
            None => Some("Checking..."),
        }
    }

    fn adb_connection_status(&self) -> (&'static str, Color) {
        if self.adb_busy {
            return ("Working...", MUTED);
        }
        if let Some(blocker) = self.adb_tool_blocker() {
            let color = match self.adb_status {
                Some(ToolStatus::Missing | ToolStatus::Failed) => ERROR_TEXT,
                _ => MUTED,
            };
            return (blocker, color);
        }
        if self.selected_connected_device().is_some() {
            return ("Connected", OK_TEXT);
        }
        if let Some(device) = self.selected_adb_device() {
            return match device.state {
                AdbDeviceState::Device => ("Connected", OK_TEXT),
                AdbDeviceState::Unauthorized => ("Unauthorized", ERROR_TEXT),
                AdbDeviceState::Offline | AdbDeviceState::Unknown => {
                    (device_state_label(device.state), MUTED)
                }
            };
        }
        ("Disconnected", MUTED)
    }

    fn phone_connection_blocker(&self) -> Option<&'static str> {
        if self.selected_connected_device().is_some() {
            return None;
        }
        if let Some(blocker) = self.adb_tool_blocker() {
            return Some(blocker);
        }
        Some(
            match self.selected_adb_device().map(|device| device.state) {
                Some(AdbDeviceState::Unauthorized) => "Unauthorized",
                Some(AdbDeviceState::Offline) => "Offline",
                Some(AdbDeviceState::Unknown) => "Unknown",
                Some(AdbDeviceState::Device) | None => "No device",
            },
        )
    }

    fn set_text(&mut self, field: TextField, value: String) {
        match field {
            TextField::AdbHostPort => self.adb_host_port_input = value,
            TextField::AdbPairingCode => self.adb_pairing_code_input = value,
            TextField::PhoneToolsDir => self.phone_tools_dir_input = value,
            TextField::PhoneAppSearch => self.phone_app_search_input = value,
        }
    }

    fn image_status(&self) -> String {
        if let Some(transfer) = self.image_transfer {
            if transfer.total_bytes > 0 {
                format!(
                    "{} {} / {} ({}%)",
                    transfer.kind.label(),
                    format_freed_bytes(transfer.downloaded_bytes),
                    format_freed_bytes(transfer.total_bytes),
                    transfer.percent()
                )
            } else {
                transfer.kind.label().to_owned()
            }
        } else if self.image_check_running {
            "Checking image...".to_owned()
        } else if self.image_ready {
            "Image ready".to_owned()
        } else if let Some(failure) = &self.image_error {
            failure.clone()
        } else {
            "Image needed".to_owned()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextField {
    AdbHostPort,
    AdbPairingCode,
    PhoneToolsDir,
    PhoneAppSearch,
}

fn set_launcher_text(view: &mut LauncherView, field: TextField, value: String) {
    match field {
        TextField::AdbHostPort => view.adb_host_port_input = value,
        TextField::AdbPairingCode => view.adb_pairing_code_input = value,
        TextField::PhoneToolsDir => view.phone_tools_dir_input = value,
        TextField::PhoneAppSearch => view.phone_app_search_input = value,
    }
}

fn tool_status_label(status: Option<&ToolStatus>, kind: ToolKind) -> &'static str {
    status
        .map(|status| status.label(kind))
        .unwrap_or("Checking...")
}

fn tool_status_color(status: Option<&ToolStatus>) -> Color {
    match status {
        Some(ToolStatus::Ready { .. }) => OK_TEXT,
        Some(ToolStatus::TooOld { .. }) | None => MUTED,
        Some(ToolStatus::Missing | ToolStatus::Failed) => ERROR_TEXT,
    }
}

fn device_state_label(state: AdbDeviceState) -> &'static str {
    match state {
        AdbDeviceState::Device => "Connected",
        AdbDeviceState::Unauthorized => "Unauthorized",
        AdbDeviceState::Offline => "Offline",
        AdbDeviceState::Unknown => "Unknown",
    }
}

fn device_transport_label(transport: AdbTransport) -> &'static str {
    match transport {
        AdbTransport::Usb => "USB",
        AdbTransport::Wireless => "Wireless",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ErrorAction {
    OpenSetup,
    OpenSettings,
}

impl ErrorAction {
    fn label(self) -> &'static str {
        match self {
            Self::OpenSetup => "Open setup",
            Self::OpenSettings => "Open settings",
        }
    }
}

fn error_action_for(dialog: &ErrorDialog) -> ErrorAction {
    let text = format!("{} {}", dialog.title, dialog.message).to_ascii_lowercase();
    if [
        "session", "setup", "image", "channel", "download", "import", "tools",
    ]
    .iter()
    .any(|keyword| text.contains(keyword))
    {
        ErrorAction::OpenSetup
    } else {
        ErrorAction::OpenSettings
    }
}

fn short_error_cause(dialog: &ErrorDialog) -> String {
    let message = dialog.message.to_ascii_lowercase();
    let cause = if message.contains("no session config")
        || message.contains("session config")
        || message.contains("serapis init")
        || message.contains("no session")
    {
        "No session configured"
    } else if message.contains("stop session first") {
        "Stop session first"
    } else if message.contains("stop image setup first") {
        "Stop image setup first"
    } else if message.contains("image setup in progress") {
        "Image setup in progress"
    } else if message.contains("device required") {
        "Device required"
    } else if message.contains("not an apk") {
        "Not an APK"
    } else if message.contains("timed out") {
        "Timed out"
    } else if message.contains("os error 2") || message.contains("cannot find") {
        "File not found"
    } else {
        "Check shell log"
    };
    cause.to_owned()
}

fn delete_image_enabled(snapshot: &Snapshot) -> bool {
    snapshot.phase == LauncherPhase::Stopped
        && !snapshot.image_check_running
        && snapshot.image_transfer.is_none()
        && snapshot.image_ready
}

#[derive(Default)]
struct RootFocus {
    pending: bool,
}

impl RootFocus {
    fn arm(&mut self) {
        self.pending = true;
    }

    fn step(&mut self, request: impl FnOnce() -> bool) {
        if self.pending && request() {
            self.pending = false;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EscapeAction {
    DismissError,
    DismissNotice,
    CancelDelete,
    CancelDeleteTools,
    CancelSetup,
    None,
}

fn escape_action(
    snapshot: &Snapshot,
    error_open: bool,
    notice_open: bool,
    delete_confirm: bool,
    delete_tools_confirm: bool,
    open_setup: bool,
) -> EscapeAction {
    if error_open || snapshot.error_dialog.is_some() {
        EscapeAction::DismissError
    } else if notice_open || snapshot.notice.is_some() {
        EscapeAction::DismissNotice
    } else if delete_confirm {
        EscapeAction::CancelDelete
    } else if delete_tools_confirm {
        EscapeAction::CancelDeleteTools
    } else if open_setup || snapshot.setup_active {
        EscapeAction::CancelSetup
    } else {
        EscapeAction::None
    }
}

fn hint_text(target: &str) -> &'static str {
    match target {
        "home" => "Shows session and apps",
        "settings" => "Opens settings",
        "start" => "Starts the AOSP session",
        "stop" => "Stops the running session",
        "refresh_apps" => "Reloads installed apps",
        "launch" => "Opens the app in a new window",
        "browse" => "Picks an APK file",
        "install" => "Installs the selected APK",
        "setup_mode" => "Chooses this device mode",
        "setup_aosp" => "Downloads the AOSP image",
        "import_image" => "Imports a local image",
        "continue" => "Finishes setup with this mode",
        "cancel" => "Returns without finishing setup",
        "cancel_transfer" => "Cancels the image transfer",
        "mode" => "Switches the launcher mode",
        "diagnostics" => "Collects logs and config",
        "data_folder" => "Opens the data folder",
        "delete_image" => "Removes the AOSP image files",
        "delete_tools" => "Removes installed phone tools",
        "refresh_tools" => "Checks ADB and scrcpy again",
        "setup_tools" => "Installs scrcpy and ADB",
        "locate_tools" => "Picks the tools folder",
        "tools_folder" => "Saves the tools folder",
        "cancel_tools" => "Stops the phone tools setup",
        "open_setup" => "Opens device setup",
        "error_action" => "Opens the next step",
        "adb_mode" => "Chooses USB or wireless",
        "connect" => "Connects to the phone",
        "pair" => "Pairs with the phone",
        "disconnect" => "Disconnects the phone",
        "refresh_devices" => "Reloads connected phones",
        "device" => "Selects this phone",
        "phone_apps" => "Reloads installed phone apps",
        "phone_launch" => "Opens the app in a new window",
        "shortcut" => "Pins a shortcut for this app",
        "close_window" => "Closes the phone window",
        _ => "",
    }
}

fn dispatch_intent(shell: &ShellHandle, intent: LauncherIntent) {
    let mut app = shell.app.borrow_mut();
    if let Some(effect) = app.handle_launcher_intent(intent) {
        match effect {
            LauncherUiEffect::ApplyTheme => {}
            LauncherUiEffect::CopyToClipboard(text) => {
                crate::shell_log!(
                    "clipboard copy skipped in WinUI adapter ({} chars)",
                    text.len()
                );
            }
        }
    }
    app.wake.wake();
}

fn card(child: impl Into<View>) -> Border {
    Border::new()
        .background(CARD)
        .corner_radius(8.0)
        .padding(Thickness::uniform(12.0))
        .content(child)
}

fn hinted_border(
    context: &ViewContext<Launcher>,
    target: &'static str,
    child: impl Into<View>,
) -> Border {
    Border::new()
        .background(Color::transparent())
        .on_pointer_entered(context.callback(move |_: PointerEventInfo| Message::HintEnter(target)))
        .on_pointer_exited(context.callback(|_: PointerEventInfo| Message::HintLeave))
        .content(child)
}

fn hinted(context: &ViewContext<Launcher>, target: &'static str, child: impl Into<View>) -> View {
    hinted_border(context, target, child).into()
}

fn hinted_at(
    context: &ViewContext<Launcher>,
    target: &'static str,
    column: i32,
    child: impl Into<View>,
) -> View {
    hinted_border(context, target, child)
        .grid_column(column)
        .into()
}

enum Message {
    Tick,
    Tab(LauncherTab),
    Intent(LauncherIntent),
    SetupChoice(LauncherMode),
    BrowseApk,
    ApkPicked(Option<PathBuf>),
    PickerFailed(String),
    TextInput(TextField, String),
    ApplyPhoneToolsDir,
    OpenSetup,
    ErrorAction(ErrorAction),
    Escape,
    DeleteStart,
    DeleteCancel,
    DismissError,
    DismissNotice,
    WindowReady(isize),
    DeleteToolsStart,
    DeleteToolsCancel,
    Drop(DroppedData),
    HintEnter(&'static str),
    HintLeave,
    HintDue,
}

struct Launcher {
    snapshot: Snapshot,
    root: ElementRef,
    root_focus: RootFocus,
    tab: LauncherTab,
    setup_choice: LauncherMode,
    was_setup_active: bool,
    open_setup: bool,
    delete_confirm: bool,
    timer: Option<ComponentTimer>,
    hint: DelayedHover,
    hint_target: Option<&'static str>,
    hint_visible: Option<&'static str>,
    hint_timer: Option<ComponentTimer>,
    error_open: bool,
    shown_error: Option<ErrorDialog>,
    notice_open: bool,
    shown_notice: Option<String>,
    delete_tools_confirm: bool,
    epoch: Instant,
    reported_tray_label: &'static str,
}

impl Launcher {
    fn focus_root(&mut self) {
        self.root_focus.arm();
        let root = self.root.clone();
        self.root_focus.step(|| root.request_focus());
    }

    fn request_quit(&self, context: &ComponentContext<Self>) {
        let quit = context.input().quit.borrow().clone();
        match quit {
            Some(quit) => quit.call(()),
            None => {
                crate::shell_log!("quit requested before application callback staged");
            }
        }
    }

    fn refresh(&mut self, shell: &ShellHandle) {
        let snapshot = {
            let app = shell.app.borrow();
            Snapshot::from_controller(&app)
        };
        self.apply_snapshot(snapshot);
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        if snapshot.setup_active && !self.was_setup_active {
            self.setup_choice = snapshot.setup_choice;
            self.delete_confirm = false;
            self.delete_tools_confirm = false;
            self.focus_root();
        }
        if self.was_setup_active && !snapshot.setup_active {
            self.tab = LauncherTab::Home;
        }
        let dialog = snapshot.error_dialog.clone();
        if dialog != self.shown_error {
            if dialog.is_some() {
                self.error_open = true;
            }
            self.shown_error = dialog;
        }
        if self.shown_error.is_none() {
            self.error_open = false;
        }
        if snapshot.notice != self.shown_notice {
            if snapshot.notice.is_some() {
                self.notice_open = true;
            }
            self.shown_notice = snapshot.notice.clone();
        }
        if self.shown_notice.is_none() {
            self.notice_open = false;
        }
        self.was_setup_active = snapshot.setup_active;
        self.snapshot = snapshot;
    }

    fn error_bar(&self, dialog: &ErrorDialog, context: &ViewContext<Self>) -> View {
        let action = error_action_for(dialog);
        let info = InfoBar::new()
            .severity(InfoBarSeverity::Error)
            .title(dialog.title.clone())
            .message(short_error_cause(dialog))
            .is_open(self.error_open && self.snapshot.error_dialog.is_some())
            .is_closable(true)
            .on_closed(context.callback(|()| Message::DismissError));
        Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .column_spacing(8.0)
            .children((
                info,
                hinted_at(
                    context,
                    "error_action",
                    1,
                    Button::new()
                        .content(action.label())
                        .vertical_alignment(VerticalAlignment::Center)
                        .on_click(context.callback(move |()| Message::ErrorAction(action))),
                ),
            ))
            .into()
    }

    fn notice_bar(&self, notice: &str, context: &ViewContext<Self>) -> View {
        InfoBar::new()
            .severity(InfoBarSeverity::Success)
            .title(notice)
            .is_open(self.notice_open && self.snapshot.notice.is_some())
            .is_closable(true)
            .on_closed(context.callback(|()| Message::DismissNotice))
            .into()
    }

    fn tabs(&self, context: &mut ViewContext<Self>) -> View {
        let tab = |label: &'static str, value: LauncherTab, target: &'static str| {
            let selected = self.tab == value;
            hinted(
                context,
                target,
                Button::new()
                    .content(label)
                    .style(if selected {
                        ButtonStyle::Accent
                    } else {
                        ButtonStyle::Default
                    })
                    .resource_overrides(accent_resources())
                    .on_click(context.callback(move |()| Message::Tab(value))),
            )
        };
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                tab(LauncherTab::Home.label(), LauncherTab::Home, "home"),
                tab(
                    LauncherTab::Settings.label(),
                    LauncherTab::Settings,
                    "settings",
                ),
            ))
            .into()
    }

    fn phone_text_box(
        &self,
        context: &ViewContext<Self>,
        field: TextField,
        value: &str,
        placeholder: &str,
        accessible_name: &str,
    ) -> TextBox {
        TextBox::new()
            .placeholder_text(placeholder)
            .automation_name(accessible_name)
            .text(value)
            .on_text_changed(
                context.callback(move |text: Rc<str>| Message::TextInput(field, text.to_string())),
            )
    }

    fn phone_tools_box(&self, context: &ViewContext<Self>) -> View {
        let apply = context.callback(|()| Message::ApplyPhoneToolsDir);
        let enter_apply = apply.clone();
        let entry = hinted_border(
            context,
            "tools_folder",
            Border::new()
                .background(Color::transparent())
                .on_preview_key_down(RoutedCallback::new(move |info: KeyEventInfo| {
                    if info.key == VirtualKey::ENTER {
                        enter_apply.call(());
                        true
                    } else {
                        false
                    }
                }))
                .content(self.phone_text_box(
                    context,
                    TextField::PhoneToolsDir,
                    &self.snapshot.phone_tools_dir_input,
                    "Tools folder",
                    "Tools folder",
                )),
        );
        StackPanel::new()
            .spacing(6.0)
            .children((
                TextBlock::new().text("Tools folder").foreground(MUTED),
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto])
                    .column_spacing(8.0)
                    .children((
                        entry,
                        hinted_at(
                            context,
                            "tools_folder",
                            1,
                            Button::new()
                                .content("Apply")
                                .vertical_alignment(VerticalAlignment::Center)
                                .on_click(apply),
                        ),
                    )),
            ))
            .into()
    }

    fn phone_tools_view(&self, context: &mut ViewContext<Self>) -> View {
        let snapshot = &self.snapshot;
        let mut rows: Vec<View> = Vec::new();
        rows.push(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(8.0)
                .children((
                    TextBlock::new()
                        .text("Phone tools")
                        .font_weight(FontWeight::SEMI_BOLD),
                    hinted_at(
                        context,
                        "refresh_tools",
                        1,
                        Button::new().content("Refresh tools").on_click(
                            context
                                .callback(|()| Message::Intent(LauncherIntent::RefreshPhoneTools)),
                        ),
                    ),
                ))
                .into(),
        );
        rows.push(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .children((
                    TextBlock::new()
                        .text(tool_status_label(
                            snapshot.adb_status.as_ref(),
                            ToolKind::Adb,
                        ))
                        .foreground(tool_status_color(snapshot.adb_status.as_ref())),
                    TextBlock::new()
                        .text(tool_status_label(
                            snapshot.scrcpy_status.as_ref(),
                            ToolKind::Scrcpy,
                        ))
                        .foreground(tool_status_color(snapshot.scrcpy_status.as_ref())),
                ))
                .into(),
        );
        rows.push(self.phone_tools_box(context));
        if let Some(error) = &snapshot.phone_tools_error {
            rows.push(
                TextBlock::new()
                    .text(error.as_str())
                    .foreground(ERROR_TEXT)
                    .text_wrapping(TextWrapping::Wrap)
                    .into(),
            );
        }
        if let Some(progress) = snapshot.phone_tools_progress {
            let percent = progress.percent();
            let total = progress.total_bytes.filter(|total| *total > 0);
            let headline = match total {
                Some(_) => format!("{percent}%"),
                None => "Downloading...".to_owned(),
            };
            let detail = match total {
                Some(total) => format!(
                    "{} / {}",
                    format_freed_bytes(progress.downloaded_bytes),
                    format_freed_bytes(total)
                ),
                None => format_freed_bytes(progress.downloaded_bytes),
            };
            rows.push(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        TextBlock::new()
                            .text(headline)
                            .font_weight(FontWeight::SEMI_BOLD)
                            .foreground(OK_TEXT),
                        TextBlock::new().text(detail).foreground(MUTED),
                    ))
                    .into(),
            );
            rows.push(
                ProgressBar::new()
                    .minimum(0.0)
                    .maximum(100.0)
                    .value(f64::from(percent))
                    .is_indeterminate(total.is_none())
                    .height(8.0)
                    .automation_name("Phone tools progress")
                    .into(),
            );
            rows.push(hinted(
                context,
                "cancel_tools",
                Button::new().content("Cancel transfer").on_click(
                    context.callback(|()| Message::Intent(LauncherIntent::CancelPhoneToolsSetup)),
                ),
            ));
        } else {
            let mut actions: Vec<View> = Vec::new();
            if snapshot.shows_delete_phone_tools() {
                if self.delete_tools_confirm {
                    actions.push(hinted(
                        context,
                        "delete_tools",
                        Button::new().content("Confirm delete").on_click(
                            context
                                .callback(|()| Message::Intent(LauncherIntent::DeletePhoneTools)),
                        ),
                    ));
                    actions.push(hinted(
                        context,
                        "cancel",
                        Button::new()
                            .content("Cancel")
                            .on_click(context.callback(|()| Message::DeleteToolsCancel)),
                    ));
                } else {
                    actions.push(hinted(
                        context,
                        "delete_tools",
                        Button::new()
                            .content("Delete phone tools")
                            .on_click(context.callback(|()| Message::DeleteToolsStart)),
                    ));
                }
            } else {
                actions.push(hinted(
                    context,
                    "setup_tools",
                    Button::new()
                        .content("Setup phone tools")
                        .style(ButtonStyle::Accent)
                        .resource_overrides(accent_resources())
                        .on_click(
                            context.callback(|()| Message::Intent(LauncherIntent::SetupPhoneTools)),
                        ),
                ));
            }
            actions.push(hinted(
                context,
                "locate_tools",
                Button::new().content("Locate folder").on_click(
                    context.callback(|()| Message::Intent(LauncherIntent::LocatePhoneToolsFolder)),
                ),
            ));
            rows.push(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children(actions)
                    .into(),
            );
        }
        StackPanel::new().spacing(8.0).children(rows).into()
    }

    fn adb_connection_card(&self, context: &mut ViewContext<Self>) -> View {
        let snapshot = &self.snapshot;
        let mut rows: Vec<View> = Vec::new();
        let (status_label, status_color) = snapshot.adb_connection_status();
        rows.push(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(8.0)
                .children((
                    TextBlock::new()
                        .text("ADB connection")
                        .font_weight(FontWeight::SEMI_BOLD),
                    TextBlock::new()
                        .text(status_label)
                        .foreground(status_color)
                        .grid_column(1),
                ))
                .into(),
        );
        let wired = snapshot.adb_connection_mode == AdbConnectionMode::Wired;
        rows.push(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    hinted(
                        context,
                        "adb_mode",
                        Button::new()
                            .content(AdbConnectionMode::Wired.label())
                            .style(if wired {
                                ButtonStyle::Accent
                            } else {
                                ButtonStyle::Default
                            })
                            .resource_overrides(accent_resources())
                            .on_click(context.callback(|()| {
                                Message::Intent(LauncherIntent::SetAdbConnectionMode(
                                    AdbConnectionMode::Wired,
                                ))
                            })),
                    ),
                    hinted(
                        context,
                        "adb_mode",
                        Button::new()
                            .content(AdbConnectionMode::Wireless.label())
                            .style(if wired {
                                ButtonStyle::Default
                            } else {
                                ButtonStyle::Accent
                            })
                            .resource_overrides(accent_resources())
                            .on_click(context.callback(|()| {
                                Message::Intent(LauncherIntent::SetAdbConnectionMode(
                                    AdbConnectionMode::Wireless,
                                ))
                            })),
                    ),
                ))
                .into(),
        );
        let busy = snapshot.adb_busy;
        let adb_ready = snapshot.adb_ready();
        if !wired {
            let host_port = snapshot.adb_host_port_input.trim().to_owned();
            let host_valid = parse_host_port(&host_port).is_ok();
            rows.push(
                TextBlock::new()
                    .text("Wireless IP:port")
                    .foreground(MUTED)
                    .into(),
            );
            rows.push(
                self.phone_text_box(
                    context,
                    TextField::AdbHostPort,
                    &snapshot.adb_host_port_input,
                    "192.168.1.5:5555",
                    "Wireless IP:port",
                )
                .into(),
            );
            if !host_port.is_empty() && !host_valid {
                rows.push(
                    TextBlock::new()
                        .text("Invalid address")
                        .foreground(ERROR_TEXT)
                        .into(),
                );
            }
            rows.push(
                TextBlock::new()
                    .text("Pairing code")
                    .foreground(MUTED)
                    .into(),
            );
            rows.push(
                self.phone_text_box(
                    context,
                    TextField::AdbPairingCode,
                    &snapshot.adb_pairing_code_input,
                    "123456",
                    "Pairing code",
                )
                .into(),
            );
            let code = snapshot.adb_pairing_code_input.trim().to_owned();
            let code_valid = validate_pairing_code(&code).is_ok();
            if !code.is_empty() && !code_valid {
                rows.push(
                    TextBlock::new()
                        .text("Invalid code")
                        .foreground(ERROR_TEXT)
                        .into(),
                );
            }
            let can_connect = adb_ready && !busy && host_valid;
            let can_pair = can_connect && code_valid;
            let disconnect_serial = snapshot
                .selected_connected_device()
                .filter(|device| device.transport == AdbTransport::Wireless)
                .map(|device| device.serial.clone());
            let can_disconnect = adb_ready && !busy && disconnect_serial.is_some();
            let connect_host = host_port.clone();
            let pair_host = host_port.clone();
            let pair_code = code.clone();
            let disconnect_serial = disconnect_serial.unwrap_or_default();
            rows.push(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        hinted(
                            context,
                            "connect",
                            Button::new()
                                .content("Connect")
                                .style(ButtonStyle::Accent)
                                .resource_overrides(accent_resources())
                                .is_enabled(can_connect)
                                .on_click(context.callback(move |()| {
                                    Message::Intent(LauncherIntent::ConnectPhone(
                                        connect_host.clone(),
                                    ))
                                })),
                        ),
                        hinted(
                            context,
                            "pair",
                            Button::new()
                                .content("Pair phone")
                                .is_enabled(can_pair)
                                .on_click(context.callback(move |()| {
                                    Message::Intent(LauncherIntent::PairPhone {
                                        host_port: pair_host.clone(),
                                        code: pair_code.clone(),
                                    })
                                })),
                        ),
                        hinted(
                            context,
                            "disconnect",
                            Button::new()
                                .content("Disconnect")
                                .is_enabled(can_disconnect)
                                .on_click(context.callback(move |()| {
                                    Message::Intent(LauncherIntent::DisconnectPhone(
                                        disconnect_serial.clone(),
                                    ))
                                })),
                        ),
                    ))
                    .into(),
            );
        }
        if let Some(error) = &snapshot.adb_error {
            rows.push(
                TextBlock::new()
                    .text(error.as_str())
                    .foreground(ERROR_TEXT)
                    .text_wrapping(TextWrapping::Wrap)
                    .into(),
            );
        }
        rows.push(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(8.0)
                .children((
                    TextBlock::new()
                        .text("Devices")
                        .foreground(MUTED)
                        .vertical_alignment(VerticalAlignment::Center),
                    hinted_at(
                        context,
                        "refresh_devices",
                        1,
                        Button::new()
                            .content("Refresh devices")
                            .is_enabled(adb_ready && !busy)
                            .on_click(
                                context.callback(|()| {
                                    Message::Intent(LauncherIntent::RefreshAdbDevices)
                                }),
                            ),
                    ),
                ))
                .into(),
        );
        let mode = snapshot.adb_connection_mode;
        let devices: Vec<&AdbDevice> = snapshot
            .adb_devices
            .iter()
            .filter(|device| mode.matches_transport(device.transport))
            .collect();
        if devices.is_empty() {
            let label = if busy && !snapshot.adb_devices_loaded {
                "Loading..."
            } else {
                "No devices"
            };
            rows.push(TextBlock::new().text(label).foreground(MUTED).into());
        } else {
            let mut device_rows: Vec<View> = Vec::new();
            for device in devices {
                let selected =
                    snapshot.adb_selected_serial.as_deref() == Some(device.serial.as_str());
                let label = format!(
                    "{}{} · {} · {} · {}",
                    if selected { "✓ " } else { "" },
                    device.display_name(),
                    device_transport_label(device.transport),
                    device_state_label(device.state),
                    device.serial
                );
                let serial = device.serial.clone();
                device_rows.push(hinted(
                    context,
                    "device",
                    Button::new()
                        .content(label)
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .horizontal_content_alignment(HorizontalAlignment::Left)
                        .on_click(context.callback(move |()| {
                            Message::Intent(LauncherIntent::SelectAdbDevice(serial.clone()))
                        })),
                ));
            }
            rows.push(StackPanel::new().spacing(6.0).children(device_rows).into());
        }
        card(StackPanel::new().spacing(8.0).children(rows)).into()
    }

    fn phone_apps_card(&self, context: &mut ViewContext<Self>) -> View {
        let snapshot = &self.snapshot;
        let mut rows: Vec<View> = Vec::new();
        let can_refresh = snapshot.adb_ready()
            && snapshot.selected_connected_device().is_some()
            && !snapshot.phone_apps_loading;
        rows.push(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(8.0)
                .children((
                    TextBlock::new()
                        .text("Phone apps")
                        .font_weight(FontWeight::SEMI_BOLD)
                        .vertical_alignment(VerticalAlignment::Center),
                    hinted_at(
                        context,
                        "phone_apps",
                        1,
                        Button::new()
                            .content("Refresh apps")
                            .is_enabled(can_refresh)
                            .on_click(
                                context.callback(|()| {
                                    Message::Intent(LauncherIntent::RefreshPhoneApps)
                                }),
                            ),
                    ),
                ))
                .into(),
        );
        if let Some(blocker) = snapshot.phone_connection_blocker() {
            rows.push(TextBlock::new().text(blocker).foreground(MUTED).into());
            return card(StackPanel::new().spacing(8.0).children(rows)).into();
        }
        if snapshot.phone_apps_loading {
            rows.push(TextBlock::new().text("Loading...").foreground(MUTED).into());
            return card(StackPanel::new().spacing(8.0).children(rows)).into();
        }
        if let Some(error) = &snapshot.phone_apps_error {
            rows.push(
                TextBlock::new()
                    .text(error.as_str())
                    .foreground(ERROR_TEXT)
                    .text_wrapping(TextWrapping::Wrap)
                    .into(),
            );
            return card(StackPanel::new().spacing(8.0).children(rows)).into();
        }
        if snapshot.phone_apps.is_empty() {
            rows.push(TextBlock::new().text("No apps").foreground(MUTED).into());
            return card(StackPanel::new().spacing(8.0).children(rows)).into();
        }
        if !snapshot.scrcpy_ready() {
            rows.push(
                TextBlock::new()
                    .text(tool_status_label(
                        snapshot.scrcpy_status.as_ref(),
                        ToolKind::Scrcpy,
                    ))
                    .foreground(tool_status_color(snapshot.scrcpy_status.as_ref()))
                    .into(),
            );
        }
        rows.push(
            self.phone_text_box(
                context,
                TextField::PhoneAppSearch,
                &snapshot.phone_app_search_input,
                "Search phone apps",
                "Search phone apps",
            )
            .into(),
        );
        let filtered = filter_phone_apps(&snapshot.phone_apps, &snapshot.phone_app_search_input);
        if filtered.is_empty() {
            rows.push(TextBlock::new().text("No matches").foreground(MUTED).into());
            return card(StackPanel::new().spacing(8.0).children(rows)).into();
        }
        let serial = snapshot
            .selected_connected_device()
            .map(|device| device.serial.clone());
        let launch_enabled = snapshot.scrcpy_ready() && serial.is_some();
        let shortcuts_enabled = crate::shortcuts_win::is_supported();
        let mut app_rows: Vec<View> = Vec::new();
        for app in filtered {
            let label = app.label.clone();
            let package = app.package.clone();
            let launch_serial = serial.clone().unwrap_or_default();
            let launch_package = package.clone();
            let launch_label = label.clone();
            let top = Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(8.0)
                .children((
                    StackPanel::new().spacing(2.0).children((
                        TextBlock::new()
                            .text(label.clone())
                            .font_weight(FontWeight::SEMI_BOLD)
                            .text_trimming(TextTrimming::CharacterEllipsis),
                        TextBlock::new()
                            .text(package.clone())
                            .foreground(MUTED)
                            .text_trimming(TextTrimming::CharacterEllipsis),
                    )),
                    hinted_at(
                        context,
                        "phone_launch",
                        1,
                        Button::new()
                            .content("Launch")
                            .is_enabled(launch_enabled)
                            .on_click(context.callback(move |()| {
                                Message::Intent(LauncherIntent::LaunchPhoneApp {
                                    serial: launch_serial.clone(),
                                    package: launch_package.clone(),
                                    label: launch_label.clone(),
                                })
                            })),
                    ),
                ));
            let mut row_children: Vec<View> = vec![top.into()];
            if shortcuts_enabled {
                let pinned_start = snapshot.is_phone_pinned(&package, ShortcutLocation::StartMenu);
                let pinned_desktop = snapshot.is_phone_pinned(&package, ShortcutLocation::Desktop);
                let start_package = package.clone();
                let start_label = label.clone();
                let desktop_package = package.clone();
                let desktop_label = label.clone();
                row_children.push(
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(6.0)
                        .children((
                            hinted(
                                context,
                                "shortcut",
                                Button::new()
                                    .content(if pinned_start {
                                        "Remove"
                                    } else {
                                        "Add to Start Menu"
                                    })
                                    .on_click(context.callback(move |()| {
                                        Message::Intent(LauncherIntent::SetPhoneShortcut {
                                            package: start_package.clone(),
                                            label: start_label.clone(),
                                            location: ShortcutLocation::StartMenu,
                                            pinned: !pinned_start,
                                        })
                                    })),
                            ),
                            hinted(
                                context,
                                "shortcut",
                                Button::new()
                                    .content(if pinned_desktop {
                                        "Remove"
                                    } else {
                                        "Add to Desktop"
                                    })
                                    .on_click(context.callback(move |()| {
                                        Message::Intent(LauncherIntent::SetPhoneShortcut {
                                            package: desktop_package.clone(),
                                            label: desktop_label.clone(),
                                            location: ShortcutLocation::Desktop,
                                            pinned: !pinned_desktop,
                                        })
                                    })),
                            ),
                        ))
                        .into(),
                );
            }
            app_rows.push(StackPanel::new().spacing(6.0).children(row_children).into());
        }
        rows.push(StackPanel::new().spacing(10.0).children(app_rows).into());
        card(StackPanel::new().spacing(8.0).children(rows)).into()
    }

    fn active_windows_card(&self, context: &mut ViewContext<Self>) -> View {
        let snapshot = &self.snapshot;
        let mut rows: Vec<View> = vec![
            TextBlock::new()
                .text("Active windows")
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
        ];
        if snapshot.active_phone_windows.is_empty() {
            rows.push(
                TextBlock::new()
                    .text("No active windows")
                    .foreground(MUTED)
                    .into(),
            );
        } else {
            let mut window_rows: Vec<View> = Vec::new();
            for window in &snapshot.active_phone_windows {
                let id = window.id;
                let label = window.label.clone();
                let package = window.package.clone();
                let audio = TextBlock::new()
                    .text(if window.is_media_owner { "Audio" } else { "" })
                    .foreground(MUTED)
                    .grid_column(1);
                window_rows.push(
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
                        .column_spacing(8.0)
                        .children((
                            StackPanel::new().spacing(2.0).children((
                                TextBlock::new()
                                    .text(label)
                                    .font_weight(FontWeight::SEMI_BOLD)
                                    .text_trimming(TextTrimming::CharacterEllipsis),
                                TextBlock::new()
                                    .text(package)
                                    .foreground(MUTED)
                                    .text_trimming(TextTrimming::CharacterEllipsis),
                            )),
                            audio,
                            hinted_at(
                                context,
                                "close_window",
                                2,
                                Button::new().content("Close").on_click(context.callback(
                                    move |()| Message::Intent(LauncherIntent::ClosePhoneWindow(id)),
                                )),
                            ),
                        ))
                        .into(),
                );
            }
            rows.push(StackPanel::new().spacing(8.0).children(window_rows).into());
        }
        card(StackPanel::new().spacing(8.0).children(rows)).into()
    }

    fn install_card(
        &self,
        context: &mut ViewContext<Self>,
        enabled: bool,
        status: Option<&'static str>,
    ) -> View {
        let apk_text = if self.snapshot.install_path.is_empty() {
            "APK path".to_owned()
        } else {
            self.snapshot.install_path.clone()
        };
        let mut install_buttons: Vec<View> = vec![hinted(
            context,
            "browse",
            Button::new()
                .content("Browse")
                .on_click(context.callback(|()| Message::BrowseApk)),
        )];
        if !self.snapshot.install_path.is_empty() {
            let path = PathBuf::from(&self.snapshot.install_path);
            install_buttons.push(hinted(
                context,
                "install",
                Button::new()
                    .content("Install APK")
                    .style(ButtonStyle::Accent)
                    .resource_overrides(accent_resources())
                    .is_enabled(enabled)
                    .on_click(context.callback(move |()| {
                        Message::Intent(LauncherIntent::InstallApk(path.clone()))
                    })),
            ));
        }
        let header = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .column_spacing(8.0)
            .children((
                TextBlock::new()
                    .text("APK")
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .text(status.map_or("", |status| status))
                    .foreground(MUTED)
                    .grid_column(1),
            ));
        let mut install_panel: Vec<View> = vec![
            header.into(),
            TextBlock::new()
                .text(apk_text)
                .foreground(MUTED)
                .text_wrapping(TextWrapping::Wrap)
                .max_lines(2)
                .into(),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children(install_buttons)
                .into(),
        ];
        if self.snapshot.busy.install {
            install_panel.push(
                TextBlock::new()
                    .text("Installing...")
                    .foreground(MUTED)
                    .into(),
            );
        }
        card(StackPanel::new().spacing(8.0).children(install_panel)).into()
    }

    fn phone_home_view(&self, context: &mut ViewContext<Self>) -> View {
        let snapshot = &self.snapshot;
        let install_enabled = snapshot.adb_ready()
            && snapshot.selected_connected_device().is_some()
            && !snapshot.busy.install;
        let install_status = if snapshot.busy.install {
            "Installing..."
        } else {
            snapshot
                .phone_connection_blocker()
                .unwrap_or("Device ready")
        };
        StackPanel::new()
            .spacing(12.0)
            .children((
                card(self.phone_tools_view(context)),
                self.adb_connection_card(context),
                self.phone_apps_card(context),
                self.active_windows_card(context),
                self.install_card(context, install_enabled, Some(install_status)),
            ))
            .into()
    }

    fn home_view(&self, context: &mut ViewContext<Self>) -> View {
        if self.snapshot.mode == LauncherMode::MyPhone {
            return self.phone_home_view(context);
        }
        let availability = self.snapshot.availability();
        let image_missing = !self.snapshot.image_ready
            && self.snapshot.image_transfer.is_none()
            && !self.snapshot.image_check_running;
        let start_enabled = availability.start && self.snapshot.image_ready;
        let mut children: Vec<View> = Vec::new();

        let phase_row = Grid::new()
            .columns([GridLength::Auto, GridLength::STAR])
            .column_spacing(8.0)
            .children((
                TextBlock::new().text("Status").foreground(MUTED),
                TextBlock::new()
                    .text(self.snapshot.phase.label())
                    .font_weight(FontWeight::SEMI_BOLD)
                    .grid_column(1),
            ));
        let mut status_children: Vec<View> = vec![phase_row.into()];
        if !self.snapshot.image_ready {
            status_children.push(
                TextBlock::new()
                    .text(self.snapshot.image_status())
                    .foreground(MUTED)
                    .into(),
            );
        }
        let mut action_buttons: Vec<View> = vec![
            hinted(
                context,
                "start",
                Button::new()
                    .content("Start Serapis")
                    .style(ButtonStyle::Accent)
                    .resource_overrides(accent_resources())
                    .is_enabled(start_enabled)
                    .on_click(context.callback(|()| Message::Intent(LauncherIntent::Start))),
            ),
            hinted(
                context,
                "stop",
                Button::new()
                    .content("Stop")
                    .is_enabled(availability.stop)
                    .on_click(context.callback(|()| Message::Intent(LauncherIntent::Stop))),
            ),
        ];
        if image_missing {
            action_buttons.push(hinted(
                context,
                "open_setup",
                Button::new()
                    .content("Open setup")
                    .style(ButtonStyle::Accent)
                    .resource_overrides(accent_resources())
                    .on_click(context.callback(|()| Message::OpenSetup)),
            ));
        }
        let actions = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children(action_buttons);
        status_children.push(actions.into());
        children.push(card(StackPanel::new().spacing(10.0).children(status_children)).into());

        let apps_header = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                TextBlock::new()
                    .text("Installed apps")
                    .font_weight(FontWeight::SEMI_BOLD),
                hinted(
                    context,
                    "refresh_apps",
                    Button::new()
                        .content("Refresh apps")
                        .is_enabled(availability.list_apps)
                        .on_click(
                            context.callback(|()| Message::Intent(LauncherIntent::RefreshApps)),
                        ),
                ),
            ));
        let mut app_rows: Vec<View> = Vec::new();
        if self.snapshot.apps_loading {
            app_rows.push(TextBlock::new().text("Loading...").foreground(MUTED).into());
        } else if self.snapshot.apps_error {
            app_rows.push(
                TextBlock::new()
                    .text("Apps failed")
                    .foreground(MUTED)
                    .into(),
            );
        } else if self.snapshot.apps.is_empty() {
            let label = if self.snapshot.phase == LauncherPhase::Ready {
                "No apps"
            } else if !self.snapshot.image_ready
                && self.snapshot.image_transfer.is_none()
                && !self.snapshot.image_check_running
            {
                "Image needed"
            } else {
                "Session required"
            };
            app_rows.push(TextBlock::new().text(label).foreground(MUTED).into());
        } else {
            for package in &self.snapshot.apps {
                let label = app_label_from(&self.snapshot.app_labels, package);
                let package = package.clone();
                app_rows.push(
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Auto])
                        .column_spacing(8.0)
                        .children((
                            TextBlock::new()
                                .text(label)
                                .vertical_alignment(VerticalAlignment::Center)
                                .text_trimming(TextTrimming::CharacterEllipsis),
                            hinted_at(
                                context,
                                "launch",
                                1,
                                Button::new()
                                    .content("Launch")
                                    .is_enabled(availability.launch_app)
                                    .on_click(context.callback(move |()| {
                                        Message::Intent(LauncherIntent::LaunchApp(package.clone()))
                                    })),
                            ),
                        ))
                        .into(),
                );
            }
        }
        let apps_list = ScrollViewer::new()
            .max_height(200.0)
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(StackPanel::new().spacing(8.0).children(app_rows));
        children.push(apps_header.into());
        children.push(apps_list.into());

        children.push(self.install_card(context, availability.install_apk, None));

        StackPanel::new().spacing(12.0).children(children).into()
    }

    fn setup_view(&self, context: &mut ViewContext<Self>) -> View {
        let aosp = self.setup_choice == LauncherMode::CustomAosp;
        let phone = self.setup_choice == LauncherMode::MyPhone;
        let transfer_active = self.snapshot.image_check_running
            || self.snapshot.image_transfer.is_some()
            || (phone && self.snapshot.phone_tools_progress.is_some());
        let mode = self.setup_choice;
        let choices = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                hinted(
                    context,
                    "setup_mode",
                    Button::new()
                        .content("AOSP")
                        .style(if aosp {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Default
                        })
                        .resource_overrides(accent_resources())
                        .on_click(
                            context.callback(|()| Message::SetupChoice(LauncherMode::CustomAosp)),
                        ),
                ),
                hinted(
                    context,
                    "setup_mode",
                    Button::new()
                        .content("My Phone")
                        .style(if phone {
                            ButtonStyle::Accent
                        } else {
                            ButtonStyle::Default
                        })
                        .resource_overrides(accent_resources())
                        .on_click(
                            context.callback(|()| Message::SetupChoice(LauncherMode::MyPhone)),
                        ),
                ),
            ));
        let transfer = self.snapshot.image_transfer;
        let image_panel: View = if let Some(transfer) = transfer {
            let indeterminate = transfer.total_bytes == 0;
            StackPanel::new()
                .spacing(8.0)
                .children((
                    ProgressBar::new()
                        .minimum(0.0)
                        .maximum(100.0)
                        .value(f64::from(transfer.percent()))
                        .is_indeterminate(indeterminate)
                        .height(8.0)
                        .automation_name("Download progress"),
                    hinted(
                        context,
                        "cancel_transfer",
                        Button::new()
                            .content("Cancel transfer")
                            .is_enabled(transfer.cancellable)
                            .on_click(context.callback(|()| {
                                Message::Intent(LauncherIntent::CancelImageTransfer)
                            })),
                    ),
                ))
                .into()
        } else {
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    hinted(
                        context,
                        "setup_aosp",
                        Button::new()
                            .content("Setup AOSP")
                            .is_enabled(!transfer_active)
                            .on_click(
                                context
                                    .callback(|()| Message::Intent(LauncherIntent::SetupAospImage)),
                            ),
                    ),
                    hinted(
                        context,
                        "import_image",
                        Button::new()
                            .content("Import image")
                            .is_enabled(!transfer_active)
                            .on_click(
                                context.callback(|()| Message::Intent(LauncherIntent::ImportImage)),
                            ),
                    ),
                ))
                .into()
        };
        let mut setup_action_views: Vec<View> = vec![hinted(
            context,
            "continue",
            Button::new()
                .content("Continue")
                .style(if transfer_active {
                    ButtonStyle::Default
                } else {
                    ButtonStyle::Accent
                })
                .resource_overrides(accent_resources())
                .is_enabled(!transfer_active)
                .on_click(
                    context
                        .callback(move |()| Message::Intent(LauncherIntent::SetupContinue(mode))),
                ),
        )];
        if !transfer_active {
            setup_action_views.push(hinted(
                context,
                "cancel",
                Button::new()
                    .content("Cancel")
                    .on_click(context.callback(|()| Message::Intent(LauncherIntent::SetupCancel))),
            ));
        }
        let setup_actions = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children(setup_action_views);
        let setup_body: View = if phone {
            self.phone_tools_view(context)
        } else {
            StackPanel::new()
                .spacing(8.0)
                .children((
                    TextBlock::new()
                        .text(self.snapshot.image_status())
                        .foreground(MUTED)
                        .text_wrapping(TextWrapping::Wrap),
                    image_panel,
                ))
                .into()
        };
        card(
            StackPanel::new().spacing(12.0).children((
                TextBlock::new()
                    .text("Serapis Setup")
                    .font_size(18.0)
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new().text("Device mode").foreground(MUTED),
                choices,
                setup_body,
                setup_actions,
            )),
        )
        .into()
    }

    fn settings_view(&self, context: &mut ViewContext<Self>) -> View {
        let availability = self.snapshot.availability();
        let aosp = self.snapshot.mode == LauncherMode::CustomAosp;
        let phone = self.snapshot.mode == LauncherMode::MyPhone;
        let mode_card = card(
            StackPanel::new().spacing(8.0).children((
                TextBlock::new()
                    .text("Device mode")
                    .font_weight(FontWeight::SEMI_BOLD),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        hinted(
                            context,
                            "mode",
                            Button::new()
                                .content("AOSP")
                                .style(if aosp {
                                    ButtonStyle::Accent
                                } else {
                                    ButtonStyle::Default
                                })
                                .resource_overrides(accent_resources())
                                .on_click(context.callback(|()| {
                                    Message::Intent(LauncherIntent::SetMode(
                                        LauncherMode::CustomAosp,
                                    ))
                                })),
                        ),
                        hinted(
                            context,
                            "mode",
                            Button::new()
                                .content("My Phone")
                                .style(if phone {
                                    ButtonStyle::Accent
                                } else {
                                    ButtonStyle::Default
                                })
                                .resource_overrides(accent_resources())
                                .on_click(context.callback(|()| {
                                    Message::Intent(LauncherIntent::SetMode(LauncherMode::MyPhone))
                                })),
                        ),
                    )),
            )),
        );
        let data_card = card(
            StackPanel::new().spacing(8.0).children((
                TextBlock::new()
                    .text("Diagnostics")
                    .font_weight(FontWeight::SEMI_BOLD),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        hinted(
                            context,
                            "diagnostics",
                            Button::new()
                                .content("Collect Diagnostics")
                                .is_enabled(availability.collect_diagnostics)
                                .on_click(context.callback(|()| {
                                    Message::Intent(LauncherIntent::CollectDiagnostics)
                                })),
                        ),
                        hinted(
                            context,
                            "data_folder",
                            Button::new()
                                .content("Open Data Folder")
                                .is_enabled(availability.open_data_folder)
                                .on_click(context.callback(|()| {
                                    Message::Intent(LauncherIntent::OpenDataFolder)
                                })),
                        ),
                    )),
                TextBlock::new()
                    .text(self.snapshot.data_dir_label.clone())
                    .foreground(MUTED)
                    .text_wrapping(TextWrapping::Wrap),
            )),
        );
        let delete_enabled = delete_image_enabled(&self.snapshot);
        let delete_actions: Vec<View> = if self.delete_confirm && delete_enabled {
            vec![
                hinted(
                    context,
                    "delete_image",
                    Button::new().content("Confirm delete").on_click(
                        context.callback(|()| Message::Intent(LauncherIntent::DeleteImage)),
                    ),
                ),
                hinted(
                    context,
                    "cancel",
                    Button::new()
                        .content("Cancel")
                        .on_click(context.callback(|()| Message::DeleteCancel)),
                ),
            ]
        } else {
            vec![hinted(
                context,
                "delete_image",
                Button::new()
                    .content("Delete image")
                    .is_enabled(delete_enabled)
                    .on_click(context.callback(|()| Message::DeleteStart)),
            )]
        };
        let image_card = card(
            StackPanel::new().spacing(8.0).children((
                TextBlock::new()
                    .text("AOSP image")
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new()
                    .text(self.snapshot.image_status())
                    .foreground(MUTED),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children(delete_actions),
            )),
        );
        StackPanel::new()
            .spacing(12.0)
            .children((mode_card, data_card, image_card))
            .into()
    }
}

impl Component for Launcher {
    type Input = ShellHandle;
    type Message = Message;

    fn create(input: &ShellHandle, context: &ComponentContext<Self>) -> Self {
        let snapshot = {
            let app = input.app.borrow();
            Snapshot::from_controller(&app)
        };
        let reported_tray_label = input.app.borrow().tray_label();
        let setup_choice = snapshot.setup_choice;
        let was_setup_active = snapshot.setup_active;
        let shown_error = snapshot.error_dialog.clone();
        let error_open = shown_error.is_some();
        let shown_notice = snapshot.notice.clone();
        let notice_open = shown_notice.is_some();
        let timer = Some(context.set_timeout(TICK_INTERVAL, Message::Tick));
        let start_hidden = input.start_hidden;
        if !context.run_window(move |window| {
            let handle = window.as_raw() as isize;
            if start_hidden {
                hide_launcher_window(handle);
            }
            Message::WindowReady(handle)
        }) {
            crate::shell_log!("launcher window capture was not staged");
        }
        let mut root_focus = RootFocus::default();
        root_focus.arm();
        Self {
            snapshot,
            root: context.root(),
            root_focus,
            tab: LauncherTab::Home,
            setup_choice,
            was_setup_active,
            open_setup: false,
            delete_confirm: false,
            timer,
            hint: DelayedHover::new(DEFAULT_HOVER_HINT_DELAY),
            hint_target: None,
            hint_visible: None,
            hint_timer: None,
            error_open,
            shown_error,
            notice_open,
            shown_notice,
            delete_tools_confirm: false,
            epoch: Instant::now(),
            reported_tray_label,
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Tick => {
                let root = self.root.clone();
                self.root_focus.step(|| root.request_focus());
                let handle = context.input().window.get();
                if handle != 0 && crate::native::take_window_close_requests().contains(&handle) {
                    // Runs the session shutdown and exit path for the title-bar Close request; the
                    // request is routed through the application root, not answered here.
                    self.request_quit(context);
                }
                let _ = context.input().ui_wake.take();
                let (snapshot, tray_label, effects) = {
                    let mut app = context.input().app.borrow_mut();
                    let effects = app.tick(None);
                    let snapshot = Snapshot::from_controller(&app);
                    let tray_label = app.tray_label();
                    (snapshot, tray_label, effects)
                };
                for effect in effects {
                    match effect {
                        IpcUiEffect::ShowLauncher => {
                            restore_launcher_window(context.input().window.get());
                            let _ = context.activate_window();
                            self.focus_root();
                        }
                    }
                }
                if context.input().window.get() == 0
                    && !context.run_window(|window| Message::WindowReady(window.as_raw() as isize))
                {
                    crate::shell_log!("launcher window capture was not staged");
                }
                self.apply_snapshot(snapshot);
                if tray_label != self.reported_tray_label {
                    self.reported_tray_label = tray_label;
                    let refresh = context.input().tray_refresh.borrow().clone();
                    if let Some(refresh) = refresh {
                        refresh.call(());
                    }
                }
                self.timer = Some(context.set_timeout(TICK_INTERVAL, Message::Tick));
            }
            Message::WindowReady(handle) => {
                context.input().window.set(handle);
                if let Err(error) = crate::native::prevent_window_close(handle) {
                    crate::shell_log!("cannot guard launcher window close: {error}");
                }
                self.focus_root();
            }
            Message::Tab(tab) => {
                self.tab = tab;
                self.delete_confirm = false;
                self.delete_tools_confirm = false;
            }
            Message::Intent(intent) => {
                let closes_setup = matches!(
                    intent,
                    LauncherIntent::SetupCancel | LauncherIntent::SetupContinue(_)
                );
                dispatch_intent(context.input(), intent);
                if closes_setup {
                    self.open_setup = false;
                }
                let removed_focus =
                    closes_setup || self.delete_confirm || self.delete_tools_confirm;
                self.delete_confirm = false;
                self.delete_tools_confirm = false;
                if removed_focus {
                    self.focus_root();
                }
                self.refresh(context.input());
            }
            Message::SetupChoice(mode) => self.setup_choice = mode,
            Message::OpenSetup | Message::ErrorAction(ErrorAction::OpenSetup) => {
                self.error_open = false;
                self.open_setup = true;
                self.setup_choice = self.snapshot.setup_choice;
                self.tab = LauncherTab::Home;
                {
                    let mut app = context.input().app.borrow_mut();
                    app.launcher.dismiss_error_dialog();
                    app.wake.wake();
                }
                self.focus_root();
            }
            Message::ErrorAction(ErrorAction::OpenSettings) => {
                self.error_open = false;
                self.tab = LauncherTab::Settings;
                {
                    let mut app = context.input().app.borrow_mut();
                    app.launcher.dismiss_error_dialog();
                    app.wake.wake();
                }
                self.focus_root();
            }
            Message::Escape => {
                let action = escape_action(
                    &self.snapshot,
                    self.error_open,
                    self.notice_open,
                    self.delete_confirm,
                    self.delete_tools_confirm,
                    self.open_setup,
                );
                match action {
                    EscapeAction::DismissError => {
                        self.error_open = false;
                        {
                            let mut app = context.input().app.borrow_mut();
                            app.launcher.dismiss_error_dialog();
                        }
                    }
                    EscapeAction::DismissNotice => {
                        self.notice_open = false;
                        {
                            let mut app = context.input().app.borrow_mut();
                            app.launcher.dismiss_notice();
                            app.wake.wake();
                        }
                    }
                    EscapeAction::CancelDelete => self.delete_confirm = false,
                    EscapeAction::CancelDeleteTools => self.delete_tools_confirm = false,
                    EscapeAction::CancelSetup => {
                        self.open_setup = false;
                        if self.snapshot.setup_active {
                            dispatch_intent(context.input(), LauncherIntent::SetupCancel);
                            self.refresh(context.input());
                        }
                    }
                    EscapeAction::None => {}
                }
                if action != EscapeAction::None {
                    self.focus_root();
                }
            }
            Message::TextInput(field, value) => {
                {
                    let mut app = context.input().app.borrow_mut();
                    set_launcher_text(&mut app.launcher, field, value.clone());
                    app.wake.wake();
                }
                self.snapshot.set_text(field, value);
            }
            Message::ApplyPhoneToolsDir => {
                let directory = {
                    let app = context.input().app.borrow();
                    app.launcher.phone_tools_dir_input.trim().to_owned()
                };
                if !directory.is_empty() {
                    dispatch_intent(
                        context.input(),
                        LauncherIntent::SetPhoneToolsDir(PathBuf::from(directory)),
                    );
                    self.refresh(context.input());
                }
            }
            Message::BrowseApk => {
                let accepted = OpenFilePicker::new()
                    .title("Select APK")
                    .filter_extensions("APK", ["apk"])
                    .request(context, |result| match result {
                        Ok(path) => Message::ApkPicked(path),
                        Err(error) => Message::PickerFailed(error.to_string()),
                    });
                if !accepted {
                    crate::shell_log!("APK picker request was not staged");
                }
            }
            Message::ApkPicked(Some(path)) => {
                if is_apk_path(&path) {
                    {
                        let mut app = context.input().app.borrow_mut();
                        app.launcher.install_path = path.display().to_string();
                        app.wake.wake();
                    }
                    self.refresh(context.input());
                } else {
                    crate::shell_log!("APK picker rejected path: {}", path.display());
                }
            }
            Message::ApkPicked(None) => {}
            Message::PickerFailed(error) => {
                crate::shell_log!("APK picker failed: {error}");
                {
                    let mut app = context.input().app.borrow_mut();
                    app.report_error("Picker failed", error);
                }
                self.refresh(context.input());
            }
            Message::DeleteStart => {
                if delete_image_enabled(&self.snapshot) {
                    self.delete_confirm = true;
                    self.focus_root();
                }
            }
            Message::DeleteCancel => {
                self.delete_confirm = false;
                self.focus_root();
            }
            Message::DeleteToolsStart => {
                self.delete_tools_confirm = true;
                self.focus_root();
            }
            Message::DeleteToolsCancel => {
                self.delete_tools_confirm = false;
                self.focus_root();
            }
            Message::DismissError => {
                self.error_open = false;
                {
                    let mut app = context.input().app.borrow_mut();
                    app.launcher.dismiss_error_dialog();
                }
                self.focus_root();
            }
            Message::DismissNotice => {
                self.notice_open = false;
                {
                    let mut app = context.input().app.borrow_mut();
                    app.launcher.dismiss_notice();
                    app.wake.wake();
                }
                self.focus_root();
            }
            Message::Drop(data) => {
                if let DroppedData::StorageItems(items) = data
                    && let Some(path) = items
                        .into_iter()
                        .map(|item| PathBuf::from(item.path))
                        .find(|path| is_apk_path(path))
                {
                    {
                        let mut app = context.input().app.borrow_mut();
                        app.queue_apk_request(path, "drop");
                        app.wake.wake();
                    }
                    self.refresh(context.input());
                }
            }
            Message::HintEnter(target) => {
                self.hint_target = Some(target);
                self.hint_visible = None;
                self.hint_timer = None;
                let now = self.epoch.elapsed();
                if self.hint.observe(self.hint_target, now).is_some() {
                    self.hint_visible = self.hint_target;
                } else if let Some(remaining) = self.hint.remaining(now) {
                    self.hint_timer = Some(context.set_timeout(remaining, Message::HintDue));
                }
            }
            Message::HintLeave => {
                self.hint_target = None;
                self.hint_visible = None;
                self.hint_timer = None;
                self.hint.observe(None, self.epoch.elapsed());
            }
            Message::HintDue => {
                self.hint_timer = None;
                let now = self.epoch.elapsed();
                if self.hint.observe(self.hint_target, now).is_some() {
                    self.hint_visible = self.hint_target;
                } else if let Some(remaining) = self.hint.remaining(now) {
                    self.hint_timer = Some(context.set_timeout(remaining, Message::HintDue));
                }
            }
        }
    }

    fn view(&self, input: &ShellHandle, context: &mut ViewContext<Self>) -> View {
        context.window_title(crate::launcher::LAUNCHER_WINDOW_TITLE);
        context.window_visuals(
            WindowVisuals::new()
                .theme(WindowTheme::Dark)
                .icon(Rc::clone(&input.icon_path))
                .client_size(WINDOW_WIDTH, WINDOW_HEIGHT)
                .constraints(WindowConstraints {
                    min_width: Some(WINDOW_WIDTH),
                    min_height: Some(WINDOW_HEIGHT),
                    max_width: Some(WINDOW_WIDTH),
                    max_height: Some(WINDOW_HEIGHT),
                })
                .maximizable(false)
                .minimizable(true),
        );
        let mut sections: Vec<View> = Vec::new();
        if let Some(notice) = &self.snapshot.notice {
            sections.push(self.notice_bar(notice, context));
        }
        if let Some(dialog) = &self.snapshot.error_dialog {
            sections.push(self.error_bar(dialog, context));
        }
        if self.open_setup || self.snapshot.setup_active {
            sections.push(self.setup_view(context));
        } else {
            sections.push(self.tabs(context));
            match self.tab {
                LauncherTab::Home => sections.push(self.home_view(context)),
                LauncherTab::Settings => sections.push(self.settings_view(context)),
            }
        }
        let body = ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(StackPanel::new().spacing(12.0).children(sections));
        // Overlay the hint so it never reserves empty space above the content.
        let mut layout_children: Vec<View> = vec![body.into()];
        if let Some(target) = self.hint_visible {
            layout_children.push(
                Border::new()
                    .background(SURFACE)
                    .padding(Thickness::xy(8.0, 4.0))
                    .is_hit_test_visible(false)
                    .vertical_alignment(VerticalAlignment::Bottom)
                    .content(
                        TextBlock::new()
                            .text(hint_text(target))
                            .foreground(MUTED)
                            .text_wrapping(TextWrapping::Wrap),
                    )
                    .into(),
            );
        }
        let layout = Grid::new().children(layout_children);
        let escape = context.callback(|()| Message::Escape);
        Border::new()
            .is_tab_stop(true)
            .background(SURFACE)
            .padding(Thickness::uniform(16.0))
            .drop_policy(
                DragDropPolicy::new().storage_items(
                    DragDropAction::new(DragDropOperation::Link).caption("Install APK"),
                ),
            )
            .on_drop(context.callback(Message::Drop))
            .on_preview_key_down(RoutedCallback::new(move |info: KeyEventInfo| {
                if info.key == VirtualKey::ESCAPE {
                    escape.call(());
                    true
                } else {
                    false
                }
            }))
            .content(layout)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready_tool() -> ToolStatus {
        ToolStatus::Ready {
            path: PathBuf::from("tool"),
            version: (37, 0, 4),
        }
    }

    #[test]
    fn launcher_window_is_fixed_four_by_three() {
        assert_eq!(WINDOW_WIDTH, 800.0);
        assert_eq!(WINDOW_HEIGHT, 600.0);
        assert_eq!(WINDOW_WIDTH * 3.0, WINDOW_HEIGHT * 4.0);
    }

    #[test]
    fn snapshot_copies_phone_state_and_derives_status() {
        let mut view = LauncherView::default();
        view.mode = LauncherMode::MyPhone;
        view.adb_status = Some(ready_tool());
        view.scrcpy_status = Some(ToolStatus::Missing);
        view.adb_connection_mode = AdbConnectionMode::Wireless;
        view.adb_host_port_input = "192.168.1.5:5555".to_owned();
        view.adb_devices = vec![AdbDevice {
            serial: "192.168.1.5:5555".to_owned(),
            state: AdbDeviceState::Device,
            model: Some("Pixel".to_owned()),
            transport: AdbTransport::Wireless,
        }];
        view.adb_selected_serial = Some("192.168.1.5:5555".to_owned());
        view.phone_tools_progress = Some(PhoneToolsProgress {
            downloaded_bytes: 5,
            total_bytes: Some(10),
        });
        view.active_phone_windows = vec![ScrcpyWindowInfo {
            id: 1,
            label: "Notes".to_owned(),
            package: "com.example.notes".to_owned(),
            is_media_owner: true,
        }];
        let snapshot = Snapshot::from_view(&view);
        assert_eq!(snapshot.mode, LauncherMode::MyPhone);
        assert_eq!(snapshot.adb_connection_mode, AdbConnectionMode::Wireless);
        assert_eq!(snapshot.adb_host_port_input, "192.168.1.5:5555");
        assert_eq!(snapshot.active_phone_windows.len(), 1);
        assert_eq!(snapshot.phone_tools_progress.unwrap().percent(), 50);
        assert!(snapshot.adb_ready());
        assert!(!snapshot.scrcpy_ready());
        assert_eq!(snapshot.adb_connection_status().0, "Connected");
        assert!(snapshot.phone_connection_blocker().is_none());
    }

    #[test]
    fn snapshot_reports_phone_blockers_honestly() {
        let mut view = LauncherView::default();
        view.mode = LauncherMode::MyPhone;
        view.adb_status = Some(ready_tool());
        view.adb_devices = vec![AdbDevice {
            serial: "R58M123".to_owned(),
            state: AdbDeviceState::Unauthorized,
            model: None,
            transport: AdbTransport::Usb,
        }];
        view.adb_selected_serial = Some("R58M123".to_owned());
        let snapshot = Snapshot::from_view(&view);
        assert!(snapshot.adb_ready());
        assert_eq!(snapshot.adb_connection_status().0, "Unauthorized");
        assert_eq!(snapshot.phone_connection_blocker(), Some("Unauthorized"));
    }

    #[test]
    fn snapshot_names_the_adb_blocker_while_checking_or_missing() {
        let mut view = LauncherView::default();
        view.mode = LauncherMode::MyPhone;
        let checking = Snapshot::from_view(&view);
        assert_eq!(checking.phone_connection_blocker(), Some("Checking..."));
        assert_eq!(checking.adb_connection_status().0, "Checking...");

        view.adb_status = Some(ToolStatus::Missing);
        let missing = Snapshot::from_view(&view);
        assert_eq!(missing.phone_connection_blocker(), Some("ADB missing"));
        assert_eq!(missing.adb_connection_status().0, "ADB missing");

        view.adb_status = Some(ToolStatus::TooOld {
            path: PathBuf::from("adb"),
            version: (36, 0, 0),
            minimum: crate::phone_tools::MIN_ADB_VERSION,
        });
        let outdated = Snapshot::from_view(&view);
        assert_eq!(outdated.phone_connection_blocker(), Some("ADB outdated"));
        assert_eq!(outdated.adb_connection_status().0, "ADB outdated");
    }

    #[test]
    fn phone_input_helpers_update_and_validate() {
        let mut snapshot = Snapshot::from_view(&LauncherView::default());
        snapshot.set_text(TextField::AdbHostPort, "192.168.1.5:5555".to_owned());
        snapshot.set_text(TextField::AdbPairingCode, "123456".to_owned());
        snapshot.set_text(TextField::PhoneToolsDir, r"C:\tools".to_owned());
        snapshot.set_text(TextField::PhoneAppSearch, "note".to_owned());
        assert!(parse_host_port(snapshot.adb_host_port_input.trim()).is_ok());
        assert!(validate_pairing_code(snapshot.adb_pairing_code_input.trim()).is_ok());
        assert_eq!(snapshot.phone_tools_dir_input, r"C:\tools");
        assert_eq!(snapshot.phone_app_search_input, "note");
        assert!(parse_host_port("not-a-host").is_err());
        assert!(validate_pairing_code("12345").is_err());
    }

    #[test]
    fn delete_phone_tools_shows_only_for_configured_ready_tools() {
        let mut view = LauncherView::default();
        let ready = Snapshot::from_view(&view);
        assert!(!ready.shows_delete_phone_tools());
        view.adb_status = Some(ready_tool());
        view.scrcpy_status = Some(ToolStatus::Ready {
            path: PathBuf::from("scrcpy"),
            version: (5, 1, 0),
        });
        let path_only = Snapshot::from_view(&view);
        assert!(!path_only.shows_delete_phone_tools());
        view.phone_tools_dir = Some(PathBuf::from("tools"));
        let managed = Snapshot::from_view(&view);
        assert!(managed.shows_delete_phone_tools());
        view.scrcpy_status = Some(ToolStatus::Missing);
        let missing = Snapshot::from_view(&view);
        assert!(!missing.shows_delete_phone_tools());
    }

    #[test]
    fn error_bar_shortens_the_cause_and_offers_one_action() {
        let session = ErrorDialog::new(
            "Session missing",
            "no session config at <data-dir>/session.json: cannot read <data-dir>/session.json: The system cannot find the file specified. (os error 2). Run `serapis init` first.",
        );
        assert_eq!(short_error_cause(&session), "No session configured");
        assert_eq!(error_action_for(&session), ErrorAction::OpenSetup);

        let generic = ErrorDialog::new("Action failed", "cannot read <data-dir>: os error 2");
        assert_eq!(short_error_cause(&generic), "File not found");
        assert_eq!(error_action_for(&generic), ErrorAction::OpenSettings);
    }

    #[test]
    fn delete_image_is_disabled_without_an_image() {
        let mut view = LauncherView::default();
        let stopped = Snapshot::from_view(&view);
        assert!(!delete_image_enabled(&stopped));

        view.image_ready = true;
        let ready = Snapshot::from_view(&view);
        assert!(delete_image_enabled(&ready));

        view.image_check_running = true;
        let checking = Snapshot::from_view(&view);
        assert!(!delete_image_enabled(&checking));

        view.image_check_running = false;
        view.phase = LauncherPhase::Ready;
        let running = Snapshot::from_view(&view);
        assert!(!delete_image_enabled(&running));
    }

    #[test]
    fn root_focus_retries_until_request_is_accepted() {
        let mut focus = RootFocus::default();
        let mut calls = 0;
        focus.step(|| {
            calls += 1;
            false
        });
        assert_eq!(calls, 0);

        focus.arm();
        focus.step(|| {
            calls += 1;
            false
        });
        assert_eq!(calls, 1);
        assert!(focus.pending);

        focus.step(|| {
            calls += 1;
            true
        });
        assert_eq!(calls, 2);
        assert!(!focus.pending);

        focus.step(|| {
            calls += 1;
            true
        });
        assert_eq!(calls, 2);
    }

    #[test]
    fn escape_dismisses_overlays_before_leaving_setup() {
        let mut view = LauncherView::default();
        let mut snapshot = Snapshot::from_view(&view);
        assert_eq!(
            escape_action(&snapshot, true, true, true, true, true),
            EscapeAction::DismissError
        );
        assert_eq!(
            escape_action(&snapshot, false, true, true, true, true),
            EscapeAction::DismissNotice
        );
        assert_eq!(
            escape_action(&snapshot, false, false, true, true, true),
            EscapeAction::CancelDelete
        );
        assert_eq!(
            escape_action(&snapshot, false, false, false, true, true),
            EscapeAction::CancelDeleteTools
        );
        assert_eq!(
            escape_action(&snapshot, false, false, false, false, true),
            EscapeAction::CancelSetup
        );
        view.setup_active = true;
        snapshot = Snapshot::from_view(&view);
        assert_eq!(
            escape_action(&snapshot, false, false, false, false, false),
            EscapeAction::CancelSetup
        );
        let idle = Snapshot::from_view(&LauncherView::default());
        assert_eq!(
            escape_action(&idle, false, false, false, false, false),
            EscapeAction::None
        );
    }
}
