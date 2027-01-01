use std::collections::{BTreeMap, BTreeSet, VecDeque};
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
const EBUSY: i32 = 16;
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
    pub(crate) broken: bool,
    /// The spare ring can no longer be entered either.
    spare_broken: bool,
    /// The tags whose held fetch came over the spare ring, and the completions there.
    on_spare: BTreeSet<(u16, u16)>,
    spare_done: VecDeque<IoCompletion>,
    /// The errnos that the next entries of the ring answer.
    pub(crate) faults: VecDeque<i32>,
    /// Whether the thread waits in its ring.
    waits: bool,
    /// Whether the thread panics as it takes the next completions.
    pub(crate) panics: bool,
    /// The rings that were closed, and those that forgot what they had queued.
    pub(crate) closed: usize,
    forgot: usize,
    /// The errno the next command push answers, after as many pushes that are taken.
    refuse_push: Option<i32>,
    refuse_after: usize,
    /// The submissions that fit before the ring is full, if bounded.
    capacity: Option<usize>,
    /// Submissions queued since the ring was last entered.
    pending: usize,
    /// The most that were queued at an entry of the ring.
    most_pending: usize,
}

impl Driver {
    /// A held fetch completes in the ring that it came over.
    fn completed(&mut self, tag: (u16, u16), user_data: u64, result: i32) {
        let ring = if self.on_spare.remove(&tag) {
            &mut self.spare_done
        } else {
            &mut self.done
        };
        ring.push_back(IoCompletion { user_data, result });
    }
}

/// What the threads that map descriptors do, apart from the driver: a queue is mapped by whoever
/// starts it, which may hold the driver meanwhile.
#[derive(Default)]
struct Maps {
    /// A queue whose descriptors cannot be mapped.
    unmappable: Option<u16>,
    /// The threads that mapped a queue's descriptors, and those that unmapped them.
    mapped_on: Vec<Option<String>>,
    unmapped_on: Vec<Option<String>>,
}

#[derive(Clone, Default)]
pub(crate) struct Fake(Arc<(Mutex<Driver>, Condvar)>, Arc<Mutex<Maps>>);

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
            d.completed((q_id, tag), user_data, UBLK_IO_RES_OK);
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
        self.with(|d| d.completed((q_id, tag), user_data, result));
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
    is_spare: bool,
}

struct FakeDescriptors {
    fake: Fake,
    q_id: u16,
    depth: u16,
}

impl Descriptors for FakeDescriptors {
    fn get(&self, tag: u16) -> Option<UblkIoDescriptor> {
        if tag >= self.depth {
            return None;
        }
        self.fake
            .with(|d| d.descriptors.get(&(self.q_id, tag)).copied())
    }
}

impl Drop for FakeDescriptors {
    fn drop(&mut self) {
        let named = std::thread::current().name().map(str::to_owned);
        self.fake.1.lock().unmapped_on.push(named);
    }
}

impl QueueRing for FakeRing {
    fn maps(&self) -> MapDescriptors {
        let fake = self.fake.clone();
        Box::new(move |_device, q_id, depth| {
            let mut maps = fake.1.lock();
            if maps.unmappable == Some(q_id) {
                return Err(io::Error::from_raw_os_error(EINVAL));
            }
            let named = std::thread::current().name().map(str::to_owned);
            maps.mapped_on.push(named);
            Ok(Box::new(FakeDescriptors {
                fake: fake.clone(),
                q_id,
                depth,
            }))
        })
    }

    fn room(&mut self) -> usize {
        self.fake
            .with(|d| d.capacity.map_or(64, |c| c.saturating_sub(d.pending)))
    }

    fn queued(&mut self) -> usize {
        let is_spare = self.is_spare;
        self.fake.with(|d| if is_spare { 0 } else { d.pending })
    }

    fn push_command(
        &mut self,
        _device: &Arc<OwnedFd>,
        op: u32,
        cmd: &UblkIoCommand,
        user_data: u64,
    ) -> io::Result<()> {
        let is_spare = self.is_spare;
        self.fake.with(|d| {
            let tag = (cmd.q_id, cmd.tag);
            if is_spare {
                // The driver takes an answer only for a request that it handed out.
                if d.held.contains_key(&tag) {
                    let result = -EBUSY;
                    d.spare_done.push_back(IoCompletion { user_data, result });
                } else {
                    d.commits.push((cmd.q_id, cmd.tag, cmd.result));
                    d.held.insert(tag, user_data);
                    d.on_spare.insert(tag);
                }
                return Ok(());
            }
            if d.refuse_push.is_some() && d.refuse_after > 0 {
                d.refuse_after -= 1;
            } else if let Some(errno) = d.refuse_push.take() {
                return Err(io::Error::from_raw_os_error(errno));
            }
            if d.capacity.is_some_and(|c| d.pending >= c) {
                return Err(io::Error::from_raw_os_error(EBUSY));
            }
            d.pending += 1;
            if op == UBLK_U_IO_COMMIT_AND_FETCH_REQ {
                d.commits.push((cmd.q_id, cmd.tag, cmd.result));
            }
            d.held.insert((cmd.q_id, cmd.tag), user_data);
            Ok(())
        })
    }

    fn push_poll(&mut self, _fd: &Arc<OwnedFd>, user_data: u64) -> io::Result<()> {
        self.fake.with(|d| {
            if d.capacity.is_some_and(|c| d.pending >= c) {
                return Err(io::Error::from_raw_os_error(EBUSY));
            }
            d.pending += 1;
            d.polls.push(user_data);
            Ok(())
        })
    }

    fn submit_and_wait(&mut self, want: usize) -> io::Result<usize> {
        let (driver, changed) = &*self.fake.0;
        let deadline = Instant::now() + WAIT;
        let mut held = driver.lock();
        if self.is_spare {
            return if held.spare_broken {
                Err(io::Error::from_raw_os_error(EBADF))
            } else {
                Ok(held.spare_done.len())
            };
        }
        if let Some(errno) = held.faults.pop_front() {
            return Err(io::Error::from_raw_os_error(errno));
        }
        held.most_pending = held.most_pending.max(held.pending);
        held.pending = 0;
        held.waits = want > 0;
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
        if self.is_spare {
            self.fake.with(|d| out.extend(d.spare_done.drain(..)));
            return;
        }
        let panics = self.fake.with(|d| {
            d.waits = false;
            out.extend(d.done.drain(..));
            std::mem::take(&mut d.panics)
        });
        assert!(!panics, "the test ends the ring thread");
    }

    fn has_overflowed(&mut self) -> bool {
        false
    }

    fn forget_queued(&mut self) {
        self.fake.with(|d| {
            d.pending = 0;
            d.forgot += 1;
        });
    }
}

impl Drop for FakeRing {
    fn drop(&mut self) {
        self.fake.with(|d| d.closed += 1);
    }
}

/// A ring thread over a fake ring, woken through one end of a socket the ring polls the
/// other end of.
pub(crate) fn ring_thread(fake: &Fake) -> QueueThread {
    ring_thread_on(fake, ReadPool::start(4).unwrap())
}

/// A ring thread over a fake ring that hands its reads to `pool`.
pub(crate) fn ring_thread_on(fake: &Fake, pool: Arc<ReadPool>) -> QueueThread {
    let (notify, poll) = UnixStream::pair().unwrap();
    notify.set_nonblocking(true).unwrap();
    poll.set_nonblocking(true).unwrap();
    let ring = |is_spare| FakeRing {
        fake: fake.clone(),
        doorbell: poll.try_clone().unwrap(),
        is_spare,
    };
    QueueThread::start(
        ring(false),
        ring(true),
        Arc::new(OwnedFd::from(notify)),
        Arc::new(OwnedFd::from(poll)),
        "ublk-ring-test".into(),
        pool,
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

pub(crate) const SHAPE: DeviceShape = DeviceShape {
    queues: 2,
    queue_depth: 4,
    max_io_bytes: 64 << 10,
};

/// A queue's spec over a character device stood in for by a sparse file: request data moves
/// through it at each tag's user-copy offset.
pub(crate) fn spec(device: &Arc<OwnedFd>, q_id: u16, backend: &Arc<BackendSlot>) -> QueueSpec {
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

pub(crate) fn char_device() -> (tempfile::NamedTempFile, Arc<OwnedFd>) {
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
fn queues_of_several_devices_share_a_thread() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let a = thread.serve(spec(&device, 0, &backend)).unwrap();
    let b = thread.serve(spec(&device, 1, &backend)).unwrap();
    assert_eq!(thread.queues(), 2);
    // Each queue ends on its own.
    fake.abort_all(SHAPE.queue_depth, &[1]);
    assert_eq!(b.join(WAIT), Some(QueueEnd::Stopped));
    assert_eq!(a.join(Duration::from_millis(20)), None);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(a.join(WAIT), Some(QueueEnd::Stopped));
    assert_eq!(thread.queues(), 0);
}

#[test]
fn a_thread_that_still_serves_a_queue_is_not_waited_for() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    assert_eq!(thread.queues(), 1);
    // The device stays started, so its queue does not end: a drop that waited for the thread
    // would never return.
    let (dropped, done) = mpsc::channel();
    let dropping = std::thread::spawn(move || {
        drop(thread);
        let _ = dropped.send(());
    });
    assert!(
        done.recv_timeout(WAIT).is_ok(),
        "the drop waits for a thread that serves a queue"
    );
    dropping.join().unwrap();
    // The thread serves on, and ends with its queue.
    assert_eq!(handle.join(Duration::from_millis(20)), None);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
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
    assert!(health.reason().is_some());
}

#[test]
fn a_queue_that_the_driver_ends_fails_its_device_unless_it_is_stopped() {
    static LOCAL: UblkMetrics = UblkMetrics::new();
    let fake = Fake::default();
    let thread = ring_thread_on(&fake, ReadPool::start_counted(4, &LOCAL).unwrap());
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let failures = Failures::default();
    let told = Arc::new(AtomicUsize::new(0));
    let telling = Arc::clone(&told);
    failures.tell(Box::new(move || {
        telling.fetch_add(1, Ordering::SeqCst);
    }));
    let end = |stops: bool| {
        let health = Arc::new(DeviceHealth::telling(&failures));
        let handle = thread
            .serve(QueueSpec {
                health: Arc::clone(&health),
                ..spec(&device, 0, &backend)
            })
            .unwrap();
        if stops {
            health.stops();
        }
        fake.abort_all(SHAPE.queue_depth, &[0]);
        assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
        health.reason().map(str::to_owned)
    };
    assert_eq!(end(true), None);
    assert_eq!(LOCAL.queues_ended_unasked(), 0);
    let reason = end(false).unwrap();
    assert!(reason.contains("queue 0"), "{reason}");
    assert_eq!(LOCAL.queues_ended_unasked(), 1);
    assert_eq!(told.load(Ordering::SeqCst), 1, "told as it happens");
}

#[test]
fn a_device_tells_its_failure_once_and_keeps_the_first_reason() {
    let failures = Failures::default();
    let health = DeviceHealth::telling(&failures);
    let told = Arc::new(AtomicUsize::new(0));
    let telling = Arc::clone(&told);
    failures.tell(Box::new(move || {
        telling.fetch_add(1, Ordering::SeqCst);
    }));
    let failed = crate::METRICS.devices_failed(DeviceFailure::Driver);
    health.fail(DeviceFailure::Driver, "the first");
    health.fail(DeviceFailure::Panic, "the second");
    assert!(crate::METRICS.devices_failed(DeviceFailure::Driver) > failed);
    assert_eq!(health.reason(), Some("the first"));
    assert_eq!(told.load(Ordering::SeqCst), 1);
}

#[test]
fn a_queue_with_many_requests_holds_up_none_with_one() {
    let done = |queue: u32, tag: u16| IoCompletion {
        user_data: command_token(queue, tag),
        result: UBLK_IO_RES_OK,
    };
    let mut completions: Vec<IoCompletion> = (0..100).map(|tag| done(0, tag)).collect();
    completions.push(done(3, 7));
    completions.push(IoCompletion {
        user_data: WAKE,
        result: 1,
    });
    in_turns(&mut completions);
    let place = |user_data: u64| {
        let found = completions.iter().position(|c| c.user_data == user_data);
        found.unwrap()
    };
    assert_eq!(completions.len(), 102);
    assert_eq!(place(command_token(3, 7)), QUEUE_TURN as usize);
    assert_eq!(place(WAKE), QUEUE_TURN as usize + 1);
    // Each queue keeps its own order.
    let first: Vec<u64> = (completions.iter())
        .map(|c| c.user_data)
        .filter(|token| *token != WAKE && split_token(*token).0 == 0)
        .collect();
    assert_eq!(
        first,
        Vec::from_iter((0..100).map(|tag| command_token(0, tag)))
    );
}

#[test]
fn the_answers_of_a_long_batch_reach_the_driver_while_it_is_served() {
    const DEPTH: u16 = 128;
    let fake = Fake::default();
    fake.with(|d| d.capacity = Some(usize::from(DEPTH)));
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let gated = Gated::new(&[], true);
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(gated))));
    let handle = thread
        .serve(QueueSpec {
            shape: DeviceShape {
                queue_depth: DEPTH,
                ..SHAPE
            },
            ..spec(&device, 0, &backend)
        })
        .unwrap();
    let all = usize::from(DEPTH);
    fake.wait_for("every fetch", |d| (d.held.len() == all).then_some(()));
    fake.with(|d| {
        d.most_pending = 0;
        for tag in 0..DEPTH {
            let user_data = d.held.remove(&(0, tag)).unwrap();
            d.descriptors.insert((0, tag), desc(UBLK_IO_OP_FLUSH, 0, 0));
            d.done.push_back(IoCompletion {
                user_data,
                result: UBLK_IO_RES_OK,
            });
        }
    });
    for tag in 0..DEPTH {
        assert_eq!(fake.commit(0, tag, 1), 0);
    }
    fake.wait_for("the last entry", |d| (d.pending == 0).then_some(()));
    let most = fake.with(|d| d.most_pending);
    // The poll of the wake descriptor may be one of them.
    assert!(most <= COMMITS_TOGETHER + 1, "{most} waited together");
    fake.abort_all(DEPTH, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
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
    fake.wait_for("the failure", |_| health.reason().map(drop));
    for tag in 1..4 {
        fake.complete(0, tag, UBLK_IO_RES_ABORT);
    }
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Failed { errno: EBADF }));
}

/// A queue the driver takes only a part of fails its start. The rest of it ends with the device's
/// stop, and nothing of it stays on the thread, which serves the next queue.
#[test]
fn a_queue_that_is_armed_in_part_leaves_nothing_behind() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    fake.with(|d| (d.refuse_push, d.refuse_after) = (Some(EINVAL), 2));
    assert!(thread.serve(spec(&device, 0, &backend)).is_err());
    assert_eq!(thread.queues(), 1, "the driver holds two of its fetches");
    for tag in 0..2 {
        fake.complete(0, tag, UBLK_IO_RES_ABORT);
    }
    fake.wait_for("its end", |_| (thread.queues() == 0).then_some(()));
    // One of which the driver took nothing goes at once.
    fake.with(|d| d.refuse_push = Some(EINVAL));
    assert!(thread.serve(spec(&device, 1, &backend)).is_err());
    fake.wait_for("its end", |_| (thread.queues() == 0).then_some(()));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

/// A map or an unmap waits for locks that the whole process shares: the ring thread makes neither.
#[test]
fn a_ring_thread_maps_and_unmaps_nothing() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
    let here = std::thread::current().name().map(str::to_owned);
    let maps = fake.1.lock();
    assert_eq!(maps.mapped_on, [here]);
    assert_eq!(maps.unmapped_on, [Some("ublk-close".to_owned())]);
}

/// Large answers reach the driver a few at a time: a small one among them waits for no more than
/// what one entry carries.
#[test]
fn the_answers_of_large_reads_are_handed_over_before_many_are_copied() {
    const DEPTH: u16 = 16;
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(Gated::new(
        &[],
        true,
    )))));
    let mut spec = spec(&device, 0, &backend);
    spec.shape.queue_depth = DEPTH;
    let handle = thread.serve(spec).unwrap();
    fake.wait_for("every fetch", |d| {
        (d.held.len() == usize::from(DEPTH)).then_some(())
    });
    let length = SHAPE.max_io_bytes;
    fake.with(|d| {
        d.most_pending = 0;
        for tag in 0..DEPTH {
            let read = desc(UBLK_IO_OP_READ, 0, length / SECTOR as u32);
            d.descriptors.insert((0, tag), read);
            let user_data = d.held.remove(&(0, tag)).unwrap();
            let result = UBLK_IO_RES_OK;
            d.done.push_back(IoCompletion { user_data, result });
        }
    });
    for tag in 0..DEPTH {
        assert_eq!(fake.commit(0, tag, 1), length as i32);
    }
    fake.wait_for("the last entry", |d| (d.pending == 0).then_some(()));
    let most = fake.with(|d| d.most_pending);
    let together = COPIED_TOGETHER / length as usize;
    assert!(most <= together + 1, "{most} waited together");
    fake.abort_all(DEPTH, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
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
    assert!(health.reason().is_some());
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

/// A device stops once each request that the driver handed out has an answer, and its queues are
/// joined after the stop. So the requests of a broken ring are answered before that.
#[test]
fn a_broken_ring_s_requests_are_refused_until_the_queue_is_joined() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let memory = Arc::new(Memory {
        stuck_at: Some(0),
        ..Memory::new()
    });
    let backend = Arc::new(BackendSlot::bound(Box::new(MemoryRef(Arc::clone(&memory)))));
    let specs = [0, 1].map(|q_id| spec(&device, q_id, &backend));
    let health = Arc::clone(&specs[0].health);
    let queues = specs.map(|spec| thread.serve(spec).unwrap());
    // One request waits for its bytes as the ring breaks, and the thread never hears of another.
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 0, 1));
    fake.with(|d| d.broken = true);
    fake.request(1, 2, desc(UBLK_IO_OP_WRITE, 8, 1));
    assert_eq!(fake.commit(0, 1, 1), -EIO);
    assert_eq!(fake.commit(1, 2, 1), -EIO);
    assert!(health.reason().is_some());
    assert!(!thread.is_alive());
    // The guests go on asking until their devices are stopped.
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 8, 1));
    fake.request(1, 3, desc(UBLK_IO_OP_READ, 8, 1));
    assert_eq!(fake.commit(0, 1, 2), -EIO);
    assert_eq!(fake.commit(1, 3, 1), -EIO);
    assert_eq!(fake.with(|d| (d.forgot, d.closed)), (1, 0));

    // A queue ends as it is joined, and the rings with the last one.
    assert_eq!(queues[0].join(WAIT), Some(QueueEnd::Failed { errno: EIO }));
    assert_eq!(thread.queues(), 1);
    fake.request(1, 0, desc(UBLK_IO_OP_READ, 8, 1));
    assert_eq!(fake.commit(1, 0, 1), -EIO);
    assert_eq!(queues[1].join(WAIT), Some(QueueEnd::Failed { errno: EIO }));
    fake.wait_for("both rings' close", |d| (d.closed == 2).then_some(()));
    assert_eq!(Arc::strong_count(&device), 1);
    memory.open();
}

#[test]
fn a_thread_whose_two_rings_break_closes_them_and_ends_its_queues() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let specs = [0, 1].map(|q_id| spec(&device, q_id, &backend));
    let healths = specs.each_ref().map(|spec| Arc::clone(&spec.health));
    let queues = specs.map(|spec| thread.serve(spec).unwrap());
    assert!(thread.is_alive());
    fake.with(|d| (d.broken, d.spare_broken) = (true, true));
    // An older driver takes the requests back as the rings close, and nobody joins before that.
    fake.wait_for("both rings' close", |d| (d.closed == 2).then_some(()));
    for (queue, health) in queues.iter().zip(&healths) {
        assert_eq!(queue.join(WAIT), Some(QueueEnd::Failed { errno: EIO }));
        assert!(
            health
                .reason()
                .is_some_and(|reason| reason.contains("ring failed"))
        );
    }
    // The thread is gone: a new queue cannot be handed over.
    assert!(!thread.is_alive());
    assert!(thread.serve(spec(&device, 0, &backend)).is_err());
    assert_eq!(thread.queues(), 0);
}

#[test]
fn a_queue_whose_fetches_are_refused_keeps_neither_its_device_nor_its_place() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let other = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.wait_for("every fetch", |d| (d.held.len() == 4).then_some(()));
    fake.with(|d| d.faults.push_back(rustix::io::Errno::BADF.raw_os_error()));
    assert!(thread.serve(spec(&device, 1, &backend)).is_err());
    assert_eq!(other.join(WAIT), Some(QueueEnd::Failed { errno: EIO }));
    // The device can be deleted: its removal waits for every descriptor of it.
    let deadline = Instant::now() + WAIT;
    while thread.queues() > 0 || Arc::strong_count(&device) > 1 {
        assert!(Instant::now() < deadline, "the queue keeps its device");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_ring_thread_that_panics_fails_its_devices() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let spec = spec(&device, 0, &backend);
    let health = Arc::clone(&spec.health);
    let queue = thread.serve(spec).unwrap();
    fake.with(|d| d.panics = true);
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 1));
    assert_eq!(queue.join(WAIT), Some(QueueEnd::Failed { errno: EIO }));
    assert!(
        health
            .reason()
            .is_some_and(|reason| reason.contains("panicked"))
    );
    assert!(!thread.is_alive());
}

#[test]
fn an_error_that_goes_away_costs_no_queue() {
    static LOCAL: UblkMetrics = UblkMetrics::new();
    let fake = Fake::default();
    let thread = ring_thread_on(&fake, ReadPool::start_counted(1, &LOCAL).unwrap());
    let (_file, device) = char_device();
    let backend = Arc::new(BackendSlot::bound(Box::new(Memory::new())));
    let spec = spec(&device, 0, &backend);
    let health = Arc::clone(&spec.health);
    // As the queue is armed, and as it waits for its requests.
    let (again, busy) = (
        rustix::io::Errno::AGAIN.raw_os_error(),
        rustix::io::Errno::BUSY.raw_os_error(),
    );
    fake.with(|d| d.faults.extend([again, again]));
    let queue = thread.serve(spec).unwrap();
    fake.wait_for("every fetch", |d| (d.held.len() == 4).then_some(()));
    fake.with(|d| d.faults.extend([again, busy, again]));
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 1));
    assert_eq!(fake.commit(0, 0, 1), 512);
    fake.wait_for("the entries", |d| {
        (d.faults.is_empty() && d.waits && d.done.is_empty()).then_some(())
    });
    // A full submission queue, and the kernel takes nothing as an answer is to be handed over.
    fake.with(|d| {
        d.capacity = Some(1);
        d.pending = 1;
        d.faults.extend([again, again]);
    });
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 0, 1));
    assert_eq!(fake.commit(0, 1, 1), 512, "the answer reaches the driver");
    fake.with(|d| d.capacity = None);
    assert!(health.reason().is_none() && thread.is_alive());
    assert_eq!(LOCAL.enter_retries_of(crate::metrics::EnterRetry::Again), 6);
    assert_eq!(LOCAL.enter_retries_of(crate::metrics::EnterRetry::Busy), 1);
    assert_eq!(LOCAL.ring_threads_ended(), 0);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(queue.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn a_queue_whose_descriptors_cannot_be_mapped_is_refused() {
    let fake = Fake::default();
    fake.1.lock().unmappable = Some(1);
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

/// A disk in memory whose reads of a gated offset wait until that gate opens; others are
/// answered at once, on the ring thread where `inline`. Each read notes its offset and thread.
struct Gated {
    data: Vec<u8>,
    gates: Mutex<std::collections::HashMap<u64, bool>>,
    opened: Condvar,
    inline: bool,
    reads: Mutex<Vec<(u64, String)>>,
    waiting: AtomicUsize,
}

impl Gated {
    fn new(gated: &[u64], inline: bool) -> Arc<Self> {
        Arc::new(Gated {
            data: (0..SIZE).map(|i| (i % 253) as u8).collect(),
            gates: Mutex::new(gated.iter().map(|&at| (at, false)).collect()),
            opened: Condvar::new(),
            inline,
            reads: Mutex::new(Vec::new()),
            waiting: AtomicUsize::new(0),
        })
    }

    fn open(&self, at: u64) {
        self.gates.lock().insert(at, true);
        self.opened.notify_all();
    }

    fn note(&self, offset: u64) {
        let name = std::thread::current().name().unwrap_or("").to_owned();
        self.reads.lock().push((offset, name));
    }

    fn bytes(&self, offset: u64, len: usize) -> Vec<u8> {
        self.data[offset as usize..offset as usize + len].to_vec()
    }
}

struct GatedRef(Arc<Gated>);

impl BlockBacking for GatedRef {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.0.note(offset);
        let mut gates = self.0.gates.lock();
        if gates.contains_key(&offset) {
            self.0.waiting.fetch_add(1, Ordering::SeqCst);
            while gates.get(&offset) == Some(&false) {
                self.0.opened.wait(&mut gates);
            }
        }
        drop(gates);
        buf.copy_from_slice(&self.0.data[offset as usize..offset as usize + buf.len()]);
        Ok(())
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        if !self.0.inline || self.0.gates.lock().contains_key(&offset) {
            return Ok(false);
        }
        self.0.note(offset);
        buf.copy_from_slice(&self.0.data[offset as usize..offset as usize + buf.len()]);
        Ok(true)
    }
}

fn read_back(file: &tempfile::NamedTempFile, q_id: u16, tag: u16, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    file.as_file()
        .read_exact_at(&mut out, user_copy_offset(q_id, tag))
        .unwrap();
    out
}

#[test]
fn a_read_that_waits_holds_up_no_other_request_of_its_queue_or_thread() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (file, device) = char_device();
    let gated = Gated::new(&[0], true);
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(Arc::clone(&gated)))));
    let a = thread.serve(spec(&device, 0, &backend)).unwrap();
    let b = thread.serve(spec(&device, 1, &backend)).unwrap();
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 8));
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 8, 8));
    fake.request(1, 0, desc(UBLK_IO_OP_READ, 16, 8));
    assert_eq!(fake.commit(0, 1, 1), 4096);
    assert_eq!(fake.commit(1, 0, 1), 4096);
    assert_eq!(read_back(&file, 0, 1, 4096), gated.bytes(4096, 4096));
    assert_eq!(read_back(&file, 1, 0, 4096), gated.bytes(8192, 4096));
    // The read that waited is answered once its bytes are there.
    assert!(a.stalled(Duration::ZERO));
    gated.open(0);
    assert_eq!(fake.commit(0, 0, 1), 4096);
    assert_eq!(read_back(&file, 0, 0, 4096), gated.bytes(0, 4096));
    fake.abort_all(SHAPE.queue_depth, &[0, 1]);
    assert_eq!(a.join(WAIT), Some(QueueEnd::Stopped));
    assert_eq!(b.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn a_read_the_backing_holds_is_answered_on_the_ring_thread() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let gated = Gated::new(&[], true);
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(Arc::clone(&gated)))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.request(0, 2, desc(UBLK_IO_OP_READ, 24, 8));
    assert_eq!(fake.commit(0, 2, 1), 4096);
    assert_eq!(
        *gated.reads.lock(),
        vec![(24 * 512, "ublk-ring-test".to_owned())]
    );
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn reads_that_wait_are_read_at_once_on_the_pool() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let gated = Gated::new(&[0, 4096, 8192], false);
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(Arc::clone(&gated)))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    for tag in 0..3u16 {
        fake.request(0, tag, desc(UBLK_IO_OP_READ, u64::from(tag) * 8, 8));
    }
    // All three wait together, each on a pool thread.
    let deadline = Instant::now() + WAIT;
    while gated.waiting.load(Ordering::SeqCst) < 3 {
        assert!(Instant::now() < deadline, "the reads were not read at once");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        gated
            .reads
            .lock()
            .iter()
            .all(|(_, name)| name.starts_with("ublk-io-"))
    );
    for at in [8192, 0, 4096] {
        gated.open(at);
    }
    for tag in 0..3u16 {
        assert_eq!(fake.commit(0, tag, 1), 4096);
    }
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn the_stall_mark_follows_the_oldest_held_request() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let gated = Gated::new(&[0, 4096], false);
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(Arc::clone(&gated)))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    let stall = Duration::from_millis(400);
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 8));
    std::thread::sleep(Duration::from_millis(500));
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 8, 8));
    assert!(handle.stalled(stall));
    // The oldest is answered: the mark moves to the younger request.
    gated.open(0);
    assert_eq!(fake.commit(0, 0, 1), 4096);
    assert!(!handle.stalled(stall), "the mark stayed on the oldest");
    assert!(handle.stalled(Duration::ZERO));
    gated.open(4096);
    assert_eq!(fake.commit(0, 1, 1), 4096);
    assert!(!handle.stalled(Duration::ZERO));
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn a_pooled_answer_wakes_its_ring_thread_after_a_full_submission_queue() {
    let fake = Fake::default();
    // One submission fills the ring.
    fake.with(|d| d.capacity = Some(1));
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let gated = Gated::new(&[0, 4096], false);
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(Arc::clone(&gated)))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 8));
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 8, 8));
    let deadline = Instant::now() + WAIT;
    while gated.waiting.load(Ordering::SeqCst) < 2 {
        assert!(
            Instant::now() < deadline,
            "the reads never reached the pool"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    // The first answer's commit fills the submission queue after the thread took its wake.
    gated.open(0);
    assert_eq!(fake.commit(0, 0, 1), 4096);
    // The second answer must still wake the thread.
    gated.open(4096);
    assert_eq!(fake.commit(0, 1, 1), 4096);
    fake.with(|d| d.capacity = None);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn a_small_read_that_arrived_behind_large_ones_in_one_batch_is_answered_first() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    let gated = Gated::new(&[], true);
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(Arc::clone(&gated)))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.wait_for("every fetch", |d| (d.held.len() == 4).then_some(()));
    // Two large reads (64 KiB, above half the largest transfer) and then a small one, in one
    // batch.
    fake.with(|d| {
        for (tag, desc) in [
            (0u16, desc(UBLK_IO_OP_READ, 0, 128)),
            (1, desc(UBLK_IO_OP_READ, 128, 128)),
            (2, desc(UBLK_IO_OP_READ, 512, 8)),
        ] {
            let user_data = d.held.remove(&(0, tag)).unwrap();
            d.descriptors.insert((0, tag), desc);
            d.done.push_back(IoCompletion {
                user_data,
                result: UBLK_IO_RES_OK,
            });
        }
    });
    for tag in 0..3 {
        assert!(fake.commit(0, tag, 1) > 0);
    }
    let order: Vec<u64> = gated.reads.lock().iter().map(|(at, _)| *at).collect();
    assert_eq!(order, vec![512 * 512, 0, 128 * 512]);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

/// A backing whose reads that wait are started detached: each waits, holding no thread, until
/// the test answers it.
struct Detaching {
    started: Mutex<Vec<(u64, usize, Option<Detached>)>>,
    refuse: bool,
    panic: bool,
}

struct DetachingRef(Arc<Detaching>);

impl BlockBacking for DetachingRef {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        buf.fill((offset / 512) as u8);
        Ok(())
    }

    fn read_detached(&self, offset: u64, length: usize, done: Detached) -> Handed {
        assert!(!self.0.panic, "a backing that panics while handing off");
        if self.0.refuse {
            return Handed::NotStarted(done);
        }
        self.0.started.lock().push((offset, length, Some(done)));
        Handed::Started
    }
}

#[test]
fn detached_reads_are_answered_when_finished_and_eio_when_dropped() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (file, device) = char_device();
    let detaching = Arc::new(Detaching {
        started: Mutex::new(Vec::new()),
        refuse: false,
        panic: false,
    });
    let backend = Arc::new(BackendSlot::bound(Box::new(DetachingRef(Arc::clone(
        &detaching,
    )))));
    let spec = spec(&device, 0, &backend);
    let health = Arc::clone(&spec.health);
    let handle = thread.serve(spec).unwrap();
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 8, 8));
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 16, 8));
    fake.wait_for("two hand-offs", |_| {
        (detaching.started.lock().len() == 2).then_some(())
    });
    let (first, second) = {
        let mut started = detaching.started.lock();
        let second = started[1].2.take().unwrap();
        let first = started[0].2.take().unwrap();
        (first, second)
    };
    // Answered from another thread, its buffer lent from the ring thread's spares.
    std::thread::spawn(move || {
        let mut buf = first.buffer(4096);
        buf.fill(0xab);
        first.finish(buf, Ok(()));
    })
    .join()
    .unwrap();
    assert_eq!(fake.commit(0, 0, 1), 4096);
    assert_eq!(read_back(&file, 0, 0, 4096), vec![0xab; 4096]);
    // Dropped unanswered: EIO, and the device has not failed.
    drop(second);
    assert_eq!(fake.commit(0, 1, 1), -EIO);
    assert!(health.reason().is_none());
    // Dropped by a panic of the task that reads it: the device has.
    fake.request(0, 2, desc(UBLK_IO_OP_READ, 0, 8));
    let third = fake.wait_for("the third read", |_| {
        let mut started = detaching.started.lock();
        started.get_mut(2).and_then(|read| read.2.take())
    });
    let panicked = std::thread::spawn(move || {
        let _third = third;
        panic!("the backing's task panics");
    });
    assert!(panicked.join().is_err());
    assert_eq!(fake.commit(0, 2, 1), -EIO);
    assert!(health.reason().is_some_and(|why| why.contains("panicked")));
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn a_hand_off_the_backing_refuses_goes_to_the_pool_and_one_that_panics_answers_eio() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (file, device) = char_device();
    let refusing = Arc::new(Detaching {
        started: Mutex::new(Vec::new()),
        refuse: true,
        panic: false,
    });
    let backend = Arc::new(BackendSlot::bound(Box::new(DetachingRef(refusing))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.request(0, 3, desc(UBLK_IO_OP_READ, 40, 8));
    assert_eq!(fake.commit(0, 3, 1), 4096);
    assert_eq!(read_back(&file, 0, 3, 4096), vec![40; 4096]);

    let panicking = Arc::new(Detaching {
        started: Mutex::new(Vec::new()),
        refuse: false,
        panic: true,
    });
    backend.bind(Box::new(DetachingRef(panicking)));
    fake.request(0, 2, desc(UBLK_IO_OP_READ, 48, 8));
    assert_eq!(fake.commit(0, 2, 1), -EIO);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

/// A backing that looks at each read it hands back, and counts the reads it reads.
struct Inspecting {
    inspected: Arc<std::sync::atomic::AtomicU64>,
    read: Arc<std::sync::atomic::AtomicU64>,
}

impl BlockBacking for Inspecting {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.read.fetch_add(1, Ordering::SeqCst);
        buf.fill((offset / 512) as u8);
        Ok(())
    }

    fn read_detached(&self, _offset: u64, _length: usize, done: Detached) -> Handed {
        let inspected = Arc::clone(&self.inspected);
        let done = done.inspect(move |_| {
            inspected.fetch_add(1, Ordering::SeqCst);
        });
        Handed::NotStarted(done)
    }
}

#[test]
fn a_read_its_backing_gives_back_runs_no_inspection() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (file, device) = char_device();
    let (inspected, read) = (
        Arc::new(std::sync::atomic::AtomicU64::new(0)),
        Arc::new(std::sync::atomic::AtomicU64::new(0)),
    );
    let backend = Arc::new(BackendSlot::bound(Box::new(Inspecting {
        inspected: Arc::clone(&inspected),
        read: Arc::clone(&read),
    })));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 24, 8));
    assert_eq!(fake.commit(0, 0, 1), 4096);
    assert_eq!(read_back(&file, 0, 0, 4096), vec![24; 4096]);
    assert_eq!(read.load(Ordering::SeqCst), 1, "the pool read it once");
    assert_eq!(
        inspected.load(Ordering::SeqCst),
        0,
        "a read given back is counted where it is read, not by the looks on its way"
    );
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

#[test]
fn a_read_answered_on_the_ring_thread_and_one_handed_to_the_pool_are_counted_by_path_and_step() {
    let fake = Fake::default();
    let thread = ring_thread(&fake);
    let (_file, device) = char_device();
    // The first page is held; the rest waits and goes to the pool.
    let gated = Gated::new(&[4096], true);
    let backend = Arc::new(BackendSlot::bound(Box::new(GatedRef(Arc::clone(&gated)))));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    let before = (
        METRICS.reads_of(ReadPath::Ring),
        METRICS.reads_of(ReadPath::RingThenPool),
        METRICS.steps_of(ReadStep::Ring).0,
        METRICS.steps_of(ReadStep::Commit).0,
        METRICS.busy_of(ThreadKind::Ring),
    );
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 0, 8));
    assert_eq!(fake.commit(0, 0, 1), 4096);
    // Other tests count here too: each of these grows by this read at least.
    assert!(METRICS.reads_of(ReadPath::Ring) > before.0);
    assert!(METRICS.steps_of(ReadStep::Ring).0 > before.2);
    assert!(METRICS.steps_of(ReadStep::Commit).0 > before.3);

    gated.open(4096);
    fake.request(0, 1, desc(UBLK_IO_OP_READ, 8, 8));
    assert_eq!(fake.commit(0, 1, 1), 4096);
    assert!(METRICS.reads_of(ReadPath::RingThenPool) > before.1);
    assert!(METRICS.steps_of(ReadStep::Back).0 > 0);
    assert!(
        METRICS.busy_of(ThreadKind::Ring) > before.4,
        "the ring thread's busy time grows while it serves"
    );
    assert!(METRICS.busy_of(ThreadKind::Pool) > 0);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

/// A backing that holds nothing on the ring thread and takes `delay` over each read.
struct Slow {
    delay: Duration,
}

impl BlockBacking for Slow {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        std::thread::sleep(self.delay);
        buf.fill((offset / 512) as u8);
        Ok(())
    }
}

#[test]
fn a_pooled_read_records_its_wait_and_its_pool_step_apart() {
    static LOCAL: UblkMetrics = UblkMetrics::new();
    let fake = Fake::default();
    let thread = ring_thread_on(&fake, ReadPool::start_counted(1, &LOCAL).unwrap());
    let (file, device) = char_device();
    let delay = Duration::from_millis(5);
    let backend = Arc::new(BackendSlot::bound(Box::new(Slow { delay })));
    let handle = thread.serve(spec(&device, 0, &backend)).unwrap();
    fake.request(0, 0, desc(UBLK_IO_OP_READ, 16, 8));
    assert_eq!(fake.commit(0, 0, 1), 4096);
    assert_eq!(read_back(&file, 0, 0, 4096), vec![16; 4096]);

    // Tried on the ring thread, declined, read on the pool.
    assert_eq!(LOCAL.reads_of(ReadPath::RingThenPool), 1);
    let (steps, nanos) = LOCAL.steps_of(ReadStep::Pool);
    assert_eq!(steps, 1);
    assert!(
        nanos >= delay.as_nanos() as u64,
        "the pool step is the read on the pool thread: {nanos} ns"
    );
    assert_eq!(LOCAL.pool_waits(), 1, "its wait for a pool thread, apart");
    assert_eq!(
        LOCAL.steps_of(ReadStep::Ring),
        (0, 0),
        "a declined ring try is no ring step"
    );
    assert_eq!(LOCAL.steps_of(ReadStep::Back).0, 1);
    fake.abort_all(SHAPE.queue_depth, &[0]);
    assert_eq!(handle.join(WAIT), Some(QueueEnd::Stopped));
}

/// Waits until the threads of `kind` counted in `metrics` are `threads`.
fn wait_for_threads(metrics: &UblkMetrics, kind: ThreadKind, threads: i64) {
    let deadline = Instant::now() + WAIT;
    while metrics.threads_of(kind) != threads {
        assert!(
            Instant::now() < deadline,
            "{kind:?} threads stayed at {}, not {threads}",
            metrics.threads_of(kind)
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_thread_gauges_fall_as_threads_end() {
    static LOCAL: UblkMetrics = UblkMetrics::new();
    let pool = ReadPool::start_counted(3, &LOCAL).unwrap();
    assert_eq!(LOCAL.threads_of(ThreadKind::Pool), 3);
    let first = ring_thread_on(&Fake::default(), Arc::clone(&pool));
    let second = ring_thread_on(&Fake::default(), Arc::clone(&pool));
    assert_eq!(LOCAL.threads_of(ThreadKind::Ring), 2);

    // A ring thread is counted out as its drop joins it.
    drop(first);
    assert_eq!(LOCAL.threads_of(ThreadKind::Ring), 1);
    drop(second);
    assert_eq!(LOCAL.threads_of(ThreadKind::Ring), 0);

    // The pool's threads end on their own once the last holder lets the pool go.
    drop(pool);
    wait_for_threads(&LOCAL, ThreadKind::Pool, 0);
}

/// A backing whose reads each wait at `meeting` until as many reads have arrived as it counts.
struct Meeting(Arc<std::sync::Barrier>);

impl BlockBacking for Meeting {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.0.wait();
        buf.fill((offset / 512) as u8);
        Ok(())
    }
}

#[test]
fn the_pool_serves_jobs_on_every_thread() {
    static LOCAL: UblkMetrics = UblkMetrics::new();
    let pool = ReadPool::start_counted(4, &LOCAL).unwrap();
    let slot = BackendSlot::bound(Box::new(Meeting(Arc::new(std::sync::Barrier::new(4)))));
    let (answers, answered) = mpsc::channel();
    for n in 0..4u64 {
        let answers = answers.clone();
        pool.submit(PoolJob {
            bound: slot.current().unwrap(),
            offset: n * 4096,
            length: 4096,
            done: Detached::new(move |buf, read| {
                let _ = answers.send((buf, read.is_ok()));
            }),
            queued: Instant::now(),
        });
    }
    // Each read waits for the other three: all four are answered only if they run at once.
    let mut firsts: Vec<u8> = (0..4)
        .map(|_| {
            let (buf, read) = answered.recv_timeout(WAIT).unwrap();
            assert!(read);
            assert_eq!(buf.len(), 4096);
            buf[0]
        })
        .collect();
    firsts.sort_unstable();
    assert_eq!(firsts, [0, 8, 16, 24]);
    assert_eq!(LOCAL.steps_of(ReadStep::Pool).0, 4);

    drop(pool);
    wait_for_threads(&LOCAL, ThreadKind::Pool, 0);
}
