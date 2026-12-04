//! Idempotency: the key a request is remembered under, and the bounds of what the agent
//! remembers.
//!
//! A request that starts or changes something is remembered under its key for the sandbox,
//! across connections; a lifecycle request never is. The request claims its key before it runs;
//! a second request with the same key and content waits for that outcome, and different content
//! is `conflict`. An answer is remembered within the bounds below; a failure that changed
//! nothing is not; an outcome that cannot be known stays `indeterminate` for the sandbox's life.
//! A remembered start is answered by attaching the retrying connection from the first byte.

use std::fmt;

use serde::{Deserialize, Serialize};

/// An idempotency key: 1 to 128 bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IdempotencyKey(String);

impl IdempotencyKey {
    /// The largest key, in bytes.
    pub const MAX_BYTES: usize = 128;

    /// The key's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for IdempotencyKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for IdempotencyKey {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if (1..=Self::MAX_BYTES).contains(&text.len()) {
            Ok(Self(text))
        } else {
            Err(format!(
                "an idempotency key is 1 to {} bytes, not {}",
                Self::MAX_BYTES,
                text.len()
            ))
        }
    }
}

impl TryFrom<&str> for IdempotencyKey {
    type Error = String;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        Self::try_from(text.to_string())
    }
}

impl From<IdempotencyKey> for String {
    fn from(key: IdempotencyKey) -> Self {
        key.0
    }
}

/// The most answers the agent remembers for a sandbox.
pub const REMEMBERED_ANSWERS: usize = 4096;

/// The most bytes of remembered answers the agent keeps for a sandbox.
pub const REMEMBERED_BYTES: usize = 16 << 20;

/// The largest answer the agent remembers; a larger one is not remembered.
pub const REMEMBERED_ANSWER_BYTES: usize = 4 << 10;

#[cfg(test)]
#[path = "idempotency.test.rs"]
mod tests;
