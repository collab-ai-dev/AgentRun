//! Limits: a cgroup's limit text, the margin below a limit, the wall and the soft limit.

use snafu::ensure;

use crate::error::{Error, LimitSnafu};
use crate::look::{HeldMemory, number};

/// The largest margin, in bytes.
const MARGIN_CAP: u64 = 16 << 20;

/// Parses `memory.high` or `memory.max`: `max` is no limit (`None`), else decimal bytes. A
/// trailing newline is ignored.
pub fn parse_limit(text: &[u8]) -> Result<Option<u64>, Error> {
    let text = text.strip_suffix(b"\n").unwrap_or(text);
    if text == b"max" {
        return Ok(None);
    }
    ensure!(!text.is_empty(), LimitSnafu);
    number("limit", text)
        .map(Some)
        .map_err(|_| LimitSnafu.build())
}

/// The margin of a limit: a sixty-fourth of it, at most 16 MiB.
pub fn margin(limit: u64) -> u64 {
    (limit / 64).min(MARGIN_CAP)
}

/// The wall of a limit: held memory plus the margin reaches the limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wall {
    /// The limit, in bytes.
    pub limit: u64,
    /// Its margin, in bytes.
    pub margin: u64,
}

impl Wall {
    /// The wall of `limit`.
    pub fn of(limit: u64) -> Wall {
        Wall {
            limit,
            margin: margin(limit),
        }
    }

    /// Whether `held` plus the margin reaches the limit.
    pub fn reached_by(self, held: HeldMemory) -> bool {
        held.0.saturating_add(self.margin) >= self.limit
    }
}

/// The soft limit (`memory.high`) a launcher writes beside a hard limit: a sixteenth below it,
/// so the kernel holds an allocator back while a watch ends one process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemorySoftLimit(pub u64);

impl MemorySoftLimit {
    /// The soft limit below the hard limit `limit`: `limit - limit / 16`.
    pub fn below(limit: u64) -> MemorySoftLimit {
        MemorySoftLimit(limit - limit / 16)
    }
}

#[cfg(test)]
#[path = "limit.test.rs"]
mod tests;
