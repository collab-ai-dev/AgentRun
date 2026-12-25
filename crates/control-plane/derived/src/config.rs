//! The derived state's settings and the rules that refuse a connection.

use crate::error::{ConfigSnafu, Result};

/// The largest allowed difference between the Redis clock and the process clock.
pub const CLOCK_SKEW_MAX_MS: i64 = 2_000;

/// The settings every deployable shares (`redis.*`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedConfig {
    /// The prefix of every key: one value for every deployable of the cell.
    pub key_prefix: String,
    /// Every call's deadline.
    pub deadline_ms: u64,
    /// How long a directory key lives after the publish that last wrote or matched it.
    pub directory_ttl_secs: u64,
    /// Changes one directory batch sends at most.
    pub directory_batch_max: usize,
    /// Directory changes waiting for Redis at most; the oldest is dropped past it.
    pub directory_pending_max: usize,
}

impl DerivedConfig {
    /// An API server's settings under a prefix.
    pub fn api_server(key_prefix: impl Into<String>) -> Self {
        DerivedConfig {
            key_prefix: key_prefix.into(),
            deadline_ms: 50,
            directory_ttl_secs: 3600,
            directory_batch_max: 512,
            directory_pending_max: 16_384,
        }
    }

    /// The admin worker's settings under a prefix: its calls read whole deadline hashes.
    pub fn admin_worker(key_prefix: impl Into<String>) -> Self {
        DerivedConfig {
            deadline_ms: 500,
            ..DerivedConfig::api_server(key_prefix)
        }
    }

    /// Refuses a deadline outside 1 ms to 1 s and a prefix that is not 1 to 128 safe ASCII bytes.
    pub fn validate(&self) -> Result<()> {
        if !(1..=1000).contains(&self.deadline_ms) {
            return ConfigSnafu {
                reason: format!("deadline {} ms is outside 1 ms to 1 s", self.deadline_ms),
            }
            .fail();
        }
        let p = self.key_prefix.as_bytes();
        let safe = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':');
        if p.is_empty() || p.len() > 128 || !p.iter().all(safe) {
            return ConfigSnafu {
                reason: "the key prefix is not 1 to 128 safe ASCII bytes".to_owned(),
            }
            .fail();
        }
        if self.directory_ttl_secs == 0
            || self.directory_batch_max == 0
            || self.directory_pending_max == 0
        {
            return ConfigSnafu {
                reason: "the directory's TTL, batch and queue bounds must be positive".to_owned(),
            }
            .fail();
        }
        Ok(())
    }

    /// The directory key of a sandbox.
    pub fn sandbox_key(&self, sandbox_id: &str) -> String {
        format!("{}:sandbox:{sandbox_id}", self.key_prefix)
    }

    /// The approximate quota counter of a tenant.
    pub fn quota_key(&self, tenant: &str) -> String {
        format!("{}:quota:{tenant}", self.key_prefix)
    }

    /// When each API server replica last said that it lives.
    pub fn replicas_key(&self) -> String {
        format!("{}:api-replicas", self.key_prefix)
    }

    /// The highest template generation a replica announced; also the channel it is announced on.
    pub fn generation_key(&self) -> String {
        format!("{}:template-generation", self.key_prefix)
    }

    /// The deadline hash of one node incarnation.
    pub fn deadline_key(&self, node_id: &str, instance: &str) -> String {
        format!("{}:ttl:{node_id}:{instance}", self.key_prefix)
    }
}

/// Refuses a Redis clock more than 2 s from the process clock.
pub fn check_clock(redis_ms: i64, local_ms: i64) -> Result<()> {
    let skew = (redis_ms - local_ms).abs();
    if skew > CLOCK_SKEW_MAX_MS {
        return ConfigSnafu {
            reason: format!("the Redis clock is {skew} ms from the process clock"),
        }
        .fail();
    }
    Ok(())
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
