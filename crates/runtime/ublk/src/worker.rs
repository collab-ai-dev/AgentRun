//! A ring thread: one `io_uring` that fetches and commits the tags of every queue it holds,
//! whatever device each belongs to, and serves each request as it arrives. A queue goes to the
//! ring thread that holds the fewest queues.
//!
//! The thread runs over any [`QueueRing`]: the kernel's ring and mapped descriptors on Linux,
//! a fake in tests. Request data moves by user copy on the queue's character device.

use std::io;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{
    UBLK_U_IO_COMMIT_AND_FETCH_REQ, UBLK_U_IO_FETCH_REQ, user_copy_offset,
};
use agentrun_ublk_sys::{IoCompletion, UblkIoCommand, UblkIoDescriptor};
use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;

use crate::error::{ControlGoneSnafu, IoSnafu, Result};
use crate::queue::{QueueState, TagEvent, command_token, split_token};
use crate::request::{Answer, BackendSlot, IoOp, errno, map_request, serve};
use crate::shape::DeviceShape;
use crate::wake::{drain, notify};

const WAKE: u64 = u64::MAX;

/// What a ring thread needs of its ring and of its queues' character devices.
pub trait QueueRing: Send + 'static {
    /// A queue's descriptors, mapped from its character device.
    type Descriptors: Send;

    /// Maps the descriptors of queue `q_id`, of `depth` tags, from `device`.
    fn map_descriptors(
        &self,
        device: &Arc<OwnedFd>,
        q_id: u16,
        depth: u16,
    ) -> io::Result<Self::Descriptors>;
    /// A copy of tag `tag`'s descriptor; `None` past the depth.
    fn descriptor(descriptors: &Self::Descriptors, tag: u16) -> Option<UblkIoDescriptor>;
    /// The submissions that fit before the ring is full.
    fn room(&mut self) -> usize;
    /// Queues a fetch or a commit-and-fetch (`op`) of `cmd`'s tag on `device`.
    fn push_command(
        &mut self,
        device: &Arc<OwnedFd>,
        op: u32,
        cmd: &UblkIoCommand,
        user_data: u64,
    ) -> io::Result<()>;
    /// Queues a one-shot poll for readability of `fd`.
    fn push_poll(&mut self, fd: &Arc<OwnedFd>, user_data: u64) -> io::Result<()>;
    /// Submits what is queued and waits for at least `want` completions.
    fn submit_and_wait(&mut self, want: usize) -> io::Result<usize>;
    /// Moves every ready completion into `out`.
    fn reap(&mut self, out: &mut Vec<IoCompletion>);
}

/// What a queue serves: its device's character device, its place on the device, and the
/// device's backend, size and health.
#[derive(Debug)]
pub struct QueueSpec {
    pub device: Arc<OwnedFd>,
    pub dev_id: u32,
    pub q_id: u16,
    pub shape: DeviceShape,
    /// The disk's bytes now (a started device may be resized).
    pub size: Arc<AtomicU64>,
    pub backend: Arc<BackendSlot>,
    pub health: Arc<DeviceHealth>,
    /// Whether the thread clears `CAP_SYS_ADMIN` from its effective set around the first
    /// fetch, so the driver counts no queue as privileged and scans no partition.
    pub clear_admin: bool,
}

/// A device's failure, which any of its queues raises.
#[derive(Debug, Default)]
pub struct DeviceHealth {
    failed: AtomicBool,
}

impl DeviceHealth {
    /// Raises the failure.
    pub fn fail(&self) {
        self.failed.store(true, Ordering::Release);
    }

    /// Whether the device failed: a queue failed or a read panicked.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

/// How a queue ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueEnd {
    /// The driver aborted every fetch: the device stopped.
    Stopped,
    /// A command of the queue failed with `errno`.
    Failed { errno: i32 },
}

/// A queue a ring thread serves: its end, once it ended, and the time its oldest request has
/// been held.
#[derive(Debug)]
pub struct QueueHandle {
    done: Arc<(Mutex<Option<QueueEnd>>, Condvar)>,
    busy_since: Arc<AtomicU64>,
    epoch: Instant,
}

impl QueueHandle {
    /// Waits for the queue's end, at most `wait`.
    pub fn join(&self, wait: Duration) -> Option<QueueEnd> {
        let (end, changed) = &*self.done;
        let mut end = end.lock();
        let deadline = Instant::now() + wait;
        while end.is_none() {
            if changed.wait_until(&mut end, deadline).timed_out() {
                break;
            }
        }
        *end
    }

    /// Whether the queue's thread has held one request for `stall` or longer.
    pub fn stalled(&self, stall: Duration) -> bool {
        let since = self.busy_since.load(Ordering::Acquire);
        since != 0
            && self
                .epoch
                .elapsed()
                .saturating_sub(Duration::from_nanos(since))
                >= stall
    }
}

enum Command {
    Serve(Box<QueueSpec>, SyncSender<Result<QueueHandle>>),
}

/// A ring thread and the way to it.
#[derive(Debug)]
pub struct QueueThread {
    commands: Option<Sender<Command>>,
    wake: Arc<OwnedFd>,
    queues: Arc<AtomicUsize>,
    thread: Option<JoinHandle<()>>,
}

impl QueueThread {
    /// Starts a ring thread named `name` over `ring`: a caller writes `notify` after handing a
    /// queue over, and the ring polls `poll` (one eventfd serves as both on Linux).
    pub fn start<R: QueueRing>(
        ring: R,
        notify: Arc<OwnedFd>,
        poll: Arc<OwnedFd>,
        name: String,
    ) -> Result<Self> {
        let queues = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel();
        let thread_queues = Arc::clone(&queues);
        let thread = std::thread::Builder::new()
            .name(name)
            .spawn(move || Worker::new(ring, poll, thread_queues).run(rx))
            .context(IoSnafu {
                op: "spawn a ublk ring thread",
            })?;
        Ok(QueueThread {
            commands: Some(tx),
            wake: notify,
            queues,
            thread: Some(thread),
        })
    }

    /// The queues the thread holds.
    pub fn queues(&self) -> usize {
        self.queues.load(Ordering::Relaxed)
    }

    /// Hands `spec` to the thread, which arms every tag of the queue before it answers.
    pub fn serve(&self, spec: QueueSpec) -> Result<QueueHandle> {
        let (reply, answer) = mpsc::sync_channel(1);
        let sent = self
            .commands
            .as_ref()
            .is_some_and(|tx| tx.send(Command::Serve(Box::new(spec), reply)).is_ok());
        if !sent {
            return ControlGoneSnafu.fail();
        }
        notify(&self.wake);
        answer.recv().map_err(|_| ControlGoneSnafu.build())?
    }

    /// The thread of `threads` that holds the fewest queues.
    pub fn least_loaded(threads: &[QueueThread]) -> Option<&QueueThread> {
        threads.iter().min_by_key(|t| t.queues())
    }
}

impl Drop for QueueThread {
    fn drop(&mut self) {
        self.commands = None;
        notify(&self.wake);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Slot<D> {
    spec: QueueSpec,
    descriptors: D,
    state: QueueState,
    done: Arc<(Mutex<Option<QueueEnd>>, Condvar)>,
    busy_since: Arc<AtomicU64>,
    failure: Option<i32>,
}

struct Worker<R: QueueRing> {
    ring: R,
    wake: Arc<OwnedFd>,
    count: Arc<AtomicUsize>,
    slots: Vec<Option<Slot<R::Descriptors>>>,
    epoch: Instant,
    buffer: Vec<u8>,
}

impl<R: QueueRing> Worker<R> {
    fn new(ring: R, wake: Arc<OwnedFd>, count: Arc<AtomicUsize>) -> Self {
        Worker {
            ring,
            wake,
            count,
            slots: Vec::new(),
            epoch: Instant::now(),
            buffer: Vec::new(),
        }
    }

    fn run(mut self, commands: Receiver<Command>) {
        let mut closed = false;
        let mut polling = self.ring.push_poll(&self.wake, WAKE).is_ok();
        let mut completions: Vec<IoCompletion> = Vec::new();
        loop {
            loop {
                match commands.try_recv() {
                    Ok(Command::Serve(spec, reply)) => {
                        let _ = reply.send(self.arm(*spec));
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
            if closed && self.slots.iter().all(Option::is_none) {
                return;
            }
            if !polling {
                polling = self.ring.push_poll(&self.wake, WAKE).is_ok();
            }
            if self.ring.submit_and_wait(1).is_err() {
                // A ring that cannot be entered serves nothing again: end every queue.
                for index in 0..self.slots.len() {
                    self.finish(index, QueueEnd::Failed { errno: errno::EIO });
                }
                return;
            }
            completions.clear();
            self.ring.reap(&mut completions);
            for done in &completions {
                if done.user_data == WAKE {
                    drain(&self.wake);
                    polling = false;
                    continue;
                }
                self.complete(*done);
            }
        }
    }

    /// Maps the queue's descriptors and fetches every tag.
    fn arm(&mut self, spec: QueueSpec) -> Result<QueueHandle> {
        let descriptors = self
            .ring
            .map_descriptors(&spec.device, spec.q_id, spec.shape.queue_depth)
            .context(IoSnafu {
                op: format!("map the descriptors of queue {}", spec.q_id),
            })?;
        let index = match self.slots.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                self.slots.push(None);
                self.slots.len() - 1
            }
        };
        let mut state = QueueState::new(spec.q_id, spec.shape.queue_depth);
        let tags = state.arm();
        let clear_admin = spec.clear_admin;
        let done = Arc::new((Mutex::new(None), Condvar::new()));
        let busy_since = Arc::new(AtomicU64::new(0));
        let handle = QueueHandle {
            done: Arc::clone(&done),
            busy_since: Arc::clone(&busy_since),
            epoch: self.epoch,
        };
        let device = Arc::clone(&spec.device);
        let q_id = spec.q_id;
        self.slots[index] = Some(Slot {
            spec,
            descriptors,
            state,
            done,
            busy_since,
            failure: None,
        });
        self.count.fetch_add(1, Ordering::Relaxed);
        let restore = if clear_admin { drop_admin() } else { None };
        let mut armed = Ok(());
        for tag in tags {
            let cmd = UblkIoCommand {
                q_id,
                tag,
                result: 0,
                addr: 0,
            };
            let token = command_token(index as u32, tag);
            if let Err(e) = self.push(&device, UBLK_U_IO_FETCH_REQ, &cmd, token) {
                armed = Err(e);
                break;
            }
        }
        // The fetches reach the driver before the capability comes back.
        let submitted = self.ring.submit_and_wait(0);
        if let Some(sets) = restore {
            restore_admin(sets);
        }
        armed.and(submitted.map(drop)).context(IoSnafu {
            op: format!("arm queue {q_id}"),
        })?;
        Ok(handle)
    }

    fn push(
        &mut self,
        device: &Arc<OwnedFd>,
        op: u32,
        cmd: &UblkIoCommand,
        token: u64,
    ) -> std::io::Result<()> {
        if self.ring.room() == 0 {
            self.ring.submit_and_wait(0)?;
        }
        self.ring.push_command(device, op, cmd, token)
    }

    fn complete(&mut self, done: IoCompletion) {
        let (index, tag) = split_token(done.user_data);
        let index = index as usize;
        let now = Instant::now();
        let Some(slot) = self.slots.get_mut(index).and_then(Option::as_mut) else {
            return;
        };
        match slot.state.complete(tag, done.result, now) {
            TagEvent::Request(tag) => {
                let since = self.epoch.elapsed().as_nanos().max(1) as u64;
                slot.busy_since.store(since, Ordering::Release);
                let result = serve_tag::<R>(slot, tag, &mut self.buffer);
                slot.busy_since.store(0, Ordering::Release);
                slot.state.answered(tag);
                let cmd = UblkIoCommand {
                    q_id: slot.spec.q_id,
                    tag,
                    result,
                    addr: 0,
                };
                let device = Arc::clone(&slot.spec.device);
                let token = command_token(index as u32, tag);
                let pushed = self.push(&device, UBLK_U_IO_COMMIT_AND_FETCH_REQ, &cmd, token);
                if let (Err(e), Some(slot)) =
                    (pushed, self.slots.get_mut(index).and_then(Option::as_mut))
                {
                    // The kernel does not hold the tag: it ends here, and the queue fails.
                    let errno = e.raw_os_error().unwrap_or(errno::EIO);
                    slot.state.complete(tag, -errno, now);
                    slot.failure = Some(errno);
                    slot.spec.health.fail();
                }
            }
            TagEvent::Aborted(_) => {}
            TagEvent::Failed { errno, .. } => {
                slot.failure.get_or_insert(errno);
                slot.spec.health.fail();
            }
        }
        let ended = self
            .slots
            .get(index)
            .and_then(Option::as_ref)
            .map(|slot| (slot.state.is_ended(), slot.failure));
        if let Some((true, failure)) = ended {
            let end = failure.map_or(QueueEnd::Stopped, |errno| QueueEnd::Failed { errno });
            self.finish(index, end);
        }
    }

    /// Drops the queue's slot (its mapping and its hold on the character device), then tells
    /// its joiner.
    fn finish(&mut self, index: usize, end: QueueEnd) {
        let Some(slot) = self.slots.get_mut(index).and_then(Option::take) else {
            return;
        };
        self.count.fetch_sub(1, Ordering::Relaxed);
        let done = Arc::clone(&slot.done);
        drop(slot);
        let (state, changed) = &*done;
        *state.lock() = Some(end);
        changed.notify_all();
    }
}

/// Serves tag `tag`'s request: maps its descriptor, moves a write's data in and a read's data
/// out by user copy, and answers the commit's result.
fn serve_tag<R: QueueRing>(slot: &Slot<R::Descriptors>, tag: u16, buffer: &mut Vec<u8>) -> i32 {
    let Some(desc) = R::descriptor(&slot.descriptors, tag) else {
        return -errno::EINVAL;
    };
    let size = slot.spec.size.load(Ordering::Acquire);
    let request = match map_request(tag, &desc, size, slot.spec.shape.max_io_bytes) {
        Ok(request) => request,
        Err(errno) => return -errno,
    };
    let length = request.length as usize;
    let at = user_copy_offset(slot.spec.q_id, tag);
    if request.op == IoOp::Write {
        buffer.resize(length.max(buffer.len()), 0);
        let data = buffer.get_mut(..length).unwrap_or_default();
        if !copy_in(&slot.spec.device, data, at) {
            return -errno::EIO;
        }
    }
    let answer = serve(&slot.spec.backend, &request, buffer);
    if answer == Answer::Panicked {
        slot.spec.health.fail();
    }
    if request.op == IoOp::Read
        && let Answer::Done { bytes } = answer
    {
        let data = buffer.get(..bytes as usize).unwrap_or_default();
        if !copy_out(&slot.spec.device, data, at) {
            return -errno::EIO;
        }
    }
    answer.result()
}

fn copy_in(device: &OwnedFd, mut data: &mut [u8], mut at: u64) -> bool {
    while !data.is_empty() {
        match rustix::io::pread(device, &mut *data, at) {
            Ok(0) | Err(_) => return false,
            Ok(n) => {
                data = &mut data[n..];
                at += n as u64;
            }
        }
    }
    true
}

fn copy_out(device: &OwnedFd, mut data: &[u8], mut at: u64) -> bool {
    while !data.is_empty() {
        match rustix::io::pwrite(device, data, at) {
            Ok(0) | Err(_) => return false,
            Ok(n) => {
                data = &data[n..];
                at += n as u64;
            }
        }
    }
    true
}

/// Clears `CAP_SYS_ADMIN` from this thread's effective set; answers the sets to restore, or
/// none where it was not set or could not be read.
#[cfg(target_os = "linux")]
fn drop_admin() -> Option<rustix::thread::CapabilitySets> {
    use rustix::thread::CapabilitySet;

    let sets = rustix::thread::capabilities(None).ok()?;
    if !sets.effective.contains(CapabilitySet::SYS_ADMIN) {
        return None;
    }
    let mut cleared = sets;
    cleared.effective.remove(CapabilitySet::SYS_ADMIN);
    rustix::thread::set_capabilities(None, cleared).ok()?;
    Some(sets)
}

#[cfg(target_os = "linux")]
fn restore_admin(sets: rustix::thread::CapabilitySets) {
    let _ = rustix::thread::set_capabilities(None, sets);
}

/// No capability sets here: nothing to clear.
#[cfg(not(target_os = "linux"))]
fn drop_admin() -> Option<()> {
    None
}

#[cfg(not(target_os = "linux"))]
fn restore_admin(_sets: ()) {}

#[cfg(test)]
#[path = "worker.test.rs"]
pub(crate) mod tests;
