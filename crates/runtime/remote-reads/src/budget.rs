//! Byte rooms: the window budget and the write-behind rooms.
//!
//! A room is a count of bytes. A guest's write-behind and the window budget only ever try (no
//! read waits for room); a background run's write-behind waits for room, so background fetches go
//! no faster than the disk takes runs. A waiter wakes on the release that makes room.

use std::fmt;
use std::sync::Arc;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// A bounded room of bytes.
#[derive(Clone)]
pub struct ByteRoom {
    capacity: u64,
    semaphore: Arc<Semaphore>,
}

impl fmt::Debug for ByteRoom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ByteRoom")
            .field("capacity", &self.capacity)
            .field("free", &self.free())
            .finish()
    }
}

/// Bytes taken from a room, given back when dropped.
pub struct RoomGuard {
    _permit: Option<OwnedSemaphorePermit>,
    bytes: u64,
}

impl fmt::Debug for RoomGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomGuard")
            .field("bytes", &self.bytes)
            .finish()
    }
}

impl RoomGuard {
    /// The bytes held.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

/// The units a room counts: bytes, or KiB for rooms past what one permit count holds.
fn units(bytes: u64) -> u32 {
    u32::try_from(bytes.div_ceil(1024)).unwrap_or(u32::MAX)
}

impl ByteRoom {
    /// A room of `capacity` bytes (counted in whole KiB).
    pub fn new(capacity: u64) -> Self {
        let permits = usize::try_from(capacity.div_ceil(1024))
            .unwrap_or(usize::MAX)
            .min(Semaphore::MAX_PERMITS);
        ByteRoom {
            capacity,
            semaphore: Arc::new(Semaphore::new(permits)),
        }
    }

    /// The room's size.
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    /// The bytes free now.
    pub fn free(&self) -> u64 {
        self.semaphore.available_permits() as u64 * 1024
    }

    /// Takes `bytes` if they fit now.
    pub fn try_take(&self, bytes: u64) -> Option<RoomGuard> {
        let permit = Arc::clone(&self.semaphore)
            .try_acquire_many_owned(units(bytes))
            .ok()?;
        Some(RoomGuard {
            _permit: Some(permit),
            bytes,
        })
    }

    /// Waits until `bytes` fit (at most the room's size), then takes them.
    pub async fn take(&self, bytes: u64) -> RoomGuard {
        let wanted = units(bytes.min(self.capacity));
        // The room's semaphore is never closed; a closed one would hold nothing back.
        let permit = Arc::clone(&self.semaphore)
            .acquire_many_owned(wanted)
            .await
            .ok();
        RoomGuard {
            _permit: permit,
            bytes,
        }
    }
}

#[cfg(test)]
#[path = "budget.test.rs"]
mod tests;
