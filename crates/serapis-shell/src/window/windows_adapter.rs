//! WinUI 3 host adapter for the launcher controller.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows_pickers::OpenFilePicker;
use windows_reactor::*;

use crate::hint::{DEFAULT_HOVER_HINT_DELAY, DelayedHover};
use crate::launcher::{
    ActionAvailability, LauncherBusy, LauncherPhase, action_availability, is_apk_path,
};
use crate::launcher_settings::LauncherMode;
use crate::launcher_state::{
    ErrorDialog, ImageTransferProgress, LauncherIntent, LauncherTab, LauncherView, app_label_from,
};

use super::{App, IpcUiEffect, LauncherUiEffect};

const TICK_INTERVAL: Duration = Duration::from_millis(100);
const WINDOW_WIDTH: f64 = 560.0;
const WINDOW_HEIGHT: f64 = 700.0;
const SURFACE: Color = Color::rgb(32, 32, 32);
const CARD: Color = Color::rgb(43, 43, 43);
const MUTED: Color = Color::rgb(180, 180, 180);

/// Wake sink that collapses background wakeups into the launcher timer cadence.
#[derive(Clone, Debug)]
pub struct AtomicWake {
    flag: Arc<AtomicBool>,
}

impl AtomicWake {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn wake_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }

    pub fn take(&self) -> bool {
        self.flag.swap(false, Ordering::Relaxed)
    }
}

impl Default for AtomicWake {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::wake::WakeSink for AtomicWake {
    fn wake(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    fn wake_after(&self, _delay: Duration) {
        self.wake();
    }
}

type SharedShell = Rc<RefCell<App>>;

#[derive(Clone)]
struct ShellHandle {
    app: SharedShell,
    window: Rc<Cell<isize>>,
    ui_wake: AtomicWake,
    start_hidden: bool,
}

impl ShellHandle {
    fn new(app: App, ui_wake: AtomicWake, start_hidden: bool) -> Self {
        Self {
            app: Rc::new(RefCell::new(app)),
            window: Rc::new(Cell::new(0)),
            ui_wake,
            start_hidden,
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
    let icon_path = ensure_icon(&app.data_dir)?;
    let shell = ShellHandle::new(app, ui_wake, start_hidden);
    let input = ShellAppInput {
        shell,
        icon_path: icon_path.to_string_lossy().into_owned(),
    };
    windows_reactor::App::run_application::<ShellApplication>(input)
        .map_err(|error| error.to_string())
}

enum AppMessage {
    OpenLauncher,
    Menu(Key),
}

struct ShellApplication {
    shell: ShellHandle,
    icon_path: String,
}

impl Application for ShellApplication {
    type Input = ShellAppInput;
    type Message = AppMessage;

    fn create(input: &ShellAppInput, context: &ApplicationContext<Self>) -> Self {
        context.show_window("main");
        Self {
            shell: input.shell.clone(),
            icon_path: input.icon_path.clone(),
        }
    }

    fn update(&mut self, message: AppMessage, context: &ApplicationContext<Self>) {
        match message {
            AppMessage::OpenLauncher => {
                restore_launcher_window(self.shell.window.get());
                context.show_window("main");
            }
            AppMessage::Menu(key) => match key.as_str() {
                Some("open") => {
                    restore_launcher_window(self.shell.window.get());
                    context.show_window("main");
                }
                Some("start") => dispatch_intent(&self.shell, LauncherIntent::Start),
                Some("stop") => dispatch_intent(&self.shell, LauncherIntent::Stop),
                Some("quit") => {
                    let handle = self.shell.window.get();
                    if handle != 0
                        && let Err(error) = crate::native::allow_window_close(handle)
                    {
                        crate::shell_log!("cannot allow launcher close: {error}");
                    }
                    context.exit();
                }
                _ => {}
            },
        }
    }

    fn view(
        &self,
        _input: &ShellAppInput,
        context: &ApplicationViewContext<Self>,
    ) -> ApplicationView {
        ApplicationView::new()
            .window::<Launcher>("main", self.shell.clone())
            .notify_icon(
                "tray",
                NotifyIcon::new(self.icon_path.clone())
                    .tooltip(crate::launcher::LAUNCHER_WINDOW_TITLE)
                    .on_activate(context.callback(|_: ScreenPoint| AppMessage::OpenLauncher))
                    .menu(Menu::new(
                        [
                            MenuItem::item("open", "Open Launcher"),
                            MenuItem::separator("separator"),
                            MenuItem::item("start", "Start AOSP"),
                            MenuItem::item("stop", "Stop AOSP"),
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
    image_error: bool,
    image_transfer: Option<ImageTransferProgress>,
    data_dir_label: String,
    error_dialog: Option<ErrorDialog>,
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
            image_error: view.image_error.is_some(),
            image_transfer: view.image_transfer,
            data_dir_label: view.data_dir_label.clone(),
            error_dialog: view.error_dialog.clone(),
        }
    }

    fn from_controller(app: &App) -> Self {
        Self::from_view(&app.launcher)
    }

    fn availability(&self) -> ActionAvailability {
        action_availability(self.phase, self.has_pid, &self.busy)
    }

    fn image_status(&self) -> String {
        if let Some(transfer) = self.image_transfer {
            if transfer.total_bytes > 0 {
                format!("{} {}%", transfer.kind.label(), transfer.percent())
            } else {
                transfer.kind.label().to_owned()
            }
        } else if self.image_check_running {
            "Checking image...".to_owned()
        } else if self.image_ready {
            "Image ready".to_owned()
        } else if self.image_error {
            "Image check failed".to_owned()
        } else {
            "Image needed".to_owned()
        }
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
        "mode" => "Switches the launcher mode",
        "diagnostics" => "Collects logs and config",
        "data_folder" => "Opens the data folder",
        "delete_image" => "Removes the AOSP image files",
        "hide" => "Hides to the tray",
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
    DeleteStart,
    DeleteCancel,
    DismissError,
    WindowReady(isize),
    HideWindow,
    Drop(DroppedData),
    HintEnter(&'static str),
    HintLeave,
    HintDue,
}

struct Launcher {
    snapshot: Snapshot,
    tab: LauncherTab,
    setup_choice: LauncherMode,
    was_setup_active: bool,
    delete_confirm: bool,
    timer: Option<ComponentTimer>,
    hint: DelayedHover,
    hint_target: Option<&'static str>,
    hint_visible: Option<&'static str>,
    hint_timer: Option<ComponentTimer>,
    error_open: bool,
    shown_error: Option<ErrorDialog>,
    epoch: Instant,
}

impl Launcher {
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
        self.was_setup_active = snapshot.setup_active;
        self.snapshot = snapshot;
    }

    fn error_bar(&self, dialog: &ErrorDialog, context: &ViewContext<Self>) -> View {
        InfoBar::new()
            .severity(InfoBarSeverity::Error)
            .title(dialog.title.clone())
            .message(dialog.message.clone())
            .is_open(self.error_open && self.snapshot.error_dialog.is_some())
            .is_closable(true)
            .on_closed(context.callback(|()| Message::DismissError))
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

    fn home_view(&self, context: &mut ViewContext<Self>) -> View {
        let availability = self.snapshot.availability();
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
        let actions = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                hinted(
                    context,
                    "start",
                    Button::new()
                        .content("Start Serapis")
                        .style(ButtonStyle::Accent)
                        .is_enabled(availability.start)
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
            ));
        children.push(
            card(
                StackPanel::new()
                    .spacing(10.0)
                    .children((phase_row, actions)),
            )
            .into(),
        );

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
                    .is_enabled(availability.install_apk)
                    .on_click(context.callback(move |()| {
                        Message::Intent(LauncherIntent::InstallApk(path.clone()))
                    })),
            ));
        }
        let mut install_panel: Vec<View> = vec![
            TextBlock::new()
                .text("APK")
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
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
        children.push(card(StackPanel::new().spacing(8.0).children(install_panel)).into());

        StackPanel::new().spacing(12.0).children(children).into()
    }

    fn setup_view(&self, context: &mut ViewContext<Self>) -> View {
        let aosp = self.setup_choice == LauncherMode::CustomAosp;
        let phone = self.setup_choice == LauncherMode::MyPhone;
        let transfer_active =
            self.snapshot.image_check_running || self.snapshot.image_transfer.is_some();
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
                        .on_click(
                            context.callback(|()| Message::SetupChoice(LauncherMode::MyPhone)),
                        ),
                ),
            ));
        let image_actions = StackPanel::new()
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
                            context.callback(|()| Message::Intent(LauncherIntent::SetupAospImage)),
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
            ));
        let setup_actions = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                hinted(
                    context,
                    "continue",
                    Button::new()
                        .content("Continue")
                        .style(ButtonStyle::Accent)
                        .on_click(context.callback(move |()| {
                            Message::Intent(LauncherIntent::SetupContinue(mode))
                        })),
                ),
                hinted(
                    context,
                    "cancel",
                    Button::new().content("Cancel").on_click(
                        context.callback(|()| Message::Intent(LauncherIntent::SetupCancel)),
                    ),
                ),
            ));
        card(
            StackPanel::new().spacing(12.0).children((
                TextBlock::new()
                    .text("Serapis Setup")
                    .font_size(18.0)
                    .font_weight(FontWeight::SEMI_BOLD),
                TextBlock::new().text("Device mode").foreground(MUTED),
                choices,
                TextBlock::new()
                    .text(self.snapshot.image_status())
                    .foreground(MUTED),
                image_actions,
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
        let delete_enabled = self.snapshot.phase == LauncherPhase::Stopped
            && !self.snapshot.image_check_running
            && self.snapshot.image_transfer.is_none();
        let delete_actions: Vec<View> = if self.delete_confirm {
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
        let setup_choice = snapshot.setup_choice;
        let was_setup_active = snapshot.setup_active;
        let shown_error = snapshot.error_dialog.clone();
        let error_open = shown_error.is_some();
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
        Self {
            snapshot,
            tab: LauncherTab::Home,
            setup_choice,
            was_setup_active,
            delete_confirm: false,
            timer,
            hint: DelayedHover::new(DEFAULT_HOVER_HINT_DELAY),
            hint_target: None,
            hint_visible: None,
            hint_timer: None,
            error_open,
            shown_error,
            epoch: Instant::now(),
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Tick => {
                let _ = context.input().ui_wake.take();
                let (snapshot, effects) = {
                    let mut app = context.input().app.borrow_mut();
                    let effects = app.tick(None);
                    let snapshot = Snapshot::from_controller(&app);
                    (snapshot, effects)
                };
                for effect in effects {
                    match effect {
                        IpcUiEffect::ShowLauncher => {
                            restore_launcher_window(context.input().window.get());
                            let _ = context.activate_window();
                        }
                    }
                }
                if context.input().window.get() == 0
                    && !context.run_window(|window| Message::WindowReady(window.as_raw() as isize))
                {
                    crate::shell_log!("launcher window capture was not staged");
                }
                self.apply_snapshot(snapshot);
                self.timer = Some(context.set_timeout(TICK_INTERVAL, Message::Tick));
            }
            Message::WindowReady(handle) => {
                context.input().window.set(handle);
                if let Err(error) = crate::native::disable_close_button(handle) {
                    crate::shell_log!("cannot disable launcher close button: {error}");
                }
                if let Err(error) = crate::native::prevent_window_close(handle) {
                    crate::shell_log!("cannot guard launcher window close: {error}");
                }
            }
            Message::HideWindow => hide_launcher_window(context.input().window.get()),
            Message::Tab(tab) => {
                self.tab = tab;
                self.delete_confirm = false;
            }
            Message::Intent(intent) => {
                dispatch_intent(context.input(), intent);
                self.delete_confirm = false;
                self.refresh(context.input());
            }
            Message::SetupChoice(mode) => self.setup_choice = mode,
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
            Message::DeleteStart => self.delete_confirm = true,
            Message::DeleteCancel => self.delete_confirm = false,
            Message::DismissError => {
                self.error_open = false;
                {
                    let mut app = context.input().app.borrow_mut();
                    app.launcher.dismiss_error_dialog();
                }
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

    fn view(&self, _input: &ShellHandle, context: &mut ViewContext<Self>) -> View {
        context.window_title(crate::launcher::LAUNCHER_WINDOW_TITLE);
        context.window_visuals(
            WindowVisuals::new()
                .theme(WindowTheme::Dark)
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
        if let Some(dialog) = &self.snapshot.error_dialog {
            sections.push(self.error_bar(dialog, context));
        }
        if self.snapshot.setup_active {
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
        let hint_line = TextBlock::new()
            .text(self.hint_visible.map(hint_text).unwrap_or(""))
            .height(20.0)
            .foreground(MUTED)
            .text_wrapping(TextWrapping::Wrap)
            .vertical_alignment(VerticalAlignment::Center);
        let footer = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .column_spacing(8.0)
            .children((
                hint_line,
                hinted_at(
                    context,
                    "hide",
                    1,
                    Button::new()
                        .content("Hide")
                        .on_click(context.callback(|()| Message::HideWindow)),
                ),
            ));
        let layout = Grid::new()
            .rows([GridLength::STAR, GridLength::Auto])
            .row_spacing(8.0)
            .children((body.grid_row(0), footer.grid_row(1)));
        Border::new()
            .background(SURFACE)
            .padding(Thickness::uniform(16.0))
            .drop_policy(
                DragDropPolicy::new().storage_items(
                    DragDropAction::new(DragDropOperation::Link).caption("Install APK"),
                ),
            )
            .on_drop(context.callback(Message::Drop))
            .content(layout)
            .into()
    }
}
