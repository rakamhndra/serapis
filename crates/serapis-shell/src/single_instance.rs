//! Std-only loopback single-instance forwarding over a small fixed port range.
//!
//! Trust boundary: any process that can reach `127.0.0.1` on the fixed ports may send a command.
//! The listener only focuses the shell, opens Setup, stages an `.apk` path for user
//! confirmation, or requests launching a validated package name; it never installs or runs
//! anything else without user confirmation.

use std::fmt;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// Loopback ports probed and bound by the shell for single-instance IPC.
pub const DEFAULT_PORTS: RangeInclusive<u16> = 47800..=47809;
/// Protocol magic shared by requests and acknowledgements.
pub const MAGIC: &str = "SERAPIS_IPC_V1";
/// Connection and line timeout for probe and accepted sockets.
pub const IO_TIMEOUT: Duration = Duration::from_millis(200);
/// Maximum accepted request or reply line length in bytes.
pub const MAX_LINE_BYTES: usize = 4096;

/// A command forwarded from a second shell process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpcCommand {
    Focus,
    Setup,
    InstallApk(PathBuf),
    /// Launch one validated Android package in the running shell.
    LaunchApp {
        package: String,
    },
}

/// Why a single-instance line or socket could not be handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcError {
    Io,
    Empty,
    TooLong,
    NonUtf8,
    InvalidCommand,
    TimedOut,
}

impl fmt::Display for IpcError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Io => "IPC socket I/O failed",
            Self::Empty => "IPC connection closed without a line",
            Self::TooLong => "IPC line exceeds 4096 bytes",
            Self::NonUtf8 => "IPC line is not valid UTF-8",
            Self::InvalidCommand => "IPC line is not a Serapis command",
            Self::TimedOut => "IPC line exceeded the read timeout",
        };
        formatter.write_str(text)
    }
}

impl std::error::Error for IpcError {}

impl IpcCommand {
    fn encode(&self) -> Result<String, IpcError> {
        match self {
            Self::Focus => Ok(format!("{MAGIC} FOCUS")),
            Self::Setup => Ok(format!("{MAGIC} SETUP")),
            Self::InstallApk(path) => {
                let resolved = std::fs::canonicalize(path)
                    .or_else(|_| std::path::absolute(path))
                    .map_err(|_| IpcError::InvalidCommand)?;
                let path = resolved.to_str().ok_or(IpcError::InvalidCommand)?;
                if path.contains('\n') || path.contains('\r') || path.contains('\t') {
                    return Err(IpcError::InvalidCommand);
                }
                let line = format!("{MAGIC} INSTALL_APK\t{path}");
                if line.len() > MAX_LINE_BYTES {
                    return Err(IpcError::TooLong);
                }
                Ok(line)
            }
            Self::LaunchApp { package } => {
                crate::shortcuts::app_user_model_id(package)
                    .map_err(|_| IpcError::InvalidCommand)?;
                let line = format!("{MAGIC} LAUNCH_APP\t{package}");
                if line.len() > MAX_LINE_BYTES {
                    return Err(IpcError::TooLong);
                }
                Ok(line)
            }
        }
    }
}

fn parse_line(line: &str) -> Result<IpcCommand, IpcError> {
    let line = line.trim_end_matches('\r');
    let command = line
        .strip_prefix(MAGIC)
        .and_then(|rest| rest.strip_prefix(' '))
        .ok_or(IpcError::InvalidCommand)?;
    if command == "FOCUS" {
        return Ok(IpcCommand::Focus);
    }
    if command == "SETUP" {
        return Ok(IpcCommand::Setup);
    }
    if let Some(path) = command.strip_prefix("INSTALL_APK\t") {
        if path.is_empty() {
            return Err(IpcError::InvalidCommand);
        }
        return Ok(IpcCommand::InstallApk(PathBuf::from(path)));
    }
    let Some(package) = command.strip_prefix("LAUNCH_APP\t") else {
        return Err(IpcError::InvalidCommand);
    };
    if package.is_empty() {
        return Err(IpcError::InvalidCommand);
    }
    crate::shortcuts::app_user_model_id(package).map_err(|_| IpcError::InvalidCommand)?;
    Ok(IpcCommand::LaunchApp {
        package: package.to_owned(),
    })
}

fn read_line_bounded(stream: &mut TcpStream, timeout: Duration) -> Result<String, IpcError> {
    let started = Instant::now();
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 256];
    loop {
        if started.elapsed() >= timeout {
            return Err(IpcError::TimedOut);
        }
        let read = stream
            .read(&mut chunk)
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => IpcError::TimedOut,
                _ => IpcError::Io,
            })?;
        if read == 0 {
            break;
        }
        for &byte in chunk.iter().take(read) {
            if byte == b'\n' {
                let text = String::from_utf8(bytes).map_err(|_| IpcError::NonUtf8)?;
                return Ok(text);
            }
            if bytes.len() >= MAX_LINE_BYTES {
                return Err(IpcError::TooLong);
            }
            bytes.push(byte);
        }
    }
    if bytes.is_empty() {
        return Err(IpcError::Empty);
    }
    String::from_utf8(bytes).map_err(|_| IpcError::NonUtf8)
}

/// Read one bounded line from an accepted or client socket and, when the command is valid,
/// acknowledge it with `SERAPIS_IPC_V1 OK`.
pub fn handle_connection(mut stream: TcpStream, timeout: Duration) -> Result<IpcCommand, IpcError> {
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|_| IpcError::Io)?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|_| IpcError::Io)?;
    let line = read_line_bounded(&mut stream, timeout)?;
    let command = parse_line(&line)?;
    stream
        .write_all(format!("{MAGIC} OK\n").as_bytes())
        .map_err(|_| IpcError::Io)?;
    Ok(command)
}

fn probe_port(port: u16, line: &str, timeout: Duration) -> bool {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, timeout) else {
        return false;
    };
    if stream.set_read_timeout(Some(timeout)).is_err()
        || stream.set_write_timeout(Some(timeout)).is_err()
    {
        return false;
    }
    if stream
        .write_all(format!("{line}\n").as_bytes())
        .and_then(|()| stream.flush())
        .is_err()
    {
        return false;
    }
    match read_line_bounded(&mut stream, timeout) {
        Ok(reply) => reply.trim() == format!("{MAGIC} OK"),
        Err(_) => false,
    }
}

/// Probe ports in order and forward the command to the first Serapis instance that acknowledges.
pub fn forward(
    ports: impl IntoIterator<Item = u16>,
    command: &IpcCommand,
    timeout: Duration,
) -> Result<Option<u16>, IpcError> {
    let line = command.encode()?;
    for port in ports {
        if probe_port(port, &line, timeout) {
            return Ok(Some(port));
        }
    }
    Ok(None)
}

/// Bind the first free loopback port in the range, or `None` when all are occupied.
pub fn bind_first(ports: impl IntoIterator<Item = u16>) -> Option<(TcpListener, u16)> {
    for port in ports {
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            return Some((listener, port));
        }
    }
    None
}

/// The result of binding the first free loopback port or finding an already-running instance.
#[derive(Debug)]
pub enum InstanceClaim {
    Bound(TcpListener, u16),
    Forwarded(u16),
    Exhausted,
}

impl PartialEq for InstanceClaim {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bound(_, left), Self::Bound(_, right)) => left == right,
            (Self::Forwarded(left), Self::Forwarded(right)) => left == right,
            (Self::Exhausted, Self::Exhausted) => true,
            _ => false,
        }
    }
}

impl Eq for InstanceClaim {}

/// Claim the first loopback port, probing the winner once on an `AddrInUse` bind race.
pub fn claim_or_bind(
    ports: impl IntoIterator<Item = u16>,
    command: &IpcCommand,
    timeout: Duration,
) -> Result<InstanceClaim, IpcError> {
    let line = command.encode()?;
    for port in ports {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            Ok(listener) => return Ok(InstanceClaim::Bound(listener, port)),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                if probe_port(port, &line, timeout) {
                    return Ok(InstanceClaim::Forwarded(port));
                }
            }
            Err(_) => {}
        }
    }
    Ok(InstanceClaim::Exhausted)
}

fn is_transient_accept_error(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::Interrupted
            | std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::TimedOut
    )
}

/// Maximum per-connection worker threads handling accepted IPC sockets at once.
const MAX_INFLIGHT_CONNECTIONS: usize = 32;

fn inflight_connections() -> &'static std::sync::atomic::AtomicUsize {
    static ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    &ACTIVE
}

struct InflightGuard;

impl Drop for InflightGuard {
    fn drop(&mut self) {
        inflight_connections().fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

/// Serve valid commands on a background thread, waking the UI through `wake`.
///
/// Each accepted connection gets a short-lived worker thread so a slow local peer cannot stall
/// the accept loop. Transient accept errors are logged with a short backoff, and concurrent
/// workers are bounded so a connect flood cannot exhaust threads.
pub fn spawn_listener(listener: TcpListener, wake: crate::wake::Wake) -> Receiver<IpcCommand> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        loop {
            let stream = match listener.accept() {
                Ok((stream, _)) => stream,
                Err(error) if is_transient_accept_error(&error) => {
                    crate::shell_log!("single-instance accept retry: {error}");
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                Err(error) => {
                    crate::shell_log!("single-instance listener stopped: {error}");
                    break;
                }
            };
            let active = inflight_connections().fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            if active >= MAX_INFLIGHT_CONNECTIONS {
                inflight_connections().fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                crate::shell_log!(
                    "single-instance request dropped: too many concurrent connections"
                );
                continue;
            }
            let guard = InflightGuard;
            let sender = sender.clone();
            let wake = wake.clone();
            let spawned = std::thread::Builder::new()
                .name("serapis-ipc-worker".to_owned())
                .spawn(move || {
                    let _guard = guard;
                    let command = match handle_connection(stream, IO_TIMEOUT) {
                        Ok(command) => command,
                        Err(error) => {
                            crate::shell_log!("single-instance request rejected: {error}");
                            return;
                        }
                    };
                    if sender.send(command).is_err() {
                        crate::shell_log!("single-instance listener stopped: receiver closed");
                        return;
                    }
                    wake.wake();
                });
            if let Err(error) = spawned {
                crate::shell_log!("single-instance worker spawn failed: {error}");
            }
        }
    });
    receiver
}
