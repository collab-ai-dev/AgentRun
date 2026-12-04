//! Authentication by E2B API key: the key's format, the ring of configured keys and the constant-time
//! lookup of a presented key.
//!
//! The ring is a value, not a store: the API server loads it from each tenant's key file at start and on
//! reload, swaps it whole, and hands the current one to the facade through the backend.

use std::fmt;

use agentrun_identity::TenantId;
use axum::http::HeaderMap;
use subtle::{ConditionallySelectable, ConstantTimeEq};

use crate::error::{
    DuplicateKeySnafu, KeyIsTokenSnafu, MalformedKeySnafu, Result, TenantKeyTwiceSnafu,
    UnauthenticatedSnafu,
};

/// The header that carries the key. The SDK sends `X-API-KEY`; header names are case insensitive.
pub const KEY_HEADER: &str = "x-api-key";

/// The fixed start of every key.
pub const KEY_PREFIX: &str = "e2b_";

/// The length of a key: the prefix and 64 hexadecimal digits.
pub const KEY_LEN: usize = KEY_PREFIX.len() + 64;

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

/// What a configured key authorizes: its tenant, under the credential epoch the key was loaded at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyEntry {
    /// The tenant the key belongs to.
    pub tenant: TenantId,
    /// The tenant's credential epoch when the key was loaded; a rotated epoch makes the key stale.
    pub credential_epoch: u64,
}

/// Every configured key: one per tenant, each distinct.
#[derive(Clone, Default)]
pub struct KeyRing {
    keys: Vec<(E2bKey, KeyEntry)>,
}

impl KeyRing {
    /// A ring of these keys. A key configured twice, or a tenant with two keys, refuses the load.
    pub fn new(entries: impl IntoIterator<Item = (E2bKey, KeyEntry)>) -> Result<Self> {
        let mut keys: Vec<(E2bKey, KeyEntry)> = Vec::new();
        for (key, entry) in entries {
            if keys.iter().any(|(held, _)| *held == key) {
                return DuplicateKeySnafu.fail();
            }
            if keys.iter().any(|(_, held)| held.tenant == entry.tenant) {
                return TenantKeyTwiceSnafu {
                    tenant: entry.tenant,
                }
                .fail();
            }
            keys.push((key, entry));
        }
        Ok(KeyRing { keys })
    }

    /// Refuses the ring when a key equals any other identity's token (a tenant's bearer token, a node's or a
    /// service's token), so no secret authenticates as two identities.
    pub fn refuse_tokens<'a>(&self, tokens: impl IntoIterator<Item = &'a [u8]>) -> Result<()> {
        for token in tokens {
            if self.keys.iter().any(|(key, _)| key.as_bytes() == token) {
                return KeyIsTokenSnafu.fail();
            }
        }
        Ok(())
    }

    /// The entry of the key equal to `presented`. The presented bytes are compared with every configured
    /// key, each comparison in constant time and none skipped, so the time taken does not depend on which
    /// key matched or whether one did.
    pub fn find(&self, presented: &[u8]) -> Option<KeyEntry> {
        let mut found = subtle::Choice::from(0);
        let mut index = 0u64;
        for (i, (key, _)) in self.keys.iter().enumerate() {
            let equal = key.as_bytes().ct_eq(presented);
            index.conditional_assign(&(i as u64), equal);
            found |= equal;
        }
        if bool::from(found) {
            usize::try_from(index)
                .ok()
                .and_then(|i| self.keys.get(i))
                .map(|(_, entry)| *entry)
        } else {
            None
        }
    }

    /// The number of configured keys.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether no key is configured.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

impl fmt::Debug for KeyRing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyRing({} keys)", self.keys.len())
    }
}

/// The key a request presents: exactly one key header, in the form of a key.
pub(crate) fn presented_key(headers: &HeaderMap) -> Result<&[u8]> {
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
    let key = value.as_bytes();
    if !E2bKey::is_well_formed(key) {
        return UnauthenticatedSnafu {
            reason: "the X-API-Key header is not an E2B API key",
        }
        .fail();
    }
    Ok(key)
}

#[cfg(test)]
#[path = "auth.test.rs"]
mod tests;
