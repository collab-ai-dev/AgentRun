//! One connection's state machine, with no socket: the frames it read go in, the replies and the
//! decision to end come out.

use std::collections::VecDeque;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_sentry_control::frame::Frame;
use agentrun_sentry_control::{
    EINVAL, EMSGSIZE, FRAME_BOUND, Reply, Request, Spawn, VERSION, is_plain_name,
};

use super::{Backend, Requests};

/// The control channel's records, which the server logs within the control limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// The first frame was no `Hello` of version 8: the version, -1 for another kind.
    HelloRefused { version: i64 },
    /// A frame that does not decode.
    RequestRefused,
}

/// What the connection does after a frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Send this reply.
    Reply(Vec<u8>),
    /// Send the `Hello` reply, then join the broadcast.
    Hello(Vec<u8>),
    /// End the connection, with no reply.
    End(Note),
}

/// The server-wide state a session shares: one `init` process at most.
#[derive(Debug, Default)]
pub struct Shared {
    init_taken: AtomicBool,
}

impl Shared {
    /// Whether an `init` spawn was taken.
    pub fn init_taken(&self) -> bool {
        self.init_taken.load(Ordering::SeqCst)
    }
}

/// One connection's state.
#[derive(Debug, Default)]
pub struct Session {
    hello: bool,
    /// Received descriptors, in arrival order.
    fds: VecDeque<OwnedFd>,
    /// Processes that end when this connection does.
    tied: Vec<i32>,
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    pub fn said_hello(&self) -> bool {
        self.hello
    }

    /// Adds descriptors that came beside the bytes read.
    pub fn received(&mut self, fds: impl IntoIterator<Item = OwnedFd>) {
        self.fds.extend(fds);
    }

    /// Descriptors received and not taken.
    pub fn held(&self) -> usize {
        self.fds.len()
    }

    /// The tied processes, taken at the connection's end.
    pub fn take_tied(&mut self) -> Vec<i32> {
        std::mem::take(&mut self.tied)
    }

    /// Serves one frame.
    pub fn frame(
        &mut self,
        frame: Frame<'_>,
        backend: &dyn Backend,
        shared: &Shared,
        requests: &Requests,
    ) -> Step {
        let request = match Request::decode(frame.kind, frame.payload) {
            Ok(r) => r,
            Err(_) if !self.hello => {
                return Step::End(Note::HelloRefused { version: -1 });
            }
            Err(_) => return Step::End(Note::RequestRefused),
        };
        if !self.hello {
            return match request {
                Request::Hello { version } if version == VERSION => {
                    self.hello = true;
                    Step::Hello(Reply::Hello { version: VERSION }.encode(frame.id))
                }
                Request::Hello { version } => Step::End(Note::HelloRefused {
                    version: i64::from(version),
                }),
                _ => Step::End(Note::HelloRefused { version: -1 }),
            };
        }
        let mark = requests.start(request.name(), frame.id);
        let reply = self.serve(request, backend, shared, requests);
        requests.done(mark);
        Step::Reply(bounded(frame.id, &reply))
    }

    fn serve(
        &mut self,
        request: Request,
        backend: &dyn Backend,
        shared: &Shared,
        requests: &Requests,
    ) -> Reply {
        let done = |r: Result<(), i32>| match r {
            Ok(()) => Reply::Done,
            Err(errno) => Reply::Failed { errno },
        };
        match request {
            Request::Hello { .. } => Reply::Failed { errno: EINVAL },
            Request::Spawn(spawn) => self.spawn(&spawn, backend, shared),
            Request::Release { pid } => done(backend.release(pid)),
            Request::Signal { pid, signal, group } => {
                if signal > 64 {
                    Reply::Failed { errno: EINVAL }
                } else {
                    done(backend.signal(pid, signal, group))
                }
            }
            Request::Resize { pid, rows, columns } => done(backend.resize(pid, rows, columns)),
            Request::List => Reply::List(backend.list()),
            Request::Holders { path, limit } => Reply::List(backend.holders(&path, limit)),
            Request::KillSession { session } => {
                backend.kill_session(session);
                Reply::Done
            }
            Request::AddBind { path, below } => {
                if !is_plain_name(&below) {
                    Reply::Failed { errno: EINVAL }
                } else {
                    done(backend.add_bind(&path, &below))
                }
            }
            Request::RemoveBind { path } => {
                backend.remove_bind(&path);
                Reply::Done
            }
            Request::Metrics => Reply::Metrics(backend.metrics()),
            Request::MetricsSet { switches } => {
                backend.metrics_set(switches);
                Reply::Done
            }
            Request::Health => Reply::Health(backend.health(&requests.now())),
            Request::Threads => Reply::Threads(backend.threads()),
            Request::MemoryGuard { early_kill } => {
                backend.memory_guard(early_kill);
                Reply::Done
            }
        }
    }

    /// `Spawn`: takes exactly the descriptors it declares from the front of the list, then
    /// checks, in order, each failure closing them: `init` without `held` or a second `init`; a
    /// filter that is empty or not of whole entries; fewer descriptors than declared.
    fn spawn(&mut self, spawn: &Spawn, backend: &dyn Backend, shared: &Shared) -> Reply {
        let want = spawn.descriptors();
        let take = want.min(self.fds.len());
        let fds: Vec<OwnedFd> = self.fds.drain(..take).collect();
        let failed = |errno| Reply::Failed { errno };
        if spawn.init && (!spawn.held || shared.init_taken.swap(true, Ordering::SeqCst)) {
            return failed(EINVAL);
        }
        if spawn.seccomp.as_ref().is_some_and(|f| !f.is_whole()) || fds.len() < want {
            if spawn.init {
                shared.init_taken.store(false, Ordering::SeqCst);
            }
            return failed(EINVAL);
        }
        match backend.spawn(spawn, fds) {
            Ok(pid) => {
                if spawn.tied {
                    self.tied.push(pid);
                }
                Reply::Spawned { pid }
            }
            Err(errno) => {
                if spawn.init {
                    shared.init_taken.store(false, Ordering::SeqCst);
                }
                failed(errno)
            }
        }
    }
}

/// A reply's frame, or `Failed{EMSGSIZE}` with its ID when it passes the frame bound.
pub fn bounded(id: u32, reply: &Reply) -> Vec<u8> {
    let frame = reply.encode(id);
    if frame.len() - 4 > FRAME_BOUND as usize {
        return Reply::Failed { errno: EMSGSIZE }.encode(id);
    }
    frame
}

/// Shared server state for a session that needs none of its own.
pub fn shared() -> Arc<Shared> {
    Arc::new(Shared::default())
}

#[cfg(test)]
#[path = "session.test.rs"]
pub(crate) mod tests;
