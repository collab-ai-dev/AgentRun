//! The port-forward line protocol on vsock port 1025.
//!
//! The host sends one prelude line naming a guest port, `FORWARD <port>\n`, or
//! `FORWARD <port> <wait_ms>\n` to wait up to `wait_ms` (at most 60,000) for a port that refuses;
//! bytes after its newline are forwarded. The agent dials `127.0.0.1`, then `::1`, 2.2 s each, and
//! answers `OK\n` or `ERR <code>\n`, then copies bytes both ways with half-close.

use std::fmt;
use std::time::Duration;

use crate::error::{Error, LineSnafu};

/// The longest prelude, newline included.
pub const MAX_PRELUDE_BYTES: usize = 64;

/// The longest wait for a port that refuses.
pub const MAX_WAIT_MS: u32 = 60_000;

/// The bound of one dial inside the guest.
///
/// A server whose queue of new connections is full, as a small one's is after a tenth of a second
/// of standing still, has the kernel drop a connection's first packet. Linux sends it again after
/// one second, and from 6.5 again after two: a dial of one second would end just before the first
/// of them. Both dials together stay under the 5 s that the network process gives the forward.
pub const DIAL_TIMEOUT: Duration = Duration::from_millis(2_200);

/// The shortest and the longest pause of a waiting forward between two dials.
const RETRY_PAUSES: [Duration; 2] = [Duration::from_millis(2), Duration::from_millis(50)];

/// The pause of a forward that waited `waited` for a port that refuses, before it dials again: a
/// sixteenth of the wait so far, from 2 ms to 50 ms. A port that comes up is found late by a few
/// per cent of the time it took; one that never does costs twenty dials a second, not hundreds.
pub fn retry_pause(waited: Duration) -> Duration {
    (waited / 16).clamp(RETRY_PAUSES[0], RETRY_PAUSES[1])
}

/// How long the agent waits for a prelude at its connection bound before it answers
/// `forward_exhausted`.
pub const PRELUDE_WAIT_AT_BOUND: Duration = Duration::from_secs(1);

/// The longest answer line, newline included.
pub const MAX_REPLY_BYTES: usize = 32;

/// A forward's prelude: the guest port and how long to wait for it to accept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ForwardPrelude {
    /// The guest's TCP port, 1 to 65,535.
    pub port: u16,
    /// How long to wait, in ms, for a port that refuses; at most 60,000.
    pub wait_ms: Option<u32>,
}

impl ForwardPrelude {
    /// The prelude line, newline included.
    pub fn line(&self) -> String {
        match self.wait_ms {
            Some(wait) => format!("FORWARD {} {wait}\n", self.port),
            None => format!("FORWARD {}\n", self.port),
        }
    }

    /// Reads a prelude line, its newline included.
    pub fn parse(line: &[u8]) -> Result<ForwardPrelude, Error> {
        let refuse = |reason| refuse_line(line, reason);
        if line.len() > MAX_PRELUDE_BYTES {
            return refuse("a prelude is at most 64 bytes");
        }
        let Some(text) = line
            .strip_suffix(b"\n")
            .and_then(|t| std::str::from_utf8(t).ok())
        else {
            return refuse("a prelude is one line of text");
        };
        let Some(rest) = text.strip_prefix("FORWARD ") else {
            return refuse("a prelude starts with FORWARD");
        };
        let mut words = rest.split(' ');
        let port = words
            .next()
            .and_then(decimal)
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p != 0);
        let Some(port) = port else {
            return refuse("the guest port is 1 to 65,535");
        };
        let wait_ms = match words.next() {
            None => None,
            Some(word) => match decimal(word) {
                Some(wait) if wait <= MAX_WAIT_MS => Some(wait),
                _ => return refuse("the wait is 0 to 60,000 ms"),
            },
        };
        if words.next().is_some() {
            return refuse("a prelude names a port and a wait at most");
        }
        Ok(ForwardPrelude { port, wait_ms })
    }
}

/// Why the agent refused a forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForwardRefusal {
    /// The prelude did not parse.
    InvalidPrelude,
    /// The agent is at its bound of forwarded connections.
    ForwardExhausted,
    /// Both addresses refused the connection.
    GuestPortRefused,
    /// A dial timed out.
    GuestPortTimeout,
    /// An address was unreachable.
    GuestPortUnreachable,
    /// Any other failure.
    GuestPortUnavailable,
}

impl ForwardRefusal {
    /// Every refusal.
    pub const ALL: [ForwardRefusal; 6] = [
        ForwardRefusal::InvalidPrelude,
        ForwardRefusal::ForwardExhausted,
        ForwardRefusal::GuestPortRefused,
        ForwardRefusal::GuestPortTimeout,
        ForwardRefusal::GuestPortUnreachable,
        ForwardRefusal::GuestPortUnavailable,
    ];

    /// The refusal's code on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            ForwardRefusal::InvalidPrelude => "invalid_prelude",
            ForwardRefusal::ForwardExhausted => "forward_exhausted",
            ForwardRefusal::GuestPortRefused => "guest_port_refused",
            ForwardRefusal::GuestPortTimeout => "guest_port_timeout",
            ForwardRefusal::GuestPortUnreachable => "guest_port_unreachable",
            ForwardRefusal::GuestPortUnavailable => "guest_port_unavailable",
        }
    }

    /// The refusal of a forward whose two dials (`127.0.0.1`, then `::1`) both failed: a
    /// timeout if either timed out, else unreachable if either was unreachable, else refused
    /// only if both were refused, else unavailable.
    pub fn of_failed_dials(first: DialFailure, second: DialFailure) -> ForwardRefusal {
        let either = |f: DialFailure| first == f || second == f;
        if either(DialFailure::TimedOut) {
            ForwardRefusal::GuestPortTimeout
        } else if either(DialFailure::Unreachable) {
            ForwardRefusal::GuestPortUnreachable
        } else if first == DialFailure::Refused && second == DialFailure::Refused {
            ForwardRefusal::GuestPortRefused
        } else {
            ForwardRefusal::GuestPortUnavailable
        }
    }
}

impl fmt::Display for ForwardRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How one dial of a forward failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DialFailure {
    Refused,
    TimedOut,
    Unreachable,
    Other,
}

/// The agent's answer to a prelude.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ForwardReply {
    /// The guest port accepted; the stream is the guest port's from the next byte.
    Ok,
    /// The forward was refused and the connection ends.
    Refused(ForwardRefusal),
}

impl ForwardReply {
    /// The answer line, newline included.
    pub fn line(&self) -> String {
        match self {
            ForwardReply::Ok => "OK\n".to_string(),
            ForwardReply::Refused(code) => format!("ERR {code}\n"),
        }
    }

    /// Reads an answer line, its newline included.
    pub fn parse(line: &[u8]) -> Result<ForwardReply, Error> {
        if line.len() > MAX_REPLY_BYTES {
            return refuse_line(line, "a forward's answer is at most 32 bytes");
        }
        match line {
            b"OK\n" => Ok(ForwardReply::Ok),
            _ => {
                let code = line
                    .strip_prefix(b"ERR ")
                    .and_then(|rest| rest.strip_suffix(b"\n"))
                    .filter(|code| !code.is_empty());
                match code {
                    // A code this build does not know says as much: the port got nothing.
                    Some(code) => Ok(ForwardReply::Refused(
                        ForwardRefusal::ALL
                            .into_iter()
                            .find(|refusal| refusal.as_str().as_bytes() == code)
                            .unwrap_or(ForwardRefusal::GuestPortUnavailable),
                    )),
                    None => refuse_line(line, "a forward's answer is OK or ERR with a code"),
                }
            }
        }
    }
}

/// A decimal of one to five digits.
fn decimal(word: &str) -> Option<u32> {
    if (1..=5).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_digit()) {
        word.parse().ok()
    } else {
        None
    }
}

fn refuse_line<T>(line: &[u8], reason: &'static str) -> Result<T, Error> {
    LineSnafu {
        line: String::from_utf8_lossy(line).into_owned(),
        reason,
    }
    .fail()
}

#[cfg(test)]
#[path = "forward.test.rs"]
mod tests;
