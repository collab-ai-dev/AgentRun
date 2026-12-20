//! Blocking lanes: classes of permits for work on a runtime's blocking threads (a read the kernel
//! would make wait, a look into a sparse cache entry, a cache write after a fetch).
//!
//! Past its permits, work queues as a task and holds no thread. A permit is taken before the
//! work is handed a thread and goes back on that thread as the work ends, so a runtime whose
//! blocking threads are at least the sum of its lanes' permits never makes a permit wait for a
//! thread.

use std::fmt;
use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::sync::Semaphore;

/// Reads the kernel would make wait (the sparse cache, complete objects, a local base) run at
/// once, by default.
pub const WAITING_READ_THREADS: usize = 64;
/// A warm's looks into sparse cache entries the process does not hold open that run at once.
pub const CACHE_LOOKS: usize = 4;
/// Cache writes of guests' runs that run at once.
pub const GUEST_CACHE_WRITES: usize = 32;
/// Cache writes of background runs that run at once.
pub const BACKGROUND_CACHE_WRITES: usize = 16;

/// One class of permits for work on blocking threads. Cheap to clone: clones share the permits.
#[derive(Clone)]
pub struct BlockingLane {
    permits: usize,
    semaphore: Arc<Semaphore>,
}

impl fmt::Debug for BlockingLane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlockingLane")
            .field("permits", &self.permits)
            .field("free", &self.free())
            .finish()
    }
}

impl BlockingLane {
    /// A lane of `permits` (at least one: a lane of none would never run its work).
    pub fn new(permits: usize) -> Self {
        let permits = permits.clamp(1, Semaphore::MAX_PERMITS);
        BlockingLane {
            permits,
            semaphore: Arc::new(Semaphore::new(permits)),
        }
    }

    /// The lane's permits.
    pub fn permits(&self) -> usize {
        self.permits
    }

    /// The permits free now.
    pub fn free(&self) -> usize {
        self.semaphore.available_permits()
    }

    /// Runs `work` on a blocking thread of `runtime` once one of the lane's permits is free; the
    /// caller waits for its permit as a task, holding no thread, and the permit is held while
    /// `work` runs on its thread, whether or not the caller still waits for it. `None` where the
    /// runtime is gone or `work` panicked.
    pub async fn run<T, F>(&self, runtime: &Handle, work: F) -> Option<T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        // The lane's semaphore is never closed.
        let permit = Arc::clone(&self.semaphore).acquire_owned().await.ok()?;
        runtime
            .spawn_blocking(move || {
                let _permit = permit;
                work()
            })
            .await
            .ok()
    }
}

#[cfg(test)]
#[path = "lane.test.rs"]
mod tests;
