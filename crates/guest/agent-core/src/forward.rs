//! The port-forward line protocol. The host sends `FORWARD <port>\n` (or `FORWARD <port>
//! <wait_ms>\n`), a prelude of at most 64 bytes; the agent dials the guest's loopback, answers
//! `OK\n` or `ERR <code>\n`, and copies bytes both ways with half-close. Bytes after the
//! prelude's newline are forwarded.
//!
//! The agent dials `127.0.0.1` first, then `::1`, 2.2 s each, with `TCP_NODELAY`. The refusal
//! is `guest_port_timeout` if either dial timed out, else `guest_port_unreachable` if either was
//! unreachable, else `guest_port_refused` only if both were refused, else
//! `guest_port_unavailable`. With a wait, a port that refuses is tried again every 2 ms until the
//! wait (at most 60 s) ends. At the agent's bound of forwards it waits a second for the prelude,
//! then answers `forward_exhausted`.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_wire::forward::{
    DIAL_TIMEOUT, DialFailure, MAX_PRELUDE_BYTES, PRELUDE_WAIT_AT_BOUND, RETRY_EVERY,
};
use agentrun_guest_wire::{ForwardPrelude, ForwardRefusal, ForwardReply};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::{Instant, sleep, timeout};

use crate::rest::Rest;

/// Reads a prelude: the parsed line and the bytes read past its newline.
pub async fn read_prelude<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<(ForwardPrelude, Vec<u8>), ForwardRefusal> {
    let mut buffer = [0u8; MAX_PRELUDE_BYTES];
    let mut filled = 0;
    loop {
        if let Some(newline) = buffer[..filled].iter().position(|b| *b == b'\n') {
            let prelude = ForwardPrelude::parse(&buffer[..=newline])
                .map_err(|_| ForwardRefusal::InvalidPrelude)?;
            return Ok((prelude, buffer[newline + 1..filled].to_vec()));
        }
        if filled == buffer.len() {
            return Err(ForwardRefusal::InvalidPrelude);
        }
        match reader.read(&mut buffer[filled..]).await {
            Ok(0) | Err(_) => return Err(ForwardRefusal::InvalidPrelude),
            Ok(read) => filled += read,
        }
    }
}

/// The timings of forwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForwardTimings {
    /// One dial's bound.
    pub dial: Duration,
    /// The pause between dials of a port that refuses, while a wait lasts.
    pub retry_every: Duration,
    /// How long a prelude may take.
    pub prelude: Duration,
    /// How long the agent waits for a prelude at its bound before it refuses.
    pub exhausted: Duration,
}

impl Default for ForwardTimings {
    fn default() -> ForwardTimings {
        ForwardTimings {
            dial: DIAL_TIMEOUT,
            retry_every: RETRY_EVERY,
            prelude: Duration::from_secs(10),
            exhausted: PRELUDE_WAIT_AT_BOUND,
        }
    }
}

fn classify(error: &io::Error) -> DialFailure {
    match error.kind() {
        io::ErrorKind::ConnectionRefused => DialFailure::Refused,
        io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable => {
            DialFailure::Unreachable
        }
        // A family the guest does not configure (no IPv6, say) holds no listener: it refuses.
        io::ErrorKind::AddrNotAvailable | io::ErrorKind::Unsupported => DialFailure::Refused,
        io::ErrorKind::TimedOut => DialFailure::TimedOut,
        _ => DialFailure::Other,
    }
}

async fn dial_one(address: IpAddr, port: u16, bound: Duration) -> Result<TcpStream, DialFailure> {
    match timeout(bound, TcpStream::connect(SocketAddr::new(address, port))).await {
        Err(_) => Err(DialFailure::TimedOut),
        Ok(Err(error)) => Err(classify(&error)),
        Ok(Ok(stream)) => {
            let _ = stream.set_nodelay(true);
            Ok(stream)
        }
    }
}

/// Dials the guest port: `127.0.0.1`, then `::1`, again while a port that refuses has time left
/// of `wait`.
pub async fn dial(
    port: u16,
    wait: Option<Duration>,
    timings: ForwardTimings,
) -> Result<TcpStream, ForwardRefusal> {
    let deadline = wait.map(|wait| Instant::now() + wait);
    loop {
        let v4 = match dial_one(IpAddr::V4(Ipv4Addr::LOCALHOST), port, timings.dial).await {
            Ok(stream) => return Ok(stream),
            Err(failure) => failure,
        };
        let v6 = match dial_one(IpAddr::V6(Ipv6Addr::LOCALHOST), port, timings.dial).await {
            Ok(stream) => return Ok(stream),
            Err(failure) => failure,
        };
        let refusal = ForwardRefusal::of_failed_dials(v4, v6);
        match deadline {
            Some(deadline)
                if refusal == ForwardRefusal::GuestPortRefused && Instant::now() < deadline =>
            {
                sleep(timings.retry_every).await;
            }
            _ => return Err(refusal),
        }
    }
}

async fn refuse<S: AsyncWrite + Unpin>(stream: &mut S, refusal: ForwardRefusal) {
    let line = ForwardReply::Refused(refusal).line();
    let _ = stream.write_all(line.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Refuses a forward once its prelude came: a peer that still writes when the connection closes
/// may lose the answer.
async fn refuse_prelude<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    refusal: ForwardRefusal,
    timings: ForwardTimings,
) {
    let _ = timeout(timings.exhausted, read_prelude(stream)).await;
    refuse(stream, refusal).await;
}

/// Serves one forward connection. Without a slot (`None`), the agent is at its bound: it waits
/// for the prelude, then refuses. One to the port of a daemon that `rest` holds wakes it before
/// the dial, and keeps it awake to its end.
pub async fn serve_forward<S>(
    mut stream: S,
    slot: Option<OwnedSemaphorePermit>,
    timings: ForwardTimings,
    rest: Option<&Arc<Rest>>,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if slot.is_none() {
        return refuse_prelude(&mut stream, ForwardRefusal::ForwardExhausted, timings).await;
    }
    let (prelude, leftover) = match timeout(timings.prelude, read_prelude(&mut stream)).await {
        Ok(Ok(read)) => read,
        Ok(Err(refusal)) => return refuse(&mut stream, refusal).await,
        Err(_) => return refuse(&mut stream, ForwardRefusal::InvalidPrelude).await,
    };
    let _talk = rest.and_then(|rest| rest.talk(prelude.port));
    let wait = prelude
        .wait_ms
        .map(|ms| Duration::from_millis(u64::from(ms)));
    let mut guest = match dial(prelude.port, wait, timings).await {
        Ok(guest) => guest,
        Err(refusal) => return refuse(&mut stream, refusal).await,
    };
    if stream
        .write_all(ForwardReply::Ok.line().as_bytes())
        .await
        .is_err()
    {
        return;
    }
    if !leftover.is_empty() && guest.write_all(&leftover).await.is_err() {
        return;
    }
    let _ = tokio::io::copy_bidirectional(&mut stream, &mut guest).await;
    drop(slot);
}

/// The forwards of one agent, held to their bound.
#[derive(Clone, Debug)]
pub struct Forwarder {
    slots: Arc<Semaphore>,
    timings: ForwardTimings,
    rest: Option<Arc<Rest>>,
}

impl Forwarder {
    /// Forwards at most `bound` connections at once.
    pub fn new(bound: usize, timings: ForwardTimings) -> Forwarder {
        Forwarder {
            slots: Arc::new(Semaphore::new(bound)),
            timings,
            rest: None,
        }
    }

    /// Wakes the daemon that `rest` holds for each forward to its port.
    pub fn waking(self, rest: Arc<Rest>) -> Forwarder {
        Forwarder {
            rest: Some(rest),
            ..self
        }
    }

    /// Refuses one forward connection: the guest is not to be reached now.
    pub async fn refuse<S: AsyncRead + AsyncWrite + Unpin>(&self, mut stream: S) {
        refuse_prelude(
            &mut stream,
            ForwardRefusal::GuestPortUnavailable,
            self.timings,
        )
        .await;
    }

    /// Serves one forward connection.
    pub async fn serve<S: AsyncRead + AsyncWrite + Unpin>(&self, stream: S) {
        let slot = Arc::clone(&self.slots).try_acquire_owned().ok();
        serve_forward(stream, slot, self.timings, self.rest.as_ref()).await;
    }
}

#[cfg(test)]
#[path = "forward.test.rs"]
mod tests;
