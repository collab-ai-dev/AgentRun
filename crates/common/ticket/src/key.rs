//! Ticket key IDs, the public halves verifiers hold, and key sets.

use std::borrow::Borrow;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use ahash::AHashMap;
use ed25519_dalek::VerifyingKey;
use snafu::{OptionExt, ensure};

use crate::error::{
    DuplicateKeyIdSnafu, InvalidKeyIdSnafu, InvalidPublicKeySnafu, KeyError, NoKeysSnafu,
    TooManyKeysSnafu,
};
use crate::text::{decode_32, encode_32};

/// The longest key ID, in characters.
pub const KID_MAX_LEN: usize = 128;

/// A ticket key ID: 1 to 128 characters of `[A-Za-z0-9._-]`. Held inline, so a ticket that
/// names one costs no allocation.
#[derive(Clone, Copy)]
pub struct KeyId {
    len: u8,
    bytes: [u8; KID_MAX_LEN],
}

const fn is_kid_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-')
}

impl KeyId {
    /// Parses a key ID.
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        KeyId::from_bytes(text.as_bytes()).context(InvalidKeyIdSnafu)
    }

    /// The key ID of these bytes, if they are one.
    pub(crate) fn from_bytes(text: &[u8]) -> Option<Self> {
        if text.is_empty() || !text.iter().all(|&c| is_kid_char(c)) {
            return None;
        }
        let len = u8::try_from(text.len())
            .ok()
            .filter(|&n| usize::from(n) <= KID_MAX_LEN)?;
        let mut bytes = [0u8; KID_MAX_LEN];
        bytes[..text.len()].copy_from_slice(text);
        Some(KeyId { len, bytes })
    }

    /// The key ID as text.
    pub fn as_str(&self) -> &str {
        // Only `[A-Za-z0-9._-]` is ever stored.
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or_default()
    }
}

impl PartialEq for KeyId {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for KeyId {}

impl Hash for KeyId {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // As `str` hashes, so a map keyed by `KeyId` is looked up by `&str`.
        self.as_str().hash(state);
    }
}

impl Borrow<str> for KeyId {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KeyId({})", self.as_str())
    }
}

impl FromStr for KeyId {
    type Err = KeyError;

    fn from_str(text: &str) -> Result<Self, KeyError> {
        KeyId::parse(text)
    }
}

/// The public half of a ticket key under its key ID: what a verifier holds.
#[derive(Clone)]
pub struct IssuerKey {
    kid: KeyId,
    key: VerifyingKey,
}

impl IssuerKey {
    /// The key of these 32 public bytes. Bytes that name no point of the curve, or a point of
    /// small order (a key under which forgeries are possible), are refused.
    pub fn new(kid: KeyId, public_key: &[u8; 32]) -> Result<Self, KeyError> {
        let key = VerifyingKey::from_bytes(public_key)
            .ok()
            .filter(|key| !key.is_weak())
            .context(InvalidPublicKeySnafu { kid })?;
        Ok(IssuerKey { kid, key })
    }

    /// The key of a key ID and its public key as unpadded base64url, the inline form of a
    /// configuration.
    pub fn parse(kid: &str, public_key: &str) -> Result<Self, KeyError> {
        let kid = KeyId::parse(kid)?;
        let bytes = decode_32(public_key.as_bytes()).context(InvalidPublicKeySnafu { kid })?;
        IssuerKey::new(kid, &bytes)
    }

    /// The key of a key ID and the text of a public key file: unpadded base64url with any
    /// surrounding whitespace ignored.
    pub fn from_file_text(kid: &str, text: &str) -> Result<Self, KeyError> {
        IssuerKey::parse(kid, text.trim())
    }

    pub(crate) fn from_verifying_key(kid: KeyId, key: VerifyingKey) -> Self {
        IssuerKey { kid, key }
    }

    /// The key ID.
    pub fn kid(&self) -> &KeyId {
        &self.kid
    }

    /// The 32 public bytes.
    pub fn public_key(&self) -> &[u8; 32] {
        self.key.as_bytes()
    }

    /// The public key as unpadded base64url.
    pub fn public_key_text(&self) -> String {
        String::from_utf8_lossy(&encode_32(self.key.as_bytes())).into_owned()
    }

    pub(crate) fn verifying_key(&self) -> &VerifyingKey {
        &self.key
    }
}

impl PartialEq for IssuerKey {
    fn eq(&self, other: &Self) -> bool {
        self.kid == other.kid && self.key.as_bytes() == other.key.as_bytes()
    }
}

impl Eq for IssuerKey {}

impl fmt::Debug for IssuerKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IssuerKey")
            .field("kid", &self.kid.as_str())
            .field("public_key", &self.public_key_text())
            .finish()
    }
}

/// The ticket keys a verifier accepts, each under its own key ID. A set holds at least one key
/// and never two under one key ID.
#[derive(Clone)]
pub struct KeySet {
    keys: Box<[IssuerKey]>,
    by_kid: AHashMap<KeyId, u16>,
}

impl KeySet {
    /// The most keys a set holds; a place in the set fits 16 bits and one value stays free.
    pub const MAX_KEYS: usize = u16::MAX as usize - 1;

    /// A set of these keys.
    pub fn new(keys: impl IntoIterator<Item = IssuerKey>) -> Result<Self, KeyError> {
        let keys: Box<[IssuerKey]> = keys.into_iter().collect();
        ensure!(!keys.is_empty(), NoKeysSnafu);
        ensure!(
            keys.len() <= KeySet::MAX_KEYS,
            TooManyKeysSnafu {
                count: keys.len(),
                max: KeySet::MAX_KEYS,
            }
        );
        let mut by_kid = AHashMap::with_capacity(keys.len());
        for (index, key) in keys.iter().enumerate() {
            let index = u16::try_from(index).ok().context(TooManyKeysSnafu {
                count: keys.len(),
                max: KeySet::MAX_KEYS,
            })?;
            ensure!(
                by_kid.insert(key.kid, index).is_none(),
                DuplicateKeyIdSnafu { kid: key.kid }
            );
        }
        Ok(KeySet { keys, by_kid })
    }

    /// The key under this key ID.
    pub fn get(&self, kid: &str) -> Option<&IssuerKey> {
        self.find(kid).map(|(_, key)| key)
    }

    /// The key under this key ID, with its place in the set.
    pub(crate) fn find(&self, kid: &str) -> Option<(u16, &IssuerKey)> {
        let index = *self.by_kid.get(kid)?;
        Some((index, self.at(index)?))
    }

    /// The key at this place in the set.
    pub(crate) fn at(&self, index: u16) -> Option<&IssuerKey> {
        self.keys.get(usize::from(index))
    }

    /// Whether the set holds this key under its key ID: a standalone node refuses to start
    /// unless its verifiers list the public half of the key it signs with.
    pub fn lists(&self, key: &IssuerKey) -> bool {
        self.get(key.kid.as_str()) == Some(key)
    }

    /// The number of keys.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether the set is empty; a constructed set never is.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The keys, in the order the set was built from.
    pub fn iter(&self) -> impl Iterator<Item = &IssuerKey> {
        self.keys.iter()
    }
}

/// Two sets are equal when they hold the same keys under the same key IDs, in any order.
impl PartialEq for KeySet {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && other.iter().all(|key| self.lists(key))
    }
}

impl Eq for KeySet {}

impl fmt::Debug for KeySet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.keys.iter()).finish()
    }
}

#[cfg(test)]
#[path = "key.test.rs"]
mod tests;
