use std::os::unix::fs::FileExt;

use super::*;

#[test]
fn a_written_back_file_reads_as_it_was_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("capture");
    let file = File::create_new(&path).unwrap();
    let bytes = vec![0x5a; 3 << 20];
    file.write_all_at(&bytes, 1 << 20).unwrap();
    // A descriptor that only reads will do.
    write_back(&File::open(&path).unwrap()).unwrap();
    let found = std::fs::read(&path).unwrap();
    assert!(found[..1 << 20].iter().all(|byte| *byte == 0));
    assert!(found[1 << 20..] == bytes);
}

/// Linux only: elsewhere no call is made.
#[cfg(target_os = "linux")]
#[test]
fn what_has_no_pages_is_refused() {
    let (read, _write) = std::io::pipe().unwrap();
    let pipe = File::from(std::os::fd::OwnedFd::from(read));
    assert!(write_back(&pipe).is_err());
}
