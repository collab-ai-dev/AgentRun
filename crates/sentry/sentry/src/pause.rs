//! A pause of the calling thread. The sentry's filter refuses `nanosleep`, so on Linux every
//! sleep of the sentry's own is a `ppoll` with no descriptor; elsewhere (a test host) it is the
//! standard library's sleep.

use std::time::Duration;

/// Pauses the calling thread for `d`.
#[cfg(target_os = "linux")]
pub fn pause(d: Duration) {
    crate::linux::platform::pause(d);
}

/// Pauses the calling thread for `d`.
#[cfg(not(target_os = "linux"))]
pub fn pause(d: Duration) {
    std::thread::sleep(d);
}
