//! Kicks: a thread brought out of its application, so that it reads what another thread changed
//! for it. A kick never gives up.

use std::sync::atomic::Ordering;

use crate::log::{Level, Limit, LogSink, Value};
use crate::platform::Errno;
use crate::task::Thread;
use crate::task::thread::IN_APPLICATION;

/// The kick yields the CPU every this many tries.
pub const YIELD_EVERY: u64 = 64;
/// At this many tries the kick writes "kick still waits" to the log once, and goes on.
pub const LOG_AT: u64 = 100_000;

impl Thread {
    /// Kicks the thread out of its application, if it is in it. At each try:
    ///
    /// 1. "in application" clear: return;
    /// 2. a host thread ID of 0 or less (the thread ended): return;
    /// 3. no address space (no application runs): return;
    /// 4. kick: success and `ESRCH` return, `EAGAIN` tries again (the thread is between the start
    ///    of its enter and the switch, or between the exit and the clear of "in application");
    /// 5. any other error tries again when "in application" is now clear or the host thread
    ///    changed; otherwise it stops the sentry: no kick is owed, and going on would leave a
    ///    thread that no signal reaches.
    pub fn kick(&self, log: &dyn LogSink) {
        let mut tries: u64 = 0;
        loop {
            if self.progress.load(Ordering::SeqCst) & IN_APPLICATION == 0 {
                return;
            }
            let tid = self.host_tid.load(Ordering::SeqCst);
            if tid <= 0 {
                return;
            }
            let Some(space) = self.space() else {
                return;
            };
            match space.kick(tid) {
                Ok(()) => return,
                Err(e) if e == Errno::ESRCH => return,
                Err(e) if e == Errno::EAGAIN => {}
                Err(e) => {
                    let left = self.progress.load(Ordering::SeqCst) & IN_APPLICATION == 0;
                    let moved = self.host_tid.load(Ordering::SeqCst) != tid;
                    if !left && !moved {
                        panic!("a kick of host thread {tid} failed with {e} while it runs");
                    }
                }
            }
            tries += 1;
            if tries.is_multiple_of(YIELD_EVERY) {
                std::thread::yield_now();
            }
            if tries == LOG_AT {
                log.record(
                    Level::Warn,
                    Limit::Watchdog,
                    "kick still waits",
                    &[
                        ("tid", Value::Int(i64::from(tid))),
                        ("tries", Value::Uint(tries)),
                    ],
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "kick.test.rs"]
mod tests;
