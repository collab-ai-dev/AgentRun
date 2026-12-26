//! Request and object limits that more than one component checks: the API server and the
//! standalone node, which serve the same public API, and the node, which checks a create again.

use serde::{Deserialize, Serialize};

use std::fmt::Display;

use crate::error::{Result, invalid, invalid_member};

/// The most labels of a sandbox.
pub const LABELS_MAX: usize = 128;

/// The most bytes of a sandbox's labels, keys and values together: every record of the sandbox
/// repeats them, and a node's answer to a create carries that record.
pub const LABEL_BYTES_MAX: usize = 16_384;

/// The most label filters of one list.
pub const LABEL_FILTERS_MAX: usize = 16;

/// The most environment variables of a create.
pub const ENV_NAMES_MAX: usize = 128;

/// The most bytes of a create's environment, names and values together.
pub const ENV_BYTES_MAX: usize = 131_072;

/// The most bytes of an environment variable's name.
pub const ENV_NAME_BYTES_MAX: usize = 256;

/// The most bytes of an environment variable's value.
pub const ENV_VALUE_BYTES_MAX: usize = 32_768;

/// The prefix of the environment names the platform keeps for itself.
pub const RESERVED_ENV_PREFIX: &str = "AGENTRUN_INTERNAL_";

/// The most bytes of the start a template declares (its command, environment, hooks and
/// probes), as canonical JSON.
pub const TEMPLATE_START_BYTES_MAX: usize = 64 << 10;

/// The most bytes of a create's environment as JSON: escaping may double it.
pub const ENV_ENCODED_BYTES_MAX: usize = 160 << 10;

/// The most bytes of an encoded start a node takes: what each of its parts may take, and room
/// for the rest. The parts are checked where they enter the system, so a start of checked parts
/// always fits.
pub const WORKLOAD_BYTES_MAX: usize = 320 << 10;

/// The most toolkit mounts of a create.
pub const TOOLKIT_MOUNTS_MAX: usize = 8;

/// The shortest lifetime of a sandbox, in seconds.
pub const TTL_SECS_MIN: u64 = 1;

/// The longest lifetime of a sandbox, in seconds (a week).
pub const TTL_SECS_MAX: u64 = 604_800;

/// The width of the steps in which a node states the end of a run, rounded up, in seconds. Nobody
/// may judge a silent node's runs over sooner than one step after it was heard.
pub const DEADLINE_BUCKET_SECS: u64 = 600;

/// The fewest items a list page asks.
pub const PAGE_LIMIT_MIN: u32 = 1;

/// The most items a list page asks.
pub const PAGE_LIMIT_MAX: u32 = 1_000;

/// The items of a list page that asks no limit.
pub const PAGE_LIMIT_DEFAULT: u32 = 100;

/// Refuses more than 128 labels, or labels of more than 16,384 bytes of keys and values.
pub fn check_labels<'a>(labels: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<()> {
    let mut count = 0usize;
    let mut bytes = 0usize;
    for (key, value) in labels {
        count += 1;
        bytes = bytes.saturating_add(key.len()).saturating_add(value.len());
        if count > LABELS_MAX {
            return invalid("labels", "at most 128");
        }
        if bytes > LABEL_BYTES_MAX {
            return invalid("labels", "at most 16,384 bytes of keys and values");
        }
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

/// Refuses an environment name that is not 1 to 256 bytes of `[A-Za-z_][A-Za-z0-9_]*`, or that the
/// platform keeps for itself.
pub fn check_env_name(name: &str) -> Result<()> {
    let bytes = name.as_bytes();
    let well_formed = bytes.len() <= ENV_NAME_BYTES_MAX
        && bytes
            .first()
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
        && bytes
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || *c == b'_');
    if !well_formed {
        return invalid_member(
            "env",
            name,
            "a name is 1 to 256 bytes of [A-Za-z_][A-Za-z0-9_]*",
        );
    }
    if name.starts_with(RESERVED_ENV_PREFIX) {
        return invalid_member("env", name, "the name is reserved");
    }
    Ok(())
}

/// Refuses an environment a guest would not take: more than 128 names, a name
/// [`check_env_name`] refuses, a value of more than 32,768 bytes or with a NUL, or more than
/// 131,072 bytes of names and values. A refusal names the variable and never its value.
pub fn check_env<'a>(env: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<()> {
    let mut names = 0usize;
    let mut bytes = 0usize;
    for (name, value) in env {
        names += 1;
        if names > ENV_NAMES_MAX {
            return invalid("env", "at most 128 names");
        }
        check_env_name(name)?;
        if value.len() > ENV_VALUE_BYTES_MAX {
            return invalid_member("env", name, "a value is at most 32,768 bytes");
        }
        if value.as_bytes().contains(&0) {
            return invalid_member("env", name, "a value holds no NUL");
        }
        bytes = bytes.saturating_add(name.len()).saturating_add(value.len());
        if bytes > ENV_BYTES_MAX {
            return invalid("env", "at most 131,072 bytes");
        }
    }
    Ok(())
}

/// The members `asked` names, each of which `tenant` allows, or all of `tenant` where none is
/// asked. A member outside the tenant's set is refused by name: a caller that asks for one
/// source and is given another would learn it only from how its guest behaves. A list of none is
/// refused too: nothing could start under it.
pub fn narrowed<T: Copy + PartialEq + Display>(
    tenant: &[T],
    asked: Option<&[T]>,
    what: &'static str,
) -> Result<Vec<T>> {
    let Some(asked) = asked else {
        return Ok(tenant.to_vec());
    };
    if asked.is_empty() {
        return invalid(what, "names none of the tenant's");
    }
    for member in asked {
        if !tenant.contains(member) {
            return invalid_member(what, &member.to_string(), "not the tenant's to use");
        }
    }
    Ok(asked.to_vec())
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
