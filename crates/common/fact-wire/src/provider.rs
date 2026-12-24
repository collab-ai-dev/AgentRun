//! What a node's remote process says it serves to its peers, checked, and when a reader may
//! still go by it.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::error::{Result, malformed};
use crate::limits;
use crate::node::v1 as facts;

/// How far ahead of a reader's clock a statement may have been sampled. Past it the two clocks
/// disagree, and the end of the statement says nothing.
pub const MAX_AHEAD_MS: i64 = 5_000;

/// Whether a statement sampled at `sampled_at_ms` and valid for `valid_for_secs` holds at
/// `now_ms`: for the node that makes it, and for every reader.
pub fn fresh(sampled_at_ms: i64, valid_for_secs: u32, now_ms: i64) -> bool {
    sampled_at_ms <= now_ms.saturating_add(MAX_AHEAD_MS)
        && now_ms < until(sampled_at_ms, valid_for_secs)
}

fn until(sampled_at_ms: i64, valid_for_secs: u32) -> i64 {
    sampled_at_ms.saturating_add(i64::from(valid_for_secs) * 1_000)
}

/// The objects a node serves, by digest, in order, each once.
pub type Digests = Arc<[[u8; 32]]>;

/// A node's provider inventory as it last stated it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeProvider {
    /// The manifests it holds any object of complete.
    pub manifests: Digests,
    /// The publication roots it holds.
    pub roots: Digests,
    /// The canonical blob documents it holds.
    pub documents: Digests,
    /// The manifest each root it holds binds its artifact to, by artifact.
    pub bindings: BTreeMap<String, [u8; 32]>,
    /// The peer reads it admitted when sampled.
    pub read_permits: u32,
    /// The buffer bytes those reads might take.
    pub buffer_bytes: u64,
    /// It drains: it is named to no reader.
    pub draining: bool,
    /// Its remote process's incarnation.
    pub generation: u64,
    /// The statement's number in that incarnation.
    pub sequence: u64,
    /// When it was sampled, by the node's clock.
    pub sampled_at_ms: i64,
    /// How long it holds from then, at most [`limits::PROVIDER_VALID_SECS`].
    pub valid_for_secs: u32,
}

fn digests(what: &'static str, list: &[Vec<u8>]) -> Result<Digests> {
    limits::within(what, list.len(), limits::PROVIDER_DIGESTS)?;
    let mut out = Vec::with_capacity(list.len());
    for digest in list {
        let Ok(digest) = <[u8; 32]>::try_from(digest.as_slice()) else {
            return malformed(what, "a digest that is not 32 bytes");
        };
        out.push(digest);
    }
    out.sort_unstable();
    if out.windows(2).any(|pair| pair[0] == pair[1]) {
        return malformed(what, "a digest named twice");
    }
    Ok(out.into())
}

/// The 32 bytes of a digest in 64 lowercase hex digits.
fn hex32(text: &str) -> Option<[u8; 32]> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let text: &[u8; 64] = text.as_bytes().try_into().ok()?;
    let mut out = [0; 32];
    for (byte, pair) in out.iter_mut().zip(text.chunks_exact(2)) {
        *byte = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(out)
}

impl RangeProvider {
    /// Decodes a statement. The endpoint and its addresses are bounded and not kept: readers dial
    /// a node by what the registry holds of it.
    pub fn decode(wire: &facts::RangeProviderInventory) -> Result<Self> {
        limits::names(
            "provider endpoint",
            std::iter::once(wire.endpoint_id.as_str()),
            1,
        )?;
        limits::names(
            "provider addresses",
            wire.direct_addresses.iter().map(String::as_str),
            limits::PROVIDER_ADDRESSES,
        )?;
        if !(1..=limits::PROVIDER_VALID_SECS).contains(&wire.valid_for_secs) {
            return malformed("provider validity", "not from 1 to 120 seconds");
        }
        if wire.generation == 0 || wire.sequence == 0 {
            return malformed("provider inventory", "a generation or a sequence of zero");
        }
        limits::within(
            "provider bindings",
            wire.artifact_bindings.len(),
            limits::PROVIDER_DIGESTS,
        )?;
        let mut bindings = BTreeMap::new();
        for (artifact, manifest) in &wire.artifact_bindings {
            let Some(manifest) = hex32(manifest) else {
                return malformed("provider bindings", "a manifest that is no digest");
            };
            if artifact.is_empty() || artifact.len() > limits::NAME_BYTES {
                return malformed("provider bindings", "an artifact that is no name");
            }
            bindings.insert(artifact.clone(), manifest);
        }
        Ok(RangeProvider {
            manifests: digests("provider manifests", &wire.manifest_digests)?,
            roots: digests("provider roots", &wire.root_manifests)?,
            documents: digests("provider documents", &wire.document_digests)?,
            bindings,
            read_permits: wire.available_read_permits,
            buffer_bytes: wire.available_buffer_bytes,
            draining: wire.draining,
            generation: wire.generation,
            sequence: wire.sequence,
            sampled_at_ms: wire.sampled_at_ms,
            valid_for_secs: wire.valid_for_secs,
        })
    }

    /// Whether a reader whose clock says `now_ms` may go by it.
    pub fn is_fresh(&self, now_ms: i64) -> bool {
        fresh(self.sampled_at_ms, self.valid_for_secs, now_ms)
    }

    /// When it stops holding, in Unix milliseconds.
    pub fn valid_until_ms(&self) -> i64 {
        until(self.sampled_at_ms, self.valid_for_secs)
    }
}

#[cfg(test)]
#[path = "provider.test.rs"]
mod tests;
