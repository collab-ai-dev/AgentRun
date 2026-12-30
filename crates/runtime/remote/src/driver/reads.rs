//! A memory device's reads: answered on the ring thread where the node holds every byte, and
//! otherwise handed to a task of the device reads' runtime that holds no thread while it waits.
//!
//! A read that must fetch waits for room among the process's buffers of such reads **before**
//! it makes its own: room for its whole length, or the whole room for a read larger than it. So
//! a burst of them holds bytes only for the reads actually being served, however full the room
//! is when a read arrives, and a read past that room waits as a task rather than on a thread.
//! It waits until its guest read deadline, from its hand-off, and is answered `EIO` past it.
//! Its room goes back only once its answer is handed to the ring thread.

use std::sync::Arc;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_layer_codec::ByteSource;
use agentrun_pager::{DeviceSource, WaitingSource};
use agentrun_remote_reads::ByteRoom;
use agentrun_ublk::{BlockBacking, Detached, Handed};
use tokio::runtime::Handle;

/// The bytes of memory-device reads waiting on a fetch that the process holds at once.
pub const DETACHED_READ_BYTES: u64 = 256 << 20;

/// The room the process's device reads that wait share: [`DETACHED_READ_BYTES`].
pub fn detached_room() -> ByteRoom {
    ByteRoom::new(DETACHED_READ_BYTES)
}

/// A memory device's backing: held bytes read on the ring thread, the rest fetched by a task of
/// the device reads' runtime.
pub struct MemoryReads<S> {
    waiting: Arc<WaitingSource<S>>,
    source: Arc<DeviceSource<S>>,
    runtime: Handle,
    room: ByteRoom,
    /// A guest's read deadline.
    deadline: Duration,
}

impl<S> std::fmt::Debug for MemoryReads<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryReads").finish_non_exhaustive()
    }
}

impl<S: ByteSource + Send + Sync + 'static> MemoryReads<S> {
    /// Serves `source`'s bytes, fetching what the node lacks through `waiting` on `runtime`,
    /// within `room`, each read that waits for its room until `deadline` after its hand-off.
    pub fn new(
        source: Arc<DeviceSource<S>>,
        waiting: Arc<WaitingSource<S>>,
        runtime: Handle,
        (room, deadline): (ByteRoom, Duration),
    ) -> Self {
        MemoryReads {
            waiting,
            source,
            runtime,
            room,
            deadline,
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
        let (waiting, room) = (Arc::clone(&self.waiting), self.room.clone());
        let deadline = tokio::time::Instant::now() + self.deadline;
        // The task is dropped where the runtime is gone, and the hand-off then answers EIO.
        self.runtime.spawn(async move {
            let counted = crate::chains::Waiting::new(crate::metrics::WaitingKind::Memory);
            // It waits for room for its whole length (at most the whole room) holding no buffer,
            // until its deadline, and makes one only once it has that room.
            let Some(held) = crate::chains::room_until(&room, length as u64, deadline).await else {
                done.finish(Vec::new(), Err(crate::chains::out_of_room()));
                drop(counted);
                return;
            };
            let mut buf = done.buffer(length);
            let read = waiting.read(offset, &mut buf).await.map_err(BoxError::new);
            done.finish(buf, read);
            // The buffer counts against the room until its answer is handed back.
            drop(held);
            drop(counted);
        });
        Handed::Started
    }
}

#[cfg(test)]
#[path = "reads.test.rs"]
mod tests;
