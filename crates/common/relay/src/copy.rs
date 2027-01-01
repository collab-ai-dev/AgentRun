//! The two-way copy of a tunnel's bytes, half-close kept, with a bound on silence.
//!
//! A tunnel that waits for bytes holds no buffer: each worker thread reads into one buffer of its
//! own and writes from it in the same step. Only what a writer does not take at once is kept
//! with the tunnel, until it is gone. Most tunnels are idle most of the time, so their number
//! costs no copy buffers, and a busy one still moves whole pieces.

use std::cell::RefCell;
use std::future::{Future, poll_fn};
use std::io;
use std::pin::{Pin, pin};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep};

use crate::stall::StallWatch;

/// The most one read takes. A frame of HTTP/2 data and a TLS record carry 16 KiB, so a tunnel
/// over TLS sends whole frames; a cleartext one saves half of the calls. A guest agent sends output
/// in pieces of 32 KiB with some 40 bytes of frame around each, which go in one step too.
pub const PIECE_BYTES: usize = 32 * 1024 + 64;

thread_local! {
    static PIECE: RefCell<Box<[u8]>> = RefCell::new(vec![0; PIECE_BYTES].into_boxed_slice());
}

/// Which silence ends a tunnel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silence {
    /// For a protocol whose ends both speak at a fixed interval, so that a dead one is found while
    /// the other still talks to it.
    EitherEnd {
        /// Either end says nothing for this long, while it could be heard: an end that closed its
        /// side speaks no more, and nothing is read from one whose bytes the other does not take.
        heard: Duration,
        /// Either end takes nothing of what waits for it for this long.
        taken: Duration,
    },
    /// No byte moves either way for this long.
    Both(Duration),
}

/// Whose silence ended a tunnel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Quiet {
    /// The client said nothing.
    Client,
    /// The other end said nothing.
    Other,
    /// The client took nothing of what waited for it.
    ClientTook,
    /// The other end took nothing of what waited for it.
    OtherTook,
    /// Nobody said anything.
    Both,
}

/// Why a copy ended; `S` is what its stop answers.
#[derive(Debug)]
pub enum CopyEnd<S> {
    /// Both directions reached their end.
    Closed,
    /// The silence lasted for its bound.
    Silent(Quiet),
    /// The stop came.
    Stopped(S),
    /// A read or a write failed.
    Failed(io::Error),
}

/// What a copy moved and why it ended.
#[derive(Debug)]
pub struct Copied<S> {
    /// Bytes from the client to the other end.
    pub up: u64,
    /// Bytes to the client.
    pub down: u64,
    /// Why it ended.
    pub end: CopyEnd<S>,
}

/// The direction whose reader may leave bytes waiting on a connection that others share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// From the client.
    Up,
    /// To the client.
    Down,
}

/// One direction.
struct Pump {
    /// What the writer did not take at once, from `position` on.
    kept: Vec<u8>,
    position: usize,
    read_done: bool,
    done: bool,
    need_flush: bool,
    last_read: Instant,
    last_moved: Instant,
    bytes: u64,
    stall: Option<StallWatch>,
}

impl Pump {
    fn new(now: Instant, stall: Option<StallWatch>) -> Self {
        Pump {
            kept: Vec::new(),
            position: 0,
            read_done: false,
            done: false,
            need_flush: false,
            last_read: now,
            last_moved: now,
            bytes: 0,
            stall,
        }
    }

    /// Moves bytes until the reader or the writer waits; ready when the reader ended, everything
    /// it gave is written and the writer is shut down.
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
            if self.position < self.kept.len() {
                ready!(self.poll_kept(cx, writer))?;
            }
            if self.read_done {
                ready!(Pin::new(&mut *writer).poll_shutdown(cx))?;
                self.done = true;
                return Poll::Ready(Ok(()));
            }
            if ready!(self.poll_piece(cx, reader, writer))? == 0 {
                self.read_done = true;
            }
        }
    }

    /// Writes what an earlier step left.
    fn poll_kept<W>(&mut self, cx: &mut Context<'_>, writer: &mut W) -> Poll<io::Result<()>>
    where
        W: AsyncWrite + Unpin,
    {
        while let Some(left) = self
            .kept
            .get(self.position..)
            .filter(|left| !left.is_empty())
        {
            let Poll::Ready(written) = Pin::new(&mut *writer).poll_write(cx, left)? else {
                return Poll::Pending;
            };
            if written == 0 {
                return Poll::Ready(Err(io::ErrorKind::WriteZero.into()));
            }
            self.position += written;
            self.need_flush = true;
            self.last_moved = Instant::now();
            if let Some(stall) = &mut self.stall {
                stall.moved();
            }
        }
        self.kept = Vec::new();
        self.position = 0;
        // The reader is heard again from here on.
        self.last_read = Instant::now();
        if let Some(stall) = &mut self.stall {
            stall.free();
        }
        Poll::Ready(Ok(()))
    }

    /// Reads one piece and writes what the writer takes of it; answers the bytes read.
    fn poll_piece<R, W>(
        &mut self,
        cx: &mut Context<'_>,
        reader: &mut R,
        writer: &mut W,
    ) -> Poll<io::Result<usize>>
    where
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        PIECE.with(|piece| {
            // A stream that polls a copy inside its own poll finds the buffer taken.
            let mut own;
            let mut shared;
            let buffer: &mut [u8] = match piece.try_borrow_mut() {
                Ok(piece) => {
                    shared = piece;
                    &mut shared
                }
                Err(_) => {
                    own = vec![0; PIECE_BYTES];
                    &mut own
                }
            };
            let mut read = ReadBuf::new(buffer);
            if Pin::new(&mut *reader)
                .poll_read(cx, &mut read)?
                .is_pending()
            {
                if self.need_flush {
                    ready!(Pin::new(&mut *writer).poll_flush(cx))?;
                    self.need_flush = false;
                }
                return Poll::Pending;
            }
            let piece = read.filled();
            if piece.is_empty() {
                return Poll::Ready(Ok(0));
            }
            self.last_read = Instant::now();
            self.last_moved = self.last_read;
            self.bytes += piece.len() as u64;
            let mut written = 0;
            while let Some(left) = piece.get(written..).filter(|left| !left.is_empty()) {
                match Pin::new(&mut *writer).poll_write(cx, left)? {
                    Poll::Ready(0) => return Poll::Ready(Err(io::ErrorKind::WriteZero.into())),
                    Poll::Ready(now) => {
                        written += now;
                        self.need_flush = true;
                    }
                    Poll::Pending => {
                        self.kept = left.to_vec();
                        self.position = 0;
                        if let Some(stall) = &mut self.stall {
                            stall.blocked();
                        }
                        // The writer wakes this task; nothing is read until it took the rest.
                        return Poll::Pending;
                    }
                }
            }
            Poll::Ready(Ok(piece.len()))
        })
    }
}

/// When the silence so far reaches its bound, and whose it is then.
fn silent_at(silence: Silence, up: &Pump, down: &Pump) -> (Instant, Quiet) {
    let (heard, taken) = match silence {
        Silence::EitherEnd { heard, taken } => (heard, taken),
        Silence::Both(bound) => {
            return (up.last_moved.max(down.last_moved) + bound, Quiet::Both);
        }
    };
    // What the direction waits for: its writer where bytes or its end wait for it, else its reader.
    let of = |pump: &Pump, says: Quiet, takes: Quiet| match pump {
        pump if pump.done => None,
        pump if pump.read_done || !pump.kept.is_empty() => Some((pump.last_moved + taken, takes)),
        pump => Some((pump.last_read + heard, says)),
    };
    [
        of(up, Quiet::Client, Quiet::OtherTook),
        of(down, Quiet::Other, Quiet::ClientTook),
    ]
    .into_iter()
    .flatten()
    .min_by_key(|(at, _)| *at)
    // Both ended: the copy ends with them.
    .unwrap_or((up.last_moved.max(down.last_moved) + heard, Quiet::Both))
}

/// Whose silence lasted for its bound. The timer is set again when it fires, not at each byte: a
/// busy tunnel costs it one wake in a bound. It is moved only where the bound itself comes nearer.
fn poll_silence(
    cx: &mut Context<'_>,
    mut timer: Pin<&mut Sleep>,
    silence: Silence,
    up: &Pump,
    down: &Pump,
) -> Poll<Quiet> {
    loop {
        let (at, quiet) = silent_at(silence, up, down);
        if at < timer.deadline() {
            timer.as_mut().reset(at);
        }
        ready!(timer.as_mut().poll(cx));
        if at <= Instant::now() {
            return Poll::Ready(quiet);
        }
        timer.as_mut().reset(at);
    }
}

/// Copies between `client` and `other` until both directions end, the `silence` lasts for its
/// bound, or `stop` ends. The direction that `stall` names tells it when its reader takes nothing.
///
/// `stop` is polled at each step: it should be a future that only this task waits on, such as
/// that of a child token of its own.
pub async fn copy_both<C, O, S>(
    mut client: C,
    mut other: O,
    silence: Silence,
    stall: Option<(Direction, StallWatch)>,
    stop: S,
) -> Copied<S::Output>
where
    C: AsyncRead + AsyncWrite + Unpin,
    O: AsyncRead + AsyncWrite + Unpin,
    S: Future,
{
    let now = Instant::now();
    let (up_stall, down_stall) = match stall {
        Some((Direction::Up, watch)) => (Some(watch), None),
        Some((Direction::Down, watch)) => (None, Some(watch)),
        None => (None, None),
    };
    let (mut up, mut down) = (Pump::new(now, up_stall), Pump::new(now, down_stall));
    let mut stop = pin!(stop);
    let (first, _) = silent_at(silence, &up, &down);
    let mut timer = pin!(tokio::time::sleep_until(first));
    let end = poll_fn(|cx| {
        if let Poll::Ready(stopped) = stop.as_mut().poll(cx) {
            return Poll::Ready(CopyEnd::Stopped(stopped));
        }
        for polled in [
            up.poll_pump(cx, &mut client, &mut other),
            down.poll_pump(cx, &mut other, &mut client),
        ] {
            if let Poll::Ready(Err(error)) = polled {
                return Poll::Ready(CopyEnd::Failed(error));
            }
        }
        if up.done && down.done {
            return Poll::Ready(CopyEnd::Closed);
        }
        poll_silence(cx, timer.as_mut(), silence, &up, &down).map(CopyEnd::Silent)
    })
    .await;
    Copied {
        up: up.bytes,
        down: down.bytes,
        end,
    }
}

#[cfg(test)]
#[path = "copy.test.rs"]
mod tests;
