//! The relay of a session's bytes between a client and its guest, both ways, preserving
//! half-close.
//!
//! An agent stream ends when either peer is silent for the agent bound (both ends send a
//! keepalive after 15 s of quiet, so the bound judges liveness, never whether a command prints).
//! A port stream ends after its idle bound with no byte either way. Either ends at once when
//! its run ends or the process stops serving it. The loop does no logging work.

use std::future::{Future, poll_fn};
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep};
use tokio_util::sync::CancellationToken;

use crate::metrics::{Direction, METRICS};

/// The buffer of each direction.
const BUFFER_BYTES: usize = 32 * 1024;

/// What keeps a relayed stream alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liveness {
    /// An agent stream: ends when either peer sends nothing for this long.
    Agent(Duration),
    /// A port stream: ends after this long with no byte either way.
    Idle(Duration),
}

/// Why a relay ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelayEnd {
    /// Both directions reached their end.
    Closed,
    /// A peer of an agent stream was silent past the bound.
    Silent,
    /// No byte either way past the idle bound.
    Idle,
    /// The run the session was bound to ended.
    RunEnded,
    /// The process stopped serving the session.
    Stopped,
    /// A read or a write failed.
    Failed(io::ErrorKind),
}

/// What a relay moved and why it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayOutcome {
    /// Bytes from the client to the guest.
    pub up: u64,
    /// Bytes from the guest to the client.
    pub down: u64,
    /// Why it ended.
    pub end: RelayEnd,
}

/// One direction: a buffer between a reader and a writer.
struct Pump {
    buffer: Box<[u8]>,
    position: usize,
    filled: usize,
    read_done: bool,
    done: bool,
    need_flush: bool,
    last_read: Instant,
    bytes: u64,
}

impl Pump {
    fn new(now: Instant) -> Self {
        Pump {
            buffer: vec![0; BUFFER_BYTES].into_boxed_slice(),
            position: 0,
            filled: 0,
            read_done: false,
            done: false,
            need_flush: false,
            last_read: now,
            bytes: 0,
        }
    }

    /// Moves bytes until the reader or the writer waits; ready when the reader ended, the
    /// buffer drained and the writer shut down.
    fn poll_pump<R, W>(
        &mut self,
        cx: &mut Context<'_>,
        reader: &mut R,
        writer: &mut W,
    ) -> Poll<io::Result<()>>
    where
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        if self.done {
            return Poll::Ready(Ok(()));
        }
        loop {
            if self.position == self.filled && !self.read_done {
                let mut read = ReadBuf::new(&mut self.buffer);
                match Pin::new(&mut *reader).poll_read(cx, &mut read) {
                    Poll::Pending => {
                        if self.need_flush {
                            ready!(Pin::new(&mut *writer).poll_flush(cx))?;
                            self.need_flush = false;
                        }
                        return Poll::Pending;
                    }
                    Poll::Ready(result) => {
                        result?;
                        let count = read.filled().len();
                        if count == 0 {
                            self.read_done = true;
                        } else {
                            self.position = 0;
                            self.filled = count;
                            self.last_read = Instant::now();
                            self.bytes += count as u64;
                        }
                    }
                }
            }
            while self.position < self.filled {
                let written = ready!(
                    Pin::new(&mut *writer).poll_write(cx, &self.buffer[self.position..self.filled])
                )?;
                if written == 0 {
                    return Poll::Ready(Err(io::ErrorKind::WriteZero.into()));
                }
                self.position += written;
                self.need_flush = true;
            }
            if self.read_done && self.position == self.filled {
                ready!(Pin::new(&mut *writer).poll_shutdown(cx))?;
                self.done = true;
                return Poll::Ready(Ok(()));
            }
        }
    }
}

/// Relays `client` and `guest` until both directions end, a peer is silent or idle past
/// `liveness`, `ended` (the run) or `stop` (the process) is cancelled.
pub async fn relay<C, G>(
    mut client: C,
    mut guest: G,
    liveness: Liveness,
    ended: CancellationToken,
    stop: CancellationToken,
) -> RelayOutcome
where
    C: AsyncRead + AsyncWrite + Unpin,
    G: AsyncRead + AsyncWrite + Unpin,
{
    let now = Instant::now();
    let mut up = Pump::new(now);
    let mut down = Pump::new(now);
    let run_ended = ended.cancelled();
    let stopped = stop.cancelled();
    tokio::pin!(run_ended, stopped);
    let mut timer: Pin<Box<Sleep>> = Box::pin(tokio::time::sleep_until(now));

    let end = poll_fn(|cx| {
        if run_ended.as_mut().poll(cx).is_ready() {
            return Poll::Ready(RelayEnd::RunEnded);
        }
        if stopped.as_mut().poll(cx).is_ready() {
            return Poll::Ready(RelayEnd::Stopped);
        }
        let upward = up.poll_pump(cx, &mut client, &mut guest);
        if let Poll::Ready(Err(error)) = upward {
            return Poll::Ready(RelayEnd::Failed(error.kind()));
        }
        let downward = down.poll_pump(cx, &mut guest, &mut client);
        if let Poll::Ready(Err(error)) = downward {
            return Poll::Ready(RelayEnd::Failed(error.kind()));
        }
        if up.done && down.done {
            return Poll::Ready(RelayEnd::Closed);
        }
        let (deadline, end) = match liveness {
            Liveness::Agent(silence) => {
                (up.last_read.min(down.last_read) + silence, RelayEnd::Silent)
            }
            Liveness::Idle(idle) => (up.last_read.max(down.last_read) + idle, RelayEnd::Idle),
        };
        if Instant::now() >= deadline {
            return Poll::Ready(end);
        }
        if timer.deadline() != deadline {
            timer.as_mut().reset(deadline);
        }
        if timer.as_mut().poll(cx).is_ready() {
            // The deadline passed between the check and the poll: judge again at once.
            cx.waker().wake_by_ref();
        }
        Poll::Pending
    })
    .await;

    METRICS.relay_bytes_total.with(Direction::Up).add(up.bytes);
    METRICS
        .relay_bytes_total
        .with(Direction::Down)
        .add(down.bytes);
    RelayOutcome {
        up: up.bytes,
        down: down.bytes,
        end,
    }
}

#[cfg(test)]
#[path = "relay.test.rs"]
mod tests;
