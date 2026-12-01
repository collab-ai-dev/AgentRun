//! The degraded store: a filesystem that refuses writes while the store serves.
//!
//! A write that the filesystem refuses (full, read-only, an I/O error) degrades the store: every
//! later write is refused at once with `store_degraded`, and every read keeps serving. Only a
//! write probe that lands clears it. A file that opens but fails a read as corrupt degrades the
//! store for good: the control process stops on it.

use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};

/// Why the store refuses writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DegradedReason {
    /// The filesystem is full (or a database reached its page limit).
    Full,
    /// The filesystem or a database file is read-only.
    ReadOnly,
    /// The filesystem answered a write with an I/O error.
    Io,
    /// A database file failed a read as corrupt; only an operator clears it.
    Corrupt,
}

impl DegradedReason {
    /// The reason's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            DegradedReason::Full => "full",
            DegradedReason::ReadOnly => "read_only",
            DegradedReason::Io => "io",
            DegradedReason::Corrupt => "corrupt",
        }
    }

    const fn code(self) -> u8 {
        match self {
            DegradedReason::Full => 1,
            DegradedReason::ReadOnly => 2,
            DegradedReason::Io => 3,
            DegradedReason::Corrupt => 4,
        }
    }

    const fn of_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(DegradedReason::Full),
            2 => Some(DegradedReason::ReadOnly),
            3 => Some(DegradedReason::Io),
            4 => Some(DegradedReason::Corrupt),
            _ => None,
        }
    }

    /// The reason a filesystem error gives, where it refuses writes.
    pub fn of_io(error: &std::io::Error) -> Option<Self> {
        match error.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => {
                Some(DegradedReason::Full)
            }
            std::io::ErrorKind::ReadOnlyFilesystem | std::io::ErrorKind::PermissionDenied => {
                Some(DegradedReason::ReadOnly)
            }
            _ => None,
        }
    }
}

impl fmt::Display for DegradedReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The store's degraded state: one byte read by every write before it takes a writer.
#[derive(Debug, Default)]
pub(crate) struct DegradedState {
    code: AtomicU8,
}

impl DegradedState {
    /// The reason writes are refused, if they are.
    pub(crate) fn reason(&self) -> Option<DegradedReason> {
        DegradedReason::of_code(self.code.load(Ordering::Acquire))
    }

    /// Degrades the store. A corrupt store stays corrupt.
    pub(crate) fn degrade(&self, reason: DegradedReason) {
        let previous = self
            .code
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                if current == DegradedReason::Corrupt.code() {
                    None
                } else {
                    Some(reason.code())
                }
            });
        if let Ok(previous) = previous
            && previous != reason.code()
        {
            tracing::warn!(reason = reason.as_str(), "the node store refuses writes");
        }
    }

    /// Clears a degraded state that a landed write probe disproved. A corrupt store stays
    /// corrupt.
    pub(crate) fn clear(&self) -> bool {
        let previous = self
            .code
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                if current == DegradedReason::Corrupt.code() || current == 0 {
                    None
                } else {
                    Some(0)
                }
            });
        if previous.is_ok() {
            tracing::info!("a write probe landed: the node store takes writes again");
        }
        previous.is_ok()
    }
}

#[cfg(test)]
#[path = "degraded.test.rs"]
mod tests;
