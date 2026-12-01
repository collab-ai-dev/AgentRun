use super::*;

fn file(len: u64) -> (tempfile::TempDir, Arc<dyn FileIo>) {
    let dir = tempfile::tempdir().unwrap();
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("f"))
        .unwrap();
    file.set_len(len).unwrap();
    (dir, PositionalFactory.wrap(file, FileRole::Writer))
}

#[test]
fn positional_reads_see_positional_writes() {
    let (_dir, io) = file(1 << 20);
    assert_eq!(io.write_at(&[7u8; 4096], 8192).unwrap(), 4096);
    let mut buf = [0u8; 4096];
    assert_eq!(io.read_at(&mut buf, 8192).unwrap(), 4096);
    assert!(buf.iter().all(|b| *b == 7));
    assert_eq!(io.read_at(&mut buf, 0).unwrap(), 4096);
    assert!(buf.iter().all(|b| *b == 0));
}

#[test]
fn a_read_past_the_end_is_short() {
    let (_dir, io) = file(4096);
    let mut buf = [0u8; 8192];
    assert_eq!(io.read_at(&mut buf, 0).unwrap(), 4096);
    assert_eq!(io.read_at(&mut buf, 4096).unwrap(), 0);
}

#[test]
fn a_punched_range_reads_zero_and_keeps_the_size() {
    let (dir, io) = file(1 << 20);
    io.write_at(&[9u8; 3 * 4096], 4096).unwrap();
    io.punch_hole(8192, 4096).unwrap();
    let mut buf = [0u8; 3 * 4096];
    io.read_at(&mut buf, 4096).unwrap();
    assert!(buf[..4096].iter().all(|b| *b == 9));
    assert!(buf[4096..8192].iter().all(|b| *b == 0));
    assert!(buf[8192..].iter().all(|b| *b == 9));
    assert_eq!(
        std::fs::metadata(dir.path().join("f")).unwrap().len(),
        1 << 20
    );
}

#[test]
fn an_allocation_ahead_never_changes_what_reads_or_the_size() {
    let (dir, io) = file(1 << 20);
    // Unsupported off Linux, and ignored by the engine there.
    let _ = io.allocate(64 << 10, 32 << 10);
    let mut buf = [1u8; 32 << 10];
    io.read_at(&mut buf, 64 << 10).unwrap();
    assert!(buf.iter().all(|b| *b == 0));
    assert_eq!(
        std::fs::metadata(dir.path().join("f")).unwrap().len(),
        1 << 20
    );
    io.sync_data().unwrap();
}
