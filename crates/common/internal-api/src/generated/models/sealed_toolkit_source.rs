// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SealedToolkitSource : A toolkit build's whole source (its URL and endpoint with their query and fragment, and its key), sealed under one of the cell's toolkit seal keys and bound to its build's operation, toolkit and tenant. Only a holder of the key opens it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealedToolkitSource {
    /// The key that sealed it: the first 8 bytes of the key's SHA-256, in hex.
    #[serde(rename = "key_id")]
    pub key_id: String,
    /// Unpadded base64url of the 12-byte nonce, then the AES-256-GCM ciphertext of the source's JSON with its 16-byte tag.
    #[serde(rename = "sealed")]
    pub sealed: String,
}

impl SealedToolkitSource {
    /// A toolkit build's whole source (its URL and endpoint with their query and fragment, and its key), sealed under one of the cell's toolkit seal keys and bound to its build's operation, toolkit and tenant. Only a holder of the key opens it.
    pub fn new(key_id: String, sealed: String) -> SealedToolkitSource {
        SealedToolkitSource { key_id, sealed }
    }
}
