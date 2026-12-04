//! Request and object limits that more than one component checks: the API server and the
//! standalone node, which serve the same public API, and the node, which checks a create again.

use serde::{Deserialize, Serialize};

use crate::error::{Result, invalid};

/// The most labels of a sandbox.
pub const LABELS_MAX: usize = 128;

/// The most label filters of one list.
pub const LABEL_FILTERS_MAX: usize = 16;

/// The most environment variables of a create.
pub const ENV_NAMES_MAX: usize = 128;

/// The most bytes of a create's environment, names and values together.
pub const ENV_BYTES_MAX: usize = 131_072;

/// The most toolkit mounts of a create.
pub const TOOLKIT_MOUNTS_MAX: usize = 8;

/// The shortest lifetime of a sandbox, in seconds.
pub const TTL_SECS_MIN: u64 = 1;

/// The longest lifetime of a sandbox, in seconds (a week).
pub const TTL_SECS_MAX: u64 = 604_800;

/// The fewest items a list page asks.
pub const PAGE_LIMIT_MIN: u32 = 1;

/// The most items a list page asks.
pub const PAGE_LIMIT_MAX: u32 = 1_000;

/// The items of a list page that asks no limit.
pub const PAGE_LIMIT_DEFAULT: u32 = 100;

/// Refuses more than 128 labels.
pub fn check_labels(count: usize) -> Result<()> {
    if count > LABELS_MAX {
        return invalid("labels", "at most 128");
    }
    Ok(())
}

/// Refuses more than 16 label filters.
pub fn check_label_filters(count: usize) -> Result<()> {
    if count > LABEL_FILTERS_MAX {
        return invalid("label filters", "at most 16");
    }
    Ok(())
}

/// Refuses an environment of more than 128 names or more than 131,072 bytes of names and values.
pub fn check_env<'a>(env: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<()> {
    let mut names = 0usize;
    let mut bytes = 0usize;
    for (name, value) in env {
        names += 1;
        bytes = bytes.saturating_add(name.len()).saturating_add(value.len());
        if names > ENV_NAMES_MAX {
            return invalid("env", "at most 128 names");
        }
        if bytes > ENV_BYTES_MAX {
            return invalid("env", "at most 131,072 bytes");
        }
    }
    Ok(())
}

/// Refuses more than 8 toolkit mounts.
pub fn check_toolkit_mounts(count: usize) -> Result<()> {
    if count > TOOLKIT_MOUNTS_MAX {
        return invalid("toolkits", "at most 8");
    }
    Ok(())
}

/// A sandbox's lifetime while running: 1 to 604,800 seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct TtlSecs(u64);

impl TtlSecs {
    /// A lifetime of `secs`.
    pub fn new(secs: u64) -> Result<Self> {
        if !(TTL_SECS_MIN..=TTL_SECS_MAX).contains(&secs) {
            return invalid("ttl_secs", "1 to 604,800");
        }
        Ok(TtlSecs(secs))
    }

    /// The lifetime in seconds.
    pub const fn secs(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for TtlSecs {
    type Error = crate::error::DomainError;

    fn try_from(secs: u64) -> Result<Self> {
        TtlSecs::new(secs)
    }
}

impl From<TtlSecs> for u64 {
    fn from(ttl: TtlSecs) -> Self {
        ttl.0
    }
}

/// The items one list page asks: 1 to 1,000, 100 when the request names none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct PageLimit(u32);

impl PageLimit {
    /// The limit of a request that names none.
    pub const DEFAULT: PageLimit = PageLimit(PAGE_LIMIT_DEFAULT);

    /// A limit of `limit`.
    pub fn new(limit: u32) -> Result<Self> {
        if !(PAGE_LIMIT_MIN..=PAGE_LIMIT_MAX).contains(&limit) {
            return invalid("limit", "1 to 1,000");
        }
        Ok(PageLimit(limit))
    }

    /// The limit a request asks, or the default where it asks none.
    pub fn or_default(limit: Option<u32>) -> Result<Self> {
        limit.map_or(Ok(PageLimit::DEFAULT), PageLimit::new)
    }

    /// The limit.
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for PageLimit {
    fn default() -> Self {
        PageLimit::DEFAULT
    }
}

impl TryFrom<u32> for PageLimit {
    type Error = crate::error::DomainError;

    fn try_from(limit: u32) -> Result<Self> {
        PageLimit::new(limit)
    }
}

impl From<PageLimit> for u32 {
    fn from(limit: PageLimit) -> Self {
        limit.0
    }
}

#[cfg(test)]
#[path = "limits.test.rs"]
mod tests;
