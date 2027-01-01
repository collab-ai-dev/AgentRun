//! A memory device's reads: answered on the ring thread where the node holds every byte, and
//! otherwise handed to a task of the device reads' runtime that holds no thread while it waits.
//!
//! A read that must fetch holds nothing but its task until its bytes are here: it warms every run
//! it lacks, together, and only then takes room among the process's buffers of such reads
//! ([`crate::rooms`]), makes its own, and decodes and copies. So reads that wait for a source that
//! answers nothing take no room from another guest's. Where the warmed bytes went before the read
//! took them it warms again, at most [`WARM_AGAIN`] times; what then still declines fetches with its
//! buffer, in a room of its own. The whole read keeps to its guest read deadline, from its hand-off,
//! and is answered `EIO` past it. Its room goes back only once its answer is handed to the ring
//! thread.

use std::sync::Arc;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_layer_codec::ByteSource;
use agentrun_pager::{DeviceSource, WaitingSource};
use agentrun_ublk::{BlockBacking, Detached, Handed};
use tokio::runtime::Handle;

use crate::chains::{WARM_AGAIN, Waiting, out_of_room, past_deadline};
use crate::rooms::ReadRooms;

/// A memory device's backing: held bytes read on the ring thread, the rest fetched by a task of
/// the device reads' runtime.
pub struct MemoryReads<S> {
    waiting: Arc<WaitingSource<S>>,
    source: Arc<DeviceSource<S>>,
    runtime: Handle,
    rooms: ReadRooms,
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
    /// within `rooms`, each read until `deadline` after its hand-off.
    pub fn new(
        source: Arc<DeviceSource<S>>,
        waiting: Arc<WaitingSource<S>>,
        runtime: Handle,
        (rooms, deadline): (ReadRooms, Duration),
    ) -> Self {
        MemoryReads {
            waiting,
            source,
            runtime,
            rooms,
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
        let (waiting, rooms) = (Arc::clone(&self.waiting), self.rooms.clone());
        let deadline = tokio::time::Instant::now() + self.deadline;
        // The task is dropped where the runtime is gone, and the hand-off then answers EIO.
        self.runtime.spawn(read_waiting(
            waiting,
            rooms,
            (offset, length),
            deadline,
            done,
        ));
        Handed::Started
    }
}

/// What a read says whose fetch took past its deadline.
const LATE: &str = "a memory device read's fetch did not end by its deadline";

/// Reads `length` bytes at `offset` of the device as a task (see the module).
async fn read_waiting<S: ByteSource + Send + Sync + 'static>(
    waiting: Arc<WaitingSource<S>>,
    rooms: ReadRooms,
    (offset, length): (u64, usize),
    deadline: tokio::time::Instant,
    done: Detached,
) {
    let _counted = Waiting::new(crate::metrics::WaitingKind::Memory);
    for _ in 0..=WARM_AGAIN {
        let warmed = tokio::time::timeout_at(deadline, waiting.warm(offset, length as u64)).await;
        let mut delivered = match warmed {
            Ok(Ok(delivered)) => delivered,
            Ok(Err(error)) => return done.finish(Vec::new(), Err(BoxError::new(error))),
            Err(_) => return done.finish(Vec::new(), Err(past_deadline(LATE))),
        };
        let Some(_room) = rooms.to_serve(length, deadline).await else {
            return done.finish(Vec::new(), Err(out_of_room()));
        };
        let mut buf = done.buffer(length);
        match delivered.serve(|| waiting.source().read_held(offset, &mut buf)) {
            Ok(true) => return done.finish(buf, Ok(())),
            Ok(false) => {}
            Err(error) => return done.finish(buf, Err(BoxError::new(error))),
        }
    }
    // Its bytes were here each time and did not serve it: a frame failed its check, which the read
    // that waits fetches again, or the page cache let them go.
    let Some(_room) = rooms.to_fetch(length, deadline).await else {
        return done.finish(Vec::new(), Err(out_of_room()));
    };
    let mut buf = done.buffer(length);
    let read = match tokio::time::timeout_at(deadline, waiting.read(offset, &mut buf)).await {
        Ok(read) => read.map_err(BoxError::new),
        Err(_) => Err(past_deadline(LATE)),
    };
    done.finish(buf, read);
}

#[cfg(test)]
#[path = "reads.test.rs"]
mod tests;
