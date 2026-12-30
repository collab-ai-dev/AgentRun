//! Byte rooms: the window budget and the write-behind rooms.
//!
//! A room is a count of bytes. A guest's write-behind and the window budget only ever try (no
//! read waits for room); a background run's write-behind waits for room and keeps its place in the
//! scheduler meanwhile, so background fetches go no faster than the disk takes runs. A waiter wakes
//! on the release that makes room.

use std::fmt;
use std::sync::Arc;

use agentrun_metrics::GaugeSeries;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// A bounded room of bytes.
#[derive(Clone)]
pub struct ByteRoom {
    capacity: u64,
    semaphore: Arc<Semaphore>,
    /// The gauge the bytes held are counted in, where the room is one of the node's memory terms.
    held: Option<GaugeSeries<'static>>,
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
    permit: Option<OwnedSemaphorePermit>,
    bytes: u64,
    /// The room's gauge and the bytes counted in it, taken out as the guard drops.
    counted: Option<(GaugeSeries<'static>, i64)>,
}

impl Drop for RoomGuard {
    fn drop(&mut self) {
        if let Some((gauge, bytes)) = self.counted.take() {
            gauge.add(-bytes);
        }
    }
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

    /// Gives back what the guard holds past `bytes`.
    pub(crate) fn shrink_to(&mut self, bytes: u64) {
        if bytes >= self.bytes {
            return;
        }
        let over = units(self.bytes) - units(bytes);
        self.bytes = bytes;
        let Some(permit) = &mut self.permit else {
            return;
        };
        drop(permit.split(over as usize));
        if let Some((gauge, counted)) = &mut self.counted {
            let raw = i64::from(over) * 1024;
            gauge.add(-raw);
            *counted -= raw;
        }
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
            held: None,
        }
    }

    /// A room of `capacity` bytes whose bytes held are counted in `held`.
    pub(crate) fn counted(capacity: u64, held: GaugeSeries<'static>) -> Self {
        ByteRoom {
            held: Some(held),
            ..ByteRoom::new(capacity)
        }
    }

    /// A guard over `permit`, `units` of the room's, asked for `bytes`; counted in the room's
    /// gauge where it has one.
    fn guard(&self, permit: Option<OwnedSemaphorePermit>, units: u32, bytes: u64) -> RoomGuard {
        let counted = match (&self.held, &permit) {
            (Some(held), Some(_)) => {
                let raw = i64::from(units) * 1024;
                held.add(raw);
                Some((*held, raw))
            }
            _ => None,
        };
        RoomGuard {
            permit,
            bytes,
            counted,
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
        let wanted = units(bytes);
        let permit = Arc::clone(&self.semaphore)
            .try_acquire_many_owned(wanted)
            .ok()?;
        Some(self.guard(Some(permit), wanted, bytes))
    }

    /// Waits until `bytes` fit (at most the room's size), then takes them.
    pub async fn take(&self, bytes: u64) -> RoomGuard {
        let wanted = units(bytes.min(self.capacity));
        // The room's semaphore is never closed; a closed one would hold nothing back.
        let permit = Arc::clone(&self.semaphore)
            .acquire_many_owned(wanted)
            .await
            .ok();
        self.guard(permit, wanted, bytes)
    }
}

#[cfg(test)]
#[path = "budget.test.rs"]
mod tests;
