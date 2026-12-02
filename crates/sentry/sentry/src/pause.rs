//! A pause of the calling thread. The sentry's filter refuses `nanosleep`, so on x86_64 Linux
//! every sleep of the sentry's own is a `ppoll` with no descriptor; elsewhere (a test host) it is
//! the standard library's sleep.

use std::time::Duration;

/// Pauses the calling thread for `d`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn pause(d: Duration) {
    crate::linux::platform::pause(d);
}

/// Pauses the calling thread for `d`.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub fn pause(d: Duration) {
    std::thread::sleep(d);
}
