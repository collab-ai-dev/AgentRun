#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn a_copy_is_on_record_before_its_upload_and_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(COPIES);
    let (copy, stored) = Copies::at(path.clone()).of("layer").unwrap();
    assert!(!stored);
    // The process ended in the upload: the next one goes to the same copy.
    let mut next = Copies::at(path.clone());
    assert_eq!(next.of("layer").unwrap(), (copy.clone(), false));
    next.stored("layer").unwrap();
    assert_ne!(next.of("chain").unwrap().0, copy);
    let mut last = Copies::at(path);
    assert_eq!(last.of("layer").unwrap(), (copy, true));
    assert!(!last.of("chain").unwrap().1);
}

#[test]
fn a_record_that_does_not_read_is_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(COPIES);
    fs::write(&path, b"{\"layer\":").unwrap();
    assert!(read::<BTreeMap<String, Copy>>(&path).is_none());
    assert!(!Copies::at(path).of("layer").unwrap().1);
}
