//! Disk versions: the limits of what a create and a call may ask, checked by the same functions
//! at the API server and on a node.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::{Result, invalid};

/// The largest disk that keeps versions, in GiB: the most that the disk engine takes.
pub const VERSIONED_DISK_MAX_GIB: u64 = 256;

/// The most labels of a version.
pub const VERSION_LABELS_MAX: usize = 16;

/// The most characters of a label's name and of its value. Characters, as a schema's
/// `maxLength` counts them, and not bytes.
pub const VERSION_LABEL_MAX_CHARS: usize = 128;

/// The longest time after which a version may be asked to end: 100 years.
pub const VERSION_EXPIRES_MAX_SECS: u64 = 100 * 365 * 24 * 3600;

/// The versions of a page of a list where the call names no limit.
pub const VERSION_PAGE_DEFAULT: u32 = 100;

/// The most versions of a page of a list.
pub const VERSION_PAGE_MAX: u32 = 1_000;

/// Which versions of a sandbox stay. A rule that is left out holds nothing; a set replaces the
/// one before it whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionRules {
    /// The newest versions that stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_last_count: Option<u32>,
    /// How long before the newest version a version stays, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_last_secs: Option<u64>,
    /// The most that the versions take beside the disks themselves. Left out: the size of the
    /// disks that keep versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

impl VersionRules {
    /// Refuses a rule of 0: it would hold nothing and reads like "no rule".
    pub fn check(&self) -> Result<()> {
        if self.keep_last_count == Some(0) {
            return invalid("keep_last_count", "at least 1");
        }
        if self.keep_last_secs == Some(0) {
            return invalid("keep_last_secs", "at least 1");
        }
        if self.max_bytes == Some(0) {
            return invalid("max_bytes", "at least 1");
        }
        Ok(())
    }

    /// The space of the versions: what the rules name, or the size of the disks that keep
    /// versions.
    pub fn space_bytes(&self, disks_bytes: u64) -> u64 {
        self.max_bytes.unwrap_or(disks_bytes)
    }
}

/// What a sandbox keeps versions of, as its create said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskVersionsSpec {
    /// Versions may have the root disk; each take says whether its version does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub root: bool,
    /// The disk version whose root the sandbox's root begins as, over the template's image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_from_version: Option<agentrun_identity::DiskVersionId>,
    /// The rules.
    #[serde(default)]
    pub rules: VersionRules,
}

/// Why no version that holds the root goes to the origin.
pub const ROOT_NEVER_DURABLE: &str = "a disk version that holds the root is never durable: its \
     layer would stand on the node's own image of the template";

/// Checks the labels of a version: at most 16, each name and each value of 1 to 128
/// characters.
pub fn check_version_labels(labels: &BTreeMap<String, String>) -> Result<()> {
    if labels.len() > VERSION_LABELS_MAX {
        return invalid("labels", "at most 16 labels");
    }
    let fits = |text: &str| (1..=VERSION_LABEL_MAX_CHARS).contains(&text.chars().count());
    if labels
        .iter()
        .any(|(name, value)| !fits(name) || !fits(value))
    {
        return invalid("labels", "a name and a value of 1 to 128 characters each");
    }
    Ok(())
}

/// When a version that is to end `after_secs` from `now_ms` ends, in Unix milliseconds: from 1 s
/// to 100 years, and at a whole second, never before the time that was asked for. The record at
/// the control store holds seconds, so a version ends at one time wherever it is read.
pub fn version_expiry_ms(now_ms: u64, after_secs: u64) -> Result<u64> {
    if !(1..=VERSION_EXPIRES_MAX_SECS).contains(&after_secs) {
        return invalid("expires_after_secs", "from 1 second to 100 years");
    }
    Ok(now_ms
        .div_ceil(1_000)
        .saturating_add(after_secs)
        .saturating_mul(1_000))
}

/// The limit of a page: 100 where none is named, else 1 to 1,000.
pub fn version_page_limit(limit: Option<u32>) -> Result<u32> {
    match limit {
        None => Ok(VERSION_PAGE_DEFAULT),
        Some(limit) if (1..=VERSION_PAGE_MAX).contains(&limit) => Ok(limit),
        Some(_) => invalid("limit", "from 1 to 1000"),
    }
}

/// The sequence number that a cursor of a sandbox's list names. A cursor has one spelling, the
/// number in decimal as it is printed: `+7`, `07` and an empty text are refused.
pub fn parse_version_cursor(cursor: &str) -> Result<u64> {
    match cursor.parse::<u64>() {
        Ok(sequence) if sequence.to_string() == cursor => Ok(sequence),
        _ => invalid("cursor", "the next_cursor of the page before, unchanged"),
    }
}

/// Checks the size of a disk that keeps versions, in bytes: whole GiB, from 1 to 256.
pub fn check_versioned_disk_bytes(size_bytes: u64) -> Result<()> {
    let unit = crate::mount::SCRATCH_UNIT_BYTES;
    if size_bytes == 0
        || !size_bytes.is_multiple_of(unit)
        || size_bytes / unit > VERSIONED_DISK_MAX_GIB
    {
        return invalid(
            "a disk that keeps versions",
            "a size of 1 to 256 GiB, in whole GiB",
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "disk_version.test.rs"]
mod tests;
