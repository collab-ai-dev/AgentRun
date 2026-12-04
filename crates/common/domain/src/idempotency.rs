//! The idempotency key a mutation carries.

use std::fmt;
use std::str::FromStr;

use crate::error::{DomainError, Result, invalid};
use crate::text::text_serde;

/// The fewest bytes of an idempotency key.
pub const IDEMPOTENCY_KEY_MIN_BYTES: usize = 1;

/// The most bytes of an idempotency key.
pub const IDEMPOTENCY_KEY_MAX_BYTES: usize = 256;

const WHAT: &str = "idempotency key";

/// An idempotency key: 1 to 256 bytes, each visible ASCII (`0x21..=0x7e`). The caller chooses
/// it; the operation it names is derived from the tenant, the resource and the key, so the same
/// key on another resource is another operation.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdempotencyKey(Box<str>);

impl IdempotencyKey {
    /// Parses a key, refusing an empty or longer key and any byte outside `0x21..=0x7e`.
    pub fn parse(text: &str) -> Result<Self> {
        Self::check(text.as_bytes())?;
        Ok(IdempotencyKey(text.into()))
    }

    /// Parses a key from the raw bytes of a header value.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        Self::check(bytes)?;
        // Every byte is visible ASCII, so the bytes are UTF-8.
        match std::str::from_utf8(bytes) {
            Ok(text) => Ok(IdempotencyKey(text.into())),
            Err(_) => invalid(WHAT, "a byte is outside 0x21..=0x7e"),
        }
    }

    fn check(bytes: &[u8]) -> Result<()> {
        if bytes.len() < IDEMPOTENCY_KEY_MIN_BYTES || bytes.len() > IDEMPOTENCY_KEY_MAX_BYTES {
            return invalid(WHAT, "a key is 1 to 256 bytes");
        }
        if !bytes.iter().all(|b| (0x21..=0x7e).contains(b)) {
            return invalid(WHAT, "a byte is outside 0x21..=0x7e");
        }
        Ok(())
    }

    /// The key as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The key's bytes, as the operation derivation reads them.
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl fmt::Display for IdempotencyKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for IdempotencyKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "IdempotencyKey({})", self.0)
    }
}

impl FromStr for IdempotencyKey {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        IdempotencyKey::parse(text)
    }
}

impl TryFrom<&str> for IdempotencyKey {
    type Error = DomainError;

    fn try_from(text: &str) -> Result<Self> {
        IdempotencyKey::parse(text)
    }
}

text_serde!(IdempotencyKey);

#[cfg(test)]
#[path = "idempotency.test.rs"]
mod tests;
