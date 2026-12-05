#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use super::*;

#[test]
fn runs_are_merged_sorted_and_read_back_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut owned = OwnedRuns::new();
    assert!(owned.is_empty());
    owned.push(8192..12288);
    // Adjacent to the last: merged as it comes.
    owned.push(12288..16384);
    // Out of order and overlapping an earlier run: merged at the end.
    owned.push(0..4096);
    owned.push(4096..8192);
    owned.push(40960..45056);
    owned.push(5..5);
    assert!(!owned.is_empty());
    owned.write(dir.path()).unwrap();
    assert_eq!(
        read_owned(dir.path()).unwrap(),
        Some(vec![0..16384, 40960..45056])
    );
    assert!(!dir.path().join(".round.owned.tmp").exists());
}

#[test]
fn a_directory_without_the_file_names_no_runs_and_a_torn_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read_owned(dir.path()).unwrap(), None);
    OwnedRuns::new().write(dir.path()).unwrap();
    assert_eq!(read_owned(dir.path()).unwrap(), Some(Vec::new()));

    let path = dir.path().join(ROUND_OWNED_FILE);
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend_from_slice(&[1, 2, 3]);
    fs::write(&path, &bytes).unwrap();
    assert!(read_owned(dir.path()).is_err());

    fs::write(&path, b"nonsense").unwrap();
    assert!(read_owned(dir.path()).is_err());

    // Runs out of order are no runs a writer makes.
    let mut bytes = b"ARROWN01".to_vec();
    for word in [8192u64, 12288, 0, 4096] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    fs::write(&path, &bytes).unwrap();
    assert!(read_owned(dir.path()).is_err());
}
