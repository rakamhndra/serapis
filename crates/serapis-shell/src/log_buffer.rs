//! Thread-safe bounded event log for the in-app Logs pane.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Maximum retained log entries.
pub const MAX_ENTRIES: usize = 500;
/// Maximum retained UTF-8 text bytes across all entries.
pub const MAX_BYTES: usize = 128 * 1024;
/// Maximum size of `<data-dir>/shell.log` before it rotates to `shell.log.1`.
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Bounded ring buffer of log lines.
#[derive(Debug, Default)]
pub struct LogBuffer {
    entries: VecDeque<String>,
    bytes: usize,
    generation: u64,
}

impl LogBuffer {
    /// Append one line, evicting the oldest entries to stay inside both caps.
    pub fn push(&mut self, line: impl Into<String>) {
        let mut line = line.into();
        if line.len() > MAX_BYTES {
            let mut cut = MAX_BYTES;
            while !line.is_char_boundary(cut) {
                cut = cut.saturating_sub(1);
            }
            line.truncate(cut);
        }
        while self.len() >= MAX_ENTRIES
            || self
                .bytes
                .checked_add(line.len())
                .is_none_or(|total| total > MAX_BYTES)
        {
            let Some(oldest) = self.entries.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(oldest.len());
        }
        self.bytes = self.bytes.saturating_add(line.len());
        self.entries.push_back(line);
        // The generation only has to change on mutation, so wrapping is intentional.
        self.generation = self.generation.wrapping_add(1);
    }

    /// Remove every retained line.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
        self.generation = self.generation.wrapping_add(1);
    }

    /// Monotonic mutation counter used to invalidate cached UI snapshots.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Number of retained lines.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing is retained.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Retained UTF-8 byte count.
    pub fn total_bytes(&self) -> usize {
        self.bytes
    }

    /// Join all retained lines for copying or display.
    pub fn format_text(&self) -> String {
        let mut text = String::with_capacity(self.bytes + self.entries.len());
        for (index, entry) in self.entries.iter().enumerate() {
            if index > 0 {
                text.push('\n');
            }
            text.push_str(entry);
        }
        text
    }
}

fn global() -> &'static Mutex<LogBuffer> {
    static BUFFER: OnceLock<Mutex<LogBuffer>> = OnceLock::new();
    BUFFER.get_or_init(|| Mutex::new(LogBuffer::default()))
}

type RepaintNotifier = std::sync::Arc<dyn Fn() + Send + Sync>;

fn notifier() -> &'static Mutex<Option<RepaintNotifier>> {
    static NOTIFIER: OnceLock<Mutex<Option<RepaintNotifier>>> = OnceLock::new();
    NOTIFIER.get_or_init(|| Mutex::new(None))
}

/// Install or clear the lightweight repaint callback used by the open Logs pane.
pub fn set_repaint_notifier(repaint: Option<RepaintNotifier>) {
    let mut slot = notifier()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *slot = repaint;
}

fn notify_repaint() {
    let callback = notifier()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if let Some(repaint) = callback {
        repaint();
    }
}

fn log_file() -> &'static Mutex<Option<LogFile>> {
    static FILE: OnceLock<Mutex<Option<LogFile>>> = OnceLock::new();
    FILE.get_or_init(|| Mutex::new(None))
}

/// One open append handle with the byte count needed for the size cap.
struct LogFile {
    file: File,
    path: PathBuf,
    bytes: u64,
}

fn open_log_file(path: &Path) -> std::io::Result<LogFile> {
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    let bytes = file.metadata()?.len();
    Ok(LogFile {
        file,
        path: path.to_path_buf(),
        bytes,
    })
}

fn rotated_log_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".1");
    PathBuf::from(name)
}

/// Move `shell.log` to `shell.log.1` and continue in a fresh `shell.log`.
///
/// A failed rotation leaves the current handle in place so logging continues over the cap
/// instead of stopping.
fn rotate_log_file(log: &mut LogFile) -> std::io::Result<()> {
    log.file.flush()?;
    let rotated = rotated_log_path(&log.path);
    if rotated.is_file() {
        std::fs::remove_file(&rotated)?;
    }
    if log.path.is_file() {
        std::fs::rename(&log.path, &rotated)?;
    }
    *log = open_log_file(&log.path)?;
    Ok(())
}

/// Append recorded shell log lines to `path`, creating parent folders and the file as needed.
///
/// An unopenable path leaves file logging disabled; failures are ignored without panicking.
pub fn set_log_file(path: PathBuf) {
    let opened = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| open_log_file(&path));
    let mut slot = log_file()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *slot = opened.ok();
}

/// Flush pending shell log file writes; a missing file or failed flush is ignored.
pub fn flush_log_file() {
    let mut slot = log_file()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(log) = slot.as_mut() {
        let _ = log.file.flush();
    }
}

fn write_log_line(line: &str) {
    let mut slot = log_file()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(log) = slot.as_mut() {
        append_log_line(log, line, MAX_FILE_BYTES);
    }
}

/// Append one line, rotating to `.1` first when it would exceed `cap`.
fn append_log_line(log: &mut LogFile, line: &str, cap: u64) {
    let needed = u64::try_from(line.len())
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    if log.bytes.saturating_add(needed) > cap
        && let Err(error) = rotate_log_file(log)
    {
        mirror_stderr(&format!("shell log rotation failed: {error}"));
    }
    if let Err(error) = log
        .file
        .write_all(line.as_bytes())
        .and_then(|()| log.file.write_all(b"\n"))
        .and_then(|()| log.file.flush())
    {
        mirror_stderr(&format!("shell log write failed: {error}"));
        return;
    }
    log.bytes = log.bytes.saturating_add(needed);
}

fn started() -> &'static Instant {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    STARTED.get_or_init(Instant::now)
}

/// Write one line to stderr as best effort for callers that have no in-app pane yet.
///
/// A missing or detached console is expected on GUI builds, so write failures are ignored.
pub fn mirror_stderr(line: &str) {
    use std::io::Write;
    let mut stderr = std::io::stderr().lock();
    match stderr
        .write_all(line.as_bytes())
        .and_then(|()| stderr.write_all(b"\n"))
    {
        Ok(()) | Err(_) => {}
    }
}

/// Record one runtime event into the in-app ring buffer and, for console-subsystem builds,
/// mirror it to stderr as a best-effort diagnostic.
pub fn record(message: std::fmt::Arguments<'_>) {
    let elapsed = started().elapsed().as_secs_f64();
    let line = format!("{elapsed:>7.1}s {message}");
    if stderr_mirroring_enabled() {
        mirror_stderr(&line);
    }
    write_log_line(&line);
    {
        let mut buffer = global()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        buffer.push(line);
    }
    notify_repaint();
}

fn stderr_mirroring_enabled() -> bool {
    !cfg!(all(windows, not(debug_assertions)))
}

/// Snapshot the whole in-app log as text.
pub fn snapshot_text() -> String {
    global()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .format_text()
}

/// Return the new generation and formatted text only when the buffer changed.
pub fn snapshot_if_changed(last_generation: u64) -> Option<(u64, String)> {
    let buffer = global()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let generation = buffer.generation();
    if generation == last_generation {
        return None;
    }
    Some((generation, buffer.format_text()))
}

/// Clear the in-app log.
pub fn clear() {
    {
        let mut buffer = global()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        buffer.clear();
    }
    notify_repaint();
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("serapis-log-buffer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn appending_past_the_cap_rotates_to_the_dot_one_file() {
        let dir = temp_dir("rotate");
        let path = dir.join("shell.log");
        let rotated = rotated_log_path(&path);
        let cap = 512;
        let mut log = open_log_file(&path).expect("open log file");
        let line = "x".repeat(100);

        for _ in 0..5 {
            append_log_line(&mut log, &line, cap);
        }
        assert!(!rotated.is_file(), "no rotation before the cap is reached");
        append_log_line(&mut log, &line, cap);

        assert!(rotated.is_file(), "the cap must rotate to shell.log.1");
        assert!(
            std::fs::metadata(&rotated).expect("rotated metadata").len() <= cap,
            "the rotated log stays inside the cap"
        );
        assert!(
            std::fs::metadata(&path).expect("active metadata").len() <= cap,
            "the active log stays inside the cap"
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("read active log"),
            format!("{line}\n"),
            "the active log keeps the newest line"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_rotation_replaces_the_previous_archive() {
        let dir = temp_dir("rerotate");
        let path = dir.join("shell.log");
        let rotated = rotated_log_path(&path);
        let cap = 256;
        let mut log = open_log_file(&path).expect("open log file");
        let first = "a".repeat(100);
        let second = "b".repeat(100);

        append_log_line(&mut log, &first, cap);
        append_log_line(&mut log, &first, cap);
        append_log_line(&mut log, &second, cap);
        assert_eq!(
            std::fs::read_to_string(&rotated).expect("read first archive"),
            format!("{first}\n{first}\n")
        );

        append_log_line(&mut log, &second, cap);
        append_log_line(&mut log, &second, cap);

        assert_eq!(
            std::fs::read_to_string(&rotated).expect("read second archive"),
            format!("{second}\n{second}\n"),
            "the newer rotation replaces the older archive instead of appending to it"
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("read active log"),
            format!("{second}\n")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
