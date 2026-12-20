use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use serapis_hypervisor::{Backend, LaunchSpec};
use serapis_supervisor::process::{
    ExitReason, STDERR_TRUNCATION_MARKER, StderrDrain, command, spawn_and_wait,
    spawn_with_bounded_stderr,
};

#[cfg(windows)]
fn failing_shell() -> std::process::Command {
    let mut command = std::process::Command::new("cmd");
    command.args(["/C", "exit 3"]);
    command
}

#[cfg(not(windows))]
fn failing_shell() -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command.args(["-c", "exit 3"]);
    command
}

#[test]
fn a_non_zero_exit_is_reported_as_a_crash_with_its_code() {
    let reason = spawn_and_wait(failing_shell()).unwrap();
    assert_eq!(reason, ExitReason::Crashed(Some(3)));
}

#[test]
fn the_command_matches_the_launch_spec_argv() {
    let spec = LaunchSpec::headless_m0(Backend::Kvm, Path::new("/tmp/run"), 3072, "phone");
    let built = command(&spec, Path::new("/usr/bin/crosvm"));

    assert_eq!(
        built.get_program(),
        Path::new("/usr/bin/crosvm").as_os_str()
    );
    let args: Vec<String> = built
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args, spec.argv_display());
}

fn noisy_stderr_command(lines: u32) -> Command {
    #[cfg(windows)]
    {
        let mut command = Command::new("cmd");
        command.args([
            "/C",
            &format!(
                "for /L %i in (1,1,{lines}) do @echo 0123456789012345678901234567890123456789 1>&2"
            ),
        ]);
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            &format!(
                "i=0; while [ \"$i\" -lt {lines} ]; do echo 0123456789012345678901234567890123456789 >&2; i=$((i+1)); done"
            ),
        ]);
        command
    }
}

fn temp_log(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "serapis-supervisor-stderr-{}-{name}.log",
        std::process::id()
    ));
    let _ = fs::remove_file(&path);
    path
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> ExitStatus {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait().unwrap() {
            Some(status) => return status,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the noisy child blocked on stderr instead of being drained");
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn join_stderr(drain: Option<StderrDrain>) {
    if let Some(drain) = drain {
        drain.join();
    }
}

fn count_marker(bytes: &[u8]) -> usize {
    bytes
        .windows(STDERR_TRUNCATION_MARKER.len())
        .filter(|window| *window == STDERR_TRUNCATION_MARKER)
        .count()
}

#[test]
fn the_stderr_log_never_exceeds_the_cap() {
    let log = temp_log("cap");
    let cap = 4096;
    let (mut child, thread) =
        spawn_with_bounded_stderr(noisy_stderr_command(5000), &log, cap).unwrap();
    let status = wait_with_timeout(&mut child, Duration::from_secs(10));
    join_stderr(thread);

    assert!(status.success(), "noisy child exited with {status}");
    let bytes = fs::read(&log).unwrap();
    assert_eq!(bytes.len(), cap as usize);
    let _ = fs::remove_file(&log);
}

#[test]
fn the_truncation_marker_is_written_exactly_once() {
    let log = temp_log("marker");
    let cap = 4096;
    let (mut child, thread) =
        spawn_with_bounded_stderr(noisy_stderr_command(5000), &log, cap).unwrap();
    let status = wait_with_timeout(&mut child, Duration::from_secs(10));
    join_stderr(thread);

    assert!(status.success(), "noisy child exited with {status}");
    let bytes = fs::read(&log).unwrap();
    assert_eq!(count_marker(&bytes), 1);
    assert!(bytes.ends_with(STDERR_TRUNCATION_MARKER));
    let _ = fs::remove_file(&log);
}

fn rotated_path(path: &Path) -> PathBuf {
    let mut rotated = path.as_os_str().to_os_string();
    rotated.push(".1");
    PathBuf::from(rotated)
}

#[test]
fn a_tiny_cap_still_fits_the_whole_truncation_marker() {
    let log = temp_log("tiny-cap");
    let (mut child, thread) =
        spawn_with_bounded_stderr(noisy_stderr_command(5000), &log, 10).unwrap();
    let status = wait_with_timeout(&mut child, Duration::from_secs(10));
    join_stderr(thread);

    assert!(status.success(), "noisy child exited with {status}");
    let bytes = fs::read(&log).unwrap();
    assert_eq!(bytes, STDERR_TRUNCATION_MARKER);
    let _ = fs::remove_file(&log);
}

#[test]
fn a_previous_log_is_kept_as_one_backup() {
    let log = temp_log("rotate");
    fs::write(&log, b"previous run\n").unwrap();
    let (mut child, thread) =
        spawn_with_bounded_stderr(noisy_stderr_command(5000), &log, 4096).unwrap();
    let status = wait_with_timeout(&mut child, Duration::from_secs(10));
    join_stderr(thread);

    assert!(status.success(), "noisy child exited with {status}");
    let backup = rotated_path(&log);
    assert_eq!(fs::read(&backup).unwrap(), b"previous run\n");
    let _ = fs::remove_file(&log);
    let _ = fs::remove_file(&backup);
}

#[test]
fn a_log_open_failure_does_not_block_or_fail_the_child() {
    let log = temp_log("open-failure")
        .join("missing")
        .join("crosvm.err.log");
    let (mut child, thread) =
        spawn_with_bounded_stderr(noisy_stderr_command(5000), &log, 4096).unwrap();
    let status = wait_with_timeout(&mut child, Duration::from_secs(10));
    join_stderr(thread);

    assert!(status.success(), "noisy child exited with {status}");
    assert!(!log.exists());
}

#[test]
fn stderr_keeps_draining_after_the_cap_is_hit() {
    let log = temp_log("drain");
    let cap = 4096;
    let (mut child, thread) =
        spawn_with_bounded_stderr(noisy_stderr_command(5000), &log, cap).unwrap();
    let status = wait_with_timeout(&mut child, Duration::from_secs(10));
    join_stderr(thread);

    assert!(status.success(), "noisy child exited with {status}");
    let bytes = fs::read(&log).unwrap();
    assert!(bytes.len() <= cap as usize);
    let _ = fs::remove_file(&log);
}
