//! Live Windows `.lnk` creation and removal backed by the shortcut ownership manifest.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[cfg(windows)]
use std::process::{Command, Output};

use crate::shortcuts::{
    ShortcutAction, ShortcutEntry, ShortcutError, ShortcutLaunchSpec, ShortcutLocation,
    ShortcutManifest, ShortcutOwner, apply_plan_to_manifest, build_shortcut_launch_spec,
    plan_aosp_sync_with_icons, plan_custom_aosp_cleanup, plan_manual_pin_with_icon,
    plan_manual_unpin, remove_owned_shortcuts,
};

static SHORTCUT_LOCK: Mutex<()> = Mutex::new(());

/// Why a live shortcut action failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum ShortcutFsError {
    UnsupportedPlatform,
    Shortcut(ShortcutError),
    Io { path: String, source: io::Error },
    PowerShell(String),
    Failed(String),
}

impl fmt::Display for ShortcutFsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform => {
                formatter.write_str("shortcut pinning is supported on Windows only")
            }
            Self::Shortcut(error) => write!(formatter, "{error}"),
            Self::Io { path, source } => write!(formatter, "I/O error for {path}: {source}"),
            Self::PowerShell(message) => write!(formatter, "{message}"),
            Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ShortcutFsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Shortcut(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<ShortcutError> for ShortcutFsError {
    fn from(error: ShortcutError) -> Self {
        Self::Shortcut(error)
    }
}

/// Counts from applying one planned shortcut batch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShortcutApplyReport {
    pub created: usize,
    pub removed: usize,
    pub skipped: usize,
}

/// Result of one live shortcut operation with the persisted manifest snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutApplyOutcome {
    pub report: ShortcutApplyReport,
    pub manifest: ShortcutManifest,
    pub failures: Vec<String>,
}

/// Dedicated Start Menu folder owned by Serapis under `%APPDATA%`.
pub fn start_menu_folder_for(appdata: &Path) -> PathBuf {
    appdata
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Serapis")
}

/// User Desktop folder under the profile root.
pub fn desktop_folder_for(user_profile: &Path) -> PathBuf {
    user_profile.join("Desktop")
}

/// Whether live `.lnk` operations are available on this host.
pub fn is_supported() -> bool {
    cfg!(windows)
}

fn lock_shortcuts() -> std::sync::MutexGuard<'static, ()> {
    match SHORTCUT_LOCK.lock() {
        Ok(guard) => guard,
        // The lock guards only `()`, so a poisoned lock carries no corrupt state to recover.
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn resolve_shortcut_folder(location: ShortcutLocation) -> Result<PathBuf, ShortcutFsError> {
    #[cfg(windows)]
    {
        match location {
            ShortcutLocation::StartMenu => {
                let base = std::env::var_os("APPDATA")
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| ShortcutFsError::Failed("%APPDATA% is not set".to_owned()))?;
                Ok(start_menu_folder_for(&PathBuf::from(base)))
            }
            ShortcutLocation::Desktop => resolve_desktop_folder(),
        }
    }
    #[cfg(not(windows))]
    {
        match location {
            ShortcutLocation::StartMenu | ShortcutLocation::Desktop => {
                Err(ShortcutFsError::UnsupportedPlatform)
            }
        }
    }
}

#[cfg(windows)]
fn resolve_desktop_folder() -> Result<PathBuf, ShortcutFsError> {
    let output = run_powershell(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\n[Console]::Out.Write([Environment]::GetFolderPath('Desktop'))",
        &[],
    )?;
    if !output.status.success() {
        return Err(ShortcutFsError::PowerShell(format!(
            "cannot resolve the Desktop folder: {}",
            output.status
        )));
    }
    let path = String::from_utf8(output.stdout).map_err(|_| {
        ShortcutFsError::Failed("the Desktop folder path is not valid UTF-8".to_owned())
    })?;
    let path = path.trim().to_owned();
    if path.is_empty() {
        return Err(ShortcutFsError::Failed(
            "the Desktop folder path is empty".to_owned(),
        ));
    }
    Ok(PathBuf::from(path))
}

/// Pin or unpin one My Phone app shortcut and persist the manifest atomically.
pub fn set_phone_shortcut(
    data_dir: &Path,
    location: ShortcutLocation,
    package: &str,
    label: &str,
    pinned: bool,
) -> Result<ShortcutApplyOutcome, ShortcutFsError> {
    set_phone_shortcut_with_icon(data_dir, location, package, label, pinned, None)
}

/// Pin or unpin one My Phone app shortcut with an optional cached `.ico` path.
pub fn set_phone_shortcut_with_icon(
    data_dir: &Path,
    location: ShortcutLocation,
    package: &str,
    label: &str,
    pinned: bool,
    icon_path: Option<&str>,
) -> Result<ShortcutApplyOutcome, ShortcutFsError> {
    if !is_supported() {
        return Err(ShortcutFsError::UnsupportedPlatform);
    }
    let _guard = lock_shortcuts();
    let manifest = ShortcutManifest::load(data_dir)?;
    let actions = if pinned {
        plan_manual_pin_with_icon(
            &manifest,
            ShortcutOwner::MyPhone,
            location,
            package,
            label,
            icon_path,
        )?
    } else {
        plan_manual_unpin(&manifest, location, package)
    };
    apply_plan_locked(data_dir, manifest, &actions)
}

/// Sync Custom AOSP Start Menu shortcuts with the installed app list.
pub fn sync_aosp_shortcuts(
    data_dir: &Path,
    apps: &[(&str, &str)],
) -> Result<ShortcutApplyOutcome, ShortcutFsError> {
    let desired: Vec<(&str, &str, Option<&str>)> = apps
        .iter()
        .map(|(package, label)| (*package, *label, None))
        .collect();
    sync_aosp_shortcuts_with_icons(data_dir, &desired)
}

/// Sync Custom AOSP Start Menu shortcuts with cached `.ico` paths when available.
pub fn sync_aosp_shortcuts_with_icons(
    data_dir: &Path,
    apps: &[(&str, &str, Option<&str>)],
) -> Result<ShortcutApplyOutcome, ShortcutFsError> {
    if !is_supported() {
        return Err(ShortcutFsError::UnsupportedPlatform);
    }
    let _guard = lock_shortcuts();
    let manifest = ShortcutManifest::load(data_dir)?;
    let actions = plan_aosp_sync_with_icons(&manifest, apps)?;
    apply_plan_locked(data_dir, manifest, &actions)
}

/// Remove every manifest-owned Custom AOSP Start Menu shortcut.
pub fn cleanup_aosp_shortcuts(data_dir: &Path) -> Result<ShortcutApplyOutcome, ShortcutFsError> {
    if !is_supported() {
        return Err(ShortcutFsError::UnsupportedPlatform);
    }
    let _guard = lock_shortcuts();
    let manifest = ShortcutManifest::load(data_dir)?;
    let actions = plan_custom_aosp_cleanup(&manifest);
    apply_plan_locked(data_dir, manifest, &actions)
}

/// Environment values passed to the hidden PowerShell `.lnk` writer.
pub fn shortcut_creation_env(
    folder: &Path,
    spec: &ShortcutLaunchSpec,
    target_exe: &Path,
) -> Result<Vec<(&'static str, OsString)>, ShortcutFsError> {
    shortcut_creation_env_with_icon(folder, spec, target_exe, None)
}

/// Environment values passed to the hidden PowerShell `.lnk` writer with an optional icon.
pub fn shortcut_creation_env_with_icon(
    folder: &Path,
    spec: &ShortcutLaunchSpec,
    target_exe: &Path,
    icon_path: Option<&Path>,
) -> Result<Vec<(&'static str, OsString)>, ShortcutFsError> {
    let validated = build_shortcut_launch_spec(spec.owner, &spec.package, &spec.label)?;
    if validated != *spec {
        return Err(ShortcutFsError::Failed(
            "shortcut launch spec does not match its validated fields".to_owned(),
        ));
    }
    let destination = folder.join(&spec.filename);
    if destination.parent() != Some(folder) {
        return Err(ShortcutFsError::Failed(format!(
            "shortcut path escapes {}",
            folder.display()
        )));
    }
    if target_exe.as_os_str().is_empty() {
        return Err(ShortcutFsError::Failed(
            "shortcut target executable is empty".to_owned(),
        ));
    }
    let icon_env = match icon_path {
        Some(path) => {
            if path.as_os_str().is_empty() {
                return Err(ShortcutFsError::Failed(
                    "shortcut icon path is empty".to_owned(),
                ));
            }
            let text = path.to_string_lossy();
            if text.chars().any(char::is_control) {
                return Err(ShortcutFsError::Failed(
                    "shortcut icon path contains a control character".to_owned(),
                ));
            }
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("ico"))
            {
                return Err(ShortcutFsError::Failed(
                    "shortcut icon must be an .ico file".to_owned(),
                ));
            }
            path.as_os_str().to_os_string()
        }
        None => OsString::new(),
    };
    Ok(vec![
        ("SERAPIS_SHORTCUT_PATH", destination.into_os_string()),
        (
            "SERAPIS_SHORTCUT_TARGET",
            target_exe.as_os_str().to_os_string(),
        ),
        (
            "SERAPIS_SHORTCUT_ARGUMENTS",
            OsString::from(&spec.arguments),
        ),
        (
            "SERAPIS_SHORTCUT_DESCRIPTION",
            OsString::from(format!("Launch {}", spec.label)),
        ),
        ("SERAPIS_SHORTCUT_AUMID", OsString::from(&spec.aumid)),
        ("SERAPIS_SHORTCUT_ICON", icon_env),
    ])
}

fn apply_plan_locked(
    data_dir: &Path,
    manifest: ShortcutManifest,
    actions: &[ShortcutAction],
) -> Result<ShortcutApplyOutcome, ShortcutFsError> {
    let mut report = ShortcutApplyReport::default();
    let mut current = manifest;
    let mut failures = Vec::new();
    let mut applied_created: Vec<&ShortcutEntry> = Vec::new();
    let mut applied_removed: Vec<&ShortcutEntry> = Vec::new();
    if actions.is_empty() {
        return Ok(ShortcutApplyOutcome {
            report,
            manifest: current,
            failures,
        });
    }
    for action in actions {
        match action {
            ShortcutAction::Remove(entry) => {
                let next = match apply_plan_to_manifest(&current, std::slice::from_ref(action)) {
                    Ok(next) => next,
                    Err(error) => {
                        failures.push(format!(
                            "manifest update failed for {}: {error}",
                            entry.filename
                        ));
                        continue;
                    }
                };
                match remove_entry_file(entry) {
                    Ok(true) => {
                        report.removed = report.removed.saturating_add(1);
                        applied_removed.push(entry);
                        current = next;
                    }
                    Ok(false) => {
                        report.skipped = report.skipped.saturating_add(1);
                        current = next;
                    }
                    Err(error) => failures.push(error),
                }
            }
            ShortcutAction::Create(entry) => {
                let next = match apply_plan_to_manifest(&current, std::slice::from_ref(action)) {
                    Ok(next) => next,
                    Err(error) => {
                        failures.push(format!(
                            "manifest update failed for {}: {error}",
                            entry.filename
                        ));
                        continue;
                    }
                };
                match create_entry_file(entry) {
                    Ok(()) => {
                        report.created = report.created.saturating_add(1);
                        applied_created.push(entry);
                        current = next;
                    }
                    Err(error) => failures.push(error),
                }
            }
        }
    }
    if let Err(error) = current.save(data_dir) {
        let mut rollback_failures = Vec::new();
        for entry in applied_created.iter().rev() {
            if let Err(rollback_error) = remove_entry_file(entry).map(|_| ()) {
                rollback_failures.push(format!(
                    "rollback create {}: {rollback_error}",
                    entry.filename
                ));
            }
        }
        for entry in applied_removed.iter().rev() {
            if let Err(rollback_error) = create_entry_file(entry) {
                rollback_failures.push(format!(
                    "rollback remove {}: {rollback_error}",
                    entry.filename
                ));
            }
        }
        let message = if rollback_failures.is_empty() {
            format!("cannot persist shortcut manifest: {error}; file changes rolled back")
        } else {
            format!(
                "cannot persist shortcut manifest: {error}; rollback failures: {}",
                rollback_failures.join("; ")
            )
        };
        return Err(ShortcutFsError::Failed(message));
    }
    Ok(ShortcutApplyOutcome {
        report,
        manifest: current,
        failures,
    })
}

fn remove_entry_file(entry: &ShortcutEntry) -> Result<bool, String> {
    let root = resolve_shortcut_folder(entry.location).map_err(|error| error.to_string())?;
    let cleanup = remove_owned_shortcuts(&root, std::slice::from_ref(entry));
    if !cleanup.failed.is_empty() {
        return Err(format!(
            "cannot remove {}: {}",
            entry.filename,
            cleanup.failed.join("; ")
        ));
    }
    Ok(cleanup.deleted > 0)
}

#[cfg(windows)]
fn create_entry_file(entry: &ShortcutEntry) -> Result<(), String> {
    let spec = build_shortcut_launch_spec(entry.owner, &entry.package, &entry.label)
        .map_err(|error| error.to_string())?;
    if spec.filename != entry.filename || spec.aumid != entry.aumid {
        return Err(format!(
            "shortcut entry {:?} does not match its validated fields",
            entry.filename
        ));
    }
    let root = resolve_shortcut_folder(entry.location).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(&root)
        .map_err(|error| format!("cannot create shortcut folder {}: {error}", root.display()))?;
    let target = std::env::current_exe()
        .map_err(|error| format!("cannot resolve the shell executable: {error}"))?;
    if !target.is_file() {
        return Err(format!("target executable not found: {}", target.display()));
    }
    let destination = root.join(&entry.filename);
    if destination.parent() != Some(root.as_path()) {
        return Err(format!("shortcut path escapes {}", root.display()));
    }
    match std::fs::symlink_metadata(&destination) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
                return Err(format!(
                    "shortcut path is not a regular file: {}",
                    destination.display()
                ));
            }
            if !existing_shortcut_matches(&destination, &spec) {
                return Err(format!(
                    "shortcut already exists: {}",
                    destination.display()
                ));
            }
            if let Err(error) = std::fs::remove_file(&destination)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(format!("cannot replace existing shortcut: {error}"));
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("cannot inspect shortcut path: {error}")),
    }
    let env = shortcut_creation_env_with_icon(
        &root,
        &spec,
        &target,
        entry.icon_path.as_deref().map(Path::new),
    )
    .map_err(|error| error.to_string())?;
    match run_powershell_script(CREATE_SHORTCUT_SCRIPT, &env) {
        Ok(()) => Ok(()),
        Err(error) => {
            let cleanup = match std::fs::remove_file(&destination) {
                Ok(()) => None,
                Err(cleanup_error) if cleanup_error.kind() == io::ErrorKind::NotFound => None,
                Err(cleanup_error) => Some(cleanup_error.to_string()),
            };
            Err(match cleanup {
                Some(cleanup) => format!("{error}; cleanup failed: {cleanup}"),
                None => error.to_string(),
            })
        }
    }
}

#[cfg(windows)]
fn existing_shortcut_matches(path: &Path, spec: &ShortcutLaunchSpec) -> bool {
    const MAX_LNK_BYTES: u64 = 1_048_576;
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if metadata.file_type().is_symlink()
        || !metadata.file_type().is_file()
        || metadata.len() > MAX_LNK_BYTES
    {
        return false;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    contains_utf16le(&bytes, &spec.aumid) && contains_utf16le(&bytes, &spec.arguments)
}

#[cfg(any(windows, test))]
fn contains_utf16le(haystack: &[u8], needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let needle: Vec<u8> = needle.encode_utf16().flat_map(u16::to_le_bytes).collect();
    needle.len() <= haystack.len()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle.as_slice())
}

#[cfg(not(windows))]
fn create_entry_file(_entry: &ShortcutEntry) -> Result<(), String> {
    Err(ShortcutFsError::UnsupportedPlatform.to_string())
}

#[cfg(windows)]
fn powershell_executable() -> Result<PathBuf, ShortcutFsError> {
    let system_root = std::env::var_os("SystemRoot")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ShortcutFsError::Failed("SystemRoot is not set".to_owned()))?;
    let path = PathBuf::from(system_root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    if !path.is_file() {
        return Err(ShortcutFsError::Failed(format!(
            "Windows PowerShell not found at {}",
            path.display()
        )));
    }
    Ok(path)
}

#[cfg(windows)]
fn run_powershell(script: &str, env: &[(&str, OsString)]) -> Result<Output, ShortcutFsError> {
    let executable = powershell_executable()?;
    let encoded = powershell_encoded_command(script)?;
    let mut command = Command::new(&executable);
    command.args([
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-EncodedCommand",
        &encoded,
    ]);
    for (key, value) in env {
        command.env(key, value);
    }
    hide_console(&mut command);
    command.output().map_err(|source| ShortcutFsError::Io {
        path: executable.display().to_string(),
        source,
    })
}

#[cfg(windows)]
fn run_powershell_script(script: &str, env: &[(&str, OsString)]) -> Result<(), ShortcutFsError> {
    let output = run_powershell(script, env)?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let details = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        let excerpt: String = details.chars().take(400).collect();
        Err(ShortcutFsError::PowerShell(format!(
            "powershell exited with {}: {excerpt}",
            output.status
        )))
    }
}

#[cfg(any(windows, test))]
fn powershell_encoded_command(script: &str) -> Result<String, ShortcutFsError> {
    fn push(output: &mut String, index: u8) -> Result<(), ShortcutFsError> {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let ch = ALPHABET.get(usize::from(index)).copied().ok_or_else(|| {
            ShortcutFsError::Failed("base64 alphabet index out of range".to_owned())
        })?;
        output.push(char::from(ch));
        Ok(())
    }
    let mut utf16 = Vec::with_capacity(script.len().saturating_mul(2));
    for unit in script.encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    let mut encoded = String::with_capacity(utf16.len().div_ceil(3).saturating_mul(4));
    for chunk in utf16.chunks(3) {
        match chunk {
            [first] => {
                let first = *first;
                push(&mut encoded, first >> 2)?;
                push(&mut encoded, (first & 0x03) << 4)?;
                encoded.push('=');
                encoded.push('=');
            }
            [first, second] => {
                let (first, second) = (*first, *second);
                push(&mut encoded, first >> 2)?;
                push(&mut encoded, ((first & 0x03) << 4) | (second >> 4))?;
                push(&mut encoded, (second & 0x0f) << 2)?;
                encoded.push('=');
            }
            [first, second, third] => {
                let (first, second, third) = (*first, *second, *third);
                push(&mut encoded, first >> 2)?;
                push(&mut encoded, ((first & 0x03) << 4) | (second >> 4))?;
                push(&mut encoded, ((second & 0x0f) << 2) | (third >> 6))?;
                push(&mut encoded, third & 0x3f)?;
            }
            _ => {
                return Err(ShortcutFsError::Failed(
                    "cannot encode an empty base64 chunk".to_owned(),
                ));
            }
        }
    }
    Ok(encoded)
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(any(windows, test))]
const CREATE_SHORTCUT_SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
trap { [Console]::Error.WriteLine($_); exit 1 }
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut($env:SERAPIS_SHORTCUT_PATH)
$shortcut.TargetPath = $env:SERAPIS_SHORTCUT_TARGET
$shortcut.Arguments = $env:SERAPIS_SHORTCUT_ARGUMENTS
$shortcut.WorkingDirectory = Split-Path -Parent $env:SERAPIS_SHORTCUT_TARGET
$shortcut.Description = $env:SERAPIS_SHORTCUT_DESCRIPTION
if ([string]::IsNullOrEmpty($env:SERAPIS_SHORTCUT_ICON)) {
  $shortcut.IconLocation = ($env:SERAPIS_SHORTCUT_TARGET + ',0')
} else {
  $shortcut.IconLocation = ($env:SERAPIS_SHORTCUT_ICON + ',0')
}
$shortcut.Save()
[void][Runtime.InteropServices.Marshal]::ReleaseComObject($shortcut)
[void][Runtime.InteropServices.Marshal]::ReleaseComObject($shell)
$shortcut = $null
$shell = $null
[GC]::Collect()
[GC]::WaitForPendingFinalizers()
$source = @'
using System;
using System.Runtime.InteropServices;

public static class ShortcutAumid {
    [ComImport, Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore {
        void GetCount(out uint count);
        void GetAt(uint index, out PropertyKey key);
        void GetValue(ref PropertyKey key, out PropVariant value);
        void SetValue(ref PropertyKey key, ref PropVariant value);
        void Commit();
    }

    [StructLayout(LayoutKind.Sequential)]
    struct PropertyKey {
        public Guid fmtid;
        public uint pid;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct PropVariant {
        public ushort vt;
        public ushort reserved1;
        public ushort reserved2;
        public ushort reserved3;
        public IntPtr pointer;
        public IntPtr padding;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHGetPropertyStoreFromParsingName(
        string path,
        IntPtr bindingContext,
        uint flags,
        ref Guid riid,
        [MarshalAs(UnmanagedType.Interface)] out IPropertyStore store);

    public static void Set(string path, string appId) {
        var key = new PropertyKey {
            fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"),
            pid = 5
        };
        var iid = new Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99");
        IPropertyStore store;
        SHGetPropertyStoreFromParsingName(path, IntPtr.Zero, 2, ref iid, out store);
        IntPtr value = Marshal.StringToCoTaskMemUni(appId);
        try {
            var variant = new PropVariant { vt = 31, pointer = value };
            store.SetValue(ref key, ref variant);
            store.Commit();
        } finally {
            Marshal.FreeCoTaskMem(value);
            Marshal.ReleaseComObject(store);
        }
    }
}
'@
Add-Type -TypeDefinition $source -Language CSharp
[ShortcutAumid]::Set($env:SERAPIS_SHORTCUT_PATH, $env:SERAPIS_SHORTCUT_AUMID)
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::ShortcutOwner;

    fn env_value<'a>(env: &'a [(&'static str, OsString)], key: &str) -> Option<&'a OsString> {
        env.iter()
            .find_map(|(name, value)| (*name == key).then_some(value))
    }

    #[test]
    fn powershell_encoded_command_uses_utf16le_base64() {
        assert_eq!(powershell_encoded_command("").unwrap(), "");
        assert_eq!(powershell_encoded_command("A").unwrap(), "QQA=");
    }

    #[test]
    fn utf16le_marker_matching_is_case_sensitive() {
        let bytes: Vec<u8> = "xxSerapis.App.demo.yy"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(contains_utf16le(&bytes, "Serapis.App.demo"));
        assert!(!contains_utf16le(&bytes, "serapis.app.demo"));
    }

    #[cfg(windows)]
    #[test]
    fn resolved_desktop_folder_is_absolute() {
        let path = resolve_desktop_folder().unwrap();
        assert!(path.is_absolute(), "{}", path.display());
    }

    #[test]
    fn shortcut_creation_env_carries_validated_launch_fields() {
        let folder = Path::new("fixtures").join("Serapis");
        let target = folder.join("serapis-shell.exe");
        let spec =
            build_shortcut_launch_spec(ShortcutOwner::MyPhone, "com.example.phone", "Phone App")
                .unwrap();
        let env = shortcut_creation_env(&folder, &spec, &target).unwrap();
        assert_eq!(
            env_value(&env, "SERAPIS_SHORTCUT_PATH"),
            Some(&folder.join("Phone App.lnk").into_os_string())
        );
        assert_eq!(
            env_value(&env, "SERAPIS_SHORTCUT_TARGET"),
            Some(&target.into_os_string())
        );
        assert_eq!(
            env_value(&env, "SERAPIS_SHORTCUT_ARGUMENTS").and_then(|value| value.to_str()),
            Some("--backend my_phone --launch-app com.example.phone")
        );
        assert_eq!(
            env_value(&env, "SERAPIS_SHORTCUT_AUMID").and_then(|value| value.to_str()),
            Some("Serapis.App.com.example.phone")
        );
    }

    #[test]
    fn shortcut_creation_env_sets_icon_only_for_valid_ico_paths() {
        let folder = Path::new("fixtures").join("Serapis");
        let target = folder.join("serapis-shell.exe");
        let spec =
            build_shortcut_launch_spec(ShortcutOwner::MyPhone, "com.example.phone", "Phone App")
                .unwrap();
        let icon = folder.join("icon.ico");
        let env = shortcut_creation_env_with_icon(&folder, &spec, &target, Some(&icon)).unwrap();
        assert_eq!(
            env_value(&env, "SERAPIS_SHORTCUT_ICON"),
            Some(&icon.into_os_string())
        );

        let without = shortcut_creation_env_with_icon(&folder, &spec, &target, None).unwrap();
        assert_eq!(
            env_value(&without, "SERAPIS_SHORTCUT_ICON"),
            Some(&OsString::new())
        );
        assert!(
            shortcut_creation_env_with_icon(&folder, &spec, &target, Some(Path::new("icon.png")))
                .is_err()
        );
        assert!(
            shortcut_creation_env_with_icon(&folder, &spec, &target, Some(Path::new(""))).is_err()
        );
        assert!(
            shortcut_creation_env_with_icon(
                &folder,
                &spec,
                &target,
                Some(Path::new("bad\nicon.ico"))
            )
            .is_err()
        );
    }

    #[test]
    fn create_shortcut_script_applies_cached_icon_with_exe_fallback() {
        assert!(CREATE_SHORTCUT_SCRIPT.contains("SERAPIS_SHORTCUT_ICON"));
        assert!(
            CREATE_SHORTCUT_SCRIPT
                .contains("$shortcut.IconLocation = ($env:SERAPIS_SHORTCUT_ICON + ',0')")
        );
        assert!(
            CREATE_SHORTCUT_SCRIPT
                .contains("$shortcut.IconLocation = ($env:SERAPIS_SHORTCUT_TARGET + ',0')")
        );
    }

    #[test]
    fn shortcut_creation_env_rejects_tampered_specs_and_escaping_names() {
        let folder = Path::new("fixtures").join("Serapis");
        let target = folder.join("serapis-shell.exe");
        let spec =
            build_shortcut_launch_spec(ShortcutOwner::MyPhone, "com.example.phone", "Phone App")
                .unwrap();
        let mut tampered = spec.clone();
        tampered.arguments.push_str("; calc");
        assert!(shortcut_creation_env(&folder, &tampered, &target).is_err());

        let mut escaping = spec;
        escaping.filename = "../Phone App.lnk".to_owned();
        assert!(shortcut_creation_env(&folder, &escaping, &target).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn create_shortcut_script_writes_a_windows_lnk_file() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "serapis-shortcut-smoke-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let spec =
            build_shortcut_launch_spec(ShortcutOwner::MyPhone, "com.example.phone", "Phone App")
                .unwrap();
        let target = dir.join("serapis-shell.exe");
        let env = shortcut_creation_env(&dir, &spec, &target).unwrap();
        run_powershell_script(CREATE_SHORTCUT_SCRIPT, &env).unwrap();
        let path = dir.join(&spec.filename);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.get(..4), Some(&[0x4c, 0x00, 0x00, 0x00][..]));
        let aumid_utf16: Vec<u8> = spec
            .aumid
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(
            bytes
                .windows(aumid_utf16.len())
                .any(|window| window == aumid_utf16.as_slice()),
            "the shortcut must carry its AppUserModelID"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
