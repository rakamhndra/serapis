use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serapis_shell::log_buffer::{LogBuffer, MAX_BYTES, MAX_ENTRIES};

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
