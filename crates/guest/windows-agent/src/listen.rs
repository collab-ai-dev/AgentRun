//! The service's startup: the listeners bind within `LISTEN_TIMEOUT`, retried every second while
//! the provider or the device binding is not ready yet, with partial listeners closed between
//! attempts (an attempt that fails drops what it bound). The service control manager hears a
//! rising checkpoint before each attempt, with a hint that covers a slow one. A stop ends the wait
//! between two attempts. Access denial, an occupied port and an invalid argument fail at once; so
//! does anything the policy does not know.

use std::time::Duration;

use crate::bounds::Bounds;

/// Winsock's error codes the policy names.
pub mod codes {
    /// `WSAEINVAL`.
    pub const INVALID_ARGUMENT: i32 = 10022;
    /// `WSAEACCES`.
    pub const ACCESS_DENIED: i32 = 10013;
    /// `WSAEADDRINUSE`.
    pub const ADDRESS_IN_USE: i32 = 10048;
    /// `WSAEADDRNOTAVAIL`: the device is not bound yet.
    pub const ADDRESS_NOT_AVAILABLE: i32 = 10049;
    /// `WSAENETDOWN`.
    pub const NETWORK_DOWN: i32 = 10050;
    /// `WSAEINTR`: the call was cancelled.
    pub const INTERRUPTED: i32 = 10004;
    /// `WSAEMFILE`.
    pub const TOO_MANY_SOCKETS: i32 = 10024;
    /// `WSAECONNABORTED`.
    pub const CONNECTION_ABORTED: i32 = 10053;
    /// `WSAECONNRESET`: the peer was gone before the accept.
    pub const CONNECTION_RESET: i32 = 10054;
    /// `WSAENOBUFS`.
    pub const NO_BUFFERS: i32 = 10055;
    /// `WSAEPROTONOSUPPORT`.
    pub const PROTOCOL_NOT_SUPPORTED: i32 = 10043;
    /// `WSAESOCKTNOSUPPORT`.
    pub const SOCKET_TYPE_NOT_SUPPORTED: i32 = 10044;
    /// `WSAEAFNOSUPPORT`: the provider is not loaded yet.
    pub const FAMILY_NOT_SUPPORTED: i32 = 10047;
    /// `WSASYSNOTREADY`.
    pub const SYSTEM_NOT_READY: i32 = 10091;
    /// `WSAEINVALIDPROVIDER`.
    pub const INVALID_PROVIDER: i32 = 10105;
    /// `WSAEPROVIDERFAILEDINIT`.
    pub const PROVIDER_FAILED_INIT: i32 = 10106;
    /// `WSAENODEV`-like: the provider's device is absent (the agent's own code when no
    /// provider is enumerated).
    pub const NO_PROVIDER: i32 = -1;
    /// `STATUS_OBJECT_NAME_NOT_FOUND`, which the VirtIO provider passes on as it is while its
    /// device does not exist yet.
    pub const DEVICE_NOT_FOUND: i32 = 0xc000_0034_u32.cast_signed();
}

/// What startup does after a failed attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// A temporary provider or device-binding error: try again.
    Retry,
    /// Fail at once.
    Fatal,
}

/// The disposition of Winsock error `code`.
pub fn disposition(code: i32) -> Disposition {
    use codes::*;
    match code {
        ADDRESS_NOT_AVAILABLE
        | NETWORK_DOWN
        | NO_BUFFERS
        | PROTOCOL_NOT_SUPPORTED
        | SOCKET_TYPE_NOT_SUPPORTED
        | FAMILY_NOT_SUPPORTED
        | SYSTEM_NOT_READY
        | INVALID_PROVIDER
        | PROVIDER_FAILED_INIT
        | NO_PROVIDER
        | DEVICE_NOT_FOUND => Disposition::Retry,
        _ => Disposition::Fatal,
    }
}

/// The disposition of an accept that failed with Winsock error `code`: one connection's end and a
/// short system pass; anything else says that the listener is gone, and nobody reaches the
/// service through it any more.
pub fn accept_disposition(code: i32) -> Disposition {
    use codes::*;
    match code {
        INTERRUPTED | TOO_MANY_SOCKETS | CONNECTION_ABORTED | CONNECTION_RESET | NO_BUFFERS => {
            Disposition::Retry
        }
        _ => Disposition::Fatal,
    }
}

/// The pause after `failures` accepts in a row that failed for a moment: 10 ms, twice as long each
/// time, up to 1 s.
pub fn accept_pause(failures: u32) -> Duration {
    let doubled = 1u64 << failures.saturating_sub(1).min(7);
    Duration::from_millis((10 * doubled).min(1000))
}

/// One failed attempt: the step and its Winsock code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptError {
    /// What the attempt was doing.
    pub action: String,
    /// The Winsock code.
    pub code: i32,
}

/// How startup ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartupError {
    /// An error that fails at once.
    Fatal(AttemptError),
    /// Temporary errors past the deadline; the last one.
    TimedOut(AttemptError),
    /// The service was asked to stop.
    Stopped,
}

/// The wait the service control manager is asked to allow before the next checkpoint.
pub const WAIT_HINT: Duration = Duration::from_secs(45);

/// How long a wait between two attempts goes on after the service is asked to stop.
const STOP_POLL: Duration = Duration::from_millis(100);

/// What startup needs from its environment: the time since it began, a pause, the service control
/// manager's checkpoint, and whether it asked for a stop.
pub trait StartupClock {
    /// The time since startup began.
    fn elapsed(&self) -> Duration;
    /// Waits `pause`.
    fn sleep(&self, pause: Duration);
    /// Reports checkpoint `number` with the wait the manager should allow before the next.
    fn checkpoint(&self, number: u32, wait_hint: Duration);
    /// Whether the service was asked to stop.
    fn is_stopping(&self) -> bool;
}

/// Binds with `attempt` until it succeeds, retrying temporary errors every `listen_retry`
/// within `listen_timeout`.
pub fn bind_with_retry<L>(
    bounds: &Bounds,
    clock: &impl StartupClock,
    mut attempt: impl FnMut() -> Result<L, AttemptError>,
) -> Result<L, StartupError> {
    let mut checkpoint = 0u32;
    loop {
        checkpoint += 1;
        clock.checkpoint(checkpoint, WAIT_HINT);
        match attempt() {
            Ok(listeners) => return Ok(listeners),
            Err(error) => {
                if disposition(error.code) == Disposition::Fatal {
                    return Err(StartupError::Fatal(error));
                }
                if clock.elapsed() + bounds.listen_retry > bounds.listen_timeout {
                    return Err(StartupError::TimedOut(error));
                }
                let mut left = bounds.listen_retry;
                while !left.is_zero() {
                    if clock.is_stopping() {
                        return Err(StartupError::Stopped);
                    }
                    let pause = left.min(STOP_POLL);
                    clock.sleep(pause);
                    left -= pause;
                }
                if clock.is_stopping() {
                    return Err(StartupError::Stopped);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "listen.test.rs"]
mod tests;
