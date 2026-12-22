use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serapis_shell::shortcuts::{
    ShortcutAction, ShortcutEntry, ShortcutLocation, ShortcutManifest, ShortcutOwner,
    app_user_model_id, plan_aosp_sync, plan_custom_aosp_cleanup, plan_manual_pin,
    plan_manual_unpin, remove_owned_shortcuts, sanitize_shortcut_filename,
};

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
        ..traversal.clone()
    };

    let report = remove_owned_shortcuts(&root, &[traversal, nested, text_file, missing]);
    assert_eq!(report.deleted, 0);
    assert_eq!(report.skipped.len(), 4);
    assert_eq!(std::fs::read(&outside).unwrap(), b"outside");
    assert_eq!(std::fs::read(root.join("Safe.lnk")).unwrap(), b"safe");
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
