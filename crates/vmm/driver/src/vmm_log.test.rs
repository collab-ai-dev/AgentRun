use super::*;

#[test]
fn the_tail_is_the_last_bytes_with_control_characters_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(VMM_LOG_FILE);
    let mut text = "a".repeat(10_000);
    text.push_str("\nlast line\twith\x1b[0m escape\n");
    std::fs::write(&path, &text).unwrap();
    let tail = read_tail(&path, LOG_TAIL_BYTES).unwrap();
    assert_eq!(tail.len(), 8192);
    assert!(tail.ends_with(" last line with [0m escape "), "{tail:?}");
    assert!(!tail.chars().any(char::is_control));
}

#[test]
fn a_short_or_missing_log_reads_whole_or_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read_tail(&dir.path().join("none"), 10).unwrap(), "");
    let path = dir.path().join("short");
    std::fs::write(&path, b"ok\xffdone").unwrap();
    assert_eq!(read_tail(&path, 100).unwrap(), "ok\u{fffd}done");
    assert_eq!(read_tail(&path, 4).unwrap(), "done");
    warn_tail("fc-0000000000000001-1", "a test", &path);
}
