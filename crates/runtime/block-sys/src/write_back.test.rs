use std::os::unix::fs::FileExt;

use super::*;
use crate::test_support::extent_scratch_root;

/// What the filesystem of the test's directory is known for: ext4 and the two before it.
#[cfg(target_os = "linux")]
const EXT4_SUPER_MAGIC: rustix::fs::FsWord = 0xEF53;

#[test]
fn the_write_of_a_file_begins_and_its_bytes_are_those_that_were_written() {
    let root = extent_scratch_root().unwrap_or_else(|_| std::env::temp_dir());
    let dir = tempfile::tempdir_in(root).unwrap();
    let path = dir.path().join("fold");
    let file = std::fs::File::create_new(&path).unwrap();
    let bytes = vec![0x5a; 3 << 20];
    // A hole before the data: it stays one.
    file.write_all_at(&bytes, 1 << 20).unwrap();
    let begun = begin_write_back(&file).unwrap();
    // Asked again there is nothing left to begin, and that is no error.
    assert_eq!(begin_write_back(&file).unwrap(), begun);
    drop(file);
    // A descriptor that only reads will do: a sealed file has no other.
    let read = std::fs::File::open(&path).unwrap();
    assert_eq!(begin_write_back(&read).unwrap(), begun);
    let found = std::fs::read(&path).unwrap();
    assert_eq!(found.len(), 4 << 20);
    assert!(found[..1 << 20].iter().all(|byte| *byte == 0));
    assert_eq!(found[1 << 20..], bytes);
    #[cfg(target_os = "linux")]
    {
        let kind = rustix::fs::fstatfs(&read).unwrap().f_type;
        if kind == EXT4_SUPER_MAGIC {
            assert!(begun, "ext4 has delayed writes");
        }
    }
    #[cfg(not(target_os = "linux"))]
    assert!(!begun);
}

#[test]
fn a_written_back_file_reads_as_it_was_written() {
    let root = extent_scratch_root().unwrap_or_else(|_| std::env::temp_dir());
    let dir = tempfile::tempdir_in(root).unwrap();
    let path = dir.path().join("capture");
    let file = std::fs::File::create_new(&path).unwrap();
    let bytes = vec![0x5a; 3 << 20];
    file.write_all_at(&bytes, 1 << 20).unwrap();
    // A descriptor that only reads will do.
    write_back(&std::fs::File::open(&path).unwrap()).unwrap();
    let found = std::fs::read(&path).unwrap();
    assert_eq!(found[1 << 20..], bytes);
    // Linux only: its extents, asked for as they are, wait for no block.
    #[cfg(target_os = "linux")]
    if let Ok(extents) = crate::FileMapping::extents(&file, 0..4 << 20) {
        assert!(
            extents.iter().all(|extent| !extent.unwritten),
            "{extents:?}"
        );
    }
}
