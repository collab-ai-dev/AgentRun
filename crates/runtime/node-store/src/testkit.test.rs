use super::{HeldWriteLock, run_beside};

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

#[test]
fn statements_run_beside_a_store() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.sqlite");
    run_beside(&path, "CREATE TABLE t (a); INSERT INTO t VALUES (1);").unwrap();
    assert!(run_beside(&path, "CREATE TABLE t (a);").is_err());
}
