use std::ffi::OsString;
use std::path::Path;

use serapis_shell::phone_tools::{
    MIN_ADB_VERSION, MIN_SCRCPY_VERSION, ToolKind, ToolStatus, parse_adb_version, parse_host_port,
    parse_scrcpy_version, probe_tool, resolve_tool_path, validate_pairing_code,
};

#[test]
fn adb_version_parser_handles_standard_and_newer_older_outputs() {
    let exact =
        "Android Debug Bridge version 1.0.41\nVersion 37.0.4-12345678\nInstalled as /usr/bin/adb\n";
    assert_eq!(parse_adb_version(exact), Some(MIN_ADB_VERSION));
    assert_eq!(
        parse_adb_version("Android Debug Bridge version 1.0.41\nVersion 37.0.5-1\n"),
        Some((37, 0, 5))
    );
    assert_eq!(
        parse_adb_version("Android Debug Bridge version 1.0.41\nVersion 35.0.2-12147458\n"),
        Some((35, 0, 2))
    );
    assert_eq!(
        parse_adb_version("Android Debug Bridge version 1.0.41\nVersion 37.0.4\n"),
        Some((37, 0, 4))
    );
    assert_eq!(parse_adb_version(""), None);
    assert_eq!(parse_adb_version("not adb output"), None);
    assert_eq!(
        parse_adb_version("Android Debug Bridge version 1.0.41\nVersion nope\n"),
        None
    );
}

#[test]
fn scrcpy_version_parser_handles_two_and_three_part_versions() {
    assert_eq!(
        parse_scrcpy_version("scrcpy 5.1\n"),
        Some(MIN_SCRCPY_VERSION)
    );
    assert_eq!(parse_scrcpy_version("scrcpy 5.1.0\n"), Some((5, 1, 0)));
    assert_eq!(
        parse_scrcpy_version("scrcpy 5.2.1 <https://github.com/Genymobile/scrcpy>\n"),
        Some((5, 2, 1))
    );
    assert_eq!(parse_scrcpy_version("scrcpy 5.2\n"), Some((5, 2, 0)));
    assert_eq!(parse_scrcpy_version("scrcpy 5.0.1\n"), Some((5, 0, 1)));
    assert_eq!(parse_scrcpy_version(""), None);
    assert_eq!(parse_scrcpy_version("scrcpy\n"), None);
    assert_eq!(parse_scrcpy_version("scrcpy x.y\n"), None);
    assert_eq!(parse_scrcpy_version("other 5.1\n"), None);
}

#[test]
fn host_port_validator_accepts_ipv4_ipv6_and_hostname() {
    assert_eq!(
        parse_host_port("192.168.1.5:5555").unwrap(),
        ("192.168.1.5".to_owned(), 5555)
    );
    assert_eq!(
        parse_host_port("[::1]:5555").unwrap(),
        ("::1".to_owned(), 5555)
    );
    assert_eq!(
        parse_host_port("phone.local:37000").unwrap(),
        ("phone.local".to_owned(), 37000)
    );
}

#[test]
fn host_port_validator_rejects_bad_inputs() {
    for bad in [
        "",
        "phone.local",
        ":5555",
        "phone.local:0",
        "phone.local:65536",
        "phone.local:999999",
        " phone.local:5555",
        "phone.local :5555",
        "phone.local:5555 ",
        "::1:5555",
        "[::1]",
        "[]:5555",
        "phone.local:abc",
        "phone.local:12 34",
        "-H:5555",
        "--help:5555",
        "foo/bar:5555",
        "[abc]:5555",
        "foo..bar:5555",
    ] {
        assert!(parse_host_port(bad).is_err(), "{bad:?} should be rejected");
    }
    assert_eq!(
        parse_host_port("localhost:5555").unwrap(),
        ("localhost".to_owned(), 5555)
    );
}

#[test]
fn pairing_code_requires_exactly_six_ascii_digits() {
    assert_eq!(validate_pairing_code("123456").unwrap(), "123456");
    assert_eq!(validate_pairing_code("000000").unwrap(), "000000");
    for bad in [
        "",
        "12345",
        "1234567",
        "12a456",
        "12 456",
        "123456 ",
        "\u{0661}\u{0662}\u{0663}\u{0664}\u{0665}\u{0666}",
        "１２３４５６",
    ] {
        assert!(
            validate_pairing_code(bad).is_err(),
            "{bad:?} should be rejected"
        );
    }
}

#[test]
fn status_labels_match_the_concise_contract() {
    let ready_adb = ToolStatus::Ready {
        path: Path::new("adb").to_path_buf(),
        version: MIN_ADB_VERSION,
    };
    let old_scrcpy = ToolStatus::TooOld {
        path: Path::new("scrcpy").to_path_buf(),
        version: (5, 0, 1),
        minimum: MIN_SCRCPY_VERSION,
    };
    let labels = [
        ready_adb.label(ToolKind::Adb),
        ToolStatus::Missing.label(ToolKind::Adb),
        old_scrcpy.label(ToolKind::Scrcpy),
        ToolStatus::Ready {
            path: Path::new("scrcpy").to_path_buf(),
            version: MIN_SCRCPY_VERSION,
        }
        .label(ToolKind::Scrcpy),
        ToolStatus::Failed.label(ToolKind::Adb),
    ];
    assert_eq!(
        labels,
        [
            "ADB ready",
            "ADB missing",
            "scrcpy outdated",
            "scrcpy ready",
            "Tool check failed"
        ]
    );
    assert_eq!(
        ToolStatus::TooOld {
            path: Path::new("adb").to_path_buf(),
            version: (35, 0, 2),
            minimum: MIN_ADB_VERSION,
        }
        .label(ToolKind::Adb),
        "ADB outdated"
    );
    assert_eq!(
        ToolStatus::Missing.label(ToolKind::Scrcpy),
        "scrcpy missing"
    );
    for label in labels {
        let words = label.split_whitespace().count();
        assert!((1..=4).contains(&words), "{label}: {words} words");
        assert!(!label.contains('\u{2014}'));
    }
}

#[test]
fn probing_an_explicit_missing_path_is_safe_and_missing() {
    assert_eq!(
        probe_tool(
            ToolKind::Adb,
            Some(Path::new("definitely-missing-serapis-adb"))
        ),
        ToolStatus::Missing
    );
}

#[test]
fn custom_directory_is_probed_before_path() {
    let root = std::env::temp_dir().join(format!("serapis-tool-priority-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let custom = root.join("custom");
    let on_path = root.join("path");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::create_dir_all(&on_path).unwrap();
    for dir in [&custom, &on_path] {
        for name in ["adb.exe", "adb"] {
            std::fs::write(dir.join(name), b"fixture").unwrap();
        }
    }
    let path_env = OsString::from(on_path.as_os_str());
    let resolved = resolve_tool_path(ToolKind::Adb, Some(&custom), Some(&path_env)).unwrap();
    assert_eq!(resolved.parent(), Some(custom.as_path()));

    let resolved_path_only = resolve_tool_path(ToolKind::Adb, None, Some(&path_env)).unwrap();
    assert_eq!(resolved_path_only.parent(), Some(on_path.as_path()));

    let missing_custom = root.join("missing");
    std::fs::create_dir_all(&missing_custom).unwrap();
    let fallback =
        resolve_tool_path(ToolKind::Adb, Some(&missing_custom), Some(&path_env)).unwrap();
    assert_eq!(fallback.parent(), Some(on_path.as_path()));
    let _ = std::fs::remove_dir_all(&root);
}
