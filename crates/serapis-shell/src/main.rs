#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! The `serapis-shell` binary: open the management window and any requested task windows.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use serapis_shell::single_instance::{self, IpcCommand};
use serapis_shell::wake::{Wake, WakeSink};

#[derive(Debug)]
struct EguiWakeSink(eframe::egui::Context);

impl WakeSink for EguiWakeSink {
    fn wake(&self) {
        self.0.request_repaint();
    }

    fn wake_after(&self, delay: Duration) {
        self.0.request_repaint_after(delay);
    }
}

fn report_pre_gui(message: &str) {
    serapis_shell::shell_log!("{message}");
    #[cfg(all(windows, not(debug_assertions)))]
    serapis_shell::log_buffer::mirror_stderr(message);
}

fn main() -> ExitCode {
    let parsed = match serapis_shell::launcher::parse_shell_args(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(error) => {
            report_pre_gui(&error);
            return ExitCode::from(2);
        }
    };
    let data_dir = parsed
        .data_dir
        .unwrap_or_else(serapis_cli::commands::default_data_dir);
    if let Some(path) = &parsed.install_apk {
        if !serapis_shell::launcher::is_apk_path(path) {
            report_pre_gui(&format!("{} is not an APK", path.display()));
            return ExitCode::from(2);
        }
    }
    let has_launch_request = !parsed.launches.is_empty() || parsed.launch_app.is_some();
    if has_launch_request {
        serapis_shell::shell_log!("skipping single-instance forward for --launch arguments");
    }
    let claim = if !has_launch_request {
        let command = if parsed.setup {
            IpcCommand::Setup
        } else {
            match &parsed.install_apk {
                Some(path) => IpcCommand::InstallApk(path.clone()),
                None => IpcCommand::Focus,
            }
        };
        match single_instance::forward(
            single_instance::DEFAULT_PORTS,
            &command,
            single_instance::IO_TIMEOUT,
        ) {
            Ok(Some(port)) => {
                serapis_shell::shell_log!("forwarded request to running instance on port {port}");
                return ExitCode::SUCCESS;
            }
            Ok(None) => {}
            Err(error) => {
                report_pre_gui(&format!("cannot forward to running instance: {error}"));
                return ExitCode::from(2);
            }
        }
        match single_instance::claim_or_bind(
            single_instance::DEFAULT_PORTS,
            &command,
            single_instance::IO_TIMEOUT,
        ) {
            Ok(claim) => claim,
            Err(error) => {
                report_pre_gui(&format!("cannot encode single-instance request: {error}"));
                return ExitCode::from(2);
            }
        }
    } else {
        match single_instance::bind_first(single_instance::DEFAULT_PORTS) {
            Some((listener, port)) => single_instance::InstanceClaim::Bound(listener, port),
            None => single_instance::InstanceClaim::Exhausted,
        }
    };
    let ipc_wake = Wake::deferred();
    let ipc_receiver = match claim {
        single_instance::InstanceClaim::Bound(listener, port) => {
            serapis_shell::shell_log!("listening for single-instance IPC on 127.0.0.1:{port}");
            Some(single_instance::spawn_listener(listener, ipc_wake.clone()))
        }
        single_instance::InstanceClaim::Forwarded(port) => {
            serapis_shell::shell_log!("forwarded race winner on port {port}");
            return ExitCode::SUCCESS;
        }
        single_instance::InstanceClaim::Exhausted => {
            serapis_shell::shell_log!("single-instance IPC disabled: all ports are occupied");
            None
        }
    };
    serapis_shell::shell_log!(
        "shell starting with {} initial launch(es) from {}",
        parsed.launches.len(),
        data_dir.display()
    );
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(serapis_shell::window::LAUNCHER_DEFAULT_SIZE)
            .with_min_inner_size(serapis_shell::window::LAUNCHER_MIN_SIZE)
            .with_icon(serapis_shell::brand::icon_data())
            .with_visible(false),
        ..Default::default()
    };
    let launches = parsed.launches;
    let install_apk = parsed.install_apk;
    let setup = parsed.setup;
    let launch_app = parsed.launch_app;
    let launch_backend = parsed.launch_backend;

    let result = eframe::run_native(
        serapis_shell::launcher::LAUNCHER_WINDOW_TITLE,
        options,
        Box::new(move |cc| {
            // Load the named Roboto families before the first pass; `set_fonts` activates at the
            // start of the next pass, so applying named-family styles inside `update` on frame one
            // would draw a heading before the families exist.
            serapis_shell::theme::install_fonts(&cc.egui_ctx);
            serapis_shell::theme::apply(&cc.egui_ctx, true);
            let wake_sink: Arc<dyn WakeSink> = Arc::new(EguiWakeSink(cc.egui_ctx.clone()));
            if !ipc_wake.attach(wake_sink.clone()) {
                serapis_shell::shell_log!(
                    "single-instance wake sink already attached, keeping the first"
                );
            }
            let app = serapis_shell::window::App::with_ipc_receiver_setup_and_launch(
                data_dir,
                launches,
                install_apk,
                ipc_receiver,
                setup,
                launch_app,
                launch_backend,
            );
            if !app.attach_wake(wake_sink) {
                serapis_shell::shell_log!("window wake sink already attached, keeping the first");
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            report_pre_gui(&format!("shell exited with error: {error}"));
            ExitCode::FAILURE
        }
    }
}
