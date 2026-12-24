use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serapis_provision::channel_v2::{
    ChannelV2Manifest, DEFAULT_CHANNEL_V2_MANIFEST_URL, DownloadError, DownloadProgress,
    ManifestError, ResumePlan, download_resumable_with_progress, existing_part_len, plan_resume,
    progress_percent, range_header, validate_size, verify_file, verify_sha256,
};

fn temp_dir(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "serapis-channel-v2-{name}-{}-{id}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn valid_json() -> String {
    serde_json::json!({
        "schema_version": 2,
        "provenance": { "origin": "self-built-aosp" },
        "url": "https://example.invalid/serapis/image.zip",
        "sha256": "a".repeat(64),
        "size": 1234
    })
    .to_string()
}

#[test]
fn default_channel_v2_manifest_url_is_a_stable_https_endpoint() {
    assert!(DEFAULT_CHANNEL_V2_MANIFEST_URL.starts_with("https://"));
    assert!(!DEFAULT_CHANNEL_V2_MANIFEST_URL.contains("pub-test"));
    assert!(DEFAULT_CHANNEL_V2_MANIFEST_URL.ends_with("/serapis/channel-v2.json"));
    assert!(!DEFAULT_CHANNEL_V2_MANIFEST_URL.contains(char::is_whitespace));
}

#[test]
fn valid_self_built_aosp_manifest_is_accepted() {
    let manifest = ChannelV2Manifest::from_json(&valid_json()).unwrap();
    assert_eq!(manifest.schema_version, 2);
    assert_eq!(manifest.origin, "self-built-aosp");
    assert_eq!(manifest.url, "https://example.invalid/serapis/image.zip");
    assert_eq!(manifest.sha256, "a".repeat(64));
    assert_eq!(manifest.size, 1234);
}

#[test]
fn wrong_schema_version_is_rejected() {
    let json = valid_json().replace("\"schema_version\":2", "\"schema_version\":1");
    assert!(matches!(
        ChannelV2Manifest::from_json(&json),
        Err(ManifestError::SchemaVersion(1))
    ));
}

#[test]
fn missing_provenance_is_rejected() {
    let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
    value.as_object_mut().unwrap().remove("provenance");
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::MissingProvenance)
    ));
}

#[test]
fn missing_origin_is_rejected() {
    let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
    value["provenance"] = serde_json::json!({});
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::MissingOrigin)
    ));
}

#[test]
fn untrusted_origin_is_rejected() {
    let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
    value["provenance"]["origin"] = serde_json::json!("aosp-ci-development-only");
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::UntrustedOrigin(origin)) if origin == "aosp-ci-development-only"
    ));
}

#[test]
fn non_https_url_is_rejected() {
    let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
    value["url"] = serde_json::json!("http://example.invalid/image.zip");
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::NotHttps(url)) if url == "http://example.invalid/image.zip"
    ));
}

#[test]
fn bad_sha256_is_rejected() {
    for bad in ["abc", &"g".repeat(64)] {
        let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
        value["sha256"] = serde_json::json!(bad);
        assert!(matches!(
            ChannelV2Manifest::from_json(&value.to_string()),
            Err(ManifestError::InvalidSha256)
        ));
    }
}

#[test]
fn zero_size_is_rejected() {
    let mut value: serde_json::Value = serde_json::from_str(&valid_json()).unwrap();
    value["size"] = serde_json::json!(0);
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::ZeroSize)
    ));
}

#[test]
fn range_header_and_resume_plan_cover_206_and_200() {
    assert_eq!(range_header(0), None);
    assert_eq!(range_header(64), Some("bytes=64-".to_owned()));
    assert_eq!(plan_resume(64, 206).unwrap(), ResumePlan::Append(64));
    assert_eq!(plan_resume(64, 200).unwrap(), ResumePlan::Restart);
    assert_eq!(plan_resume(0, 200).unwrap(), ResumePlan::Restart);
    assert_eq!(plan_resume(0, 206).unwrap(), ResumePlan::Restart);
    assert!(matches!(
        plan_resume(64, 404),
        Err(DownloadError::HttpStatus(404))
    ));
}

#[test]
fn existing_part_offset_is_zero_when_absent_and_file_len_when_present() {
    let dir = temp_dir("offset");
    let part = dir.join("image.zip.part");
    assert_eq!(existing_part_len(&part).unwrap(), 0);
    std::fs::write(&part, [0_u8; 42]).unwrap();
    assert_eq!(existing_part_len(&part).unwrap(), 42);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn final_size_and_digest_are_verified_before_acceptance() {
    let dir = temp_dir("verify");
    let file = dir.join("image.zip");
    std::fs::write(&file, b"hello").unwrap();
    let good_sha = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    assert!(validate_size(5, 5).is_ok());
    assert!(matches!(
        validate_size(5, 4),
        Err(DownloadError::SizeMismatch {
            expected: 5,
            actual: 4
        })
    ));
    assert!(verify_file(&file, 5, good_sha).is_ok());
    assert!(verify_file(&file, 6, good_sha).is_err());
    assert!(verify_sha256(&file, good_sha).is_ok());
    assert!(matches!(
        verify_sha256(&file, &"b".repeat(64)),
        Err(DownloadError::DigestMismatch)
    ));
    assert!(matches!(
        verify_file(&file, 6, good_sha),
        Err(DownloadError::SizeMismatch {
            expected: 6,
            actual: 5
        })
    ));
    assert!(matches!(
        verify_file(&file, 5, &"b".repeat(64)),
        Err(DownloadError::DigestMismatch)
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn channel_download_progress_helpers_are_safe() {
    assert_eq!(progress_percent(0, 0), 0);
    assert_eq!(progress_percent(25, 100), 25);
    assert_eq!(progress_percent(200, 100), 100);
    let progress = DownloadProgress {
        downloaded_bytes: 64,
        total_bytes: 128,
    };
    assert_eq!(progress.percent(), 50);
    assert_eq!(DownloadError::Cancelled.to_string(), "download cancelled");
}

#[test]
fn cancelled_download_stops_before_transport_and_preserves_part() {
    let dir = temp_dir("cancel");
    let target = dir.join("image.zip");
    let part = dir.join("image.zip.part");
    std::fs::write(&part, [1_u8; 10]).unwrap();
    let manifest = ChannelV2Manifest {
        schema_version: 2,
        origin: "self-built-aosp".to_owned(),
        url: "https://example.invalid/image.zip".to_owned(),
        sha256: "a".repeat(64),
        size: 100,
    };
    let mut reported = None;
    let result = download_resumable_with_progress(
        &manifest,
        &target,
        |progress| reported = Some(progress),
        || true,
    );
    assert!(matches!(result, Err(DownloadError::Cancelled)));
    assert_eq!(
        reported,
        Some(DownloadProgress {
            downloaded_bytes: 10,
            total_bytes: 100
        })
    );
    assert_eq!(std::fs::read(&part).unwrap(), vec![1_u8; 10]);
    assert!(!target.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
