//! The service's startup: the listeners bind within `LISTEN_TIMEOUT`, retried every second while
//! the provider or the device binding is not ready yet, with partial listeners closed between
//! attempts (an attempt that fails drops what it bound). The service control manager hears a
//! rising checkpoint before each attempt. Access denial, an occupied port and an invalid
//! argument fail at once; so does anything the policy does not know.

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
        | NO_PROVIDER => Disposition::Retry,
        _ => Disposition::Fatal,
    }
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
}

/// What startup needs from its environment: the time since it began, a pause, and the service
/// control manager's checkpoint.
pub trait StartupClock {
    /// The time since startup began.
    fn elapsed(&self) -> Duration;
    /// Waits `pause`.
    fn sleep(&self, pause: Duration);
    /// Reports checkpoint `number` with the wait the manager should allow before the next.
    fn checkpoint(&self, number: u32, wait_hint: Duration);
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
        clock.checkpoint(checkpoint, bounds.listen_retry * 3);
        match attempt() {
            Ok(listeners) => return Ok(listeners),
            Err(error) => {
                if disposition(error.code) == Disposition::Fatal {
                    return Err(StartupError::Fatal(error));
                }
                if clock.elapsed() + bounds.listen_retry > bounds.listen_timeout {
                    return Err(StartupError::TimedOut(error));
                }
                clock.sleep(bounds.listen_retry);
            }
        }
    }
}

#[cfg(test)]
#[path = "listen.test.rs"]
mod tests;
