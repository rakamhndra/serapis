use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serapis_core::session::SessionRecord;
use serapis_core::state::State;
use serapis_shell::launcher::{
    ActionAvailability, CliCommandSpec, DiagnosticsOutput, FolderOpenSpec, LauncherBusy,
    LauncherCommand, LauncherPhase, PreflightCheck, PreflightLevel, PreflightSummary, TargetOs,
    action_availability, cli_command_spec, folder_open_command, is_apk_path, parse_app_list,
    parse_diagnostics_output, parse_shell_args,
};
use serapis_shell::launcher_settings::LauncherMode;

fn record(state: State) -> SessionRecord {
    SessionRecord::now(state, 4242)
}

fn expected_args(data_dir: &Path, rest: &[&str]) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--data-dir"),
        data_dir.as_os_str().to_os_string(),
    ];
    args.extend(rest.iter().map(OsString::from));
    args
}

#[test]
fn session_phase_maps_every_state_and_missing_record() {
    assert_eq!(LauncherPhase::from_record(None), LauncherPhase::Stopped);
    for state in [State::Unprovisioned, State::Cold, State::ShuttingDown] {
        assert_eq!(
            LauncherPhase::from_record(Some(&record(state))),
            LauncherPhase::Stopped,
            "{state:?}"
        );
    }
    for state in [State::Provisioning, State::Booting, State::Restarting] {
        assert_eq!(
            LauncherPhase::from_record(Some(&record(state))),
            LauncherPhase::Booting,
            "{state:?}"
        );
    }
    for state in [State::Ready, State::Dozing] {
        assert_eq!(
            LauncherPhase::from_record(Some(&record(state))),
            LauncherPhase::Ready,
            "{state:?}"
        );
    }
    assert_eq!(
        LauncherPhase::from_record(Some(&record(State::Failed))),
        LauncherPhase::Error
    );
    assert_eq!(LauncherPhase::Stopped.label(), "Stopped");
    assert_eq!(LauncherPhase::Booting.label(), "Booting");
    assert_eq!(LauncherPhase::Ready.label(), "Ready");
    assert_eq!(LauncherPhase::Error.label(), "Error");
}

#[test]
fn action_enablement_matches_session_phase_and_busy_state() {
    let idle = LauncherBusy::default();

    let stopped = action_availability(LauncherPhase::Stopped, false, &idle);
    assert!(stopped.start);
    assert!(!stopped.stop);
    assert!(stopped.collect_diagnostics);
    assert!(stopped.open_data_folder);
    assert!(!stopped.list_apps);
    assert!(!stopped.install_apk);
    assert!(!stopped.launch_app);

    let booting = action_availability(LauncherPhase::Booting, true, &idle);
    assert!(!booting.start);
    assert!(booting.stop);
    assert!(booting.collect_diagnostics);
    assert!(booting.open_data_folder);
    assert!(!booting.list_apps);
    assert!(!booting.install_apk);
    assert!(!booting.launch_app);

    let ready = action_availability(LauncherPhase::Ready, true, &idle);
    assert!(!ready.start);
    assert!(ready.stop);
    assert!(ready.collect_diagnostics);
    assert!(ready.open_data_folder);
    assert!(ready.list_apps);
    assert!(ready.install_apk);
    assert!(ready.launch_app);

    let error = action_availability(LauncherPhase::Error, true, &idle);
    assert!(error.start);
    assert!(error.stop);
    assert!(error.collect_diagnostics);
    assert!(error.open_data_folder);
    assert!(!error.list_apps);
    assert!(!error.install_apk);
    assert!(!error.launch_app);

    let error_without_pid = action_availability(LauncherPhase::Error, false, &idle);
    assert!(error_without_pid.start);
    assert!(!error_without_pid.stop);

    let busy = LauncherBusy {
        start_stop: true,
        apps: true,
        install: true,
        diagnostics: true,
        preflight: true,
    };
    let busy_ready = action_availability(LauncherPhase::Ready, true, &busy);
    assert!(!busy_ready.start);
    assert!(!busy_ready.stop);
    assert!(!busy_ready.list_apps);
    assert!(!busy_ready.install_apk);
    assert!(!busy_ready.collect_diagnostics);
    assert!(busy_ready.open_data_folder);
}

#[test]
fn preflight_summary_parses_pass_warn_fail_with_crlf() {
    let lines = [
        format!("{:<4} {:<26} {}", "PASS", "os", "Windows build 19045, x64"),
        format!(
            "{:<4} {:<26} {}",
            "WARN", "tool: rustup", "not found (not needed to run the alpha)"
        ),
        format!(
            "{:<4} {:<26} {}",
            "FAIL", "disk free >= 20 GB", "1.0 GB free on the target volume"
        ),
        "preflight OK (1 developer check not found)".to_owned(),
    ];
    let output = format!(
        "{}\r\n{}\r\n{}\r\n{}\r\n",
        lines[0], lines[1], lines[2], lines[3]
    );

    let summary = PreflightSummary::parse(&output);
    assert!(summary.available, "{summary:?}");
    assert_eq!(summary.passed, 1);
    assert_eq!(summary.warnings, 1);
    assert_eq!(summary.failed, 1);
    assert_eq!(summary.checks.len(), 3);
    assert_eq!(summary.checks[0].level, PreflightLevel::Pass);
    assert_eq!(summary.checks[0].name, "os");
    assert_eq!(summary.checks[0].detail, "Windows build 19045, x64");
    assert_eq!(summary.checks[1].level, PreflightLevel::Warn);
    assert_eq!(summary.checks[1].name, "tool: rustup");
    assert_eq!(summary.checks[2].level, PreflightLevel::Fail);
    assert_eq!(summary.checks[2].name, "disk free >= 20 GB");
    assert_eq!(summary.checks[2].detail, "1.0 GB free on the target volume");
}

#[test]
fn preflight_summary_reports_missing_script_as_unavailable() {
    let summary = PreflightSummary::unavailable("preflight script not found");
    assert!(!summary.available);
    assert!(summary.checks.is_empty());
    assert_eq!(summary.passed, 0);
    assert_eq!(summary.warnings, 0);
    assert_eq!(summary.failed, 0);
    assert!(
        summary
            .error
            .as_deref()
            .is_some_and(|error| error.contains("not found"))
    );

    let empty = PreflightSummary::parse("");
    assert!(!empty.available);
    assert!(empty.error.is_some());
}

#[test]
fn app_list_parser_reads_packages_and_rejects_invalid_json() {
    assert_eq!(
        parse_app_list("{\"packages\":[\"com.example.a\",\"com.example.b\"]}\n").unwrap(),
        vec!["com.example.a".to_owned(), "com.example.b".to_owned()]
    );
    assert_eq!(
        parse_app_list("\"{\\\"packages\\\":[\\\"quoted.package\\\"]}\"").unwrap(),
        vec!["quoted.package".to_owned()]
    );
    assert!(parse_app_list("").is_err());
    assert!(parse_app_list("{ not json").is_err());
    assert!(parse_app_list("{\"packages\":[1]}").is_err());
    assert!(parse_app_list("{}").is_err());
}

#[test]
fn launcher_cli_commands_use_documented_arguments() {
    let data = PathBuf::from("data");
    let cases = [
        (
            LauncherCommand::Start,
            expected_args(&data, &["session", "start", "--json"]),
        ),
        (
            LauncherCommand::Stop,
            expected_args(&data, &["session", "stop", "--json"]),
        ),
        (
            LauncherCommand::AppList,
            expected_args(&data, &["app", "list", "--json"]),
        ),
    ];
    for (command, expected) in cases {
        let spec = cli_command_spec(&command, &data).unwrap();
        assert_eq!(spec.args, expected, "{command:?}");
        assert_eq!(spec.working_dir, None, "{command:?}");
    }

    let install = cli_command_spec(
        &LauncherCommand::InstallApk(PathBuf::from("app.apk")),
        &data,
    )
    .unwrap();
    assert_eq!(
        install.args,
        expected_args(&data, &["app", "install", "app.apk", "--json"])
    );
    assert_eq!(install.working_dir, None);
}

#[test]
fn collect_diagnostics_uses_data_directory_as_working_directory() {
    let data = PathBuf::from("data");
    let spec = cli_command_spec(&LauncherCommand::LogsCollect, &data).unwrap();
    assert_eq!(
        spec.args,
        expected_args(&data, &["logs", "collect", "--json"])
    );
    assert_eq!(spec.working_dir, Some(data));
}

#[test]
fn diagnostics_output_parser_reads_saved_archive_path() {
    let parsed = parse_diagnostics_output(
        r#"{"output":"serapis-diag.zip","files":4,"stored_bytes":90,"archive_bytes":1768}"#,
    )
    .unwrap();
    assert_eq!(parsed.output, PathBuf::from("serapis-diag.zip"));
    assert_eq!(parsed.files, 4);
    assert_eq!(parsed.stored_bytes, 90);
    assert_eq!(parsed.archive_bytes, 1768);

    assert!(parse_diagnostics_output("not json").is_err());
    assert!(parse_diagnostics_output(r#"{"files":4}"#).is_err());
    assert!(parse_diagnostics_output(r#"{"output":""}"#).is_err());
}

#[test]
fn open_data_folder_selects_the_platform_command() {
    let path = PathBuf::from("data");
    let expected_arg = path.as_os_str().to_os_string();
    let cases = [
        (TargetOs::Windows, "explorer.exe"),
        (TargetOs::MacOs, "open"),
        (TargetOs::Linux, "xdg-open"),
    ];
    for (target, program) in cases {
        let spec = folder_open_command(target, &path);
        assert_eq!(spec.program, program, "{target:?}");
        assert_eq!(spec.args, vec![expected_arg.clone()], "{target:?}");
    }
}

#[test]
fn apk_drop_accepts_mixed_case_extension() {
    assert!(is_apk_path(Path::new("app.apk")));
    assert!(is_apk_path(Path::new("APP.APK")));
    assert!(is_apk_path(Path::new("bundle.App.Apk")));
    assert!(!is_apk_path(Path::new("app.apks")));
    assert!(!is_apk_path(Path::new("app")));
    assert!(!is_apk_path(Path::new("apk")));
}

#[test]
fn launcher_settings_keep_logs_hidden_by_default() {
    let view = serapis_shell::launcher_state::LauncherView::default();
    assert!(!view.show_logs);
}

#[test]
fn launcher_command_and_state_types_are_send_and_debug() {
    fn assert_send_debug<T: Send + std::fmt::Debug>() {}
    fn assert_clone_eq_debug<T: Clone + PartialEq + Eq + std::fmt::Debug>() {}

    assert_clone_eq_debug::<LauncherPhase>();
    assert_clone_eq_debug::<LauncherBusy>();
    assert_clone_eq_debug::<ActionAvailability>();
    assert_clone_eq_debug::<PreflightLevel>();
    assert_clone_eq_debug::<PreflightCheck>();
    assert_clone_eq_debug::<PreflightSummary>();
    assert_clone_eq_debug::<DiagnosticsOutput>();
    assert_clone_eq_debug::<LauncherCommand>();
    assert_clone_eq_debug::<CliCommandSpec>();
    assert_clone_eq_debug::<TargetOs>();
    assert_clone_eq_debug::<FolderOpenSpec>();
    assert_send_debug::<LauncherCommand>();
    assert_send_debug::<CliCommandSpec>();
    assert_send_debug::<PreflightSummary>();
}

#[test]
fn shell_args_parse_setup_mode_and_tray_flags() {
    let setup = parse_shell_args(["--setup", "--setup-mode", "my_phone"]).unwrap();
    assert!(setup.setup);
    assert_eq!(setup.setup_mode, Some(LauncherMode::MyPhone));
    assert!(!setup.tray);

    let tray = parse_shell_args(["--tray"]).unwrap();
    assert!(tray.tray);
    assert!(!tray.setup);
    assert_eq!(tray.setup_mode, None);

    assert!(parse_shell_args(["--setup-mode", "my_phone"]).is_err());
    assert!(parse_shell_args(["--setup", "--setup-mode", "other"]).is_err());
    assert!(parse_shell_args(["--tray", "--setup"]).is_err());
}
