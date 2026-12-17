//! The accept loop and a connection's two threads: a reader (256 KiB) that reads in 64 KiB
//! pieces with the descriptors beside them and serves each request in order, and a writer
//! (128 KiB) that drains the connection's reply queue.

use std::io::{IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_sentry_control::{Error as WireError, FrameBuffer};
use agentrun_sentry_kernel::log::{Level, Limit, LogSink, Value};
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

use super::session::{Note, Session, Shared, Step};
use super::{Backend, Broadcast, Queue, Requests};

/// The bytes one read asks for.
pub const PIECE: usize = 64 * 1024;
/// A reader's stack.
pub const READER_STACK: usize = 256 * 1024;
/// A writer's stack.
pub const WRITER_STACK: usize = 128 * 1024;
/// The pause after an accept that failed and may succeed later.
pub const ACCEPT_RETRY: Duration = Duration::from_millis(100);

/// The server: what every connection shares.
pub struct Server {
    pub backend: Arc<dyn Backend>,
    pub broadcast: Arc<Broadcast>,
    pub requests: Arc<Requests>,
    pub shared: Arc<Shared>,
    pub log: Arc<dyn LogSink>,
    /// The UID a launcher's connection carries; another is refused.
    pub launcher_uid: u32,
    next: AtomicU64,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("launcher_uid", &self.launcher_uid)
            .finish_non_exhaustive()
    }
}

/// Why the accept loop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    pub errno: i32,
}

impl Server {
    pub fn new(
        backend: Arc<dyn Backend>,
        broadcast: Arc<Broadcast>,
        log: Arc<dyn LogSink>,
        launcher_uid: u32,
    ) -> Arc<Server> {
        Arc::new(Server {
            backend,
            broadcast,
            requests: Arc::new(Requests::default()),
            shared: Arc::new(Shared::default()),
            log,
            launcher_uid,
            next: AtomicU64::new(1),
        })
    }

    /// Accepts until the listener is gone: `EBADF`, `EINVAL` or `ENOTSOCK` end the loop; any other
    /// error is logged once a run of failures and retried after 100 ms.
    pub fn serve(self: &Arc<Self>, listener: &UnixListener) -> Ended {
        let mut failing = false;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    failing = false;
                    self.connection(stream);
                }
                Err(e) => {
                    let errno = e.raw_os_error().unwrap_or(5);
                    if matches!(errno, 9 | 22 | 88 | 38) {
                        return Ended { errno };
                    }
                    if errno == 4 {
                        continue;
                    }
                    if !failing {
                        self.log.record(
                            Level::Warn,
                            Limit::Control,
                            "control accept failed",
                            &[("errno", Value::Int(i64::from(errno)))],
                        );
                        failing = true;
                    }
                    crate::pause::pause(ACCEPT_RETRY);
                }
            }
        }
    }

    /// Starts a connection's reader, after the peer's check.
    pub fn connection(self: &Arc<Self>, stream: UnixStream) {
        let peer = peer_uid(&stream);
        if peer != Some(self.launcher_uid) {
            self.log.record(
                Level::Warn,
                Limit::Control,
                "control peer refused",
                &[
                    ("peer", Value::Int(peer.map_or(-1, i64::from))),
                    ("launcher", Value::Int(i64::from(self.launcher_uid))),
                ],
            );
            return;
        }
        let me = Arc::clone(self);
        let started = crate::spawn::spawn(READER_STACK, move || me.read_loop(stream));
        if started.is_err() {
            self.log
                .record(Level::Warn, Limit::Control, "control thread failed", &[]);
        }
    }

    fn read_loop(self: Arc<Self>, stream: UnixStream) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let queue = Arc::new(Queue::default());
        let writer = match stream.try_clone() {
            Ok(out) => {
                let q = Arc::clone(&queue);
                crate::spawn::spawn(WRITER_STACK, move || write_loop(out, &q)).ok()
            }
            Err(_) => None,
        };
        if writer.is_none() {
            self.log
                .record(Level::Warn, Limit::Control, "control thread failed", &[]);
            return;
        }
        let mut session = Session::new();
        let mut buffer = FrameBuffer::new();
        let mut piece = vec![0u8; PIECE];
        'conn: loop {
            let (n, fds) = match receive(&stream, &mut piece) {
                Ok(r) => r,
                Err(()) => break,
            };
            session.received(fds);
            if n == 0 {
                break;
            }
            buffer.extend(&piece[..n]);
            loop {
                let frame = match buffer.next_frame() {
                    Ok(Some(f)) => f,
                    Ok(None) => break,
                    Err(WireError::FrameTooLarge { .. }) => {
                        self.log
                            .record(Level::Warn, Limit::Control, "control frame refused", &[]);
                        break 'conn;
                    }
                    Err(_) => {
                        self.log.record(
                            Level::Warn,
                            Limit::Control,
                            "control request refused",
                            &[],
                        );
                        break 'conn;
                    }
                };
                match session.frame(frame, &*self.backend, &self.shared, &self.requests) {
                    Step::Reply(bytes) => {
                        queue.push(bytes);
                    }
                    Step::Hello(bytes) => {
                        queue.push(bytes);
                        self.broadcast.join(id, Arc::clone(&queue));
                    }
                    Step::End(note) => {
                        self.note(note);
                        break 'conn;
                    }
                }
            }
        }
        // The end: descriptors left close with the session; leave the broadcast, close the
        // queue, shut the socket down, join the writer, close the socket; then end the tied.
        self.broadcast.leave(id);
        queue.close();
        let tied = session.take_tied();
        drop(session);
        let _ = stream.shutdown(std::net::Shutdown::Both);
        if let Some(w) = writer {
            let _ = w.join();
        }
        drop(stream);
        for pid in tied {
            self.backend.drop_tied(pid);
        }
    }

    fn note(&self, note: Note) {
        match note {
            Note::HelloRefused { version } => self.log.record(
                Level::Warn,
                Limit::Control,
                "control hello refused",
                &[
                    ("version", Value::Int(version)),
                    (
                        "expected",
                        Value::Uint(u64::from(agentrun_sentry_control::VERSION)),
                    ),
                ],
            ),
            Note::RequestRefused => {
                self.log
                    .record(Level::Warn, Limit::Control, "control request refused", &[]);
            }
        }
    }
}

/// The writer: each frame whole, until the queue closes or a write fails.
fn write_loop(mut out: UnixStream, queue: &Queue) {
    while let Some(frame) = queue.pop() {
        if out.write_all(&frame).is_err() {
            break;
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
const RECV_FLAGS: RecvFlags = RecvFlags::CMSG_CLOEXEC;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const RECV_FLAGS: RecvFlags = RecvFlags::empty();

/// One read with a 256-byte control buffer: the bytes and the descriptors beside them. `EINTR`
/// retries; another error ends the connection.
fn receive(stream: &UnixStream, piece: &mut [u8]) -> Result<(usize, Vec<OwnedFd>), ()> {
    let mut space = [MaybeUninit::uninit(); 256];
    loop {
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let mut iov = [IoSliceMut::new(piece)];
        match rustix::net::recvmsg(stream.as_fd(), &mut iov, &mut control, RECV_FLAGS) {
            Ok(msg) => {
                let mut fds = Vec::new();
                for m in control.drain() {
                    if let RecvAncillaryMessage::ScmRights(rights) = m {
                        fds.extend(rights);
                    }
                }
                return Ok((msg.bytes, fds));
            }
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => return Err(()),
        }
    }
}

/// The UID of the connection's peer (`SO_PEERCRED`). Read into a plain `ucred`: a peer outside
/// this process's PID namespace (the launcher of a sentry that unshared its own) has pid 0
/// here, which is no error.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn peer_uid(stream: &UnixStream) -> Option<u32> {
    use std::os::fd::AsRawFd as _;
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let size = std::mem::size_of::<libc::ucred>();
    let mut len = libc::socklen_t::try_from(size).ok()?;
    // SAFETY: `cred` and `len` are this frame's own, `len` is the size of `cred`, and the kernel
    // writes no more than `len` bytes; the descriptor is the stream's for the whole call.
    let r = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &raw mut len,
        )
    };
    (r == 0 && usize::try_from(len).ok() == Some(size)).then_some(cred.uid)
}

/// The UID of the connection's peer: a host with no `SO_PEERCRED` (a test host) answers the
/// process's own.
#[cfg(not(target_os = "linux"))]
pub fn peer_uid(_stream: &UnixStream) -> Option<u32> {
    Some(rustix::process::getuid().as_raw())
}

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
