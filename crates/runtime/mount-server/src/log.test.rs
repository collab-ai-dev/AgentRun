use super::*;

#[test]
fn a_log_that_outgrew_its_entries_is_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.log");
    let mut log: Log<u8, u64> = Log::new(path.clone(), "boot-1");
    let mut longest = 0;
    let last = 5 * SPARE_LINES as u64;
    for value in 0..=last {
        log.record(&[(7, Some(value))], 1, || vec![(7, value)])
            .unwrap();
        longest = longest.max(log.lines);
    }
    let found: Found<u8, u64> = read(&path, "boot-1").unwrap();
    assert_eq!(found, Found::Whole([(7, last)].into()));
    assert!(longest <= SPARE_LINES + 2, "{longest}");
}

/// A key that was to go is gone from the log that is written after a write failed.
#[test]
fn what_a_failed_write_was_to_say_is_said_by_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.log");
    let mut log: Log<u8, u64> = Log::new(path.clone(), "boot-1");
    let both = || vec![(1, 10), (2, 20)];
    log.record(&[], 2, both).unwrap();
    // It is due to be written again, and cannot be.
    log.lines = 2 * SPARE_LINES;
    let blocked = path.with_extension("tmp");
    fs::create_dir(&blocked).unwrap();
    assert!(log.record(&[(1, None)], 1, || vec![(2, 20)]).is_err());
    fs::remove_dir(&blocked).unwrap();
    log.record(&[(3, Some(30))], 2, || vec![(2, 20), (3, 30)])
        .unwrap();
    let found: Found<u8, u64> = read(&path, "boot-1").unwrap();
    assert_eq!(found, Found::Whole([(2, 20), (3, 30)].into()));
}
