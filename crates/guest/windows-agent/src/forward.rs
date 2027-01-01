//! The port-forward line protocol on vsock port 1025.
//!
//! The host sends one prelude line of at most 64 bytes naming a guest port; the service dials
//! `127.0.0.1`, then `::1`, 2.2 s each, with `TCP_NODELAY`, retrying a port that refuses within
//! the prelude's wait, with pauses that grow with it; it answers `OK` or `ERR <code>`, then copies bytes both ways
//! with half-close. An open forward reads with no deadline, so an idle forward wakes no thread.
//! A connection that breaks breaks the other: neither side takes what it got for all there was. At
//! its bound the service waits up to 1 s for the prelude, then answers `forward_exhausted`; before
//! the node bound the service it answers `guest_port_unavailable` the same way.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_guest_wire::forward::{
    DIAL_TIMEOUT, DialFailure, MAX_PRELUDE_BYTES, PRELUDE_WAIT_AT_BOUND, retry_pause,
};
use agentrun_guest_wire::{ForwardPrelude, ForwardRefusal, ForwardReply};

use crate::transport::{Transport, copy};

/// How one dial failed.
pub fn dial_failure(error: &io::Error) -> DialFailure {
    match error.kind() {
        io::ErrorKind::ConnectionRefused => DialFailure::Refused,
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => DialFailure::TimedOut,
        io::ErrorKind::HostUnreachable
        | io::ErrorKind::NetworkUnreachable
        | io::ErrorKind::AddrNotAvailable => DialFailure::Unreachable,
        _ => DialFailure::Other,
    }
}

/// Dials the guest port a prelude names on loopback.
pub fn dial(prelude: &ForwardPrelude) -> Result<TcpStream, ForwardRefusal> {
    let wait = Duration::from_millis(u64::from(prelude.wait_ms.unwrap_or(0)));
    let started = Instant::now();
    let addresses = [
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), prelude.port),
        SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), prelude.port),
    ];
    loop {
        let mut failures = [DialFailure::Other; 2];
        for (slot, address) in failures.iter_mut().zip(addresses) {
            match TcpStream::connect_timeout(&address, DIAL_TIMEOUT) {
                Ok(stream) => {
                    let _ = stream.set_nodelay(true);
                    return Ok(stream);
                }
                Err(error) => *slot = dial_failure(&error),
            }
        }
        let refusal = ForwardRefusal::of_failed_dials(failures[0], failures[1]);
        if refusal != ForwardRefusal::GuestPortRefused || started.elapsed() >= wait {
            return Err(refusal);
        }
        std::thread::sleep(retry_pause(started.elapsed()));
    }
}

/// Reads a prelude line within `deadline`: the line and the bytes after it.
fn read_prelude(stream: &dyn Transport, deadline: Duration) -> Option<(Vec<u8>, Vec<u8>)> {
    let _ = stream.set_read_deadline(Some(deadline));
    let mut buffer = Vec::with_capacity(MAX_PRELUDE_BYTES);
    let mut chunk = [0u8; MAX_PRELUDE_BYTES];
    let started = Instant::now();
    loop {
        if let Some(end) = buffer.iter().position(|&b| b == b'\n') {
            let rest = buffer.split_off(end + 1);
            return Some((buffer, rest));
        }
        if buffer.len() >= MAX_PRELUDE_BYTES || started.elapsed() >= deadline {
            return None;
        }
        let room = MAX_PRELUDE_BYTES - buffer.len();
        match stream.receive(&mut chunk[..room]) {
            Ok(0) | Err(_) => return None,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
        }
    }
}

/// Serves one forward connection until both directions end, or answers `refusal`; `dial` reaches
/// the guest port.
pub fn serve_forward<T: Transport>(
    stream: Arc<T>,
    refusal: Option<ForwardRefusal>,
    io_timeout: Duration,
    dial: impl Fn(&ForwardPrelude) -> Result<TcpStream, ForwardRefusal>,
) {
    let answer = |reply: ForwardReply| stream.send_all(reply.line().as_bytes());
    if let Some(refusal) = refusal {
        let _ = read_prelude(&*stream, PRELUDE_WAIT_AT_BOUND);
        let _ = answer(ForwardReply::Refused(refusal));
        stream.close();
        return;
    }
    let Some((line, rest)) = read_prelude(&*stream, io_timeout) else {
        let _ = answer(ForwardReply::Refused(ForwardRefusal::InvalidPrelude));
        stream.close();
        return;
    };
    let prelude = match ForwardPrelude::parse(&line) {
        Ok(prelude) => prelude,
        Err(_) => {
            let _ = answer(ForwardReply::Refused(ForwardRefusal::InvalidPrelude));
            stream.close();
            return;
        }
    };
    let guest = match dial(&prelude) {
        Ok(guest) => Arc::new(guest),
        Err(refusal) => {
            let _ = answer(ForwardReply::Refused(refusal));
            stream.close();
            return;
        }
    };
    if answer(ForwardReply::Ok).is_err() || (!rest.is_empty() && guest.send_all(&rest).is_err()) {
        stream.close();
        guest.close();
        return;
    }
    // An open forward reads with no deadline.
    let _ = stream.set_read_deadline(None);
    let _ = guest.set_read_deadline(None);
    let back = {
        let stream = Arc::clone(&stream);
        let guest = Arc::clone(&guest);
        std::thread::Builder::new()
            .name("agentrun-forward".to_string())
            .stack_size(64 << 10)
            .spawn(move || {
                let mut buf = vec![0u8; 32 << 10];
                copy(&*guest, &*stream, &mut buf)
            })
    };
    let Ok(back) = back else {
        stream.close();
        guest.close();
        return;
    };
    let mut buf = vec![0u8; 32 << 10];
    let there = copy(&*stream, &*guest, &mut buf);
    // An aborted forward stays so: a close would tell both sides that they have all of it.
    if matches!((there, back.join()), (Ok(_), Ok(Ok(_)))) {
        stream.close();
        guest.close();
    }
}

#[cfg(test)]
#[path = "forward.test.rs"]
mod tests;
