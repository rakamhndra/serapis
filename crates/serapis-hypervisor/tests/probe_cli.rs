//! The `serapis-m0 assess` CLI must not produce `pass` from a claim the log contents do
//! not support.
//!
//! A real event (M0 Task 8): `assess --log <failed sandbox log> --booted --screencap
//! --frames 1` printed `hypothesis: pass` even though that run never booted and never
//! created a window. The tool is used to decide a gate, so a claim the given file cannot
//! prove has to be rejected.

use std::process::Command;

const BOOTED_LOG: &str = "init: starting service 'zygote'
init: starting service 'surfaceflinger'
1
";

/// The log from a gfxstream run that failed in the sandbox: no boot marker at all.
const UNBOOTED_LOG: &str = "crosvm entering multiprocess mode\n\
[EglOsApi_egl.cpp(202)] EglOsGlLibrary: Could not open GL library libGLESv2.so\n\
ERROR crosvm] exiting with error 1: the architecture failed to build the vm\n";

fn assess(log: &str, extra: &[&str]) -> (i32, String) {
    let dir = std::env::temp_dir().join(format!("serapis-probe-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    // A unique file name per call: the tests run in parallel inside one process.
    let tag: u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let path = dir.join(format!(
        "crosvm-{tag}-{:?}.log",
        std::thread::current().id()
    ));
    std::fs::write(&path, log).expect("write log");

    let output = Command::new(env!("CARGO_BIN_EXE_serapis-m0"))
        .args(["assess", "--log"])
        .arg(&path)
        .args(extra)
        .output()
        .expect("run serapis-m0");

    // The same tests run in parallel; do not delete another test's file.
    let _ = std::fs::remove_file(&path);

    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    (output.status.code().unwrap_or(-1), text)
}

#[test]
fn a_boot_claim_against_a_log_without_boot_markers_is_rejected() {
    let (code, out) = assess(UNBOOTED_LOG, &["--booted", "--screencap", "--frames", "1"]);

    assert_ne!(
        code, 0,
        "a --booted claim without log evidence must fail: {out}"
    );
    assert!(
        !out.contains("pass"),
        "a pass verdict must not appear without evidence: {out}"
    );
    assert!(
        out.contains("boot_completed") || out.contains("SurfaceFlinger"),
        "the message must name the marker it looks for: {out}"
    );
}

#[test]
fn a_frame_count_is_rejected_without_a_screencap_claim() {
    let (code, out) = assess(BOOTED_LOG, &["--booted", "--frames", "1"]);

    assert_ne!(
        code, 0,
        "--frames without --screencap is meaningless: {out}"
    );
}

#[test]
fn a_fully_substantiated_run_still_passes() {
    let (code, out) = assess(BOOTED_LOG, &["--booted", "--screencap", "--frames", "1"]);

    assert_eq!(code, 0, "{out}");
    assert!(out.contains("hypothesis: pass"), "{out}");
}

#[test]
fn an_inferred_boot_without_a_zygote_trace_is_not_a_pass() {
    // Omitting `--booted` must not reach a pass from a SurfaceFlinger-only log: that is the same
    // false positive the `--booted` gate rejects.
    const SURFACEFLINGER_ONLY: &str = "init: starting service 'surfaceflinger'\n";

    let (code, out) = assess(SURFACEFLINGER_ONLY, &["--screencap", "--frames", "1"]);

    assert_ne!(code, 0, "a SurfaceFlinger-only log must not pass: {out}");
    assert!(!out.contains("hypothesis: pass"), "{out}");
}

#[test]
fn an_honest_non_pass_is_still_reported() {
    let (code, out) = assess(BOOTED_LOG, &["--booted", "--screencap", "--frames", "0"]);

    // Not a pass, so exit code 1, the same as before the fix. What is tested here is
    // that the hypothesis is still reported, not rejected as wrong input.
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("hypothesis: C-present"), "{out}");
}
