//! The control channel's server: a Unix stream socket a launcher bound and passed listening. Each
//! connection is served by a reader and a writer thread; requests are served in order, one at a
//! time; events go to every connection that said hello.
//!
//! - [`session`]: one connection's state machine, with no socket: the hello, the descriptors a
//!   request takes, each request's checks and answer;
//! - [`Broadcast`], [`Queue`]: the events and each connection's reply queue;
//! - [`Requests`]: the requests being served, which the watchdog's check reads;
//! - Unix only: [`server`], the accept loop and the two threads of a connection.

#[cfg(unix)]
pub mod server;
pub mod session;

use std::collections::VecDeque;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_sentry_control::{
    Event, HealthReport, MetricSample, ProcessEntry, Spawn, ThreadsReport,
};
use parking_lot::{Condvar, Mutex};

/// A descriptor a request took, with the status its sender opened it with.
#[derive(Debug)]
pub struct Taken {
    pub fd: OwnedFd,
}

/// The kernel as the control channel uses it: one method for each request. Each answers the
/// errno of a `Failed` reply on refusal.
pub trait Backend: Send + Sync + 'static {
    /// `Spawn`: the checks the server does not make, then the process; answers its pid once its
    /// program loaded.
    fn spawn(&self, spawn: &Spawn, fds: Vec<OwnedFd>) -> Result<i32, i32>;
    fn release(&self, pid: i32) -> Result<(), i32>;
    fn signal(&self, pid: i32, signal: u32, group: bool) -> Result<(), i32>;
    fn resize(&self, pid: i32, rows: u16, columns: u16) -> Result<(), i32>;
    fn list(&self) -> Vec<ProcessEntry>;
    fn holders(&self, path: &str, limit: u32) -> Vec<ProcessEntry>;
    fn kill_session(&self, session: i32);
    fn add_bind(&self, path: &str, below: &str) -> Result<(), i32>;
    fn remove_bind(&self, path: &str);
    fn metrics(&self) -> Vec<MetricSample>;
    fn metrics_set(&self, switches: u8);
    /// The watchdog's check now, with the requests being served.
    fn health(&self, serving: &[Serving]) -> HealthReport;
    fn threads(&self) -> ThreadsReport;
    fn memory_guard(&self, early_kill: bool);
    /// A tied process whose connection left: its held gate drops and it gets `SIGKILL`.
    fn drop_tied(&self, pid: i32);
}

/// A connection's reply queue, drained by its writer.
#[derive(Debug, Default)]
pub struct Queue {
    state: Mutex<(VecDeque<Vec<u8>>, bool)>,
    ready: Condvar,
}

impl Queue {
    /// Adds a frame; false once the queue is closed.
    pub fn push(&self, frame: Vec<u8>) -> bool {
        let mut s = self.state.lock();
        if s.1 {
            return false;
        }
        s.0.push_back(frame);
        self.ready.notify_one();
        true
    }

    /// The next frame, waiting; `None` once closed and drained.
    pub fn pop(&self) -> Option<Vec<u8>> {
        let mut s = self.state.lock();
        loop {
            if let Some(f) = s.0.pop_front() {
                return Some(f);
            }
            if s.1 {
                return None;
            }
            self.ready.wait(&mut s);
        }
    }

    /// Closes the queue: its writer ends after the frames already in it.
    pub fn close(&self) {
        self.state.lock().1 = true;
        self.ready.notify_all();
    }

    /// Frames waiting.
    pub fn len(&self) -> usize {
        self.state.lock().0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The connections that said hello, to which every event goes.
#[derive(Debug, Default)]
pub struct Broadcast {
    queues: Mutex<Vec<(u64, Arc<Queue>)>>,
}

impl Broadcast {
    pub fn join(&self, id: u64, queue: Arc<Queue>) {
        self.queues.lock().push((id, queue));
    }

    pub fn leave(&self, id: u64) {
        self.queues.lock().retain(|(i, _)| *i != id);
    }

    /// Sends an event to every connection that said hello.
    pub fn send(&self, event: &Event) {
        let frame = event.encode();
        let queues: Vec<Arc<Queue>> = self.queues.lock().iter().map(|(_, q)| q.clone()).collect();
        for q in queues {
            q.push(frame.clone());
        }
    }

    /// Connections that hear events.
    pub fn listeners(&self) -> usize {
        self.queues.lock().len()
    }
}

/// A request being served.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Serving {
    /// The request kind's name (`spawn`, `list`, ...).
    pub kind: &'static str,
    pub id: u32,
    /// How long it has been served.
    pub age: Duration,
}

/// The requests every connection is serving.
#[derive(Debug, Default)]
pub struct Requests {
    next: AtomicU64,
    serving: Mutex<Vec<(u64, &'static str, u32, Instant)>>,
}

impl Requests {
    /// Marks a request as served; the answer is the mark to clear.
    pub fn start(&self, kind: &'static str, id: u32) -> u64 {
        let mark = self.next.fetch_add(1, Ordering::Relaxed);
        self.serving.lock().push((mark, kind, id, Instant::now()));
        mark
    }

    pub fn done(&self, mark: u64) {
        self.serving.lock().retain(|e| e.0 != mark);
    }

    /// The requests now, with their ages.
    pub fn now(&self) -> Vec<Serving> {
        let now = Instant::now();
        self.serving
            .lock()
            .iter()
            .map(|&(_, kind, id, at)| Serving {
                kind,
                id,
                age: now.saturating_duration_since(at),
            })
            .collect()
    }
}
