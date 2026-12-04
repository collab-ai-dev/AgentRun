//! The sweep of old address spaces: a timer descriptor, an "armed" flag and a list of
//! `(exec time, thread)`, oldest first. An exec that kept a space lists its thread; the sweep
//! lets go of each space 10 ms after its exec, and sets the timer for what stays, no sooner than
//! 1 ms after now. A sentry that made no timer lists nothing.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::log::{Level, Limit, Value};
use crate::platform::{CLOCK_MONOTONIC, Host, SysResult};
use crate::task::Thread;

/// A space goes this long after its exec.
pub const SWEEP_AFTER_NS: u64 = 10_000_000;
/// The least gap from now to the next sweep.
pub const SWEEP_GAP_NS: u64 = 1_000_000;
/// `TFD_TIMER_ABSTIME`.
pub const TFD_TIMER_ABSTIME: u32 = 1;

/// One listed old space: the exec's time and the thread whose slot keeps it.
type Entry = (u64, Weak<Thread>);

/// The sweep.
#[derive(Debug)]
pub struct Sweep {
    /// The timer descriptor, -1 with none.
    timer: AtomicI32,
    armed: AtomicBool,
    list: Lock<Vec<Entry>>,
}

impl Default for Sweep {
    fn default() -> Sweep {
        Sweep {
            timer: AtomicI32::new(-1),
            armed: AtomicBool::new(false),
            list: Lock::new(Vec::new()),
        }
    }
}

fn split_ns(ns: u64) -> (i64, i64) {
    (
        i64::try_from(ns / 1_000_000_000).unwrap_or(i64::MAX),
        (ns % 1_000_000_000) as i64,
    )
}

impl Sweep {
    /// Makes the sweep's timer: the end-wait thread that holds it polls it. Answers the timer's
    /// descriptor.
    pub fn start(&self, host: &dyn Host) -> SysResult<i32> {
        let fd = host.timerfd_create(CLOCK_MONOTONIC)?;
        self.timer.store(fd, Ordering::SeqCst);
        Ok(fd)
    }

    /// The timer descriptor, -1 with none.
    pub fn timer(&self) -> i32 {
        self.timer.load(Ordering::SeqCst)
    }

    /// Whether the timer is armed.
    pub fn armed(&self) -> bool {
        self.armed.load(Ordering::SeqCst)
    }

    /// The entries listed.
    #[track_caller]
    pub fn listed(&self) -> usize {
        self.list.lock().len()
    }

    /// Sets the timer for the absolute monotonic time `at`; a refusal ends the sweep.
    fn set(&self, kernel: &Kernel, at: u64) -> bool {
        let fd = self.timer();
        if fd < 0 {
            return false;
        }
        let (s, ns) = split_ns(at);
        match kernel
            .host()
            .timerfd_settime(fd, TFD_TIMER_ABSTIME, [0, 0, s, ns])
        {
            Ok(_) => true,
            Err(e) => {
                self.timer.store(-1, Ordering::SeqCst);
                let gone = std::mem::take(&mut *self.list.lock());
                drop(gone);
                kernel.log().record(
                    Level::Error,
                    Limit::None,
                    "sweep of old address spaces ended",
                    &[("errno", Value::Int(i64::from(e.0)))],
                );
                false
            }
        }
    }

    /// An exec that kept a space at `time` lists its thread; the first entry after an idle
    /// spell arms the timer for `time + 10 ms`.
    #[track_caller]
    pub fn list(&self, kernel: &Kernel, thread: &Arc<Thread>, time: u64) {
        if self.timer() < 0 {
            return;
        }
        self.list.lock().push((time, Arc::downgrade(thread)));
        if !self.armed.swap(true, Ordering::SeqCst) {
            self.set(kernel, time.saturating_add(SWEEP_AFTER_NS));
        }
    }

    /// A sweep at monotonic time `now` (an expiration's): each space due is let go, the rest
    /// stay, and the timer is set for them. Answers the spaces let go.
    #[track_caller]
    pub fn run(&self, kernel: &Kernel, now: u64) -> usize {
        let mut released = 0;
        loop {
            let taken = std::mem::take(&mut *self.list.lock());
            let mut stay: Vec<Entry> = Vec::new();
            for (time, weak) in taken {
                let Some(thread) = weak.upgrade() else {
                    continue;
                };
                if thread.old_space.kept_at() != Some(time) {
                    continue;
                }
                if time.saturating_add(SWEEP_AFTER_NS) <= now {
                    if thread.old_space.sweep(time) {
                        released += 1;
                    }
                } else {
                    stay.push((time, weak));
                }
            }
            if let Some(&(oldest, _)) = stay.first() {
                {
                    let mut l = self.list.lock();
                    let later = std::mem::take(&mut *l);
                    *l = stay;
                    l.extend(later);
                }
                let at = oldest
                    .saturating_add(SWEEP_AFTER_NS)
                    .max(now.saturating_add(SWEEP_GAP_NS));
                self.set(kernel, at);
                return released;
            }
            self.armed.store(false, Ordering::SeqCst);
            let pending = !self.list.lock().is_empty();
            if !pending || self.armed.swap(true, Ordering::SeqCst) {
                return released;
            }
        }
    }
}

#[cfg(test)]
#[path = "sweep.test.rs"]
mod tests;
