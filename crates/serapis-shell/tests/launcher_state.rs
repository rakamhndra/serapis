#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code"
)]

use std::collections::HashMap;

use serapis_shell::adb_client::PhoneApp;
use serapis_shell::launcher_settings::LauncherMode;
use serapis_shell::launcher_state::{
    AdbConnectionMode, ErrorDialog, LauncherTab, LauncherView, UI_LABELS, app_label_from,
    app_matches_query, display_app_label, filter_aosp_apps, filter_aosp_apps_with_labels,
    filter_phone_apps,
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

#[test]
fn cached_app_labels_override_the_heuristic_and_fall_back_when_missing() {
    let apps = vec![
        "com.example.notes".to_owned(),
        "com.example.maps".to_owned(),
    ];
    let labels = HashMap::from([("com.example.notes".to_owned(), "Notes Pro".to_owned())]);
    assert_eq!(app_label_from(&labels, "com.example.notes"), "Notes Pro");
    assert_eq!(app_label_from(&labels, "com.example.maps"), "Maps");
    assert_eq!(
        filter_aosp_apps_with_labels(&apps, &labels, "pro"),
        vec!["com.example.notes"]
    );
    assert_eq!(
        filter_aosp_apps_with_labels(&apps, &labels, "maps"),
        vec!["com.example.maps"]
    );

    let mut view = LauncherView::default();
    assert!(view.app_labels.is_empty());
    view.app_labels = labels;
    assert_eq!(view.app_label("com.example.notes"), "Notes Pro");
    assert_eq!(view.app_label("com.example.maps"), "Maps");
}
