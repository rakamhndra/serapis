use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serapis_shell::log_buffer::{
    LogBuffer, MAX_BYTES, MAX_ENTRIES, flush_log_file, record, set_log_file, snapshot_text,
};

static FILE_TEST_LOCK: Mutex<()> = Mutex::new(());

fn temp_log_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("serapis-shell-log-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp log dir");
    dir
}

/// Replace the active log file with an unopenable path so the previous handle is closed.
fn close_log_file(dir: &std::path::Path) {
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, b"not a directory").expect("write blocker file");
    set_log_file(blocker.join("shell.log"));
}

#[test]
fn append_keeps_entries_in_order() {
    let mut buffer = LogBuffer::default();
    buffer.push("first");
    buffer.push("second");
    assert_eq!(buffer.len(), 2);
    assert_eq!(buffer.format_text(), "first\nsecond");
}

#[test]
fn evicts_oldest_entry_at_entry_cap() {
    let mut buffer = LogBuffer::default();
    for index in 0..=MAX_ENTRIES {
        buffer.push(format!("line-{index}"));
    }
    assert_eq!(buffer.len(), MAX_ENTRIES);
    let text = buffer.format_text();
    assert!(!text.contains("line-0\n"), "{text}");
    assert!(text.starts_with("line-1\n"), "{text}");
    assert!(text.ends_with(&format!("line-{MAX_ENTRIES}")), "{text}");
}

#[test]
fn evicts_oldest_entries_at_byte_cap() {
    let mut buffer = LogBuffer::default();
    let line = "x".repeat(1000);
    for _ in 0..(MAX_BYTES / line.len() + 10) {
        buffer.push(line.clone());
    }
    assert!(buffer.total_bytes() <= MAX_BYTES);
    assert!(buffer.len() < MAX_BYTES / line.len() + 10);
    assert!(!buffer.is_empty());
}

#[test]
fn a_single_oversized_entry_is_truncated_to_the_byte_cap() {
    let mut buffer = LogBuffer::default();
    buffer.push("y".repeat(MAX_BYTES + 500));
    assert_eq!(buffer.len(), 1);
    assert!(buffer.total_bytes() <= MAX_BYTES);
    assert_eq!(buffer.total_bytes(), MAX_BYTES);
}

#[test]
fn clear_removes_all_entries() {
    let mut buffer = LogBuffer::default();
    buffer.push("one");
    buffer.push("two");
    buffer.clear();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
    assert_eq!(buffer.total_bytes(), 0);
    assert_eq!(buffer.format_text(), "");
}

#[test]
fn generation_advances_on_append_and_clear() {
    let mut buffer = LogBuffer::default();
    assert_eq!(buffer.generation(), 0);
    buffer.push("one");
    assert_eq!(buffer.generation(), 1);
    buffer.push("two");
    assert_eq!(buffer.generation(), 2);
    buffer.clear();
    assert_eq!(buffer.generation(), 3);
}

#[test]
fn record_notifies_the_repaint_callback() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    serapis_shell::log_buffer::set_repaint_notifier(Some(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    })));
    serapis_shell::log_buffer::record(format_args!("notify test"));
    serapis_shell::log_buffer::set_repaint_notifier(None);
    assert!(calls.load(Ordering::SeqCst) >= 1);
}

#[test]
fn record_creates_and_appends_the_shell_log_file() {
    let _guard = FILE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_log_dir("append");
    let path = dir.join("shell.log");

    set_log_file(path.clone());
    record(format_args!("first file line"));
    set_log_file(path.clone());
    record(format_args!("second file line"));
    flush_log_file();

    let text = std::fs::read_to_string(&path).expect("read shell log file");
    let first = text.find("first file line").expect("first line written");
    let second = text.find("second file line").expect("second line written");
    assert!(first < second, "{text}");
    assert!(text.ends_with('\n'), "{text}");

    close_log_file(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_works_without_a_writable_log_file() {
    let _guard = FILE_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = temp_log_dir("none");
    set_log_file(dir.clone());
    record(format_args!("ring only line"));
    assert!(snapshot_text().contains("ring only line"));
    let _ = std::fs::remove_dir_all(&dir);
}
