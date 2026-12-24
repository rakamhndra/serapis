use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serapis_provision::channel_v2::{
    ALLOWED_ORIGINS, ChannelV2Manifest, DEFAULT_CHANNEL_V2_MANIFEST_URL, DownloadError,
    DownloadProgress, MIRROR_ORIGIN, ManifestError, REQUIRED_ORIGIN, ResumePlan,
    download_resumable_with_progress, existing_part_len, plan_resume, progress_percent,
    range_header, validate_size, verify_file, verify_sha256,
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

fn valid_mirror_json() -> String {
    serde_json::json!({
        "schema_version": 2,
        "provenance": {
            "origin": "aosp-ci-mirror",
            "aosp_build_id": "16968706",
            "aosp_target": "aosp_x86_64-trunk_staging-userdebug",
            "ci_branch": "aosp-android-latest-release",
            "upstream_url": "https://ci.android.com/builds/submitted/16968706/aosp_x86_64-trunk_staging-userdebug/latest/super.img",
            "kernel_source": "https://android.googlesource.com/kernel/common/+/refs/tags/android16-6.12-2026-11"
        },
        "url": "https://github.com/rakamhndra/serapis-images/releases/download/aosp-16968706/aosp_cf_x86_64_only_phone-img-16968706.zip",
        "sha256": "b".repeat(64),
        "size": 1234
    })
    .to_string()
}

#[test]
fn default_channel_v2_manifest_url_is_a_stable_https_endpoint() {
    assert_eq!(
        DEFAULT_CHANNEL_V2_MANIFEST_URL,
        "https://github.com/rakamhndra/serapis-images/releases/latest/download/channel-v2.json"
    );
    assert!(DEFAULT_CHANNEL_V2_MANIFEST_URL.starts_with("https://"));
    assert!(!DEFAULT_CHANNEL_V2_MANIFEST_URL.contains("pub-test"));
    assert!(DEFAULT_CHANNEL_V2_MANIFEST_URL.ends_with("/channel-v2.json"));
    assert!(!DEFAULT_CHANNEL_V2_MANIFEST_URL.contains(char::is_whitespace));
}

#[test]
fn allowed_origins_cover_self_built_and_aosp_ci_mirror() {
    assert_eq!(REQUIRED_ORIGIN, "self-built-aosp");
    assert_eq!(MIRROR_ORIGIN, "aosp-ci-mirror");
    assert_eq!(ALLOWED_ORIGINS, &["self-built-aosp", "aosp-ci-mirror"]);
}

#[test]
fn valid_self_built_aosp_manifest_is_accepted() {
    let manifest = ChannelV2Manifest::from_json(&valid_json()).unwrap();
    assert_eq!(manifest.schema_version, 2);
    assert_eq!(manifest.origin, "self-built-aosp");
    assert_eq!(manifest.url, "https://example.invalid/serapis/image.zip");
    assert_eq!(manifest.sha256, "a".repeat(64));
    assert_eq!(manifest.size, 1234);
    assert!(manifest.aosp_build_id.is_none());
    assert!(manifest.aosp_target.is_none());
    assert!(manifest.upstream_url.is_none());
    assert!(manifest.kernel_source.is_none());
    assert!(manifest.ci_branch.is_none());
}

#[test]
fn valid_aosp_ci_mirror_manifest_is_accepted() {
    let manifest = ChannelV2Manifest::from_json(&valid_mirror_json()).unwrap();
    assert_eq!(manifest.origin, "aosp-ci-mirror");
    assert_eq!(manifest.aosp_build_id.as_deref(), Some("16968706"));
    assert_eq!(
        manifest.aosp_target.as_deref(),
        Some("aosp_x86_64-trunk_staging-userdebug")
    );
    assert_eq!(
        manifest.ci_branch.as_deref(),
        Some("aosp-android-latest-release")
    );
    assert!(manifest.upstream_url.is_some());
    assert!(manifest.kernel_source.is_some());
}

#[test]
fn aosp_ci_mirror_ci_branch_is_optional() {
    let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
    value["provenance"]
        .as_object_mut()
        .unwrap()
        .remove("ci_branch");
    let manifest = ChannelV2Manifest::from_json(&value.to_string()).unwrap();
    assert!(manifest.ci_branch.is_none());
}

#[test]
fn aosp_ci_mirror_requires_each_provenance_field() {
    for (field, expected) in [
        ("aosp_build_id", ManifestError::MissingAospBuildId),
        ("aosp_target", ManifestError::MissingAospTarget),
        ("upstream_url", ManifestError::MissingUpstreamUrl),
        ("kernel_source", ManifestError::MissingKernelSource),
    ] {
        let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
        value["provenance"].as_object_mut().unwrap().remove(field);
        assert_eq!(
            ChannelV2Manifest::from_json(&value.to_string()),
            Err(expected),
            "missing {field}"
        );
    }
}

#[test]
fn aosp_ci_mirror_rejects_invalid_provenance_values() {
    let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
    value["provenance"]["aosp_build_id"] = serde_json::json!("abc123");
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::InvalidAospBuildId(id)) if id == "abc123"
    ));

    let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
    value["provenance"]["aosp_build_id"] = serde_json::json!(16968706);
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::InvalidAospBuildId(_))
    ));

    let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
    value["provenance"]["aosp_target"] = serde_json::json!("   ");
    assert_eq!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::MissingAospTarget)
    );

    let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
    value["provenance"]["ci_branch"] = serde_json::json!("");
    assert_eq!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::InvalidCiBranch)
    );
}

#[test]
fn aosp_ci_mirror_rejects_insecure_provenance_urls() {
    let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
    value["provenance"]["upstream_url"] = serde_json::json!("http://ci.android.com/build.zip");
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::NotHttpsUpstreamUrl(url)) if url == "http://ci.android.com/build.zip"
    ));

    let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
    value["provenance"]["kernel_source"] =
        serde_json::json!("http://android.googlesource.com/kernel/common");
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::NotHttpsKernelSource(url))
            if url == "http://android.googlesource.com/kernel/common"
    ));

    let mut value: serde_json::Value = serde_json::from_str(&valid_mirror_json()).unwrap();
    value["provenance"]["upstream_url"] = serde_json::json!("https:///build.zip");
    assert!(matches!(
        ChannelV2Manifest::from_json(&value.to_string()),
        Err(ManifestError::NotHttpsUpstreamUrl(url)) if url == "https:///build.zip"
    ));
}

#[test]
fn manifest_and_download_unavailable_errors_are_classified() {
    assert!(ManifestError::ManifestForbidden.is_unavailable());
    assert!(ManifestError::ManifestNotFound.is_unavailable());
    assert!(!ManifestError::Fetch("timeout".to_owned()).is_unavailable());
    assert!(!ManifestError::UntrustedOrigin("other".to_owned()).is_unavailable());
    assert!(DownloadError::HttpStatus(403).is_unavailable());
    assert!(DownloadError::HttpStatus(404).is_unavailable());
    assert!(!DownloadError::HttpStatus(500).is_unavailable());
    assert!(!DownloadError::Cancelled.is_unavailable());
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
        aosp_build_id: None,
        aosp_target: None,
        upstream_url: None,
        kernel_source: None,
        ci_branch: None,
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
