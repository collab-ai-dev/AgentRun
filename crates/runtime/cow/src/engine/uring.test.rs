//! Linux only, as the module: `io_uring` exists only there.

use std::io::IoSlice;
use std::os::unix::fs::FileExt;

use super::*;
use crate::delta::{DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache};
use crate::engine::{CowEngine, EngineOptions, Segment};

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

fn segment(bytes: &mut [u8]) -> [Segment; 1] {
    [Segment::new(bytes.as_mut_ptr(), bytes.len())]
}

fn readable(ring: &Ring) -> bool {
    let mut count = [0u8; 8];
    rustix::io::read(ring.notifier().unwrap(), &mut count).is_ok()
}

#[test]
fn a_ring_takes_what_was_pushed_with_one_entry_into_the_kernel() {
    let (_dir, file, io) = io(1 << 20);
    let mut ring = Ring::new().unwrap();
    let mut buffers: Vec<Vec<u8>> = (0..RING_DEPTH).map(|i| vec![i as u8; 4096]).collect();
    let lists: Vec<[Segment; 1]> = buffers.iter_mut().map(|b| segment(b)).collect();
    for (i, list) in lists.iter().enumerate() {
        // SAFETY: the buffers and the lists live to the end of the test, which waits for every
        // operation.
        #[allow(unsafe_code)]
        unsafe {
            ring.push(Op {
                user: i as u64,
                io: &io,
                offset: i as u64 * 4096,
                kind: OpKind::Write(Segments::of(list)),
                again: i == 5,
            });
        }
    }
    // A timer waits for an entry of its own, which a full ring has once it was entered.
    ring.push_timer(1_000, Duration::from_micros(50));
    assert_eq!(ring.untaken(), RING_DEPTH as usize + 1);
    assert!(!readable(&ring));
    let mut done = Vec::new();
    while done.len() < RING_DEPTH as usize + 1 {
        ring.enter(Wait::One).unwrap();
        ring.reap(&mut done);
    }
    assert!(readable(&ring));
    assert_eq!(ring.untaken(), 0);
    let first = ring.counts();
    assert_eq!(first.operations, u64::from(RING_DEPTH) + 1);
    assert_eq!(first.enters, 2, "the operations, then the timer");
    for completion in done.iter().filter(|c| c.user < 1_000) {
        assert_eq!(completion.result.as_ref().unwrap(), &4096);
    }
    let mut back = [0u8; 4096];
    file.read_exact_at(&mut back, 77 * 4096).unwrap();
    assert!(back.iter().all(|b| *b == 77));
}

#[test]
fn a_ring_gathers_and_scatters() {
    let (_dir, _file, io) = io(1 << 20);
    let mut ring = Ring::new().unwrap();
    let (head, tail) = (vec![1u8; 1000], vec![2u8; 3096]);
    let from = [
        Segment::of(&IoSlice::new(&head)),
        Segment::of(&IoSlice::new(&tail)),
    ];
    let mut into = vec![0u8; 4096];
    let (left, right) = into.split_at_mut(4000);
    let back = [
        Segment::new(left.as_mut_ptr(), left.len()),
        Segment::new(right.as_mut_ptr(), right.len()),
    ];
    for kind in [
        OpKind::Write(Segments::of(&from)),
        OpKind::Read(Segments::of(&back)),
    ] {
        // SAFETY: as above.
        #[allow(unsafe_code)]
        unsafe {
            ring.push(Op {
                user: 1,
                io: &io,
                offset: 8192,
                kind,
                again: false,
            });
        }
        let mut done = Vec::new();
        while done.is_empty() {
            ring.enter(Wait::One).unwrap();
            ring.reap(&mut done);
        }
        assert_eq!(done[0].result.as_ref().unwrap(), &4096);
    }
    assert!(into[..1000].iter().all(|b| *b == 1));
    assert!(into[1000..].iter().all(|b| *b == 2));
}

#[test]
fn a_wait_with_a_bound_ends_without_a_completion() {
    let mut ring = Ring::new().unwrap();
    let begun = Instant::now();
    ring.enter(Wait::OneWithin(Duration::from_millis(20)))
        .unwrap();
    assert!(begun.elapsed() >= Duration::from_millis(15));
    let mut done = Vec::new();
    ring.reap(&mut done);
    assert!(done.is_empty());
}

/// What the kernel never took is given back, and a ring that gave it back never runs it.
#[test]
fn an_abandoned_ring_runs_nothing_that_it_gave_back() {
    let (_dir, file, io) = io(1 << 20);
    let mut ring = Ring::new().unwrap();
    let mut bytes = [9u8; 4096];
    let list = segment(&mut bytes);
    // SAFETY: as above.
    #[allow(unsafe_code)]
    unsafe {
        ring.push(Op {
            user: 3,
            io: &io,
            offset: 0,
            kind: OpKind::Write(Segments::of(&list)),
            again: false,
        });
    }
    ring.push_timer(4, Duration::from_micros(20));
    assert_eq!(ring.abandon(), [3, 4]);
    ring.enter(Wait::No).unwrap();
    ring.enter(Wait::OneWithin(Duration::from_millis(5)))
        .unwrap();
    drop(ring);
    let mut back = [1u8; 4096];
    file.read_exact_at(&mut back, 0).unwrap();
    assert!(back.iter().all(|b| *b == 0));
}
