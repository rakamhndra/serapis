//! GTK4/libadwaita host adapter for the launcher controller on Linux.
//!
//! The window is a fixed 800x600 (4:3) dark Adwaita window; Wayland compositors may ignore
//! size or resizable hints, so the fixed layout is best-effort there. The tray is a
//! StatusNotifierItem that needs an AppIndicator/KStatusNotifierItem host such as the GNOME
//! AppIndicator extension and may be absent.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk4 as gtk;
use libadwaita as adw;
use relm4::{ComponentParts, ComponentSender, RelmApp, SimpleComponent};

use crate::hint::{DEFAULT_HOVER_HINT_DELAY, DelayedHover};
use crate::launcher::{ActionAvailability, LauncherBusy, LauncherPhase, action_availability};
use crate::launcher_state::{ErrorDialog, LauncherIntent, app_label_from};
use crate::wake::AtomicWake;

use super::{App, IpcUiEffect, LauncherUiEffect};

const APP_ID: &str = "dev.serapis.Shell";
const TICK_INTERVAL: Duration = Duration::from_millis(100);
const WINDOW_WIDTH: i32 = 800;
const WINDOW_HEIGHT: i32 = 600;

const TRAY_ACTION_NONE: u8 = 0;
const TRAY_ACTION_OPEN: u8 = 1;
const TRAY_ACTION_TOGGLE: u8 = 2;
const TRAY_ACTION_QUIT: u8 = 4;

type SharedShell = Rc<RefCell<App>>;

struct ShellInit {
    app: SharedShell,
    ui_wake: AtomicWake,
}

/// Run the libadwaita application until the launcher window and tray quit.
pub fn run(app: App, ui_wake: AtomicWake, start_hidden: bool) -> Result<(), String> {
    crate::log_buffer::set_log_file(app.data_dir.join("shell.log"));
    let relm_app = RelmApp::new(APP_ID).visible_on_activate(!start_hidden);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    relm_app.run::<LinuxShell>(ShellInit {
        app: Rc::new(RefCell::new(app)),
        ui_wake,
    });
    Ok(())
}

#[derive(Debug, Clone)]
enum Message {
    Tick,
    Intent(LauncherIntent),
    DismissError,
    HintEnter(&'static str),
    HintLeave,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    phase: LauncherPhase,
    availability: ActionAvailability,
    apps: Vec<(String, String)>,
    apps_loading: bool,
    apps_error: bool,
    error: Option<ErrorDialog>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            phase: LauncherPhase::Stopped,
            availability: action_availability(
                LauncherPhase::Stopped,
                false,
                &LauncherBusy::default(),
            ),
            apps: Vec::new(),
            apps_loading: false,
            apps_error: false,
            error: None,
        }
    }
}

impl Snapshot {
    fn from_controller(app: &App) -> Self {
        let view = &app.launcher;
        Self {
            phase: view.phase,
            availability: action_availability(view.phase, view.pid.is_some(), &view.busy),
            apps: view
                .apps
                .iter()
                .map(|package| (app_label_from(&view.app_labels, package), package.clone()))
                .collect(),
            apps_loading: view.apps_loading,
            apps_error: view.apps_error.is_some(),
            error: view.error_dialog.clone(),
        }
    }
}

fn hint_text(target: &str) -> &'static str {
    match target {
        "start" => "Starts Serapis",
        "stop" => "Stops session",
        "refresh_apps" => "Reloads installed apps",
        "launch" => "Opens app window",
        _ => "",
    }
}

fn dispatch_intent(app: &SharedShell, intent: LauncherIntent) {
    match app.try_borrow_mut() {
        Ok(mut app) => {
            if let Some(effect) = app.handle_launcher_intent(intent) {
                match effect {
                    LauncherUiEffect::ApplyTheme => {}
                    LauncherUiEffect::CopyToClipboard(text) => {
                        crate::shell_log!(
                            "clipboard copy skipped in Linux adapter ({} chars)",
                            text.len()
                        );
                    }
                }
            }
            app.wake.wake();
        }
        Err(_) => crate::shell_log!("controller busy; intent skipped"),
    }
}

fn dispatch_tray_toggle(app: &SharedShell) {
    match app.try_borrow_mut() {
        Ok(mut app) => {
            app.toggle_tray();
            app.wake.wake();
        }
        Err(_) => crate::shell_log!("controller busy; tray action skipped"),
    }
}

fn connect_clicked(button: &gtk::Button, message: Message, sender: &ComponentSender<LinuxShell>) {
    let sender = sender.clone();
    button.connect_clicked(move |_| sender.input(message.clone()));
}

fn attach_hint(button: &gtk::Button, target: &'static str, sender: &ComponentSender<LinuxShell>) {
    let motion = gtk::EventControllerMotion::new();
    let enter_sender = sender.clone();
    motion.connect_enter(move |_, _x, _y| enter_sender.input(Message::HintEnter(target)));
    let leave_sender = sender.clone();
    motion.connect_leave(move |_| leave_sender.input(Message::HintLeave));
    button.add_controller(motion);
}

fn muted_label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_halign(gtk::Align::Start);
    label.add_css_class("dim-label");
    label
}

struct ShellWidgets {
    status: gtk::Label,
    error_row: gtk::Box,
    error: gtk::Label,
    start: gtk::Button,
    stop: gtk::Button,
    refresh: gtk::Button,
    apps: gtk::Box,
    hint: gtk::Label,
    applied: Option<Snapshot>,
}

fn build_widgets(
    root: &adw::ApplicationWindow,
    snapshot: &Snapshot,
    sender: &ComponentSender<LinuxShell>,
) -> ShellWidgets {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let status_title = gtk::Label::new(Some("Status"));
    status_title.set_hexpand(true);
    status_title.set_halign(gtk::Align::Start);
    status_title.add_css_class("dim-label");
    let status = gtk::Label::new(Some(snapshot.phase.label()));
    let status_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    status_row.append(&status_title);
    status_row.append(&status);

    let start = gtk::Button::with_label("Start Serapis");
    start.add_css_class("suggested-action");
    let stop = gtk::Button::with_label("Stop");
    let refresh = gtk::Button::with_label("Refresh apps");
    connect_clicked(&start, Message::Intent(LauncherIntent::Start), sender);
    connect_clicked(&stop, Message::Intent(LauncherIntent::Stop), sender);
    connect_clicked(
        &refresh,
        Message::Intent(LauncherIntent::RefreshApps),
        sender,
    );
    attach_hint(&start, "start", sender);
    attach_hint(&stop, "stop", sender);
    attach_hint(&refresh, "refresh_apps", sender);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.append(&start);
    actions.append(&stop);
    actions.append(&refresh);

    let apps_title = gtk::Label::new(Some("Installed apps"));
    apps_title.set_hexpand(true);
    apps_title.set_halign(gtk::Align::Start);
    let apps = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_vexpand(true);
    scroller.set_hexpand(true);
    scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scroller.set_child(Some(&apps));

    let error = gtk::Label::new(None);
    error.set_wrap(true);
    error.set_xalign(0.0);
    error.set_hexpand(true);
    let dismiss = gtk::Button::with_label("Dismiss");
    connect_clicked(&dismiss, Message::DismissError, sender);
    let error_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    error_row.append(&error);
    error_row.append(&dismiss);
    error_row.set_visible(false);

    let hint = gtk::Label::new(None);
    hint.set_hexpand(true);
    hint.set_halign(gtk::Align::Start);
    hint.set_xalign(0.0);

    content.append(&status_row);
    content.append(&actions);
    content.append(&apps_title);
    content.append(&scroller);
    content.append(&error_row);
    content.append(&hint);
    root.set_content(Some(&content));

    ShellWidgets {
        status,
        error_row,
        error,
        start,
        stop,
        refresh,
        apps,
        hint,
        applied: None,
    }
}

struct LinuxShell {
    app: SharedShell,
    ui_wake: AtomicWake,
    window: adw::ApplicationWindow,
    snapshot: Snapshot,
    hint: DelayedHover,
    hint_target: Option<&'static str>,
    hint_visible: Option<&'static str>,
    epoch: Instant,
    tray_actions: Arc<AtomicU8>,
    tray: Option<tray_icon::TrayIcon>,
    tray_toggle: Option<tray_icon::menu::MenuItem>,
    tray_label: &'static str,
    tick: Option<gtk::glib::SourceId>,
}

impl LinuxShell {
    fn render(&self, widgets: &mut ShellWidgets, sender: &ComponentSender<Self>) {
        widgets
            .hint
            .set_label(self.hint_visible.map(hint_text).unwrap_or(""));
        if widgets.applied.as_ref() == Some(&self.snapshot) {
            return;
        }
        widgets.applied = Some(self.snapshot.clone());
        widgets.status.set_label(self.snapshot.phase.label());
        widgets
            .start
            .set_sensitive(self.snapshot.availability.start);
        widgets.stop.set_sensitive(self.snapshot.availability.stop);
        widgets
            .refresh
            .set_sensitive(self.snapshot.availability.list_apps);
        if let Some(dialog) = &self.snapshot.error {
            widgets
                .error
                .set_label(&format!("{}: {}", dialog.title, dialog.message));
            widgets.error_row.set_visible(true);
        } else {
            widgets.error_row.set_visible(false);
        }
        while let Some(child) = widgets.apps.first_child() {
            widgets.apps.remove(&child);
        }
        if self.snapshot.apps_loading {
            widgets.apps.append(&muted_label("Loading..."));
        } else if self.snapshot.apps_error {
            widgets.apps.append(&muted_label("Apps failed"));
        } else if self.snapshot.apps.is_empty() {
            let text = if self.snapshot.phase == LauncherPhase::Ready {
                "No apps"
            } else {
                "Session required"
            };
            widgets.apps.append(&muted_label(text));
        } else {
            for (label, package) in &self.snapshot.apps {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let app_label = gtk::Label::new(Some(label));
                app_label.set_hexpand(true);
                app_label.set_halign(gtk::Align::Start);
                app_label.set_xalign(0.0);
                let launch = gtk::Button::with_label("Launch");
                launch.set_sensitive(self.snapshot.availability.launch_app);
                attach_hint(&launch, "launch", sender);
                connect_clicked(
                    &launch,
                    Message::Intent(LauncherIntent::LaunchApp(package.clone())),
                    sender,
                );
                row.append(&app_label);
                row.append(&launch);
                widgets.apps.append(&row);
            }
        }
    }

    fn refresh_snapshot(&mut self) {
        match self.app.try_borrow() {
            Ok(app) => self.snapshot = Snapshot::from_controller(&app),
            Err(_) => crate::shell_log!("controller busy during snapshot refresh"),
        }
    }

    fn quit(&mut self) {
        match self.app.try_borrow_mut() {
            Ok(mut app) => app.shutdown_all(),
            Err(_) => crate::shell_log!("controller busy; shutdown skipped"),
        }
        self.window.close();
    }

    fn present(&self) {
        self.window.unminimize();
        self.window.present();
    }

    fn handle_tray_action(&mut self) {
        let action = self.tray_actions.swap(TRAY_ACTION_NONE, Ordering::Relaxed);
        match action {
            TRAY_ACTION_OPEN => self.present(),
            TRAY_ACTION_TOGGLE => dispatch_tray_toggle(&self.app),
            TRAY_ACTION_QUIT => self.quit(),
            _ => {}
        }
    }

    fn update_hint(&mut self, now: Duration) {
        if let Some(target) = self.hint_target
            && self.hint.observe(Some(target), now).is_some()
        {
            self.hint_visible = Some(target);
        }
    }
}

impl SimpleComponent for LinuxShell {
    type Init = ShellInit;
    type Input = Message;
    type Output = ();
    type Widgets = ShellWidgets;
    type Root = adw::ApplicationWindow;

    fn init_root() -> Self::Root {
        adw::ApplicationWindow::builder()
            .title(crate::launcher::LAUNCHER_WINDOW_TITLE)
            .default_width(WINDOW_WIDTH)
            .default_height(WINDOW_HEIGHT)
            .resizable(false)
            .build()
    }

    fn init(
        init: Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        let tray_actions = Arc::new(AtomicU8::new(TRAY_ACTION_NONE));
        let tray_label = match init.app.try_borrow() {
            Ok(app) => app.tray_label(),
            Err(_) => "Start Serapis",
        };
        let (tray, tray_toggle) = match build_tray(Arc::clone(&tray_actions), tray_label) {
            Ok((tray, toggle)) => (Some(tray), Some(toggle)),
            Err(error) => {
                crate::shell_log!("system tray unavailable: {error}");
                (None, None)
            }
        };
        let snapshot = match init.app.try_borrow() {
            Ok(app) => Snapshot::from_controller(&app),
            Err(_) => {
                crate::shell_log!("controller busy during startup snapshot");
                Snapshot::default()
            }
        };
        let close_app = Rc::clone(&init.app);
        root.connect_close_request(move |_| {
            match close_app.try_borrow_mut() {
                Ok(mut app) => app.shutdown_all(),
                Err(_) => crate::shell_log!("controller busy; shutdown skipped"),
            }
            gtk::glib::Propagation::Proceed
        });
        let minimize_window = root.clone();
        root.connect_realize(move |window| {
            let Some(surface) = window.surface() else {
                return;
            };
            let Ok(toplevel) = surface.downcast::<gtk::gdk::Toplevel>() else {
                return;
            };
            let weak = minimize_window.downgrade();
            toplevel.connect_state_notify(move |toplevel| {
                if toplevel
                    .state()
                    .contains(gtk::gdk::ToplevelState::MINIMIZED)
                    && let Some(window) = weak.upgrade()
                {
                    window.set_visible(false);
                }
            });
        });
        let widgets = build_widgets(&root, &snapshot, &sender);
        let tick_sender = sender.clone();
        let tick = Some(gtk::glib::timeout_add_local(TICK_INTERVAL, move || {
            tick_sender.input(Message::Tick);
            gtk::glib::ControlFlow::Continue
        }));
        let model = Self {
            app: init.app,
            ui_wake: init.ui_wake,
            window: root,
            snapshot,
            hint: DelayedHover::new(DEFAULT_HOVER_HINT_DELAY),
            hint_target: None,
            hint_visible: None,
            epoch: Instant::now(),
            tray_actions,
            tray,
            tray_toggle,
            tray_label,
            tick,
        };
        let mut parts = ComponentParts { model, widgets };
        parts.model.render(&mut parts.widgets, &sender);
        parts
    }

    fn update(&mut self, message: Self::Input, _sender: ComponentSender<Self>) {
        match message {
            Message::Tick => {
                let _ = self.ui_wake.take();
                self.handle_tray_action();
                let (snapshot, effects, tray_label) = match self.app.try_borrow_mut() {
                    Ok(mut app) => {
                        let effects = app.tick(None);
                        let tray_label = app.tray_label();
                        (Snapshot::from_controller(&app), effects, tray_label)
                    }
                    Err(_) => {
                        crate::shell_log!("controller busy during UI tick");
                        return;
                    }
                };
                for effect in effects {
                    match effect {
                        IpcUiEffect::ShowLauncher => self.present(),
                    }
                }
                if tray_label != self.tray_label {
                    self.tray_label = tray_label;
                    if let Some(toggle) = &self.tray_toggle {
                        toggle.set_text(tray_label);
                    }
                }
                let now = self.epoch.elapsed();
                self.update_hint(now);
                self.snapshot = snapshot;
            }
            Message::Intent(intent) => {
                dispatch_intent(&self.app, intent);
                self.refresh_snapshot();
            }
            Message::DismissError => {
                if let Ok(mut app) = self.app.try_borrow_mut() {
                    app.launcher.dismiss_error_dialog();
                    app.wake.wake();
                }
                self.refresh_snapshot();
            }
            Message::HintEnter(target) => {
                let now = self.epoch.elapsed();
                self.hint_target = Some(target);
                self.hint_visible = None;
                if self.hint.observe(Some(target), now).is_some() {
                    self.hint_visible = Some(target);
                }
            }
            Message::HintLeave => {
                self.hint_target = None;
                self.hint_visible = None;
                self.hint.observe(None, self.epoch.elapsed());
            }
        }
    }

    fn update_view(&self, widgets: &mut Self::Widgets, sender: ComponentSender<Self>) {
        self.render(widgets, &sender);
    }

    fn shutdown(&mut self, _widgets: &mut Self::Widgets, _output: relm4::Sender<Self::Output>) {
        self.tray = None;
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
    }
}

fn build_tray(
    actions: Arc<AtomicU8>,
    label: &str,
) -> Result<(tray_icon::TrayIcon, tray_icon::menu::MenuItem), String> {
    use tray_icon::menu::{IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, TrayIconBuilder};

    let menu = Menu::new();
    let open = MenuItem::with_id("open", "Open launcher", true, None);
    let toggle = MenuItem::with_id("toggle", label, true, None);
    let quit = MenuItem::with_id("quit", "Quit", true, None);
    let separator_one = PredefinedMenuItem::separator();
    let separator_two = PredefinedMenuItem::separator();
    let items: [&dyn IsMenuItem; 5] = [&open, &separator_one, &toggle, &separator_two, &quit];
    menu.append_items(&items)
        .map_err(|error| format!("cannot build tray menu: {error}"))?;

    let open_id = open.id().clone();
    let toggle_id = toggle.id().clone();
    let quit_id = quit.id().clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let action = if event.id == open_id {
            TRAY_ACTION_OPEN
        } else if event.id == toggle_id {
            TRAY_ACTION_TOGGLE
        } else if event.id == quit_id {
            TRAY_ACTION_QUIT
        } else {
            TRAY_ACTION_NONE
        };
        if action != TRAY_ACTION_NONE {
            actions.store(action, Ordering::Relaxed);
        }
    })));

    let icon = Icon::from_rgba(
        crate::brand::ICON_RGBA.to_vec(),
        crate::brand::ICON_WIDTH,
        crate::brand::ICON_HEIGHT,
    )
    .map_err(|error| format!("cannot create tray icon: {error}"))?;
    let tray = TrayIconBuilder::new()
        .with_tooltip(crate::launcher::LAUNCHER_WINDOW_TITLE)
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .build()
        .map_err(|error| format!("cannot start tray icon: {error}"))?;
    Ok((tray, toggle))
}
