use std::collections::{BTreeMap, VecDeque};
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;

use agentrun_error::BoxError;
use agentrun_ublk_sys::abi::{
    UBLK_IO_OP_FLUSH, UBLK_IO_OP_READ, UBLK_IO_OP_WRITE, UBLK_IO_RES_ABORT, UBLK_IO_RES_OK,
};

use super::*;
use crate::request::BlockBacking;
use crate::shape::{DeviceShape, SECTOR};

const EIO: i32 = 5;
const EBADF: i32 = 9;
const EINVAL: i32 = 22;
pub(crate) const WAIT: Duration = Duration::from_secs(10);

/// The driver's side of a ring thread's ring: the fetches it holds, the requests it puts in
/// descriptors, each commit's result, and the completions waiting to be reaped.
#[derive(Default)]
pub(crate) struct Driver {
    /// Each held fetch's user data, by queue and tag.
    pub(crate) held: BTreeMap<(u16, u16), u64>,
    commits: Vec<(u16, u16, i32)>,
    descriptors: BTreeMap<(u16, u16), UblkIoDescriptor>,
    pub(crate) done: VecDeque<IoCompletion>,
    polls: Vec<u64>,
    /// The ring can no longer be entered.
    broken: bool,
    /// The errno the next command push answers.
    refuse_push: Option<i32>,
    /// A queue whose descriptors cannot be mapped.
    unmappable: Option<u16>,
}

#[derive(Clone, Default)]
pub(crate) struct Fake(Arc<(Mutex<Driver>, Condvar)>);

impl Fake {
    pub(crate) fn with<T>(&self, f: impl FnOnce(&mut Driver) -> T) -> T {
        let (driver, changed) = &*self.0;
        let out = f(&mut driver.lock());
        changed.notify_all();
        out
    }

    /// Waits until `ready` holds of the driver.
    pub(crate) fn wait_for<T>(
        &self,
        what: &str,
        mut ready: impl FnMut(&mut Driver) -> Option<T>,
    ) -> T {
        let (driver, changed) = &*self.0;
        let deadline = Instant::now() + WAIT;
        let mut held = driver.lock();
        loop {
            if let Some(out) = ready(&mut held) {
                return out;
            }
            assert!(Instant::now() < deadline, "waited too long for {what}");
            changed.wait_for(&mut held, Duration::from_millis(5));
        }
    }

    /// A request arrives in tag `tag` of queue `q_id`: its descriptor is written and the
    /// tag's held fetch completes.
    pub(crate) fn request(&self, q_id: u16, tag: u16, desc: UblkIoDescriptor) {
        let user_data = self.wait_for("a held fetch", |d| d.held.remove(&(q_id, tag)));
        self.with(|d| {
            d.descriptors.insert((q_id, tag), desc);
            d.done.push_back(IoCompletion {
                user_data,
                result: UBLK_IO_RES_OK,
            });
        });
    }

    /// The result of the `n`-th commit of a tag (counted from 1).
    pub(crate) fn commit(&self, q_id: u16, tag: u16, n: usize) -> i32 {
        self.wait_for("a commit", |d| {
            d.commits
                .iter()
                .filter(|(q, t, _)| (*q, *t) == (q_id, tag))
                .nth(n - 1)
                .map(|c| c.2)
        })
    }

    /// Completes a held fetch with `result` (an abort, or a failure).
    pub(crate) fn complete(&self, q_id: u16, tag: u16, result: i32) {
        let user_data = self.wait_for("a held fetch", |d| d.held.remove(&(q_id, tag)));
        self.with(|d| d.done.push_back(IoCompletion { user_data, result }));
    }

    /// The device stops: every held fetch is aborted.
    pub(crate) fn abort_all(&self, depth: u16, queues: &[u16]) {
        for &q_id in queues {
            for tag in 0..depth {
                self.complete(q_id, tag, UBLK_IO_RES_ABORT);
            }
        }
    }
}

struct FakeRing {
    fake: Fake,
    doorbell: UnixStream,
}

struct FakeDescriptors {
    fake: Fake,
    q_id: u16,
    depth: u16,
}

impl QueueRing for FakeRing {
    type Descriptors = FakeDescriptors;

    fn map_descriptors(
        &self,
        _device: &Arc<OwnedFd>,
        q_id: u16,
        depth: u16,
    ) -> io::Result<FakeDescriptors> {
        if self.fake.with(|d| d.unmappable) == Some(q_id) {
            return Err(io::Error::from_raw_os_error(EINVAL));
        }
        Ok(FakeDescriptors {
            fake: self.fake.clone(),
            q_id,
            depth,
        })
    }

    fn descriptor(descriptors: &FakeDescriptors, tag: u16) -> Option<UblkIoDescriptor> {
        if tag >= descriptors.depth {
            return None;
        }
        descriptors
            .fake
            .with(|d| d.descriptors.get(&(descriptors.q_id, tag)).copied())
    }

    fn room(&mut self) -> usize {
        64
    }

    fn push_command(
        &mut self,
        _device: &Arc<OwnedFd>,
        op: u32,
        cmd: &UblkIoCommand,
        user_data: u64,
    ) -> io::Result<()> {
        self.fake.with(|d| {
            if let Some(errno) = d.refuse_push.take() {
                return Err(io::Error::from_raw_os_error(errno));
            }
            if op == UBLK_U_IO_COMMIT_AND_FETCH_REQ {
                d.commits.push((cmd.q_id, cmd.tag, cmd.result));
            }
            d.held.insert((cmd.q_id, cmd.tag), user_data);
            Ok(())
        })
    }

    fn push_poll(&mut self, _fd: &Arc<OwnedFd>, user_data: u64) -> io::Result<()> {
        self.fake.with(|d| d.polls.push(user_data));
        Ok(())
    }

    fn submit_and_wait(&mut self, want: usize) -> io::Result<usize> {
        let (driver, changed) = &*self.fake.0;
        let deadline = Instant::now() + WAIT;
        let mut held = driver.lock();
        loop {
            if held.broken {
                return Err(io::Error::from_raw_os_error(EBADF));
            }
            if held.done.len() >= want {
                return Ok(held.done.len());
            }
            let mut bytes = [0u8; 64];
            if !held.polls.is_empty()
                && matches!(std::io::Read::read(&mut &self.doorbell, &mut bytes), Ok(n) if n > 0)
            {
                let polls: Vec<u64> = held.polls.drain(..).collect();
                held.done
                    .extend(polls.into_iter().map(|user_data| IoCompletion {
                        user_data,
                        result: 1,
                    }));
                continue;
            }
            if Instant::now() > deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            changed.wait_for(&mut held, Duration::from_millis(1));
        }
    }

    fn reap(&mut self, out: &mut Vec<IoCompletion>) {
        self.fake.with(|d| out.extend(d.done.drain(..)));
    }
}

/// A ring thread over a fake ring, woken through one end of a socket the ring polls the
/// other end of.
pub(crate) fn ring_thread(fake: &Fake) -> QueueThread {
    let (notify, poll) = UnixStream::pair().unwrap();
    notify.set_nonblocking(true).unwrap();
    poll.set_nonblocking(true).unwrap();
    let ring = FakeRing {
        fake: fake.clone(),
        doorbell: poll.try_clone().unwrap(),
    };
    QueueThread::start(
        ring,
        Arc::new(OwnedFd::from(notify)),
        Arc::new(OwnedFd::from(poll)),
        "ublk-ring-test".into(),
    )
    .unwrap()
}

const SIZE: u64 = 1 << 20;

/// A disk in memory; a read of `stuck_at` waits until the gate opens, and one of `panic_at`
/// panics.
pub(crate) struct Memory {
    data: Mutex<Vec<u8>>,
    flushes: Mutex<u32>,
    stuck_at: Option<u64>,
    gate: Mutex<bool>,
    opened: Condvar,
    panic_at: Option<u64>,
}

impl Memory {
    pub(crate) fn new() -> Self {
        Memory {
            data: Mutex::new(vec![0; SIZE as usize]),
            flushes: Mutex::new(0),
            stuck_at: None,
            gate: Mutex::new(false),
            opened: Condvar::new(),
            panic_at: None,
        }
    }

    fn open(&self) {
        *self.gate.lock() = true;
        self.opened.notify_all();
    }
}

impl BlockBacking for Memory {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        assert!(self.panic_at != Some(offset), "a backing that panics");
        if self.stuck_at == Some(offset) {
            let mut gate = self.gate.lock();
            while !*gate {
                self.opened.wait(&mut gate);
            }
        }
        let data = self.data.lock();
        let at = offset as usize;
        buf.copy_from_slice(&data[at..at + buf.len()]);
        Ok(())
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> std::result::Result<(), BoxError> {
        let at = offset as usize;
        self.data.lock()[at..at + data.len()].copy_from_slice(data);
        Ok(())
    }

    fn flush(&self) -> std::result::Result<(), BoxError> {
        *self.flushes.lock() += 1;
        Ok(())
    }
}

const SHAPE: DeviceShape = DeviceShape {
    queues: 2,
    queue_depth: 4,
    max_io_bytes: 64 << 10,
};

/// A queue's spec over a character device stood in for by a sparse file: request data moves
/// through it at each tag's user-copy offset.
fn spec(device: &Arc<OwnedFd>, q_id: u16, backend: &Arc<BackendSlot>) -> QueueSpec {
    QueueSpec {
        device: Arc::clone(device),
        dev_id: 7,
        q_id,
        shape: SHAPE,
        size: Arc::new(AtomicU64::new(SIZE)),
        backend: Arc::clone(backend),
        health: Arc::new(DeviceHealth::default()),
        clear_admin: true,
    }
}

fn char_device() -> (tempfile::NamedTempFile, Arc<OwnedFd>) {
    let file = tempfile::NamedTempFile::new().unwrap();
    let fd = Arc::new(OwnedFd::from(file.reopen().unwrap()));
    (file, fd)
}

pub(crate) fn desc(op: u8, start_sector: u64, nr_sectors: u32) -> UblkIoDescriptor {
    UblkIoDescriptor {
        op_flags: u32::from(op),
        nr_sectors,
        start_sector,
        addr: 0,
    }
}

#[test]
fn a_queue_serves_writes_and_reads_by_user_copy_and_commits_each_answer() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (file, device) = char_device();
    let memory = Arc::new(Memory::new());
    let backend = Arc::new(BackendSlot::bound(Box::new(MemoryRef(Arc::clone(&memory)))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    assert_eq!(thread.queues(), 1);

    // A write: its data waits at the tag's user-copy offset of the character device.
    let data: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
    file.as_file()
        .write_all_at(&data, user_copy_offset(0, 1))
        .unwrap();
    fake.request(0, 1, desc(UBLK_IO_OP_WRITE, 8, 8));
    assert_eq!(fake.commit(0, 1, 1), 4096);
    assert_eq!(&memory.data.lock()[4096..8192], &data[..]);

    // A read: its data goes to the tag's user-copy offset.
    fake.request(0, 2, desc(UBLK_IO_OP_READ, 8, 8));
    assert_eq!(fake.commit(0, 2, 1), 4096);
    let mut read = vec![0u8; 4096];
    file.as_file()
        .read_exact_at(&mut read, user_copy_offset(0, 2))
        .unwrap();
    assert_eq!(read, data);

    // A flush moves no data; a request past the disk is refused, and the tag serves again.
    fake.request(0, 1, desc(UBLK_IO_OP_FLUSH, 0, 0));
    assert_eq!(fake.commit(0, 1, 2), 0);
    assert_eq!(*memory.flushes.lock(), 1);
    fake.request(0, 3, desc(UBLK_IO_OP_READ, SIZE / SECTOR, 8));
    assert_eq!(fake.commit(0, 3, 1), -EINVAL);
    fake.request(0, 3, desc(UBLK_IO_OP_READ, 0, 8));
    assert_eq!(fake.commit(0, 3, 2), 4096);

    // The device stops: every fetch is aborted and the queue ends.
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
    assert_eq!(thread.queues(), 0);
    drop(thread);
}

/// The test's view of the backing the device holds.
struct MemoryRef(Arc<Memory>);

impl BlockBacking for MemoryRef {
    fn size(&self) -> u64 {
        self.0.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.0.read_at(offset, buf)
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> std::result::Result<(), BoxError> {
        self.0.write_at(offset, data)
    }

    fn flush(&self) -> std::result::Result<(), BoxError> {
        self.0.flush()
    }
}

#[test]
fn queues_of_several_devices_share_a_thread_and_go_to_the_least_loaded() {
    let fake = Fake::default();
    let threads = [ring_thread(&fake), ring_thread(&Fake::default())];
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let first = QueueThread::least_loaded(&threads).unwrap();
    let a = first.serve(spec(&device, 0, &backend)).unwrap();
    let b = first.serve(spec(&device, 1, &backend)).unwrap();
    assert_eq!(threads[0].queues(), 2);
    let next = QueueThread::least_loaded(&threads).unwrap();
    assert_eq!(next.queues(), 0);
    // Each queue ends on its own.
    fake.abort_all(SHAPE.queue_depth, &[1]);
    assert_eq!(b.join(WAIT), Some(QueueEnd::Stopped));
    assert_eq!(a.join(Duration::from_millis(20)), None);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(a.join(WAIT), Some(QueueEnd::Stopped));
    assert_eq!(threads[0].queues(), 0);
}

#[test]
fn a_failed_fetch_fails_the_queue_and_raises_the_devices_failure() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let spec = spec(&device, 0, &backend);
    let health = Arc::clone(&spec.health);
    let handle = thread.serve(spec).unwrap();
    fake.complete(0, 2, -EIO);
    for tag in [0, 1, 3] {
        fake.complete(0, tag, UBLK_IO_RES_ABORT);
    }
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Failed { errno: EIO }));
    assert!(health.failed());
}

#[test]
fn a_commit_the_ring_refuses_ends_its_tag_and_fails_the_queue() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let spec = spec(&device, 0, &backend);
    let health = Arc::clone(&spec.health);
    let handle = thread.serve(spec).unwrap();
    // Every tag is held, then the commit of tag 0's answer cannot be pushed.
    fake.wait_for("every fetch", |d| (d.held.len() == 4).then_some(()));
    fake.with(|d| d.refuse_push = Some(EBADF));
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 1));
    fake.wait_for("the failure", |_| health.failed().then_some(()));
    for tag in 1..4 {
        fake.complete(0, tag, UBLK_IO_RES_ABORT);
    }
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Failed { errno: EBADF }));
}

#[test]
fn a_backing_that_panics_is_answered_eio_and_fails_the_device() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let memory = Memory {
        panic_at: Some(0),
        ..Memory::new()
    };
    let backend = Arc::new(BackendSlot::bound(Box::new(memory)));
    let spec = spec(&device, 0, &backend);
    let health = Arc::clone(&spec.health);
    let handle = thread.serve(spec).unwrap();
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 1));
    assert_eq!(fake.commit(0, 0, 1), -EIO);
    assert!(health.failed());
    // A fenced device answers every request EIO without failing.
    backend.fence();
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 8, 1));
    assert_eq!(fake.commit(0, 1, 1), -EIO);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn a_request_held_past_the_stall_is_found() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let memory = Arc::new(Memory {
        stuck_at: Some(0),
        ..Memory::new()
    });
    let backend = Arc::new(BackendSlot::bound(Box::new(MemoryRef(Arc::clone(&memory)))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    assert!(!handle.stalled(Duration::ZERO));
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 1));
    let deadline = Instant::now() + WAIT;
    while !handle.stalled(Duration::from_millis(20)) {
        assert!(Instant::now() < deadline, "the stall was never seen");
        std::thread::sleep(Duration::from_millis(5));
    }
    memory.open();
    assert_eq!(fake.commit(0, 0, 1), 512);
    assert!(!handle.stalled(Duration::ZERO));
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn a_ring_that_cannot_be_entered_ends_every_queue() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let a = thread.serve(spec(&device, 0, &backend)).unwrap();
    let b = thread.serve(spec(&device, 1, &backend)).unwrap();
    fake.with(|d| d.broken = true);
    assert_eq!(a.join(WAIT), Some(QueueEnd::Failed { errno: EIO }));
    assert_eq!(b.join(WAIT), Some(QueueEnd::Failed { errno: EIO }));
    // The thread is gone: a new queue cannot be handed over.
    assert!(thread.serve(spec(&device, 0, &backend)).is_err());
}

#[test]
fn a_queue_whose_descriptors_cannot_be_mapped_is_refused() {
    let fake = Fake::default();
    fake.with(|d| d.unmappable = Some(1));
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let error = thread.serve(spec(&device, 1, &backend)).unwrap_err();
    assert!(error.to_string().contains("queue 1"), "{error}");
    assert_eq!(thread.queues(), 0);
    // The thread still serves other queues.
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}
