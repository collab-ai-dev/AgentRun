//! The sealed source of a toolkit build. An API server seals the build's whole source (its URL
//! and endpoint with their query and fragment, its region and its key) into the build's
//! operation record, so the admin worker can send the build again; the store erases it when the
//! operation ends.
//!
//! A seal is AES-256-GCM under one of the cell's 32-byte toolkit seal keys, with a random 96-bit
//! nonce, over the source's JSON. Its associated data binds it to the build's operation, toolkit
//! and tenant, so a sealed source copied into another record does not open. A key is named by the
//! first 8 bytes of its SHA-256 in hex: a holder of several keys (a rotation) seals with its first
//! and opens a seal with the key that made it.
//!
//! Nothing here prints a key or a source: an error names the failure only, and [`SealKeys`]
//! prints how many keys it holds.

use std::any::Any;
use std::sync::Arc;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use snafu::{Location, OptionExt, Snafu};

use crate::models::{NodeToolkitBuildRequest, NodeToolkitSource, SealedToolkitSource};

/// The bytes of a seal key.
pub const KEY_BYTES: usize = 32;

/// The most keys one holder keeps; a rotation holds two.
pub const KEYS_MAX: usize = 8;

/// The bytes of a key's name, before hex.
const KEY_ID_BYTES: usize = 8;

/// Why a key set or a seal is refused. No refusal names a key or a source.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum SealError {
    /// A key that is not 32 bytes as unpadded base64url.
    #[snafu(display("toolkit seal key {index} is not {KEY_BYTES} bytes of unpadded base64url"))]
    KeyText {
        index: usize,
        #[snafu(implicit)]
        location: Location,
    },
    /// No key, or more than a holder keeps.
    #[snafu(display("a toolkit seal key set holds 1 to {KEYS_MAX} keys, not {count}"))]
    KeyCount {
        count: usize,
        #[snafu(implicit)]
        location: Location,
    },
    /// One key given twice.
    #[snafu(display("toolkit seal key {index} is given twice"))]
    KeyTwice {
        index: usize,
        #[snafu(implicit)]
        location: Location,
    },
    /// The seal names a key this holder does not hold.
    #[snafu(display("no toolkit seal key {key_id} is held"))]
    UnknownKey {
        key_id: String,
        #[snafu(implicit)]
        location: Location,
    },
    /// A sealed source that does not open: altered, of another build, or not a source.
    #[snafu(display("the sealed toolkit source does not open"))]
    Open {
        #[snafu(implicit)]
        location: Location,
    },
    /// The source could not be sealed.
    #[snafu(display("the toolkit source cannot be sealed: {reason}"))]
    Seal {
        reason: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for SealError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Public(PublicCode::Internal.answer())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Clone)]
struct Key {
    id: String,
    key: LessSafeKey,
}

/// A holder's toolkit seal keys: the first seals, and each opens the seals it made. Never
/// printed; the empty set seals nothing.
#[derive(Clone, Default)]
pub struct SealKeys {
    keys: Arc<Vec<Key>>,
}

impl std::fmt::Debug for SealKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never a key.
        f.debug_struct("SealKeys")
            .field("keys", &self.keys.len())
            .finish_non_exhaustive()
    }
}

impl PartialEq for SealKeys {
    fn eq(&self, other: &Self) -> bool {
        self.ids().eq(other.ids())
    }
}

impl SealKeys {
    /// The keys of `text`: 1 to [`KEYS_MAX`] keys of 32 bytes as unpadded base64url, separated by
    /// whitespace; the first seals. A key given twice refuses the text.
    pub fn parse(text: &str) -> Result<Self, SealError> {
        let entries: Vec<&str> = text.split_ascii_whitespace().collect();
        if entries.is_empty() || entries.len() > KEYS_MAX {
            return KeyCountSnafu {
                count: entries.len(),
            }
            .fail();
        }
        let mut keys: Vec<Key> = Vec::with_capacity(entries.len());
        for (i, entry) in entries.iter().enumerate() {
            let index = i + 1;
            let bytes = URL_SAFE_NO_PAD
                .decode(entry)
                .ok()
                .filter(|bytes| bytes.len() == KEY_BYTES)
                .context(KeyTextSnafu { index })?;
            let id = key_id(&bytes);
            if keys.iter().any(|held| held.id == id) {
                return KeyTwiceSnafu { index }.fail();
            }
            let unbound = UnboundKey::new(&AES_256_GCM, &bytes)
                .map_err(|_| KeyTextSnafu { index }.build())?;
            keys.push(Key {
                id,
                key: LessSafeKey::new(unbound),
            });
        }
        Ok(SealKeys {
            keys: Arc::new(keys),
        })
    }

    /// Whether no key is held.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// How many keys are held.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// The name of each key held, the sealing one first.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.keys.iter().map(|k| k.id.as_str())
    }

    /// Whether the key `key_id` names is held.
    pub fn holds(&self, key_id: &str) -> bool {
        self.ids().any(|id| id == key_id)
    }

    /// Seals the source of `build` under the first key, bound to the build's operation, toolkit
    /// and tenant; `None` where no key is held.
    pub fn seal(
        &self,
        build: &NodeToolkitBuildRequest,
    ) -> Result<Option<SealedToolkitSource>, SealError> {
        let Some(key) = self.keys.first() else {
            return Ok(None);
        };
        let mut nonce = [0_u8; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).map_err(|_| {
            SealSnafu {
                reason: "the system gave no randomness",
            }
            .build()
        })?;
        let mut sealed = serde_json::to_vec(&build.source).map_err(|_| {
            SealSnafu {
                reason: "the source does not encode",
            }
            .build()
        })?;
        key.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(binding(build)),
                &mut sealed,
            )
            .map_err(|_| {
                SealSnafu {
                    reason: "the source is too long",
                }
                .build()
            })?;
        let mut bytes = Vec::with_capacity(NONCE_LEN + sealed.len());
        bytes.extend_from_slice(&nonce);
        bytes.extend_from_slice(&sealed);
        Ok(Some(SealedToolkitSource {
            key_id: key.id.clone(),
            sealed: URL_SAFE_NO_PAD.encode(bytes),
        }))
    }

    /// Opens the source `sealed` holds for `build`, the build as its operation records it: the
    /// seal must name a key held and be bound to the build's operation, toolkit and tenant.
    pub fn open(
        &self,
        build: &NodeToolkitBuildRequest,
        sealed: &SealedToolkitSource,
    ) -> Result<NodeToolkitSource, SealError> {
        let key = self
            .keys
            .iter()
            .find(|k| k.id == sealed.key_id)
            .context(UnknownKeySnafu {
                key_id: sealed.key_id.clone(),
            })?;
        let mut bytes = URL_SAFE_NO_PAD
            .decode(&sealed.sealed)
            .map_err(|_| OpenSnafu.build())?;
        if bytes.len() < NONCE_LEN + AES_256_GCM.tag_len() {
            return OpenSnafu.fail();
        }
        let mut body = bytes.split_off(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(&bytes).map_err(|_| OpenSnafu.build())?;
        let plain = key
            .key
            .open_in_place(nonce, Aad::from(binding(build)), &mut body)
            .map_err(|_| OpenSnafu.build())?;
        // A decode error may quote the text, so it is not kept.
        serde_json::from_slice(plain).map_err(|_| OpenSnafu.build())
    }
}

/// The associated data of a build's seal: its operation, toolkit and tenant.
fn binding(build: &NodeToolkitBuildRequest) -> Vec<u8> {
    format!(
        "agentrun toolkit source\0{}\0{}\0{}",
        build.operation_id, build.toolkit, build.tenant_id
    )
    .into_bytes()
}

/// A key's name: the first 8 bytes of its SHA-256, in hex.
fn key_id(key: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, key);
    digest
        .as_ref()
        .iter()
        .take(KEY_ID_BYTES)
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
#[path = "seal.test.rs"]
mod tests;
