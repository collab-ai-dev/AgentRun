//! A memory device's reads: answered on the ring thread where the node holds every byte, and
//! otherwise handed to a task of the device reads' runtime that holds no thread while it waits.
//!
//! A read that must fetch waits for room among the process's buffers of such reads **before**
//! it makes its own, so a burst of them holds bytes only for the reads actually being served,
//! and a read past that room waits as a task rather than on a thread.

use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_layer_codec::ByteSource;
use agentrun_pager::{DeviceSource, WaitingSource};
use agentrun_ublk::{BlockBacking, Detached, Handed};
use tokio::runtime::Handle;
use tokio::sync::Semaphore;

/// The bytes of memory-device reads waiting on a fetch that the process holds at once.
pub const DETACHED_READ_BYTES: u64 = 256 << 20;

/// The unit a read's buffer takes room in: a page of the image.
const ROOM_UNIT: u64 = agentrun_artifact_format::PAGE_SIZE;

/// The room the process's memory-device reads that wait share.
#[derive(Debug)]
pub struct DetachedRoom {
    units: Arc<Semaphore>,
}

impl DetachedRoom {
    /// Room for `bytes` of such reads at once.
    pub fn new(bytes: u64) -> Self {
        let units = (bytes / ROOM_UNIT).clamp(1, Semaphore::MAX_PERMITS as u64);
        DetachedRoom {
            units: Arc::new(Semaphore::new(units as usize)),
        }
    }

    /// The bytes still free.
    pub fn free_bytes(&self) -> u64 {
        self.units.available_permits() as u64 * ROOM_UNIT
    }

    /// The room a read of `length` bytes takes, never more than the whole.
    fn units_for(&self, length: usize) -> u32 {
        let units = (length as u64).div_ceil(ROOM_UNIT).max(1);
        let whole = self.units.available_permits() as u64;
        u32::try_from(units.min(whole.max(1))).unwrap_or(u32::MAX)
    }
}

impl Default for DetachedRoom {
    fn default() -> Self {
        DetachedRoom::new(DETACHED_READ_BYTES)
    }
}

/// A memory device's backing: held bytes read on the ring thread, the rest fetched by a task of
/// the device reads' runtime.
pub struct MemoryReads<S> {
    waiting: Arc<WaitingSource<S>>,
    source: Arc<DeviceSource<S>>,
    runtime: Handle,
    room: Arc<DetachedRoom>,
}

impl<S> std::fmt::Debug for MemoryReads<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryReads").finish_non_exhaustive()
    }
}

impl<S: ByteSource + Send + Sync + 'static> MemoryReads<S> {
    /// Serves `source`'s bytes, fetching what the node lacks through `waiting` on `runtime`,
    /// within `room`.
    pub fn new(
        source: Arc<DeviceSource<S>>,
        waiting: Arc<WaitingSource<S>>,
        runtime: Handle,
        room: Arc<DetachedRoom>,
    ) -> Self {
        MemoryReads {
            waiting,
            source,
            runtime,
            room,
        }
    }
}

impl<S: ByteSource + Send + Sync + 'static> BlockBacking for MemoryReads<S> {
    fn size(&self) -> u64 {
        self.source.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
        self.source
            .read_exact_at(offset, buf)
            .map_err(BoxError::new)
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
        self.source.read_held(offset, buf).map_err(BoxError::new)
    }

    fn read_detached(&self, offset: u64, length: usize, done: Detached) -> Handed {
        let waiting = Arc::clone(&self.waiting);
        let room = Arc::clone(&self.room);
        let units = room.units_for(length);
        // The task is dropped where the runtime is gone, and the hand-off then answers EIO.
        self.runtime.spawn(async move {
            // It waits for room holding no buffer, and makes one only once it has room.
            let Ok(_place) = room.units.acquire_many(units).await else {
                return;
            };
            let mut buf = done.buffer(length);
            let read = waiting.read(offset, &mut buf).await.map_err(BoxError::new);
            done.finish(buf, read);
        });
        Handed::Started
    }
}

#[cfg(test)]
#[path = "reads.test.rs"]
mod tests;
