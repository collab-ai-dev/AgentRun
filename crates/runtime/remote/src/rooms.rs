//! The room of the process's buffers of device reads that wait on a fetch.
//!
//! A read takes room only once its bytes are here, for as long as it decodes and copies them: one
//! source that answers nothing holds none of it, however many reads wait for that source. A read
//! that must fetch *with* its buffer (its bytes are here and still do not serve it: a frame failed
//! its check, or the page cache let them go) takes a room of its own, so no holder of the first one
//! ever waits for a fetch. That is also why a read may wait for the first one with the bytes of its
//! runs in its hands: who holds that room gives it back whatever the origin does.

use agentrun_remote_reads::{ByteRoom, RoomGuard};
use tokio::time::Instant;

use crate::metrics::METRICS;

/// The bytes of reads that decode and copy what is here.
const SERVED_BYTES: u64 = 192 << 20;

/// The bytes of reads that fetch with their buffer.
const FETCHING_BYTES: u64 = 64 << 20;

/// The bytes of device reads that wait on a fetch which the process holds at once.
pub const DETACHED_READ_BYTES: u64 = SERVED_BYTES + FETCHING_BYTES;

/// The two rooms, shared by every device of the process.
#[derive(Clone, Debug)]
pub struct ReadRooms {
    served: ByteRoom,
    fetching: ByteRoom,
}

impl Default for ReadRooms {
    fn default() -> Self {
        ReadRooms::of(SERVED_BYTES, FETCHING_BYTES)
    }
}

impl ReadRooms {
    /// Rooms of `served` bytes for reads whose bytes are here, and of `fetching` bytes for those
    /// that fetch with their buffer.
    pub fn of(served: u64, fetching: u64) -> Self {
        ReadRooms {
            served: ByteRoom::new(served),
            fetching: ByteRoom::new(fetching),
        }
    }

    /// Room for a read of `length` bytes that are here (at most the whole room), waited for until
    /// `deadline`; none past it.
    pub(crate) async fn to_serve(&self, length: usize, deadline: Instant) -> Option<RoomGuard> {
        until(&self.served, length, deadline).await
    }

    /// Room for a read of `length` bytes that fetches with its buffer, as
    /// [`ReadRooms::to_serve`].
    pub(crate) async fn to_fetch(&self, length: usize, deadline: Instant) -> Option<RoomGuard> {
        until(&self.fetching, length, deadline).await
    }

    /// The bytes free in the room of reads whose bytes are here.
    #[cfg(test)]
    pub(crate) fn free(&self) -> u64 {
        self.served.free()
    }

    /// The bytes free in the room of reads that fetch with their buffer.
    #[cfg(test)]
    pub(crate) fn free_to_fetch(&self) -> u64 {
        self.fetching.free()
    }
}

/// Counts a read that waits for room, while it lives.
struct ForRoom;

impl ForRoom {
    fn new() -> Self {
        METRICS.device_reads_waiting_for_room.inc();
        ForRoom
    }
}

impl Drop for ForRoom {
    fn drop(&mut self) {
        METRICS.device_reads_waiting_for_room.dec();
    }
}

async fn until(room: &ByteRoom, length: usize, deadline: Instant) -> Option<RoomGuard> {
    let length = length as u64;
    if let Some(held) = room.try_take(length) {
        return Some(held);
    }
    let _waits = ForRoom::new();
    tokio::time::timeout_at(deadline, room.take(length))
        .await
        .ok()
}

#[cfg(test)]
#[path = "rooms.test.rs"]
mod tests;
