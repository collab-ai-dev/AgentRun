use std::fs::File;
use std::ops::Range;
use std::os::unix::fs::FileExt;

use super::*;

/// A scratch directory on a filesystem that maps a file's extents.
fn extent_dir() -> tempfile::TempDir {
    tempfile::tempdir_in(crate::test_support::extent_scratch_root().unwrap()).unwrap()
}

fn extent(logical: u64, length: u64, unwritten: bool) -> Extent {
    Extent {
        logical,
        length,
        unwritten,
        last: false,
    }
}

#[test]
fn unwritten_extents_are_cut_out_of_a_data_run() {
    let mut out = Vec::new();
    let extents = [
        extent(0, 4096, false),
        extent(4096, 8192, true),
        extent(12288, 4096, false),
        extent(16384, 4096, true),
    ];
    subtract_unwritten(&(0..20480), &extents, &mut out);
    assert_eq!(out, vec![0..4096, 12288..16384]);
}

#[test]
fn an_unwritten_extent_past_the_run_is_clipped() {
    let mut out = Vec::new();
    subtract_unwritten(&(4096..8192), &[extent(0, 6144, true)], &mut out);
    assert_eq!(out, vec![6144..8192]);
    let mut out = Vec::new();
    subtract_unwritten(&(4096..8192), &[extent(0, 1 << 20, true)], &mut out);
    assert!(out.is_empty());
}

#[test]
fn touching_written_parts_join() {
    let mut out = vec![Range {
        start: 0,
        end: 4096,
    }];
    subtract_unwritten(&(4096..8192), &[], &mut out);
    assert_eq!(out, vec![0..8192]);
}

#[test]
fn the_written_allocation_covers_every_written_block() {
    let dir = extent_dir();
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("f"))
        .unwrap();
    file.set_len(8 << 20).unwrap();
    file.write_all_at(&[7u8; 4096], 1 << 20).unwrap();
    file.write_all_at(&[9u8; 8192], 6 << 20).unwrap();
    let written = FileMapping::written(&file, 0..8 << 20).unwrap();
    for w in [(1 << 20)..(1 << 20) + 4096, (6 << 20)..(6 << 20) + 8192] {
        assert!(
            written.iter().any(|r| r.start <= w.start && w.end <= r.end),
            "{w:?} in {written:?}"
        );
    }
}

#[cfg(not(target_os = "linux"))]
#[test]
fn elsewhere_the_extent_map_is_unsupported() {
    let file = tempfile::tempfile().unwrap();
    let error = FileMapping::extents(&file, 0..4096).unwrap_err();
    assert!(matches!(error, crate::BlockError::Unsupported { .. }));
}

#[test]
fn the_data_runs_are_those_that_the_seeks_find() {
    const PAGE: u64 = 4096;
    let dir = extent_dir();
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("f"))
        .unwrap();
    let length = 3000 * PAGE + 700;
    file.set_len(length).unwrap();
    // Allocated and not written: one part of it gets bytes, which wait in the page cache.
    #[cfg(target_os = "linux")]
    {
        let keep = rustix::fs::FallocateFlags::KEEP_SIZE;
        let _ = rustix::fs::fallocate(&file, keep, 1000 * PAGE, 400 * PAGE);
    }
    // Single pages far apart, some that touch, and the file's last bytes.
    let pages = (0..2990u64).filter(|page| page % 3 == 0 || page % 50 == 1);
    for page in pages {
        if page == 1500 {
            // This reading of the extents has what was written so far put on the disk first.
            let _ = FileMapping::extents(&file, 0..length);
        }
        file.write_all_at(&[7u8; PAGE as usize], page * PAGE)
            .unwrap();
    }
    file.write_all_at(b"end", length - 3).unwrap();
    for range in [
        0..length,
        0..length + 10 * PAGE,
        900 * PAGE + 100..1200 * PAGE + 9,
    ] {
        let mut sought = Vec::new();
        for run in DataExtents::new(&file, range.clone()) {
            push_joined(&mut sought, run.unwrap());
        }
        assert_eq!(FileMapping::data(&file, range).unwrap(), sought);
    }
    assert!(
        FileMapping::data(&file, 5 * PAGE..5 * PAGE)
            .unwrap()
            .is_empty()
    );
}

// Linux only: an allocation that keeps the size (`FALLOC_FL_KEEP_SIZE`) and an extent map exist
// only there.
#[cfg(target_os = "linux")]
#[test]
fn on_linux_an_allocated_and_unread_chunk_owns_nothing() {
    use rustix::fs::{FallocateFlags, fallocate};
    let dir = extent_dir();
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("f"))
        .unwrap();
    file.set_len(4 << 20).unwrap();
    file.write_all_at(&[1u8; 4096], 0).unwrap();
    if fallocate(&file, FallocateFlags::KEEP_SIZE, 1 << 20, 64 << 10).is_err() {
        // A filesystem without unwritten extents (tmpfs before 6.x): nothing to check.
        return;
    }
    // Bring the unwritten pages into the page cache: SEEK_DATA may now report them as data.
    let mut buf = vec![0u8; 64 << 10];
    file.read_exact_at(&mut buf, 1 << 20).unwrap();
    let written = FileMapping::written(&file, 0..4 << 20).unwrap();
    assert!(written.iter().any(|r| r.start == 0));
    assert!(
        written
            .iter()
            .all(|r| r.end <= (1 << 20) || r.start >= (1 << 20) + (64 << 10)),
        "{written:?}"
    );
    let extents = FileMapping::extents(&file, 0..4 << 20).unwrap();
    assert!(extents.iter().any(|e| e.unwritten), "{extents:?}");
}
