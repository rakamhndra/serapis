//! One-click pinned scrcpy download, SHA-256 verification, safe extraction, and folder picker.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::phone_tools::{ToolKind, find_tool_in_dir};

pub use serapis_provision::channel_v2::progress_percent;

/// Pinned official scrcpy release archive for Windows x64.
pub const SCRCPY_WIN64_URL: &str =
    "https://github.com/Genymobile/scrcpy/releases/download/v5.1/scrcpy-win64-v5.1.zip";
/// Pinned SHA-256 digest of the official scrcpy v5.1 Windows x64 archive.
pub const SCRCPY_WIN64_SHA256: &str =
    "c605b06a5875f54dcceecc499dcee0eca0e3102ecfacf738660c12dbcbdc78d4";

/// Reason an archive entry path was rejected before extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchivePathError {
    Empty,
    Absolute,
    DrivePrefix,
    ParentTraversal,
    InvalidComponent,
}

/// Live progress for the scrcpy archive download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhoneToolsProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

impl PhoneToolsProgress {
    /// Percentage clamped to `0..=100`, or zero when the response had no content length.
    pub fn percent(&self) -> u8 {
        progress_percent(self.downloaded_bytes, self.total_bytes.unwrap_or(0))
    }
}

/// Reject absolute paths, drive prefixes, parent traversal, and ambiguous components.
pub fn validate_archive_entry(entry: &str) -> Result<(), ArchivePathError> {
    if entry.is_empty() {
        return Err(ArchivePathError::Empty);
    }
    if entry.starts_with('/') || entry.starts_with('\\') {
        return Err(ArchivePathError::Absolute);
    }
    let bytes = entry.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(ArchivePathError::DrivePrefix);
    }
    if entry.contains('\0') {
        return Err(ArchivePathError::InvalidComponent);
    }
    let mut has_component = false;
    for component in entry.split(['/', '\\']) {
        if component.is_empty() {
            continue;
        }
        has_component = true;
        if component == ".." {
            return Err(ArchivePathError::ParentTraversal);
        }
        if component == "." || component.contains(':') {
            return Err(ArchivePathError::InvalidComponent);
        }
    }
    if has_component {
        Ok(())
    } else {
        Err(ArchivePathError::Absolute)
    }
}

/// Verify a downloaded archive against an expected SHA-256 and remove it on any failure.
pub fn verify_downloaded_archive(path: &Path, expected_sha256: &str) -> Result<(), String> {
    match serapis_provision::channel_v2::verify_sha256(path, expected_sha256) {
        Ok(()) => Ok(()),
        Err(error) => {
            crate::shell_log!("archive verification failed: {error}");
            let label = if matches!(
                error,
                serapis_provision::channel_v2::DownloadError::DigestMismatch
            ) {
                "SHA-256 mismatch"
            } else {
                "Verification failed"
            };
            match std::fs::remove_file(path) {
                Ok(()) => Err(label.to_owned()),
                Err(remove_error) if remove_error.kind() == std::io::ErrorKind::NotFound => {
                    Err(label.to_owned())
                }
                Err(remove_error) => {
                    crate::shell_log!("archive cleanup failed: {remove_error}");
                    Err("Cleanup failed".to_owned())
                }
            }
        }
    }
}

/// Verify the pinned scrcpy archive digest and remove it on mismatch.
pub fn verify_scrcpy_archive(path: &Path) -> Result<(), String> {
    verify_downloaded_archive(path, SCRCPY_WIN64_SHA256)
}

/// Destination folder for the managed scrcpy installation.
pub fn scrcpy_install_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("tools").join("scrcpy")
}

/// Validate that a folder contains both tool executables.
pub fn validate_tools_folder(directory: &Path) -> Result<(), String> {
    if !directory.is_dir() {
        return Err("Tools folder missing".to_owned());
    }
    if find_tool_in_dir(ToolKind::Adb, directory).is_none() {
        return Err("ADB missing".to_owned());
    }
    if find_tool_in_dir(ToolKind::Scrcpy, directory).is_none() {
        return Err("scrcpy missing".to_owned());
    }
    Ok(())
}

/// Remove the Serapis-managed tools root and any configured tools folder.
///
/// The managed `<data-dir>/tools` root is always removed when present.
/// A configured folder outside that root is removed only when it is not the data directory, an
/// ancestor of the data directory, or a filesystem root, so a stale setting cannot delete user data.
pub fn delete_phone_tools(data_dir: &Path, configured: Option<&Path>) -> Result<(), String> {
    let managed_root = data_dir.join("tools");
    if let Some(directory) = configured
        && !directory.starts_with(&managed_root)
        && !is_safe_configured_tools_dir(directory, data_dir)
    {
        crate::shell_log!(
            "phone tools delete refused unsafe folder: {}",
            directory.display()
        );
        return Err("Delete failed".to_owned());
    }
    remove_tools_path(&managed_root)?;
    if let Some(directory) = configured
        && !directory.starts_with(&managed_root)
    {
        remove_tools_path(directory)?;
    }
    Ok(())
}

fn is_safe_configured_tools_dir(directory: &Path, data_dir: &Path) -> bool {
    if directory.as_os_str().is_empty() || directory.parent().is_none() {
        return false;
    }
    let absolute = |path: &Path| {
        std::fs::canonicalize(path)
            .or_else(|_| std::path::absolute(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let directory = absolute(directory);
    let data_dir = absolute(data_dir);
    directory != data_dir && !data_dir.starts_with(&directory)
}

fn remove_tools_path(path: &Path) -> Result<(), String> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            crate::shell_log!("phone tools delete probe failed: {error}");
            return Err("Delete failed".to_owned());
        }
    };
    let result = if metadata.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    result.map_err(|error| {
        crate::shell_log!("phone tools delete failed: {error}");
        "Delete failed".to_owned()
    })
}

/// Download, verify, extract, and install the pinned scrcpy release into `<data-dir>/tools/scrcpy`.
pub fn setup_phone_tools<F>(
    data_dir: &Path,
    cancel: &AtomicBool,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(PhoneToolsProgress),
{
    #[cfg(windows)]
    {
        setup_phone_tools_windows(data_dir, cancel, on_progress)
    }
    #[cfg(not(windows))]
    {
        let _ = (data_dir, cancel, on_progress);
        Err("Windows only".to_owned())
    }
}

/// Open the native folder picker for a phone tools directory.
pub fn pick_phone_tools_folder() -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        let Some(powershell) = crate::phone_tools::resolve_windows_system_tool("powershell.exe")
        else {
            return Err("Picker failed".to_owned());
        };
        const SCRIPT: &str = "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select folder containing adb and scrcpy'; $d.ShowNewFolderButton = $true; if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { [Console]::Out.Write($d.SelectedPath) }";
        let mut command = std::process::Command::new(powershell);
        command.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", SCRIPT]);
        hide_console(&mut command);
        let output = command.output().map_err(|error| {
            crate::shell_log!("folder picker failed: {error}");
            "Picker failed".to_owned()
        })?;
        if !output.status.success() {
            return Err("Picker failed".to_owned());
        }
        let selected = String::from_utf8_lossy(&output.stdout)
            .trim_end_matches(['\r', '\n'])
            .to_owned();
        if selected.is_empty() {
            return Ok(None);
        }
        Ok(Some(PathBuf::from(selected)))
    }
    #[cfg(not(windows))]
    {
        Err("Picker unavailable".to_owned())
    }
}

#[cfg(windows)]
fn hide_console(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(windows)]
fn cancel_requested(cancel: &AtomicBool) -> bool {
    cancel.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(windows)]
fn setup_phone_tools_windows<F>(
    data_dir: &Path,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(PhoneToolsProgress),
{
    if cancel_requested(cancel) {
        return Err("Download cancelled".to_owned());
    }
    let tools_root = data_dir.join("tools");
    if let Err(error) = std::fs::create_dir_all(&tools_root) {
        crate::shell_log!("scrcpy setup folder creation failed: {error}");
        return Err("Phone tools failed".to_owned());
    }
    let downloads = tools_root.join(".downloads");
    if let Err(error) = std::fs::create_dir_all(&downloads) {
        crate::shell_log!("scrcpy downloads folder creation failed: {error}");
        return Err("Phone tools failed".to_owned());
    }
    let archive = downloads.join("scrcpy-win64-v5.1.zip");
    let headers = downloads.join("scrcpy-win64-v5.1.zip.headers");
    remove_file_if_exists(&archive)?;
    remove_file_if_exists(&headers)?;
    let download = download_scrcpy_archive(&archive, &headers, cancel, &mut on_progress);
    let cleanup_headers = remove_file_if_exists(&headers);
    if let Err(error) = download {
        let cleanup_archive = remove_file_if_exists(&archive);
        cleanup_headers?;
        cleanup_archive?;
        return Err(error);
    }
    cleanup_headers?;
    if cancel_requested(cancel) {
        remove_file_if_exists(&archive)?;
        return Err("Download cancelled".to_owned());
    }
    if let Err(error) = verify_scrcpy_archive(&archive) {
        let cleanup = remove_file_if_exists(&archive);
        cleanup?;
        return Err(error);
    }
    if cancel_requested(cancel) {
        remove_file_if_exists(&archive)?;
        return Err("Download cancelled".to_owned());
    }
    let staging = tools_root.join(format!(".scrcpy-stage-{}", std::process::id()));
    if staging.exists()
        && let Err(error) = std::fs::remove_dir_all(&staging)
    {
        crate::shell_log!("scrcpy staging cleanup failed: {error}");
        let cleanup = remove_file_if_exists(&archive);
        cleanup?;
        return Err("Cleanup failed".to_owned());
    }
    if let Err(error) = std::fs::create_dir_all(&staging) {
        crate::shell_log!("scrcpy staging creation failed: {error}");
        let cleanup = remove_file_if_exists(&archive);
        cleanup?;
        return Err("Extract failed".to_owned());
    }
    let result = extract_and_install(&archive, &staging, &tools_root.join("scrcpy"), cancel);
    let cleanup_archive = remove_file_if_exists(&archive);
    let cleanup_staging = if staging.exists() {
        match std::fs::remove_dir_all(&staging) {
            Ok(()) => Ok(()),
            Err(error) => {
                crate::shell_log!("scrcpy staging removal failed: {error}");
                Err("Cleanup failed".to_owned())
            }
        }
    } else {
        Ok(())
    };
    if let Err(error) = result {
        cleanup_archive?;
        cleanup_staging?;
        return Err(error);
    }
    if let Err(error) = cleanup_archive {
        crate::shell_log!("scrcpy archive cleanup failed: {error}");
    }
    if let Err(error) = cleanup_staging {
        crate::shell_log!("scrcpy staging cleanup failed: {error}");
    }
    result
}

#[cfg(windows)]
fn download_scrcpy_archive<F>(
    archive: &Path,
    headers: &Path,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(PhoneToolsProgress),
{
    use std::process::Stdio;
    let Some(curl) = crate::phone_tools::resolve_windows_system_tool("curl.exe") else {
        crate::shell_log!("scrcpy download could not resolve system curl.exe");
        return Err("Download failed".to_owned());
    };
    let mut command = std::process::Command::new(curl);
    command.args([
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--globoff",
        "--connect-timeout",
        "15",
        "--speed-limit",
        "1024",
        "--speed-time",
        "30",
        "--max-time",
        "3600",
        "--output",
    ]);
    command.arg(archive);
    command.args(["--dump-header"]);
    command.arg(headers);
    command.arg(SCRCPY_WIN64_URL);
    command.stdout(Stdio::null()).stderr(Stdio::piped());
    hide_console(&mut command);
    let mut child = command.spawn().map_err(|error| {
        crate::shell_log!("scrcpy download spawn failed: {error}");
        "Download failed".to_owned()
    })?;
    let stderr_handle = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut bytes = Vec::new();
            stderr.read_to_end(&mut bytes).map(|_| bytes)
        })
    });
    let exit = loop {
        if cancel_requested(cancel) {
            let stop = terminate_child(&mut child);
            drop(stderr_handle);
            let cleanup =
                remove_file_if_exists(archive).and_then(|()| remove_file_if_exists(headers));
            if let Err(error) = stop {
                crate::shell_log!("scrcpy cancel stop failed: {error}");
            }
            if let Err(error) = cleanup {
                crate::shell_log!("scrcpy cancel cleanup failed: {error}");
            }
            return Err("Download cancelled".to_owned());
        }
        match child.try_wait() {
            Ok(Some(exit)) => break exit,
            Ok(None) => {
                let received = file_len_or_zero(archive);
                let total = read_content_length(headers);
                on_progress(PhoneToolsProgress {
                    downloaded_bytes: received,
                    total_bytes: total,
                });
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(error) => {
                let stop = terminate_child(&mut child);
                drop(stderr_handle);
                let cleanup =
                    remove_file_if_exists(archive).and_then(|()| remove_file_if_exists(headers));
                if let Err(stop_error) = stop {
                    crate::shell_log!("scrcpy download stop failed: {stop_error}");
                }
                if let Err(cleanup_error) = cleanup {
                    crate::shell_log!("scrcpy download cleanup failed: {cleanup_error}");
                }
                crate::shell_log!("scrcpy download poll failed: {error}");
                return Err("Download failed".to_owned());
            }
        }
    };
    let stderr = match stderr_handle {
        Some(handle) => match handle.join() {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(error)) => {
                crate::shell_log!("scrcpy download output read failed: {error}");
                return Err("Download failed".to_owned());
            }
            Err(_) => {
                crate::shell_log!("scrcpy download output reader stopped unexpectedly");
                return Err("Download failed".to_owned());
            }
        },
        None => Vec::new(),
    };
    if !exit.success() {
        let detail = String::from_utf8_lossy(&stderr);
        crate::shell_log!("scrcpy download failed: {} ({exit})", detail.trim());
        return Err("Download failed".to_owned());
    }
    let downloaded = file_len_or_zero(archive);
    let total = read_content_length(headers).unwrap_or(downloaded);
    on_progress(PhoneToolsProgress {
        downloaded_bytes: downloaded,
        total_bytes: Some(total),
    });
    Ok(())
}

#[cfg(windows)]
fn terminate_child(child: &mut std::process::Child) -> Result<(), String> {
    match child.kill() {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => {}
        Err(error) => return Err(format!("cannot stop curl: {error}")),
    }
    child
        .wait()
        .map(|_| ())
        .map_err(|error| format!("cannot wait for curl: {error}"))
}

#[cfg(windows)]
fn file_len_or_zero(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => {
            crate::shell_log!("scrcpy download size probe failed: {error}");
            0
        }
    }
}

#[cfg(windows)]
fn read_content_length(headers: &Path) -> Option<u64> {
    let text = std::fs::read_to_string(headers).ok()?;
    let mut length = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("HTTP/") {
            length = None;
            continue;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<u64>().ok();
        }
    }
    length
}

#[cfg(windows)]
fn extract_and_install(
    archive: &Path,
    staging: &Path,
    destination: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    use std::process::Command;
    if cancel_requested(cancel) {
        return Err("Download cancelled".to_owned());
    }
    let Some(tar) = crate::phone_tools::resolve_windows_system_tool("tar.exe") else {
        crate::shell_log!("scrcpy extraction could not resolve system tar.exe");
        return Err("Extract failed".to_owned());
    };
    let mut list_command = Command::new(&tar);
    list_command.args(["-tf"]).arg(archive);
    hide_console(&mut list_command);
    let (list_status, list_stdout, list_stderr) = run_captured(&mut list_command, cancel)?;
    if !list_status.success() {
        crate::shell_log!(
            "scrcpy archive listing failed: {}",
            String::from_utf8_lossy(&list_stderr).trim()
        );
        return Err("Extract failed".to_owned());
    }
    let entries = String::from_utf8_lossy(&list_stdout);
    for entry in entries.lines() {
        let entry = entry.trim_end_matches('\r');
        if entry.is_empty() {
            continue;
        }
        if validate_archive_entry(entry).is_err() {
            crate::shell_log!("scrcpy archive rejected unsafe entry: {entry}");
            return Err("Unsafe archive".to_owned());
        }
    }
    if cancel_requested(cancel) {
        return Err("Download cancelled".to_owned());
    }
    let mut extract_command = Command::new(&tar);
    extract_command
        .args(["-xf"])
        .arg(archive)
        .arg("-C")
        .arg(staging);
    hide_console(&mut extract_command);
    let (extract_status, _, extract_stderr) = run_captured(&mut extract_command, cancel)?;
    if !extract_status.success() {
        crate::shell_log!(
            "scrcpy archive extraction failed: {}",
            String::from_utf8_lossy(&extract_stderr).trim()
        );
        return Err("Extract failed".to_owned());
    }
    if cancel_requested(cancel) {
        return Err("Download cancelled".to_owned());
    }
    let source = find_tool_root(staging, 0)?.ok_or_else(|| "scrcpy missing".to_owned())?;
    install_directory(&source, destination)?;
    Ok(destination.to_path_buf())
}

#[cfg(windows)]
const TAR_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

#[cfg(windows)]
fn run_captured(
    command: &mut std::process::Command,
    cancel: &AtomicBool,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>), String> {
    use std::io::Read;
    use std::process::Stdio;
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        crate::shell_log!("scrcpy tar command spawn failed: {error}");
        "Extract failed".to_owned()
    })?;
    let stdout = child.stdout.take().map(|mut stream| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stream.read_to_end(&mut bytes);
            bytes
        })
    });
    let stderr = child.stderr.take().map(|mut stream| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stream.read_to_end(&mut bytes);
            bytes
        })
    });
    let started = std::time::Instant::now();
    let exit = loop {
        if cancel_requested(cancel) {
            if let Err(error) = terminate_child(&mut child) {
                crate::shell_log!("scrcpy tar cancel stop failed: {error}");
            }
            return Err("Download cancelled".to_owned());
        }
        if started.elapsed() >= TAR_COMMAND_TIMEOUT {
            if let Err(error) = terminate_child(&mut child) {
                crate::shell_log!("scrcpy tar timeout stop failed: {error}");
            }
            crate::shell_log!("scrcpy tar command timed out");
            return Err("Extract failed".to_owned());
        }
        match child.try_wait() {
            Ok(Some(exit)) => break exit,
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(error) => {
                if let Err(stop_error) = terminate_child(&mut child) {
                    crate::shell_log!("scrcpy tar poll stop failed: {stop_error}");
                }
                crate::shell_log!("scrcpy tar poll failed: {error}");
                return Err("Extract failed".to_owned());
            }
        }
    };
    let stdout = match stdout {
        Some(handle) => match handle.join() {
            Ok(bytes) => bytes,
            Err(_) => {
                crate::shell_log!("scrcpy tar stdout reader stopped unexpectedly");
                Vec::new()
            }
        },
        None => Vec::new(),
    };
    let stderr = match stderr {
        Some(handle) => match handle.join() {
            Ok(bytes) => bytes,
            Err(_) => {
                crate::shell_log!("scrcpy tar stderr reader stopped unexpectedly");
                Vec::new()
            }
        },
        None => Vec::new(),
    };
    Ok((exit, stdout, stderr))
}

#[cfg(windows)]
fn find_tool_root(root: &Path, depth: u8) -> Result<Option<PathBuf>, String> {
    if depth > 8 {
        return Ok(None);
    }
    let executables_present = [ToolKind::Adb, ToolKind::Scrcpy].iter().all(|kind| {
        find_tool_in_dir(*kind, root)
            .and_then(|path| std::fs::symlink_metadata(path).ok())
            .is_some_and(|metadata| metadata.file_type().is_file())
    });
    if executables_present {
        return Ok(Some(root.to_path_buf()));
    }
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) => {
            crate::shell_log!("scrcpy staging scan failed: {error}");
            return Err("Extract failed".to_owned());
        }
    };
    let mut directories = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                crate::shell_log!("scrcpy staging entry read failed: {error}");
                return Err("Extract failed".to_owned());
            }
        };
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                crate::shell_log!("scrcpy staging entry type failed: {error}");
                return Err("Extract failed".to_owned());
            }
        };
        if file_type.is_symlink() {
            return Err("Unsafe archive".to_owned());
        }
        if file_type.is_dir() {
            directories.push(entry.path());
        }
    }
    for directory in directories {
        if let Some(found) = find_tool_root(&directory, depth.saturating_add(1))? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

#[cfg(windows)]
fn install_directory(source: &Path, destination: &Path) -> Result<(), String> {
    let Some(parent) = destination.parent() else {
        return Err("Install failed".to_owned());
    };
    if let Err(error) = std::fs::create_dir_all(parent) {
        crate::shell_log!("scrcpy tools directory creation failed: {error}");
        return Err("Install failed".to_owned());
    }
    let backup = parent.join(format!(".scrcpy-backup-{}", std::process::id()));
    if backup.exists()
        && let Err(error) = std::fs::remove_dir_all(&backup)
    {
        crate::shell_log!("scrcpy backup cleanup failed: {error}");
        return Err("Cleanup failed".to_owned());
    }
    let had_existing = destination.exists();
    if had_existing && let Err(error) = std::fs::rename(destination, &backup) {
        crate::shell_log!("scrcpy old install move failed: {error}");
        return Err("Install failed".to_owned());
    }
    match std::fs::rename(source, destination) {
        Ok(()) => {
            if had_existing && let Err(error) = std::fs::remove_dir_all(&backup) {
                crate::shell_log!("scrcpy backup cleanup failed: {error}");
            }
            Ok(())
        }
        Err(error) => {
            crate::shell_log!("scrcpy install rename failed: {error}");
            if had_existing && let Err(restore) = std::fs::rename(&backup, destination) {
                crate::shell_log!("scrcpy backup restore failed: {restore}");
            }
            Err("Install failed".to_owned())
        }
    }
}

#[cfg(windows)]
fn remove_file_if_exists(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            crate::shell_log!("scrcpy temporary file cleanup failed: {error}");
            Err("Cleanup failed".to_owned())
        }
    }
}
