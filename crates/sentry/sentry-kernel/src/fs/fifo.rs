//! The blocking opens of a FIFO. The sentry's real descriptors are non-blocking, so the guest
//! answers a write-only open with no reader `ENXIO` and a read-only open at once. A blocking
//! write-only open whose real open answers `ENXIO` waits: it tries again every 20 ms (a reader's
//! open, of the sentry or outside it, ends the wait). A blocking read-only open waits for a
//! writer: a write open of the same FIFO through the sentry since the wait began, or input or a
//! hang-up on its descriptor (a writer outside the sentry). A signal ends either wait with
//! `ERESTARTSYS`.

use std::sync::Arc;

use super::types::FileId;
use crate::context::ThreadContext;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, PollEntry, SysResult, monotonic_ns};
use crate::wait::{Deadline, WaitEnd, Watch};

/// How long a wait sleeps before it looks again.
const RETRY_NS: u64 = 20_000_000;

/// The write opens of each FIFO through the sentry, by device and inode.
#[derive(Debug)]
pub struct Fifos {
    writes: Lock<FastMap<(u64, u64), u64>>,
}

impl Default for Fifos {
    fn default() -> Fifos {
        Fifos {
            writes: Lock::with_class(fast_map(), "fs::fifo writes"),
        }
    }
}

impl Fifos {
    /// The count of write opens of a FIFO so far.
    fn write_opens(&self, id: &FileId) -> u64 {
        self.writes
            .lock()
            .get(&(id.dev, id.ino))
            .copied()
            .unwrap_or(0)
    }

    /// Notes a write open of a FIFO.
    pub fn opened_for_write(&self, id: &FileId) {
        *self.writes.lock().entry((id.dev, id.ino)).or_insert(0) += 1;
    }
}

/// Sleeps the thread for the retry interval, or until `fds` are ready; a signal answers
/// `ERESTARTSYS`.
fn nap(ctx: &ThreadContext, fds: Option<&mut Vec<PollEntry>>) -> SysResult<bool> {
    let host = Arc::clone(ctx.kernel.host());
    let deadline = Some(Deadline {
        at_ns: monotonic_ns(&*host).saturating_add(RETRY_NS),
        slack: false,
    });
    let watch = match fds {
        Some(f) => Watch::Fds(f),
        None => Watch::Park,
    };
    match ctx.thread.block_until(&host, deadline, watch, |seen| {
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
    let start = fifos.write_opens(id);
    loop {
        if fifos.write_opens(id) != start {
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
