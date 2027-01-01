//! A send over the VirtIO Winsock provider. A send with zero peer credit queues no bytes: the
//! writer clears stale notifications, retries once (a credit update may have come between the
//! failed send and the clear), then waits for write readiness, all within the I/O deadline of
//! the stall. Any other send error ends the stream.

use std::io;
use std::time::{Duration, Instant};

/// The provider's error for a send while the peer grants no credit: `STATUS_BUFFER_TOO_SMALL`, a
/// kernel status and no Winsock code. The send queued no byte, and the connection is good.
const NO_SEND_CREDIT: i32 = 0xc000_0023_u32.cast_signed();

/// Winsock's "no progress now", which a blocking socket is not known to answer; it says the same.
const WOULD_BLOCK: i32 = 10_035;

/// What one send did.
#[derive(Debug)]
pub enum SendOutcome {
    /// Some bytes were queued.
    Sent(usize),
    /// The peer granted no credit: nothing was queued.
    NoCredit,
    /// The send failed: the stream ends.
    Failed(io::Error),
}

impl SendOutcome {
    /// What a send that failed with `code` did.
    pub fn of_error(code: i32) -> SendOutcome {
        match code {
            NO_SEND_CREDIT | WOULD_BLOCK => SendOutcome::NoCredit,
            _ => SendOutcome::Failed(io::Error::from_raw_os_error(code)),
        }
    }
}

/// A socket's send side.
pub trait RawSend {
    /// Sends from `bytes`.
    fn send(&self, bytes: &[u8]) -> SendOutcome;

    /// Clears the write notifications that came before this point. The provider keeps one after
    /// the credit it told of is used up, and a wait then ends at once, again and again.
    fn clear_notifications(&self) -> io::Result<()>;

    /// Waits until a send may make progress, at most `timeout`: whether it may.
    fn wait_writable(&self, timeout: Duration) -> io::Result<bool>;
}

/// Sends all of `bytes`, waiting for peer credit at most `io_timeout` for each stall.
pub fn send_all(socket: &impl RawSend, bytes: &[u8], io_timeout: Duration) -> io::Result<()> {
    let mut rest = bytes;
    let mut stalled: Option<Instant> = None;
    while !rest.is_empty() {
        match socket.send(rest) {
            SendOutcome::Sent(sent) if sent > 0 => {
                rest = rest.get(sent..).unwrap_or_default();
                stalled = None;
                continue;
            }
            SendOutcome::Failed(error) => return Err(error),
            SendOutcome::Sent(_) | SendOutcome::NoCredit => {}
        }
        let since = *stalled.get_or_insert_with(Instant::now);
        socket.clear_notifications()?;
        match socket.send(rest) {
            SendOutcome::Sent(sent) if sent > 0 => {
                rest = rest.get(sent..).unwrap_or_default();
                stalled = None;
                continue;
            }
            SendOutcome::Failed(error) => return Err(error),
            SendOutcome::Sent(_) | SendOutcome::NoCredit => {}
        }
        let left = io_timeout.saturating_sub(since.elapsed());
        if left.is_zero() || !socket.wait_writable(left)? {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the peer granted no credit within the I/O deadline",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "send.test.rs"]
mod tests;
