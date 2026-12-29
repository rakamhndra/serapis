#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code"
)]

use serapis_shell::adb_client::PhoneApp;
use serapis_shell::launcher_settings::LauncherMode;
use serapis_shell::launcher_state::{
    AdbConnectionMode, ErrorDialog, LauncherTab, LauncherView, UI_LABELS, app_matches_query,
    display_app_label, filter_aosp_apps, filter_phone_apps,
};

#[test]
fn launcher_state_defaults_without_egui_rendering_state() {
    let view = LauncherView::default();
    assert!(view.dark);
    assert_eq!(view.mode, LauncherMode::CustomAosp);
    assert_eq!(view.setup_choice, LauncherMode::CustomAosp);
    assert_eq!(view.tab, LauncherTab::Home);
    assert_eq!(view.adb_connection_mode, AdbConnectionMode::Wired);
    assert!(view.apps.is_empty());
    assert!(view.phone_apps.is_empty());
    assert!(view.image_files.is_empty());
    assert!(view.error_dialog.is_none());
    assert!(!view.show_logs);
}

#[test]
fn launcher_state_pure_helpers_stay_toolkit_neutral() {
    assert!(!UI_LABELS.is_empty());
    assert!(app_matches_query("Camera", "com.example.camera", "cam"));
    assert_eq!(display_app_label("com.example.camera"), "Camera");
    assert_eq!(
        filter_aosp_apps(&["com.example.camera".to_owned()], "CAM"),
        vec!["com.example.camera"]
    );
    let phone_apps = vec![PhoneApp {
        package: "com.example.maps".to_owned(),
        label: "Maps".to_owned(),
    }];
    assert_eq!(filter_phone_apps(&phone_apps, "maps").len(), 1);
    assert_eq!(
        ErrorDialog::new("Title", "Body").copy_text(),
        "Body".to_owned()
    );
}
