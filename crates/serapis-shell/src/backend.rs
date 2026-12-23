//! Unified dual-backend model for the launcher: local AOSP VM and ADB phone.

use crate::launcher_settings::LauncherMode;

/// Which backend serves the user's apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackendKind {
    LocalVm,
    AdbPhone,
}

impl BackendKind {
    /// Every backend in display order.
    pub const ALL: [Self; 2] = [Self::LocalVm, Self::AdbPhone];

    /// Map the persisted launcher mode to its backend.
    pub fn from_mode(mode: LauncherMode) -> Self {
        match mode {
            LauncherMode::CustomAosp => Self::LocalVm,
            LauncherMode::MyPhone => Self::AdbPhone,
        }
    }

    /// Map this backend to the persisted launcher mode.
    pub fn mode(self) -> LauncherMode {
        match self {
            Self::LocalVm => LauncherMode::CustomAosp,
            Self::AdbPhone => LauncherMode::MyPhone,
        }
    }

    /// Concise 1 to 4 word label for Settings and Setup.
    pub fn label(self) -> &'static str {
        match self {
            Self::LocalVm => "AOSP LocalVm",
            Self::AdbPhone => "My Phone AdbPhone",
        }
    }
}

impl From<LauncherMode> for BackendKind {
    fn from(mode: LauncherMode) -> Self {
        Self::from_mode(mode)
    }
}

impl From<BackendKind> for LauncherMode {
    fn from(kind: BackendKind) -> Self {
        kind.mode()
    }
}

/// Only one backend session owns host audio and clipboard at a time.
pub const AUDIO_CLIPBOARD_OWNERS: u8 = 1;

/// Honest setup readiness for a backend at the current milestone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupReadiness {
    Ready,
    NeedsImage,
    PairingPending,
    PendingApps,
}

impl SetupReadiness {
    /// Concise 1 to 4 word label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::NeedsImage => "Image needed",
            Self::PairingPending => "Pairing pending",
            Self::PendingApps => "Apps pending",
        }
    }
}

/// Readiness derived from backend kind and whether a local image is present.
pub fn readiness(kind: BackendKind, has_local_image: bool) -> SetupReadiness {
    match kind {
        BackendKind::LocalVm => {
            if has_local_image {
                SetupReadiness::Ready
            } else {
                SetupReadiness::NeedsImage
            }
        }
        BackendKind::AdbPhone => SetupReadiness::PairingPending,
    }
}

/// Capabilities shared by the UI, shortcut planner, and install path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendCapabilities {
    pub auto_start_menu_shortcuts: bool,
    pub manual_pin_shortcuts: bool,
    pub supports_apk_install: bool,
    pub supports_virtual_display: bool,
    /// `None` means no hard cap; the UI shows the live active window count.
    pub max_concurrent_windows: Option<usize>,
}

impl BackendCapabilities {
    /// Capability contract for one backend.
    pub const fn for_kind(kind: BackendKind) -> Self {
        match kind {
            BackendKind::LocalVm => Self {
                auto_start_menu_shortcuts: true,
                manual_pin_shortcuts: false,
                supports_apk_install: true,
                supports_virtual_display: false,
                max_concurrent_windows: None,
            },
            BackendKind::AdbPhone => Self {
                auto_start_menu_shortcuts: false,
                manual_pin_shortcuts: true,
                supports_apk_install: true,
                supports_virtual_display: true,
                max_concurrent_windows: None,
            },
        }
    }
}

/// One app entry shown by the launcher for either backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppItem {
    pub backend: BackendKind,
    pub package: String,
    pub label: String,
}

impl AppItem {
    /// Build an app entry with an explicit display label.
    pub fn new(backend: BackendKind, package: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            backend,
            package: package.into(),
            label: label.into(),
        }
    }

    /// Build a local VM app entry whose label is its package name.
    pub fn local_vm(package: impl Into<String>) -> Self {
        let package = package.into();
        Self {
            backend: BackendKind::LocalVm,
            label: package.clone(),
            package,
        }
    }
}
