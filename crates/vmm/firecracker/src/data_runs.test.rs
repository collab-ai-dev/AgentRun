use std::fs::File;
use std::os::unix::fs::FileExt;

use super::*;

#[test]
fn runs_closer_than_2_mib_join() {
    let mb = 1 << 20;
    let runs = join(&[0..4096, (mb)..(mb + 4096), (10 * mb)..(11 * mb)]).unwrap();
    assert_eq!(runs, vec![[0, mb + 4096], [10 * mb, mb]]);
    assert_eq!(join(&[]).unwrap(), Vec::<[u64; 2]>::new());
}

#[test]
fn a_file_of_too_many_runs_is_told_none() {
    let extents: Vec<Range<u64>> = (0..=MAX_RUNS as u64)
        .map(|i| (i * 4 * JOIN_GAP)..(i * 4 * JOIN_GAP + 4096))
        .collect();
    assert_eq!(join(&extents), None);
}

#[test]
fn a_file_is_sought_once_and_again_when_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("base");
    let file = File::create(&path).unwrap();
    file.write_all_at(&[1u8; 4096], 0).unwrap();
    file.set_len(64 << 20).unwrap();
    let cache = DataRunCache::new();
    let first = cache.runs(&path).unwrap();
    assert!(!first.is_empty());
    assert_eq!(first[0][0], 0);
    let again = cache.runs(&path).unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(cache.len(), 1);
    file.set_len(128 << 20).unwrap();
    let changed = cache.runs(&path).unwrap();
    assert!(!Arc::ptr_eq(&first, &changed));
    assert!(cache.runs(&dir.path().join("missing")).is_none());
}
