//! Live ADB operations for the My Phone screen: devices, pairing, apps, and APK install.
//!
//! Every operation executes `adb` with argv only, a hidden console on Windows, and a bounded
//! timeout so a stuck server cannot block the launcher UI or its worker threads.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::phone_tools::{ToolKind, parse_host_port, resolve_tool_path, validate_pairing_code};

/// Maximum time for `adb devices`, `pm list packages`, `connect`, and `disconnect`.
pub const ADB_QUERY_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum time for `adb pair`, including the confirmation prompt on the phone.
pub const ADB_PAIR_TIMEOUT: Duration = Duration::from_secs(60);
/// Maximum time for one `adb install -r` request.
pub const ADB_INSTALL_TIMEOUT: Duration = Duration::from_secs(180);
/// Maximum time for one `adb pull` APK download.
pub const ADB_PULL_TIMEOUT: Duration = Duration::from_secs(120);
/// Maximum accepted base APK size for phone icon extraction.
pub const MAX_PULLED_APK_BYTES: u64 = 256 * 1024 * 1024;

const POLL_INTERVAL: Duration = Duration::from_millis(10);
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// Connection state reported by `adb devices -l`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdbDeviceState {
    Device,
    Unauthorized,
    Offline,
    Unknown,
}

/// How the host reaches one ADB device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdbTransport {
    Usb,
    Wireless,
}

/// One parsed line from `adb devices -l`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: AdbDeviceState,
    pub model: Option<String>,
    pub transport: AdbTransport,
}

impl AdbDevice {
    /// Whether the device is authorized and ready for shell and install commands.
    pub fn is_connected(&self) -> bool {
        self.state == AdbDeviceState::Device
    }

    /// Best display name available without another query.
    pub fn display_name(&self) -> &str {
        match self.model.as_deref() {
            Some(model) if !model.is_empty() => model,
            _ => &self.serial,
        }
    }
}

/// One user-installed Android package with a readable label derived from its package ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneApp {
    pub package: String,
    pub label: String,
}

/// Why an ADB operation did not produce a usable result.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AdbError {
    MissingAdb,
    InvalidInput(String),
    Spawn(String),
    Timeout,
    Failed(String),
}

impl fmt::Display for AdbError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingAdb => formatter.write_str("ADB missing"),
            Self::InvalidInput(message) => formatter.write_str(message),
            Self::Spawn(message) => write!(formatter, "cannot start adb: {message}"),
            Self::Timeout => formatter.write_str("ADB command timed out"),
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for AdbError {}

/// Resolve `adb` from the configured tools folder before `PATH`.
pub fn resolve_adb_path(custom_dir: Option<&Path>) -> Result<PathBuf, AdbError> {
    let path_env = std::env::var_os("PATH");
    resolve_tool_path(ToolKind::Adb, custom_dir, path_env.as_deref()).ok_or(AdbError::MissingAdb)
}

/// Parse `adb devices -l` output into devices, skipping headers and daemon notices.
pub fn parse_devices_output(output: &str) -> Vec<AdbDevice> {
    let mut devices = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with('*')
            || line.eq_ignore_ascii_case("List of devices attached")
        {
            continue;
        }
        let mut tokens = line.split_whitespace();
        let Some(serial) = tokens.next() else {
            continue;
        };
        let Some(state_token) = tokens.next() else {
            continue;
        };
        let state = match state_token {
            "device" => AdbDeviceState::Device,
            "unauthorized" => AdbDeviceState::Unauthorized,
            "offline" => AdbDeviceState::Offline,
            _ => AdbDeviceState::Unknown,
        };
        let model = tokens
            .find_map(|token| token.strip_prefix("model:"))
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let transport = if is_wireless_serial(serial) {
            AdbTransport::Wireless
        } else {
            AdbTransport::Usb
        };
        devices.push(AdbDevice {
            serial: serial.to_owned(),
            state,
            model,
            transport,
        });
    }
    devices
}

/// Parse `pm list packages` output into sorted, deduplicated apps with readable labels.
pub fn parse_pm_packages(output: &str) -> Vec<PhoneApp> {
    let mut packages = BTreeSet::new();
    for raw in output.lines() {
        let line = raw.trim();
        let Some(package) = line.strip_prefix("package:") else {
            continue;
        };
        if is_valid_package(package) {
            packages.insert(package.to_owned());
        }
    }
    packages
        .into_iter()
        .map(|package| {
            let label = display_label(&package);
            PhoneApp { package, label }
        })
        .collect()
}

fn is_wireless_serial(serial: &str) -> bool {
    if serial.starts_with("emulator-") {
        return false;
    }
    let Some((host, port)) = serial.rsplit_once(':') else {
        return false;
    };
    !host.is_empty() && !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_valid_package(package: &str) -> bool {
    !package.is_empty()
        && package.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

/// Readable label derived from a package identifier when no real label is available.
pub fn display_label(package: &str) -> String {
    let tail = package
        .rsplit('.')
        .next()
        .filter(|segment| !segment.is_empty())
        .unwrap_or(package);
    let words: Vec<String> = tail
        .split(['_', '-'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let mut label = first.to_uppercase().collect::<String>();
                    label.push_str(chars.as_str());
                    label
                }
                None => String::new(),
            }
        })
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() {
        package.to_owned()
    } else {
        words.join(" ")
    }
}

/// Parse `scrcpy --list-apps` output into package-to-label entries.
///
/// scrcpy prints `List of apps:` followed by ` * ` or ` - ` rows with the application label
/// padded to 30 columns and the package name; labels of 30 or more characters put the package
/// on a continuation line indented 30 columns after the marker.
pub fn parse_scrcpy_list_apps(output: &str) -> BTreeMap<String, String> {
    let lines: Vec<&str> = output.lines().collect();
    let mut labels = BTreeMap::new();
    let mut index = 0usize;
    while let Some(line) = lines.get(index) {
        index = index.saturating_add(1);
        let trimmed_start = line.trim_start_matches(' ');
        let rest = trimmed_start
            .strip_prefix("* ")
            .or_else(|| trimmed_start.strip_prefix("- "));
        let Some(rest) = rest else {
            continue;
        };
        let continuation = lines
            .get(index)
            .copied()
            .filter(|next| next.starts_with(' ') && is_package_token(next.trim()));
        let (label, package) = if let Some(next) = continuation {
            index = index.saturating_add(1);
            (rest.trim(), next.trim())
        } else {
            let Some((label, package)) = rest.rsplit_once(char::is_whitespace) else {
                continue;
            };
            (label.trim(), package)
        };
        if label.is_empty() || !is_package_token(package) {
            continue;
        }
        labels
            .entry(package.to_owned())
            .or_insert_with(|| label.to_owned());
    }
    labels
}

fn is_package_token(package: &str) -> bool {
    package.contains('.') && is_valid_package(package)
}

/// Replace heuristic labels with real labels from a `scrcpy --list-apps` map.
pub fn apply_scrcpy_labels(apps: &mut [PhoneApp], labels: &BTreeMap<String, String>) {
    for app in apps {
        if let Some(label) = labels.get(&app.package) {
            let trimmed = label.trim();
            if !trimmed.is_empty() {
                app.label = trimmed.to_owned();
            }
        }
    }
}

/// Parse `pm list packages` output and override labels with `scrcpy --list-apps` labels.
pub fn resolve_phone_apps(pm_output: &str, scrcpy_list_output: &str) -> Vec<PhoneApp> {
    let mut apps = parse_pm_packages(pm_output);
    let labels = parse_scrcpy_list_apps(scrcpy_list_output);
    apply_scrcpy_labels(&mut apps, &labels);
    apps
}

/// Parse `pm path <package>` output into APK paths in device order (base APK first).
pub fn parse_pm_path_output(output: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for raw in output.lines() {
        let Some(path) = raw.trim().strip_prefix("package:") else {
            continue;
        };
        let path = path.trim();
        if path.is_empty() || path.chars().any(|c| c.is_control()) {
            continue;
        }
        if !paths.iter().any(|existing| existing == path) {
            paths.push(path.to_owned());
        }
    }
    paths
}

fn select_base_apk(paths: &[String]) -> Option<&str> {
    paths.first().map(String::as_str)
}

/// Pull the base APK of one installed package into `temp_dir` and return its local path.
pub fn pull_apk_from_adb(
    adb_path: &Path,
    serial: &str,
    package: &str,
    temp_dir: &Path,
) -> Result<PathBuf, AdbError> {
    let serial = validate_serial(serial)?;
    crate::app_identity::validate_package(package)
        .map_err(|error| AdbError::InvalidInput(error.to_string()))?;

    let path_args = [
        OsString::from("-s"),
        OsString::from(serial),
        OsString::from("shell"),
        OsString::from("pm"),
        OsString::from("path"),
        OsString::from(package),
    ];
    let output = run_adb(adb_path, &path_args, ADB_QUERY_TIMEOUT)?;
    if !output.success {
        return Err(AdbError::Failed(detail_or(
            output.combined(),
            "adb package path lookup failed",
        )));
    }
    let paths = parse_pm_path_output(&output.stdout);
    let Some(remote) = select_base_apk(&paths) else {
        return Err(AdbError::Failed("package APK not found".to_owned()));
    };

    std::fs::create_dir_all(temp_dir)
        .map_err(|error| AdbError::Failed(format!("cannot create temp dir: {error}")))?;
    let local = temp_dir.join(format!("{package}.apk"));
    if local.exists() {
        std::fs::remove_file(&local)
            .map_err(|error| AdbError::Failed(format!("cannot replace temp APK: {error}")))?;
    }
    let pull_args = [
        OsString::from("-s"),
        OsString::from(serial),
        OsString::from("pull"),
        OsString::from(remote),
        local.as_os_str().to_os_string(),
    ];
    let output = match run_adb(adb_path, &pull_args, ADB_PULL_TIMEOUT) {
        Ok(output) => output,
        Err(error) => {
            cleanup_partial_pull(&local);
            return Err(error);
        }
    };
    if !output.success {
        cleanup_partial_pull(&local);
        return Err(AdbError::Failed(detail_or(
            output.combined(),
            "adb pull failed",
        )));
    }
    let metadata = match std::fs::metadata(&local) {
        Ok(metadata) => metadata,
        Err(error) => {
            cleanup_partial_pull(&local);
            return Err(AdbError::Failed(format!("pulled APK missing: {error}")));
        }
    };
    if metadata.len() == 0 {
        cleanup_partial_pull(&local);
        return Err(AdbError::Failed("pulled APK is empty".to_owned()));
    }
    if metadata.len() > MAX_PULLED_APK_BYTES {
        cleanup_partial_pull(&local);
        return Err(AdbError::Failed("pulled APK is too large".to_owned()));
    }
    Ok(local)
}

fn cleanup_partial_pull(path: &Path) {
    // Best-effort cleanup of a failed pull; the pull error is reported to the caller.
    if std::fs::remove_file(path).is_err() {
        // The temp directory owner can still remove a leftover partial file.
    }
}

/// List connected devices with `adb devices -l`.
pub fn list_devices(adb_path: &Path) -> Result<Vec<AdbDevice>, AdbError> {
    let args = [OsString::from("devices"), OsString::from("-l")];
    let output = run_adb(adb_path, &args, ADB_QUERY_TIMEOUT)?;
    if !output.success {
        return Err(AdbError::Failed(detail_or(
            output.combined(),
            "adb devices failed",
        )));
    }
    Ok(parse_devices_output(&output.stdout))
}

/// Pair with a phone using `adb pair <host:port> <code>`.
pub fn pair_device(adb_path: &Path, host_port: &str, code: &str) -> Result<String, AdbError> {
    let endpoint = endpoint_from_input(host_port)?;
    let code =
        validate_pairing_code(code).map_err(|error| AdbError::InvalidInput(error.to_string()))?;
    let args = [
        OsString::from("pair"),
        OsString::from(endpoint),
        OsString::from(code),
    ];
    let output = run_adb(adb_path, &args, ADB_PAIR_TIMEOUT)?;
    let combined = output.combined();
    if !output.success {
        return Err(AdbError::Failed(detail_or(combined, "adb pair failed")));
    }
    let lower = combined.to_ascii_lowercase();
    if lower.contains("failed")
        || lower.contains("error:")
        || lower.starts_with("error")
        || !lower.contains("paired")
    {
        return Err(AdbError::Failed(detail_or(combined, "adb pair failed")));
    }
    Ok(combined)
}

/// Connect to a wireless debugging endpoint with `adb connect <host:port>`.
pub fn connect_device(adb_path: &Path, host_port: &str) -> Result<String, AdbError> {
    let endpoint = endpoint_from_input(host_port)?;
    let args = [OsString::from("connect"), OsString::from(endpoint)];
    let output = run_adb(adb_path, &args, ADB_QUERY_TIMEOUT)?;
    let combined = output.combined();
    if !output.success {
        return Err(AdbError::Failed(detail_or(combined, "adb connect failed")));
    }
    let lower = combined.to_ascii_lowercase();
    if lower.contains("failed")
        || lower.contains("unable")
        || lower.contains("cannot")
        || lower.contains("error:")
        || !lower.contains("connected")
    {
        return Err(AdbError::Failed(detail_or(combined, "adb connect failed")));
    }
    Ok(combined)
}

/// Disconnect one wireless endpoint with `adb disconnect <serial>`.
pub fn disconnect_device(adb_path: &Path, serial: &str) -> Result<String, AdbError> {
    let serial = validate_serial(serial)?;
    let args = [OsString::from("disconnect"), OsString::from(serial)];
    let output = run_adb(adb_path, &args, ADB_QUERY_TIMEOUT)?;
    let combined = output.combined();
    if !output.success {
        return Err(AdbError::Failed(detail_or(
            combined,
            "adb disconnect failed",
        )));
    }
    let lower = combined.to_ascii_lowercase();
    if lower.contains("failed") || lower.contains("error:") || lower.contains("no such device") {
        return Err(AdbError::Failed(detail_or(
            combined,
            "adb disconnect failed",
        )));
    }
    if combined.is_empty() {
        Ok(format!("disconnected {serial}"))
    } else {
        Ok(combined)
    }
}

/// List user-installed packages with `adb -s <serial> shell pm list packages -3`.
pub fn list_user_packages(adb_path: &Path, serial: &str) -> Result<Vec<PhoneApp>, AdbError> {
    let serial = validate_serial(serial)?;
    let args = [
        OsString::from("-s"),
        OsString::from(serial),
        OsString::from("shell"),
        OsString::from("pm"),
        OsString::from("list"),
        OsString::from("packages"),
        OsString::from("-3"),
    ];
    let output = run_adb(adb_path, &args, ADB_QUERY_TIMEOUT)?;
    if !output.success {
        return Err(AdbError::Failed(detail_or(
            output.combined(),
            "adb package list failed",
        )));
    }
    Ok(parse_pm_packages(&output.stdout))
}

/// Reinstall one APK with `adb -s <serial> install -r <apk-path>`.
pub fn install_apk(adb_path: &Path, serial: &str, apk_path: &Path) -> Result<String, AdbError> {
    let serial = validate_serial(serial)?;
    if !apk_path.is_file() {
        return Err(AdbError::Failed("APK file not found".to_owned()));
    }
    let args = [
        OsString::from("-s"),
        OsString::from(serial),
        OsString::from("install"),
        OsString::from("-r"),
        apk_path.as_os_str().to_os_string(),
    ];
    let output = run_adb(adb_path, &args, ADB_INSTALL_TIMEOUT)?;
    let combined = output.combined();
    if !output.success {
        return Err(AdbError::Failed(detail_or(combined, "adb install failed")));
    }
    let lower = combined.to_ascii_lowercase();
    if lower.contains("failure")
        || lower.contains("failed")
        || lower.contains("error:")
        || !lower.contains("success")
    {
        return Err(AdbError::Failed(detail_or(combined, "adb install failed")));
    }
    Ok(combined)
}

fn endpoint_from_input(input: &str) -> Result<String, AdbError> {
    let (host, port) =
        parse_host_port(input).map_err(|error| AdbError::InvalidInput(error.to_string()))?;
    if host.contains(':') {
        Ok(format!("[{host}]:{port}"))
    } else {
        Ok(format!("{host}:{port}"))
    }
}

fn validate_serial(serial: &str) -> Result<&str, AdbError> {
    if serial.is_empty()
        || serial.starts_with('-')
        || serial
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(AdbError::InvalidInput(
            "device serial is not valid".to_owned(),
        ));
    }
    Ok(serial)
}

fn detail_or(detail: String, fallback: &str) -> String {
    if detail.is_empty() {
        fallback.to_owned()
    } else {
        detail
    }
}

struct AdbOutput {
    success: bool,
    stdout: String,
    stderr: String,
}

impl AdbOutput {
    fn combined(&self) -> String {
        let stdout = self.stdout.trim();
        let stderr = self.stderr.trim();
        match (stdout.is_empty(), stderr.is_empty()) {
            (true, true) => String::new(),
            (false, true) => stdout.to_owned(),
            (true, false) => stderr.to_owned(),
            (false, false) => format!("{stdout}\n{stderr}"),
        }
    }
}

fn run_adb(adb_path: &Path, args: &[OsString], timeout: Duration) -> Result<AdbOutput, AdbError> {
    let mut command = Command::new(adb_path);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| AdbError::Spawn(error.to_string()))?;
    let stdout_reader = match spawn_reader(child.stdout.take()) {
        Ok(reader) => reader,
        Err(error) => return Err(cleanup_failure(&mut child, error)),
    };
    let stderr_reader = match spawn_reader(child.stderr.take()) {
        Ok(reader) => reader,
        Err(error) => return Err(cleanup_failure(&mut child, error)),
    };
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    return match terminate_child(&mut child) {
                        Ok(()) => Err(AdbError::Timeout),
                        Err(error) => Err(AdbError::Failed(error)),
                    };
                }
                std::thread::sleep(POLL_INTERVAL);
            }
            Err(error) => {
                let original = AdbError::Failed(format!("cannot poll adb: {error}"));
                return Err(cleanup_failure(&mut child, original));
            }
        }
    };
    let stdout = collect_reader(stdout_reader)?;
    let stderr = collect_reader(stderr_reader)?;
    Ok(AdbOutput {
        success: status.success(),
        stdout,
        stderr,
    })
}

fn cleanup_failure(child: &mut Child, original: AdbError) -> AdbError {
    match terminate_child(child) {
        Ok(()) => original,
        Err(cleanup_error) => AdbError::Failed(format!("{original}; {cleanup_error}")),
    }
}

fn terminate_child(child: &mut Child) -> Result<(), String> {
    match child.kill() {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {}
        Err(error) => return Err(format!("cannot stop adb: {error}")),
    }
    child
        .wait()
        .map(|_| ())
        .map_err(|error| format!("cannot wait for adb: {error}"))
}

fn spawn_reader(
    stream: Option<impl Read + Send + 'static>,
) -> Result<Option<Receiver<std::io::Result<Vec<u8>>>>, AdbError> {
    let Some(mut stream) = stream else {
        return Ok(None);
    };
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("serapis-adb-output".to_owned())
        .spawn(move || {
            let mut bytes = Vec::new();
            let result = stream.read_to_end(&mut bytes).map(|_| bytes);
            if sender.send(result).is_err() {
                // The caller stopped waiting after a timeout; dropping the late result is intended.
            }
        })
        .map_err(|error| AdbError::Failed(format!("cannot start adb output reader: {error}")))?;
    Ok(Some(receiver))
}

fn collect_reader(
    receiver: Option<Receiver<std::io::Result<Vec<u8>>>>,
) -> Result<String, AdbError> {
    let Some(receiver) = receiver else {
        return Ok(String::new());
    };
    match receiver.recv_timeout(OUTPUT_GRACE) {
        Ok(Ok(bytes)) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Ok(Err(error)) => Err(AdbError::Failed(format!("cannot read adb output: {error}"))),
        Err(RecvTimeoutError::Timeout) => Err(AdbError::Timeout),
        Err(RecvTimeoutError::Disconnected) => {
            Err(AdbError::Failed("adb output reader stopped".to_owned()))
        }
    }
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command) {}
