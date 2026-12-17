use std::fs::File;
use std::io::Write;

use super::*;

/// A file of `len` bytes, each its offset's low byte, just written in `dir`: its pages are
/// cached.
fn written(dir: &std::path::Path, len: usize) -> File {
    let path = dir.join("data");
    let bytes: Vec<u8> = (0..len).map(|at| at as u8).collect();
    File::create(&path).unwrap().write_all(&bytes).unwrap();
    File::open(&path).unwrap()
}

// RWF_NOWAIT is a Linux flag: elsewhere every read says it would wait.
#[cfg(target_os = "linux")]
#[test]
fn a_cached_read_is_answered_without_waiting_and_a_read_past_the_end_fails() {
    let dir = nowait_tempdir();
    let file = written(dir.path(), 64 << 10);
    assert!(refuses_waits(&file).unwrap());
    let mut buf = vec![0u8; 8192];
    assert!(read_exact_nowait(&file, 4096, &mut buf).unwrap());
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
    let dir = nowait_tempdir();
    let file = written(dir.path(), 64 << 10);
    let mut buf = vec![0u8; 8192];
    assert!(!read_exact_nowait(&file, 4096, &mut buf).unwrap());
    assert_eq!(read_up_to_nowait(&file, 4096, &mut buf).unwrap(), None);
    assert!(!refuses_waits(&file).unwrap());
}

// Dropping a file's pages (`posix_fadvise(DONTNEED)`) and RWF_NOWAIT are Linux's. The test's
// file is synced so its pages are clean, which is what lets DONTNEED drop them.
#[cfg(target_os = "linux")]
#[test]
#[allow(clippy::disallowed_methods)]
fn a_nowait_read_of_a_page_not_cached_declines() {
    use rustix::fs::{Advice, fadvise};

    let dir = nowait_tempdir();
    let file = written(dir.path(), 256 << 10);
    file.sync_all().unwrap();
    fadvise(&file, 0, None, Advice::DontNeed).unwrap();
    let mut buf = vec![0u8; 64 << 10];
    let first = read_exact_nowait(&file, 64 << 10, &mut buf).unwrap();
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

// A shared-memory file system is Linux's `/dev/shm`; whether it can refuse to wait depends on
// the kernel, so the test runs only where it cannot.
#[cfg(target_os = "linux")]
#[test]
fn a_file_system_that_cannot_refuse_to_wait_declines_its_reads_alone() {
    let Ok(shm) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    let refusing = written(shm.path(), 64 << 10);
    if refuses_waits(&refusing).unwrap() {
        return;
    }
    let mut buf = vec![0u8; 4096];
    for _ in 0..3 {
        assert!(!read_exact_nowait(&refusing, 0, &mut buf).unwrap());
        assert_eq!(read_up_to_nowait(&refusing, 0, &mut buf).unwrap(), None);
    }
    // A file of a file system that can refuse is still read without waiting.
    let dir = nowait_tempdir();
    let file = written(dir.path(), 64 << 10);
    assert!(read_exact_nowait(&file, 4096, &mut buf).unwrap());
    assert!(
        buf.iter()
            .enumerate()
            .all(|(at, byte)| *byte == (4096 + at) as u8)
    );
}
