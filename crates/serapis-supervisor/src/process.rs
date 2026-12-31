use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use serapis_hypervisor::LaunchSpec;

/// The default cap for `<data-dir>/crosvm.err.log`: 8 MiB.
pub const DEFAULT_STDERR_LOG_CAP: u64 = 8 * 1024 * 1024;

/// Written once when the stderr log reaches the cap; further output is discarded.
pub const STDERR_TRUNCATION_MARKER: &[u8] =
    b"\n[serapis-supervisor: crosvm stderr truncated; further output discarded]\n";

/// A running or finished crosvm stderr drain thread and its stop flag.
#[derive(Debug)]
pub struct StderrDrain {
    stop: Arc<AtomicBool>,
    done: tokio::sync::oneshot::Receiver<()>,
    thread: JoinHandle<()>,
}

impl StderrDrain {
    /// Waits up to `timeout` for stderr EOF, then detaches and asks the thread to stop.
    pub async fn wait_for_exit(mut self, timeout: std::time::Duration) -> bool {
        if tokio::time::timeout(timeout, &mut self.done).await.is_ok() {
            let _ = self.thread.join();
            true
        } else {
            self.stop.store(true, Ordering::Relaxed);
            false
        }
    }

    /// Waits for the drain thread to finish on stderr EOF.
    pub fn join(self) {
        let _ = self.thread.join();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExitReason {
    /// The guest asked to stop, or the supervisor did.
    Clean,
    /// crosvm exited without being asked. The exit code is kept for the diagnostic bundle.
    Crashed(Option<i32>),
    /// Killed by a signal (Unix).
    Signalled,
}

#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    #[error("failed to run crosvm: {0}")]
    Io(#[from] std::io::Error),
}

/// Runs the process to completion. The real supervisor uses the async version; this
/// function is the core that the tests and diagnostic tools use.
pub fn spawn_and_wait(mut command: Command) -> Result<ExitReason, SpawnError> {
    let status = command.status()?;
    Ok(classify(status))
}

pub fn classify(status: ExitStatus) -> ExitReason {
    if status.success() {
        return ExitReason::Clean;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if status.signal().is_some() {
            return ExitReason::Signalled;
        }
    }
    ExitReason::Crashed(status.code())
}

/// The crosvm command for a launch spec, built but not run.
pub fn command(spec: &LaunchSpec, crosvm: &Path) -> Command {
    let mut command = Command::new(crosvm);
    command.args(spec.argv());
    hide_console(&mut command);
    command
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command) {}

/// Spawns a command with stderr piped into a bounded log file.
///
/// The reader thread drains stderr after the cap is reached so the child cannot block on a full
/// pipe. Log open, write and read failures are reported on the supervisor stderr and never stop
/// supervision. Caps below the truncation marker length are raised to fit the marker.
pub fn spawn_with_bounded_stderr(
    mut command: Command,
    log_path: &Path,
    cap: u64,
) -> io::Result<(Child, Option<StderrDrain>)> {
    command.stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let log_path = log_path.to_path_buf();
    let reader = match child.stderr.take() {
        Some(reader) => Arc::new(Mutex::new(Some(reader))),
        None => return Ok((child, None)),
    };
    let thread_reader = Arc::clone(&reader);
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let (done_tx, done_rx) = tokio::sync::oneshot::channel();
    let thread = match thread::Builder::new()
        .name("crosvm-stderr".to_owned())
        .spawn(move || {
            let reader = thread_reader.lock().ok().and_then(|mut slot| slot.take());
            if let Some(reader) = reader {
                drain_stderr(reader, &log_path, cap, &thread_stop);
            }
            let _ = done_tx.send(());
        }) {
        Ok(thread) => Some(StderrDrain {
            stop,
            done: done_rx,
            thread,
        }),
        Err(error) => {
            log_error(format_args!(
                "serapis-supervisor: cannot start the crosvm stderr drain thread: {error}"
            ));
            // Keep the read end open rather than dropping it, which would break crosvm's next
            // stderr write and could kill the guest. Note: the pipe is never drained from here,
            // so crosvm can block once the pipe buffer fills.
            if let Ok(mut slot) = reader.lock()
                && let Some(reader) = slot.take()
            {
                std::mem::forget(reader);
            }
            None
        }
    };
    Ok((child, thread))
}

fn drain_stderr(mut reader: impl Read, log_path: &Path, cap: u64, stop: &AtomicBool) {
    let mut log = match BoundedLog::create(log_path, cap) {
        Ok(log) => Some(log),
        Err(error) => {
            log_error(format_args!(
                "serapis-supervisor: cannot open crosvm stderr log {}: {error}",
                log_path.display()
            ));
            None
        }
    };
    let mut buffer = [0u8; 16 * 1024];
    let mut write_failure_reported = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            // Do not close the read end while crosvm may still be alive.
            std::mem::forget(reader);
            break;
        }
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if let Some(active) = log.as_mut()
                    && let Err(error) = active.write(&buffer[..read])
                    && !write_failure_reported
                {
                    write_failure_reported = true;
                    log_error(format_args!(
                        "serapis-supervisor: cannot write crosvm stderr log {}: {error}",
                        log_path.display()
                    ));
                }
                if stop.load(Ordering::Relaxed) {
                    std::mem::forget(reader);
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                log_error(format_args!(
                    "serapis-supervisor: cannot read crosvm stderr: {error}"
                ));
                // Do not close the read end: crosvm's next stderr write would fail with EPIPE.
                std::mem::forget(reader);
                break;
            }
        }
    }
}

fn log_error(arguments: std::fmt::Arguments<'_>) {
    let mut stderr = io::stderr().lock();
    let _ = stderr.write_fmt(arguments);
    let _ = stderr.write_all(b"\n");
}

struct BoundedLog {
    file: File,
    cap: u64,
    written: u64,
    marker_written: usize,
    truncated: bool,
}

impl BoundedLog {
    fn create(path: &Path, cap: u64) -> io::Result<Self> {
        let mut backup = path.as_os_str().to_os_string();
        backup.push(".1");
        let backup = PathBuf::from(backup);
        let _ = fs::remove_file(&backup);
        if let Err(error) = fs::rename(path, &backup)
            && error.kind() != io::ErrorKind::NotFound
        {
            log_error(format_args!(
                "serapis-supervisor: cannot rotate {} to {}: {error}",
                path.display(),
                backup.display()
            ));
        }
        let cap = cap.max(STDERR_TRUNCATION_MARKER.len() as u64);
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)?;
        Ok(Self {
            file,
            cap,
            written: 0,
            marker_written: 0,
            truncated: false,
        })
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.truncated || bytes.is_empty() {
            return Ok(());
        }
        if self.marker_written > 0 {
            self.write_marker()?;
            self.truncated = true;
            return Ok(());
        }
        let data_cap = self
            .cap
            .saturating_sub(STDERR_TRUNCATION_MARKER.len() as u64);
        let remaining = data_cap.saturating_sub(self.written);
        if (bytes.len() as u64) <= remaining {
            return self.write_counted(bytes);
        }

        if remaining > 0 {
            let take = remaining.min(bytes.len() as u64) as usize;
            self.write_counted(&bytes[..take])?;
        }
        self.write_marker()?;
        self.truncated = true;
        Ok(())
    }

    fn write_counted(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            match self.file.write(bytes) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "failed to write crosvm stderr log",
                    ));
                }
                Ok(written) => {
                    self.written += written as u64;
                    bytes = &bytes[written..];
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn write_marker(&mut self) -> io::Result<()> {
        let total = STDERR_TRUNCATION_MARKER.len();
        while self.marker_written < total {
            let bytes = &STDERR_TRUNCATION_MARKER[self.marker_written..total];
            match self.file.write(bytes) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "failed to write crosvm stderr marker",
                    ));
                }
                Ok(written) => {
                    self.marker_written += written;
                    self.written += written as u64;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}
