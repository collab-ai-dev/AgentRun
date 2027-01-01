//! The descriptors on which this process opens the block devices that it serves itself.
//!
//! As a killed process ends, the kernel takes its descriptors from the lowest number up and
//! releases their files in the opposite order, the highest number first. The last close of a
//! block device waits for the reads in flight on it. Where the process itself serves that device,
//! nothing ends these reads but the close of its character device and of its ring. So these have
//! to be released first: **every block device has a lower number than every character device and
//! every ring**. Otherwise the process never ends and keeps its devices until the host restarts.
//!
//! [`reserve_block_slots`] puts `/dev/null` on each free number below a bound, before the first
//! ring and the first device are opened. A block device takes one of these numbers
//! ([`BlockFile::hold`]) and gives it back as it closes. The number is free at no time, so no other
//! file gets it.
//!
//! A thread that is killed in the last close of a block device cannot end either, whatever the
//! number. So a file that was read through waits first until the device has nothing in flight.
//!
//! These files are read through the page cache and never past it. A thread that waits in direct
//! I/O cannot be killed, and while it waits every file of its process stays open.

use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd, RawFd};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::identity::in_flight;
use crate::metrics::{METRICS, UblkMetrics};

/// How long a close waits for the reads in flight on its device.
const SETTLE_WAIT: Duration = Duration::from_secs(30);
/// How long between two looks at them.
const SETTLE_STEP: Duration = Duration::from_millis(32);

/// The process's descriptors for block devices.
static SLOTS: OnceLock<Arc<BlockSlots>> = OnceLock::new();

/// Reserves every free descriptor below `below` for block devices, once for the process: before
/// it opens a ring or a device. The process's limit of descriptors has to be above `below`.
/// Nothing off Linux, which has no such device: every other file would get a high number, and
/// macOS starts no process with one above 10,240.
pub fn reserve_block_slots(below: u32) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    // Two that reserve at once would each get a part of the numbers.
    static RESERVES: Mutex<()> = Mutex::new(());
    let _reserves = RESERVES.lock();
    if SLOTS.get().is_none() {
        let slots = BlockSlots::reserve(below, &METRICS)?;
        let _ = SLOTS.set(Arc::new(slots));
    }
    Ok(())
}

/// Reserved descriptors, each open on `/dev/null` while no block device has it.
#[derive(Debug)]
pub(crate) struct BlockSlots {
    null: File,
    free: Mutex<Vec<OwnedFd>>,
    metrics: &'static UblkMetrics,
}

impl BlockSlots {
    pub(crate) fn reserve(below: u32, metrics: &'static UblkMetrics) -> Result<Self> {
        let below = RawFd::try_from(below).unwrap_or(RawFd::MAX);
        let context = || IoSnafu {
            op: format!("reserve the descriptors below {below} for block devices"),
        };
        let null = File::open("/dev/null").context(context())?;
        let mut free = Vec::new();
        loop {
            let slot = rustix::io::fcntl_dupfd_cloexec(&null, 0)
                .map_err(io::Error::from)
                .context(context())?;
            if slot.as_raw_fd() >= below {
                break;
            }
            free.push(slot);
        }
        // The lowest is taken first.
        free.reverse();
        Ok(BlockSlots {
            null,
            free: Mutex::new(free),
            metrics,
        })
    }

    /// Puts `file` on a reserved descriptor; answers it where none is free or it cannot be put.
    fn take(&self, file: OwnedFd) -> std::result::Result<OwnedFd, OwnedFd> {
        let Some(mut slot) = self.free.lock().pop() else {
            self.metrics.block_slot_missing();
            return Err(file);
        };
        if put(&file, &mut slot).is_err() {
            self.free.lock().push(slot);
            self.metrics.block_slot_missing();
            return Err(file);
        }
        self.metrics.block_slots_in_use(1);
        Ok(slot)
    }

    /// Closes the block device on `slot` and keeps the number.
    fn give_back(&self, mut slot: OwnedFd) {
        self.metrics.block_slots_in_use(-1);
        // Where it cannot be done the slot closes, which the device's delete waits for, and the
        // number goes to whatever is opened next.
        if put(&self.null, &mut slot).is_ok() {
            self.free.lock().push(slot);
        }
    }

    #[cfg(test)]
    pub(crate) fn free(&self) -> usize {
        self.free.lock().len()
    }
}

/// Makes the descriptor `slot` one of `file`; what it was open on closes.
fn put(file: &impl AsFd, slot: &mut OwnedFd) -> rustix::io::Result<()> {
    loop {
        #[cfg(target_os = "linux")]
        let put = rustix::io::dup3(file, &mut *slot, rustix::io::DupFlags::CLOEXEC);
        // Elsewhere there is no call that does both at once, and no ublk device.
        #[cfg(not(target_os = "linux"))]
        let put = rustix::io::dup2(file, &mut *slot)
            .and_then(|()| rustix::io::fcntl_setfd(&*slot, rustix::io::FdFlags::CLOEXEC));
        match put {
            Err(rustix::io::Errno::INTR | rustix::io::Errno::BUSY) => {}
            put => return put,
        }
    }
}

/// An open block device that this process serves, on a reserved descriptor where one is free.
#[derive(Debug)]
pub struct BlockFile {
    /// None once it is closed.
    file: Option<OwnedFd>,
    /// Where the descriptor goes back to; none where it is not a reserved one.
    slots: Option<Arc<BlockSlots>>,
    /// The device that is read through it.
    reads: Option<u32>,
}

impl BlockFile {
    /// Puts `file` on a reserved descriptor of the process.
    pub fn hold(file: impl Into<OwnedFd>) -> Self {
        BlockFile::hold_in(SLOTS.get(), file.into())
    }

    fn hold_in(slots: Option<&Arc<BlockSlots>>, file: OwnedFd) -> Self {
        let Some(slots) = slots else {
            return BlockFile::from(file);
        };
        match slots.take(file) {
            Ok(slot) => BlockFile {
                file: Some(slot),
                slots: Some(Arc::clone(slots)),
                reads: None,
            },
            Err(file) => BlockFile::from(file),
        }
    }

    /// Reads of block device `dev_id` go through this file: before it closes, nothing is in
    /// flight on the device any more.
    #[must_use]
    pub fn read_through(mut self, dev_id: u32) -> Self {
        self.reads = Some(dev_id);
        self
    }

    /// Whether its close waits for nothing now.
    pub fn is_settled(&self) -> bool {
        self.reads.is_none_or(|dev_id| in_flight(dev_id) == 0)
    }

    /// Fills `buf` from `offset`.
    pub fn read_exact_at(&self, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
        while !buf.is_empty() {
            match rustix::io::pread(self, &mut *buf, offset) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    buf = buf.get_mut(n..).unwrap_or_default();
                    offset += n as u64;
                }
                Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
}

impl From<OwnedFd> for BlockFile {
    /// `file` where it is.
    fn from(file: OwnedFd) -> Self {
        BlockFile {
            file: Some(file),
            slots: None,
            reads: None,
        }
    }
}

impl AsFd for BlockFile {
    fn as_fd(&self) -> BorrowedFd<'_> {
        match &self.file {
            Some(file) => file.as_fd(),
            // Only a drop takes it. This is no file, and every read of it fails.
            None => rustix::fs::CWD,
        }
    }
}

impl Drop for BlockFile {
    fn drop(&mut self) {
        let Some(file) = self.file.take() else {
            return;
        };
        if let Some(dev_id) = self.reads {
            settle(|| in_flight(dev_id), SETTLE_WAIT, SETTLE_STEP);
        }
        match &self.slots {
            Some(slots) => slots.give_back(file),
            None => drop(file),
        }
    }
}

/// Waits until `in_flight` answers 0, for `wait` at most: a device that others use may never be
/// idle, and is not closed by its last user here.
fn settle(in_flight: impl Fn() -> u64, wait: Duration, step: Duration) {
    let deadline = Instant::now() + wait;
    while in_flight() > 0 && Instant::now() < deadline {
        std::thread::sleep(step);
    }
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;
