use std::fs::File;
use std::ops::Range;
use std::os::unix::fs::FileExt;

use super::*;

const MIB: u64 = 1 << 20;

/// A sparse file of `length` bytes with `0xA5` written over each of `written`.
fn sparse(length: u64, written: &[Range<u64>]) -> (tempfile::TempDir, File) {
    let dir = tempfile::tempdir().unwrap();
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("sparse"))
        .unwrap();
    file.set_len(length).unwrap();
    for range in written {
        let bytes = vec![0xA5u8; (range.end - range.start) as usize];
        file.write_all_at(&bytes, range.start).unwrap();
    }
    (dir, file)
}

/// The runs cover every written byte, lie in order and apart within the range, and every byte
/// outside them reads as zero.
fn check_runs(file: &File, range: Range<u64>, written: &[Range<u64>], runs: &[Range<u64>]) {
    for pair in runs.windows(2) {
        assert!(
            pair[0].end < pair[1].start,
            "runs apart and in order: {runs:?}"
        );
    }
    for run in runs {
        assert!(
            run.start >= range.start && run.end <= range.end,
            "{run:?} in {range:?}"
        );
        assert!(!run.is_empty());
    }
    for w in written {
        let w = w.start.max(range.start)..w.end.min(range.end);
        if w.is_empty() {
            continue;
        }
        assert!(
            runs.iter().any(|r| r.start <= w.start && w.end <= r.end),
            "written {w:?} inside a run of {runs:?}"
        );
    }
    let mut at = range.start;
    let mut buf = vec![0u8; 64 << 10];
    let end = range.end.min(file.metadata().unwrap().len());
    while at < end {
        let next = runs.iter().find(|r| r.end > at);
        let gap_end = next.map_or(end, |r| r.start.max(at)).min(end);
        while at < gap_end {
            let n = ((gap_end - at) as usize).min(buf.len());
            file.read_exact_at(&mut buf[..n], at).unwrap();
            assert!(buf[..n].iter().all(|b| *b == 0), "a gap at {at} reads zero");
            at += n as u64;
        }
        if let Some(run) = next {
            at = at.max(run.end);
        }
    }
}

#[test]
fn a_file_of_holes_has_no_run() {
    let (_dir, file) = sparse(16 * MIB, &[]);
    let runs = DataExtents::collect(&file, 0..16 * MIB).unwrap();
    check_runs(&file, 0..16 * MIB, &[], &runs);
}

#[test]
fn written_ranges_are_inside_runs_and_gaps_read_zero() {
    let written = [MIB..MIB + 4096, 5 * MIB..6 * MIB, 15 * MIB + 8192..16 * MIB];
    let (_dir, file) = sparse(16 * MIB, &written);
    let runs = DataExtents::collect(&file, 0..16 * MIB).unwrap();
    assert!(!runs.is_empty());
    check_runs(&file, 0..16 * MIB, &written, &runs);
}

#[test]
fn runs_are_clipped_to_the_range() {
    let written = [Range {
        start: 2 * MIB,
        end: 4 * MIB,
    }];
    let (_dir, file) = sparse(8 * MIB, &written);
    let range = 3 * MIB..7 * MIB;
    let runs = DataExtents::collect(&file, range.clone()).unwrap();
    check_runs(&file, range.clone(), &written, &runs);
    assert_eq!(runs.first().map(|r| r.start), Some(3 * MIB));
}

#[test]
fn a_range_past_the_end_or_empty_has_no_run() {
    let (_dir, file) = sparse(MIB, &[Range { start: 0, end: MIB }]);
    assert!(
        DataExtents::collect(&file, 2 * MIB..3 * MIB)
            .unwrap()
            .is_empty()
    );
    assert!(DataExtents::collect(&file, 4096..4096).unwrap().is_empty());
    let runs = DataExtents::collect(&file, 0..4 * MIB).unwrap();
    assert_eq!(runs.iter().map(|r| r.end).max(), Some(MIB));
}

#[test]
fn a_data_run_that_reaches_the_end_of_the_file_ends_there() {
    let written = [Range {
        start: MIB - 4096,
        end: MIB,
    }];
    let (_dir, file) = sparse(MIB, &written);
    let runs = DataExtents::collect(&file, 0..u64::MAX).unwrap();
    check_runs(&file, 0..MIB, &written, &runs);
    assert_eq!(runs.last().map(|r| r.end), Some(MIB));
}

#[cfg(target_os = "linux")]
#[test]
fn on_linux_a_hole_between_writes_is_found_exactly() {
    // ext4, XFS and tmpfs report data at block granularity; a hole of a MiB between two writes
    // is never data. Linux only: other platforms may report a whole file as data.
    let written = [0..4096, 2 * MIB..2 * MIB + 4096];
    let (_dir, file) = sparse(4 * MIB, &written);
    let runs = DataExtents::collect(&file, 0..4 * MIB).unwrap();
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert!(runs[0].end <= MIB);
    assert!(runs[1].start >= MIB && runs[1].start <= 2 * MIB);
}

#[test]
fn the_next_data_is_at_or_after_the_offset_and_before_the_end() {
    let written = [MIB..MIB + 4096, 3 * MIB..3 * MIB + 4096];
    let (_dir, file) = sparse(4 * MIB, &written);
    let mut from = 0;
    let mut found = Vec::new();
    while let Some(at) = data_from(&file, from, 4 * MIB).unwrap() {
        assert!((from..4 * MIB).contains(&at));
        found.push(at);
        from = at + MIB;
    }
    // Every written byte is within a step of one that was found, whether or not the filesystem
    // tells its holes.
    for range in &written {
        assert!(
            found
                .iter()
                .any(|at| (*at..at + MIB).contains(&range.start))
        );
    }
    assert_eq!(data_from(&file, 4 * MIB, 4 * MIB).unwrap(), None);
    #[cfg(target_os = "linux")]
    {
        assert_eq!(found, [MIB, 3 * MIB]);
        assert_eq!(data_from(&file, 2 * MIB, 3 * MIB).unwrap(), None);
    }
}
