use super::*;

#[test]
fn a_staged_file_is_listed_without_its_mark_and_goes_unless_a_writer_holds_it() {
    let dir = tempfile::tempdir().unwrap();
    assert!(staged_in(dir.path()).is_empty(), "no staging yet");
    let staging = dir.path().join(STAGING_DIR);
    fs::create_dir(&staging).unwrap();
    let path = staging.join("sha256:00");
    fs::write(&path, vec![1u8; 100_000]).unwrap();
    fs::write(copying_mark(&path), b"").unwrap();
    fs::create_dir(staging.join("elsewhere")).unwrap();
    let staged = staged_in(dir.path());
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, path);
    assert!(staged[0].bytes >= 100_000, "{:?}", staged[0]);

    let writer = File::open(&path).unwrap();
    flock(&writer, FlockOperation::NonBlockingLockExclusive).unwrap();
    assert!(!remove_staged(&path).unwrap(), "its writer lives");
    assert!(path.exists() && copying_mark(&path).exists());
    drop(writer);
    assert!(remove_staged(&path).unwrap());
    assert!(!path.exists() && !copying_mark(&path).exists());
    assert!(!remove_staged(&path).unwrap(), "nothing is there");
}
