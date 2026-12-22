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
