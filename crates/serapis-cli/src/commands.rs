//! Turns a parsed command into one RPC call and renders the response.

use std::path::PathBuf;

use base64::Engine;
use serapis_agent_protocol::rpc::{Method, Request, Response};
use serapis_core::error::AppError;

use crate::cli::{AppCommand, Cli, Command};
use crate::client::{ClientError, call};
use crate::exit::Exit;

const TIMEOUT_MS: u64 = 5_000;
const LAUNCH_TIMEOUT_MS: u64 = 30_000;
const INSTALL_COMMIT_TIMEOUT_MS: u64 = 30_000;

/// A CLI failure with the exit code from `docs/reference/cli.md` §5.
#[derive(Debug)]
pub struct Failure {
    error: AppError,
    message: String,
}

impl Failure {
    fn new(error: AppError, message: impl Into<String>) -> Self {
        Self {
            error,
            message: message.into(),
        }
    }

    fn general(message: impl Into<String>) -> Self {
        Self::new(AppError::General, message)
    }

    pub fn exit(&self) -> Exit {
        Exit::from(self.error)
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

/// A failure to reach or talk to the supervisor is a prerequisite (3) or a mode problem (5),
/// so a script can tell "cannot" apart from "failed".
fn from_client(error: ClientError) -> Failure {
    let app = match error {
        ClientError::Connect { .. } | ClientError::Endpoint { .. } => AppError::Prerequisite,
        ClientError::Unsupported => AppError::Incompatible,
        ClientError::Io(_) | ClientError::Protocol(_) => AppError::General,
    };
    Failure::new(app, error.to_string())
}

pub fn status_request(id: u64) -> Request {
    Request {
        id,
        method: Method::GetStatus,
        params: "{}".to_owned(),
        deadline_ms: TIMEOUT_MS,
    }
}

pub fn launch_request(id: u64, package: &str) -> Request {
    Request {
        id,
        method: Method::LaunchApp,
        params: serde_json::json!({ "package": package }).to_string(),
        deadline_ms: LAUNCH_TIMEOUT_MS,
    }
}

/// `getScreenshot` is global in M1; the package travels so a per-app scope can be added later.
pub fn screenshot_request(id: u64, package: &str) -> Request {
    Request {
        id,
        method: Method::GetScreenshot,
        params: serde_json::json!({ "package": package }).to_string(),
        deadline_ms: TIMEOUT_MS,
    }
}

/// Raw bytes per install chunk. The base64 frame must stay under the 1 MiB cap.
pub const INSTALL_CHUNK: usize = 512 * 1024;

pub fn install_begin_request(id: u64, name: &str, size: usize, reinstall: bool) -> Request {
    Request {
        id,
        method: Method::InstallPackage,
        params: serde_json::json!({
            "mode": "begin",
            "name": name,
            "size": size,
            "reinstall": reinstall,
        })
        .to_string(),
        deadline_ms: TIMEOUT_MS,
    }
}

pub fn install_chunk_request(id: u64, chunk: &[u8]) -> Request {
    Request {
        id,
        method: Method::InstallPackage,
        params: serde_json::json!({
            "mode": "chunk",
            "data": base64::engine::general_purpose::STANDARD.encode(chunk),
        })
        .to_string(),
        deadline_ms: TIMEOUT_MS,
    }
}

pub fn install_commit_request(id: u64) -> Request {
    Request {
        id,
        method: Method::InstallPackage,
        params: serde_json::json!({ "mode": "commit" }).to_string(),
        deadline_ms: INSTALL_COMMIT_TIMEOUT_MS,
    }
}

/// The supervisor control endpoint file. `--control` wins, then the per-OS default under the
/// data dir: a filesystem socket on Unix, a port-and-token descriptor on Windows (ADR-0014).
#[cfg(unix)]
const CONTROL_FILE: &str = "control.sock";
#[cfg(windows)]
const CONTROL_FILE: &str = serapis_core::control::CONTROL_ENDPOINT_FILE;

pub fn control_path(cli: &Cli) -> PathBuf {
    if let Some(path) = &cli.control {
        return path.clone();
    }
    if let Some(data) = &cli.data_dir {
        return data.join(CONTROL_FILE);
    }
    default_data_dir().join(CONTROL_FILE)
}

fn default_data_dir() -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join("serapis");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".local/share/serapis");
        }
        PathBuf::from(".serapis")
    }
    #[cfg(not(unix))]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("Serapis");
        }
        PathBuf::from(".serapis")
    }
}

/// Run one command. The failure carries the exit code `main` returns.
pub fn execute(cli: &Cli) -> Result<(), Failure> {
    let path = control_path(cli);
    match &cli.command {
        Command::Status => {
            let response = call(&path, &status_request(1)).map_err(from_client)?;
            print_status(&response, cli.json)
        }
        Command::App {
            command:
                AppCommand::Launch {
                    package,
                    wait_ready,
                },
        } => {
            if *wait_ready {
                return Err(Failure::general(
                    "--wait-ready is not implemented yet; drop it to launch without waiting",
                ));
            }
            let response = call(&path, &launch_request(2, package)).map_err(from_client)?;
            payload(&response).map_err(Failure::general)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::json!({ "package": package, "status": "launched" })
                );
            } else {
                println!("launched {package}");
            }
            Ok(())
        }
        Command::App {
            command: AppCommand::Shot { package, output },
        } => {
            let response = call(&path, &screenshot_request(3, package)).map_err(from_client)?;
            let png = decode_screenshot(&response).map_err(Failure::general)?;
            std::fs::write(output, &png).map_err(|error| {
                Failure::general(format!("cannot write {}: {error}", output.display()))
            })?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::json!({
                        "output": output.display().to_string(),
                        "bytes": png.len(),
                    })
                );
            } else {
                println!("saved {} ({} bytes)", output.display(), png.len());
            }
            Ok(())
        }
        Command::App {
            command: AppCommand::Install { apk, reinstall },
        } => run_install(&path, apk, *reinstall, cli.json),
        other => Err(Failure::general(format!("not implemented: {other:?}"))),
    }
}

fn run_install(
    control: &std::path::Path,
    apk: &std::path::Path,
    reinstall: bool,
    json: bool,
) -> Result<(), Failure> {
    let bytes = std::fs::read(apk)
        .map_err(|error| Failure::general(format!("cannot read {}: {error}", apk.display())))?;
    let name = apk
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("upload.apk")
        .to_owned();

    // Every reply is checked: a failed `begin` or `chunk` must stop the upload, not be ignored.
    let response = call(
        control,
        &install_begin_request(10, &name, bytes.len(), reinstall),
    )
    .map_err(from_client)?;
    payload(&response).map_err(Failure::general)?;
    for chunk in bytes.chunks(INSTALL_CHUNK) {
        let response = call(control, &install_chunk_request(11, chunk)).map_err(from_client)?;
        payload(&response).map_err(Failure::general)?;
    }
    let response = call(control, &install_commit_request(12)).map_err(from_client)?;
    let result = payload(&response).map_err(Failure::general)?;
    let value: serde_json::Value = serde_json::from_str(result)
        .map_err(|error| Failure::general(format!("invalid install JSON: {error}")))?;

    // The RPC can succeed while `pm install` failed; the exit code must reflect that.
    if value.get("success").and_then(|value| value.as_bool()) == Some(false) {
        let reason = value
            .get("failure_reason")
            .and_then(|value| value.as_str())
            .or_else(|| value.get("output").and_then(|value| value.as_str()))
            .unwrap_or("install failed");
        return Err(Failure::general(format!("install failed: {reason}")));
    }

    if json {
        println!("{result}");
        return Ok(());
    }
    let output = value
        .get("output")
        .and_then(|value| value.as_str())
        .unwrap_or("ok");
    println!("installed {} ({output})", apk.display());
    Ok(())
}

fn payload(response: &Response) -> Result<&str, String> {
    if !response.ok {
        return Err(response
            .error
            .clone()
            .unwrap_or_else(|| "the agent reported an error".to_owned()));
    }
    response
        .result
        .as_deref()
        .ok_or_else(|| "the agent returned no result".to_owned())
}

fn print_status(response: &Response, json: bool) -> Result<(), Failure> {
    let result = payload(response).map_err(Failure::general)?;
    if json {
        println!("{result}");
        return Ok(());
    }
    let value: serde_json::Value = serde_json::from_str(result)
        .map_err(|error| Failure::general(format!("invalid status JSON: {error}")))?;
    let state = value
        .get("boot_state")
        .and_then(|value| value.as_str())
        .unwrap_or("unknown");
    let version = value
        .get("agent_version")
        .and_then(|value| value.as_str())
        .unwrap_or("unknown");
    println!("state: {state}");
    println!("agent: {version}");
    Ok(())
}

/// `getScreenshot` returns the base64 PNG in the response `result` string.
pub fn decode_screenshot(response: &Response) -> Result<Vec<u8>, String> {
    let result = payload(response)?;
    base64::engine::general_purpose::STANDARD
        .decode(result)
        .map_err(|error| format!("invalid base64: {error}"))
}
