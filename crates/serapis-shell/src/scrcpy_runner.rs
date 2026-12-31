//! Live scrcpy v5.1+ multi-window orchestrator for the My Phone backend.
//!
//! One orchestrator owns every spawned scrcpy child, enforces a single audio and clipboard
//! owner without capping the number of concurrent windows, reaps exited processes
//! non-blockingly, and terminates every tracked window when the shell shuts down.

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::app_identity;
use crate::phone_tools::{ToolKind, resolve_tool_path};

const VD_NAME_MAX_CHARS: usize = 32;
const WINDOW_TITLE_MAX_CHARS: usize = 80;
const LIST_APPS_TIMEOUT: Duration = Duration::from_secs(15);
const LIST_APPS_POLL: Duration = Duration::from_millis(10);

/// One active scrcpy window shown by the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrcpyWindowInfo {
    pub id: u64,
    pub label: String,
    pub package: String,
    pub is_media_owner: bool,
}

/// Why scrcpy could not be resolved, launched, polled, or stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScrcpyError {
    MissingScrcpy,
    InvalidInput(String),
    Spawn(String),
    Poll(String),
    Stop(String),
    NotFound(u64),
    IdExhausted,
}

impl fmt::Display for ScrcpyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingScrcpy => formatter.write_str("scrcpy missing"),
            Self::InvalidInput(message) => formatter.write_str(message),
            Self::Spawn(message) => write!(formatter, "cannot start scrcpy: {message}"),
            Self::Poll(message) => write!(formatter, "cannot poll scrcpy window: {message}"),
            Self::Stop(message) => write!(formatter, "cannot stop scrcpy window: {message}"),
            Self::NotFound(id) => write!(formatter, "scrcpy window {id} is not active"),
            Self::IdExhausted => formatter.write_str("scrcpy window identifiers are exhausted"),
        }
    }
}

impl std::error::Error for ScrcpyError {}

/// Resolve `scrcpy` from the configured tools folder before `PATH`.
pub fn resolve_scrcpy_path(custom_dir: Option<&Path>) -> Result<PathBuf, ScrcpyError> {
    let path_env = std::env::var_os("PATH");
    resolve_tool_path(ToolKind::Scrcpy, custom_dir, path_env.as_deref())
        .ok_or(ScrcpyError::MissingScrcpy)
}

fn validate_identifier(value: &str, what: &str) -> Result<(), ScrcpyError> {
    if value.is_empty()
        || value.starts_with('-')
        || value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(ScrcpyError::InvalidInput(format!("{what} is not valid")));
    }
    Ok(())
}

fn sanitize_vd_name(label: &str) -> String {
    let mut output = String::new();
    let mut pending_separator = false;
    for character in label.trim().chars() {
        let allowed = character.is_alphanumeric() || matches!(character, '-' | '_' | '.');
        if allowed {
            if pending_separator && !output.is_empty() {
                output.push('-');
            }
            pending_separator = false;
            output.push(character);
        } else {
            pending_separator = true;
        }
    }
    let trimmed = output.trim_matches('-');
    let limited: String = trimmed.chars().take(VD_NAME_MAX_CHARS).collect();
    let limited = limited.trim_matches('-');
    if limited.is_empty() {
        "Serapis".to_owned()
    } else {
        limited.to_owned()
    }
}

fn sanitize_window_title(label: &str) -> String {
    let mut output = String::new();
    let mut pending_space = false;
    for character in label.trim().chars() {
        let is_space = character.is_whitespace();
        if character.is_control() && !is_space {
            continue;
        }
        if is_space {
            if !output.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space && !output.is_empty() {
            output.push(' ');
        }
        pending_space = false;
        output.push(character);
    }
    let trimmed = output.trim();
    let limited: String = trimmed.chars().take(WINDOW_TITLE_MAX_CHARS).collect();
    let limited = limited.trim();
    if limited.is_empty() {
        "Serapis".to_owned()
    } else {
        limited.to_owned()
    }
}

/// Read `scrcpy --list-apps` output for one connected device with a bounded timeout.
pub fn list_apps(scrcpy_path: &Path, serial: &str) -> Result<String, ScrcpyError> {
    validate_identifier(serial, "device serial")?;
    let mut command = Command::new(scrcpy_path);
    command
        .args([format!("--serial={serial}"), "--list-apps".to_owned()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    hide_console(&mut command);
    let mut child = command
        .spawn()
        .map_err(|error| ScrcpyError::Spawn(error.to_string()))?;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(stream) = stdout.as_mut() {
            stream.read_to_end(&mut bytes)?;
        }
        Ok::<Vec<u8>, std::io::Error>(bytes)
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= LIST_APPS_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader.join();
                    return Err(ScrcpyError::Poll("scrcpy --list-apps timed out".to_owned()));
                }
                std::thread::sleep(LIST_APPS_POLL);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(ScrcpyError::Poll(error.to_string()));
            }
        }
    };
    let bytes = match reader.join() {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => return Err(ScrcpyError::Poll(error.to_string())),
        Err(_) => {
            return Err(ScrcpyError::Poll(
                "scrcpy app list reader stopped".to_owned(),
            ));
        }
    };
    if !status.success() {
        return Err(ScrcpyError::Spawn(format!(
            "scrcpy --list-apps exited with {status}"
        )));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Build the verified scrcpy v5.1+ argv for one virtual-display window.
///
/// `--window-size-unit=physical` does not exist in scrcpy v5.1 and is never emitted.
/// `--no-vd-system-decorations` also avoids the Xiaomi HyperOS Android 17 `#7208`
/// `SecurityException`. Only the single media owner keeps audio and clipboard autosync.
pub fn build_scrcpy_args(
    serial: &str,
    package: &str,
    label: &str,
    is_media_owner: bool,
) -> Result<Vec<String>, ScrcpyError> {
    validate_identifier(serial, "device serial")?;
    validate_identifier(package, "package name")?;
    let vd_name = sanitize_vd_name(label);
    let window_title = sanitize_window_title(label);
    let mut args = vec![
        format!("--serial={serial}"),
        "--new-display".to_owned(),
        "--flex-display".to_owned(),
        "--no-window-aspect-ratio-lock".to_owned(),
        format!("--start-app={package}"),
        "--no-vd-system-decorations".to_owned(),
        "--display-ime-policy=local".to_owned(),
        format!("--vd-name={vd_name}"),
        "--keep-active".to_owned(),
        format!("--window-title={window_title}"),
    ];
    if !is_media_owner {
        args.push("--no-audio".to_owned());
        args.push("--no-clipboard-autosync".to_owned());
    }
    Ok(args)
}

/// Build the hidden-console scrcpy child command with argv and the per-package icon directory.
pub fn build_scrcpy_command(scrcpy_path: &Path, args: &[String], icon_dir: &Path) -> Command {
    let mut command = Command::new(scrcpy_path);
    command
        .args(args)
        .env("SCRCPY_ICON_DIR", icon_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    command
}

/// Pure window and media-owner bookkeeping for scrcpy launches.
#[derive(Debug, Clone)]
pub struct ScrcpySession {
    next_id: u64,
    windows: Vec<ScrcpyWindowInfo>,
    owner: Option<u64>,
}

impl Default for ScrcpySession {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrcpySession {
    /// An empty session with the first window identifier ready.
    pub fn new() -> Self {
        Self {
            next_id: 1,
            windows: Vec::new(),
            owner: None,
        }
    }

    /// Whether the next launch would become the audio and clipboard owner.
    pub fn next_launch_is_media_owner(&self) -> bool {
        self.owner.is_none()
    }

    /// Record a launched window and enforce a single media owner.
    pub fn register_window(
        &mut self,
        package: impl Into<String>,
        label: impl Into<String>,
        is_media_owner: bool,
    ) -> Result<ScrcpyWindowInfo, ScrcpyError> {
        let id = self.next_id;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(ScrcpyError::IdExhausted)?;
        let is_owner = is_media_owner && self.owner.is_none();
        let info = ScrcpyWindowInfo {
            id,
            label: label.into(),
            package: package.into(),
            is_media_owner: is_owner,
        };
        if is_owner {
            self.owner = Some(id);
        }
        self.windows.push(info.clone());
        Ok(info)
    }

    /// Remove a closed window, releasing ownership when it was the owner.
    pub fn remove_window(&mut self, id: u64) -> Option<ScrcpyWindowInfo> {
        let mut removed = None;
        let mut remaining = Vec::with_capacity(self.windows.len());
        for window in self.windows.drain(..) {
            if window.id == id {
                removed = Some(window);
            } else {
                remaining.push(window);
            }
        }
        self.windows = remaining;
        if removed.is_some() && self.owner == Some(id) {
            self.owner = None;
        }
        removed
    }

    /// All active windows in launch order.
    pub fn windows(&self) -> &[ScrcpyWindowInfo] {
        &self.windows
    }

    /// Identifier of the current audio and clipboard owner, if any.
    pub fn owner_id(&self) -> Option<u64> {
        self.owner
    }

    /// Number of live windows; there is no maximum cap.
    pub fn active_count(&self) -> usize {
        self.windows.len()
    }

    /// Clear every window record and release ownership.
    pub fn clear(&mut self) {
        self.windows.clear();
        self.owner = None;
    }
}

/// Owns every live scrcpy process and enforces the single media owner.
pub struct ScrcpyOrchestrator {
    session: ScrcpySession,
    children: Vec<(u64, Child)>,
    data_dir: PathBuf,
}

impl Default for ScrcpyOrchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for ScrcpyOrchestrator {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ScrcpyOrchestrator")
            .field("session", &self.session)
            .field("children", &self.children.len())
            .field("data_dir", &self.data_dir)
            .finish()
    }
}

impl ScrcpyOrchestrator {
    /// An empty orchestrator with no tracked children using the default data directory.
    pub fn new() -> Self {
        Self::with_data_dir(serapis_cli::commands::default_data_dir())
    }

    /// An empty orchestrator whose per-package icon cache lives under `data_dir`.
    pub fn with_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            session: ScrcpySession::new(),
            children: Vec::new(),
            data_dir: data_dir.into(),
        }
    }

    /// Point later launches at a different Serapis data directory.
    pub fn set_data_dir(&mut self, data_dir: impl Into<PathBuf>) {
        self.data_dir = data_dir.into();
    }

    /// Validated per-package `SCRCPY_ICON_DIR` path for the next launch.
    pub fn icon_dir_for(&self, package: &str) -> Result<PathBuf, ScrcpyError> {
        app_identity::icon_dir(&self.data_dir, package)
            .map_err(|error| ScrcpyError::InvalidInput(error.to_string()))
    }

    /// All active windows in launch order.
    pub fn windows(&self) -> &[ScrcpyWindowInfo] {
        self.session.windows()
    }

    /// Number of live windows; there is no maximum cap.
    pub fn active_count(&self) -> usize {
        self.session.active_count()
    }

    /// Identifier of the current audio and clipboard owner, if any.
    pub fn owner_id(&self) -> Option<u64> {
        self.session.owner_id()
    }

    /// Spawn one scrcpy virtual-display window using argv, a per-package icon directory, and a
    /// hidden Windows console.
    pub fn launch(
        &mut self,
        scrcpy_path: &Path,
        serial: &str,
        package: &str,
        label: &str,
    ) -> Result<ScrcpyWindowInfo, ScrcpyError> {
        self.reap_exited();
        let icon_dir = self.icon_dir_for(package)?;
        let is_owner = self.session.next_launch_is_media_owner();
        let args = build_scrcpy_args(serial, package, label, is_owner)?;
        let info = self.session.register_window(package, label, is_owner)?;
        let mut command = build_scrcpy_command(scrcpy_path, &args, &icon_dir);
        match command.spawn() {
            Ok(child) => {
                self.children.push((info.id, child));
                Ok(info)
            }
            Err(error) => {
                self.session.remove_window(info.id);
                Err(ScrcpyError::Spawn(error.to_string()))
            }
        }
    }

    /// Poll every tracked child without blocking and return the windows that exited.
    pub fn reap_exited(&mut self) -> Vec<ScrcpyWindowInfo> {
        let mut remaining = Vec::with_capacity(self.children.len());
        let mut exited = Vec::new();
        let mut first_error = None;
        for (id, mut child) in std::mem::take(&mut self.children) {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        crate::shell_log!("scrcpy window {id} exited with {status}");
                    }
                    if let Some(info) = self.session.remove_window(id) {
                        exited.push(info);
                    }
                }
                Ok(None) => remaining.push((id, child)),
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(ScrcpyError::Poll(error.to_string()));
                    }
                    remaining.push((id, child));
                }
            }
        }
        self.children = remaining;
        if let Some(error) = first_error {
            crate::shell_log!("scrcpy window poll error: {error}");
        }
        exited
    }

    /// Terminate and reap one active window; closing the owner releases ownership.
    pub fn close(&mut self, id: u64) -> Result<(), ScrcpyError> {
        let mut target = None;
        let mut remaining = Vec::with_capacity(self.children.len());
        for (child_id, child) in std::mem::take(&mut self.children) {
            if child_id == id {
                target = Some((child_id, child));
            } else {
                remaining.push((child_id, child));
            }
        }
        self.children = remaining;
        let Some((target_id, mut child)) = target else {
            return Err(ScrcpyError::NotFound(id));
        };
        match terminate_child(&mut child) {
            Ok(()) => {
                self.session.remove_window(target_id);
                Ok(())
            }
            Err(error) => {
                self.children.push((target_id, child));
                Err(error)
            }
        }
    }

    /// Terminate every tracked child and clear the session; safe to call repeatedly.
    pub fn shutdown(&mut self) -> Result<(), ScrcpyError> {
        let mut remaining = Vec::new();
        let mut first_error = None;
        for (id, mut child) in std::mem::take(&mut self.children) {
            let mut result = terminate_child(&mut child);
            if result.is_err() {
                result = terminate_child(&mut child);
            }
            match result {
                Ok(()) => {
                    self.session.remove_window(id);
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                    remaining.push((id, child));
                }
            }
        }
        if remaining.is_empty() {
            self.session.clear();
        } else {
            self.children = remaining;
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for ScrcpyOrchestrator {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            crate::shell_log!("scrcpy shutdown failed while closing the shell: {error}");
        }
    }
}

fn is_process_gone(error: &std::io::Error) -> bool {
    if matches!(
        error.kind(),
        std::io::ErrorKind::InvalidInput | std::io::ErrorKind::NotFound
    ) {
        return true;
    }
    #[cfg(unix)]
    {
        // ESRCH (3): the child exited between the kill call and the reap.
        error.raw_os_error() == Some(3)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

fn terminate_child(child: &mut Child) -> Result<(), ScrcpyError> {
    match child.try_wait() {
        Ok(Some(_)) => return Ok(()),
        Ok(None) => {}
        Err(error) => return Err(ScrcpyError::Stop(error.to_string())),
    }
    match child.kill() {
        Ok(()) => {}
        Err(error) if is_process_gone(&error) => {}
        Err(error) => return Err(ScrcpyError::Stop(error.to_string())),
    }
    child
        .wait()
        .map(|_| ())
        .map_err(|error| ScrcpyError::Stop(error.to_string()))
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command) {}
