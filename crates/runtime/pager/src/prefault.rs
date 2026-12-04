//! A memory device's prefault: reads of its block device that fill its page cache ahead of the
//! guests' faults, following the fetch read by read, bounded so the guests' faults always find
//! half the device's tags free.

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::sync::Arc;

use agentrun_artifact_format::PAGE_SIZE;
use parking_lot::{Condvar, Mutex};

use crate::source::PackedRanges;

/// One prefault read: 1 MiB, buffered, into a buffer it discards.
pub const PREFAULT_READ: u64 = 1 << 20;
/// Reads in flight for the whole node (`remote.prefault_threads_node`).
pub const NODE_PREFAULT_READS: u32 = 32;

/// The reads one device's prefault keeps in flight:
/// `min(prefault_threads, max(1, queues × depth / 2 / ceil(1 MiB / largest transfer)))`, so the
/// guests' faults always find half the tags free (8 at the defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrefaultLimit {
    pub per_device: u32,
    pub per_node: u32,
}

impl PrefaultLimit {
    /// The limit of a device of `queues` queues of `depth` tags and `max_io_bytes` transfers.
    pub fn new(
        prefault_threads: u32,
        queues: u32,
        depth: u32,
        max_io_bytes: u32,
        per_node: u32,
    ) -> Self {
        let per_read = PREFAULT_READ.div_ceil(u64::from(max_io_bytes.max(1)));
        let half_tags = u64::from(queues) * u64::from(depth) / 2;
        let tags = (half_tags / per_read).max(1);
        PrefaultLimit {
            per_device: u32::try_from(tags)
                .unwrap_or(u32::MAX)
                .min(prefault_threads.max(1)),
            per_node: per_node.max(1),
        }
    }
}

/// The device byte ranges a plan's image pages make, in plan order: each page mapped to the
/// device (a part's through its packed ranges), adjacent pages joined, then cut into 1 MiB
/// reads. A page the device does not hold is skipped.
pub fn prefault_reads(plan: &[Range<u64>], packed: Option<&PackedRanges>) -> Vec<Range<u64>> {
    let mut pages: Vec<Range<u64>> = Vec::new();
    let mut push = |page: u64| match pages.last_mut() {
        Some(last) if last.end == page => last.end += 1,
        _ => pages.push(page..page + 1),
    };
    for run in plan {
        for page in run.clone() {
            match packed {
                Some(packed) => {
                    if let Some(device_page) = packed.device_page(page) {
                        push(device_page);
                    }
                }
                None => push(page),
            }
        }
    }
    let mut reads = Vec::new();
    for run in pages {
        let (mut at, end) = (run.start * PAGE_SIZE, run.end * PAGE_SIZE);
        while at < end {
            let next = (at + PREFAULT_READ).min(end);
            reads.push(at..next);
            at = next;
        }
    }
    reads
}

#[derive(Debug, Default)]
struct Queue {
    in_use: u32,
    waiting: VecDeque<u64>,
    next: u64,
}

/// A bound of reads in flight whose waiters are served in arrival order.
#[derive(Debug)]
pub struct FairPermits {
    limit: u32,
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl FairPermits {
    /// `limit` reads at once.
    pub fn new(limit: u32) -> Arc<Self> {
        Arc::new(FairPermits {
            limit: limit.max(1),
            queue: Mutex::new(Queue::default()),
            changed: Condvar::new(),
        })
    }

    /// Waits for a permit in arrival order.
    pub fn acquire(self: &Arc<Self>) -> Permit {
        let mut q = self.queue.lock();
        let ticket = q.next;
        q.next += 1;
        q.waiting.push_back(ticket);
        while !(q.waiting.front() == Some(&ticket) && q.in_use < self.limit) {
            self.changed.wait(&mut q);
        }
        q.waiting.pop_front();
        q.in_use += 1;
        drop(q);
        // The next waiter may also fit.
        self.changed.notify_all();
        Permit {
            permits: Arc::clone(self),
        }
    }

    /// The permits held.
    pub fn in_use(&self) -> u32 {
        self.queue.lock().in_use
    }
}

/// A held permit.
#[derive(Debug)]
pub struct Permit {
    permits: Arc<FairPermits>,
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.permits.queue.lock().in_use -= 1;
        self.permits.changed.notify_all();
    }
}

thread_local! {
    static BUFFER: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// One prefault read of `range` of the device `device` is open on: buffered, into this
/// thread's 1 MiB buffer, under a node permit then a device permit. A prefault is only an
/// optimisation: the caller logs a failure and goes on.
pub fn prefault_read(
    device: &File,
    range: Range<u64>,
    node: &Arc<FairPermits>,
    per_device: &Arc<FairPermits>,
) -> io::Result<()> {
    let _node = node.acquire();
    let _device = per_device.acquire();
    BUFFER.with(|buffer| {
        let mut buffer = buffer.borrow_mut();
        let length = (range.end - range.start) as usize;
        if buffer.len() < length {
            buffer.resize(PREFAULT_READ as usize, 0);
        }
        let out = buffer.get_mut(..length).unwrap_or_default();
        device.read_exact_at(out, range.start)
    })
}

#[cfg(test)]
#[path = "prefault.test.rs"]
mod tests;
