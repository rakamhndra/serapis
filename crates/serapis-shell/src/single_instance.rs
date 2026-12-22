//! Std-only loopback single-instance forwarding over a small fixed port range.
//!
//! Trust boundary: any process that can reach `127.0.0.1` on the fixed ports may send a command.
//! The listener only focuses the shell or stages an `.apk` path for user confirmation; it never
//! installs or runs arbitrary work without that confirmation.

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
    InstallApk(PathBuf),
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
    let Some(path) = command.strip_prefix("INSTALL_APK\t") else {
        return Err(IpcError::InvalidCommand);
    };
    if path.is_empty() {
        return Err(IpcError::InvalidCommand);
    }
    Ok(IpcCommand::InstallApk(PathBuf::from(path)))
}

fn read_line_bounded(stream: &mut TcpStream, timeout: Duration) -> Result<String, IpcError> {
    let started = Instant::now();
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 256];
    loop {
        if started.elapsed() >= timeout {
            return Err(IpcError::TimedOut);
        }
        let read = stream.read(&mut chunk).map_err(|_| IpcError::Io)?;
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

/// Serve valid commands on a background thread, waking the GUI when its context is ready.
pub fn spawn_listener(
    listener: TcpListener,
    ctx: std::sync::Arc<std::sync::OnceLock<eframe::egui::Context>>,
) -> Receiver<IpcCommand> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                continue;
            };
            let command = match handle_connection(stream, IO_TIMEOUT) {
                Ok(command) => command,
                Err(error) => {
                    crate::shell_log!("single-instance request rejected: {error}");
                    continue;
                }
            };
            if sender.send(command).is_err() {
                crate::shell_log!("single-instance listener stopped: receiver closed");
                break;
            }
            if let Some(ctx) = ctx.get() {
                ctx.request_repaint();
            }
        }
    });
    receiver
}
