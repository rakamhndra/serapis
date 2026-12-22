use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serapis_shell::image_store::{
    delete_image_files, format_freed_bytes, has_local_image, image_usage, validate_image_path,
};
use serapis_shell::launcher_settings::{DeviceMode, LauncherSettings};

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
        let settings = LauncherSettings { mode };
        settings.save(&dir).unwrap();
        assert_eq!(LauncherSettings::load(&dir), settings);
        let _ = std::fs::remove_dir_all(&dir);
    }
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
    assert!(has_local_image(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}
