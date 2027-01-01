//! The asynchronous event watcher: one plain sentry thread, started at the first signalling
//! timer, the first CPU-time watch or the first `O_ASYNC` file, that takes the events of the
//! watcher's signalfd in rounds and dispatches them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::platform::{Errno, SysResult};

/// One event of the watcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AsyncEvent {
    /// A guest timer fired: its key (0 is the CPU tick) and its overrun.
    Timer { key: u64, overrun: i32 },
    /// I/O on a real descriptor with `O_ASYNC`.
    Io { fd: i32, band: i64 },
    /// The guest kernel's signal queue was full: every flagged file may signal.
    Overflow,
}

/// The dispatch of the I/O events, which the I/O subsystem sets.
pub type IoHandler = fn(&Arc<Kernel>, &AsyncEvent);

#[derive(Debug, Default)]
struct Start {
    started: bool,
}

/// The watcher.
#[derive(Debug)]
pub struct Watcher {
    start: Lock<Start>,
    taking: Lock<()>,
    round: AtomicU64,
    io: OnceLock<IoHandler>,
}

impl Default for Watcher {
    fn default() -> Watcher {
        Watcher {
            start: Lock::with_class(Start::default(), "signals::watcher::start"),
            taking: Lock::with_class((), "signals::watcher::taking"),
            round: AtomicU64::new(0),
            io: OnceLock::new(),
        }
    }
}

impl Watcher {
    /// Starts the watcher once; a watcher that cannot start answers `EAGAIN`. The start lock is
    /// never held through a dispatch.
    #[track_caller]
    pub fn ensure(&self, kernel: &Arc<Kernel>) -> SysResult<()> {
        let mut s = self.start.lock();
        if s.started {
            return Ok(());
        }
        let host = Arc::clone(kernel.host());
        host.async_prepare().map_err(|_| Errno::EAGAIN)?;
        let weak = Arc::downgrade(kernel);
        let thread_host = Arc::clone(&host);
        host.spawn(Box::new(move || watch(&thread_host, &weak)))
            .map_err(|_| Errno::EAGAIN)?;
        s.started = true;
        Ok(())
    }

    /// Whether the watcher started.
    #[track_caller]
    pub fn started(&self) -> bool {
        self.start.lock().started
    }

    /// Sets the dispatch of I/O events, once.
    pub fn set_io(&self, handler: IoHandler) {
        let _ = self.io.set(handler);
    }

    /// The round counter: odd during a round.
    pub fn round(&self) -> u64 {
        self.round.load(Ordering::SeqCst)
    }

    /// One round: under the taking lock, the counter odd, every event taken and dispatched,
    /// the counter even.
    #[track_caller]
    pub fn take_round(&self, kernel: &Arc<Kernel>) {
        let _g = self.taking.lock();
        self.round.fetch_add(1, Ordering::SeqCst);
        let mut events = Vec::new();
        let _ = kernel.host().async_take(&mut events);
        for e in &events {
            match *e {
                AsyncEvent::Timer { key, overrun } => crate::time::fire(kernel, key, overrun),
                AsyncEvent::Io { .. } | AsyncEvent::Overflow => {
                    if let Some(h) = self.io.get() {
                        h(kernel, e);
                    }
                }
            }
        }
        self.round.fetch_add(1, Ordering::SeqCst);
    }

    /// Waits for a round in progress to end: the look after a call that found the counter odd.
    #[track_caller]
    pub fn wait_round(&self) {
        drop(self.taking.lock());
    }
}

/// The watcher thread's loop. It waits with no end: the kernel lives as long as the process does,
/// and an idle sandbox wakes no thread. (A host of the tests, whose kernels end before the
/// process, returns from the wait now and then, and the loop ends with its kernel.)
fn watch(host: &Arc<dyn crate::platform::Host>, kernel: &Weak<Kernel>) {
    loop {
        let waiting = host.async_poll(None);
        let Some(k) = kernel.upgrade() else {
            return;
        };
        if matches!(waiting, Ok(true)) {
            k.signals.watcher.take_round(&k);
        }
    }
}
