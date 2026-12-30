//! The requests of devices over the kernel's driver, all of them served by one ring thread and
//! two pool threads.
//!
//! Linux only: the driver is the kernel's. The tests need it and root, and pass without them,
//! saying so.

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use agentrun_ublk::{ControlCommands, ControlThread, DiskShape, ServedDevice};
use rustix::thread::{CpuSet, sched_getaffinity};

use support::{AFTER, BLOCK, BLOCKS, Board, Guest, Host, PANICS, WAITS, disk, pattern, within};

/// The bound of what waits for nothing.
const SOON: Duration = Duration::from_secs(5);

/// A guest's read of the block at `offset`.
fn block(device: &ServedDevice, offset: u64) -> Guest {
    Guest::reads(&device.block_path(), offset, BLOCK, 1, None)
}

/// Whether a guest reads the block at `offset` as the disk has it.
fn serves(device: &ServedDevice, offset: u64) -> bool {
    block(device, offset).bytes().unwrap() == pattern(offset, BLOCK)
}

/// Reads that wait - one that holds no thread, one that holds a pool thread - cost no other read
/// its answer, from whichever processor and so from whichever queue it comes; four queues are on
/// the only ring thread.
#[test]
fn a_read_that_waits_holds_up_no_other_one() {
    let Some(host) = Host::open() else { return };
    let board = Board::default();
    let device = host.start(disk(4, true), board.clone());
    assert_eq!(host.rings.queues(), [4]);
    let mut waiting = [WAITS, BLOCKS].map(|at| block(&device, at));
    assert!(within(SOON, || board.waiting() == 1 && board.holding() == 1));

    const PART: usize = 128 << 10;
    let allowed = sched_getaffinity(None).unwrap();
    let processors = (0..CpuSet::MAX_CPU).filter(|cpu| allowed.is_set(*cpu));
    let readers: Vec<_> = (0u64..)
        .zip(processors.take(8))
        .map(|(n, cpu)| {
            let path = device.block_path();
            let at = n * 16 * PART as u64;
            thread::spawn(move || {
                let read = Guest::reads(&path, at, PART, 16, Some(cpu)).bytes();
                assert!(read.unwrap() == pattern(at, 16 * PART));
            })
        })
        .collect();
    assert!(within(SOON, || readers.iter().all(|r| r.is_finished())));
    for reader in readers {
        reader.join().unwrap();
    }
    assert!(waiting.iter_mut().all(Guest::waits));

    board.let_go();
    for (reader, at) in waiting.into_iter().zip([WAITS, BLOCKS]) {
        assert!(reader.bytes().unwrap() == pattern(at, BLOCK));
    }
    assert!(!device.failed(), "{:?}", device.failure());
    host.stop(device);
}

/// A read whose backing panics is answered an error, the device says why it failed and goes away
/// at once, and the next device is served by the same threads.
#[test]
fn a_panic_costs_its_read_and_its_device() {
    let Some(host) = Host::open() else { return };
    let device = host.start(disk(2, true), Board::default());
    let refused = block(&device, PANICS).bytes().unwrap_err();
    assert!(refused.contains("Input/output error"), "{refused}");
    assert!(within(SOON, || device.failed()));
    assert!(device.failure().unwrap().contains("panicked"));
    let report = host.stop(device);
    assert!(
        report.stop + report.join + report.delete < SOON,
        "{report:?}"
    );

    let next = host.start(disk(2, true), Board::default());
    assert!(serves(&next, 0));
    assert!(!next.failed());
    host.stop(next);
}

/// A stop waits for the read in flight, which gets its bytes.
#[test]
fn a_stop_waits_for_the_read_in_flight() {
    let Some(host) = Host::open() else { return };
    let board = Board::default();
    let device = host.start(disk(2, true), board.clone());
    let mut reader = block(&device, WAITS);
    assert!(within(SOON, || board.waiting() == 1));
    let report = thread::scope(|scope| {
        let stopping = scope.spawn(|| host.stop(device));
        thread::sleep(Duration::from_millis(300));
        assert!(!stopping.is_finished() && reader.waits());
        board.let_go();
        stopping.join().unwrap()
    });
    assert!(
        report.stop >= Duration::from_millis(250),
        "the stop waited: {report:?}"
    );
    assert!(reader.bytes().unwrap() == pattern(WAITS, BLOCK));
}

/// A device that something else on the host stops says so once, gives those that have it open no
/// more bytes, and can still be deleted; the next device serves.
#[test]
fn a_device_stopped_from_outside_tells_of_it() {
    let Some(host) = Host::open() else { return };
    let told = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&told);
    host.rings.failures().tell(Box::new(move || {
        counted.fetch_add(1, Ordering::Relaxed);
    }));
    let device = host.start(disk(2, true), Board::default());
    let members = [(); 2].map(|()| Guest::holds(&device.block_path()));
    assert!(serves(&device, 0));

    let other = ControlThread::spawn(None).unwrap();
    other.stop(device.dev_id()).unwrap();
    assert!(within(SOON, || device.failed()));
    eprintln!("stopped from outside: {}", device.failure().unwrap());
    for member in members {
        // The disk is gone: a read of it fails, or finds its end at once.
        assert!(member.bytes().map_or(true, |read| read.is_empty()));
    }
    host.stop(device);
    assert_eq!(told.load(Ordering::Relaxed), 1);

    let next = host.start(disk(2, true), Board::default());
    assert!(serves(&next, 0));
    host.stop(next);
}

/// A start waits for no read of the disk: what a backing answers late holds up no start.
#[test]
fn a_start_reads_nothing_of_the_disk() {
    let Some(host) = Host::open() else { return };
    let board = Board::closed();
    let late = {
        let board = board.clone();
        let (started, start) = std::sync::mpsc::channel::<()>();
        let watch = thread::spawn(move || {
            let late = start.recv_timeout(SOON).is_err();
            board.let_go();
            late
        });
        (started, watch)
    };
    let device = host.start(disk(2, true), board);
    let (started, watch) = late;
    let _ = started.send(());
    assert!(!watch.join().unwrap(), "the start waited for a read");
    host.stop(device);
}

/// A started device grows where the driver can do it, and is left as it is where it cannot.
#[test]
fn a_started_device_grows_where_the_driver_can() {
    let Some(host) = Host::open() else { return };
    let half = DiskShape {
        size: WAITS,
        ..disk(2, true)
    };
    let mut device = host.start(half, Board::open());
    let bytes = || {
        let sectors = std::fs::read_to_string(format!(
            "/sys/block/{}/size",
            device.block_path().trim_start_matches("/dev/")
        ));
        sectors.unwrap().trim().parse::<u64>().unwrap() * 512
    };
    assert_eq!(bytes(), WAITS);
    device.backend().fence();
    let grown = device.resize(&host.control, 2 * WAITS);
    device.backend().bind(Box::new(Board::open()));
    if host.caps.update_size {
        grown.unwrap();
        assert!(serves(&device, AFTER));
    } else {
        eprintln!("the driver resizes no device: {}", grown.unwrap_err());
        assert_eq!(device.disk().size, WAITS);
    }
    assert!(serves(&device, 0));
    host.stop(device);
}
