//! The agent's connection to its sentry, read by a thread of its own (256 KiB stack).
//!
//! - **Replies** are matched to requests by ID. A request waits with no bound, a diagnostics
//!   request at most its wait (a late reply is dropped), a posted request (a signal, a session
//!   kill, a resize, `MemoryGuard`) not at all. A frame that decodes as no reply and no event is
//!   dropped; one of a reply's kind whose payload does not read fails the request of its ID.
//! - **Leaders**: a process in the sentry has no guest PID. Its leader is registered as the
//!   reply to its `Spawn` is read, before any later event, and ends only by its `Exited` event
//!   (an exit is its code, a signal `128 + N`). An `Exited` that comes before its leader's reply
//!   waits in a table of early exits; only one that came after the `Spawn` was sent counts.
//! - **The end**: the connection's end, a read error, or a length field below 4 or above the
//!   frame bound marks the link dead and fails every pending request. The agent's own end of
//!   the sentry does the same, before it shuts the connection: whoever decides the end marks
//!   the link dead first.

use std::collections::{BTreeMap, VecDeque};
use std::os::fd::BorrowedFd;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_guest_wire::operations::SentryEnd;
use agentrun_sentry_control::{
    ControlReader, ControlSender, Event, Incoming, MemoryCause, Received, Reply, Request, Spawn,
};
use parking_lot::Mutex;
use tokio::sync::{oneshot, watch};

/// The reader thread's stack.
pub const READER_STACK: usize = 256 << 10;
/// The exits kept before their leaders' replies.
pub const EARLY_EXITS: usize = 256;
/// Why a request got no reply.
pub const SENTRY_ENDED: &str = "the sentry ended";

/// A process that runs in the sentry: its PID there once spawned, its exit code once ended, and
/// whether the sentry ended it for memory.
#[derive(Debug)]
pub struct Leader {
    pid: AtomicI32,
    ended: watch::Sender<Option<i64>>,
    oom: AtomicBool,
    /// How the sentry ended, where its end was the process's.
    sentry_end: OnceLock<SentryEnd>,
}

impl Leader {
    fn new() -> Arc<Leader> {
        Arc::new(Leader {
            pid: AtomicI32::new(0),
            ended: watch::Sender::new(None),
            oom: AtomicBool::new(false),
            sentry_end: OnceLock::new(),
        })
    }

    /// Its PID in the sentry; 0 before the reply to its start.
    pub fn pid(&self) -> i32 {
        self.pid.load(Ordering::Acquire)
    }

    /// Ends it with `code`; a leader ends once.
    pub fn finish(&self, code: i64) {
        self.ended.send_if_modified(|held| {
            if held.is_some() {
                return false;
            }
            *held = Some(code);
            true
        });
    }

    /// Its exit code, once it ended.
    pub fn code(&self) -> Option<i64> {
        *self.ended.borrow()
    }

    /// Waits for its end.
    pub async fn ended(&self) -> i64 {
        let mut watching = self.ended.subscribe();
        let ended = watching.wait_for(Option::is_some).await;
        ended.ok().and_then(|code| *code).unwrap_or(-1)
    }

    /// Whether the sentry ended it for memory.
    pub fn oom_killed(&self) -> bool {
        self.oom.load(Ordering::Acquire)
    }

    /// How the sentry ended, where its end was the process's.
    pub fn sentry_end(&self) -> Option<&SentryEnd> {
        self.sentry_end.get()
    }
}

/// A process the sentry's memory watch ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryEnd {
    pub pid: i32,
    pub cause: MemoryCause,
    pub comm: String,
    pub resident_pages: u64,
}

/// Who waits for a reply.
#[derive(Debug)]
enum Waiter {
    Task(oneshot::Sender<Result<Reply, String>>),
    Thread(std::sync::mpsc::SyncSender<Result<Reply, String>>),
}

impl Waiter {
    fn answer(self, reply: Result<Reply, String>) {
        match self {
            Waiter::Task(sender) => {
                let _ = sender.send(reply);
            }
            Waiter::Thread(sender) => {
                let _ = sender.try_send(reply);
            }
        }
    }
}

/// A request that waits for its reply; a `Spawn` also names its leader and where the frames
/// read stood when it was sent.
#[derive(Debug)]
struct Pending {
    waiter: Waiter,
    spawned: Option<(Arc<Leader>, u64)>,
}

#[derive(Debug, Default)]
struct Table {
    pending: BTreeMap<u32, Pending>,
    leaders: BTreeMap<i32, Arc<Leader>>,
    /// Exits of no registered leader: the PID, the code and the frame that carried it.
    early: VecDeque<(i32, i64, u64)>,
    /// The frames read.
    frames: u64,
}

/// What the link calls on an end for memory.
pub type OnMemory = Box<dyn Fn(&MemoryEnd) + Send + Sync>;

/// The agent's connection to one sentry.
pub struct Link {
    sender: Mutex<ControlSender>,
    table: Mutex<Table>,
    dead: AtomicBool,
    on_memory: OnMemory,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("dead", &self.dead.load(Ordering::Acquire))
            .finish_non_exhaustive()
    }
}

/// A reply on its way to a task.
pub type ReplyReceiver = oneshot::Receiver<Result<Reply, String>>;

impl Link {
    /// A link that sends through `sender`; `on_memory` hears each end for memory.
    pub fn new(sender: ControlSender, on_memory: OnMemory) -> Arc<Link> {
        Arc::new(Link {
            sender: Mutex::new(sender),
            table: Mutex::new(Table::default()),
            dead: AtomicBool::new(false),
            on_memory,
        })
    }

    /// Whether the sentry's connection is open.
    pub fn alive(&self) -> bool {
        !self.dead.load(Ordering::Acquire)
    }

    /// Registers the reply's waiter, then sends: answers the request's ID.
    fn expect(
        &self,
        request: &Request,
        fds: &[BorrowedFd<'_>],
        waiter: Waiter,
        leader: Option<Arc<Leader>>,
    ) -> Result<u32, String> {
        let mut sender = self.sender.lock();
        let id = sender.next_id();
        {
            let mut table = self.table.lock();
            if !self.alive() {
                return Err(SENTRY_ENDED.to_string());
            }
            let sent_at = table.frames;
            table.pending.insert(
                id,
                Pending {
                    waiter,
                    spawned: leader.map(|leader| (leader, sent_at)),
                },
            );
        }
        match sender.send(request, fds) {
            Ok(_) => Ok(id),
            Err(error) => {
                self.table.lock().pending.remove(&id);
                Err(format!("the request did not reach the sentry: {error}"))
            }
        }
    }

    /// Sends a request whose reply nobody waits for.
    pub fn post(&self, request: &Request) -> Result<(), String> {
        if !self.alive() {
            return Err(SENTRY_ENDED.to_string());
        }
        self.sender
            .lock()
            .send(request, &[])
            .map(|_| ())
            .map_err(|error| format!("the request did not reach the sentry: {error}"))
    }

    /// Sends a request; its reply comes to the receiver.
    pub fn call(&self, request: &Request, fds: &[BorrowedFd<'_>]) -> Result<ReplyReceiver, String> {
        let (waiter, receiver) = oneshot::channel();
        self.expect(request, fds, Waiter::Task(waiter), None)?;
        Ok(receiver)
    }

    /// Sends a `Spawn` with its descriptors: its leader, registered as its reply is read, and
    /// the reply.
    pub fn spawn(
        &self,
        spawn: Spawn,
        fds: &[BorrowedFd<'_>],
    ) -> Result<(Arc<Leader>, ReplyReceiver), String> {
        let leader = Leader::new();
        let (waiter, receiver) = oneshot::channel();
        self.expect(
            &Request::Spawn(Box::new(spawn)),
            fds,
            Waiter::Task(waiter),
            Some(Arc::clone(&leader)),
        )?;
        Ok((leader, receiver))
    }

    /// Sends a request and waits on this thread at most `wait` for its reply; a late reply is
    /// dropped.
    pub fn call_blocking(&self, request: &Request, wait: Duration) -> Result<Reply, String> {
        let (waiter, receiver) = std::sync::mpsc::sync_channel(1);
        let id = self.expect(request, &[], Waiter::Thread(waiter), None)?;
        match receiver.recv_timeout(wait) {
            Ok(reply) => reply,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                self.table.lock().pending.remove(&id);
                Err(format!(
                    "the sentry did not answer within {} ms",
                    wait.as_millis()
                ))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(SENTRY_ENDED.to_string()),
        }
    }

    /// Sends a request and waits on this thread for its reply, with no bound: the sentry's end
    /// fails it.
    pub fn call_waiting(&self, request: &Request) -> Result<Reply, String> {
        let (waiter, receiver) = std::sync::mpsc::sync_channel(1);
        self.expect(request, &[], Waiter::Thread(waiter), None)?;
        receiver.recv().map_err(|_| SENTRY_ENDED.to_string())?
    }

    /// Reads the connection until it ends, then marks the link dead and fails every pending
    /// request. Answers why it ended.
    pub fn read(&self, mut reader: ControlReader) -> String {
        let why = loop {
            match reader.receive() {
                Ok(Received::Incoming(Incoming::Reply { id, reply })) => {
                    self.answer(id, Ok(reply));
                }
                Ok(Received::Incoming(Incoming::Event(event))) => self.event(event),
                Ok(Received::Dropped {
                    id,
                    kind: Some(kind),
                }) if (Reply::HELLO..=Reply::THREADS).contains(&kind) => {
                    self.answer(id, Err("the sentry's reply did not decode".to_string()));
                }
                Ok(Received::Dropped { .. }) => self.table.lock().frames += 1,
                Err(error) => break error.to_string(),
            }
        };
        self.end();
        why
    }

    fn answer(&self, id: u32, reply: Result<Reply, String>) {
        let mut table = self.table.lock();
        table.frames += 1;
        let Some(pending) = table.pending.remove(&id) else {
            // A late reply, or a posted request's.
            return;
        };
        if let (Ok(Reply::Spawned { pid }), Some((leader, sent_at))) = (&reply, &pending.spawned) {
            leader.pid.store(*pid, Ordering::Release);
            let early = table
                .early
                .iter()
                .position(|(held, _, frame)| held == pid && frame > sent_at);
            match early {
                Some(at) => {
                    if let Some((_, code, _)) = table.early.remove(at) {
                        leader.finish(code);
                    }
                }
                None => {
                    table.leaders.insert(*pid, Arc::clone(leader));
                }
            }
            // An exit of the same PID from before the start is another process's.
            table.early.retain(|(held, ..)| held != pid);
        }
        drop(table);
        pending.waiter.answer(reply);
    }

    fn event(&self, event: Event) {
        let mut table = self.table.lock();
        table.frames += 1;
        let frame = table.frames;
        match event {
            Event::Exited { pid, status, .. } => {
                let code = i64::from(status.code());
                match table.leaders.remove(&pid) {
                    Some(leader) => {
                        drop(table);
                        leader.finish(code);
                    }
                    None => {
                        if table.early.len() >= EARLY_EXITS {
                            table.early.pop_front();
                        }
                        table.early.push_back((pid, code, frame));
                    }
                }
            }
            Event::EndedForMemory {
                pid,
                cause,
                comm,
                resident_pages,
            } => {
                if let Some(leader) = table.leaders.get(&pid) {
                    leader.oom.store(true, Ordering::Release);
                }
                drop(table);
                (self.on_memory)(&MemoryEnd {
                    pid,
                    cause,
                    comm,
                    resident_pages,
                });
            }
            Event::Started { .. } => {}
        }
    }

    /// Marks the link dead and fails every pending request. Once in effect: the agent's end and
    /// the reader's both call it, and the second changes nothing, because the link is already
    /// dead and the pending table already empty.
    pub(super) fn end(&self) {
        self.dead.store(true, Ordering::Release);
        let pending = std::mem::take(&mut self.table.lock().pending);
        for (_, pending) in pending {
            pending.waiter.answer(Err(SENTRY_ENDED.to_string()));
        }
    }

    /// Ends every leader the link holds with `code`, once the sentry, which ended as `end`, and
    /// its processes are gone.
    pub fn finish_all(&self, code: i64, end: &SentryEnd) {
        let leaders = {
            let mut table = self.table.lock();
            table.early.clear();
            std::mem::take(&mut table.leaders)
        };
        for leader in leaders.into_values() {
            let _ = leader.sentry_end.set(end.clone());
            leader.finish(code);
        }
    }

    /// Shuts the connection down, which ends the reader.
    pub fn shutdown(&self) {
        self.sender.lock().shutdown();
    }
}

#[cfg(test)]
#[path = "link.test.rs"]
mod tests;
