use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serapis_core::profile::GpuMode;
use serapis_core::session::{SessionConfig, config_path};
use serapis_shell::image_store::{
    ImageImportError, delete_image_files, format_freed_bytes, has_local_image, image_usage,
    import_image_with_progress, validate_image_path, validate_import_source,
};
use serapis_shell::launcher_settings::{
    DeviceMode, LauncherSettings, validate_channel_manifest_url,
};

fn temp_dir(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir =
        std::env::temp_dir().join(format!("serapis-setup-{name}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn device_mode_defaults_and_round_trips_as_settings_json() {
    assert_eq!(DeviceMode::default(), DeviceMode::CustomAosp);
    assert_eq!(DeviceMode::CustomAosp.as_str(), "custom_aosp");
    assert_eq!(DeviceMode::MyPhone.as_str(), "my_phone");
    assert_eq!(
        DeviceMode::parse("custom_aosp"),
        Some(DeviceMode::CustomAosp)
    );
    assert_eq!(DeviceMode::parse("my_phone"), Some(DeviceMode::MyPhone));
    assert_eq!(DeviceMode::parse("other"), None);

    for mode in [DeviceMode::CustomAosp, DeviceMode::MyPhone] {
        let dir = temp_dir("settings");
        let settings = LauncherSettings {
            mode,
            ..LauncherSettings::default()
        };
        settings.save(&dir).unwrap();
        assert_eq!(LauncherSettings::load(&dir), settings);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn optional_setup_paths_round_trip_in_launcher_settings_json() {
    let dir = temp_dir("settings-paths");
    let tools = dir.join("tools").join("scrcpy");
    let settings = LauncherSettings {
        mode: DeviceMode::MyPhone,
        phone_tools_dir: Some(tools.clone()),
    };
    settings.save(&dir).unwrap();
    let loaded = LauncherSettings::load(&dir);
    assert_eq!(loaded, settings);
    assert_eq!(loaded.phone_tools_dir, Some(tools));

    std::fs::write(
        dir.join("launcher-settings.json"),
        br#"{"mode":"custom_aosp","phone_tools_dir":"","channel_manifest_url":"http://bad"}"#,
    )
    .unwrap();
    let sanitized = LauncherSettings::load(&dir);
    assert_eq!(sanitized.phone_tools_dir, None);
    let text = std::fs::read_to_string(dir.join("launcher-settings.json")).unwrap();
    assert!(!text.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn built_in_channel_manifest_url_passes_https_validation() {
    let url = serapis_provision::channel_v2::DEFAULT_CHANNEL_V2_MANIFEST_URL;
    assert_eq!(validate_channel_manifest_url(url).unwrap(), url);
    assert!(url.starts_with("https://"));
    assert!(!url.contains("pub-test"));
}

#[test]
fn legacy_channel_manifest_url_key_is_ignored_on_save() {
    let dir = temp_dir("settings-legacy-url");
    let settings = LauncherSettings {
        mode: DeviceMode::CustomAosp,
        phone_tools_dir: None,
    };
    settings.save(&dir).unwrap();
    let text = std::fs::read_to_string(dir.join("launcher-settings.json")).unwrap();
    assert!(!text.contains("channel_manifest_url"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn launcher_settings_can_be_saved_repeatedly_with_updated_fields() {
    let dir = temp_dir("settings-repeat");
    let mut settings = LauncherSettings::default();
    settings.save(&dir).unwrap();
    settings.mode = DeviceMode::MyPhone;
    settings.phone_tools_dir = Some(dir.join("tools"));
    settings.save(&dir).unwrap();
    assert_eq!(LauncherSettings::load(&dir), settings);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn channel_manifest_url_requires_https_without_whitespace() {
    assert_eq!(
        validate_channel_manifest_url("https://pub-test.r2.dev/serapis/channel-v2.json").unwrap(),
        "https://pub-test.r2.dev/serapis/channel-v2.json"
    );
    assert_eq!(
        validate_channel_manifest_url("HTTPS://pub-test.r2.dev:8443/serapis/channel-v2.json")
            .unwrap(),
        "HTTPS://pub-test.r2.dev:8443/serapis/channel-v2.json"
    );
    assert_eq!(
        validate_channel_manifest_url("https://[::1]:8443/serapis/channel-v2.json").unwrap(),
        "https://[::1]:8443/serapis/channel-v2.json"
    );
    for bad in [
        "",
        "   ",
        "http://pub-test.r2.dev/serapis/channel-v2.json",
        " https://pub-test.r2.dev/serapis/channel-v2.json",
        "https://pub-test.r2.dev/serapis/channel-v2.json ",
        "https://pub-test.r2.dev/serapis/a b.json",
        "https://",
        "https://#frag",
        "https://?q=1",
        "https://user@",
        "https://host:notaport",
        "https://host:0",
        "https://:443",
        "https://host\\path",
        "https://foo..bar/x",
        "https://-bad/x",
        "not-a-url",
    ] {
        assert!(
            validate_channel_manifest_url(bad).is_err(),
            "{bad:?} should be rejected"
        );
    }
}

#[test]
fn import_image_source_rejects_missing_directory_and_empty_file() {
    let dir = temp_dir("import-source");
    let missing = dir.join("missing.raw");
    assert!(validate_import_source(&missing).is_err());

    let directory = dir.join("folder.raw");
    std::fs::create_dir_all(&directory).unwrap();
    assert!(validate_import_source(&directory).is_err());

    let empty = dir.join("empty.raw");
    std::fs::write(&empty, b"").unwrap();
    assert!(validate_import_source(&empty).is_err());

    let fixture = dir.join("kernel.bin");
    std::fs::write(&fixture, [1_u8; 32]).unwrap();
    assert_eq!(validate_import_source(&fixture).unwrap(), 32);

    #[cfg(unix)]
    {
        let link = dir.join("link.raw");
        std::os::unix::fs::symlink(&fixture, &link).unwrap();
        assert!(validate_import_source(&link).is_err());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn importing_raw_image_copies_with_progress_and_atomic_target() {
    let dir = temp_dir("import-copy");
    let source = dir.join("kernel.bin");
    std::fs::write(&source, [7_u8; 64]).unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let mut copied = 0_u64;
    let outcome = import_image_with_progress(
        &data,
        &source,
        |progress| copied = progress.copied_bytes,
        || false,
    )
    .unwrap();
    assert_eq!(outcome.target, data.join("kernel.bin"));
    assert_eq!(outcome.bytes, 64);
    assert_eq!(copied, 64);
    assert_eq!(std::fs::read(&outcome.target).unwrap(), vec![7_u8; 64]);
    assert!(!data.join("kernel.bin.import.part").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn importing_image_replaces_existing_target_without_temp_or_backup() {
    let dir = temp_dir("import-replace");
    let source = dir.join("kernel.bin");
    std::fs::write(&source, [2_u8; 48]).unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("kernel.bin"), [1_u8; 16]).unwrap();
    let outcome = import_image_with_progress(&data, &source, |_| {}, || false).unwrap();
    assert_eq!(outcome.target, data.join("kernel.bin"));
    assert_eq!(outcome.bytes, 48);
    assert_eq!(std::fs::read(&outcome.target).unwrap(), vec![2_u8; 48]);
    assert!(!data.join("kernel.bin.import.part").exists());
    assert!(!data.join("kernel.bin.import.old").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn importing_zip_archive_copies_to_hash_named_channel_path() {
    let dir = temp_dir("import-zip");
    let source = dir.join("image.zip");
    std::fs::write(&source, b"hello").unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let expected = data
        .join("images")
        .join("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824.zip");
    let first = import_image_with_progress(&data, &source, |_| {}, || false).unwrap();
    assert_eq!(first.target, expected);
    assert_eq!(first.bytes, 5);
    assert_eq!(std::fs::read(&expected).unwrap(), b"hello");
    let second = import_image_with_progress(&data, &source, |_| {}, || false).unwrap();
    assert_eq!(second.target, expected);
    assert_eq!(std::fs::read(&expected).unwrap(), b"hello");
    assert!(!expected.with_extension("zip.import.old").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancelling_image_import_removes_the_partial_temp_file() {
    let dir = temp_dir("import-cancel");
    let source = dir.join("kernel.bin");
    std::fs::write(&source, vec![3_u8; 600_000]).unwrap();
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let result = import_image_with_progress(
        &data,
        &source,
        |_| {
            cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        },
        || cancel.load(std::sync::atomic::Ordering::SeqCst),
    );
    assert!(matches!(result, Err(ImageImportError::Cancelled)));
    assert!(!data.join("kernel.bin").exists());
    assert!(!data.join("kernel.bin.import.part").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_or_invalid_settings_fall_back_to_custom_aosp() {
    let dir = temp_dir("missing-settings");
    assert_eq!(LauncherSettings::load(&dir).mode, DeviceMode::CustomAosp);
    std::fs::write(dir.join("launcher-settings.json"), b"{not json").unwrap();
    assert_eq!(LauncherSettings::load(&dir).mode, DeviceMode::CustomAosp);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn setup_argument_is_parsed() {
    let parsed = serapis_shell::launcher::parse_shell_args(["--setup"]).unwrap();
    assert!(parsed.setup);
    assert!(parsed.launches.is_empty());
    assert!(parsed.install_apk.is_none());
    let normal = serapis_shell::launcher::parse_shell_args(Vec::<String>::new()).unwrap();
    assert!(!normal.setup);
    assert!(
        serapis_shell::launcher::parse_shell_args(["--setup", "--install-apk", "a.apk"]).is_err()
    );
}

#[test]
fn image_usage_and_delete_only_touch_allowlisted_files() {
    let dir = temp_dir("delete");
    std::fs::write(dir.join("kernel.bin"), [1_u8; 10]).unwrap();
    std::fs::write(dir.join("super.raw"), [2_u8; 20]).unwrap();
    std::fs::write(dir.join("session.json"), [3_u8; 99]).unwrap();
    std::fs::write(dir.join("vendor").as_path(), b"keep").unwrap();

    assert_eq!(image_usage(&dir).unwrap().bytes, 30);
    assert_eq!(delete_image_files(&dir).unwrap().freed_bytes, 30);
    assert!(!dir.join("kernel.bin").exists());
    assert!(!dir.join("super.raw").exists());
    assert!(dir.join("session.json").exists());
    assert!(dir.join("vendor").exists());
    assert_eq!(image_usage(&dir).unwrap().bytes, 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn image_path_validation_refuses_disallowed_and_outside_paths() {
    let root = temp_dir("root");
    let other = temp_dir("other");
    assert!(validate_image_path(&root, &root.join("kernel.bin")).is_ok());
    assert!(validate_image_path(&root, &root.join("evil.txt")).is_err());
    assert!(validate_image_path(&root, &other.join("kernel.bin")).is_err());

    // A symlinked allowlisted filename must be refused rather than followed.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(other.join("kernel.bin"), root.join("kernel.bin")).unwrap();
        assert!(validate_image_path(&root, &root.join("kernel.bin")).is_err());
    }
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn downloaded_channel_archive_is_counted_and_deleted() {
    let dir = temp_dir("channel-archive");
    let images = dir.join("images");
    std::fs::create_dir_all(&images).unwrap();
    let archive = images.join(format!("{}.zip", "a".repeat(64)));
    std::fs::write(&archive, [7_u8; 40]).unwrap();
    std::fs::write(images.join("keep.txt"), b"keep").unwrap();
    assert_eq!(image_usage(&dir).unwrap().bytes, 40);
    assert_eq!(delete_image_files(&dir).unwrap().freed_bytes, 40);
    assert!(!archive.exists());
    assert!(images.join("keep.txt").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_artifacts_are_counted_and_deleted() {
    let dir = temp_dir("import-artifacts");
    let images = dir.join("images");
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(dir.join("kernel.bin.import.part"), [1_u8; 7]).unwrap();
    std::fs::write(dir.join("gpt.raw.import.old"), [2_u8; 3]).unwrap();
    std::fs::write(images.join(".import.part"), [3_u8; 5]).unwrap();
    std::fs::write(
        images.join(format!("{}.zip.import.old", "a".repeat(64))),
        [4_u8; 9],
    )
    .unwrap();
    assert_eq!(image_usage(&dir).unwrap().bytes, 24);
    assert_eq!(delete_image_files(&dir).unwrap().freed_bytes, 24);
    assert!(!dir.join("kernel.bin.import.part").exists());
    assert!(!images.join(".import.part").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn freed_size_formatting_is_clean_in_gb_and_bytes() {
    assert_eq!(format_freed_bytes(0), "0 B");
    assert_eq!(format_freed_bytes(12_000_000_000), "12.0 GB");
    assert_eq!(format_freed_bytes(512), "512 B");
}

#[test]
fn local_image_detection_requires_core_image_files() {
    let dir = temp_dir("present");
    assert!(!has_local_image(&dir));
    for name in ["kernel.bin", "initramfs.img", "gpt.raw"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    assert!(
        !has_local_image(&dir),
        "artifacts without session.json are partial"
    );
    SessionConfig {
        profile: "phone".to_owned(),
        memory_mb: 3072,
        gpu_mode: GpuMode::Guest,
        session: "serapis".to_owned(),
        image_dir: dir.clone(),
        disk: dir.join("gpt.raw"),
    }
    .write(&config_path(&dir))
    .unwrap();
    assert!(has_local_image(&dir));
    std::fs::remove_file(dir.join("gpt.raw")).unwrap();
    assert!(!has_local_image(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}
