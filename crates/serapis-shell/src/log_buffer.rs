//! Thread-safe bounded event log for the in-app Logs pane.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Maximum retained log entries.
pub const MAX_ENTRIES: usize = 500;
/// Maximum retained UTF-8 text bytes across all entries.
pub const MAX_BYTES: usize = 128 * 1024;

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
