//! Peer discovery's hints: for each digest a node reads without a hint, the peers whose provider
//! inventory, as this replica's facts last saw it, holds it.
//!
//! A provider is hinted for an interest when its statement is still valid, it does not drain, it
//! admitted reads and had buffer room when sampled, it is not the caller, and it is an admitted
//! node with a peer endpoint. A plain interest is matched in the manifests, a publication root's
//! in the roots, a canonical blob document's in the documents. At most 8 are answered per
//! interest, rotated across the providers that qualify so equal providers share the readers; each
//! hint expires with its statement, at most 125 s ahead.

use std::sync::Arc;

use agentrun_cp_placement::view::RangeInventory;
use agentrun_internal_api::models as internal;
use agentrun_scheduling::NodeKey;

use crate::nodes::NodeEntry;

/// The most hints one interest is answered.
pub const MAX_HINTS: usize = 8;

/// The furthest ahead a hint expires.
pub const MAX_HINT_AHEAD_SECS: i64 = 125;

/// The node key of `entry`.
pub fn key_of(entry: &NodeEntry) -> NodeKey {
    NodeKey::new(
        entry.node_id.clone(),
        agentrun_identity::InstanceId::from_uuid(agentrun_identity::Uuid::from_bytes(
            *entry.instance.as_bytes(),
        )),
    )
}

/// The hints of `interests` for `caller`, over the inventories `inventories` of the admitted
/// nodes `nodes`, at `now_ms`; `turn` rotates equal providers.
pub fn hints(
    interests: &[internal::RangeDiscoveryInterest],
    inventories: &[Arc<RangeInventory>],
    nodes: &[NodeEntry],
    caller: &NodeKey,
    now_ms: i64,
    turn: usize,
) -> Vec<internal::RangeDiscoveryCoverage> {
    let providers: Vec<(&RangeInventory, &NodeEntry)> = inventories
        .iter()
        .filter(|inventory| {
            inventory.key != *caller
                && !inventory.draining
                && inventory.read_permits > 0
                && inventory.buffer_bytes > 0
                && inventory.valid_until_ms > now_ms
        })
        .filter_map(|inventory| {
            let inventory = inventory.as_ref();
            let entry = nodes
                .iter()
                .find(|entry| entry.peer.is_some() && key_of(entry) == inventory.key)?;
            Some((inventory, entry))
        })
        .collect();
    interests
        .iter()
        .map(|interest| {
            let digest = hex32(&interest.manifest_digest);
            let holding: Vec<&(&RangeInventory, &NodeEntry)> = providers
                .iter()
                .filter(|(inventory, _)| {
                    digest.is_some_and(|digest| {
                        let list = if interest.blob_document {
                            &inventory.documents
                        } else if interest.publication_root {
                            &inventory.roots
                        } else {
                            &inventory.manifests
                        };
                        // A provider whose root binds the interest's artifact to another
                        // manifest holds another publication of it.
                        let bound_elsewhere = !interest.blob_document
                            && !interest.publication_root
                            && interest.artifact_id.as_ref().is_some_and(|artifact| {
                                inventory
                                    .bindings
                                    .get(artifact)
                                    .is_some_and(|bound| *bound != digest)
                            });
                        list.contains(&digest) && !bound_elsewhere
                    })
                })
                .collect();
            let start = if holding.is_empty() {
                0
            } else {
                turn % holding.len()
            };
            let chosen = holding
                .iter()
                .cycle()
                .skip(start)
                .take(holding.len().min(MAX_HINTS));
            internal::RangeDiscoveryCoverage {
                publication_root: interest.publication_root,
                blob_document: interest.blob_document,
                manifest_digest: interest.manifest_digest.clone(),
                partial: true,
                providers: chosen
                    .filter_map(|(inventory, entry)| {
                        let peer = entry.peer.as_ref()?;
                        let expires_ms = inventory
                            .valid_until_ms
                            .min(now_ms.saturating_add(MAX_HINT_AHEAD_SECS * 1000));
                        Some(internal::RangeProviderHint {
                            identity: internal::ArtifactProviderIdentity {
                                node_instance_key: format!("{}/{}", entry.node_id, entry.instance),
                                endpoint_id: peer.endpoint_id.clone(),
                            },
                            direct_addresses: peer.direct_addresses.clone(),
                            generation: inventory.generation.max(1).to_string(),
                            sequence: inventory.sequence.max(1).to_string(),
                            available_read_permits: u64::from(inventory.read_permits),
                            available_buffer_bytes: inventory.buffer_bytes,
                            expires_at_unix_seconds: u64::try_from(expires_ms / 1000).unwrap_or(0),
                        })
                    })
                    .collect(),
            }
        })
        .collect()
}

/// The 32 bytes of a 64-digit hex digest.
fn hex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
#[path = "discovery.test.rs"]
mod tests;
