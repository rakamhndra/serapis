use serapis_shell::backend::{
    AUDIO_CLIPBOARD_OWNERS, AppItem, BackendCapabilities, BackendKind, SetupReadiness, readiness,
};
use serapis_shell::launcher_settings::LauncherMode;
use serapis_shell::window::{LAUNCHER_DEFAULT_SIZE, LAUNCHER_MIN_SIZE};

#[test]
fn backend_kind_round_trips_through_launcher_mode() {
    assert_eq!(
        BackendKind::from(LauncherMode::CustomAosp),
        BackendKind::LocalVm
    );
    assert_eq!(
        BackendKind::from(LauncherMode::MyPhone),
        BackendKind::AdbPhone
    );
    assert_eq!(BackendKind::LocalVm.mode(), LauncherMode::CustomAosp);
    assert_eq!(BackendKind::AdbPhone.mode(), LauncherMode::MyPhone);

    for kind in BackendKind::ALL {
        let mode = kind.mode();
        assert_eq!(BackendKind::from(mode), kind, "{kind:?}");
        assert_eq!(mode, kind.mode(), "{kind:?}");
    }
}

#[test]
fn local_vm_keeps_auto_start_menu_shortcuts() {
    let caps = BackendCapabilities::for_kind(BackendKind::LocalVm);
    assert!(caps.auto_start_menu_shortcuts);
    assert!(caps.supports_apk_install);
    assert!(!caps.supports_virtual_display);
}

#[test]
fn adb_phone_disables_auto_shortcuts_but_keeps_manual_pins_and_unlimited_windows() {
    let caps = BackendCapabilities::for_kind(BackendKind::AdbPhone);
    assert!(!caps.auto_start_menu_shortcuts);
    assert!(caps.manual_pin_shortcuts);
    assert!(caps.supports_apk_install);
    assert!(caps.supports_virtual_display);
    assert_eq!(
        caps.max_concurrent_windows, None,
        "AdbPhone must not keep the old max 3 window cap"
    );
    assert_eq!(AUDIO_CLIPBOARD_OWNERS, 1);
}

#[test]
fn setup_readiness_reports_honest_pending_states() {
    assert_eq!(readiness(BackendKind::LocalVm, true), SetupReadiness::Ready);
    assert_eq!(
        readiness(BackendKind::LocalVm, false),
        SetupReadiness::NeedsImage
    );
    assert_eq!(
        readiness(BackendKind::AdbPhone, false),
        SetupReadiness::PairingPending
    );
    assert_eq!(SetupReadiness::PairingPending.label(), "Pairing pending");
    assert_eq!(SetupReadiness::PendingApps.label(), "Apps pending");
}

#[test]
fn app_items_keep_backend_and_package() {
    let item = AppItem::local_vm("com.android.settings");
    assert_eq!(item.backend, BackendKind::LocalVm);
    assert_eq!(item.package, "com.android.settings");
    assert_eq!(item.label, "com.android.settings");

    let phone = AppItem::new(BackendKind::AdbPhone, "com.example.app", "Example");
    assert_eq!(phone.backend, BackendKind::AdbPhone);
    assert_eq!(phone.label, "Example");
}

#[test]
fn launcher_window_sizing_defaults_are_landscape_and_not_smaller_than_minimum() {
    const {
        assert!(LAUNCHER_DEFAULT_SIZE[0] >= LAUNCHER_MIN_SIZE[0]);
        assert!(LAUNCHER_DEFAULT_SIZE[1] >= LAUNCHER_MIN_SIZE[1]);
        assert!(LAUNCHER_DEFAULT_SIZE[0] > LAUNCHER_DEFAULT_SIZE[1]);
        assert!(LAUNCHER_MIN_SIZE[0] > LAUNCHER_MIN_SIZE[1]);
        assert!(LAUNCHER_MIN_SIZE[0] > 0.0 && LAUNCHER_MIN_SIZE[1] > 0.0);
    }
}
