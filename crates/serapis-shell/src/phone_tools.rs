//! Detection for user-supplied or setup-managed `adb` and `scrcpy` tools plus pairing validators.
//!
//! Serapis checks a configured tools folder before `PATH`, runs each executable's `--version`
//! command without a shell, and validates pairing input.

use std::ffi::OsStr;
use std::fmt;
use std::io::Read;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Minimum supported Android Debug Bridge platform-tools version.
pub const MIN_ADB_VERSION: (u32, u32, u32) = (37, 0, 4);
/// Minimum supported scrcpy version.
pub const MIN_SCRCPY_VERSION: (u32, u32, u32) = (5, 1, 0);
/// Maximum wait for one version probe before the child is terminated.
pub const TOOL_PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// The external tool being probed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Adb,
    Scrcpy,
}

impl ToolKind {
    /// Executable name without a platform extension.
    pub fn executable(self) -> &'static str {
        match self {
            Self::Adb => "adb",
            Self::Scrcpy => "scrcpy",
        }
    }

    /// Minimum supported version.
    pub fn minimum(self) -> (u32, u32, u32) {
        match self {
            Self::Adb => MIN_ADB_VERSION,
            Self::Scrcpy => MIN_SCRCPY_VERSION,
        }
    }

    fn parse_version(self, output: &str) -> Option<(u32, u32, u32)> {
        match self {
            Self::Adb => parse_adb_version(output),
            Self::Scrcpy => parse_scrcpy_version(output),
        }
    }
}

/// Result of a read-only tool probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolStatus {
    Ready {
        path: PathBuf,
        version: (u32, u32, u32),
    },
    TooOld {
        path: PathBuf,
        version: (u32, u32, u32),
        minimum: (u32, u32, u32),
    },
    Missing,
    Failed,
}

impl ToolStatus {
    /// Concise 1 to 4 word status label for the launcher.
    pub fn label(&self, kind: ToolKind) -> &'static str {
        match self {
            Self::Ready { .. } => match kind {
                ToolKind::Adb => "ADB ready",
                ToolKind::Scrcpy => "scrcpy ready",
            },
            Self::TooOld { .. } => match kind {
                ToolKind::Adb => "ADB outdated",
                ToolKind::Scrcpy => "scrcpy outdated",
            },
            Self::Missing => match kind {
                ToolKind::Adb => "ADB missing",
                ToolKind::Scrcpy => "scrcpy missing",
            },
            Self::Failed => "Tool check failed",
        }
    }
}

fn parse_three_part(token: &str) -> Option<(u32, u32, u32)> {
    let core = match token.split_once('-') {
        Some((left, _)) => left,
        None => token,
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Parse `adb --version` output into a version triple.
pub fn parse_adb_version(output: &str) -> Option<(u32, u32, u32)> {
    let mut header = None;
    for line in output.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Version ") {
            let token = rest.split_whitespace().next()?;
            return parse_three_part(token);
        }
        if let Some(rest) = line.strip_prefix("Android Debug Bridge version ")
            && header.is_none()
        {
            header = rest.split_whitespace().next().and_then(parse_three_part);
        }
    }
    header
}

/// Parse `scrcpy --version` output into a version triple, defaulting a missing patch to zero.
pub fn parse_scrcpy_version(output: &str) -> Option<(u32, u32, u32)> {
    for line in output.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("scrcpy ") else {
            continue;
        };
        let token = rest.split_whitespace().next()?;
        let mut parts = token.split('.');
        let major = parts.next()?.parse::<u32>().ok()?;
        let minor = parts.next()?.parse::<u32>().ok()?;
        let patch = match parts.next() {
            Some(value) => value.parse::<u32>().ok()?,
            None => 0,
        };
        if parts.next().is_some() {
            return None;
        }
        return Some((major, minor, patch));
    }
    None
}

fn executable_candidates(name: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![format!("{name}.exe"), name.to_owned()]
    } else {
        vec![name.to_owned()]
    }
}

fn executable_in_directory(directory: &Path, name: &str) -> Option<PathBuf> {
    executable_candidates(name)
        .into_iter()
        .map(|candidate| directory.join(candidate))
        .find(|path| path.is_file())
}

/// Locate one tool executable directly inside a tools folder.
pub fn find_tool_in_dir(kind: ToolKind, directory: &Path) -> Option<PathBuf> {
    executable_in_directory(directory, kind.executable())
}

/// Resolve one tool path, checking an explicit tools folder before `PATH`.
pub fn resolve_tool_path(
    kind: ToolKind,
    custom_dir: Option<&Path>,
    path_env: Option<&OsStr>,
) -> Option<PathBuf> {
    if let Some(directory) = custom_dir {
        if let Some(path) = find_tool_in_dir(kind, directory) {
            return Some(path);
        }
    }
    let path_env = path_env?;
    for directory in std::env::split_paths(path_env) {
        if let Some(path) = executable_in_directory(&directory, kind.executable()) {
            return Some(path);
        }
    }
    None
}

/// Locate an executable on `PATH` without invoking a shell.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        if let Some(found) = executable_in_directory(&directory, name) {
            return Some(found);
        }
    }
    None
}

/// Resolve a Windows system executable from `System32` before searching `PATH`.
#[cfg(windows)]
pub(crate) fn resolve_windows_system_tool(name: &str) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let candidate = PathBuf::from(root).join("System32").join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let stem = name.strip_suffix(".exe").unwrap_or(name);
    find_on_path(stem)
}

fn capture_stream(mut stream: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        match stream.read_to_end(&mut bytes) {
            Ok(_) | Err(_) => {}
        }
        bytes
    })
}

fn run_probe_command(path: &Path) -> Option<(bool, Vec<u8>, Vec<u8>)> {
    let mut command = Command::new(path);
    command
        .arg("--version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let stderr = child.stderr.take()?;
    let stdout_reader = capture_stream(stdout);
    let stderr_reader = capture_stream(stderr);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= TOOL_PROBE_TIMEOUT {
                    match child.kill() {
                        Ok(()) | Err(_) => {}
                    }
                    match child.wait() {
                        Ok(_) | Err(_) => {}
                    }
                    return None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    };
    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();
    Some((status.success(), stdout, stderr))
}

/// Probe one tool from an optional explicit executable path or the current `PATH`.
pub fn probe_tool(kind: ToolKind, explicit: Option<&Path>) -> ToolStatus {
    let path = match explicit {
        Some(path) if path.is_file() => path.to_path_buf(),
        Some(_) => return ToolStatus::Missing,
        None => match find_on_path(kind.executable()) {
            Some(path) => path,
            None => return ToolStatus::Missing,
        },
    };
    probe_tool_path(&path, kind)
}

fn probe_tool_path(path: &Path, kind: ToolKind) -> ToolStatus {
    let Some((success, stdout, stderr)) = run_probe_command(path) else {
        return ToolStatus::Failed;
    };
    if !success {
        return ToolStatus::Failed;
    }
    let stdout = String::from_utf8_lossy(&stdout);
    let stderr = String::from_utf8_lossy(&stderr);
    let version = kind
        .parse_version(&stdout)
        .or_else(|| kind.parse_version(&stderr));
    let Some(version) = version else {
        return ToolStatus::Failed;
    };
    let minimum = kind.minimum();
    if version >= minimum {
        ToolStatus::Ready {
            path: path.to_path_buf(),
            version,
        }
    } else {
        ToolStatus::TooOld {
            path: path.to_path_buf(),
            version,
            minimum,
        }
    }
}

/// Probe one tool from a custom tools folder before falling back to `PATH`.
pub fn probe_tool_with_custom_dir(kind: ToolKind, custom_dir: Option<&Path>) -> ToolStatus {
    let path_env = std::env::var_os("PATH");
    probe_tool_with_custom_dir_and_path_env(kind, custom_dir, path_env.as_deref())
}

fn probe_tool_with_custom_dir_and_path_env(
    kind: ToolKind,
    custom_dir: Option<&Path>,
    path_env: Option<&OsStr>,
) -> ToolStatus {
    let Some(path) = resolve_tool_path(kind, custom_dir, path_env) else {
        return ToolStatus::Missing;
    };
    probe_tool_path(&path, kind)
}

/// Probe both tools from a custom tools folder before falling back to `PATH`.
pub fn probe_phone_tools_in_dir(custom_dir: Option<&Path>) -> (ToolStatus, ToolStatus) {
    (
        probe_tool_with_custom_dir(ToolKind::Adb, custom_dir),
        probe_tool_with_custom_dir(ToolKind::Scrcpy, custom_dir),
    )
}

/// Probe both user-supplied tools for the My Phone status card.
pub fn probe_phone_tools() -> (ToolStatus, ToolStatus) {
    probe_phone_tools_in_dir(None)
}

/// Why a host and port pairing input was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostPortError {
    EmptyHost,
    InvalidHost,
    MissingPort,
    InvalidPort,
    UnbracketedIpv6,
    Whitespace,
}

impl fmt::Display for HostPortError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::EmptyHost => "host must not be empty",
            Self::InvalidHost => "host is not valid",
            Self::MissingPort => "host:port requires a port",
            Self::InvalidPort => "port must be between 1 and 65535",
            Self::UnbracketedIpv6 => "IPv6 hosts must be bracketed",
            Self::Whitespace => "host:port must not contain whitespace",
        };
        formatter.write_str(text)
    }
}

impl std::error::Error for HostPortError {}

fn parse_port(text: &str) -> Result<u16, HostPortError> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(HostPortError::InvalidPort);
    }
    let value = text
        .parse::<u32>()
        .map_err(|_| HostPortError::InvalidPort)?;
    if value == 0 || value > 65535 {
        return Err(HostPortError::InvalidPort);
    }
    u16::try_from(value).map_err(|_| HostPortError::InvalidPort)
}

fn is_valid_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || host.starts_with('-') || host.ends_with('-') {
        return false;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

/// Validate a host and port string, supporting IPv4, bracketed IPv6, and hostnames.
pub fn parse_host_port(input: &str) -> Result<(String, u16), HostPortError> {
    if input.is_empty() {
        return Err(HostPortError::EmptyHost);
    }
    if input.chars().any(char::is_whitespace) {
        return Err(HostPortError::Whitespace);
    }
    if let Some(rest) = input.strip_prefix('[') {
        let Some((host, after)) = rest.split_once(']') else {
            return Err(HostPortError::InvalidHost);
        };
        if host.is_empty() {
            return Err(HostPortError::EmptyHost);
        }
        if host.parse::<Ipv6Addr>().is_err() {
            return Err(HostPortError::InvalidHost);
        }
        let Some(port_text) = after.strip_prefix(':') else {
            return Err(HostPortError::MissingPort);
        };
        return Ok((host.to_owned(), parse_port(port_text)?));
    }
    let colons = input.matches(':').count();
    if colons > 1 {
        return Err(HostPortError::UnbracketedIpv6);
    }
    let Some((host, port_text)) = input.split_once(':') else {
        return Err(HostPortError::MissingPort);
    };
    if host.is_empty() {
        return Err(HostPortError::EmptyHost);
    }
    if host.parse::<Ipv4Addr>().is_err() && !is_valid_hostname(host) {
        return Err(HostPortError::InvalidHost);
    }
    Ok((host.to_owned(), parse_port(port_text)?))
}

/// Why a pairing code was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPairingCode;

impl fmt::Display for InvalidPairingCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("pairing code must be exactly 6 ASCII digits")
    }
}

impl std::error::Error for InvalidPairingCode {}

/// Validate a 6 digit ASCII pairing code.
pub fn validate_pairing_code(input: &str) -> Result<&str, InvalidPairingCode> {
    if input.len() == 6 && input.bytes().all(|byte| byte.is_ascii_digit()) {
        Ok(input)
    } else {
        Err(InvalidPairingCode)
    }
}
