#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! The `serapis-shell` binary: open the management window and any requested task windows.

use std::process::ExitCode;

fn report_pre_gui(message: &str) {
    serapis_shell::shell_log!("{message}");
    #[cfg(all(windows, not(debug_assertions)))]
    serapis_shell::log_buffer::mirror_stderr(message);
}

#[cfg(any(windows, target_os = "linux"))]
struct ShellRun {
    app: serapis_shell::App,
    ui_wake: serapis_shell::wake::AtomicWake,
    start_hidden: bool,
}

#[cfg(any(windows, target_os = "linux"))]
enum Startup {
    Run(Box<ShellRun>),
    Exit(ExitCode),
}

#[cfg(any(windows, target_os = "linux"))]
fn prepare_shell() -> Startup {
    use std::sync::Arc;

    use serapis_shell::single_instance::{self, IpcCommand};
    use serapis_shell::wake::{AtomicWake, Wake, WakeSink};

    let parsed = match serapis_shell::launcher::parse_shell_args(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(error) => {
            report_pre_gui(&error);
            return Startup::Exit(ExitCode::from(2));
        }
    };
    let data_dir = parsed
        .data_dir
        .clone()
        .unwrap_or_else(serapis_cli::commands::default_data_dir);
    serapis_shell::log_buffer::set_log_file(data_dir.join("shell.log"));
    if let Some(path) = &parsed.install_apk
        && !serapis_shell::launcher::is_apk_path(path)
    {
        report_pre_gui(&format!("{} is not an APK", path.display()));
        return Startup::Exit(ExitCode::from(2));
    }
    let has_launch_request = !parsed.launches.is_empty() || parsed.launch_app.is_some();
    let command = if parsed.tray {
        None
    } else if has_launch_request {
        launch_forward_command(&parsed)
    } else if parsed.setup {
        // IPC Setup carries no mode yet; a running shell opens setup with its current mode.
        Some(IpcCommand::Setup)
    } else {
        match &parsed.install_apk {
            Some(path) => Some(IpcCommand::InstallApk(path.clone())),
            None => Some(IpcCommand::Focus),
        }
    };
    if !parsed.tray {
        if has_launch_request && command.is_none() {
            serapis_shell::shell_log!("skipping single-instance forward for --launch arguments");
        }
        if let Some(command) = &command {
            match single_instance::forward(
                single_instance::DEFAULT_PORTS,
                command,
                single_instance::IO_TIMEOUT,
            ) {
                Ok(Some(port)) => {
                    serapis_shell::shell_log!(
                        "forwarded request to running instance on port {port}"
                    );
                    return Startup::Exit(ExitCode::SUCCESS);
                }
                Ok(None) => {}
                Err(error) => {
                    report_pre_gui(&format!("cannot forward to running instance: {error}"));
                    return Startup::Exit(ExitCode::from(2));
                }
            }
        }
    }
    let claim = if parsed.tray {
        match single_instance::bind_first(single_instance::DEFAULT_PORTS) {
            Some((listener, port)) => single_instance::InstanceClaim::Bound(listener, port),
            None => {
                serapis_shell::shell_log!(
                    "tray instance already running; leaving the existing instance in charge"
                );
                return Startup::Exit(ExitCode::SUCCESS);
            }
        }
    } else {
        match (&command, has_launch_request) {
            (Some(command), false) => match single_instance::claim_or_bind(
                single_instance::DEFAULT_PORTS,
                command,
                single_instance::IO_TIMEOUT,
            ) {
                Ok(claim) => claim,
                Err(error) => {
                    report_pre_gui(&format!("cannot encode single-instance request: {error}"));
                    return Startup::Exit(ExitCode::from(2));
                }
            },
            _ => match single_instance::bind_first(single_instance::DEFAULT_PORTS) {
                Some((listener, port)) => single_instance::InstanceClaim::Bound(listener, port),
                None => single_instance::InstanceClaim::Exhausted,
            },
        }
    };
    let ipc_wake = Wake::deferred();
    let ui_wake = AtomicWake::new();
    let ui_sink: Arc<dyn WakeSink> = Arc::new(ui_wake.clone());
    if !ipc_wake.attach(ui_sink.clone()) {
        serapis_shell::shell_log!("single-instance wake sink already attached, keeping the first");
    }
    let ipc_receiver = match claim {
        single_instance::InstanceClaim::Bound(listener, port) => {
            serapis_shell::shell_log!("listening for single-instance IPC on 127.0.0.1:{port}");
            Some(single_instance::spawn_listener(listener, ipc_wake.clone()))
        }
        single_instance::InstanceClaim::Forwarded(port) => {
            serapis_shell::shell_log!("forwarded race winner on port {port}");
            return Startup::Exit(ExitCode::SUCCESS);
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
    let start_hidden = parsed.tray;
    let app = serapis_shell::window::App::with_ipc_receiver_setup_mode_and_launch(
        data_dir,
        parsed.launches,
        parsed.install_apk,
        ipc_receiver,
        parsed.setup,
        parsed.setup_mode,
        parsed.launch_app,
        parsed.launch_backend,
    );
    if !app.attach_wake(ui_sink) {
        serapis_shell::shell_log!("window wake sink already attached, keeping the first");
    }
    Startup::Run(Box::new(ShellRun {
        app,
        ui_wake,
        start_hidden,
    }))
}

#[cfg(any(windows, target_os = "linux"))]
fn finish_shell(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            report_pre_gui(&format!("shell exited with error: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn main() -> ExitCode {
    match prepare_shell() {
        Startup::Run(run) => {
            let ShellRun {
                app,
                ui_wake,
                start_hidden,
            } = *run;
            finish_shell(serapis_shell::window::windows_adapter::run(
                app,
                ui_wake,
                start_hidden,
            ))
        }
        Startup::Exit(code) => code,
    }
}

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    match prepare_shell() {
        Startup::Run(run) => {
            let ShellRun {
                app,
                ui_wake,
                start_hidden,
            } = *run;
            finish_shell(serapis_shell::window::linux_adapter::run(
                app,
                ui_wake,
                start_hidden,
            ))
        }
        Startup::Exit(code) => code,
    }
}

/// Local AOSP shortcut launches forward to a running instance; phone and plain launches bind first.
#[cfg(any(windows, target_os = "linux"))]
fn launch_forward_command(
    parsed: &serapis_shell::launcher::ShellArgs,
) -> Option<serapis_shell::single_instance::IpcCommand> {
    use serapis_shell::launcher_settings::LauncherMode;
    use serapis_shell::single_instance::IpcCommand;

    let package = parsed.launch_app.as_ref()?;
    if parsed.launches.is_empty() && !matches!(parsed.launch_backend, Some(LauncherMode::MyPhone)) {
        Some(IpcCommand::LaunchApp {
            package: package.clone(),
        })
    } else {
        None
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use serapis_shell::launcher::parse_shell_args;
    use serapis_shell::launcher_settings::LauncherMode;
    use serapis_shell::single_instance::IpcCommand;

    #[test]
    fn aosp_launch_app_requests_single_instance_forwarding() {
        for args in [
            vec!["--launch-app", "com.example.app"],
            vec![
                "--backend",
                "custom_aosp",
                "--launch-app",
                "com.example.app",
            ],
        ] {
            let parsed = parse_shell_args(args).expect("valid launch args");
            assert_eq!(
                launch_forward_command(&parsed),
                Some(IpcCommand::LaunchApp {
                    package: "com.example.app".to_owned()
                })
            );
        }
    }

    #[test]
    fn phone_and_plain_launch_requests_keep_binding_first() {
        let phone =
            parse_shell_args(["--backend", "my_phone", "--launch-app", "com.example.phone"])
                .expect("valid phone launch args");
        assert_eq!(phone.launch_backend, Some(LauncherMode::MyPhone));
        assert_eq!(launch_forward_command(&phone), None);

        let plain = parse_shell_args(["--launch", "com.example.app"]).expect("valid launch args");
        assert_eq!(launch_forward_command(&plain), None);
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() -> ExitCode {
    report_pre_gui("shell UI adapter is not attached yet");
    ExitCode::FAILURE
}
