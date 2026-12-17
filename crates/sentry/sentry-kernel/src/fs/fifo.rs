//! The blocking opens of a FIFO. The sentry's real descriptors are non-blocking, so the guest
//! answers a write-only open with no reader `ENXIO` and a read-only open at once. A blocking
//! write-only open whose real open answers `ENXIO` waits: it tries again every 20 ms (a reader's
//! open, of the sentry or outside it, ends the wait). A blocking read-only open waits for a
//! writer: a write open of the same FIFO through the sentry since the wait began, or input or a
//! hang-up on its descriptor (a writer outside the sentry). A signal ends either wait with
//! `ERESTARTSYS`.

use super::types::FileId;
use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, PollEntry, SysResult, monotonic_ns};
use crate::wait::{Deadline, WaitEnd, Watch};

/// How long a wait sleeps before it looks again.
const RETRY_NS: u64 = 20_000_000;

/// The FIFOs a blocking read-only open waits on now, by device and inode: how many wait, and
/// the write opens through the sentry while any waits. A FIFO nobody waits on has no entry.
#[derive(Debug)]
pub struct Fifos {
    waited: Lock<FastMap<(u64, u64), Waited>>,
}

/// The waits on one FIFO and its write opens since the first of them began.
#[derive(Debug, Default)]
struct Waited {
    waits: u32,
    write_opens: u64,
}

/// One wait on a FIFO; its end takes the FIFO's entry away when it was the last.
struct Wait<'a> {
    fifos: &'a Fifos,
    key: (u64, u64),
    /// The write opens when the wait began.
    start: u64,
}

impl Default for Fifos {
    fn default() -> Fifos {
        Fifos {
            waited: Lock::with_class(fast_map(), "fs::fifo writes"),
        }
    }
}

impl Fifos {
    /// Begins a wait on the FIFO `id`.
    fn wait(&self, id: &FileId) -> Wait<'_> {
        let key = (id.dev, id.ino);
        let mut map = self.waited.lock();
        let w = map.entry(key).or_default();
        w.waits += 1;
        Wait {
            fifos: self,
            key,
            start: w.write_opens,
        }
    }

    /// Whether the FIFO of `wait` was opened for writing through the sentry since it began.
    fn written(&self, wait: &Wait<'_>) -> bool {
        self.waited
            .lock()
            .get(&wait.key)
            .is_some_and(|w| w.write_opens != wait.start)
    }

    /// Notes a write open of a FIFO, for the waits on it.
    pub fn opened_for_write(&self, id: &FileId) {
        if let Some(w) = self.waited.lock().get_mut(&(id.dev, id.ino)) {
            w.write_opens += 1;
        }
    }
}

impl Drop for Wait<'_> {
    fn drop(&mut self) {
        let mut map = self.fifos.waited.lock();
        if let Some(w) = map.get_mut(&self.key) {
            w.waits = w.waits.saturating_sub(1);
            if w.waits == 0 {
                map.remove(&self.key);
            }
        }
    }
}

/// Sleeps the thread for the retry interval, or until `fds` are ready; a signal answers
/// `ERESTARTSYS`.
fn nap(ctx: &ThreadContext, fds: Option<&mut Vec<PollEntry>>) -> SysResult<bool> {
    let host = ctx.kernel.host();
    let deadline = Some(Deadline {
        at_ns: monotonic_ns(&**host).saturating_add(RETRY_NS),
        slack: false,
    });
    let watch = match fds {
        Some(f) => Watch::Fds(f),
        None => Watch::Park,
    };
    match ctx.thread.block_until(host, deadline, watch, |seen| {
        seen.iter().any(|e| e.revents != 0).then_some(())
    }) {
        Ok(()) => Ok(true),
        Err(WaitEnd::Timeout) => Ok(false),
        Err(WaitEnd::Interrupted) => Err(Errno::ERESTARTSYS),
        Err(WaitEnd::Error(e)) => Err(e),
    }
}

/// A blocking write-only open: `open` again every 20 ms while it answers `ENXIO`.
pub fn wait_for_reader<T>(
    ctx: &ThreadContext,
    mut open: impl FnMut() -> SysResult<T>,
) -> SysResult<T> {
    loop {
        match open() {
            Err(e) if e == Errno::ENXIO => {
                nap(ctx, None)?;
            }
            answer => return answer,
        }
    }
}

/// A blocking read-only open of the FIFO `id` whose real descriptor is `fd`: waits for a writer.
pub fn wait_for_writer(ctx: &ThreadContext, fd: i32, id: &FileId) -> SysResult<()> {
    let fifos = &ctx.kernel.fs.fifos;
    // The guard ends the wait on every way out, a signal's included.
    let wait = fifos.wait(id);
    loop {
        if fifos.written(&wait) {
            return Ok(());
        }
        let mut fds = vec![PollEntry {
            fd,
            events: crate::platform::POLLIN,
            revents: 0,
        }];
        if nap(ctx, Some(&mut fds))? {
            return Ok(());
        }
    }
}

#[cfg(test)]
#[path = "fifo.test.rs"]
mod tests;
