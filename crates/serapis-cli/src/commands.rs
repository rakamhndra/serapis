//! Turns a parsed command into one RPC call and renders the response.

use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};
use std::time::{Duration, Instant, SystemTime};

use crate::cli::MAX_DISPLAYS;
use crate::image_setup;
use base64::Engine;
use serapis_agent_protocol::rpc::{Method, Request, Response};
use serapis_core::error::AppError;
use serapis_core::profile::GpuMode;
use serapis_core::session::{
    SessionConfig, SessionFileError, SessionRecord, config_path, state_path,
};
use serapis_core::state::State;
use serapis_provision::channel::Channel;

use crate::cli::{AppCommand, Cli, Command, DevCommand, LogsCommand, SessionCommand};
use crate::client::{ClientError, call, call_named};
use crate::diagnostics::{CollectOptions, collect_host_bundle_with, default_output_filename};
use crate::exit::Exit;

/// Written inside an extracted channel image; its presence means extraction finished.
const CHANNEL_MARKER: &str = ".serapis-channel";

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

pub fn launch_request(id: u64, package: &str, display: Option<u32>) -> Request {
    let mut params = serde_json::json!({ "package_name": package, "package": package });
    if let Some(display_id) = display {
        params["display_id"] = serde_json::json!(display_id);
    }
    Request {
        id,
        method: Method::LaunchApp,
        // `package_name` is the field in `docs/reference/control-api.md`; `package` stays so an
        // image whose agent predates the rename keeps answering. `display_id` is omitted unless
        // the caller targets a secondary scanout, so the legacy parameter shape is unchanged.
        params: params.to_string(),
        deadline_ms: LAUNCH_TIMEOUT_MS,
    }
}

/// The CLI accepts a `u32`, but the guest parses `display_id` as a Java `int`; rejecting values
/// above `i32::MAX` as a usage error avoids a confusing refusal from the agent later.
fn valid_display_id(display: Option<u32>) -> Result<Option<u32>, String> {
    match display {
        Some(id) if id > i32::MAX as u32 => {
            Err("--display must be between 0 and 2147483647".to_owned())
        }
        other => Ok(other),
    }
}

/// `focusTask` focuses a task, or queries the current focus when `task_id` is omitted.
pub fn focus_request(id: u64, task_id: Option<u64>) -> Request {
    let params = serapis_agent_protocol::window::WindowCommand::Focus { task_id }
        .params()
        .unwrap_or_else(|_| "{}".to_owned());
    Request {
        id,
        method: Method::FocusTask,
        params,
        deadline_ms: TIMEOUT_MS,
    }
}

/// `resizeTask` forces a task's display size and density.
pub fn resize_request(
    id: u64,
    task_id: u64,
    width: u32,
    height: u32,
    dpi: u32,
) -> Result<Request, String> {
    if task_id == 0 || task_id > i32::MAX as u64 {
        return Err(format!("task_id must be between 1 and {}", i32::MAX));
    }
    for (name, value) in [("--width", width), ("--height", height), ("--dpi", dpi)] {
        if value == 0 || value > i32::MAX as u32 {
            return Err(format!("{name} must be between 1 and {}", i32::MAX));
        }
    }
    let params = serapis_agent_protocol::window::WindowCommand::Resize {
        task_id,
        width,
        height,
        dpi,
    }
    .params()
    .map_err(|error| format!("invalid resize parameters: {error}"))?;
    Ok(Request {
        id,
        method: Method::ResizeTask,
        params,
        deadline_ms: TIMEOUT_MS,
    })
}

/// `closeTask` closes a task through the agent's stop path and clears its display overrides.
pub fn close_request(id: u64, task_id: u64) -> Result<Request, String> {
    if task_id == 0 || task_id > i32::MAX as u64 {
        return Err(format!("task_id must be between 1 and {}", i32::MAX));
    }
    let params = serapis_agent_protocol::window::WindowCommand::Close { task_id }
        .params()
        .map_err(|error| format!("invalid close parameters: {error}"))?;
    Ok(Request {
        id,
        method: Method::CloseTask,
        params,
        deadline_ms: TIMEOUT_MS,
    })
}

/// `getAppIcon` returns the guest-rendered icon for one package as square BGRA pixels.
pub fn app_icon_request(id: u64, package: &str) -> Result<Request, String> {
    if package.trim().is_empty() {
        return Err("package must not be empty".to_owned());
    }
    Ok(Request {
        id,
        method: Method::GetAppIcon,
        params: serde_json::json!({ "package_name": package }).to_string(),
        deadline_ms: TIMEOUT_MS,
    })
}

/// `getAppLabel` returns the installed package's application label.
pub fn app_label_request(id: u64, package: &str) -> Result<Request, String> {
    if package.trim().is_empty() {
        return Err("package must not be empty".to_owned());
    }
    Ok(Request {
        id,
        method: Method::GetAppLabel,
        // Same dual key as `launchApp` and `stopApp`; the agent accepts either spelling.
        params: serde_json::json!({ "package_name": package, "package": package }).to_string(),
        deadline_ms: TIMEOUT_MS,
    })
}

/// Encodes the guest's top-down BGRA rows as a 32-bit bottom-up BMP file.
pub fn encode_app_icon_bmp(
    icon: &serapis_agent_protocol::window::AppIcon,
) -> Result<Vec<u8>, String> {
    let width = i32::try_from(icon.width).map_err(|_| "icon width is out of range".to_owned())?;
    let height =
        i32::try_from(icon.height).map_err(|_| "icon height is out of range".to_owned())?;
    let stride = usize::try_from(icon.width)
        .ok()
        .and_then(|edge| edge.checked_mul(4))
        .ok_or_else(|| "icon width is out of range".to_owned())?;
    let rows =
        usize::try_from(icon.height).map_err(|_| "icon height is out of range".to_owned())?;
    let expected = stride
        .checked_mul(rows)
        .ok_or_else(|| "icon dimensions are out of range".to_owned())?;
    if icon.bgra.len() != expected {
        return Err(format!(
            "icon payload has {} bytes, expected {expected}",
            icon.bgra.len()
        ));
    }
    let pixel_bytes = u32::try_from(expected).map_err(|_| "icon is too large".to_owned())?;
    let file_size = 54u32
        .checked_add(pixel_bytes)
        .ok_or_else(|| "icon is too large".to_owned())?;
    let mut out = Vec::with_capacity(54 + expected);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&pixel_bytes.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for row in (0..rows).rev() {
        let start = row * stride;
        out.extend_from_slice(&icon.bgra[start..start + stride]);
    }
    Ok(out)
}

/// `getRuntimeStats` returns the guest's SurfaceFlinger layer count and available memory.
pub fn runtime_stats_request(id: u64) -> Request {
    Request {
        id,
        method: Method::GetRuntimeStats,
        params: "{}".to_owned(),
        deadline_ms: TIMEOUT_MS,
    }
}

/// `stopApp` takes the same dual key as `launchApp`, for the same backward compatibility.
pub fn stop_request(id: u64, package: &str) -> Request {
    Request {
        id,
        method: Method::StopApp,
        params: serde_json::json!({ "package_name": package, "package": package }).to_string(),
        deadline_ms: TIMEOUT_MS,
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

/// `listPackages` returns the installed packages.
pub fn list_packages_request(id: u64) -> Request {
    Request {
        id,
        method: Method::ListPackages,
        params: "{}".to_owned(),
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

/// The control endpoint inside one data dir.
pub fn control_path_for_data_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(CONTROL_FILE)
}

pub fn control_path(cli: &Cli) -> PathBuf {
    if let Some(path) = &cli.control {
        return path.clone();
    }
    if let Some(data) = &cli.data_dir {
        return control_path_for_data_dir(data);
    }
    control_path_for_data_dir(&default_data_dir())
}

/// The default data dir for this OS.
pub fn default_data_dir() -> PathBuf {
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
        Command::Status => run_status(cli),
        Command::Session {
            command: SessionCommand::Start { displays },
        } => run_session_start(cli, *displays),
        Command::Session {
            command: SessionCommand::Stop,
        } => run_session_stop(cli, &path),
        Command::App {
            command:
                AppCommand::Launch {
                    package,
                    display,
                    wait_ready,
                },
        } => {
            if *wait_ready {
                return Err(Failure::general(
                    "--wait-ready is not implemented yet; drop it to launch without waiting",
                ));
            }
            let display = valid_display_id(*display)
                .map_err(|message| Failure::new(AppError::Usage, message))?;
            let response =
                call(&path, &launch_request(2, package, display)).map_err(from_client)?;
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
            command: AppCommand::Focus { task_id },
        } => {
            let response = call(&path, &focus_request(6, *task_id)).map_err(from_client)?;
            let result = payload(&response).map_err(Failure::general)?;
            if cli.json {
                println!("{result}");
            } else {
                println!("focus: {result}");
            }
            Ok(())
        }
        Command::App {
            command:
                AppCommand::Resize {
                    task_id,
                    width,
                    height,
                    dpi,
                },
        } => {
            let request = resize_request(8, *task_id, *width, *height, *dpi)
                .map_err(|message| Failure::new(AppError::Usage, message))?;
            let response = call(&path, &request).map_err(from_client)?;
            let result = payload(&response).map_err(Failure::general)?;
            let state = serapis_agent_protocol::window::parse_resize_state(Some(result))
                .map_err(Failure::general)?;
            let state_json = serde_json::json!(&state);
            if cli.json {
                println!("{state_json}");
            } else {
                println!(
                    "resized task {} on display {} to {}x{} @ {} dpi",
                    state.task_id, state.display_id, state.width, state.height, state.dpi
                );
            }
            Ok(())
        }
        Command::App {
            command: AppCommand::Close { task_id },
        } => {
            let request = close_request(10, *task_id)
                .map_err(|message| Failure::new(AppError::Usage, message))?;
            let response = call(&path, &request).map_err(from_client)?;
            let result = payload(&response).map_err(Failure::general)?;
            let state = serapis_agent_protocol::window::parse_close_state(Some(result))
                .map_err(Failure::general)?;
            let state_json = serde_json::json!(&state);
            if cli.json {
                println!("{state_json}");
            } else {
                println!(
                    "closed task {} on display {} (cleared={}, stopped={})",
                    state.task_id, state.display_id, state.cleared, state.stopped
                );
            }
            Ok(())
        }
        Command::App {
            command: AppCommand::Icon { package, output },
        } => {
            let request = app_icon_request(11, package)
                .map_err(|message| Failure::new(AppError::Usage, message))?;
            let response = call(&path, &request).map_err(from_client)?;
            let result = payload(&response).map_err(Failure::general)?;
            let icon = serapis_agent_protocol::window::parse_app_icon(Some(result))
                .map_err(Failure::general)?;
            let bmp = encode_app_icon_bmp(&icon).map_err(Failure::general)?;
            std::fs::write(output, &bmp).map_err(|error| {
                Failure::general(format!("cannot write {}: {error}", output.display()))
            })?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::json!({
                        "output": output.display().to_string(),
                        "package": icon.package_name,
                        "width": icon.width,
                        "height": icon.height,
                        "bytes": bmp.len(),
                    })
                );
            } else {
                println!(
                    "saved {} ({} {}x{}, {} bytes)",
                    output.display(),
                    icon.package_name,
                    icon.width,
                    icon.height,
                    bmp.len()
                );
            }
            Ok(())
        }
        Command::App {
            command: AppCommand::Label { package },
        } => {
            let request = app_label_request(13, package)
                .map_err(|message| Failure::new(AppError::Usage, message))?;
            let response = call(&path, &request).map_err(from_client)?;
            let result = payload(&response).map_err(Failure::general)?;
            let app = serapis_agent_protocol::rpc::parse_app_label(Some(result))
                .map_err(Failure::general)?;
            if cli.json {
                println!("{}", serde_json::json!(&app));
            } else {
                println!("{}", app.label);
            }
            Ok(())
        }
        Command::App {
            command: AppCommand::Stop { package },
        } => {
            let response = call(&path, &stop_request(5, package)).map_err(from_client)?;
            payload(&response).map_err(Failure::general)?;
            if cli.json {
                println!(
                    "{}",
                    serde_json::json!({ "package": package, "status": "stopped" })
                );
            } else {
                println!("stopped {package}");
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
        Command::App {
            command: AppCommand::List,
        } => run_list(&path, cli.json),
        Command::Dev {
            command: DevCommand::Stats,
        } => {
            let response = call(&path, &runtime_stats_request(12)).map_err(from_client)?;
            let result = payload(&response).map_err(Failure::general)?;
            let stats = serapis_agent_protocol::stats::parse_runtime_stats(Some(result))
                .map_err(Failure::general)?;
            if cli.json {
                println!("{}", serde_json::json!(&stats));
            } else {
                println!(
                    "surface layers: {}; guest memory available: {} KiB",
                    stats.surface_layers, stats.mem_avail_kb
                );
            }
            Ok(())
        }
        Command::Init {
            vendor,
            channel,
            force,
            yes,
        } => run_init(cli, vendor.as_deref(), channel.as_deref(), *force, *yes),
        Command::Logs {
            command: LogsCommand::Collect { output },
        } => run_logs_collect(cli, output.as_deref()),
        other => Err(Failure::general(format!("not implemented: {other:?}"))),
    }
}

/// `init`: assemble the boot image set and the GPT disk from a vendor image directory, then write
/// the session config. Safe to run repeatedly: it skips when the artifacts already exist.
fn run_init(
    cli: &Cli,
    vendor: Option<&Path>,
    channel: Option<&str>,
    force: bool,
    yes: bool,
) -> Result<(), Failure> {
    if channel.is_some() && vendor.is_some() {
        return Err(Failure::new(
            AppError::Usage,
            "--vendor and --channel are mutually exclusive; pass one".to_owned(),
        ));
    }

    let data = data_dir(cli);
    let disk = data.join("gpt.raw");

    let ready = image_setup::launchable_image(&data);
    if ready && !force {
        if cli.json {
            println!(
                "{}",
                serde_json::json!({
                    "data_dir": data.display().to_string(),
                    "status": "already-initialized",
                })
            );
        } else {
            println!(
                "already initialized at {} (use --force --yes to rebuild)",
                data.display()
            );
        }
        return Ok(());
    }
    if force && !yes {
        return Err(Failure::general(
            "--force needs --yes to confirm the reset".to_owned(),
        ));
    }

    let vendor_dir = match channel {
        Some(reference) => install_from_channel(&data, reference)?,
        None => {
            let dir = vendor
                .map(Path::to_path_buf)
                .unwrap_or_else(|| data.join("vendor"));
            if !dir.is_dir() {
                return Err(Failure::new(
                    AppError::Prerequisite,
                    format!(
                        "no image to install from: {} is not a directory (pass --vendor <dir> or --channel <url>)",
                        dir.display()
                    ),
                ));
            }
            dir
        }
    };

    std::fs::create_dir_all(&data).map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!("cannot create {}: {error}", data.display()),
        )
    })?;

    if force {
        for name in [
            "kernel.bin",
            "initramfs.img",
            "bootconfig.txt",
            "super.raw",
            "gpt.raw",
            "session.json",
        ] {
            match std::fs::remove_file(data.join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(Failure::general(format!(
                        "cannot remove {} during reset: {error}",
                        data.join(name).display()
                    )));
                }
            }
        }
    }

    let assembled = image_setup::assemble_from_vendor_dir(
        &data,
        &vendor_dir,
        &cli.profile,
        &|| false,
        &mut |_| {},
    )
    .map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!(
                "cannot build the image from {}: {error}",
                vendor_dir.display()
            ),
        )
    })?;

    if cli.json {
        let names: Vec<&str> = assembled
            .artifacts
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "data_dir": data.display().to_string(),
                "disk": disk.display().to_string(),
                "artifacts": names,
                "partitions": assembled.partitions,
            })
        );
    } else {
        println!(
            "initialized {} ({} artifacts, {} partitions)",
            data.display(),
            assembled.artifacts.len(),
            assembled.partitions
        );
    }
    Ok(())
}

/// `init --channel`: fetch the channel, pick the newest entry, download it with `curl`, verify the
/// size and SHA-256, and extract it under `<data-dir>/images/<id>`.
///
/// The entry `id` is the SHA-256 of the archive, so a complete directory for that id is the same
/// bytes; it is reused instead of downloaded again. A failed download leaves no file behind
/// (`serapis_provision::verify_to` deletes the temporary sibling), and extraction never starts
/// before verification passes.
fn install_from_channel(data: &Path, reference: &str) -> Result<PathBuf, Failure> {
    let images = data.join("images");
    std::fs::create_dir_all(&images).map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!("cannot create {}: {error}", images.display()),
        )
    })?;

    let json = if reference.starts_with("http://") || reference.starts_with("https://") {
        curl_text(reference)?
    } else {
        std::fs::read_to_string(reference).map_err(|error| {
            Failure::new(
                AppError::Prerequisite,
                format!("cannot read channel {reference}: {error}"),
            )
        })?
    };
    let channel = Channel::from_json(&json).map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!("invalid channel {reference}: {error}"),
        )
    })?;
    let entry = channel.newest().ok_or_else(|| {
        Failure::new(
            AppError::Prerequisite,
            format!("channel {reference} has no entries"),
        )
    })?;

    let dir = images.join(&entry.id);
    if dir.join(CHANNEL_MARKER).is_file() {
        return Ok(dir);
    }

    // The zip only exists under this name after `verify_to` succeeded, so an existing file is a
    // verified copy; only the extraction has to be retried.
    let archive = images.join(format!("{}.zip", entry.id));
    if !archive.is_file() {
        download_verified(&entry.url, &archive, entry.size, &entry.id)?;
    }

    // A directory without the marker is a leftover from an interrupted run; replace it.
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|error| {
            Failure::new(
                AppError::Prerequisite,
                format!("cannot replace {}: {error}", dir.display()),
            )
        })?;
    }

    image_setup::safe_extract_archive(&archive, &dir, &|| false, &mut |_| {}).map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!("cannot extract {}: {error}", archive.display()),
        )
    })?;
    let marker = serde_json::json!({
        "datetime": entry.datetime,
        "id": entry.id,
        "url": entry.url,
        "size": entry.size,
    });
    if let Err(error) = std::fs::write(dir.join(CHANNEL_MARKER), marker.to_string()) {
        if let Err(cleanup) = std::fs::remove_dir_all(&dir)
            && cleanup.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!(
                "warning: cannot clean incomplete channel directory {}: {cleanup}",
                dir.display()
            );
        }
        return Err(Failure::new(
            AppError::Prerequisite,
            format!(
                "cannot write the channel marker in {}: {error}",
                dir.display()
            ),
        ));
    }
    Ok(dir)
}

fn hide_console(command: &mut ProcessCommand) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Runs `curl` and returns its stdout. Used for the small channel JSON.
fn curl_text(url: &str) -> Result<String, Failure> {
    let mut command = ProcessCommand::new("curl");
    command.args(["--fail", "--location", "--silent", "--show-error"]);
    command.arg(url);
    hide_console(&mut command);
    let output = command.output().map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!("cannot run curl (needed for --channel): {error}"),
        )
    })?;
    if !output.status.success() {
        return Err(Failure::new(
            AppError::Prerequisite,
            format!("cannot fetch {url}: curl exited with {}", output.status),
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!("the channel at {url} is not UTF-8: {error}"),
        )
    })
}

/// Streams `url` through `verify_to`, so the bytes are hashed as they arrive and the file only
/// appears at `target` after both the size and the digest match.
fn download_verified(url: &str, target: &Path, size: u64, sha256: &str) -> Result<(), Failure> {
    let mut command = ProcessCommand::new("curl");
    command
        .args(["--fail", "--location", "--silent", "--show-error"])
        .arg(url)
        .stdout(Stdio::piped());
    hide_console(&mut command);
    let mut child = command.spawn().map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!("cannot run curl (needed for --channel): {error}"),
        )
    })?;
    let stdout = child.stdout.take().ok_or_else(|| {
        Failure::new(
            AppError::Prerequisite,
            "curl started without a stdout pipe".to_owned(),
        )
    })?;

    let verified = serapis_provision::verify_to(stdout, target, size, sha256);
    let status = child.wait();
    verified.map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!("cannot download {url}: {error}"),
        )
    })?;
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(Failure::new(
            AppError::Prerequisite,
            format!("cannot download {url}: curl exited with {status}"),
        )),
        Err(error) => Err(Failure::new(
            AppError::Prerequisite,
            format!("cannot wait for curl: {error}"),
        )),
    }
}

fn run_logs_collect(cli: &Cli, output: Option<&Path>) -> Result<(), Failure> {
    let data = data_dir(cli);
    let now = SystemTime::now();
    let options = CollectOptions {
        now,
        ..CollectOptions::default()
    };
    let output = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(default_output_filename(now)));
    let report = collect_host_bundle_with(&data, &output, &options).map_err(|error| {
        Failure::general(format!(
            "cannot collect diagnostics for {} into {}: {error}",
            data.display(),
            output.display()
        ))
    })?;
    if cli.json {
        println!(
            "{}",
            serde_json::json!({
                "output": report.output.display().to_string(),
                "files": report.collected.len(),
                "stored_bytes": report.stored_bytes,
                "archive_bytes": report.archive_bytes,
                "missing": report.missing.len(),
                "skipped": report.skipped.len(),
                "timestamp_utc": report.timestamp_utc,
            })
        );
    } else {
        println!(
            "saved {} ({} files, {} bytes)",
            report.output.display(),
            report.collected.len(),
            report.archive_bytes
        );
    }
    Ok(())
}

/// `app list`: the installed packages, from the guest agent.
fn run_list(control: &Path, json: bool) -> Result<(), Failure> {
    let response = call(control, &list_packages_request(4)).map_err(from_client)?;
    let result = payload(&response).map_err(Failure::general)?;
    if json {
        println!("{result}");
        return Ok(());
    }
    let value: serde_json::Value = serde_json::from_str(result)
        .map_err(|error| Failure::general(format!("invalid package list: {error}")))?;
    let packages = value
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| Failure::general("the agent returned no package list".to_owned()))?;
    for package in packages {
        if let Some(name) = package.as_str() {
            println!("{name}");
        }
    }
    Ok(())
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

/// The data dir: `--data-dir`, else the per-OS default.
fn data_dir(cli: &Cli) -> PathBuf {
    cli.data_dir.clone().unwrap_or_else(default_data_dir)
}

/// `status` reads the session state file, so it works without the guest agent; when the state is
/// `ready` it adds the agent's `getStatus` fields (design W3 section 5).
fn run_status(cli: &Cli) -> Result<(), Failure> {
    let dir = data_dir(cli);
    let record = SessionRecord::read(&state_path(&dir)).ok();
    let state = record.as_ref().map(|record| record.state);
    let state_name = state.map(State::as_str).unwrap_or("stopped");

    let mut value = serde_json::json!({ "state": state_name });
    if let Some(record) = &record {
        value["pid"] = serde_json::json!(record.pid);
        value["updated_ms"] = serde_json::json!(record.updated_ms);
    }
    if state == Some(State::Ready)
        && let Ok(response) = call(&control_path(cli), &status_request(1))
        && let Ok(result) = payload(&response)
        && let Ok(agent) = serde_json::from_str::<serde_json::Value>(result)
    {
        value["agent"] = agent;
    }

    if cli.json {
        println!("{value}");
    } else {
        println!("state: {state_name}");
        if let Some(record) = &record {
            println!("pid: {}", record.pid);
        }
    }
    Ok(())
}

/// Start a process that outlives this CLI, with the whole detach policy in one place.
///
/// The child gets null standard streams and its own console-less process group, so a Ctrl+C or a
/// closed terminal does not tear down the session. On Windows it also must not inherit the
/// caller's redirected stdout or stderr: `std::process` creates the child with
/// `bInheritHandles = TRUE`, so every inheritable handle is copied, not only the three the caller
/// redirects. A harness that reads the CLI's output to EOF would then wait for the whole session
/// ([issue #10](https://github.com/rakamhndra/serapis/issues/10)).
///
/// # Windows side effect
///
/// After this call the standard handles stay non-inheritable for the rest of this process, so a
/// caller must not rely on a later child inheriting them. `session start` spawns nothing after the
/// supervisor, and no other code path calls this helper. The function stays public because the
/// regression test drives it directly rather than reimplementing the detach policy.
pub fn spawn_detached(command: &mut ProcessCommand) -> std::io::Result<std::process::Child> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    // A console Ctrl+C or closing the terminal delivers CTRL_C_EVENT/CTRL_CLOSE_EVENT to every
    // process attached to the console, which would tear down the VM just started.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
        if let Err(error) = serapis_vmm_control::win32::clear_std_handle_inheritance() {
            // A hygiene step must not stop a session that would otherwise work. Keep the failure
            // visible: without the clear, a caller that captures the output can wait for EOF
            // until the session stops.
            eprintln!(
                "warning: cannot clear the standard-handle inheritance for the supervisor: {error}"
            );
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group lets `session stop` signal the supervisor and crosvm together
        // without the terminal's Ctrl+C reaching them.
        command.process_group(0);
    }

    command.spawn()
}

/// `session start`: read the config, spawn the supervisor detached, and wait for the VM to be up.
fn run_session_start(cli: &Cli, displays: u32) -> Result<(), Failure> {
    let dir = data_dir(cli);
    let config_file = config_path(&dir);
    let config = SessionConfig::read(&config_file).map_err(|error| {
        Failure::new(
            AppError::Prerequisite,
            format!(
                "no session config at {}: {error}. Run `serapis init` first.",
                config_file.display()
            ),
        )
    })?;
    validate_displays(config.gpu_mode, displays)
        .map_err(|reason| Failure::new(AppError::Incompatible, reason))?;

    let supervisor = supervisor_binary()?;
    let crosvm = resolve_binary("SERAPIS_CROSVM", "crosvm.exe", "crosvm")?;
    #[cfg(windows)]
    if std::env::var_os("SERAPIS_SENSORS_HOST").is_some() {
        eprintln!(
            "warning: SERAPIS_SENSORS_HOST is ignored on Windows; the supervisor uses the built-in sensors responder"
        );
    }
    #[cfg(unix)]
    let sensors_host = {
        let path = resolve_sensors_host()?;
        // Sensors are required for `boot_completed` (M0 evidence), so a missing responder script
        // must fail here with a clear prerequisite error rather than let the supervisor spawn
        // `python3` on a path that does not exist and leave the session waiting to a timeout.
        require_file(&path, "the sensors host script")?;
        path
    };
    // The supervisor's `--root` is the data dir, so its `control.json` sits where the CLI looks
    // for it (`control_path`) and its `state.json` matches `state_path`.
    let root = dir.clone();
    std::fs::create_dir_all(&root)
        .map_err(|error| Failure::general(format!("cannot create {}: {error}", root.display())))?;

    // A stale state file from a previous run would make the wait below return at once.
    let state_file = state_path(&dir);
    let _ = std::fs::remove_file(&state_file);

    let mut command = ProcessCommand::new(&supervisor);
    command
        .arg("--crosvm")
        .arg(&crosvm)
        .arg("--root")
        .arg(&root)
        .arg("--kernel")
        .arg(config.image_dir.join("kernel.bin"))
        .arg("--initrd")
        .arg(config.image_dir.join("initramfs.img"))
        .arg("--block")
        .arg(&config.disk)
        .arg("--mem")
        .arg(config.memory_mb.to_string())
        .arg("--session")
        .arg(&config.session)
        .arg("--profile")
        .arg(&config.profile)
        .arg("--sensors");
    #[cfg(unix)]
    command.arg("--sensors-host").arg(&sensors_host);

    if let Some(gpu) = gpu_argument(config.gpu_mode, displays) {
        command.arg("--gpu-argument").arg(gpu);
    }
    command.arg("--display-inputs").arg(displays.to_string());
    let child = spawn_detached(&mut command).map_err(|error| {
        Failure::general(format!("cannot start {}: {error}", supervisor.display()))
    })?;

    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(record) = SessionRecord::read(&state_file) {
            match record.state {
                State::Booting | State::Ready => {
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::json!({
                                "state": record.state.as_str(),
                                "pid": record.pid,
                            })
                        );
                    } else {
                        println!(
                            "session started ({}), pid {}",
                            record.state.as_str(),
                            record.pid
                        );
                    }
                    return Ok(());
                }
                State::Failed => {
                    return Err(Failure::new(
                        AppError::GuestBoot,
                        "the guest failed to start".to_owned(),
                    ));
                }
                _ => {}
            }
        }
        if Instant::now() >= deadline {
            return Err(Failure::new(
                AppError::Prerequisite,
                format!(
                    "the supervisor (pid {}) did not start the VM in time",
                    child.id()
                ),
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// What `session stop` should do with the recorded session, decided from the state file alone.
#[derive(Debug, PartialEq, Eq)]
enum StopPlan {
    /// No session is recorded; the stop is a no-op.
    Nothing,
    /// The guest is ready; ask the supervisor to stop over the control socket, then wait for it to
    /// exit so its final state write cannot be read back after the record is cleared.
    Graceful(u32),
    /// The guest is not ready; terminate the supervisor tree by pid.
    Terminate(u32),
}

/// Decide how to stop, from the state file alone.
///
/// A *missing* file means there is no session, so the stop is idempotent. A file that exists but
/// cannot be read or decoded is an error: reporting "stopping" and exiting 0 there would claim the
/// VM was stopped while it keeps running, which acceptance row 9 forbids.
fn stop_plan(state_file: &Path) -> Result<StopPlan, Failure> {
    match SessionRecord::read(state_file) {
        Ok(record) => Ok(match record.state {
            State::Ready => StopPlan::Graceful(record.pid),
            _ => StopPlan::Terminate(record.pid),
        }),
        Err(SessionFileError::Read { source, .. })
            if source.kind() == std::io::ErrorKind::NotFound =>
        {
            Ok(StopPlan::Nothing)
        }
        Err(error) => Err(Failure::general(format!(
            "cannot read the session state: {error}"
        ))),
    }
}

/// Remove the recorded session after a stop, best effort.
///
/// Clearing it makes a repeat stop a no-op and closes the window in which a recorded pid could be
/// reused by an unrelated process group before the next `session start`.
fn forget_session(state_file: &Path) {
    let _ = std::fs::remove_file(state_file);
}

/// `session stop`: a graceful stop over the control socket when the guest is ready, otherwise a
/// termination of the supervisor tree, so no `crosvm` is left (acceptance row 9).
///
/// The control loop only runs after `boot_completed`, so before READY (for example while the
/// guest agent is still Track A) the reserved method cannot be answered; the pid from the state
/// file is the fallback.
fn run_session_stop(cli: &Cli, control: &Path) -> Result<(), Failure> {
    let dir = data_dir(cli);
    match stop_plan(&state_path(&dir))? {
        StopPlan::Nothing => {}
        StopPlan::Graceful(pid) => {
            let response =
                call_named(control, 1, "session.stop", "{}", 5_000).map_err(from_client)?;
            if !response.ok {
                return Err(Failure::general(
                    response
                        .error
                        .unwrap_or_else(|| "the supervisor refused to stop".to_owned()),
                ));
            }
            // The supervisor writes `shutting_down` as it winds down, and that write can land
            // after this call returns. Wait for it to exit before the record is cleared, so a
            // later `status` cannot report a shutdown that already finished.
            wait_for_exit(pid);
        }
        StopPlan::Terminate(pid) => terminate_tree(pid)?,
    }

    // A completed stop forgets the record, so a repeat stop hits `StopPlan::Nothing` and the pid
    // cannot later be reused to signal an unrelated process group.
    forget_session(&state_path(&dir));

    if cli.json {
        println!("{}", serde_json::json!({ "state": "stopping" }));
    } else {
        println!("stopping");
    }
    Ok(())
}

/// Stop the supervisor and everything it spawned, by pid.
#[cfg(windows)]
fn terminate_tree(pid: u32) -> Result<(), Failure> {
    let mut command = ProcessCommand::new("taskkill");
    command.args(["/PID", &pid.to_string(), "/T", "/F"]);
    hide_console(&mut command);
    let status = command
        .status()
        .map_err(|error| Failure::general(format!("cannot run taskkill: {error}")))?;
    if !status.success() {
        // A failure here usually means the process is already gone (a repeat stop, or a supervisor
        // that crashed). The stop's goal is met, so warn rather than fail; the record is cleared
        // afterwards so a repeat stop is a no-op.
        eprintln!("warning: taskkill reported failure for pid {pid}; it may already be gone");
    }
    Ok(())
}

/// Stop the supervisor and everything it spawned, by pid.
#[cfg(unix)]
fn terminate_tree(pid: u32) -> Result<(), Failure> {
    // The supervisor runs in its own process group whose id is its pid (`run_session_start` sets
    // `process_group(0)`), so signalling the group with a negative pid reaches crosvm and its
    // children too. Signalling only the supervisor would orphan crosvm, which keeps the disk image
    // and control sockets busy. `--` ends the options so `-<pid>` is read as a process group.
    let status = ProcessCommand::new("kill")
        .args(["--", &format!("-{pid}")])
        .status()
        .map_err(|error| Failure::general(format!("cannot run kill: {error}")))?;
    if !status.success() {
        // `kill` fails when the group no longer exists, which is the goal of the stop (a repeat
        // stop, or a supervisor and crosvm that already exited). Warn rather than fail; the record
        // is cleared afterwards so a repeat stop is a no-op.
        eprintln!("warning: kill reported failure for process group {pid}; it may already be gone");
    }
    Ok(())
}

/// Wait (bounded) for the supervisor to exit after a graceful stop, then make sure its tree is
/// gone. Without the wait, the `shutting_down` write it makes as it exits can land after the stop
/// returned and be read back as the current state.
fn wait_for_exit(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if !process_alive(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let _ = terminate_tree(pid);
}

/// Whether the process with `pid` is still running.
#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    let mut command = ProcessCommand::new("tasklist");
    command.args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]);
    hide_console(&mut command);
    match command.output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\"")),
        // If the check cannot run, assume it is alive so the caller falls back to a termination.
        Err(_) => true,
    }
}

/// Whether the process group with id `pid` still has members.
#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    ProcessCommand::new("kill")
        .args(["-0", "--", &format!("-{pid}")])
        .status()
        .map(|status| status.success())
        .unwrap_or(true)
}

/// The supervisor binary: `SERAPIS_SUPERVISOR`, else a sibling of this executable.
fn supervisor_binary() -> Result<PathBuf, Failure> {
    if let Some(path) = std::env::var_os("SERAPIS_SUPERVISOR") {
        return Ok(PathBuf::from(path));
    }
    sibling_binary(if cfg!(windows) {
        "serapis-supervisor.exe"
    } else {
        "serapis-supervisor"
    })
}

/// A helper binary: an env override, else a sibling of this executable.
fn resolve_binary(env: &str, windows_name: &str, unix_name: &str) -> Result<PathBuf, Failure> {
    if let Some(path) = std::env::var_os(env) {
        return Ok(PathBuf::from(path));
    }
    sibling_binary(if cfg!(windows) {
        windows_name
    } else {
        unix_name
    })
}

/// The Unix sensors host script: `SERAPIS_SENSORS_HOST`, else a sibling of this executable.
#[cfg(unix)]
fn resolve_sensors_host() -> Result<PathBuf, Failure> {
    if let Some(path) = std::env::var_os("SERAPIS_SENSORS_HOST") {
        return Ok(PathBuf::from(path));
    }
    sibling_binary("sensors_host.py")
}

/// Fail with a prerequisite error when a file the run needs is not there.
#[cfg(any(unix, test))]
fn require_file(path: &Path, what: &str) -> Result<(), Failure> {
    if path.is_file() {
        Ok(())
    } else {
        Err(Failure::new(
            AppError::Prerequisite,
            format!("{what} is missing at {}", path.display()),
        ))
    }
}

fn sibling_binary(name: &str) -> Result<PathBuf, Failure> {
    let exe = std::env::current_exe()
        .map_err(|error| Failure::general(format!("cannot find this executable: {error}")))?;
    let dir = exe
        .parent()
        .ok_or_else(|| Failure::general("this executable has no directory"))?;
    Ok(dir.join(name))
}

/// Reject a display pool the chosen GPU mode cannot host before the supervisor starts.
fn validate_displays(mode: GpuMode, displays: u32) -> Result<(), String> {
    if displays == 0 || displays > MAX_DISPLAYS {
        return Err(format!("--displays must be between 1 and {MAX_DISPLAYS}"));
    }
    if displays > 1 && mode != GpuMode::Guest {
        let current = match mode {
            GpuMode::Host => "host",
            GpuMode::Guest => "guest",
            GpuMode::None => "none",
        };
        return Err(format!(
            "--displays above 1 requires gpu_mode = \"guest\" in the session config (current: {current})"
        ));
    }
    Ok(())
}

/// The `--gpu` value for a mode; `None` means no `--gpu-argument`.
fn gpu_argument(mode: GpuMode, displays: u32) -> Option<String> {
    let backend = match mode {
        GpuMode::Host => "gfxstream",
        GpuMode::Guest => "2d",
        GpuMode::None => return None,
    };
    // This ordering is a cross-crate contract with `guest_windows_by_area` in
    // `serapis-vmm-control`: scanout 0 is the largest client area and each later scanout is
    // strictly smaller, so the shell's descending-area list indexes the same scanout number.
    let count = usize::try_from(displays).unwrap_or(1).max(1);
    let mut windows = Vec::with_capacity(count);
    for index in 0..count {
        let width = 720_i32 - i32::try_from(index).unwrap_or(0).saturating_mul(20);
        let height = 1280_i32 - i32::try_from(index).unwrap_or(0).saturating_mul(40);
        windows.push(format!("[mode=windowed[{width},{height}]]"));
    }
    Some(format!(
        "displays=[{}],backend={backend}",
        windows.join(",")
    ))
}

/// `getScreenshot` returns the base64 PNG in the response `result` string.
pub fn decode_screenshot(response: &Response) -> Result<Vec<u8>, String> {
    let result = payload(response)?;
    base64::engine::general_purpose::STANDARD
        .decode(result)
        .map_err(|error| format!("invalid base64: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_icon_bmp_has_a_32_bit_header_and_bottom_up_rows() {
        let icon = serapis_agent_protocol::window::AppIcon {
            package_name: "com.example".to_owned(),
            width: 2,
            height: 2,
            bgra: vec![
                1, 2, 3, 4, 5, 6, 7, 8, // top row
                9, 10, 11, 12, 13, 14, 15, 16, // bottom row
            ],
        };
        let bmp = encode_app_icon_bmp(&icon).unwrap();
        assert_eq!(bmp.len(), 54 + 16);
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(u32::from_le_bytes(bmp[2..6].try_into().unwrap()), 70);
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 54);
        assert_eq!(u32::from_le_bytes(bmp[14..18].try_into().unwrap()), 40);
        assert_eq!(i32::from_le_bytes(bmp[18..22].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(bmp[26..28].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(bmp[28..30].try_into().unwrap()), 32);
        assert_eq!(&bmp[54..58], &[9, 10, 11, 12]);
        assert_eq!(&bmp[62..66], &[1, 2, 3, 4]);

        let short = serapis_agent_protocol::window::AppIcon {
            bgra: vec![0; 3],
            ..icon
        };
        assert!(encode_app_icon_bmp(&short).is_err());
    }

    #[test]
    fn the_gpu_argument_matches_the_mode() {
        assert_eq!(
            gpu_argument(GpuMode::Guest, 1).as_deref(),
            Some("displays=[[mode=windowed[720,1280]]],backend=2d")
        );
        assert_eq!(
            gpu_argument(GpuMode::Host, 1).as_deref(),
            Some("displays=[[mode=windowed[720,1280]]],backend=gfxstream")
        );
        assert_eq!(gpu_argument(GpuMode::None, 1), None);
    }

    #[test]
    fn multiple_guest_displays_have_distinct_initial_sizes() {
        let argument = gpu_argument(GpuMode::Guest, 3).expect("three guest displays");
        assert_eq!(
            argument,
            "displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]]],backend=2d"
        );
    }

    #[test]
    fn a_display_pool_above_the_crosvm_limit_is_rejected() {
        assert!(validate_displays(GpuMode::Guest, 1).is_ok());
        assert!(validate_displays(GpuMode::Guest, 16).is_ok());
        assert!(validate_displays(GpuMode::Guest, 0).is_err());
        assert!(validate_displays(GpuMode::Guest, 17).is_err());
        assert!(validate_displays(GpuMode::Host, 1).is_ok());
        assert!(validate_displays(GpuMode::None, 1).is_ok());
        assert!(validate_displays(GpuMode::Host, 2).is_err());
        assert!(validate_displays(GpuMode::None, 2).is_err());
    }

    #[test]
    fn the_control_path_follows_the_shell_data_dir() {
        use clap::Parser;
        let dir = PathBuf::from("custom-data");
        let cli = Cli::try_parse_from(["serapis", "--data-dir", "custom-data", "status"]).unwrap();
        assert_eq!(control_path(&cli), control_path_for_data_dir(&dir));
    }

    #[test]
    fn a_close_request_encodes_the_task_id() {
        let request = close_request(10, 14).unwrap();
        assert_eq!(request.id, 10);
        assert_eq!(request.method, Method::CloseTask);
        assert_eq!(request.deadline_ms, 5_000);
        let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
        assert_eq!(params, serde_json::json!({ "task_id": 14 }));
        assert!(close_request(10, 0).is_err());
        assert!(close_request(10, i32::MAX as u64 + 1).is_err());
    }

    #[test]
    fn a_resize_request_encodes_the_task_size_and_density() {
        let request = resize_request(9, 14, 335, 1200, 160).unwrap();
        assert_eq!(request.method, Method::ResizeTask);
        let params: serde_json::Value = serde_json::from_str(&request.params).unwrap();
        assert_eq!(
            params,
            serde_json::json!({
                "task_id": 14,
                "width": 335,
                "height": 1200,
                "dpi": 160,
            })
        );
        assert!(resize_request(9, 0, 335, 1200, 160).is_err());
        assert!(resize_request(9, i32::MAX as u64 + 1, 335, 1200, 160).is_err());
        assert!(resize_request(9, 14, 0, 1200, 160).is_err());
        assert!(resize_request(9, 14, 335, 1200, 0).is_err());
        assert!(resize_request(9, 14, i32::MAX as u32 + 1, 1200, 160).is_err());
    }

    #[test]
    fn a_display_id_above_i32_max_is_rejected() {
        assert_eq!(valid_display_id(Some(2)), Ok(Some(2)));
        assert_eq!(valid_display_id(None), Ok(None));
        assert!(valid_display_id(Some(i32::MAX as u32 + 1)).is_err());
    }

    fn state_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("serapis-cli-stop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The pid this test harness runs under is not necessarily a process-group leader, so asking
    /// `process_alive` about it would test the platform's group semantics rather than the check.
    /// Start a process that is its own group leader, the way `session start` starts the supervisor,
    /// and ask about that pid instead.
    #[cfg(unix)]
    #[test]
    fn process_alive_sees_a_group_leader_and_not_a_finished_one() {
        use std::os::unix::process::CommandExt;

        let mut child = ProcessCommand::new("sleep")
            .arg("60")
            .process_group(0)
            .spawn()
            .expect("spawn sleep");
        let pid = child.id();
        assert!(process_alive(pid), "the leader {pid} is running");
        child.kill().expect("kill sleep");
        child.wait().expect("reap sleep");
        assert!(!process_alive(pid), "a reaped leader {pid} is gone");
    }

    #[cfg(windows)]
    #[test]
    fn process_alive_sees_this_process() {
        assert!(process_alive(std::process::id()));
    }

    #[test]
    fn a_missing_state_file_plans_no_stop() {
        let dir = state_dir("missing");
        assert_eq!(stop_plan(&state_path(&dir)).unwrap(), StopPlan::Nothing);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unreadable_state_file_is_an_error_not_a_silent_stop() {
        let dir = state_dir("corrupt");
        let path = state_path(&dir);
        std::fs::write(&path, b"{ not json").unwrap();
        assert!(stop_plan(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_ready_record_plans_a_graceful_stop() {
        let dir = state_dir("ready");
        let path = state_path(&dir);
        SessionRecord::now(State::Ready, 4242).write(&path).unwrap();
        assert_eq!(stop_plan(&path).unwrap(), StopPlan::Graceful(4242));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_not_ready_record_plans_a_termination_by_pid() {
        let dir = state_dir("booting");
        let path = state_path(&dir);
        SessionRecord::now(State::Booting, 4242)
            .write(&path)
            .unwrap();
        assert_eq!(stop_plan(&path).unwrap(), StopPlan::Terminate(4242));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_required_file_is_a_prerequisite_error() {
        let dir = state_dir("require");
        let script = dir.join("sensors_host.py");
        assert!(require_file(&script, "the sensors host script").is_err());

        std::fs::write(&script, b"#!/usr/bin/env python\n").unwrap();
        assert!(require_file(&script, "the sensors host script").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stopped_session_is_forgotten() {
        let dir = state_dir("forget");
        let path = state_path(&dir);
        SessionRecord::now(State::Booting, 4242)
            .write(&path)
            .unwrap();
        assert_eq!(stop_plan(&path).unwrap(), StopPlan::Terminate(4242));

        forget_session(&path);

        assert_eq!(
            stop_plan(&path).unwrap(),
            StopPlan::Nothing,
            "a repeat stop must be a no-op"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
