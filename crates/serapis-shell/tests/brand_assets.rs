#[path = "../../../tools/windows/build_target.rs"]
mod build_target;

#[test]
fn build_scripts_no_op_for_non_windows_targets() {
    assert!(!build_target::is_windows_target(Some("linux")));
    assert!(!build_target::is_windows_target(Some("macos")));
    assert!(!build_target::is_windows_target(None));
    assert!(build_target::is_windows_target(Some("windows")));
}

#[test]
fn numeric_version_packs_four_u16_fields() {
    assert_eq!(
        build_target::numeric_version("0.5.0-alpha"),
        Some(0x0000_0005_0000_0000)
    );
    assert_eq!(
        build_target::numeric_version("1.2.3"),
        Some(0x0001_0002_0003_0000)
    );
    assert_eq!(
        build_target::numeric_version("10.20.30.40"),
        Some(0x000A_0014_001E_0028)
    );
}

#[test]
fn numeric_version_rejects_malformed_versions() {
    assert_eq!(build_target::numeric_version("1.2"), None);
    assert_eq!(build_target::numeric_version("1.2.3.4.5"), None);
    assert_eq!(build_target::numeric_version("1.x.3"), None);
    assert_eq!(build_target::numeric_version("70000.1.1"), None);
}
