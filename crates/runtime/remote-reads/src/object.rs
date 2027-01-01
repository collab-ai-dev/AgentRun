//! What a broker reads: objects, chunks and the kinds of reads.

use std::fmt;
use std::ops::Range;

use agentrun_artifact_format::{ObjectName, PUBLICATION_CHUNK_BYTES};
use agentrun_identity::CopyId;

use crate::error::{OutOfRangeSnafu, Result};

/// The publication chunk: every cache key, flight and fetch is counted in it.
pub const CHUNK: u64 = PUBLICATION_CHUNK_BYTES as u64;

/// One object a broker reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjectRef {
    /// Its name.
    pub name: ObjectName,
    /// Its size.
    pub size: u64,
    /// The physical copy the durable origin holds it under, if known; with none, the object is
    /// read only from local classes and peers.
    pub copy: Option<CopyId>,
    /// Whether its format checks every byte itself (a ZFile with block checksums): its cached
    /// chunks carry no CRC. A broker sets it for the objects that an opener of the process marked
    /// ([`crate::RangeBroker::mark_format_checked`]).
    pub self_checked: bool,
}

impl ObjectRef {
    /// An object of `size` bytes with no known copy.
    pub fn new(name: ObjectName, size: u64) -> Self {
        ObjectRef {
            name,
            size,
            copy: None,
            self_checked: false,
        }
    }

    /// The same object under `copy` on the durable origin.
    pub fn with_copy(mut self, copy: CopyId) -> Self {
        self.copy = Some(copy);
        self
    }

    /// The number of chunks, the last one possibly short.
    pub fn chunks(&self) -> u64 {
        self.size.div_ceil(CHUNK)
    }

    /// The chunks that hold bytes `[offset, offset + length)`.
    pub fn chunk_span(&self, offset: u64, length: u64) -> Range<u64> {
        if length == 0 {
            return offset / CHUNK..offset / CHUNK;
        }
        offset / CHUNK..(offset + length).div_ceil(CHUNK)
    }

    /// The bytes `[offset, offset + length)`, refused where they pass the object's end.
    pub(crate) fn extent_of(&self, offset: u64, length: u64) -> Result<Range<u64>> {
        match offset.checked_add(length).filter(|end| *end <= self.size) {
            Some(end) => Ok(offset..end),
            None => OutOfRangeSnafu {
                object: self.name.to_string(),
                offset,
                length,
                size: self.size,
            }
            .fail(),
        }
    }

    /// The bytes chunks `range` hold: their first byte and length, clipped to the object.
    pub fn byte_span(&self, range: &Range<u64>) -> (u64, u64) {
        let start = (range.start * CHUNK).min(self.size);
        let end = (range.end * CHUNK).min(self.size);
        (start, end - start)
    }
}

impl fmt::Display for ObjectRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.name, f)
    }
}

/// Why a read is made, which decides its scheduler class and deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadKind {
    /// A guest is blocked on the read.
    Guest,
    /// A restore's bootstrap or playback; `urgent` when a start waits on it.
    Startup { urgent: bool },
    /// A hydration fill or a flatten.
    Fill,
}

impl ReadKind {
    /// Whether a guest is blocked on the read.
    pub fn is_guest(self) -> bool {
        matches!(self, ReadKind::Guest)
    }
}

/// What kind of broker reads: only a disk's (lower) broker widens its misses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrokerKind {
    /// A served disk's lower broker: misses widen and streams double.
    Disk,
    /// A memory backing's broker: no widening (its faults have their own playback).
    Memory,
    /// A fill's or a file fetch's broker: no widening.
    Fill,
}

impl BrokerKind {
    /// Whether misses widen.
    pub fn widens(self) -> bool {
        matches!(self, BrokerKind::Disk)
    }
}

#[cfg(test)]
#[path = "object.test.rs"]
mod tests;
