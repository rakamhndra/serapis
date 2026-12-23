use serapis_shell::brand;
use serapis_shell::launcher_settings::LauncherMode;
use serapis_shell::launcher_ui::{LauncherTab, LauncherView, UI_LABELS};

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
    assert!(view.image_error.is_none());
    assert!(!view.image_confirm);
    assert!(view.adb_status.is_none());
    assert!(view.scrcpy_status.is_none());
    assert_eq!(view.active_windows, 0);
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
        "Developer",
        "Package",
        "Screenshot",
        "No active windows",
        "Setup Phone Tools",
        "Locate folder",
        "Tools folder",
        "Setup AOSP",
        "Import image",
        "Partial image",
        "Channel URL needed",
        "Channel manifest URL",
        "Downloading...",
        "Importing...",
        "Download cancelled",
        "Import cancelled",
        "Download failed",
        "Import failed",
        "SHA-256 mismatch",
        "Phone tools ready",
        "Phone tools failed",
        "Image imported",
        "URL saved",
        "URL cleared",
        "Invalid URL",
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
        "Invalid image",
        "Empty image",
        "Unsupported image",
    ] {
        assert!(UI_LABELS.contains(&label), "missing {label}");
    }
}

#[test]
fn brand_color_image_matches_the_embedded_icon_dimensions() {
    let image = brand::color_image();
    assert_eq!(
        image.size,
        [brand::ICON_WIDTH as usize, brand::ICON_HEIGHT as usize]
    );
    assert_eq!(image.pixels.len(), 64 * 64);
}
