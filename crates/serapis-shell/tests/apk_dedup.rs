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
    dedup.release(&path, start);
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
    dedup.release(&path, start + Duration::from_secs(6));
    assert!(!dedup.accept(&path, start + Duration::from_secs(7)));
    assert!(dedup.accept(&path, start + Duration::from_secs(12)));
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
