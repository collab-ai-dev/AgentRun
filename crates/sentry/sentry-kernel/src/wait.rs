//! Waiting, waking and interruption.
//!
//! A thread waits with one primitive, [`Thread::block_until`]: block until a condition holds, a
//! deadline passes or the thread is interrupted. Every operation on the park word, the interrupted
//! flag and the progress word's "in application" bit is sequentially consistent (but the last
//! store of an enter's end); a weaker order loses a kick.
//!
//! A wake makes the condition true, then swaps the word to notified: a parked waiter gets an
//! unpark, a polling one an eventfd write, any other state no call. No order of a wake and a wait
//! leaves the waiter asleep: the waiter's compare-and-set fails after a wake, and a wake after the
//! compare-and-set finds the state it must end.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::log::LogSink;
use crate::platform::{Errno, Host, HostFd, POLLIN, PollEntry, monotonic_ns};
use crate::task::Thread;
use crate::task::thread::{PARK_EMPTY, PARK_NOTIFIED, PARK_PARKED, PARK_POLLING};

/// A wait's deadline on the monotonic clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deadline {
    /// Monotonic nanoseconds.
    pub at_ns: u64,
    /// The form with the slack: a wait whose end passed before it slept still sleeps once, for
    /// 1 ns, which the guest kernel stretches by the thread's timer slack.
    pub slack: bool,
}

/// How a wait ended other than by its condition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitEnd {
    Interrupted,
    Timeout,
    Error(Errno),
}

/// What a wait sleeps on.
#[derive(Debug)]
pub enum Watch<'a> {
    /// The park word alone.
    Park,
    /// These descriptors and the thread's wake eventfd. The poll's answers stay in the entries,
    /// where the condition reads them.
    Fds(&'a mut Vec<PollEntry>),
}

impl Thread {
    /// Blocks until `cond` answers a value, the deadline passes or the thread is interrupted.
    ///
    /// Each round checks the condition, then the interrupted flag, then the deadline; lets the
    /// old address space go; marks the thread waiting (so the watchdog never counts it stuck);
    /// and sleeps on the park word or polls. After every sleep, and after a failed
    /// compare-and-set (whose wake it takes as its own), it stores the word empty and goes round.
    pub fn block_until<T>(
        &self,
        host: &Arc<dyn Host>,
        deadline: Option<Deadline>,
        mut watch: Watch<'_>,
        mut cond: impl FnMut(&[PollEntry]) -> Option<T>,
    ) -> Result<T, WaitEnd> {
        let mut timed = deadline.is_none_or(|d| !d.slack);
        // Room for the wake entry a poll pushes and pops, so the caller's list never grows.
        if let Watch::Fds(fds) = &mut watch {
            fds.reserve(1);
        }
        loop {
            let seen: &[PollEntry] = match &watch {
                Watch::Park => &[],
                Watch::Fds(fds) => fds,
            };
            if let Some(v) = cond(seen) {
                return Ok(v);
            }
            if self.interrupted.load(Ordering::SeqCst) {
                return Err(WaitEnd::Interrupted);
            }
            let timeout = match deadline {
                None => None,
                Some(d) => {
                    let now = monotonic_ns(&**host);
                    if now < d.at_ns {
                        timed = true;
                        Some(d.at_ns - now)
                    } else if !timed && now < d.at_ns.saturating_add(self.timer_slack()) {
                        timed = true;
                        Some(1)
                    } else {
                        return Err(WaitEnd::Timeout);
                    }
                }
            };
            self.old_space.let_go();
            if timeout.is_some() {
                self.give_slack(&**host);
            }
            match &mut watch {
                Watch::Park => self.park_once(&**host, timeout),
                Watch::Fds(fds) => self.poll_once(host, fds, timeout)?,
            }
        }
    }

    /// One sleep on the park word.
    fn park_once(&self, host: &dyn Host, timeout: Option<u64>) {
        if self
            .park
            .compare_exchange(PARK_EMPTY, PARK_PARKED, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.waiting.store(true, Ordering::Relaxed);
            host.park(&self.park, PARK_PARKED, timeout);
            self.waiting.store(false, Ordering::Relaxed);
        }
        self.park.store(PARK_EMPTY, Ordering::SeqCst);
    }

    /// One poll of the descriptors and the wake eventfd.
    fn poll_once(
        &self,
        host: &Arc<dyn Host>,
        fds: &mut Vec<PollEntry>,
        timeout: Option<u64>,
    ) -> Result<(), WaitEnd> {
        let wake = self
            .wake_fd(host)
            .map_err(|_| WaitEnd::Error(Errno::ENOMEM))?;
        let mut answer = Ok(0);
        if self
            .park
            .compare_exchange(PARK_EMPTY, PARK_POLLING, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            for e in fds.iter_mut() {
                e.revents = 0;
            }
            fds.push(PollEntry {
                fd: wake,
                events: POLLIN,
                revents: 0,
            });
            self.waiting.store(true, Ordering::Relaxed);
            answer = host.poll(fds, timeout);
            self.waiting.store(false, Ordering::Relaxed);
            if let Some(w) = fds.pop()
                && w.revents & POLLIN != 0
            {
                let mut count = [0u8; 8];
                let _ = host.read(wake, &mut count);
            }
        }
        self.park.store(PARK_EMPTY, Ordering::SeqCst);
        match answer {
            Err(e) if e != Errno::EINTR => Err(WaitEnd::Error(e)),
            _ => Ok(()),
        }
    }

    /// The wake eventfd, made at the first wait on descriptors.
    fn wake_fd(&self, host: &Arc<dyn Host>) -> Result<i32, Errno> {
        if let Some(fd) = self.wake_fd.get() {
            return Ok(fd.raw());
        }
        let raw = host.eventfd(0, false)?;
        let fd = HostFd::new(raw, Arc::clone(host));
        // A thread makes its own eventfd; no other thread sets it.
        let fd = self.wake_fd.get_or_init(|| fd);
        Ok(fd.raw())
    }

    /// Gives the sentry thread the tenant's timer slack, only when it differs from the slack it
    /// has.
    fn give_slack(&self, host: &dyn Host) {
        let want = self.slack.load(Ordering::Relaxed);
        if want != self.host_slack.load(Ordering::Relaxed) && host.set_timer_slack(want).is_ok() {
            self.host_slack.store(want, Ordering::Relaxed);
        }
    }

    /// Wakes the thread: the caller made its condition true first.
    pub fn wake(&self, host: &dyn Host) {
        match self.park.swap(PARK_NOTIFIED, Ordering::SeqCst) {
            PARK_PARKED => host.unpark(&self.park),
            PARK_POLLING => {
                if let Some(fd) = self.wake_fd.get() {
                    let _ = host.write(fd.raw(), &1u64.to_ne_bytes());
                }
            }
            _ => {}
        }
    }

    /// Interrupts the thread: sets the interrupted flag, wakes it, then brings it out of its
    /// application with a kick, which never gives up. Senders store their state before.
    pub fn interrupt(&self, host: &dyn Host, log: &dyn LogSink) {
        self.interrupted.store(true, Ordering::SeqCst);
        self.wake(host);
        self.kick(log);
    }

    /// The start of signal delivery: loads the flag and stores false only when it was set. The
    /// clear of a set flag is a sequentially consistent store, a full barrier: the thread reads
    /// its end word only after it.
    pub fn take_interrupt(&self) -> bool {
        if self.interrupted.load(Ordering::SeqCst) {
            self.interrupted.store(false, Ordering::SeqCst);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
#[path = "wait.test.rs"]
mod tests;
