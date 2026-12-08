use std::path::PathBuf;

use serapis_provision::channel::{Channel, Entry};
use serapis_provision::verify_to;

fn entry(datetime: i64, id: &str) -> Entry {
    Entry {
        datetime,
        id: id.to_owned(),
        url: format!("https://example.invalid/{id}.zip"),
        size: 10,
    }
}

#[test]
fn the_newest_entry_wins_and_equal_datetime_means_no_download() {
    let channel = Channel::from_json(
        r#"{"response":[{"datetime":10,"id":"a","url":"https://x/a.zip","size":1}]}"#,
    )
    .unwrap();
    assert_eq!(channel.newest().map(|e| e.id.as_str()), Some("a"));

    let same = Channel {
        response: vec![entry(10, "a")],
    };
    assert!(!same.should_download(Some(&entry(10, "a"))));
    assert!(same.should_download(Some(&entry(9, "b"))));
    assert!(same.should_download(None));
}

#[test]
fn a_non_https_url_is_rejected() {
    let json = r#"{"response":[{"datetime":1,"id":"a","url":"http://x/a.zip","size":1}]}"#;
    assert!(Channel::from_json(json).is_err());
}

#[test]
fn a_utf8_bom_is_accepted() {
    let json = "\u{feff}{\"response\":[{\"datetime\":1,\"id\":\"a\",\"url\":\"https://x/a.zip\",\"size\":1}]}";
    let channel = Channel::from_json(json).unwrap();
    assert_eq!(channel.newest().map(|e| e.id.as_str()), Some("a"));
}

#[test]
fn a_corrupt_download_is_deleted_not_kept() {
    let target = temp_target("corrupt");
    let result = verify_to(&b"hello"[..], &target, 5, "deadbeef");

    assert!(result.is_err());
    assert!(
        !target.exists(),
        "a file that fails verification must be deleted"
    );
}

#[test]
fn a_truncated_download_is_deleted() {
    let target = temp_target("truncated");
    let result = verify_to(&b"hell"[..], &target, 5, "deadbeef");

    assert!(result.is_err());
    assert!(!target.exists());
}

#[test]
fn a_valid_download_is_kept() {
    // SHA-256 of "hello".
    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let target = temp_target("valid");

    verify_to(&b"hello"[..], &target, 5, HELLO_SHA256).unwrap();

    assert_eq!(std::fs::read(&target).unwrap(), b"hello");
    std::fs::remove_file(target).ok();
}

#[test]
fn a_failed_verification_keeps_an_existing_image() {
    let target = temp_target("existing");
    std::fs::write(&target, b"old").unwrap();

    let result = verify_to(&b"hello"[..], &target, 5, "deadbeef");

    assert!(result.is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"old");
    std::fs::remove_file(target).ok();
}

#[test]
fn a_valid_download_replaces_an_existing_image() {
    const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let target = temp_target("replace");
    std::fs::write(&target, b"an older and longer image").unwrap();

    verify_to(&b"hello"[..], &target, 5, HELLO_SHA256).unwrap();

    assert_eq!(std::fs::read(&target).unwrap(), b"hello");
    std::fs::remove_file(target).ok();
}

fn temp_target(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("serapis-provision-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create the fixture directory");
    dir.join(format!("{name}.zip"))
}
