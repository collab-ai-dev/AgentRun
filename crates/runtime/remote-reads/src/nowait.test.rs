use std::fs::File;
use std::io::Write;

use super::*;

/// A file of `len` bytes, each its offset's low byte, just written: its pages are cached.
fn written(dir: &tempfile::TempDir, len: usize) -> File {
    let path = dir.path().join("data");
    let bytes: Vec<u8> = (0..len).map(|at| at as u8).collect();
    File::create(&path).unwrap().write_all(&bytes).unwrap();
    File::open(&path).unwrap()
}

// RWF_NOWAIT is a Linux flag: elsewhere every read says it would wait.
#[cfg(target_os = "linux")]
#[test]
fn a_cached_read_is_answered_without_waiting_and_a_read_past_the_end_fails() {
    let dir = tempfile::tempdir().unwrap();
    let file = written(&dir, 64 << 10);
    let mut buf = vec![0u8; 8192];
    let answered = read_exact_nowait(&file, 4096, &mut buf).unwrap();
    if nowait_unsupported() {
        // This file system cannot refuse to wait: every read declines.
        assert!(!answered);
        return;
    }
    assert!(answered);
    assert!(
        buf.iter()
            .enumerate()
            .all(|(at, byte)| *byte == (4096 + at) as u8)
    );
    let error = read_exact_nowait(&file, (64 << 10) - 100, &mut buf).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::UnexpectedEof);
    // Up to the end: what is there.
    assert_eq!(
        read_up_to_nowait(&file, (64 << 10) - 100, &mut buf).unwrap(),
        Some(100)
    );
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_cached_read_is_answered_without_waiting_and_a_read_past_the_end_fails() {
    let dir = tempfile::tempdir().unwrap();
    let file = written(&dir, 64 << 10);
    let mut buf = vec![0u8; 8192];
    assert!(!read_exact_nowait(&file, 4096, &mut buf).unwrap());
    assert_eq!(read_up_to_nowait(&file, 4096, &mut buf).unwrap(), None);
    assert!(nowait_unsupported());
}

// Dropping a file's pages (`posix_fadvise(DONTNEED)`) and RWF_NOWAIT are Linux's. The test's
// file is synced so its pages are clean, which is what lets DONTNEED drop them.
#[cfg(target_os = "linux")]
#[test]
#[allow(clippy::disallowed_methods)]
fn a_nowait_read_of_a_page_not_cached_declines() {
    use rustix::fs::{Advice, fadvise};

    let dir = tempfile::tempdir().unwrap();
    let file = written(&dir, 256 << 10);
    file.sync_all().unwrap();
    fadvise(&file, 0, None, Advice::DontNeed).unwrap();
    let mut buf = vec![0u8; 64 << 10];
    let first = read_exact_nowait(&file, 64 << 10, &mut buf).unwrap();
    if nowait_unsupported() {
        assert!(!first);
        return;
    }
    // A file system that keeps no page cache of its own (tmpfs) answers from memory: the pages
    // never left. Elsewhere the dropped pages make the read decline.
    let in_memory = rustix::fs::fstatfs(&file)
        .map(|stats| stats.f_type == 0x0102_1994)
        .unwrap_or(false);
    assert_eq!(first, in_memory);
    // Read once the waiting way, the pages are cached and the read is answered.
    std::os::unix::fs::FileExt::read_exact_at(&file, &mut buf, 64 << 10).unwrap();
    assert!(read_exact_nowait(&file, 64 << 10, &mut buf).unwrap());
    assert!(
        buf.iter()
            .enumerate()
            .all(|(at, byte)| *byte == ((64 << 10) + at) as u8)
    );
}
