use serapis_shell::adb_client::PhoneApp;
use serapis_shell::brand;
use serapis_shell::launcher_settings::LauncherMode;
use serapis_shell::launcher_state::{
    LauncherTab, LauncherView, UI_LABELS, app_matches_query, filter_aosp_apps, filter_phone_apps,
};

#[test]
fn launcher_navigation_defaults_to_home() {
    let view = LauncherView::default();
    assert_eq!(view.tab, LauncherTab::Home);
    assert_eq!(LauncherTab::default(), LauncherTab::Home);
    assert_eq!(LauncherTab::Home.label(), "Home");
    assert_eq!(LauncherTab::Settings.label(), "Settings");
    assert!(!view.setup_active);
    assert!(view.dark, "the launcher defaults to dark mode");
    assert_eq!(view.mode, LauncherMode::CustomAosp);
    assert_eq!(view.image_bytes, 0);
    assert!(!view.image_ready);
    assert!(view.image_error.is_none());
    assert!(!view.image_confirm);
    assert!(view.adb_status.is_none());
    assert!(view.scrcpy_status.is_none());
    assert_eq!(view.active_phone_windows.len(), 0);
    assert!(view.notice.is_none());
}

#[test]
fn launcher_labels_are_one_to_four_words_without_em_dash() {
    for label in UI_LABELS {
        let words = label.split_whitespace().count();
        assert!((1..=4).contains(&words), "{label}: {words} words");
        assert!(!label.contains('\u{2014}'), "{label}: contains an em dash");
        assert!(!label.contains('\n'), "{label}: contains a newline");
    }
}

#[test]
fn launcher_registers_landscape_bento_labels() {
    for label in [
        "Home",
        "Settings",
        "Dark theme",
        "Light theme",
        "AOSP LocalVm",
        "My Phone AdbPhone",
        "Device mode",
        "Appearance",
        "AOSP image",
        "Diagnostics",
        "Start Serapis",
        "Stop",
        "Refresh",
        "Installed apps",
        "Install APK",
        "Refresh tools",
        "Pairing pending",
        "Apps pending",
        "Show",
        "Hide",
        "Copy",
        "Clear",
        "Continue",
        "Cancel",
        "Check image",
        "Select AOSP",
        "Select My Phone",
        "Show logs",
        "ADB connection",
        "Wired",
        "Volume",
        "Volume failed",
        "No active windows",
        "Setup phone tools",
        "Delete phone tools",
        "Locate folder",
        "Tools folder",
        "Setup AOSP",
        "Import image",
        "Partial image",
        "Downloading...",
        "Importing...",
        "Download cancelled",
        "Import cancelled",
        "Setup cancelled",
        "Download failed",
        "Channel unavailable",
        "Import failed",
        "SHA-256 mismatch",
        "Invalid archive",
        "Extract tool missing",
        "Setup failed",
        "Verifying...",
        "Extracting...",
        "Assembling VM disk...",
        "Phone tools ready",
        "Phone tools failed",
        "Image imported",
        "Unsafe archive",
        "Extract failed",
        "Verification failed",
        "Not enough space",
        "Tools folder missing",
        "Tools folder saved",
        "Windows only",
        "Install failed",
        "Cleanup failed",
        "Picker failed",
        "Picker unavailable",
        "Save failed",
        "Image missing",
        "Image unavailable",
        "Invalid image",
        "Empty image",
        "Unsupported image",
    ] {
        assert!(UI_LABELS.contains(&label), "missing {label}");
    }
}

#[test]
fn removed_channel_url_and_appearance_chip_labels_are_gone() {
    for removed in [
        "M3 Expressive",
        "Channel URL needed",
        "Channel manifest URL",
        "URL saved",
        "URL cleared",
        "Invalid URL",
    ] {
        assert!(
            !UI_LABELS.contains(&removed),
            "removed label is still registered: {removed}"
        );
    }
}

#[test]
fn launcher_labels_are_unique() {
    let mut sorted = UI_LABELS.to_vec();
    sorted.sort_unstable();
    let original = sorted.len();
    sorted.dedup();
    assert_eq!(sorted.len(), original, "UI_LABELS contains duplicates");
}

#[test]
fn error_dialog_opens_copies_dismisses_and_closes_on_escape() {
    let mut view = LauncherView::default();
    assert!(view.error_dialog_copy_text().is_none());

    view.open_error_dialog(
        "Action failed",
        "no session config at <data-dir>. Run serapis init first.",
    );
    assert_eq!(
        view.error_dialog
            .as_ref()
            .map(|dialog| dialog.title.as_str()),
        Some("Action failed")
    );
    assert_eq!(
        view.error_dialog_copy_text().as_deref(),
        Some("no session config at <data-dir>. Run serapis init first.")
    );

    assert!(!view.handle_error_dialog_escape(false));
    assert!(view.error_dialog.is_some());
    assert!(view.handle_error_dialog_escape(true));
    assert!(view.error_dialog.is_none());
    assert!(!view.handle_error_dialog_escape(true));

    view.open_error_dialog("Session missing", "body text");
    view.dismiss_error_dialog();
    assert!(view.error_dialog.is_none());
    assert!(view.error_dialog_copy_text().is_none());
}

#[test]
fn notice_can_be_shown_and_dismissed() {
    let mut view = LauncherView::default();
    view.notice = Some("APK installed".to_owned());
    assert_eq!(view.notice.as_deref(), Some("APK installed"));
    view.dismiss_notice();
    assert!(view.notice.is_none());
    view.dismiss_notice();
    assert!(view.notice.is_none());
}

#[test]
fn queued_error_dialogs_are_preserved_and_deduplicated() {
    let mut view = LauncherView::default();
    view.open_error_dialog("Action failed", "first");
    view.open_error_dialog("Action failed", "second");
    view.open_error_dialog("Action failed", "first");
    assert_eq!(view.error_dialog_copy_text().as_deref(), Some("first"));
    view.dismiss_error_dialog();
    assert_eq!(view.error_dialog_copy_text().as_deref(), Some("second"));
    view.dismiss_error_dialog();
    assert!(view.error_dialog.is_none());
}

#[test]
fn app_search_matches_label_and_package_case_insensitively() {
    assert!(app_matches_query("Settings", "com.android.settings", ""));
    assert!(app_matches_query("Settings", "com.android.settings", "  "));
    assert!(app_matches_query("Settings", "com.android.settings", "SET"));
    assert!(app_matches_query(
        "Settings",
        "com.android.settings",
        "android.set"
    ));
    assert!(!app_matches_query(
        "Settings",
        "com.android.settings",
        "termux"
    ));

    let apps = vec!["com.android.settings".to_owned(), "org.termux".to_owned()];
    assert_eq!(
        filter_aosp_apps(&apps, "   "),
        vec!["com.android.settings", "org.termux"],
        "an empty query returns every installed app"
    );
    assert_eq!(filter_aosp_apps(&apps, "TERM"), vec!["org.termux"]);
    assert_eq!(
        filter_aosp_apps(&apps, "Android"),
        vec!["com.android.settings"]
    );
    assert!(filter_aosp_apps(&apps, "missing").is_empty());

    let phone = vec![
        PhoneApp {
            package: "com.example.notes".to_owned(),
            label: "Notes".to_owned(),
        },
        PhoneApp {
            package: "org.termux".to_owned(),
            label: "Termux".to_owned(),
        },
    ];
    assert_eq!(filter_phone_apps(&phone, "").len(), 2);
    assert_eq!(
        filter_phone_apps(&phone, "note")[0].package,
        "com.example.notes"
    );
    assert_eq!(filter_phone_apps(&phone, "TERMUX")[0].package, "org.termux");
    assert_eq!(filter_phone_apps(&phone, "example")[0].label, "Notes");
    assert!(filter_phone_apps(&phone, "missing").is_empty());
}

#[test]
fn brand_icon_rgba_matches_the_embedded_dimensions() {
    assert_eq!(brand::ICON_WIDTH, 64);
    assert_eq!(brand::ICON_HEIGHT, 64);
    assert_eq!(
        brand::ICON_RGBA.len(),
        (brand::ICON_WIDTH * brand::ICON_HEIGHT * 4) as usize
    );
}
