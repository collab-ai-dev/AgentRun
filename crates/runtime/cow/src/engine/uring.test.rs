//! Linux only, as the module: `io_uring` exists only there.

use std::os::unix::fs::FileExt;

use super::*;
use crate::delta::{DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache};
use crate::engine::{CowEngine, EngineOptions};

fn io(len: u64) -> (tempfile::TempDir, File, Arc<dyn FileIo>) {
    let dir = crate::testkit::extent_dir();
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.path().join("f"))
        .unwrap();
    file.set_len(len).unwrap();
    let io = UringFactory::probe()
        .unwrap()
        .wrap(file.try_clone().unwrap(), FileRole::Writer);
    (dir, file, io)
}

#[test]
fn reads_and_writes_go_through_the_ring() {
    let (_dir, file, io) = io(1 << 20);
    assert_eq!(io.write_at(&[5; 8192], 4096).unwrap(), 8192);
    let mut buf = [0u8; 8192];
    file.read_exact_at(&mut buf, 4096).unwrap();
    assert!(buf.iter().all(|b| *b == 5));
    let mut back = [0u8; 4096];
    assert_eq!(io.read_at(&mut back, 8192).unwrap(), 4096);
    assert!(back.iter().all(|b| *b == 5));
    // Past the end, a read is short.
    assert_eq!(io.read_at(&mut back, 1 << 20).unwrap(), 0);
    io.sync_data().unwrap();
}

#[test]
fn a_punch_and_an_allocation_keep_the_size() {
    let (_dir, file, io) = io(1 << 20);
    io.write_at(&[5; 8192], 0).unwrap();
    io.punch_hole(4096, 4096).unwrap();
    let mut buf = [1u8; 4096];
    file.read_exact_at(&mut buf, 4096).unwrap();
    assert!(buf.iter().all(|b| *b == 0));
    // A filesystem without unwritten extents refuses the allocation, which the engine ignores.
    let _ = io.allocate(64 << 10, 32 << 10);
    assert_eq!(file.metadata().unwrap().len(), 1 << 20);
}

#[test]
fn a_failed_operation_answers_its_errno() {
    let dir = crate::testkit::extent_dir();
    let path = dir.path().join("ro");
    std::fs::write(&path, [0u8; 4096]).unwrap();
    let file = File::open(&path).unwrap();
    let io = UringFactory.wrap(file, FileRole::Layer);
    let error = io.write_at(&[1; 512], 0).unwrap_err();
    assert_eq!(
        error.raw_os_error(),
        Some(rustix::io::Errno::BADF.raw_os_error())
    );
}

#[test]
fn an_engine_runs_on_the_ring() {
    let dir = crate::testkit::extent_dir();
    let base = File::create(dir.path().join("base")).unwrap();
    base.set_len(1 << 20).unwrap();
    base.write_all_at(&[3; 4096], 0).unwrap();
    let header = DeltaHeader {
        size: 1 << 20,
        sealed: false,
        parent_kind: ParentKind::RawFile,
        parent_name: "base".to_owned(),
        flush_policy: FlushPolicy::Sync,
        payload_cache: PayloadCache::Direct,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 3,
        rebase: false,
        remote: None,
    };
    crate::file::create_delta(&dir.path().join("w.cow"), &header).unwrap();
    let options = EngineOptions {
        factory: Arc::new(UringFactory),
        ..EngineOptions::default()
    };
    let mut engine = CowEngine::open(&dir.path().join("w.cow"), options.clone()).unwrap();
    engine.write(4096 + 512, &[9; 512]).unwrap();
    engine.discard(0, 4096).unwrap();
    engine.flush().unwrap();
    let mut buf = vec![0u8; 8192];
    engine.read(0, &mut buf).unwrap();
    assert!(buf[..4096].iter().all(|b| *b == 0));
    assert!(buf[4096..4608].iter().all(|b| *b == 0));
    assert!(buf[4608..5120].iter().all(|b| *b == 9));
    drop(engine);
    let mut engine = CowEngine::open(&dir.path().join("w.cow"), options).unwrap();
    let mut again = vec![0u8; 8192];
    engine.read(0, &mut again).unwrap();
    assert_eq!(again, buf);
}
