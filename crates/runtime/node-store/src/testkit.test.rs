use super::HeldWriteLock;

#[test]
fn a_held_write_lock_keeps_every_other_writer_out_until_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.sqlite");
    let held = HeldWriteLock::take(&path).unwrap();
    let error = HeldWriteLock::take(&path).unwrap_err();
    assert!(error.to_string().contains("write lock"), "{error}");
    drop(held);
    HeldWriteLock::take(&path).unwrap();
}
