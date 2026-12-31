use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serapis_cli::diagnostics::{
    CollectOptions, Limits, collect_host_bundle_with, default_output_filename,
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "serapis-diagnostics-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_file(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

fn default_options() -> CollectOptions {
    CollectOptions {
        limits: Limits::default(),
        now: UNIX_EPOCH,
        home: Some(PathBuf::from(r"C:\Users\Example User")),
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

/// Minimal pure-Rust stored-ZIP reader for the test assertions.
fn parse_stored_zip(bytes: &[u8]) -> HashMap<String, Vec<u8>> {
    assert!(bytes.len() >= 22, "archive is too short");
    let eocd = bytes.len() - 22;
    assert_eq!(u32_at(bytes, eocd), 0x0605_4b50, "EOCD signature");
    assert_eq!(u16_at(bytes, eocd + 4), 0, "disk number");
    assert_eq!(u16_at(bytes, eocd + 6), 0, "central directory disk");
    let entries = usize::from(u16_at(bytes, eocd + 10));
    assert_eq!(usize::from(u16_at(bytes, eocd + 8)), entries);
    let cd_size = u32_at(bytes, eocd + 12) as usize;
    let cd_offset = u32_at(bytes, eocd + 16) as usize;
    assert_eq!(cd_offset + cd_size, eocd, "central directory size");

    let mut result = HashMap::new();
    let mut cursor = cd_offset;
    for _ in 0..entries {
        assert_eq!(u32_at(bytes, cursor), 0x0201_4b50, "central signature");
        assert_eq!(u16_at(bytes, cursor + 10), 0, "central method is stored");
        let crc = u32_at(bytes, cursor + 16);
        let stored = u32_at(bytes, cursor + 20) as usize;
        let uncompressed = u32_at(bytes, cursor + 24) as usize;
        assert_eq!(stored, uncompressed, "stored entry sizes");
        let name_len = usize::from(u16_at(bytes, cursor + 28));
        let extra_len = usize::from(u16_at(bytes, cursor + 30));
        let comment_len = usize::from(u16_at(bytes, cursor + 32));
        let local_offset = u32_at(bytes, cursor + 42) as usize;
        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        let name = std::str::from_utf8(&bytes[name_start..name_end])
            .unwrap()
            .to_owned();
        cursor = name_end + extra_len + comment_len;

        assert_eq!(u32_at(bytes, local_offset), 0x0403_4b50, "local signature");
        assert_eq!(u16_at(bytes, local_offset + 8), 0, "local method is stored");
        assert_eq!(u32_at(bytes, local_offset + 14), crc, "local CRC");
        assert_eq!(
            u32_at(bytes, local_offset + 18) as usize,
            stored,
            "local stored size"
        );
        assert_eq!(
            u32_at(bytes, local_offset + 22) as usize,
            uncompressed,
            "local uncompressed size"
        );
        let local_name_len = usize::from(u16_at(bytes, local_offset + 26));
        let local_extra_len = usize::from(u16_at(bytes, local_offset + 28));
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let data = &bytes[data_start..data_start + stored];
        assert_eq!(crc32(data), crc, "CRC-32 for {name}");
        result.insert(name, data.to_vec());
    }
    assert_eq!(cursor, eocd, "central directory consumed");
    result
}

#[test]
fn collection_writes_a_valid_stored_zip_with_summary() {
    let data = TempDir::new("valid-data");
    let out = TempDir::new("valid-out");
    write_file(data.path(), "crosvm.err.log", b"crosvm log\n");
    write_file(data.path(), "state.json", br#"{"state":"stopped"}"#);
    write_file(data.path(), "logs/extra.log", b"extra log\n");
    write_file(data.path(), "gpt.raw", b"guest disk bytes");
    let archive = out.path().join("diag.zip");

    let report = collect_host_bundle_with(data.path(), &archive, &default_options()).unwrap();
    let bytes = fs::read(&archive).unwrap();
    assert_eq!(report.archive_bytes, bytes.len() as u64);

    let entries = parse_stored_zip(&bytes);
    assert_eq!(entries["crosvm.err.log"], b"crosvm log\n");
    assert_eq!(entries["state.json"], br#"{"state":"stopped"}"#);
    assert_eq!(entries["logs/extra.log"], b"extra log\n");
    assert!(!entries.contains_key("gpt.raw"));
    assert!(!entries.contains_key("summary.txt.raw"));

    let summary = String::from_utf8(entries["summary.txt"].clone()).unwrap();
    assert!(
        summary.contains(concat!("serapis_version: ", env!("CARGO_PKG_VERSION"))),
        "{summary}"
    );
    assert!(
        summary.contains("generated_utc: 1970-01-01T00:00:00Z"),
        "{summary}"
    );
    assert!(summary.contains("max_file_bytes: 67108864"), "{summary}");
    assert!(summary.contains("max_files: 4096"), "{summary}");
    assert!(summary.contains("max_total_bytes: 134217728"), "{summary}");
    assert!(summary.contains("path: crosvm.err.log"), "{summary}");
    assert!(summary.contains("original_bytes: 11"), "{summary}");
    assert!(summary.contains("stored_bytes: 11"), "{summary}");
    assert!(summary.contains("truncated: false"), "{summary}");
    assert!(summary.contains("crosvm.err.log.1"), "{summary}");
    assert!(summary.contains("file not found"), "{summary}");
    assert!(summary.contains("gpt.raw"), "{summary}");
    assert!(summary.contains("deferred to a follow-up PR"), "{summary}");
}

#[test]
fn identical_inputs_produce_identical_archives() {
    let data = TempDir::new("deterministic-data");
    let out = TempDir::new("deterministic-out");
    write_file(data.path(), "crosvm.err.log", b"same bytes\n");
    write_file(data.path(), "state.json", br#"{"state":"stopped"}"#);
    let first = out.path().join("first.zip");
    let second = out.path().join("second.zip");

    collect_host_bundle_with(data.path(), &first, &default_options()).unwrap();
    collect_host_bundle_with(data.path(), &second, &default_options()).unwrap();

    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
}

#[test]
fn allow_list_skips_disks_keys_root_arbitrary_files_and_binary_blobs() {
    let data = TempDir::new("allow-list-data");
    let out = TempDir::new("allow-list-out");
    write_file(data.path(), "crosvm.err.log", b"allowed crosvm\n");
    write_file(data.path(), "supervisor.err.log", b"allowed supervisor\n");
    write_file(data.path(), "serial.log", b"allowed serial\n");
    write_file(data.path(), "hvc2.log", b"allowed logcat\n");
    write_file(data.path(), "random.log", b"root arbitrary log\n");
    write_file(data.path(), "notes.txt", b"root arbitrary text\n");
    write_file(data.path(), "gpt.raw", b"disk image\n");
    write_file(data.path(), "system.img", b"partition image\n");
    write_file(data.path(), "private.key", b"secret key\n");
    write_file(data.path(), "control.json", br#"{"port":1,"token":2}"#);
    write_file(data.path(), "logs/chatty.log", b"allowed subdir log\n");
    write_file(data.path(), "logs/nested/info.json", br#"{"ok":true}"#);
    write_file(data.path(), "logs/blob.bin", b"binary drop\n");
    write_file(data.path(), "logs/binary.log", b"bad\xff\xfebytes");
    write_file(data.path(), "other/ignored.log", b"not in safe subdir\n");
    let archive = out.path().join("diag.zip");

    let report = collect_host_bundle_with(data.path(), &archive, &default_options()).unwrap();
    let entries = parse_stored_zip(&fs::read(&archive).unwrap());

    for allowed in [
        "crosvm.err.log",
        "supervisor.err.log",
        "serial.log",
        "hvc2.log",
        "logs/chatty.log",
        "logs/nested/info.json",
    ] {
        assert!(entries.contains_key(allowed), "missing {allowed}");
    }
    for skipped in [
        "random.log",
        "notes.txt",
        "gpt.raw",
        "system.img",
        "private.key",
        "control.json",
        "logs/blob.bin",
        "logs/binary.log",
        "other/ignored.log",
    ] {
        assert!(!entries.contains_key(skipped), "unexpected {skipped}");
    }

    let summary = String::from_utf8(entries["summary.txt"].clone()).unwrap();
    assert!(summary.contains("path: gpt.raw"), "{summary}");
    assert!(summary.contains("path: private.key"), "{summary}");
    assert!(summary.contains("path: control.json"), "{summary}");
    assert!(summary.contains("path: logs/binary.log"), "{summary}");
    assert!(summary.contains("binary or non-UTF-8"), "{summary}");
    assert!(report.skipped.iter().any(|item| item.path == "gpt.raw"));
}

#[test]
fn shell_log_and_its_rotated_archive_are_collected() {
    let data = TempDir::new("shell-log-data");
    let out = TempDir::new("shell-log-out");
    write_file(data.path(), "shell.log", b"shell event\n");
    write_file(data.path(), "shell.log.1", b"older shell event\n");
    let archive = out.path().join("diag.zip");

    let report = collect_host_bundle_with(data.path(), &archive, &default_options()).unwrap();
    let entries = parse_stored_zip(&fs::read(&archive).unwrap());

    assert_eq!(entries["shell.log"], b"shell event\n");
    assert_eq!(entries["shell.log.1"], b"older shell event\n");
    assert!(
        report
            .collected
            .iter()
            .any(|entry| entry.path == "shell.log"),
        "the launcher shell log belongs in the bundle"
    );
}

#[test]
fn collections_still_succeeds_when_the_data_directory_is_absent() {
    let out = TempDir::new("missing-data-out");
    let missing = out.path().join("does-not-exist");
    let archive = out.path().join("diag.zip");

    let report = collect_host_bundle_with(&missing, &archive, &default_options()).unwrap();
    let entries = parse_stored_zip(&fs::read(&archive).unwrap());

    assert!(report.collected.is_empty());
    assert!(entries.contains_key("summary.txt"));
    let summary = String::from_utf8(entries["summary.txt"].clone()).unwrap();
    assert!(summary.contains("data directory not found"), "{summary}");
    assert!(summary.contains("deferred to a follow-up PR"), "{summary}");
}

#[test]
fn per_file_and_total_caps_truncate_cleanly_and_are_marked() {
    let data = TempDir::new("caps-data");
    let out = TempDir::new("caps-out");
    write_file(data.path(), "crosvm.err.log", b"0123456789ABCDEF");
    write_file(data.path(), "supervisor.err.log", b"abcdefghij");
    let archive = out.path().join("diag.zip");
    let options = CollectOptions {
        limits: Limits {
            max_file_bytes: 10,
            max_files: 10,
            max_total_bytes: 14,
        },
        now: UNIX_EPOCH,
        home: None,
    };

    let report = collect_host_bundle_with(data.path(), &archive, &options).unwrap();
    let entries = parse_stored_zip(&fs::read(&archive).unwrap());

    assert_eq!(entries["crosvm.err.log"], b"0123456789");
    assert_eq!(entries["supervisor.err.log"], b"abcd");
    assert_eq!(report.stored_bytes, 14);
    let summary = String::from_utf8(entries["summary.txt"].clone()).unwrap();
    assert!(summary.contains("original_bytes: 16"), "{summary}");
    assert!(summary.contains("stored_bytes: 10"), "{summary}");
    assert!(summary.contains("original_bytes: 10"), "{summary}");
    assert!(summary.contains("stored_bytes: 4"), "{summary}");
    assert!(summary.contains("truncated: true"), "{summary}");

    let crosvm = report
        .collected
        .iter()
        .find(|entry| entry.path == "crosvm.err.log")
        .unwrap();
    assert_eq!(
        (crosvm.original_bytes, crosvm.stored_bytes, crosvm.truncated),
        (16, 10, true)
    );
}

#[test]
fn file_count_cap_skips_the_remaining_candidates_with_a_reason() {
    let data = TempDir::new("count-cap-data");
    let out = TempDir::new("count-cap-out");
    write_file(data.path(), "crosvm.err.log", b"first\n");
    write_file(data.path(), "supervisor.err.log", b"second\n");
    let archive = out.path().join("diag.zip");
    let options = CollectOptions {
        limits: Limits {
            max_file_bytes: 1024,
            max_files: 1,
            max_total_bytes: 1024,
        },
        now: UNIX_EPOCH,
        home: None,
    };

    let report = collect_host_bundle_with(data.path(), &archive, &options).unwrap();
    let entries = parse_stored_zip(&fs::read(&archive).unwrap());

    assert!(entries.contains_key("crosvm.err.log"));
    assert!(!entries.contains_key("supervisor.err.log"));
    assert!(
        report
            .skipped
            .iter()
            .any(|item| item.path == "supervisor.err.log" && item.reason.contains("file cap"))
    );
    let summary = String::from_utf8(entries["summary.txt"].clone()).unwrap();
    assert!(summary.contains("file cap reached"), "{summary}");
}

#[test]
fn user_home_and_data_dir_prefixes_are_redacted_in_text_logs() {
    let data = TempDir::new("redact-data");
    let out = TempDir::new("redact-out");
    let home = if cfg!(windows) {
        PathBuf::from(r"C:\Users\Alice Example")
    } else {
        PathBuf::from("/home/alice/Alice Example")
    };
    let data_text = data.path().display().to_string();
    let forward = data_text.replace('\\', "/");
    let escaped = data_text.replace('\\', "\\\\");
    let log = format!(
        "home={}\ndata={data_text}\nforward={forward}\nescaped={escaped}\n",
        home.display()
    );
    write_file(data.path(), "crosvm.err.log", log.as_bytes());
    let archive = out.path().join("diag.zip");
    let options = CollectOptions {
        limits: Limits::default(),
        now: UNIX_EPOCH,
        home: Some(home.clone()),
    };

    collect_host_bundle_with(data.path(), &archive, &options).unwrap();
    let entries = parse_stored_zip(&fs::read(&archive).unwrap());
    let stored = String::from_utf8(entries["crosvm.err.log"].clone()).unwrap();

    assert!(!stored.contains(&home.display().to_string()), "{stored}");
    assert!(!stored.contains(&data_text), "{stored}");
    assert!(!stored.contains(&forward), "{stored}");
    assert!(!stored.contains(&escaped), "{stored}");
    assert!(stored.contains("home=<user-home>"), "{stored}");
    assert!(stored.contains("data=<data-dir>"), "{stored}");
    assert!(stored.contains("forward=<data-dir>"), "{stored}");
    assert!(stored.contains("escaped=<data-dir>"), "{stored}");

    if cfg!(windows) {
        let upper = format!(
            "HOME={}\nDATA={}\n",
            home.display().to_string().to_uppercase(),
            data_text.to_uppercase()
        );
        write_file(data.path(), "crosvm.err.log", upper.as_bytes());
        collect_host_bundle_with(data.path(), &archive, &options).unwrap();
        let entries = parse_stored_zip(&fs::read(&archive).unwrap());
        let stored = String::from_utf8(entries["crosvm.err.log"].clone()).unwrap();
        assert!(stored.contains("HOME=<user-home>"), "{stored}");
        assert!(stored.contains("DATA=<data-dir>"), "{stored}");
    }
}

#[test]
fn failed_target_rename_removes_the_partial_temp_file() {
    let data = TempDir::new("atomic-data");
    let out = TempDir::new("atomic-out");
    write_file(data.path(), "crosvm.err.log", b"important\n");
    let target = out.path().join("diag.zip");
    fs::create_dir(&target).unwrap();

    let error = collect_host_bundle_with(data.path(), &target, &default_options()).unwrap_err();
    assert!(!error.to_string().is_empty());

    let leftovers: Vec<String> = fs::read_dir(out.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("diag.zip") && name.contains("tmp"))
        .collect();
    assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
    assert!(target.is_dir(), "the existing target must stay untouched");
}

#[test]
fn default_output_filename_is_timestamped_in_utc() {
    let time = UNIX_EPOCH + Duration::from_secs(1_797_744_000);
    let name = default_output_filename(time);
    assert!(name.starts_with("serapis-diag-"), "{name}");
    let stem = name.strip_suffix(".zip").unwrap();
    assert!(stem.ends_with('Z'), "{name}");
}

#[test]
fn cli_logs_collect_writes_a_bundle_without_a_supervisor() {
    let data = TempDir::new("cli-data");
    let out = TempDir::new("cli-out");
    write_file(data.path(), "crosvm.err.log", b"cli log\n");
    write_file(data.path(), "state.json", br#"{"state":"stopped"}"#);
    write_file(data.path(), "gpt.raw", b"disk");
    let archive = out.path().join("diag.zip");

    let output = Command::new(env!("CARGO_BIN_EXE_serapis"))
        .args(["logs", "collect", "--data-dir"])
        .arg(data.path())
        .arg("--output")
        .arg(&archive)
        .arg("--json")
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["output"], archive.display().to_string());
    assert!(json["files"].as_u64().unwrap() >= 1);
    let entries = parse_stored_zip(&fs::read(&archive).unwrap());
    assert!(entries.contains_key("summary.txt"));
    assert_eq!(entries["crosvm.err.log"], b"cli log\n");
    assert!(!entries.contains_key("gpt.raw"));
}

#[test]
fn cli_logs_collect_defaults_to_a_timestamped_file_in_the_current_directory() {
    let data = TempDir::new("cli-default-data");
    let out = TempDir::new("cli-default-out");
    write_file(data.path(), "crosvm.err.log", b"default output\n");

    let output = Command::new(env!("CARGO_BIN_EXE_serapis"))
        .current_dir(out.path())
        .args(["logs", "collect", "--data-dir"])
        .arg(data.path())
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let archives: Vec<PathBuf> = fs::read_dir(out.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("serapis-diag-") && name.ends_with(".zip"))
        })
        .collect();
    assert_eq!(archives.len(), 1, "archives: {archives:?}");
    let entries = parse_stored_zip(&fs::read(&archives[0]).unwrap());
    assert!(entries.contains_key("summary.txt"));
    assert!(entries.contains_key("crosvm.err.log"));
}
