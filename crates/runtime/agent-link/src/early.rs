//! A stream to a guest's port that carries its first bytes together with its own dial.
//!
//! The dial of a forward is two lines, `CONNECT 1025\n` for the VMM and `FORWARD <port>\n` for
//! the agent, and each is answered by one. Neither peer reads past its line, so what follows
//! the two waits in the socket until the port takes it: the lines and the first bytes go out in
//! one write, and the caller pays one round trip into the guest where three were.
//!
//! What the peers answered is then known only later: [`Dialed`] says it once, and the stream
//! itself fails with it where the port was never reached.

use std::io::{self, IoSlice};
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use agentrun_guest_wire::forward::MAX_REPLY_BYTES;
use agentrun_guest_wire::transport::{
    FORWARD_PORT, MAX_CONNECT_REPLY_BYTES, connect_line, parse_connect_reply,
};
use agentrun_guest_wire::{ForwardPrelude, ForwardRefusal, ForwardReply};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::oneshot;

/// What became of the dial that a stream carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialed {
    /// The port took the connection.
    Open,
    /// The agent refused the forward: the port got nothing.
    Refused(ForwardRefusal),
    /// The VMM gave no connection to the agent: neither it nor the port got anything.
    Unreached(String),
    /// The guest was reached, and then nothing more was heard: the port may have got what was
    /// sent.
    Lost(String),
}

impl std::fmt::Display for Dialed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Dialed::Open => write!(f, "the guest's port took the connection"),
            Dialed::Refused(refusal) => {
                write!(f, "the agent refused the forward: {}", refusal.as_str())
            }
            Dialed::Unreached(reason) => write!(f, "the guest was not reached: {reason}"),
            Dialed::Lost(reason) => {
                write!(f, "the guest did not say that its port took it: {reason}")
            }
        }
    }
}

impl std::error::Error for Dialed {}

/// Whose line comes next.
#[derive(Debug)]
enum Await {
    Vmm,
    Agent,
    /// Both came: the bytes are the port's.
    Port,
    /// The dial failed so.
    Failed(Dialed),
}

/// The stream. It is the port's from its first byte in both directions.
#[derive(Debug)]
pub struct EarlyForward<S> {
    io: S,
    /// The dial's lines, and how much of them is written.
    lines: Vec<u8>,
    written: usize,
    awaits: Await,
    /// The line that is being read.
    line: Vec<u8>,
    /// Bytes of the port that came with a line, and how much of them is taken.
    first: Vec<u8>,
    taken: usize,
    dialed: Option<oneshot::Sender<Dialed>>,
}

impl<S> EarlyForward<S> {
    /// A forward of `prelude`'s port over `io`, a connection to the VMM's socket on which
    /// nothing was sent.
    pub fn from_vmm(io: S, prelude: ForwardPrelude) -> Self {
        let lines = format!("{}{}", connect_line(FORWARD_PORT), prelude.line());
        Self::of(io, lines, Await::Vmm)
    }

    /// A forward of `prelude`'s port over `io`, a connection to the agent's forwarder.
    pub fn from_agent(io: S, prelude: ForwardPrelude) -> Self {
        Self::of(io, prelude.line(), Await::Agent)
    }

    fn of(io: S, lines: String, awaits: Await) -> Self {
        EarlyForward {
            io,
            lines: lines.into_bytes(),
            written: 0,
            awaits,
            line: Vec::with_capacity(MAX_REPLY_BYTES),
            first: Vec::new(),
            taken: 0,
            dialed: None,
        }
    }

    /// Hears once what became of the dial. It is heard only while somebody reads from the
    /// stream or fails to write to it; nothing is, where the stream goes before that.
    pub fn dialed(&mut self) -> oneshot::Receiver<Dialed> {
        let (say, hear) = oneshot::channel();
        self.dialed = Some(say);
        hear
    }

    fn settle(&mut self, dialed: Dialed) {
        self.awaits = match &dialed {
            Dialed::Open => Await::Port,
            failed => Await::Failed(failed.clone()),
        };
        if let Some(say) = self.dialed.take() {
            let _ = say.send(dialed);
        }
    }

    /// The dial ended for `reason` before both lines came.
    fn cut(&mut self, reason: String) {
        let dialed = match self.awaits {
            Await::Vmm => Dialed::Unreached(reason),
            _ => Dialed::Lost(reason),
        };
        self.settle(dialed);
    }

    /// Takes `bytes` as they came: the lines first, what follows is the port's.
    fn take(&mut self, bytes: &[u8]) {
        for (at, byte) in bytes.iter().enumerate() {
            let longest = match self.awaits {
                Await::Vmm => MAX_CONNECT_REPLY_BYTES,
                Await::Agent => MAX_REPLY_BYTES,
                Await::Port | Await::Failed(_) => {
                    self.first.extend_from_slice(&bytes[at..]);
                    return;
                }
            };
            self.line.push(*byte);
            if *byte != b'\n' {
                if self.line.len() >= longest {
                    self.cut("an answer line past its bound".to_owned());
                }
                continue;
            }
            let line = std::mem::take(&mut self.line);
            match self.awaits {
                Await::Vmm => match parse_connect_reply(&line) {
                    Ok(_) => self.awaits = Await::Agent,
                    Err(error) => self.cut(error.to_string()),
                },
                _ => match ForwardReply::parse(&line) {
                    Ok(ForwardReply::Ok) => self.settle(Dialed::Open),
                    Ok(ForwardReply::Refused(refusal)) => self.settle(Dialed::Refused(refusal)),
                    Err(error) => self.cut(error.to_string()),
                },
            }
        }
    }
}

impl<S: AsyncRead + Unpin> EarlyForward<S> {
    /// Reads until both lines came or the dial failed.
    fn poll_dialed(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        loop {
            match &self.awaits {
                Await::Port => return Poll::Ready(Ok(())),
                Await::Failed(dialed) => {
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::ConnectionRefused,
                        dialed.clone(),
                    )));
                }
                Await::Vmm | Await::Agent => {}
            }
            let mut space = [0u8; 1024];
            let mut buffer = ReadBuf::new(&mut space);
            match ready!(Pin::new(&mut self.io).poll_read(cx, &mut buffer)) {
                Ok(()) if buffer.filled().is_empty() => {
                    self.cut("the connection ended".to_owned());
                }
                Ok(()) => self.take(buffer.filled()),
                Err(error) => self.cut(error.to_string()),
            }
        }
    }

    /// A write failed with `error`. The peer may have said why before it closed: its lines come
    /// before its close.
    fn why(&mut self, cx: &mut Context<'_>, error: io::Error) -> io::Error {
        match self.poll_dialed(cx) {
            Poll::Ready(Err(said)) => said,
            Poll::Ready(Ok(())) => error,
            Poll::Pending => {
                self.cut(error.to_string());
                error
            }
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for EarlyForward<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        ready!(this.poll_dialed(cx))?;
        let first = &this.first[this.taken..];
        if first.is_empty() {
            return Pin::new(&mut this.io).poll_read(cx, buf);
        }
        let now = first.len().min(buf.remaining());
        buf.put_slice(&first[..now]);
        this.taken += now;
        if this.taken == this.first.len() {
            this.first = Vec::new();
            this.taken = 0;
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> EarlyForward<S> {
    /// Writes what is left of the lines, with `bufs` behind it in the same write; answers how
    /// much of `bufs` went. It answers none only where there is none.
    fn poll_first_write(
        &mut self,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let asked = bufs.iter().any(|buf| !buf.is_empty());
        loop {
            let left = &self.lines[self.written..];
            let lines = left.len();
            let mut whole = Vec::with_capacity(bufs.len() + 1);
            whole.push(IoSlice::new(left));
            whole.extend(bufs.iter().map(|buf| IoSlice::new(buf)));
            let wrote = match ready!(Pin::new(&mut self.io).poll_write_vectored(cx, &whole)) {
                Ok(0) => return Poll::Ready(Err(io::ErrorKind::WriteZero.into())),
                Ok(wrote) => wrote,
                Err(error) => return Poll::Ready(Err(self.why(cx, error))),
            };
            self.written += wrote.min(lines);
            if wrote > lines || (wrote == lines && !asked) {
                return Poll::Ready(Ok(wrote - lines));
            }
            if wrote == lines {
                // The lines are out, and nothing of the rest: it goes by itself.
                return match ready!(Pin::new(&mut self.io).poll_write_vectored(cx, bufs)) {
                    Ok(wrote) => Poll::Ready(Ok(wrote)),
                    Err(error) => Poll::Ready(Err(self.why(cx, error))),
                };
            }
        }
    }

    fn poll_any_write(
        &mut self,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        if self.written < self.lines.len() {
            return self.poll_first_write(cx, bufs);
        }
        let wrote = ready!(Pin::new(&mut self.io).poll_write_vectored(cx, bufs));
        Poll::Ready(match wrote {
            Err(error) if !matches!(self.awaits, Await::Port) => Err(self.why(cx, error)),
            wrote => wrote,
        })
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncWrite for EarlyForward<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.poll_any_write(cx, &[IoSlice::new(buf)])
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        self.poll_any_write(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        // A body that does not come yet does not hold the dial back.
        if self.written < self.lines.len() {
            ready!(self.poll_first_write(cx, &[]))?;
        }
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        ready!(self.as_mut().poll_flush(cx))?;
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

#[cfg(test)]
#[path = "early.test.rs"]
mod tests;
