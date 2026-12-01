//! The digests a consumer checks a node's facts by.
//!
//! **Section digests** (tenants, holdings, warm stock) are the wrapping 64-bit sum of `hash64`
//! over each entry, so an entry moves the digest in constant time and order never does.
//! `hash64(parts)` is FNV-1a over each part's bytes, each part followed by the separator byte
//! `0xff`, then the SplitMix64 finalizer.
//!
//! **The roster's set digest** is the count of entries and the sum of their hashes modulo
//! 2^128. An entry's hash is the first 16 bytes of SHA-256 over its 73 canonical bytes, read as a
//! little-endian `u128`.

use agentrun_identity::{NodeTag, TenantId};
use sha2::{Digest, Sha256};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const SEPARATOR: u8 = 0xff;

/// The hash of an entry of a section, over its parts.
#[derive(Clone, Copy, Debug)]
pub struct Hash64(u64);

impl Default for Hash64 {
    fn default() -> Self {
        Hash64(FNV_OFFSET)
    }
}

impl Hash64 {
    /// A hash with no part yet.
    pub fn new() -> Self {
        Hash64::default()
    }

    /// Adds one part.
    pub fn part(mut self, bytes: &[u8]) -> Self {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
        self.0 = (self.0 ^ u64::from(SEPARATOR)).wrapping_mul(FNV_PRIME);
        self
    }

    /// The final hash.
    pub fn finish(self) -> u64 {
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        h ^ (h >> 31)
    }
}

/// The hash of a tenant's entry: its ID, then each held resource in name order as its name, a
/// zero byte and its quantity (`u64` little-endian).
pub fn tenant_entry_hash<'a>(tenant: &str, held: impl IntoIterator<Item = (&'a str, u64)>) -> u64 {
    let mut hash = Hash64::new().part(tenant.as_bytes());
    let mut part = Vec::with_capacity(32);
    for (name, quantity) in held {
        if quantity == 0 {
            continue;
        }
        part.clear();
        part.extend_from_slice(name.as_bytes());
        part.push(0);
        part.extend_from_slice(&quantity.to_le_bytes());
        hash = hash.part(&part);
    }
    hash.finish()
}

/// The readiness byte of a holding.
pub fn readiness_byte(
    head: bool,
    encoded: bool,
    realized: bool,
    hot: bool,
    flat_disk: bool,
    flat_memory: bool,
) -> u8 {
    u8::from(head)
        | u8::from(encoded) << 1
        | u8::from(realized) << 2
        | u8::from(hot) << 3
        | u8::from(flat_disk) << 4
        | u8::from(flat_memory) << 5
}

/// The hash of a holding: its template reference, its identity digest text and its readiness
/// byte.
pub fn holding_entry_hash(template: &str, identity_digest: &str, readiness: u8) -> u64 {
    Hash64::new()
        .part(template.as_bytes())
        .part(identity_digest.as_bytes())
        .part(&[readiness])
        .finish()
}

/// The hash of a warm stock entry: its tenant, its key, its ready and creating counts, and the
/// age of its oldest ready stock (`0x01` and the age, or nine zero bytes when there is none).
pub fn warm_entry_hash(
    tenant: &str,
    key: &str,
    ready: u64,
    creating: u64,
    oldest_ready_age_secs: Option<u64>,
) -> u64 {
    let mut age = [0u8; 9];
    if let Some(secs) = oldest_ready_age_secs {
        age[0] = 1;
        age[1..].copy_from_slice(&secs.to_le_bytes());
    }
    Hash64::new()
        .part(tenant.as_bytes())
        .part(key.as_bytes())
        .part(&ready.to_le_bytes())
        .part(&creating.to_le_bytes())
        .part(&age)
        .finish()
}

/// The length of a roster entry's canonical bytes.
pub const ROSTER_ENTRY_LEN: usize = 73;

/// A roster entry in its canonical form: the same for every consumer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CanonicalRosterEntry {
    /// The sandbox key: the sandbox ID's `{id}` value.
    pub sandbox_key: u128,
    /// The tenant.
    pub tenant: TenantId,
    /// The execution UUID; zero where there is none.
    pub execution: [u8; 16],
    /// The tenancy.
    pub tenancy: u64,
    /// The node's roster sequence at the change.
    pub roster_seq: u64,
    /// The lifecycle state's number.
    pub state: u8,
    /// The expiry bucket in Unix seconds; 0 for none.
    pub expiry_bucket: i64,
    /// The birth node's tag, always stated.
    pub birth_tag: NodeTag,
}

/// The first 8 bytes of SHA-256 over a tenant ID's text.
pub fn tenant_tag(tenant: &TenantId) -> [u8; 8] {
    let digest = Sha256::digest(tenant.as_str().as_bytes());
    let mut out = [0u8; 8];
    out.copy_from_slice(&digest[..8]);
    out
}

impl CanonicalRosterEntry {
    /// The 73 canonical bytes.
    pub fn bytes(&self) -> [u8; ROSTER_ENTRY_LEN] {
        let mut out = [0u8; ROSTER_ENTRY_LEN];
        out[0..16].copy_from_slice(&self.sandbox_key.to_be_bytes());
        out[16..24].copy_from_slice(&tenant_tag(&self.tenant));
        out[24..40].copy_from_slice(&self.execution);
        out[40..48].copy_from_slice(&self.tenancy.to_le_bytes());
        out[48..56].copy_from_slice(&self.roster_seq.to_le_bytes());
        out[56] = self.state;
        out[57..65].copy_from_slice(&self.expiry_bucket.to_le_bytes());
        out[65..73].copy_from_slice(self.birth_tag.as_ascii());
        out
    }

    /// The entry's hash.
    pub fn hash(&self) -> u128 {
        let digest = Sha256::digest(self.bytes());
        let mut first = [0u8; 16];
        first.copy_from_slice(&digest[..16]);
        u128::from_le_bytes(first)
    }
}

/// A roster's set digest: the count of its entries and the sum of their hashes modulo 2^128.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct SetDigest {
    /// Entries in the set.
    pub count: u64,
    /// The sum of their hashes.
    pub sum: u128,
}

impl SetDigest {
    /// Folds in an entry's hash.
    pub fn insert(&mut self, hash: u128) {
        self.count = self.count.wrapping_add(1);
        self.sum = self.sum.wrapping_add(hash);
    }

    /// Folds out an entry's hash.
    pub fn remove(&mut self, hash: u128) {
        self.count = self.count.wrapping_sub(1);
        self.sum = self.sum.wrapping_sub(hash);
    }

    /// Replaces one entry's hash with another.
    pub fn replace(&mut self, old: u128, new: u128) {
        self.sum = self.sum.wrapping_sub(old).wrapping_add(new);
    }

    /// The 16 bytes the wire carries: the sum, little-endian.
    pub fn sum_bytes(&self) -> [u8; 16] {
        self.sum.to_le_bytes()
    }
}

#[cfg(test)]
#[path = "digest.test.rs"]
mod tests;
