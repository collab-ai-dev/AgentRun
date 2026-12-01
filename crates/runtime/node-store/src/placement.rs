//! Which shard holds a sandbox.
//!
//! The choice is FNV-1a 64 over the sandbox ID's text, modulo the shard count: the same in every
//! process of the host, because the shards outlive the process that chose them.

use agentrun_identity::SandboxId;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// FNV-1a 64 of `bytes`.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV_OFFSET, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
    })
}

/// The shard of `sandbox` among `shards` (at least 1).
pub fn shard_of(sandbox: &SandboxId, shards: usize) -> usize {
    shard_of_text(&sandbox.to_string(), shards)
}

/// The shard of a sandbox ID's text among `shards` (at least 1).
pub fn shard_of_text(sandbox_text: &str, shards: usize) -> usize {
    let shards = shards.max(1) as u64;
    // The remainder is below the shard count, which is a usize.
    (fnv1a_64(sandbox_text.as_bytes()) % shards) as usize
}

#[cfg(test)]
#[path = "placement.test.rs"]
mod tests;
