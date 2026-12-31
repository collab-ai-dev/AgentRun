//! The port-forward line protocol. The host sends `FORWARD <port>\n` (or `FORWARD <port>
//! <wait_ms>\n`), a prelude of at most 64 bytes; the agent dials the guest's loopback, answers
//! `OK\n` or `ERR <code>\n`, and copies bytes both ways with half-close. Bytes after the
//! prelude's newline are forwarded.
//!
//! The agent dials `127.0.0.1` first, then `::1`, 2.2 s each, with `TCP_NODELAY`. The refusal
//! is `guest_port_timeout` if either dial timed out, else `guest_port_unreachable` if either was
//! unreachable, else `guest_port_refused` only if both were refused, else
//! `guest_port_unavailable`. With a wait, a port that refuses is tried again, with pauses that
//! grow with the wait, until it (at most 60 s) ends. At the agent's bound of forwards it waits a
//! second for the prelude, then answers `forward_exhausted`. A forward that waits holds none of
//! those places but one of its own kind: ports that nothing serves take no place of one that
//! answers.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use agentrun_guest_wire::forward::{
    DIAL_TIMEOUT, DialFailure, MAX_PRELUDE_BYTES, PRELUDE_WAIT_AT_BOUND, retry_pause,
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
    /// How long a prelude may take.
    pub prelude: Duration,
    /// How long the agent waits for a prelude at its bound before it refuses.
    pub exhausted: Duration,
}

impl Default for ForwardTimings {
    fn default() -> ForwardTimings {
        ForwardTimings {
            dial: DIAL_TIMEOUT,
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
    let began = Instant::now();
    match (dial_once(port, timings).await, wait) {
        (Err(ForwardRefusal::GuestPortRefused), Some(wait)) => {
            dial_again(port, began, wait, timings).await
        }
        (answer, _) => answer,
    }
}

/// One round of dials: `127.0.0.1`, then `::1`.
async fn dial_once(port: u16, timings: ForwardTimings) -> Result<TcpStream, ForwardRefusal> {
    let v4 = match dial_one(IpAddr::V4(Ipv4Addr::LOCALHOST), port, timings.dial).await {
        Ok(stream) => return Ok(stream),
        Err(failure) => failure,
    };
    match dial_one(IpAddr::V6(Ipv6Addr::LOCALHOST), port, timings.dial).await {
        Ok(stream) => Ok(stream),
        Err(v6) => Err(ForwardRefusal::of_failed_dials(v4, v6)),
    }
}

/// The later rounds for a port that refused the first, until `wait` from `began` is over.
async fn dial_again(
    port: u16,
    began: Instant,
    wait: Duration,
    timings: ForwardTimings,
) -> Result<TcpStream, ForwardRefusal> {
    loop {
        let waited = began.elapsed();
        if waited >= wait {
            return Err(ForwardRefusal::GuestPortRefused);
        }
        sleep(retry_pause(waited)).await;
        match dial_once(port, timings).await {
            Err(ForwardRefusal::GuestPortRefused) => {}
            answer => return answer,
        }
    }
}

/// A connection to the loopback's `port` for a question of the agent's own (a health check, a
/// hook's request), within the time its caller gives: `127.0.0.1`, then `::1`, as a forward
/// dials, so a program that serves one family alone is asked where a client reaches it. The
/// error is the first address's.
pub async fn connect_loopback(port: u16) -> io::Result<TcpStream> {
    match TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await {
        Ok(stream) => Ok(stream),
        Err(error) => TcpStream::connect((Ipv6Addr::LOCALHOST, port))
            .await
            .map_err(|_| error),
    }
}

/// The `Host` of a request over a connection of [`connect_loopback`].
pub fn loopback_host(stream: &TcpStream, port: u16) -> String {
    stream.peer_addr().map_or_else(
        |_| format!("127.0.0.1:{port}"),
        |address| address.to_string(),
    )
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

/// The most forwards that wait for a port at once, beside the ones that are open.
pub const WAITING_FORWARDS: usize = 64;

/// The forwards of one agent, held to their bound.
#[derive(Clone, Debug)]
pub struct Forwarder {
    slots: Arc<Semaphore>,
    /// The places of the forwards that wait for a port.
    waits: Arc<Semaphore>,
    timings: ForwardTimings,
    rest: Option<Arc<Rest>>,
}

impl Forwarder {
    /// Forwards at most `bound` connections at once, and lets [`WAITING_FORWARDS`] more wait for
    /// their port.
    pub fn new(bound: usize, timings: ForwardTimings) -> Forwarder {
        Forwarder {
            slots: Arc::new(Semaphore::new(bound)),
            waits: Arc::new(Semaphore::new(WAITING_FORWARDS)),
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

    /// Serves one forward connection. At its bound the agent waits for the prelude, then refuses.
    /// A forward to the port of a daemon that the rest holds wakes it before the dial, and keeps
    /// it awake to its end.
    pub async fn serve<S: AsyncRead + AsyncWrite + Unpin>(&self, mut stream: S) {
        let timings = self.timings;
        let Some(slot) = self.slot() else {
            return refuse_prelude(&mut stream, ForwardRefusal::ForwardExhausted, timings).await;
        };
        let (prelude, leftover) = match timeout(timings.prelude, read_prelude(&mut stream)).await {
            Ok(Ok(read)) => read,
            Ok(Err(refusal)) => return refuse(&mut stream, refusal).await,
            Err(_) => return refuse(&mut stream, ForwardRefusal::InvalidPrelude).await,
        };
        let _talk = self.rest.as_ref().and_then(|rest| rest.talk(prelude.port));
        let (mut guest, _slot) = match self.reach(prelude, slot).await {
            Ok(reached) => reached,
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
    }

    /// A place of an open forward, if one is free.
    fn slot(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.slots).try_acquire_owned().ok()
    }

    /// The connection a prelude asks for, with the place it is open in. A port that refused the
    /// first round is waited for in a place of the waiting ones: `slot` is another forward's
    /// meanwhile.
    async fn reach(
        &self,
        prelude: ForwardPrelude,
        slot: OwnedSemaphorePermit,
    ) -> Result<(TcpStream, OwnedSemaphorePermit), ForwardRefusal> {
        let began = Instant::now();
        let refusal = match dial_once(prelude.port, self.timings).await {
            Ok(guest) => return Ok((guest, slot)),
            Err(refusal) => refusal,
        };
        let wait = Duration::from_millis(u64::from(prelude.wait_ms.unwrap_or(0)));
        if refusal != ForwardRefusal::GuestPortRefused || wait.is_zero() {
            return Err(refusal);
        }
        let _place = self
            .waits
            .try_acquire()
            .map_err(|_| ForwardRefusal::ForwardExhausted)?;
        drop(slot);
        let guest = dial_again(prelude.port, began, wait, self.timings).await?;
        let slot = self.slot().ok_or(ForwardRefusal::ForwardExhausted)?;
        Ok((guest, slot))
    }
}

#[cfg(test)]
#[path = "forward.test.rs"]
mod tests;
