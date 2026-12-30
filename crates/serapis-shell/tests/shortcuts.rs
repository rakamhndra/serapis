use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serapis_shell::launcher::parse_shell_args;
use serapis_shell::launcher_settings::LauncherMode;
use serapis_shell::shortcuts::{
    ShortcutAction, ShortcutEntry, ShortcutLocation, ShortcutManifest, ShortcutOwner,
    app_user_model_id, apply_plan_to_manifest, build_shortcut_launch_spec, plan_aosp_sync,
    plan_aosp_sync_with_icons, plan_custom_aosp_cleanup, plan_manual_pin,
    plan_manual_pin_with_icon, plan_manual_unpin, remove_owned_shortcuts,
    sanitize_shortcut_filename,
};
use serapis_shell::shortcuts_win::{desktop_folder_for, start_menu_folder_for};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "serapis-shortcuts-{label}-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn entry(
    owner: ShortcutOwner,
    location: ShortcutLocation,
    package: &str,
    label: &str,
) -> ShortcutEntry {
    ShortcutEntry {
        owner,
        location,
        package: package.to_owned(),
        label: label.to_owned(),
        filename: sanitize_shortcut_filename(label).unwrap(),
        aumid: app_user_model_id(package).unwrap(),
        icon_path: None,
    }
}

#[test]
fn filename_sanitization_accepts_normal_app_names() {
    assert_eq!(
        sanitize_shortcut_filename("Settings").unwrap(),
        "Settings.lnk"
    );
    assert_eq!(
        sanitize_shortcut_filename("  Gallery 3D  ").unwrap(),
        "Gallery 3D.lnk"
    );
    assert_eq!(
        sanitize_shortcut_filename("Already.lnk").unwrap(),
        "Already.lnk"
    );
}

#[test]
fn filename_sanitization_rejects_path_separators_and_traversal() {
    for bad in [
        "Bad/Name",
        "Bad\\Name",
        "..",
        "../escape",
        "a..b",
        "C:drive",
    ] {
        assert!(
            sanitize_shortcut_filename(bad).is_err(),
            "should reject {bad:?}"
        );
    }
}

#[test]
fn filename_sanitization_rejects_control_chars_and_empty_input() {
    for bad in ["", "   ", "Bad\nName", "Bad\tName", "Bad\u{7f}Name"] {
        assert!(
            sanitize_shortcut_filename(bad).is_err(),
            "should reject {bad:?}"
        );
    }
}

#[test]
fn filename_sanitization_reserves_launcher_name() {
    assert!(sanitize_shortcut_filename("Serapis").is_err());
    assert!(sanitize_shortcut_filename("serapis").is_err());
    assert!(sanitize_shortcut_filename("Serapis.lnk").is_err());
}

#[test]
fn filename_sanitization_rejects_windows_reserved_device_names() {
    for bad in [
        "CON", "con", "PRN", "AUX", "NUL", "nul", "COM1", "com9", "LPT1", "lpt9", "CON.txt",
        "NUL .lnk",
    ] {
        assert!(
            sanitize_shortcut_filename(bad).is_err(),
            "should reject reserved name {bad:?}"
        );
    }
}

#[test]
fn filename_sanitization_rejects_overlong_labels() {
    let longest = format!("{}.lnk", "a".repeat(251));
    assert_eq!(sanitize_shortcut_filename(&longest).unwrap(), longest);
    let localized = format!("{}.lnk", "设置".repeat(50));
    assert_eq!(sanitize_shortcut_filename(&localized).unwrap(), localized);
    assert!(sanitize_shortcut_filename(&"a".repeat(260)).is_err());
    let emoji = "😀".repeat(128);
    assert!(sanitize_shortcut_filename(&emoji).is_err());
}

#[test]
fn filename_sanitization_strips_trailing_dots_and_spaces() {
    assert_eq!(sanitize_shortcut_filename("App...").unwrap(), "App.lnk");
    assert_eq!(sanitize_shortcut_filename("App . . ").unwrap(), "App.lnk");
    assert!(sanitize_shortcut_filename("...").is_err());
    assert!(sanitize_shortcut_filename(" . ").is_err());
}

#[test]
fn aumid_formatting_accepts_valid_android_packages() {
    assert_eq!(
        app_user_model_id("com.android.settings").unwrap(),
        "Serapis.App.com.android.settings"
    );
    assert_eq!(
        app_user_model_id("dev.serapis.fixture_two").unwrap(),
        "Serapis.App.dev.serapis.fixture_two"
    );
}

#[test]
fn aumid_formatting_rejects_invalid_packages() {
    for bad in [
        "",
        "single",
        "com..settings",
        ".com.example",
        "com.example.",
        "1com.example",
        "com.android settings",
        "com/example",
        "com.example;",
        "com.example-app",
        "com.android.Settings!",
    ] {
        assert!(
            app_user_model_id(bad).is_err(),
            "should reject package {bad:?}"
        );
    }
    let too_long = format!("a.{}", "b".repeat(128));
    assert!(app_user_model_id(&too_long).is_err());
}

#[test]
fn manifest_rejects_duplicate_filenames_at_same_location() {
    let dir = TempDir::new("manifest-duplicate");
    let first = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.vendor.one",
        "Shared",
    );
    let second = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.vendor.two",
        "Shared",
    );
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![first, second],
    };
    assert!(manifest.save(dir.path()).is_err());
    assert!(!ShortcutManifest::path(dir.path()).exists());

    std::fs::write(
        ShortcutManifest::path(dir.path()),
        br#"{"schema_version":1,"entries":[
            {"owner":"custom_aosp","location":"start_menu","package":"com.vendor.one","label":"Shared","filename":"Shared.lnk","aumid":"Serapis.App.com.vendor.one"},
            {"owner":"my_phone","location":"start_menu","package":"com.vendor.two","label":"Shared","filename":"Shared.lnk","aumid":"Serapis.App.com.vendor.two"}
        ]}"#,
    )
    .unwrap();
    assert!(ShortcutManifest::load(dir.path()).is_err());
}

#[test]
fn manifest_save_and_load_round_trips_in_temp_dir() {
    let dir = TempDir::new("manifest-roundtrip");
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![
            entry(
                ShortcutOwner::CustomAosp,
                ShortcutLocation::StartMenu,
                "com.android.settings",
                "Settings",
            ),
            entry(
                ShortcutOwner::MyPhone,
                ShortcutLocation::Desktop,
                "com.example.phone",
                "Phone App",
            ),
        ],
    };
    manifest.save(dir.path()).unwrap();
    assert!(ShortcutManifest::path(dir.path()).is_file());
    let loaded = ShortcutManifest::load(dir.path()).unwrap();
    assert_eq!(loaded, manifest);
}

#[test]
fn manifest_load_missing_file_returns_default() {
    let dir = TempDir::new("manifest-missing");
    let loaded = ShortcutManifest::load(dir.path()).unwrap();
    assert_eq!(loaded, ShortcutManifest::default());
}

#[test]
fn manifest_load_rejects_corrupt_or_unknown_manifest() {
    let dir = TempDir::new("manifest-corrupt");
    let path = ShortcutManifest::path(dir.path());

    std::fs::write(&path, b"{ not json").unwrap();
    assert!(ShortcutManifest::load(dir.path()).is_err());

    std::fs::write(&path, br#"{"schema_version":99,"entries":[]}"#).unwrap();
    assert!(ShortcutManifest::load(dir.path()).is_err());

    std::fs::write(
        &path,
        br#"{"schema_version":1,"entries":[{"owner":"other","location":"start_menu","package":"com.example.app","label":"App","filename":"App.lnk","aumid":"Serapis.App.com.example.app"}]}"#,
    )
    .unwrap();
    assert!(ShortcutManifest::load(dir.path()).is_err());
}

#[test]
fn manifest_load_rejects_tampered_entry_fields() {
    let dir = TempDir::new("manifest-tampered");
    let path = ShortcutManifest::path(dir.path());

    std::fs::write(
        &path,
        br#"{"schema_version":1,"entries":[{"owner":"custom_aosp","location":"start_menu","package":"com.example.app","label":"Settings","filename":"Chrome.lnk","aumid":"Serapis.App.com.example.app"}]}"#,
    )
    .unwrap();
    assert!(ShortcutManifest::load(dir.path()).is_err());

    std::fs::write(
        &path,
        br#"{"schema_version":1,"entries":[{"owner":"custom_aosp","location":"start_menu","package":"com.example.app","label":"Settings","filename":"Settings.lnk","aumid":"Serapis.App.com.other.app"}]}"#,
    )
    .unwrap();
    assert!(ShortcutManifest::load(dir.path()).is_err());
}

#[test]
fn manifest_save_rejects_inconsistent_entry() {
    let dir = TempDir::new("manifest-save-invalid");
    let bad = ShortcutEntry {
        owner: ShortcutOwner::MyPhone,
        location: ShortcutLocation::Desktop,
        package: "com.example.phone".to_owned(),
        label: "Phone App".to_owned(),
        filename: "Other.lnk".to_owned(),
        aumid: app_user_model_id("com.example.phone").unwrap(),
        icon_path: None,
    };
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![bad],
    };
    assert!(manifest.save(dir.path()).is_err());
    assert!(!ShortcutManifest::path(dir.path()).exists());
}

#[test]
fn manifest_save_rejects_unsupported_schema_version() {
    let dir = TempDir::new("manifest-schema");
    let manifest = ShortcutManifest {
        schema_version: 2,
        entries: vec![entry(
            ShortcutOwner::MyPhone,
            ShortcutLocation::Desktop,
            "com.example.phone",
            "Phone App",
        )],
    };
    assert!(manifest.save(dir.path()).is_err());
    assert!(!ShortcutManifest::path(dir.path()).exists());
}

#[test]
fn aosp_sync_creates_missing_keeps_unchanged_removes_stale_and_preserves_phone() {
    let keep = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.keep.app",
        "Keep App",
    );
    let stale = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.old.app",
        "Old App",
    );
    let phone_start = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::StartMenu,
        "com.phone.app",
        "Phone App",
    );
    let phone_desktop = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::Desktop,
        "com.phone.desktop",
        "Phone Desktop",
    );
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![
            keep.clone(),
            stale.clone(),
            phone_start.clone(),
            phone_desktop.clone(),
        ],
    };
    let actions = plan_aosp_sync(
        &manifest,
        &[("com.keep.app", "Keep App"), ("com.new.app", "New App")],
    )
    .unwrap();
    let new_entry = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.new.app",
        "New App",
    );
    assert_eq!(
        actions,
        vec![
            ShortcutAction::Remove(stale),
            ShortcutAction::Create(new_entry),
        ]
    );
    assert!(!actions.iter().any(|action| match action {
        ShortcutAction::Remove(item) | ShortcutAction::Create(item) => {
            item.owner == ShortcutOwner::MyPhone
        }
    }));
}

#[test]
fn aosp_sync_replaces_changed_label_for_same_package() {
    let old = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.app",
        "Old Label",
    );
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![old.clone()],
    };
    let actions = plan_aosp_sync(&manifest, &[("com.example.app", "New Label")]).unwrap();
    let new = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.app",
        "New Label",
    );
    assert_eq!(
        actions,
        vec![ShortcutAction::Remove(old), ShortcutAction::Create(new)]
    );
}

#[test]
fn custom_aosp_cleanup_removes_only_custom_aosp_start_menu_entries() {
    let aosp_start = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.android.settings",
        "Settings",
    );
    let aosp_desktop = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::Desktop,
        "com.android.camera",
        "Camera",
    );
    let phone_start = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::StartMenu,
        "com.phone.app",
        "Phone App",
    );
    let phone_desktop = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::Desktop,
        "com.phone.desktop",
        "Phone Desktop",
    );
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![aosp_start.clone(), aosp_desktop, phone_start, phone_desktop],
    };
    assert_eq!(
        plan_custom_aosp_cleanup(&manifest),
        vec![ShortcutAction::Remove(aosp_start)]
    );
}

#[test]
fn aosp_sync_rejects_duplicate_sanitized_filenames() {
    let manifest = ShortcutManifest::default();
    let result = plan_aosp_sync(
        &manifest,
        &[
            ("com.vendor.one", "Settings"),
            ("com.vendor.two", "settings"),
        ],
    );
    assert!(result.is_err());
}

#[test]
fn aosp_sync_rejects_unicode_case_folded_filename_collision() {
    let manifest = ShortcutManifest::default();
    let result = plan_aosp_sync(
        &manifest,
        &[("com.vendor.one", "Фото"), ("com.vendor.two", "фото")],
    );
    assert!(result.is_err());
}

#[test]
fn aosp_sync_rejects_collision_with_manual_phone_shortcut() {
    let phone = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::StartMenu,
        "com.phone.settings",
        "Settings",
    );
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![phone],
    };
    let result = plan_aosp_sync(&manifest, &[("com.android.settings", "Settings")]);
    assert!(result.is_err());
}

#[test]
fn manual_pin_rejects_non_phone_owner() {
    let manifest = ShortcutManifest::default();
    let result = plan_manual_pin(
        &manifest,
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.phone",
        "Phone App",
    );
    assert!(result.is_err());
}

#[test]
fn manual_unpin_ignores_custom_aosp_entries() {
    let aosp = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.phone",
        "Phone App",
    );
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![aosp],
    };
    assert!(
        plan_manual_unpin(&manifest, ShortcutLocation::StartMenu, "com.example.phone").is_empty()
    );
}

#[test]
fn manual_pin_is_idempotent_and_unpin_removes_matching_entry() {
    let empty = ShortcutManifest::default();
    let actions = plan_manual_pin(
        &empty,
        ShortcutOwner::MyPhone,
        ShortcutLocation::Desktop,
        "com.example.phone",
        "Phone App",
    )
    .unwrap();
    let pinned = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::Desktop,
        "com.example.phone",
        "Phone App",
    );
    assert_eq!(actions, vec![ShortcutAction::Create(pinned.clone())]);

    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![pinned.clone()],
    };
    assert!(
        plan_manual_pin(
            &manifest,
            ShortcutOwner::MyPhone,
            ShortcutLocation::Desktop,
            "com.example.phone",
            "Phone App",
        )
        .unwrap()
        .is_empty()
    );

    let start_pin = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::StartMenu,
        "com.example.phone",
        "Phone App",
    );
    let both = ShortcutManifest {
        schema_version: 1,
        entries: vec![pinned.clone(), start_pin.clone()],
    };
    assert_eq!(
        plan_manual_unpin(&both, ShortcutLocation::Desktop, "com.example.phone"),
        vec![ShortcutAction::Remove(pinned)]
    );
    assert!(plan_manual_unpin(&both, ShortcutLocation::StartMenu, "com.example.other").is_empty());
    let only_start = ShortcutManifest {
        schema_version: 1,
        entries: vec![start_pin],
    };
    assert_eq!(
        plan_manual_unpin(&only_start, ShortcutLocation::Desktop, "com.example.phone"),
        Vec::new()
    );
}

#[test]
fn remove_owned_shortcuts_deletes_owned_and_keeps_unowned() {
    let dir = TempDir::new("cleanup-owned");
    let root = dir.path().join("Serapis");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("Owned App.lnk"), b"owned").unwrap();
    std::fs::write(root.join("Unowned.lnk"), b"user").unwrap();
    std::fs::write(root.join("Owned.txt"), b"not shortcut").unwrap();

    let owned = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.owned",
        "Owned App",
    );
    let report = remove_owned_shortcuts(&root, std::slice::from_ref(&owned));
    assert_eq!(report.deleted, 1);
    assert!(report.failed.is_empty());
    assert!(!root.join("Owned App.lnk").exists());
    assert_eq!(std::fs::read(root.join("Unowned.lnk")).unwrap(), b"user");
    assert_eq!(
        std::fs::read(root.join("Owned.txt")).unwrap(),
        b"not shortcut"
    );
}

#[test]
fn remove_owned_shortcuts_refuses_launcher_name() {
    let dir = TempDir::new("cleanup-launcher");
    let root = dir.path().join("Serapis");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("Serapis.lnk"), b"launcher").unwrap();
    let mut launcher = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.launcher",
        "App",
    );
    launcher.filename = "serapis.lnk".to_owned();
    let report = remove_owned_shortcuts(&root, &[launcher]);
    assert_eq!(report.deleted, 0);
    assert_eq!(report.skipped, vec!["serapis.lnk".to_owned()]);
    assert!(root.join("Serapis.lnk").exists());
}

#[test]
fn remove_owned_shortcuts_handles_missing_folder_as_empty() {
    let dir = TempDir::new("cleanup-missing");
    let root = dir.path().join("Absent");
    let owned = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.owned",
        "Owned App",
    );
    let report = remove_owned_shortcuts(&root, std::slice::from_ref(&owned));
    assert_eq!(report.deleted, 0);
    assert!(report.skipped.is_empty());
    assert!(report.failed.is_empty());
}

#[test]
fn remove_owned_shortcuts_refuses_path_traversal_and_non_lnk_names() {
    let dir = TempDir::new("cleanup-traversal");
    let root = dir.path().join("Serapis");
    std::fs::create_dir_all(&root).unwrap();
    let outside = dir.path().join("Outside.lnk");
    std::fs::write(&outside, b"outside").unwrap();
    std::fs::write(root.join("Safe.lnk"), b"safe").unwrap();

    let mut traversal = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.evil",
        "Evil",
    );
    traversal.filename = "../Outside.lnk".to_owned();
    let mut nested = traversal.clone();
    nested.filename = "sub/Nested.lnk".to_owned();
    let mut text_file = traversal.clone();
    text_file.filename = "Safe.txt".to_owned();
    let missing = ShortcutEntry {
        filename: "Missing.lnk".to_owned(),
        icon_path: None,
        ..traversal.clone()
    };

    let report = remove_owned_shortcuts(&root, &[traversal, nested, text_file, missing]);
    assert_eq!(report.deleted, 0);
    assert_eq!(report.skipped.len(), 4);
    assert_eq!(std::fs::read(&outside).unwrap(), b"outside");
    assert_eq!(std::fs::read(root.join("Safe.lnk")).unwrap(), b"safe");
}

#[test]
fn launch_app_cli_parses_valid_package_and_optional_backend() {
    let plain = parse_shell_args(["--launch-app", "com.example.phone"]).unwrap();
    assert_eq!(plain.launch_app.as_deref(), Some("com.example.phone"));
    assert_eq!(plain.launch_backend, None);
    assert!(plain.launches.is_empty());

    let phone =
        parse_shell_args(["--backend", "my_phone", "--launch-app", "com.example.phone"]).unwrap();
    assert_eq!(phone.launch_app.as_deref(), Some("com.example.phone"));
    assert_eq!(phone.launch_backend, Some(LauncherMode::MyPhone));
    assert!(phone.launches.is_empty());

    let aosp = parse_shell_args([
        "--launch-app",
        "com.android.settings",
        "--backend",
        "custom_aosp",
    ])
    .unwrap();
    assert_eq!(aosp.launch_app.as_deref(), Some("com.android.settings"));
    assert_eq!(aosp.launch_backend, Some(LauncherMode::CustomAosp));
    assert!(aosp.launches.is_empty());
}

#[test]
fn launch_app_cli_rejects_missing_empty_and_invalid_packages() {
    let error = parse_shell_args(["--launch-app"]).unwrap_err();
    assert!(error.contains("--launch-app"), "{error}");

    for bad in [
        "",
        "   ",
        "single",
        "com..settings",
        "com.example;calc",
        "com.example$(id)",
        "com.example`id`",
        "com.example app",
        "com.example/app",
        "com.example\"",
    ] {
        assert!(
            parse_shell_args(["--launch-app", bad]).is_err(),
            "{bad:?} should be rejected"
        );
    }

    assert!(parse_shell_args(["--backend", "my_phone"]).is_err());
    assert!(parse_shell_args(["--backend", "bogus", "--launch-app", "com.example.phone"]).is_err());
    let error = parse_shell_args(["--backend"]).unwrap_err();
    assert!(error.contains("--backend"), "{error}");
}

#[test]
fn launch_app_cli_rejects_combined_flags() {
    assert!(
        parse_shell_args([
            "--launch-app",
            "com.example.phone",
            "--launch",
            "com.example.other"
        ])
        .is_err()
    );
    assert!(parse_shell_args(["--launch-app", "com.example.phone", "--setup"]).is_err());
    assert!(
        parse_shell_args([
            "--launch-app",
            "com.example.phone",
            "--install-apk",
            "app.apk"
        ])
        .is_err()
    );
    assert!(
        parse_shell_args([
            "--launch-app",
            "com.example.phone",
            "--launch-app",
            "com.example.other"
        ])
        .is_err()
    );
}

#[test]
fn my_phone_pin_unpin_transitions_manifest_for_start_menu_and_desktop() {
    let manifest = ShortcutManifest::default();
    let pin_start = plan_manual_pin(
        &manifest,
        ShortcutOwner::MyPhone,
        ShortcutLocation::StartMenu,
        "com.example.phone",
        "Phone App",
    )
    .unwrap();
    let with_start = apply_plan_to_manifest(&manifest, &pin_start).unwrap();
    assert_eq!(
        with_start.entries,
        vec![entry(
            ShortcutOwner::MyPhone,
            ShortcutLocation::StartMenu,
            "com.example.phone",
            "Phone App"
        )]
    );

    let pin_desktop = plan_manual_pin(
        &with_start,
        ShortcutOwner::MyPhone,
        ShortcutLocation::Desktop,
        "com.example.phone",
        "Phone App",
    )
    .unwrap();
    let with_both = apply_plan_to_manifest(&with_start, &pin_desktop).unwrap();
    assert_eq!(with_both.entries.len(), 2);

    let unpin_start =
        plan_manual_unpin(&with_both, ShortcutLocation::StartMenu, "com.example.phone");
    let after_unpin_start = apply_plan_to_manifest(&with_both, &unpin_start).unwrap();
    assert_eq!(
        after_unpin_start.entries,
        vec![entry(
            ShortcutOwner::MyPhone,
            ShortcutLocation::Desktop,
            "com.example.phone",
            "Phone App"
        )]
    );

    let unpin_desktop = plan_manual_unpin(
        &after_unpin_start,
        ShortcutLocation::Desktop,
        "com.example.phone",
    );
    let after_unpin_desktop = apply_plan_to_manifest(&after_unpin_start, &unpin_desktop).unwrap();
    assert!(after_unpin_desktop.entries.is_empty());
}

#[test]
fn shortcut_launch_spec_builds_validated_arguments() {
    let phone =
        build_shortcut_launch_spec(ShortcutOwner::MyPhone, "com.example.phone", "Phone App")
            .unwrap();
    assert_eq!(phone.filename, "Phone App.lnk");
    assert_eq!(phone.aumid, "Serapis.App.com.example.phone");
    assert_eq!(
        phone.arguments,
        "--backend my_phone --launch-app com.example.phone"
    );

    let aosp = build_shortcut_launch_spec(
        ShortcutOwner::CustomAosp,
        "com.android.settings",
        "Settings",
    )
    .unwrap();
    assert_eq!(aosp.filename, "Settings.lnk");
    assert_eq!(aosp.aumid, "Serapis.App.com.android.settings");
    assert_eq!(
        aosp.arguments,
        "--backend custom_aosp --launch-app com.android.settings"
    );
}

#[test]
fn shortcut_launch_spec_rejects_control_and_injection_characters() {
    for bad_label in [
        "",
        " ",
        "Bad\nName",
        "Bad\rName",
        "Bad\tName",
        "Bad\u{7f}Name",
        "Bad;Name",
        "Bad&Name",
        "Bad|Name",
        "Bad$Name",
        "Bad`Name",
        "Bad'Name",
        "Bad\"Name",
        "Bad<Name",
        "Bad>Name",
        "Bad$(calc)",
    ] {
        assert!(
            build_shortcut_launch_spec(ShortcutOwner::MyPhone, "com.example.phone", bad_label)
                .is_err(),
            "label {bad_label:?} should be rejected"
        );
    }

    for bad_package in [
        "",
        "single",
        "com.example;calc",
        "com.example$(id)",
        "com.example`id`",
        "com.example\"",
        "com.example\nnext",
        "com.example/app",
        "com.example app",
        "com.example&calc",
    ] {
        assert!(
            build_shortcut_launch_spec(ShortcutOwner::MyPhone, bad_package, "Phone App").is_err(),
            "package {bad_package:?} should be rejected"
        );
    }
}

#[test]
fn custom_aosp_sync_and_cleanup_preserve_my_phone_manual_pins() {
    let phone_start = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::StartMenu,
        "com.phone.app",
        "Phone App",
    );
    let phone_desktop = entry(
        ShortcutOwner::MyPhone,
        ShortcutLocation::Desktop,
        "com.phone.desktop",
        "Phone Desktop",
    );
    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![phone_start.clone(), phone_desktop.clone()],
    };
    let sync = plan_aosp_sync(&manifest, &[("com.android.settings", "Settings")]).unwrap();
    let synced = apply_plan_to_manifest(&manifest, &sync).unwrap();
    assert!(synced.entries.contains(&phone_start));
    assert!(synced.entries.contains(&phone_desktop));
    assert!(synced.entries.iter().any(|item| {
        item.owner == ShortcutOwner::CustomAosp && item.package == "com.android.settings"
    }));

    let cleanup = plan_custom_aosp_cleanup(&synced);
    let cleaned = apply_plan_to_manifest(&synced, &cleanup).unwrap();
    assert_eq!(cleaned.entries, vec![phone_start, phone_desktop]);
}

#[test]
fn manifest_load_accepts_legacy_entries_without_icon_path() {
    let dir = TempDir::new("manifest-legacy-no-icon");
    let path = ShortcutManifest::path(dir.path());
    std::fs::write(
        &path,
        br#"{"schema_version":1,"entries":[{"owner":"custom_aosp","location":"start_menu","package":"com.example.app","label":"App","filename":"App.lnk","aumid":"Serapis.App.com.example.app"}]}"#,
    )
    .unwrap();
    let manifest = ShortcutManifest::load(dir.path()).unwrap();
    assert_eq!(manifest.entries.len(), 1);
    assert_eq!(manifest.entries[0].icon_path, None);
}

#[test]
fn manifest_round_trips_optional_icon_and_planner_updates_changed_icons() {
    let dir = TempDir::new("manifest-icon-roundtrip");
    let icon = r"C:\fixture\serapis\app-icons\com.example.app\icon.ico";
    let actions = plan_aosp_sync_with_icons(
        &ShortcutManifest::default(),
        &[("com.example.app", "App", Some(icon))],
    )
    .unwrap();
    assert_eq!(actions.len(), 1);
    let created = match &actions[0] {
        ShortcutAction::Create(entry) => entry.clone(),
        other => panic!("expected create, got {other:?}"),
    };
    assert_eq!(created.icon_path.as_deref(), Some(icon));

    let manifest = ShortcutManifest {
        schema_version: 1,
        entries: vec![created.clone()],
    };
    manifest.save(dir.path()).unwrap();
    let loaded = ShortcutManifest::load(dir.path()).unwrap();
    assert_eq!(loaded, manifest);
    assert_eq!(loaded.entries[0].icon_path.as_deref(), Some(icon));

    let same =
        plan_aosp_sync_with_icons(&loaded, &[("com.example.app", "App", Some(icon))]).unwrap();
    assert!(
        same.is_empty(),
        "unchanged icon must not re-create: {same:?}"
    );

    let other = r"C:\fixture\serapis\app-icons\com.example.app\other.ico";
    let changed =
        plan_aosp_sync_with_icons(&loaded, &[("com.example.app", "App", Some(other))]).unwrap();
    assert_eq!(
        changed,
        vec![
            ShortcutAction::Remove(created.clone()),
            ShortcutAction::Create(ShortcutEntry {
                icon_path: Some(other.to_owned()),
                ..created
            }),
        ]
    );
    assert!(
        plan_aosp_sync_with_icons(
            &ShortcutManifest::default(),
            &[("com.example.app", "App", Some("bad.png"))]
        )
        .is_err()
    );
}

#[test]
fn manual_pin_with_icon_round_trips_in_manifest() {
    let dir = TempDir::new("manifest-pin-icon");
    let icon = r"C:\fixture\serapis\app-icons\com.example.phone\icon.ico";
    let actions = plan_manual_pin_with_icon(
        &ShortcutManifest::default(),
        ShortcutOwner::MyPhone,
        ShortcutLocation::StartMenu,
        "com.example.phone",
        "Phone App",
        Some(icon),
    )
    .unwrap();
    let manifest = apply_plan_to_manifest(&ShortcutManifest::default(), &actions).unwrap();
    assert_eq!(manifest.entries[0].icon_path.as_deref(), Some(icon));
    manifest.save(dir.path()).unwrap();
    let loaded = ShortcutManifest::load(dir.path()).unwrap();
    assert_eq!(loaded, manifest);
    assert!(
        plan_manual_pin_with_icon(
            &loaded,
            ShortcutOwner::MyPhone,
            ShortcutLocation::StartMenu,
            "com.example.phone",
            "Phone App",
            Some(icon),
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn manifest_load_rejects_non_ico_or_non_string_icon() {
    let dir = TempDir::new("manifest-icon-invalid");
    let path = ShortcutManifest::path(dir.path());
    std::fs::write(
        &path,
        br#"{"schema_version":1,"entries":[{"owner":"custom_aosp","location":"start_menu","package":"com.example.app","label":"App","filename":"App.lnk","aumid":"Serapis.App.com.example.app","icon":"bad.png"}]}"#,
    )
    .unwrap();
    assert!(ShortcutManifest::load(dir.path()).is_err());
    std::fs::write(
        &path,
        br#"{"schema_version":1,"entries":[{"owner":"custom_aosp","location":"start_menu","package":"com.example.app","label":"App","filename":"App.lnk","aumid":"Serapis.App.com.example.app","icon":7}]}"#,
    )
    .unwrap();
    assert!(ShortcutManifest::load(dir.path()).is_err());
}

#[test]
fn manifest_load_accepts_legacy_shell_character_labels_for_cleanup() {
    let dir = TempDir::new("manifest-legacy-label");
    let path = ShortcutManifest::path(dir.path());
    std::fs::write(
        &path,
        br#"{"schema_version":1,"entries":[{"owner":"my_phone","location":"start_menu","package":"com.example.mail","label":"Mail & Calendar","filename":"Mail & Calendar.lnk","aumid":"Serapis.App.com.example.mail"}]}"#,
    )
    .unwrap();
    let manifest = ShortcutManifest::load(dir.path()).unwrap();
    assert_eq!(manifest.entries.len(), 1);
    assert_eq!(manifest.entries[0].label, "Mail & Calendar");
    let actions = plan_manual_unpin(&manifest, ShortcutLocation::StartMenu, "com.example.mail");
    assert_eq!(
        actions,
        vec![ShortcutAction::Remove(manifest.entries[0].clone())]
    );
}

#[test]
fn shortcut_folders_use_dedicated_serapis_start_menu_and_desktop() {
    let appdata = Path::new(r"C:\Users\fixture\AppData\Roaming");
    let profile = Path::new(r"C:\Users\fixture");
    assert_eq!(
        start_menu_folder_for(appdata),
        appdata
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Serapis")
    );
    assert_eq!(desktop_folder_for(profile), profile.join("Desktop"));
}

#[cfg(unix)]
#[test]
fn remove_owned_shortcuts_refuses_symlinks() {
    let dir = TempDir::new("cleanup-symlink");
    let root = dir.path().join("Serapis");
    std::fs::create_dir_all(&root).unwrap();
    let target = root.join("Target.lnk");
    std::fs::write(&target, b"target").unwrap();
    std::os::unix::fs::symlink(&target, root.join("Link.lnk")).unwrap();

    let mut link = entry(
        ShortcutOwner::CustomAosp,
        ShortcutLocation::StartMenu,
        "com.example.link",
        "Link",
    );
    link.filename = "Link.lnk".to_owned();
    let report = remove_owned_shortcuts(&root, &[link]);
    assert_eq!(report.deleted, 0);
    assert_eq!(report.skipped, vec!["Link.lnk".to_owned()]);
    assert!(target.exists());
}
