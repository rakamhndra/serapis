//! Pure launcher state, parsers, and command specifications.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serapis_core::session::SessionRecord;
use serapis_core::state::State;

use crate::launcher_settings::LauncherMode;
use crate::shortcuts::app_user_model_id;

/// AppUserModelID shared by the Start Menu shortcut and the launcher's main window.
pub const LAUNCHER_APP_USER_MODEL_ID: &str = "Serapis.Launcher";

/// Main window title shared by `run_native` and the taskbar-identity lookup.
pub const LAUNCHER_WINDOW_TITLE: &str = "Serapis";

/// Command-line arguments accepted by the `serapis-shell` binary.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ShellArgs {
    pub launches: Vec<String>,
    pub data_dir: Option<PathBuf>,
    pub install_apk: Option<PathBuf>,
    pub setup: bool,
    pub setup_mode: Option<LauncherMode>,
    pub tray: bool,
    pub launch_app: Option<String>,
    pub launch_backend: Option<LauncherMode>,
}

/// Parse shell flags without touching the filesystem or starting a window.
pub fn parse_shell_args<I, S>(args: I) -> Result<ShellArgs, String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut parsed = ShellArgs::default();
    let mut launch_package: Option<String> = None;
    let mut launch_backend: Option<LauncherMode> = None;
    let accepted_backends = [LauncherMode::CustomAosp, LauncherMode::MyPhone];
    let mut args = args.into_iter().map(Into::into);
    while let Some(argument) = args.next() {
        match argument.to_string_lossy().as_ref() {
            "--launch" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--launch requires a package name".to_owned())?;
                parsed.launches.push(value.to_string_lossy().into_owned());
            }
            "--launch-app" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--launch-app requires a package name".to_owned())?;
                if launch_package.is_some() {
                    return Err("--launch-app may be given only once".to_owned());
                }
                let package = value.to_string_lossy().into_owned();
                app_user_model_id(&package).map_err(|error| {
                    format!("--launch-app package {package:?} is invalid: {error}")
                })?;
                launch_package = Some(package);
            }
            "--backend" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--backend requires a mode".to_owned())?;
                if launch_backend.is_some() {
                    return Err("--backend may be given only once".to_owned());
                }
                let raw = value.to_string_lossy();
                let mode = accepted_backends
                    .iter()
                    .copied()
                    .find(|mode| mode.as_str() == raw.as_ref())
                    .ok_or_else(|| {
                        let accepted = accepted_backends
                            .iter()
                            .map(|mode| mode.as_str())
                            .collect::<Vec<_>>()
                            .join(" or ");
                        format!("--backend must be {accepted}, got {raw:?}")
                    })?;
                launch_backend = Some(mode);
            }
            "--data-dir" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--data-dir requires a path".to_owned())?;
                parsed.data_dir = Some(PathBuf::from(value));
            }
            "--install-apk" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--install-apk requires an APK path".to_owned())?;
                parsed.install_apk = Some(PathBuf::from(value));
            }
            "--setup" => {
                parsed.setup = true;
            }
            "--setup-mode" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--setup-mode requires a mode".to_owned())?;
                if parsed.setup_mode.is_some() {
                    return Err("--setup-mode may be given only once".to_owned());
                }
                let raw = value.to_string_lossy();
                let mode = LauncherMode::parse(&raw).ok_or_else(|| {
                    let accepted = accepted_backends
                        .iter()
                        .map(|mode| mode.as_str())
                        .collect::<Vec<_>>()
                        .join(" or ");
                    format!("--setup-mode must be {accepted}, got {raw:?}")
                })?;
                parsed.setup_mode = Some(mode);
            }
            "--tray" => {
                parsed.tray = true;
            }
            other => return Err(format!("unrecognized argument: {other}")),
        }
    }
    if parsed.setup && parsed.install_apk.is_some() {
        return Err("--setup and --install-apk are mutually exclusive".to_owned());
    }
    if parsed.setup_mode.is_some() && !parsed.setup {
        return Err("--setup-mode requires --setup".to_owned());
    }
    if parsed.tray
        && (parsed.setup
            || parsed.setup_mode.is_some()
            || parsed.install_apk.is_some()
            || !parsed.launches.is_empty()
            || launch_package.is_some())
    {
        return Err(
            "--tray cannot be combined with --launch, --launch-app, --setup, --install-apk, or --setup-mode"
                .to_owned(),
        );
    }
    if launch_package.is_some()
        && (parsed.setup || parsed.install_apk.is_some() || !parsed.launches.is_empty())
    {
        return Err(
            "--launch-app cannot be combined with --launch, --setup, or --install-apk".to_owned(),
        );
    }
    if launch_backend.is_some() && launch_package.is_none() {
        return Err("--backend requires --launch-app".to_owned());
    }
    parsed.launch_app = launch_package;
    parsed.launch_backend = launch_backend;
    Ok(parsed)
}

/// The coarse session phase shown by the launcher status card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LauncherPhase {
    #[default]
    Stopped,
    Booting,
    Ready,
    Error,
}

impl LauncherPhase {
    /// Map the supervisor state file to the launcher's status card.
    pub fn from_record(record: Option<&SessionRecord>) -> Self {
        match record.map(|record| record.state) {
            None | Some(State::Unprovisioned | State::Cold | State::ShuttingDown) => Self::Stopped,
            Some(State::Provisioning | State::Booting | State::Restarting) => Self::Booting,
            Some(State::Ready | State::Dozing) => Self::Ready,
            Some(State::Failed) => Self::Error,
        }
    }

    /// Human-readable status card label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Stopped => "Stopped",
            Self::Booting => "Booting",
            Self::Ready => "Ready",
            Self::Error => "Error",
        }
    }
}

/// In-flight launcher jobs used to disable conflicting actions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LauncherBusy {
    pub start_stop: bool,
    pub apps: bool,
    pub install: bool,
    pub diagnostics: bool,
    pub preflight: bool,
}

/// Which launcher actions are currently enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionAvailability {
    pub start: bool,
    pub stop: bool,
    pub collect_diagnostics: bool,
    pub open_data_folder: bool,
    pub list_apps: bool,
    pub install_apk: bool,
    pub launch_app: bool,
}

/// Decide action enablement from the session phase, recorded PID, and busy flags.
pub fn action_availability(
    phase: LauncherPhase,
    has_pid: bool,
    busy: &LauncherBusy,
) -> ActionAvailability {
    let in_session = phase != LauncherPhase::Stopped;
    ActionAvailability {
        start: matches!(phase, LauncherPhase::Stopped | LauncherPhase::Error) && !busy.start_stop,
        stop: in_session && has_pid && !busy.start_stop,
        collect_diagnostics: !busy.diagnostics,
        open_data_folder: true,
        list_apps: phase == LauncherPhase::Ready && !busy.apps,
        install_apk: phase == LauncherPhase::Ready && !busy.install,
        launch_app: phase == LauncherPhase::Ready,
    }
}

/// One parsed preflight check line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightCheck {
    pub level: PreflightLevel,
    pub name: String,
    pub detail: String,
}

/// Severity tags printed by `preflight-windows.ps1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreflightLevel {
    Pass,
    Warn,
    Fail,
}

/// Parsed output of the existing preflight script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightSummary {
    pub available: bool,
    pub checks: Vec<PreflightCheck>,
    pub passed: usize,
    pub warnings: usize,
    pub failed: usize,
    pub error: Option<String>,
}

impl PreflightSummary {
    /// Parse the script's fixed-column `PASS`/`WARN`/`FAIL` lines, accepting CRLF or LF.
    pub fn parse(output: &str) -> Self {
        let checks: Vec<PreflightCheck> = output.lines().filter_map(parse_preflight_line).collect();
        let passed = checks
            .iter()
            .filter(|check| check.level == PreflightLevel::Pass)
            .count();
        let warnings = checks
            .iter()
            .filter(|check| check.level == PreflightLevel::Warn)
            .count();
        let failed = checks
            .iter()
            .filter(|check| check.level == PreflightLevel::Fail)
            .count();
        if checks.is_empty() {
            return Self::unavailable("no preflight checks found in script output");
        }
        Self {
            available: true,
            checks,
            passed,
            warnings,
            failed,
            error: None,
        }
    }

    /// Build a summary for a missing script or a non-Windows host.
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            available: false,
            checks: Vec::new(),
            passed: 0,
            warnings: 0,
            failed: 0,
            error: Some(reason.into()),
        }
    }
}

fn parse_preflight_line(line: &str) -> Option<PreflightCheck> {
    let line = line.trim_end_matches('\r');
    let mut characters = line.chars();
    let tag: String = characters.by_ref().take(4).collect();
    if characters.next() != Some(' ') {
        return None;
    }
    let level = match tag.as_str() {
        "PASS" => PreflightLevel::Pass,
        "WARN" => PreflightLevel::Warn,
        "FAIL" => PreflightLevel::Fail,
        _ => return None,
    };
    let rest: String = characters.collect();
    let name: String = rest.chars().take(26).collect::<String>().trim().to_owned();
    if name.is_empty() {
        return None;
    }
    let detail: String = rest.chars().skip(27).collect::<String>().trim().to_owned();
    Some(PreflightCheck {
        level,
        name,
        detail,
    })
}

/// Parse `serapis app list --json` output into sorted package names.
pub fn parse_app_list(stdout: &str) -> Result<Vec<String>, String> {
    let outer: serde_json::Value = serde_json::from_str(stdout.trim())
        .map_err(|error| format!("invalid app list JSON: {error}"))?;
    let value = match outer {
        serde_json::Value::String(inner) => serde_json::from_str(&inner)
            .map_err(|error| format!("invalid app list JSON string: {error}"))?,
        other => other,
    };
    let packages = value
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "the app list has no packages array".to_owned())?;
    let mut result = Vec::with_capacity(packages.len());
    for package in packages {
        let Some(name) = package.as_str() else {
            return Err("the app list contains a non-string package".to_owned());
        };
        if !name.is_empty() {
            result.push(name.to_owned());
        }
    }
    Ok(result)
}

/// Parsed `serapis logs collect --json` result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticsOutput {
    pub output: PathBuf,
    pub files: u64,
    pub stored_bytes: u64,
    pub archive_bytes: u64,
}

/// Parse the saved archive path and counts from `serapis logs collect --json`.
pub fn parse_diagnostics_output(stdout: &str) -> Result<DiagnosticsOutput, String> {
    let value: serde_json::Value = serde_json::from_str(stdout.trim())
        .map_err(|error| format!("invalid diagnostics JSON: {error}"))?;
    let output = value
        .get("output")
        .and_then(serde_json::Value::as_str)
        .filter(|path| !path.is_empty())
        .ok_or_else(|| "diagnostics output has no archive path".to_owned())?;
    Ok(DiagnosticsOutput {
        output: PathBuf::from(output),
        files: value
            .get("files")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        stored_bytes: value
            .get("stored_bytes")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
        archive_bytes: value
            .get("archive_bytes")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
    })
}

/// Sibling CLI commands launched by the launcher worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherCommand {
    Start,
    Stop,
    AppList,
    LogsCollect,
    InstallApk(PathBuf),
}

/// Complete specification for one sibling CLI invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliCommandSpec {
    pub args: Vec<OsString>,
    pub working_dir: Option<PathBuf>,
}

/// Build the documented CLI arguments for one launcher action.
pub fn cli_command_spec(
    command: &LauncherCommand,
    data_dir: &Path,
) -> Result<CliCommandSpec, String> {
    if data_dir.as_os_str().is_empty() {
        return Err("data directory must not be empty".to_owned());
    }
    let mut args = vec![
        OsString::from("--data-dir"),
        data_dir.as_os_str().to_os_string(),
    ];
    let working_dir = match command {
        LauncherCommand::Start => {
            push_args(&mut args, &["session", "start", "--json"]);
            None
        }
        LauncherCommand::Stop => {
            push_args(&mut args, &["session", "stop", "--json"]);
            None
        }
        LauncherCommand::AppList => {
            push_args(&mut args, &["app", "list", "--json"]);
            None
        }
        LauncherCommand::LogsCollect => {
            push_args(&mut args, &["logs", "collect", "--json"]);
            Some(data_dir.to_path_buf())
        }
        LauncherCommand::InstallApk(apk) => {
            if apk.as_os_str().is_empty() {
                return Err("APK path must not be empty".to_owned());
            }
            args.push(OsString::from("app"));
            args.push(OsString::from("install"));
            args.push(apk.as_os_str().to_os_string());
            args.push(OsString::from("--json"));
            None
        }
    };
    Ok(CliCommandSpec { args, working_dir })
}

fn push_args(arguments: &mut Vec<OsString>, values: &[&str]) {
    arguments.extend(values.iter().map(OsString::from));
}

/// Host platform used to choose the folder-opening program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetOs {
    Windows,
    MacOs,
    Linux,
}

/// Program and arguments that open a folder in the host file manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderOpenSpec {
    pub program: String,
    pub args: Vec<OsString>,
}

/// Choose the folder-opening command for a target OS without spawning it.
pub fn folder_open_command(target: TargetOs, path: &Path) -> FolderOpenSpec {
    let program = match target {
        TargetOs::Windows => "explorer.exe",
        TargetOs::MacOs => "open",
        TargetOs::Linux => "xdg-open",
    };
    FolderOpenSpec {
        program: program.to_owned(),
        args: vec![path.as_os_str().to_os_string()],
    }
}

/// Return the current host target for folder opening.
pub fn current_target_os() -> TargetOs {
    if cfg!(windows) {
        TargetOs::Windows
    } else if cfg!(target_os = "macos") {
        TargetOs::MacOs
    } else {
        TargetOs::Linux
    }
}

/// Accept `.apk` paths in any letter case, matching the drag-and-drop filter.
pub fn is_apk_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("apk"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_and_lf_produce_the_same_preflight_summary() {
        let sample =
            "PASS os                         WSL host\nFAIL disk free >= 20 GB        too little\n";
        assert_eq!(
            PreflightSummary::parse(sample),
            PreflightSummary::parse(&sample.replace('\n', "\r\n"))
        );
    }

    #[test]
    fn empty_data_dir_is_rejected_before_spawning() {
        assert!(cli_command_spec(&LauncherCommand::Start, Path::new("")).is_err());
        assert!(
            cli_command_spec(
                &LauncherCommand::InstallApk(PathBuf::new()),
                Path::new("data")
            )
            .is_err()
        );
    }

    #[test]
    fn launcher_app_user_model_id_is_explicit() {
        assert_eq!(LAUNCHER_APP_USER_MODEL_ID, "Serapis.Launcher");
    }

    #[test]
    fn the_installer_script_uses_the_same_launcher_aumid() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/windows/serapis.nsi");
        let script = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert!(script.contains(&format!("\"{LAUNCHER_APP_USER_MODEL_ID}\"")));
    }

    #[test]
    fn install_apk_argument_is_parsed() {
        let parsed = parse_shell_args(["--install-apk", "samples/app.apk"]).unwrap();
        assert_eq!(parsed.install_apk, Some(PathBuf::from("samples/app.apk")));
        assert!(parsed.launches.is_empty());
        assert!(parsed.data_dir.is_none());
    }

    #[test]
    fn missing_install_apk_value_is_an_error() {
        let error = parse_shell_args(["--install-apk"]).unwrap_err();
        assert!(error.contains("--install-apk"), "{error}");
    }

    #[test]
    fn no_install_apk_flag_leaves_the_prefill_empty() {
        let parsed = parse_shell_args(["--launch", "com.example"]).unwrap();
        assert_eq!(parsed.install_apk, None);
        assert_eq!(parsed.launches, vec!["com.example".to_owned()]);
    }

    #[test]
    fn unknown_shell_argument_is_rejected() {
        let error = parse_shell_args(["--install_apk", "samples/app.apk"]).unwrap_err();
        assert!(error.contains("unrecognized argument"), "{error}");
    }

    #[test]
    fn setup_mode_is_parsed_for_both_modes() {
        let aosp = parse_shell_args(["--setup", "--setup-mode", "custom_aosp"]).unwrap();
        assert!(aosp.setup);
        assert_eq!(aosp.setup_mode, Some(LauncherMode::CustomAosp));

        let phone = parse_shell_args(["--setup-mode", "my_phone", "--setup"]).unwrap();
        assert!(phone.setup);
        assert_eq!(phone.setup_mode, Some(LauncherMode::MyPhone));

        let plain = parse_shell_args(["--setup"]).unwrap();
        assert_eq!(plain.setup_mode, None);
    }

    #[test]
    fn setup_mode_rejects_invalid_duplicate_missing_and_bare_forms() {
        let invalid = parse_shell_args(["--setup", "--setup-mode", "bogus"]).unwrap_err();
        assert!(invalid.contains("--setup-mode"), "{invalid}");

        let duplicate = parse_shell_args([
            "--setup",
            "--setup-mode",
            "custom_aosp",
            "--setup-mode",
            "my_phone",
        ])
        .unwrap_err();
        assert!(duplicate.contains("only once"), "{duplicate}");

        let missing = parse_shell_args(["--setup", "--setup-mode"]).unwrap_err();
        assert!(missing.contains("requires a mode"), "{missing}");

        let without_setup = parse_shell_args(["--setup-mode", "my_phone"]).unwrap_err();
        assert!(
            without_setup.contains("requires --setup"),
            "{without_setup}"
        );
    }

    #[test]
    fn tray_flag_is_parsed_alone_and_rejected_with_other_requests() {
        let tray = parse_shell_args(["--tray"]).unwrap();
        assert!(tray.tray);
        assert!(!tray.setup);
        assert!(parse_shell_args(["--tray", "--data-dir", "data"]).is_ok());
        assert!(!parse_shell_args(Vec::<String>::new()).unwrap().tray);

        for args in [
            vec!["--tray", "--setup"],
            vec!["--tray", "--setup", "--setup-mode", "my_phone"],
            vec!["--tray", "--install-apk", "app.apk"],
            vec!["--tray", "--launch", "com.example"],
            vec!["--tray", "--launch-app", "com.example"],
            vec![
                "--tray",
                "--backend",
                "my_phone",
                "--launch-app",
                "com.example",
            ],
        ] {
            let error = parse_shell_args(args).unwrap_err();
            assert!(error.contains("--tray cannot be combined"), "{error}");
        }
    }
}
