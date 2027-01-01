// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::{fs, thread};

use agentrun_cow::PositionalIo;
use agentrun_cow::delta::{DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache};
use agentrun_cow::file::{create_delta, read_header};
use vm_memory::{Bytes, GuestAddress, GuestMemoryMmap};
use vmm_sys_util::tempdir::TempDir;

use super::*;
use crate::async_io::{
    AsyncIoCompletion, AsyncIoError, AsyncIoOperation, GuestMemoryTarget, OwnedIoBuffer,
};
use crate::disk_file::{DiskSize, MetadataSync};

const SIZE: u64 = 4 << 20;

/// The byte each byte of block `block` of the base holds.
fn base_byte(block: u64) -> u8 {
    (block * 7 + 0x11) as u8
}

/// A base of `SIZE` bytes, a writer over it, and the drive's link to the
/// writer.
struct Drive {
    _dir: TempDir,
    link: PathBuf,
}

fn drive() -> Drive {
    let dir = TempDir::new_with_prefix("/tmp/ch-local-cow").unwrap();
    let base: Vec<u8> = (0..SIZE / BLOCK)
        .flat_map(|block| vec![base_byte(block); BLOCK as usize])
        .collect();
    fs::write(dir.as_path().join("base.raw"), base).unwrap();
    let header = DeltaHeader {
        size: SIZE,
        sealed: false,
        parent_kind: ParentKind::RawFile,
        parent_name: "base.raw".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    };
    create_delta(&dir.as_path().join("drive-0.cow"), &header).unwrap();
    let link = dir.as_path().join("drive-0");
    symlink("drive-0.cow", &link).unwrap();
    Drive { _dir: dir, link }
}

fn options(path: &Path) -> DiskOpenOptions<'_> {
    DiskOpenOptions {
        path,
        readonly: false,
        direct: false,
        sparse: true,
        backing_files: true,
        disable_io_uring: false,
        disable_aio: false,
    }
}

fn queue(disk: &LocalCowDisk) -> Box<dyn AsyncIo> {
    disk.create_async_io(128).unwrap()
}

/// Dispatches what `io` admitted and takes the one completion.
fn complete(io: &mut dyn AsyncIo) -> AsyncIoCompletion {
    io.dispatch();
    let completion = next(io);
    assert!(io.next_completed_request().is_none());
    completion
}

/// The next completion, waited for on the queue's notifier as the device does.
fn next(io: &mut dyn AsyncIo) -> AsyncIoCompletion {
    loop {
        let mut wait = libc::pollfd {
            fd: io.notifier().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one pollfd of this frame.
        assert_eq!(unsafe { libc::poll(&raw mut wait, 1, 10_000) }, 1);
        io.notifier().read().unwrap();
        if let Some(completion) = io.next_completed_request() {
            // What is left is still to be woken for.
            io.notifier().write(1).unwrap();
            return completion;
        }
    }
}

/// The result of a write: a refused one answers -1.
fn write(io: &mut dyn AsyncIo, offset: u64, data: Vec<u8>) -> i32 {
    let op = AsyncIoOperation::write_from_vec(offset as i64, OwnedIoBuffer::from_vec(data), 1);
    if io.submit_data_operation(op).is_err() {
        assert!(io.next_completed_request().is_none());
        return -1;
    }
    complete(io).result
}

fn read(io: &mut dyn AsyncIo, offset: u64, len: usize) -> Vec<u8> {
    let op = AsyncIoOperation::read_to_vec(offset as i64, OwnedIoBuffer::from_vec(vec![0; len]), 2);
    io.submit_data_operation(op).unwrap();
    let completion = complete(io);
    assert_eq!(completion.result, len as i32);
    completion.buffer.unwrap().as_slice().to_vec()
}

#[test]
fn a_drive_refuses_what_a_delta_does_not_take() {
    let drive = drive();
    let refusals: [fn(&mut DiskOpenOptions<'_>); 4] = [
        |o| o.readonly = true,
        |o| o.direct = true,
        |o| o.disable_io_uring = true,
        |o| o.backing_files = false,
    ];
    for refuse in refusals {
        let mut options = options(&drive.link);
        refuse(&mut options);
        let error = LocalCowDisk::open(&options).unwrap_err();
        assert_eq!(error.kind(), BlockErrorKind::UnsupportedFeature);
    }
    // Nothing above opened the writer: it opens now.
    LocalCowDisk::open(&options(&drive.link)).unwrap();
}

#[test]
fn a_second_drive_over_one_writer_is_refused() {
    let drive = drive();
    let _first = LocalCowDisk::open(&options(&drive.link)).unwrap();
    LocalCowDisk::open(&options(&drive.link)).unwrap_err();
}

#[test]
fn writes_land_in_the_writer_and_reads_follow_the_chain() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    assert_eq!(disk.logical_size().unwrap(), SIZE);
    let mut io = queue(&disk);

    assert_eq!(read(io.as_mut(), 0, 8192), {
        let mut v = vec![base_byte(0); 4096];
        v.extend(vec![base_byte(1); 4096]);
        v
    });
    // A whole block, then a sector inside another.
    assert_eq!(write(io.as_mut(), 4096, vec![0xaa; 4096]), 4096);
    assert_eq!(write(io.as_mut(), 8192 + 512, vec![0xbb; 512]), 512);
    let back = read(io.as_mut(), 4096, 8192);
    assert!(back[..4096].iter().all(|b| *b == 0xaa));
    assert!(back[4096..4608].iter().all(|b| *b == base_byte(2)));
    assert!(back[4608..5120].iter().all(|b| *b == 0xbb));
    assert!(back[5120..].iter().all(|b| *b == base_byte(2)));

    // Another queue serves the same image.
    let mut other = queue(&disk);
    assert_eq!(read(other.as_mut(), 4096, 4096), vec![0xaa; 4096]);
}

#[test]
fn guest_memory_segments_move_in_place() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut io = queue(&disk);
    let mem = Arc::new(GuestMemoryMmap::<()>::from_ranges(&[(GuestAddress(0), 0x10000)]).unwrap());
    mem.write_slice(&[0x11; 4096], GuestAddress(0x1000))
        .unwrap();
    mem.write_slice(&[0x22; 2048], GuestAddress(0x8000))
        .unwrap();
    let segments = [(GuestAddress(0x1000), 4096), (GuestAddress(0x8000), 2048)];
    let target = GuestMemoryTarget::new(Arc::clone(&mem), &segments).unwrap();
    io.submit_data_operation(AsyncIoOperation::write_from_memory(0, target, 3))
        .unwrap();
    assert_eq!(complete(io.as_mut()).result, 6144);

    let target = GuestMemoryTarget::new(Arc::clone(&mem), &[(GuestAddress(0x4000), 6144)]).unwrap();
    io.submit_data_operation(AsyncIoOperation::read_to_memory(0, target, 4))
        .unwrap();
    assert_eq!(complete(io.as_mut()).result, 6144);
    let mut back = vec![0u8; 6144];
    mem.read_slice(&mut back, GuestAddress(0x4000)).unwrap();
    assert!(back[..4096].iter().all(|b| *b == 0x11));
    assert!(back[4096..].iter().all(|b| *b == 0x22));
    // The rest of the second block is still the base's.
    assert_eq!(read(io.as_mut(), 6144, 2048), vec![base_byte(1); 2048]);
}

#[test]
fn zeros_and_discards_read_as_zero_and_flushes_complete() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut io = queue(&disk);
    io.punch_hole(0, 8192, 5).unwrap();
    let completion = complete(io.as_mut());
    assert_eq!((completion.user_data, completion.result), (5, 0));
    io.write_zeroes(3 * 4096 + 512, 1024, 6).unwrap();
    assert_eq!(complete(io.as_mut()).result, 0);
    assert_eq!(read(io.as_mut(), 0, 8192), vec![0; 8192]);
    let back = read(io.as_mut(), 3 * 4096, 4096);
    assert!(back[..512].iter().all(|b| *b == base_byte(3)));
    assert!(back[512..1536].iter().all(|b| *b == 0));
    assert!(back[1536..].iter().all(|b| *b == base_byte(3)));

    io.fsync(Some(7)).unwrap();
    let completion = complete(io.as_mut());
    assert_eq!((completion.user_data, completion.result), (7, 0));
    io.fsync(None).unwrap();
}

#[test]
fn requests_that_overlap_run_in_the_order_they_were_admitted() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut io = queue(&disk);
    let data = |byte| OwnedIoBuffer::from_vec(vec![byte; 4096]);
    io.submit_data_operation(AsyncIoOperation::write_from_vec(0, data(1), 10))
        .unwrap();
    io.punch_hole(0, 4096, 11).unwrap();
    io.submit_data_operation(AsyncIoOperation::write_from_vec(4096, data(2), 12))
        .unwrap();
    io.fsync(Some(13)).unwrap();
    // Nothing runs before the dispatch.
    assert!(io.next_completed_request().is_none());
    io.dispatch();
    let order: Vec<u64> = (0..4).map(|_| next(io.as_mut()).user_data).collect();
    let place = |id| order.iter().position(|seen| *seen == id).unwrap();
    assert!(place(10) < place(11), "{order:?}");
    assert!(order.contains(&12) && order.contains(&13), "{order:?}");
    assert_eq!(read(io.as_mut(), 0, 4096), vec![0; 4096]);
    assert_eq!(read(io.as_mut(), 4096, 4096), vec![2; 4096]);
}

/// Writes of every block of the disk in flight at once, their memory kept
/// until each ended; the queue is dropped with some of them unfinished.
#[test]
fn a_queue_runs_its_requests_at_once_and_ends_them_before_it_goes() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut io = queue(&disk);
    let blocks = QUEUE_SLOTS as u64;
    for round in 0..4u8 {
        for block in 0..blocks {
            let data = OwnedIoBuffer::from_vec(vec![round ^ block as u8; 4096]);
            let op = AsyncIoOperation::write_from_vec((block * BLOCK) as i64, data, block);
            io.submit_data_operation(op).unwrap();
        }
        assert!(!io.has_room());
        io.dispatch();
        let mut ended: Vec<u64> = (0..blocks)
            .map(|_| {
                let completion = next(io.as_mut());
                assert_eq!(completion.result, 4096);
                completion.user_data
            })
            .collect();
        ended.sort_unstable();
        assert_eq!(ended, (0..blocks).collect::<Vec<u64>>());
    }
    for block in 0..blocks {
        let data = OwnedIoBuffer::from_vec(vec![0x5a; 4096]);
        let op = AsyncIoOperation::write_from_vec((block * BLOCK) as i64, data, block);
        io.submit_data_operation(op).unwrap();
    }
    io.dispatch();
    drop(io);
    let mut other = queue(&disk);
    for block in [0, 77, blocks - 1] {
        assert_eq!(read(other.as_mut(), block * BLOCK, 4096), vec![0x5a; 4096]);
    }
}

#[test]
fn a_full_queue_answers_would_block_until_a_completion_is_taken() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut io = queue(&disk);
    for user_data in 0..QUEUE_SLOTS as u64 {
        assert!(io.has_room());
        io.fsync(Some(user_data)).unwrap();
    }
    assert!(!io.has_room());
    match io.fsync(Some(1000)) {
        Err(AsyncIoError::Fsync(e)) => assert_eq!(e.kind(), io::ErrorKind::WouldBlock),
        other => panic!("expected WouldBlock, got {other:?}"),
    }
    io.dispatch();
    // Completed and not taken, every slot is still held.
    assert!(!io.has_room());
    io.next_completed_request().unwrap();
    assert!(io.has_room());
}

#[test]
fn a_request_above_64_mib_is_refused() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut io = queue(&disk);
    let big = OwnedIoBuffer::from_vec(vec![0; MAX_REQUEST + 512]);
    match io.submit_data_operation(AsyncIoOperation::read_to_vec(0, big, 1)) {
        Err(AsyncIoError::ReadVectored(e)) => {
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(io.next_completed_request().is_none());
}

#[test]
fn a_request_past_the_disk_fails_alone() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut io = queue(&disk);
    assert!(write(io.as_mut(), SIZE, vec![1; 4096]) < 0);
    assert_eq!(write(io.as_mut(), 0, vec![1; 4096]), 4096);
    disk.sync_metadata().unwrap();
}

#[test]
fn the_ring_depth_is_1_to_128() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    for depth in [0, 129] {
        let Err(_) = disk.create_async_io(depth) else {
            panic!("a ring {depth} deep was taken");
        };
    }
    disk.create_async_io(1).unwrap();
}

#[test]
fn each_queue_attaches_one_engine_to_the_drive() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    assert_eq!(disk.shared.anchor().engines(), 1);
    let first = queue(&disk);
    let second = queue(&disk);
    assert_eq!(disk.shared.anchor().engines(), 3);
    drop((first, second));
    assert_eq!(disk.shared.anchor().engines(), 1);
}

#[test]
fn a_failed_engine_fails_the_metadata_sync() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    disk.sync_metadata().unwrap();
    disk.shared.fail();
    let error = disk.sync_metadata().unwrap_err();
    let chain = format!("{:?}", error.source_ref());
    assert!(chain.contains("Local COW I/O failed"), "{chain}");
}

/// A parked queue worker: at each wake it serves the drive's updates, until
/// it is stopped; it hands its queue back.
struct Parked {
    thread: thread::JoinHandle<Box<dyn AsyncIo>>,
    stop: Arc<AtomicBool>,
}

impl Parked {
    fn new(io: Box<dyn AsyncIo>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            let mut io = io;
            while !stopped.load(Ordering::SeqCst) {
                thread::park();
                io.parked();
            }
            io
        });
        Parked { thread, stop }
    }

    fn resume(self) -> Box<dyn AsyncIo> {
        self.stop.store(true, Ordering::SeqCst);
        self.thread.thread().unpark();
        self.thread.join().unwrap()
    }
}

fn wake(workers: &[Parked]) -> impl Fn() + '_ {
    move || {
        for worker in workers {
            worker.thread.thread().unpark();
        }
    }
}

fn sealed(path: &Path) -> bool {
    read_header(&PositionalIo::new(fs::File::open(path).unwrap()))
        .unwrap()
        .sealed
}

/// Creates the child `drive-0.1.cow` over the writer and returns its path.
fn child(drive: &Drive) -> PathBuf {
    let dir = drive.link.parent().unwrap();
    let header = DeltaHeader {
        size: SIZE,
        sealed: false,
        parent_kind: ParentKind::SealedDelta,
        parent_name: "drive-0.cow".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    };
    let path = dir.join("drive-0.1.cow");
    create_delta(&path, &header).unwrap();
    path
}

#[test]
fn a_seal_joins_every_parked_queue_and_the_drive_applies_it() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut first = queue(&disk);
    assert_eq!(write(first.as_mut(), 0, vec![0xcc; 4096]), 4096);
    let workers = [Parked::new(first), Parked::new(queue(&disk))];
    disk.update(&DriveChange::Seal, &wake(&workers), JOIN_BOUND)
        .unwrap();
    let writer = drive.link.parent().unwrap().join("drive-0.cow");
    assert!(sealed(&writer));
    // A second seal of an unchanged writer writes nothing and succeeds.
    disk.update(&DriveChange::Seal, &wake(&workers), JOIN_BOUND)
        .unwrap();
    let [mut first, mut second] = workers.map(Parked::resume);
    // A sealed writer takes no write; it still reads.
    assert!(write(first.as_mut(), 4096, vec![1; 4096]) < 0);
    assert_eq!(read(second.as_mut(), 0, 4096), vec![0xcc; 4096]);
}

#[test]
fn a_switch_moves_every_queue_to_the_child() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut first = queue(&disk);
    assert_eq!(write(first.as_mut(), 0, vec![0xcc; 4096]), 4096);
    let child = child(&drive);
    let workers = [Parked::new(first), Parked::new(queue(&disk))];
    disk.update(
        &DriveChange::Switch(child.clone()),
        &wake(&workers),
        JOIN_BOUND,
    )
    .unwrap();
    let [mut first, mut second] = workers.map(Parked::resume);
    assert!(sealed(&drive.link.parent().unwrap().join("drive-0.cow")));
    assert!(!sealed(&child));
    // Both queues write the child and read the sealed writer below it.
    assert_eq!(write(first.as_mut(), 4096, vec![0xdd; 4096]), 4096);
    assert_eq!(write(second.as_mut(), 8192, vec![0xee; 4096]), 4096);
    let back = read(second.as_mut(), 0, 3 * 4096);
    assert!(back[..4096].iter().all(|b| *b == 0xcc));
    assert!(back[4096..8192].iter().all(|b| *b == 0xdd));
    assert!(back[8192..].iter().all(|b| *b == 0xee));
    assert_eq!(
        read(first.as_mut(), 3 * 4096, 4096),
        vec![base_byte(3); 4096]
    );
}

#[test]
fn a_queue_that_holds_a_request_refuses_the_update() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let mut held = queue(&disk);
    held.fsync(Some(1)).unwrap();
    let workers = [Parked::new(held), Parked::new(queue(&disk))];
    let why = disk
        .update(&DriveChange::Seal, &wake(&workers), JOIN_BOUND)
        .unwrap_err();
    assert!(why.contains("holds 1 requests"), "{why}");
    let writer = drive.link.parent().unwrap().join("drive-0.cow");
    assert!(!sealed(&writer));
    let [mut held, other] = workers.map(Parked::resume);
    // Once its request is answered and taken, the update goes through.
    held.dispatch();
    held.next_completed_request().unwrap();
    let workers = [Parked::new(held), Parked::new(other)];
    disk.update(&DriveChange::Seal, &wake(&workers), JOIN_BOUND)
        .unwrap();
    assert!(sealed(&writer));
    drop(workers.map(Parked::resume));
}

#[test]
fn a_queue_that_does_not_join_withdraws_the_update() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    // This queue's worker never wakes to join.
    let asleep = queue(&disk);
    let workers = [Parked::new(queue(&disk))];
    let why = disk
        .update(
            &DriveChange::Seal,
            &wake(&workers),
            Duration::from_millis(200),
        )
        .unwrap_err();
    assert!(why.contains("1 of 2 queues joined"), "{why}");
    let writer = drive.link.parent().unwrap().join("drive-0.cow");
    assert!(!sealed(&writer));
    // Woken, both queues serve the next update.
    let workers = [workers.into_iter().next().unwrap(), Parked::new(asleep)];
    disk.update(&DriveChange::Seal, &wake(&workers), JOIN_BOUND)
        .unwrap();
    assert!(sealed(&writer));
    drop(workers.map(Parked::resume));
}

#[test]
fn a_child_that_is_not_over_the_writer_is_refused() {
    let drive = drive();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let workers = [Parked::new(queue(&disk))];
    let dir = drive.link.parent().unwrap();
    let elsewhere = dir.join("drive-0.9.cow");
    create_delta(
        &elsewhere,
        &DeltaHeader {
            size: SIZE,
            sealed: false,
            parent_kind: ParentKind::RawFile,
            parent_name: "base.raw".to_owned(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::Direct,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        },
    )
    .unwrap();
    disk.update(&DriveChange::Switch(elsewhere), &wake(&workers), JOIN_BOUND)
        .unwrap_err();
    assert!(!sealed(&dir.join("drive-0.cow")));
    let [mut io] = workers.map(Parked::resume);
    assert_eq!(write(io.as_mut(), 0, vec![1; 4096]), 4096);
}

#[test]
fn the_descriptor_and_the_allocation_follow_the_writer() {
    use std::os::linux::fs::MetadataExt as _;

    use crate::disk_file::{DiskFd, PhysicalSize};

    let drive = drive();
    let dir = drive.link.parent().unwrap().to_path_buf();
    let disk = LocalCowDisk::open(&options(&drive.link)).unwrap();
    let inode = |disk: &LocalCowDisk| {
        let fd = disk.fd().as_raw_fd();
        fs::metadata(format!("/proc/self/fd/{fd}"))
            .unwrap()
            .st_ino()
    };
    assert_eq!(
        inode(&disk),
        fs::metadata(dir.join("drive-0.cow")).unwrap().st_ino()
    );
    let mut io = queue(&disk);
    assert_eq!(write(io.as_mut(), 0, vec![7; 1 << 20]), 1 << 20);
    assert!(disk.physical_size().unwrap() >= 1 << 20);

    let child = child(&drive);
    let workers = [Parked::new(io)];
    disk.update(
        &DriveChange::Switch(child.clone()),
        &wake(&workers),
        JOIN_BOUND,
    )
    .unwrap();
    drop(workers.map(Parked::resume));
    assert_eq!(inode(&disk), fs::metadata(&child).unwrap().st_ino());
    // The child holds nothing yet: only its header and map are allocated.
    assert!(disk.physical_size().unwrap() < 1 << 20);
    // The drive holds no descriptor of the writer it left but the one the
    // chain reads it by.
    let left = fs::metadata(dir.join("drive-0.cow")).unwrap().st_ino();
    let open: usize = fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|entry| fs::metadata(entry.unwrap().path()).ok())
        .filter(|meta| meta.st_ino() == left)
        .count();
    assert!(open <= 2, "{open} descriptors of the left writer");
}
