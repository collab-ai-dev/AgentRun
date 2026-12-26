//! Authentication by E2B API key: the key's format, and the key a request presents. Whose key it is, the
//! backend answers: it holds the keys beside every other credential of its process, so that one secret is
//! one identity.

use std::fmt;

use axum::http::HeaderMap;

use crate::error::{MalformedKeySnafu, Result, UnauthenticatedSnafu};

/// The header that carries the key. The SDK sends `X-API-KEY`; header names are case insensitive.
pub const KEY_HEADER: &str = "x-api-key";

/// The fixed start of every key.
pub const KEY_PREFIX: &str = "e2b_";

/// The length of a key: the prefix and 64 hexadecimal digits.
pub const KEY_LEN: usize = KEY_PREFIX.len() + 64;

/// The most keys one tenant has: the one in use, the one that follows it, and two to spare.
pub const KEYS_PER_TENANT_MAX: usize = 4;

/// An E2B API key: `e2b_` followed by 64 lower-case hexadecimal digits. Its `Debug` never shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct E2bKey([u8; KEY_LEN]);

impl E2bKey {
    /// Parses a key, refusing any other spelling.
    pub fn parse(text: &[u8]) -> Result<Self> {
        if !Self::is_well_formed(text) {
            return MalformedKeySnafu.fail();
        }
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(text);
        Ok(E2bKey(key))
    }

    /// Whether `text` has the form of a key. The form is public; only the digits are secret.
    pub fn is_well_formed(text: &[u8]) -> bool {
        text.len() == KEY_LEN
            && text.starts_with(KEY_PREFIX.as_bytes())
            && text[KEY_PREFIX.len()..]
                .iter()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
    }

    /// The key's bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for E2bKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("E2bKey(..)")
    }
}

/// The key a request presents: exactly one key header, in the form of a key.
pub(crate) fn presented_key(headers: &HeaderMap) -> Result<E2bKey> {
    let mut values = headers.get_all(KEY_HEADER).iter();
    let Some(value) = values.next() else {
        return UnauthenticatedSnafu {
            reason: "no X-API-Key header",
        }
        .fail();
    };
    if values.next().is_some() {
        return UnauthenticatedSnafu {
            reason: "more than one X-API-Key header",
        }
        .fail();
    }
    E2bKey::parse(value.as_bytes()).or_else(|_| {
        UnauthenticatedSnafu {
            reason: "the X-API-Key header is not an E2B API key",
        }
        .fail()
    })
}

#[cfg(test)]
#[path = "auth.test.rs"]
mod tests;
