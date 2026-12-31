use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serapis_shell::phone_setup::{
    ArchivePathError, SCRCPY_WIN64_SHA256, SCRCPY_WIN64_URL, delete_phone_tools, progress_percent,
    validate_archive_entry, verify_downloaded_archive,
};

fn temp_dir(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "serapis-phone-setup-{name}-{}-{id}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn scrcpy_release_constants_are_pinned_and_well_formed() {
    assert_eq!(
        SCRCPY_WIN64_URL,
        "https://github.com/Genymobile/scrcpy/releases/download/v5.1/scrcpy-win64-v5.1.zip"
    );
    assert_eq!(
        SCRCPY_WIN64_SHA256,
        "c605b06a5875f54dcceecc499dcee0eca0e3102ecfacf738660c12dbcbdc78d4"
    );
    assert_eq!(SCRCPY_WIN64_SHA256.len(), 64);
    assert!(
        SCRCPY_WIN64_SHA256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    );
    assert!(SCRCPY_WIN64_URL.starts_with("https://"));
    assert!(SCRCPY_WIN64_URL.ends_with("/v5.1/scrcpy-win64-v5.1.zip"));
}

#[test]
fn progress_percent_handles_zero_total_and_clamps_at_one_hundred() {
    assert_eq!(progress_percent(0, 0), 0);
    assert_eq!(progress_percent(50, 0), 0);
    assert_eq!(progress_percent(0, 100), 0);
    assert_eq!(progress_percent(50, 100), 50);
    assert_eq!(progress_percent(100, 100), 100);
    assert_eq!(progress_percent(150, 100), 100);
    assert_eq!(progress_percent(u64::MAX, u64::MAX), 100);
}

#[test]
fn downloaded_archive_verification_accepts_matching_digest() {
    let dir = temp_dir("verify-ok");
    let file = dir.join("scrcpy.zip");
    std::fs::write(&file, b"hello").unwrap();
    let good_sha = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    verify_downloaded_archive(&file, good_sha).unwrap();
    assert!(file.is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn downloaded_archive_verification_removes_temp_file_on_mismatch() {
    let dir = temp_dir("verify-bad");
    let file = dir.join("scrcpy.zip");
    std::fs::write(&file, b"hello").unwrap();
    let error = verify_downloaded_archive(&file, &"b".repeat(64)).unwrap_err();
    assert!(error.contains("SHA-256"), "{error}");
    assert!(!file.exists(), "mismatched temp archive must be removed");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn delete_phone_tools_removes_the_managed_folder_and_leaves_data_alone() {
    let data = temp_dir("delete-managed");
    let managed = data.join("tools").join("scrcpy");
    std::fs::create_dir_all(&managed).unwrap();
    std::fs::write(managed.join("adb.exe"), b"adb").unwrap();
    std::fs::write(managed.join("scrcpy.exe"), b"scrcpy").unwrap();
    let downloads = data.join("tools").join(".downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    std::fs::write(downloads.join("scrcpy.zip"), b"zip").unwrap();
    let keep = data.join("keep.txt");
    std::fs::write(&keep, b"keep").unwrap();

    delete_phone_tools(&data, Some(&managed)).unwrap();

    assert!(
        !data.join("tools").exists(),
        "managed tools must be removed"
    );
    assert!(keep.is_file(), "files outside the tools root must survive");
    assert!(data.is_dir(), "the data directory itself must survive");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn delete_phone_tools_clears_a_configured_folder_without_touching_siblings() {
    let data = temp_dir("delete-configured-data");
    let parent = temp_dir("delete-configured-root");
    let custom = parent.join("my-tools");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(custom.join("adb.exe"), b"adb").unwrap();
    std::fs::write(custom.join("scrcpy.exe"), b"scrcpy").unwrap();
    let sibling = parent.join("keep.txt");
    std::fs::write(&sibling, b"keep").unwrap();

    delete_phone_tools(&data, Some(&custom)).unwrap();

    assert!(!custom.exists(), "configured tools folder must be removed");
    assert!(sibling.is_file(), "sibling files must survive");
    assert!(data.is_dir(), "the data directory itself must survive");
    let _ = std::fs::remove_dir_all(&parent);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn delete_phone_tools_refuses_the_data_dir_and_its_ancestors() {
    let data = temp_dir("delete-guard");
    let marker = data.join("state.json");
    std::fs::write(&marker, b"state").unwrap();
    assert!(delete_phone_tools(&data, Some(&data)).is_err());
    assert!(
        marker.is_file(),
        "refused delete must not remove data files"
    );
    let parent = data.parent().unwrap();
    assert!(delete_phone_tools(&data, Some(parent)).is_err());
    assert!(
        marker.is_file(),
        "refused delete must not remove data files"
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn archive_entry_validator_accepts_clean_relative_entries() {
    for entry in [
        "scrcpy-win64-v5.1/scrcpy.exe",
        "scrcpy-win64-v5.1/adb.exe",
        "scrcpy-win64-v5.1/",
        "dir/sub/file.dll",
        "scrcpy.exe",
    ] {
        assert!(
            validate_archive_entry(entry).is_ok(),
            "{entry:?} should pass"
        );
    }
}

#[test]
fn archive_entry_validator_rejects_traversal_and_absolute_paths() {
    for entry in [
        "",
        "../escape",
        "scrcpy/../../escape",
        "/abs/path",
        "\\abs\\path",
        "C:\\abs",
        "C:/abs/path",
        "..\\escape",
        "scrcpy\\..\\..\\escape",
        "\\\\server\\share",
    ] {
        assert!(
            validate_archive_entry(entry).is_err(),
            "{entry:?} should be rejected"
        );
    }
    assert_eq!(
        validate_archive_entry("../escape"),
        Err(ArchivePathError::ParentTraversal)
    );
}
