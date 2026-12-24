//! The bound on streams whose reader takes nothing.
//!
//! Streams of many sandboxes share one connection. Its window is larger than those of all its
//! streams together, so a stream whose reader stands still stops only itself, and the bytes it
//! may leave unread are what it costs: up to its window each. This table bounds their number. A
//! stream counts once bytes for its reader waited for [`StallBounds::after`] while the reader took
//! none; one that is merely quiet never counts.
//!
//! A stream is entered at its first wait, so one whose reader keeps up never touches the table,
//! and it writes its own word only. One task looks at all of them once a second.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use agentrun_identity::SandboxId;
use ahash::AHashMap;
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

const SHARDS: usize = 64;

/// How often the table is looked through.
pub const SWEEP_PERIOD: Duration = Duration::from_secs(1);

/// How many streams may stand still.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StallBounds {
    /// How long a reader takes nothing before its stream counts.
    pub after: Duration,
    /// The streams of one sandbox.
    pub per_sandbox: usize,
    /// The streams of the process.
    pub in_all: usize,
}

impl Default for StallBounds {
    fn default() -> Self {
        StallBounds {
            after: Duration::from_secs(30),
            per_sandbox: 64,
            in_all: 1_024,
        }
    }
}

/// One stream that waited at least once.
#[derive(Debug)]
struct Stall {
    /// When its reader last took something, in milliseconds since the table began and one more;
    /// 0 while nothing waits for the reader.
    since: AtomicU64,
    sandbox: SandboxId,
    end: CancellationToken,
}

/// One part of the table, on cache lines of its own.
type Shard = CachePadded<Mutex<Vec<Weak<Stall>>>>;

/// The streams of one process that may stand still.
#[derive(Debug)]
pub struct StallTable {
    shards: Box<[Shard]>,
    epoch: Instant,
    bounds: StallBounds,
}

impl StallTable {
    /// An empty table.
    pub fn new(bounds: StallBounds) -> Arc<Self> {
        Arc::new(StallTable {
            shards: (0..SHARDS)
                .map(|_| CachePadded::new(Mutex::new(Vec::new())))
                .collect(),
            epoch: Instant::now(),
            bounds,
        })
    }

    /// Watches a stream of `sandbox`; `end` is cancelled when the stream has to go.
    pub fn watch(self: &Arc<Self>, sandbox: SandboxId, end: CancellationToken) -> StallWatch {
        StallWatch {
            table: Arc::clone(self),
            stream: Err(Some((sandbox, end))),
        }
    }

    fn now(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis())
            .unwrap_or(u64::MAX - 1)
            .saturating_add(1)
    }

    fn enter(&self, sandbox: SandboxId, end: CancellationToken) -> Arc<Stall> {
        let stall = Arc::new(Stall {
            since: AtomicU64::new(0),
            sandbox,
            end,
        });
        // Allocations lie at least 64 bytes apart.
        let shard = (Arc::as_ptr(&stall).addr() >> 6) % SHARDS;
        if let Some(shard) = self.shards.get(shard) {
            shard.lock().push(Arc::downgrade(&stall));
        }
        stall
    }

    /// The streams that stand still now, the one that has for the longest time first. Streams that
    /// ended leave the table.
    fn standing(&self) -> Vec<(u64, Arc<Stall>)> {
        let Some(latest) = self
            .now()
            .checked_sub(u64::try_from(self.bounds.after.as_millis()).unwrap_or(u64::MAX))
        else {
            return Vec::new();
        };
        let mut standing = Vec::new();
        for shard in &self.shards {
            shard.lock().retain(|stream| {
                let Some(stream) = stream.upgrade() else {
                    return false;
                };
                let since = stream.since.load(Ordering::Relaxed);
                if since != 0 && since <= latest {
                    standing.push((since, stream));
                }
                true
            });
        }
        standing.sort_unstable_by_key(|(since, _)| *since);
        standing
    }

    /// Ends the streams above the bounds, those that stand still for the longest time first;
    /// answers their number.
    pub fn sweep(&self) -> usize {
        let standing = self.standing();
        let mut of_sandbox: AHashMap<SandboxId, usize> = AHashMap::new();
        for (_, stream) in &standing {
            *of_sandbox.entry(stream.sandbox).or_default() += 1;
        }
        let mut all = standing.len();
        let mut ended = 0;
        for (_, stream) in &standing {
            let Some(own) = of_sandbox.get_mut(&stream.sandbox) else {
                continue;
            };
            if *own > self.bounds.per_sandbox || all > self.bounds.in_all {
                stream.since.store(0, Ordering::Relaxed);
                stream.end.cancel();
                *own -= 1;
                all -= 1;
                ended += 1;
            }
        }
        ended
    }

    /// Sweeps once a second until `stop`; `count` is told how many streams each sweep ended.
    pub async fn run(self: Arc<Self>, stop: CancellationToken, count: impl Fn(u64)) {
        loop {
            tokio::select! {
                () = stop.cancelled() => return,
                () = tokio::time::sleep(SWEEP_PERIOD) => {}
            }
            let ended = self.sweep();
            if ended > 0 {
                tracing::warn!(ended, "ended streams whose readers stood still");
                count(ended as u64);
            }
        }
    }
}

/// What one stream tells the table.
#[derive(Debug)]
pub struct StallWatch {
    table: Arc<StallTable>,
    /// The stream's entry, or what makes one.
    stream: Result<Arc<Stall>, Option<(SandboxId, CancellationToken)>>,
}

impl StallWatch {
    /// Bytes for the reader wait from now on.
    pub fn blocked(&mut self) {
        if let Err(new) = &mut self.stream
            && let Some((sandbox, end)) = new.take()
        {
            self.stream = Ok(self.table.enter(sandbox, end));
        }
        self.moved();
    }

    /// The reader took some of the bytes that wait.
    pub fn moved(&self) {
        if let Ok(stream) = &self.stream {
            stream.since.store(self.table.now(), Ordering::Relaxed);
        }
    }

    /// Nothing waits for the reader any more.
    pub fn free(&self) {
        if let Ok(stream) = &self.stream {
            stream.since.store(0, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
#[path = "stall.test.rs"]
mod tests;
