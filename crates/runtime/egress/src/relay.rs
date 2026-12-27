//! The relay of a flow whose two ends are sockets.
//!
//! - A short message is read and written at once, through no buffer that the flow keeps: a flow
//!   that says nothing, or little, holds its two sockets alone. A direction that carries more
//!   moves pages through a pipe of its own (`splice`), made at its first long read.
//! - The pipe is drained before the next read, so "would block" always speaks of the socket.
//!   `splice` stops for ever at a byte of urgent data and takes it for the end of the stream; a
//!   plain read steps over it, so a plain read is asked before "nothing" or "the end" is believed.
//! - Each direction ends on its own, and an end is passed on as a half-close. A server that
//!   answers and then resets the connection has still given its answer: it reaches the guest
//!   first, and the flow counts as broken.
//! - The kernel reports an error of a socket once, to the first call that asks, and answers later
//!   reads with a clean end. The direction that sees it keeps it for both ([`Side::lost`]).
//! - A direction gives its turn away after [`TURN_BYTES`]: all flows of a worker share a thread.

use std::any::Any;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, Interest};
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// How long the end of a flow may stay without a byte moving: a peer that reads slowly gets all of
/// its data, and one that has stopped loses the rest.
pub const STILL: Duration = Duration::from_secs(60);

/// A read of at least this is a long one, and the next goes through a pipe.
const SHORT: usize = 4_096;

/// The most one `splice` takes: a pipe's default.
#[cfg(target_os = "linux")]
const PIPED: usize = 64 * 1024;

/// What a direction moves before the other flows of the worker have their turn.
const TURN_BYTES: usize = 256 * 1024;

/// Why a relayed flow did not end as its two ends wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// An end reset its connection, or its host did.
    Reset,
    /// One end was lost and the other took nothing more for [`STILL`].
    Stalled,
    /// The admission retired, or a live update denied the flow.
    Cut,
}

impl Broken {
    /// The reason's name in the audit.
    pub const fn as_str(self) -> &'static str {
        match self {
            Broken::Reset => "reset",
            Broken::Stalled => "stalled",
            Broken::Cut => "cut",
        }
    }
}

/// The bytes a flow moved, there however the flow ends.
#[derive(Debug, Default)]
pub struct Moved {
    /// From the guest.
    pub up: AtomicU64,
    /// To the guest.
    pub down: AtomicU64,
}

impl Moved {
    fn total(&self) -> u64 {
        self.up.load(Ordering::Relaxed) + self.down.load(Ordering::Relaxed)
    }
}

/// Relays `client` and `upstream` both ways, half-closes preserved, after writing `prefix` (the
/// bytes read for recognition) upstream.
pub(crate) async fn relay<C, S>(
    mut client: C,
    mut upstream: S,
    prefix: Vec<u8>,
    moved: &Moved,
) -> Result<(), Broken>
where
    C: AsyncRead + AsyncWrite + Unpin + 'static,
    S: AsyncRead + AsyncWrite + Unpin + 'static,
{
    if !prefix.is_empty() {
        let written = upstream.write_all(&prefix).await;
        written.map_err(|_| Broken::Reset)?;
        moved.up.fetch_add(prefix.len() as u64, Ordering::Relaxed);
    }
    // A ClientHello may be long, and the flow too.
    drop(prefix);
    if let (Some(client), Some(upstream)) = (tcp(&client), tcp(&upstream)) {
        return between(client, upstream, moved, STILL).await;
    }
    // Streams without a socket.
    let (up, down) = tokio::io::copy_bidirectional(&mut client, &mut upstream)
        .await
        .map_err(|_| Broken::Reset)?;
    moved.up.fetch_add(up, Ordering::Relaxed);
    moved.down.fetch_add(down, Ordering::Relaxed);
    Ok(())
}

fn tcp<S: 'static>(stream: &S) -> Option<&TcpStream> {
    (stream as &dyn Any).downcast_ref()
}

/// Relays two sockets. Where one direction failed, the other goes on while it moves a byte in
/// each `still`.
async fn between(
    client: &TcpStream,
    upstream: &TcpStream,
    moved: &Moved,
    still: Duration,
) -> Result<(), Broken> {
    let (guest, server) = (Side::new(client), Side::new(upstream));
    let failed = Notify::new();
    let directions = async {
        let (up, down) = tokio::join!(
            direction(&guest, &server, &failed, &moved.up),
            direction(&server, &guest, &failed, &moved.down),
        );
        up.and(down)
    };
    let stalled = async {
        failed.notified().await;
        loop {
            let before = moved.total();
            tokio::time::sleep(still).await;
            if moved.total() == before {
                return;
            }
        }
    };
    tokio::select! {
        ended = directions => ended,
        () = stalled => Err(Broken::Stalled),
    }
}

/// One end of a flow.
struct Side<'a> {
    socket: &'a TcpStream,
    /// Its connection failed, whichever direction saw it.
    lost: CancellationToken,
}

impl<'a> Side<'a> {
    fn new(socket: &'a TcpStream) -> Self {
        Side {
            socket,
            lost: CancellationToken::new(),
        }
    }

    fn lose(&self) -> Broken {
        self.lost.cancel();
        Broken::Reset
    }
}

async fn direction(
    from: &Side<'_>,
    to: &Side<'_>,
    failed: &Notify,
    count: &AtomicU64,
) -> Result<(), Broken> {
    let ended = tokio::select! {
        biased;
        ended = carry(from, to, count) => ended,
        // Nobody reads there any more.
        () = to.lost.cancelled() => Err(Broken::Reset),
    };
    if ended.is_err() {
        failed.notify_one();
    }
    ended
}

/// What one read gave.
enum Taken {
    /// The end of the stream.
    End,
    /// Bytes: `sent` of them are with the other side, and `rest` is to follow.
    Bytes { sent: usize, rest: Rest },
    /// Bytes that the other side's socket failed to take.
    Refused,
}

/// Bytes read and not yet written.
enum Rest {
    Held { bytes: Vec<u8>, at: usize },
    Piped(usize),
}

impl Rest {
    fn len(&self) -> usize {
        match self {
            Rest::Held { bytes, at } => bytes.len() - at,
            Rest::Piped(length) => *length,
        }
    }

    /// Writes some of it to `to` without waiting.
    fn send(&mut self, to: &TcpStream, pipe: Option<&Pipe>) -> io::Result<usize> {
        let sent = match (&mut *self, pipe) {
            (Rest::Held { bytes, at }, _) => {
                let sent = rustix::io::write(to, &bytes[*at..])?;
                *at += sent;
                sent
            }
            (Rest::Piped(length), Some(pipe)) => {
                let sent = pipe.drain(to, *length)?;
                *length -= sent;
                sent
            }
            (Rest::Piped(_), None) => 0,
        };
        if sent == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(sent)
    }
}

async fn carry(from: &Side<'_>, to: &Side<'_>, count: &AtomicU64) -> Result<(), Broken> {
    let mut pipe = None;
    let mut long = false;
    let mut turn = 0;
    loop {
        if long && pipe.is_none() {
            // A worker at the limit of its descriptors or pipes goes on without one.
            pipe = Pipe::new().ok();
        }
        let through = pipe.as_ref().filter(|_| long);
        let read = || take(from.socket, to.socket, through);
        let taken = from.socket.async_io(Interest::READABLE, read).await;
        let (sent, mut rest) = match taken.map_err(|_| from.lose())? {
            Taken::Bytes { sent, rest } => (sent, rest),
            Taken::Refused => return Err(to.lose()),
            // No end: the other direction took the error, and what is missing is missing.
            Taken::End if from.lost.is_cancelled() => return Err(Broken::Reset),
            Taken::End => {
                let shut = rustix::net::shutdown(to.socket, rustix::net::Shutdown::Write);
                return shut.map_err(|_| to.lose());
            }
        };
        let taken = sent + rest.len();
        long = taken >= SHORT;
        count.fetch_add(sent as u64, Ordering::Relaxed);
        while rest.len() > 0 {
            let sent = tokio::select! {
                biased;
                sent = to.socket.async_io(Interest::WRITABLE, || rest.send(to.socket, pipe.as_ref())) => {
                    sent.map_err(|_| to.lose())?
                }
                // Nobody else waits for `from` here, since the other direction may wait for `to`
                // as well. What it sent before it was lost still goes on.
                _ = from.socket.ready(Interest::ERROR), if !from.lost.is_cancelled() => {
                    from.lose();
                    continue;
                }
            };
            count.fetch_add(sent as u64, Ordering::Relaxed);
        }
        turn += taken;
        if turn >= TURN_BYTES {
            turn = 0;
            tokio::task::yield_now().await;
        }
    }
}

/// Takes what `from` has without waiting: through `pipe` where there is one, else at most
/// [`SHORT`] bytes, which go to `to` at once as far as it takes them.
fn take(from: &TcpStream, to: &TcpStream, pipe: Option<&Pipe>) -> io::Result<Taken> {
    if let Some(pipe) = pipe {
        match pipe.fill(from) {
            Ok(0) => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Ok(length) => {
                let rest = Rest::Piped(length);
                return Ok(Taken::Bytes { sent: 0, rest });
            }
            Err(error) => return Err(error),
        }
    }
    let mut bytes = [0u8; SHORT];
    let read = rustix::io::retry_on_intr(|| rustix::io::read(from, &mut bytes))?;
    if read == 0 {
        return Ok(Taken::End);
    }
    let sent = match to.try_write(&bytes[..read]) {
        Ok(sent) => sent,
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => 0,
        Err(_) => return Ok(Taken::Refused),
    };
    let rest = Rest::Held {
        bytes: bytes[sent..read].to_vec(),
        at: 0,
    };
    Ok(Taken::Bytes { sent, rest })
}

/// The pipe of one direction. Pages pass through it without a copy.
#[cfg(target_os = "linux")]
struct Pipe {
    read: std::os::fd::OwnedFd,
    write: std::os::fd::OwnedFd,
}

#[cfg(target_os = "linux")]
impl Pipe {
    fn new() -> io::Result<Self> {
        use rustix::pipe::{PipeFlags, pipe_with};
        let (read, write) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
        Ok(Pipe { read, write })
    }

    /// Moves what `from` has into the pipe, which is empty.
    fn fill(&self, from: &TcpStream) -> io::Result<usize> {
        Self::splice(from, &self.write, PIPED)
    }

    /// Moves at most `length` bytes of the pipe to `to`.
    fn drain(&self, to: &TcpStream, length: usize) -> io::Result<usize> {
        Self::splice(&self.read, to, length)
    }

    fn splice(
        from: impl std::os::fd::AsFd,
        to: impl std::os::fd::AsFd,
        length: usize,
    ) -> io::Result<usize> {
        use rustix::pipe::{SpliceFlags, splice};
        let moved = rustix::io::retry_on_intr(|| {
            splice(&from, None, &to, None, length, SpliceFlags::NONBLOCK)
        });
        Ok(moved?)
    }
}

/// Only Linux splices: elsewhere every read is a short one.
#[cfg(not(target_os = "linux"))]
enum Pipe {}

#[cfg(not(target_os = "linux"))]
impl Pipe {
    fn new() -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn fill(&self, _from: &TcpStream) -> io::Result<usize> {
        match *self {}
    }

    fn drain(&self, _to: &TcpStream, _length: usize) -> io::Result<usize> {
        match *self {}
    }
}

#[cfg(test)]
#[path = "relay.test.rs"]
pub(crate) mod tests;
