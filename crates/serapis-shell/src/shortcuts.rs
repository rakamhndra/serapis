//! Shortcut ownership manifest, pure planners, and safe cleanup for Start Menu and Desktop links.

use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};

/// File name under the data directory that records Serapis-owned shortcuts.
pub const SHORTCUT_MANIFEST_FILE: &str = "shortcut-manifest.json";
/// Current manifest schema version.
pub const SHORTCUT_SCHEMA_VERSION: u32 = 1;
/// AppUserModelID shared by the launcher window and its Start Menu shortcut.
pub use crate::launcher::LAUNCHER_APP_USER_MODEL_ID;
/// Prefix for per-app shortcut and task window identities.
pub const APP_USER_MODEL_PREFIX: &str = "Serapis.App.";
const MAX_APP_USER_MODEL_ID: usize = 128;
const MAX_SHORTCUT_FILENAME_LEN: usize = 255;
const LAUNCHER_SHORTCUT_FILENAME: &str = "Serapis.lnk";
const RESERVED_DEVICE_NAMES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Why a shortcut name, package, manifest, or file operation was refused.
#[derive(Debug)]
pub enum ShortcutError {
    InvalidName(String),
    InvalidOwner(String),
    InvalidPackage(String),
    Manifest(String),
    Io { path: String, source: io::Error },
}

impl fmt::Display for ShortcutError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(reason) => write!(formatter, "invalid shortcut name: {reason}"),
            Self::InvalidOwner(reason) => write!(formatter, "invalid shortcut owner: {reason}"),
            Self::InvalidPackage(reason) => write!(formatter, "invalid app package: {reason}"),
            Self::Manifest(reason) => write!(formatter, "invalid shortcut manifest: {reason}"),
            Self::Io { path, source } => write!(formatter, "I/O error for {path}: {source}"),
        }
    }
}

impl std::error::Error for ShortcutError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Which Serapis mode owns a shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutOwner {
    CustomAosp,
    MyPhone,
}

impl ShortcutOwner {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CustomAosp => "custom_aosp",
            Self::MyPhone => "my_phone",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "custom_aosp" => Some(Self::CustomAosp),
            "my_phone" => Some(Self::MyPhone),
            _ => None,
        }
    }
}

/// Where a shortcut lives relative to the user's shell folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutLocation {
    StartMenu,
    Desktop,
}

impl ShortcutLocation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StartMenu => "start_menu",
            Self::Desktop => "desktop",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "start_menu" => Some(Self::StartMenu),
            "desktop" => Some(Self::Desktop),
            _ => None,
        }
    }
}

/// One Serapis-owned shortcut recorded in the manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutEntry {
    pub owner: ShortcutOwner,
    pub location: ShortcutLocation,
    pub package: String,
    pub label: String,
    pub filename: String,
    pub aumid: String,
    pub icon_path: Option<String>,
}

/// Manifest of shortcuts Serapis created, used to clean only its own files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutManifest {
    pub schema_version: u32,
    pub entries: Vec<ShortcutEntry>,
}

impl Default for ShortcutManifest {
    fn default() -> Self {
        Self {
            schema_version: SHORTCUT_SCHEMA_VERSION,
            entries: Vec::new(),
        }
    }
}

impl ShortcutManifest {
    /// Path of the ownership manifest under the data directory.
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join(SHORTCUT_MANIFEST_FILE)
    }

    /// Load the manifest; a missing file yields an empty manifest and corruption is an error.
    pub fn load(data_dir: &Path) -> Result<Self, ShortcutError> {
        let path = Self::path(data_dir);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(ShortcutError::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        };
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| ShortcutError::Manifest(format!("cannot parse JSON: {error}")))?;
        let object = value
            .as_object()
            .ok_or_else(|| ShortcutError::Manifest("root must be an object".to_owned()))?;
        let version = object
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| {
                ShortcutError::Manifest("schema_version must be an integer".to_owned())
            })?;
        if version != u64::from(SHORTCUT_SCHEMA_VERSION) {
            return Err(ShortcutError::Manifest(format!(
                "unsupported schema_version {version}"
            )));
        }
        let raw_entries = object
            .get("entries")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| ShortcutError::Manifest("entries must be an array".to_owned()))?;
        let mut entries = Vec::new();
        for raw in raw_entries {
            entries.push(parse_entry(raw)?);
        }
        validate_manifest_entries(&entries)?;
        Ok(Self {
            schema_version: SHORTCUT_SCHEMA_VERSION,
            entries,
        })
    }

    /// Persist the manifest atomically under the data directory.
    pub fn save(&self, data_dir: &Path) -> Result<(), ShortcutError> {
        if self.schema_version != SHORTCUT_SCHEMA_VERSION {
            return Err(ShortcutError::Manifest(format!(
                "unsupported schema_version {}",
                self.schema_version
            )));
        }
        std::fs::create_dir_all(data_dir).map_err(|source| ShortcutError::Io {
            path: data_dir.display().to_string(),
            source,
        })?;
        validate_manifest_entries(&self.entries)?;
        let entries: Vec<serde_json::Value> = self.entries.iter().map(entry_to_json).collect();
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "schema_version": SHORTCUT_SCHEMA_VERSION,
            "entries": entries,
        }))
        .map_err(|error| ShortcutError::Manifest(format!("cannot encode JSON: {error}")))?;
        let path = Self::path(data_dir);
        let temp = data_dir.join(format!("{SHORTCUT_MANIFEST_FILE}.tmp"));
        std::fs::write(&temp, bytes).map_err(|source| ShortcutError::Io {
            path: temp.display().to_string(),
            source,
        })?;
        if let Err(source) = std::fs::rename(&temp, &path) {
            // Best-effort cleanup; the original rename error is reported below.
            if std::fs::remove_file(&temp).is_err() {
                // The temp file is left for the next save to overwrite.
            }
            return Err(ShortcutError::Io {
                path: path.display().to_string(),
                source,
            });
        }
        Ok(())
    }
}

/// One filesystem change planned from the manifest.
///
/// Apply actions in the order the planners return them: removals come before creates so a new
/// shortcut can reuse a filename freed by a removed one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutAction {
    Create(ShortcutEntry),
    Remove(ShortcutEntry),
}

/// Result of removing owned shortcuts from a directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CleanupReport {
    pub deleted: usize,
    pub skipped: Vec<String>,
    pub failed: Vec<String>,
}

/// Turn an app label into a safe `.lnk` file name, or explain why it cannot be one.
pub fn sanitize_shortcut_filename(label: &str) -> Result<String, ShortcutError> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return Err(ShortcutError::InvalidName("label is empty".to_owned()));
    }
    if trimmed.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
            )
    }) {
        return Err(ShortcutError::InvalidName(
            "label contains a path separator, control, or reserved character".to_owned(),
        ));
    }
    let mut stem = trimmed;
    if stem.to_ascii_lowercase().ends_with(".lnk") {
        let Some(prefix) = stem.get(..stem.len().saturating_sub(4)) else {
            return Err(ShortcutError::InvalidName(
                "label has an invalid suffix".to_owned(),
            ));
        };
        stem = prefix;
    }
    let stem = stem.trim_end_matches(['.', ' ']);
    if stem.is_empty() {
        return Err(ShortcutError::InvalidName(
            "label has no characters left after trimming dots and spaces".to_owned(),
        ));
    }
    if stem.contains("..") {
        return Err(ShortcutError::InvalidName(
            "label must not contain '..'".to_owned(),
        ));
    }
    if is_reserved_device_name(stem) {
        return Err(ShortcutError::InvalidName(format!(
            "{stem:?} is a reserved Windows device name"
        )));
    }
    let filename = format!("{stem}.lnk");
    if filename.eq_ignore_ascii_case(LAUNCHER_SHORTCUT_FILENAME) {
        return Err(ShortcutError::InvalidName(format!(
            "{filename:?} is reserved for the Serapis launcher shortcut"
        )));
    }
    if filename.encode_utf16().count() > MAX_SHORTCUT_FILENAME_LEN {
        return Err(ShortcutError::InvalidName(format!(
            "shortcut filename exceeds {MAX_SHORTCUT_FILENAME_LEN} UTF-16 code units"
        )));
    }
    Ok(filename)
}

fn is_reserved_device_name(stem: &str) -> bool {
    let candidate = stem.split('.').next().unwrap_or(stem).trim_end();
    let upper = candidate.to_ascii_uppercase();
    if RESERVED_DEVICE_NAMES.contains(&upper.as_str()) {
        return true;
    }
    let bytes = upper.as_bytes();
    bytes.len() == 4
        && (upper.starts_with("COM") || upper.starts_with("LPT"))
        && bytes
            .get(3)
            .is_some_and(|digit| (b'1'..=b'9').contains(digit))
}

/// Build the per-app AppUserModelID `Serapis.App.<package>` for a valid Android package name.
pub fn app_user_model_id(package: &str) -> Result<String, ShortcutError> {
    if package.is_empty() || !package.contains('.') {
        return Err(ShortcutError::InvalidPackage(
            "package must have at least two segments".to_owned(),
        ));
    }
    for segment in package.split('.') {
        let mut chars = segment.chars();
        let Some(first) = chars.next() else {
            return Err(ShortcutError::InvalidPackage(
                "package segments must not be empty".to_owned(),
            ));
        };
        if !first.is_ascii_alphabetic() {
            return Err(ShortcutError::InvalidPackage(
                "each segment must start with an ASCII letter".to_owned(),
            ));
        }
        if !chars.all(|character| character.is_ascii_alphanumeric() || character == '_') {
            return Err(ShortcutError::InvalidPackage(
                "segments allow only ASCII alphanumerics and '_'".to_owned(),
            ));
        }
    }
    let aumid = format!("{APP_USER_MODEL_PREFIX}{package}");
    if aumid.len() > MAX_APP_USER_MODEL_ID {
        return Err(ShortcutError::InvalidPackage(format!(
            "AppUserModelID exceeds {MAX_APP_USER_MODEL_ID} characters"
        )));
    }
    Ok(aumid)
}

/// Validated fields for creating one live `.lnk` shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutLaunchSpec {
    pub owner: ShortcutOwner,
    pub package: String,
    pub label: String,
    pub filename: String,
    pub aumid: String,
    pub arguments: String,
}

fn validate_shortcut_label_text(label: &str) -> Result<(), ShortcutError> {
    if label.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '"' | '\'' | '`' | '$' | ';' | '&' | '|' | '<' | '>'
            )
    }) {
        return Err(ShortcutError::InvalidName(
            "label contains a control or shell character".to_owned(),
        ));
    }
    Ok(())
}

/// Validate shortcut inputs and build the safe launch arguments stored in the `.lnk`.
pub fn build_shortcut_launch_spec(
    owner: ShortcutOwner,
    package: &str,
    label: &str,
) -> Result<ShortcutLaunchSpec, ShortcutError> {
    let trimmed = label.trim();
    let filename = sanitize_shortcut_filename(trimmed)?;
    validate_shortcut_label_text(trimmed)?;
    let aumid = app_user_model_id(package)?;
    let backend = match owner {
        ShortcutOwner::CustomAosp => "custom_aosp",
        ShortcutOwner::MyPhone => "my_phone",
    };
    let arguments = format!("--backend {backend} --launch-app {package}");
    Ok(ShortcutLaunchSpec {
        owner,
        package: package.to_owned(),
        label: trimmed.to_owned(),
        filename,
        aumid,
        arguments,
    })
}

fn validate_icon_path_text(icon_path: &str) -> Result<(), ShortcutError> {
    if icon_path.is_empty() || icon_path.chars().any(char::is_control) {
        return Err(ShortcutError::InvalidName(
            "icon path is empty or contains a control character".to_owned(),
        ));
    }
    if !icon_path.to_ascii_lowercase().ends_with(".ico") {
        return Err(ShortcutError::InvalidName(
            "icon path must point to an .ico file".to_owned(),
        ));
    }
    Ok(())
}

fn build_entry(
    owner: ShortcutOwner,
    location: ShortcutLocation,
    package: &str,
    label: &str,
    icon_path: Option<&str>,
) -> Result<ShortcutEntry, ShortcutError> {
    let spec = build_shortcut_launch_spec(owner, package, label)?;
    let icon_path = match icon_path {
        Some(icon_path) => {
            let icon_path = icon_path.trim();
            validate_icon_path_text(icon_path)?;
            Some(icon_path.to_owned())
        }
        None => None,
    };
    Ok(ShortcutEntry {
        owner: spec.owner,
        location,
        package: spec.package,
        label: spec.label,
        filename: spec.filename,
        aumid: spec.aumid,
        icon_path,
    })
}

/// Apply planned actions to a manifest in memory without touching any shortcut file.
pub fn apply_plan_to_manifest(
    manifest: &ShortcutManifest,
    actions: &[ShortcutAction],
) -> Result<ShortcutManifest, ShortcutError> {
    let mut entries = manifest.entries.clone();
    for action in actions {
        match action {
            ShortcutAction::Remove(entry) => {
                entries.retain(|item| item != entry);
            }
            ShortcutAction::Create(entry) => {
                if entries.iter().any(|existing| {
                    existing.location == entry.location
                        && filenames_collide(&existing.filename, &entry.filename)
                }) {
                    return Err(ShortcutError::InvalidName(format!(
                        "shortcut filename {:?} already exists at {}",
                        entry.filename,
                        entry.location.as_str()
                    )));
                }
                entries.push(entry.clone());
            }
        }
    }
    validate_manifest_entries(&entries)?;
    Ok(ShortcutManifest {
        schema_version: SHORTCUT_SCHEMA_VERSION,
        entries,
    })
}

/// Sync Custom AOSP Start Menu shortcuts while leaving manual My Phone pins untouched.
pub fn plan_aosp_sync(
    manifest: &ShortcutManifest,
    desired_apps: &[(&str, &str)],
) -> Result<Vec<ShortcutAction>, ShortcutError> {
    let desired: Vec<(&str, &str, Option<&str>)> = desired_apps
        .iter()
        .map(|(package, label)| (*package, *label, None))
        .collect();
    plan_aosp_sync_with_icons(manifest, &desired)
}

/// Sync Custom AOSP Start Menu shortcuts with cached `.ico` paths when available.
pub fn plan_aosp_sync_with_icons(
    manifest: &ShortcutManifest,
    desired_apps: &[(&str, &str, Option<&str>)],
) -> Result<Vec<ShortcutAction>, ShortcutError> {
    let mut desired: Vec<ShortcutEntry> = Vec::new();
    for (package, label, icon_path) in desired_apps {
        let entry = build_entry(
            ShortcutOwner::CustomAosp,
            ShortcutLocation::StartMenu,
            package,
            label,
            *icon_path,
        )?;
        if let Some(existing) = desired
            .iter_mut()
            .find(|item| item.package == entry.package)
        {
            *existing = entry;
        } else {
            desired.push(entry);
        }
    }
    for (index, entry) in desired.iter().enumerate() {
        if let Some(other) = desired.iter().enumerate().find_map(|(other_index, other)| {
            (other_index != index && filenames_collide(&other.filename, &entry.filename))
                .then_some(other)
        }) {
            return Err(ShortcutError::InvalidName(format!(
                "shortcut filename {:?} collides with package {}",
                entry.filename, other.package
            )));
        }
    }
    for existing in &manifest.entries {
        if existing.owner == ShortcutOwner::MyPhone
            && existing.location == ShortcutLocation::StartMenu
            && desired
                .iter()
                .any(|wanted| filenames_collide(&wanted.filename, &existing.filename))
        {
            return Err(ShortcutError::InvalidName(format!(
                "shortcut filename {:?} collides with manual pin for {}",
                existing.filename, existing.package
            )));
        }
    }
    let mut actions = Vec::new();
    for existing in &manifest.entries {
        if existing.owner != ShortcutOwner::CustomAosp
            || existing.location != ShortcutLocation::StartMenu
        {
            continue;
        }
        match desired.iter().find(|item| item.package == existing.package) {
            Some(wanted) if *wanted == *existing => {}
            Some(_) | None => actions.push(ShortcutAction::Remove(existing.clone())),
        }
    }
    for wanted in &desired {
        if !manifest.entries.iter().any(|existing| existing == wanted) {
            actions.push(ShortcutAction::Create(wanted.clone()));
        }
    }
    Ok(actions)
}

/// Remove every Custom AOSP Start Menu entry; manual pins stay untouched.
pub fn plan_custom_aosp_cleanup(manifest: &ShortcutManifest) -> Vec<ShortcutAction> {
    manifest
        .entries
        .iter()
        .filter(|entry| {
            entry.owner == ShortcutOwner::CustomAosp
                && entry.location == ShortcutLocation::StartMenu
        })
        .cloned()
        .map(ShortcutAction::Remove)
        .collect()
}

/// Plan one explicit user pin, replacing a differing entry for the same owner, location, and package.
pub fn plan_manual_pin(
    manifest: &ShortcutManifest,
    owner: ShortcutOwner,
    location: ShortcutLocation,
    package: &str,
    label: &str,
) -> Result<Vec<ShortcutAction>, ShortcutError> {
    plan_manual_pin_with_icon(manifest, owner, location, package, label, None)
}

/// Plan one explicit user pin with an optional cached `.ico` path.
pub fn plan_manual_pin_with_icon(
    manifest: &ShortcutManifest,
    owner: ShortcutOwner,
    location: ShortcutLocation,
    package: &str,
    label: &str,
    icon_path: Option<&str>,
) -> Result<Vec<ShortcutAction>, ShortcutError> {
    if owner != ShortcutOwner::MyPhone {
        return Err(ShortcutError::InvalidOwner(
            "manual pins must be owned by my_phone".to_owned(),
        ));
    }
    let wanted = build_entry(owner, location, package, label, icon_path)?;
    if let Some(existing) = manifest.entries.iter().find(|existing| {
        existing.location == wanted.location
            && filenames_collide(&existing.filename, &wanted.filename)
            && !(existing.owner == wanted.owner && existing.package == wanted.package)
    }) {
        return Err(ShortcutError::InvalidName(format!(
            "shortcut filename {:?} collides with package {}",
            existing.filename, existing.package
        )));
    }
    let mut actions = Vec::new();
    let mut already_pinned = false;
    for existing in &manifest.entries {
        if existing.owner == owner
            && existing.location == location
            && existing.package == wanted.package
        {
            if *existing == wanted {
                already_pinned = true;
            } else {
                actions.push(ShortcutAction::Remove(existing.clone()));
            }
        }
    }
    if !already_pinned {
        actions.push(ShortcutAction::Create(wanted));
    }
    Ok(actions)
}

/// Plan removal of any pinned shortcut for a package at a location.
pub fn plan_manual_unpin(
    manifest: &ShortcutManifest,
    location: ShortcutLocation,
    package: &str,
) -> Vec<ShortcutAction> {
    manifest
        .entries
        .iter()
        .filter(|entry| {
            entry.owner == ShortcutOwner::MyPhone
                && entry.location == location
                && entry.package == package
        })
        .cloned()
        .map(ShortcutAction::Remove)
        .collect()
}

/// Delete only safe, direct `.lnk` files named by owned entries, reporting skipped and failed items.
///
/// `root_dir` must be the folder for the entries' shared location, such as the Serapis Start Menu
/// folder; passing the wrong shell folder could delete a same-named shortcut there.
pub fn remove_owned_shortcuts(root_dir: &Path, entries: &[ShortcutEntry]) -> CleanupReport {
    let mut report = CleanupReport::default();
    let root = match root_dir.canonicalize() {
        Ok(root) => root,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return report,
        Err(error) => {
            report
                .failed
                .push(format!("cannot resolve shortcut folder: {error}"));
            return report;
        }
    };
    for entry in entries {
        let filename = entry.filename.as_str();
        if !is_safe_shortcut_filename(filename) {
            report.skipped.push(filename.to_owned());
            continue;
        }
        let path = root.join(filename);
        if path.parent() != Some(root.as_path()) {
            report.skipped.push(filename.to_owned());
            continue;
        }
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                report.skipped.push(filename.to_owned());
                continue;
            }
            Err(error) => {
                report.failed.push(format!("{filename}: {error}"));
                continue;
            }
        };
        if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
            report.skipped.push(filename.to_owned());
            continue;
        }
        let resolved = match path.canonicalize() {
            Ok(resolved) => resolved,
            Err(error) => {
                report.failed.push(format!("{filename}: {error}"));
                continue;
            }
        };
        if resolved.parent() != Some(root.as_path()) {
            report.skipped.push(filename.to_owned());
            continue;
        }
        match std::fs::remove_file(&resolved) {
            Ok(()) => {
                if let Some(next) = report.deleted.checked_add(1) {
                    report.deleted = next;
                } else {
                    report.failed.push("deleted count overflow".to_owned());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                report.skipped.push(filename.to_owned());
            }
            Err(error) => report.failed.push(format!("{filename}: {error}")),
        }
    }
    report
}

fn is_safe_shortcut_filename(filename: &str) -> bool {
    if filename.is_empty()
        || !filename.to_ascii_lowercase().ends_with(".lnk")
        || filename.contains("..")
        || filename.chars().any(|character| {
            character.is_control()
                || matches!(
                    character,
                    '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'
                )
        })
    {
        return false;
    }
    let mut components = Path::new(filename).components();
    let Some(Component::Normal(component)) = components.next() else {
        return false;
    };
    if components.next().is_some() || component.to_str() != Some(filename) {
        return false;
    }
    let Some(stem) = filename.get(..filename.len().saturating_sub(4)) else {
        return false;
    };
    !stem.is_empty()
        && !stem.ends_with('.')
        && !stem.ends_with(' ')
        && !is_reserved_device_name(stem)
        && !filename.eq_ignore_ascii_case(LAUNCHER_SHORTCUT_FILENAME)
        && filename.encode_utf16().count() <= MAX_SHORTCUT_FILENAME_LEN
}

fn entry_to_json(entry: &ShortcutEntry) -> serde_json::Value {
    let mut value = serde_json::json!({
        "owner": entry.owner.as_str(),
        "location": entry.location.as_str(),
        "package": entry.package,
        "label": entry.label.trim(),
        "filename": entry.filename,
        "aumid": entry.aumid,
    });
    if let Some(icon_path) = &entry.icon_path
        && let Some(object) = value.as_object_mut()
    {
        object.insert(
            "icon".to_owned(),
            serde_json::Value::String(icon_path.clone()),
        );
    }
    value
}

fn parse_entry(value: &serde_json::Value) -> Result<ShortcutEntry, ShortcutError> {
    let object = value
        .as_object()
        .ok_or_else(|| ShortcutError::Manifest("entry must be an object".to_owned()))?;
    let field = |name: &str| -> Result<String, ShortcutError> {
        object
            .get(name)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                ShortcutError::Manifest(format!("entry field {name:?} must be a string"))
            })
    };
    let owner = ShortcutOwner::parse(&field("owner")?)
        .ok_or_else(|| ShortcutError::Manifest("entry has an unknown owner".to_owned()))?;
    let location = ShortcutLocation::parse(&field("location")?)
        .ok_or_else(|| ShortcutError::Manifest("entry has an unknown location".to_owned()))?;
    let package = field("package")?;
    let label = field("label")?;
    let filename = field("filename")?;
    let aumid = field("aumid")?;
    let icon_path = match object.get("icon") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(icon_path)) => {
            let trimmed = icon_path.trim();
            validate_icon_path_text(trimmed).map_err(|error| {
                ShortcutError::Manifest(format!("entry icon is invalid: {error}"))
            })?;
            Some(trimmed.to_owned())
        }
        Some(_) => {
            return Err(ShortcutError::Manifest(
                "entry field \"icon\" must be a string".to_owned(),
            ));
        }
    };
    validate_entry_fields(&label, &filename, &package, &aumid, icon_path.as_deref())?;
    Ok(ShortcutEntry {
        owner,
        location,
        package,
        label: label.trim().to_owned(),
        filename,
        aumid,
        icon_path,
    })
}

fn filenames_collide(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

fn validate_manifest_entries(entries: &[ShortcutEntry]) -> Result<(), ShortcutError> {
    for (index, entry) in entries.iter().enumerate() {
        validate_entry_fields(
            &entry.label,
            &entry.filename,
            &entry.package,
            &entry.aumid,
            entry.icon_path.as_deref(),
        )?;
        if entries.iter().skip(index.saturating_add(1)).any(|other| {
            other.location == entry.location && filenames_collide(&other.filename, &entry.filename)
        }) {
            return Err(ShortcutError::Manifest(format!(
                "duplicate shortcut filename {:?} at {}",
                entry.filename,
                entry.location.as_str()
            )));
        }
    }
    Ok(())
}

fn validate_entry_fields(
    label: &str,
    filename: &str,
    package: &str,
    aumid: &str,
    icon_path: Option<&str>,
) -> Result<(), ShortcutError> {
    let sanitized = sanitize_shortcut_filename(label)
        .map_err(|error| ShortcutError::Manifest(format!("entry label is invalid: {error}")))?;
    if sanitized != filename {
        return Err(ShortcutError::Manifest(
            "entry filename does not match its sanitized label".to_owned(),
        ));
    }
    let expected = app_user_model_id(package)
        .map_err(|error| ShortcutError::Manifest(format!("entry package is invalid: {error}")))?;
    if expected != aumid {
        return Err(ShortcutError::Manifest(
            "entry aumid does not match its package".to_owned(),
        ));
    }
    if let Some(icon_path) = icon_path {
        validate_icon_path_text(icon_path)
            .map_err(|error| ShortcutError::Manifest(format!("entry icon is invalid: {error}")))?;
    }
    Ok(())
}
