//! The owner claim a VMM's owner manifest carries.
//!
//! The control process signs the claim with the node's owner key when it starts a VMM, and a
//! restarted control process adopts a VMM only when its claim verifies and names the sandbox,
//! tenant and execution generation of the row. A backend stores only the signed claim, never
//! the key. A claim of a generation the row no longer names is not adopted, so a lost tail of
//! the node database never becomes double ownership.

use std::fmt;

use agentrun_identity::{SandboxId, TenantId};
use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use snafu::ensure;
use subtle::ConstantTimeEq;

use crate::error::{ClaimFieldSnafu, ClaimSignatureSnafu, ClaimVersionSnafu, Result};

/// The claim version this build writes and reads.
pub const OWNER_CLAIM_VERSION: u8 = 1;

const MAC_DOMAIN: &[u8] = b"agentrun-owner-lease-v1";

/// The node's owner key: 32 random bytes, created once.
#[derive(Clone)]
pub struct OwnerKey([u8; 32]);

impl OwnerKey {
    /// The key of these bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        OwnerKey(bytes)
    }

    fn mac(&self) -> Hmac<Sha256> {
        // HMAC pads a key shorter than the hash's 64-byte block with zeros, so the padded key
        // gives the same MAC and the infallible constructor applies.
        let mut block = [0u8; 64];
        block[..32].copy_from_slice(&self.0);
        <Hmac<Sha256> as KeyInit>::new(&block.into())
    }
}

impl fmt::Debug for OwnerKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OwnerKey(..)")
    }
}

/// A signed owner claim: the run that owns a VMM process.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerClaim {
    /// The claim version, 1.
    pub version: u8,
    /// The sandbox.
    pub sandbox_id: SandboxId,
    /// The tenant, or none.
    pub tenant: Option<TenantId>,
    /// The row's execution generation at the start.
    pub generation: u64,
    /// 32 random bytes as hexadecimal, new for each start.
    pub nonce: String,
    /// HMAC-SHA256 over the claim's fields, as hexadecimal.
    pub signature: String,
}

impl OwnerClaim {
    /// Signs a claim with the node's owner key.
    pub fn sign(
        key: &OwnerKey,
        sandbox_id: SandboxId,
        tenant: Option<TenantId>,
        generation: u64,
        nonce: [u8; 32],
    ) -> Self {
        let nonce = hex::encode(nonce);
        let tag = mac_of(
            key,
            OWNER_CLAIM_VERSION,
            sandbox_id,
            tenant,
            generation,
            &nonce,
        );
        OwnerClaim {
            version: OWNER_CLAIM_VERSION,
            sandbox_id,
            tenant,
            generation,
            nonce,
            signature: hex::encode(tag),
        }
    }

    /// Verifies the claim's signature with the node's owner key, in constant time.
    pub fn verify(&self, key: &OwnerKey) -> Result<()> {
        ensure!(
            self.version == OWNER_CLAIM_VERSION,
            ClaimVersionSnafu {
                version: self.version
            }
        );
        let mut nonce = [0u8; 32];
        ensure!(
            self.nonce.len() == 64 && is_lower_hex(&self.nonce),
            ClaimFieldSnafu { field: "nonce" }
        );
        hex::decode_to_slice(&self.nonce, &mut nonce)
            .ok()
            .ok_or_else(|| ClaimFieldSnafu { field: "nonce" }.build())?;
        let mut claimed = [0u8; 32];
        ensure!(
            self.signature.len() == 64 && is_lower_hex(&self.signature),
            ClaimFieldSnafu { field: "signature" }
        );
        hex::decode_to_slice(&self.signature, &mut claimed)
            .ok()
            .ok_or_else(|| ClaimFieldSnafu { field: "signature" }.build())?;
        let expected = mac_of(
            key,
            self.version,
            self.sandbox_id,
            self.tenant,
            self.generation,
            &self.nonce,
        );
        ensure!(bool::from(expected.ct_eq(&claimed)), ClaimSignatureSnafu);
        Ok(())
    }

    /// Whether the claim names the run of a row: its sandbox, tenant and execution generation.
    pub fn names_run(
        &self,
        sandbox_id: SandboxId,
        tenant: Option<TenantId>,
        generation: u64,
    ) -> bool {
        self.sandbox_id == sandbox_id && self.tenant == tenant && self.generation == generation
    }
}

fn is_lower_hex(text: &str) -> bool {
    text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn length_prefixed(mac: &mut Hmac<Sha256>, bytes: &[u8]) {
    // A usize always fits a u64 on the platforms this workspace builds for.
    mac.update(&(bytes.len() as u64).to_be_bytes());
    mac.update(bytes);
}

/// The MAC input: the domain, the version byte, the sandbox ID length-prefixed (8-byte
/// big-endian length), a byte 1 and the tenant length-prefixed or a byte 0, the generation as 8
/// bytes big-endian, and the nonce text length-prefixed.
fn mac_of(
    key: &OwnerKey,
    version: u8,
    sandbox_id: SandboxId,
    tenant: Option<TenantId>,
    generation: u64,
    nonce: &str,
) -> [u8; 32] {
    let mut mac = key.mac();
    mac.update(MAC_DOMAIN);
    mac.update(&[version]);
    length_prefixed(&mut mac, sandbox_id.to_string().as_bytes());
    match tenant {
        Some(tenant) => {
            mac.update(&[1]);
            length_prefixed(&mut mac, tenant.as_str().as_bytes());
        }
        None => mac.update(&[0]),
    }
    mac.update(&generation.to_be_bytes());
    length_prefixed(&mut mac, nonce.as_bytes());
    mac.finalize().into_bytes().into()
}

#[cfg(test)]
#[path = "owner.test.rs"]
mod tests;
