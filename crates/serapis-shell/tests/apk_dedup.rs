use std::path::PathBuf;
use std::time::{Duration, Instant};

use serapis_shell::apk_dedup::ApkDedup;

#[test]
fn duplicate_within_ttl_is_rejected() {
    let mut dedup = ApkDedup::default();
    let path = PathBuf::from("samples/one.apk");
    let start = Instant::now();
    assert!(dedup.accept(&path, start));
    assert!(!dedup.accept(&path, start + Duration::from_secs(1)));
}

#[test]
fn same_path_after_ttl_is_accepted_again() {
    let mut dedup = ApkDedup::default();
    let path = PathBuf::from("samples/one.apk");
    let start = Instant::now();
    assert!(dedup.accept(&path, start));
    assert!(dedup.accept(&path, start + Duration::from_secs(6)));
}

#[test]
fn different_paths_are_both_accepted() {
    let mut dedup = ApkDedup::default();
    let start = Instant::now();
    assert!(dedup.accept(&PathBuf::from("samples/one.apk"), start));
    assert!(dedup.accept(&PathBuf::from("samples/two.apk"), start));
}

#[test]
fn pending_entry_is_rejected_even_after_ttl_until_released() {
    let mut dedup = ApkDedup::default();
    let path = PathBuf::from("samples/one.apk");
    let start = Instant::now();
    assert!(dedup.accept(&path, start));
    dedup.mark_pending(&path, start);
    assert!(!dedup.accept(&path, start + Duration::from_secs(6)));
    dedup.release(&path);
    assert!(dedup.accept(&path, start + Duration::from_secs(7)));
}

#[test]
fn retry_after_failed_install_is_accepted_immediately() {
    let mut dedup = ApkDedup::default();
    let path = PathBuf::from("samples/one.apk");
    let start = Instant::now();
    assert!(dedup.accept(&path, start));
    dedup.mark_pending(&path, start);
    assert!(!dedup.accept(&path, start + Duration::from_secs(1)));
    dedup.release(&path);
    assert!(dedup.accept(&path, start + Duration::from_secs(2)));
}

#[test]
fn an_abandoned_queue_entry_does_not_stay_pending_forever() {
    let mut dedup = ApkDedup::default();
    let path = PathBuf::from("samples/one.apk");
    let start = Instant::now();
    assert!(dedup.accept(&path, start));
    assert!(dedup.accept(&path, start + Duration::from_secs(6)));
}

#[test]
fn release_key_clears_entry_when_file_disappears() {
    let mut dedup = ApkDedup::default();
    let dir = std::env::temp_dir().join(format!("serapis-apk-dedup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("gone.apk");
    std::fs::write(&path, b"apk").unwrap();
    let start = Instant::now();
    let key = dedup.mark_pending_key(&path, start);
    assert!(!dedup.accept(&path, start + Duration::from_secs(1)));
    std::fs::remove_file(&path).unwrap();
    dedup.release_key(&key);
    assert!(dedup.accept(&path, start + Duration::from_secs(2)));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_lost_pending_install_expires_after_the_pending_bound() {
    let mut dedup = ApkDedup::default();
    let path = PathBuf::from("samples/one.apk");
    let start = Instant::now();
    dedup.mark_pending(&path, start);
    assert!(!dedup.accept(&path, start + Duration::from_secs(6)));
    assert!(dedup.accept(
        &path,
        start + serapis_shell::apk_dedup::APK_PENDING_MAX + Duration::from_secs(1)
    ));
}
