//! The remote process's provider inventory as the facts state it: the record it writes under the
//! run directory, read again only when the file changed, stated with the node's peer endpoint
//! while it is valid. A node whose remote process serves no peer, or whose record is missing,
//! stale or unreadable, states none, so the cell hints it to no reader.

use std::path::PathBuf;
use std::time::SystemTime;

use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::{fresh, limits};
use agentrun_internal_api::models::NodePeerEndpoint;
use agentrun_node::subsystems::{
    INVENTORY_RECORD, MAX_INVENTORY_VALID_SECS, ProviderInventoryRecord,
};
use parking_lot::Mutex;

// What the remote process may write is what a reader of the facts takes.
const _: () = assert!(MAX_INVENTORY_VALID_SECS == limits::PROVIDER_VALID_SECS);

/// The provider inventory record of one run directory.
#[derive(Debug)]
pub struct ProviderInventorySource {
    path: PathBuf,
    cached: Mutex<(Option<SystemTime>, Option<ProviderInventoryRecord>)>,
}

impl ProviderInventorySource {
    /// The record under `run_dir`.
    pub fn under(run_dir: impl Into<PathBuf>) -> Self {
        ProviderInventorySource {
            path: run_dir.into().join(INVENTORY_RECORD),
            cached: Mutex::new((None, None)),
        }
    }

    /// The record now: read again where the file changed; none where it does not read.
    pub fn read(&self) -> Option<ProviderInventoryRecord> {
        let modified = std::fs::metadata(&self.path)
            .and_then(|meta| meta.modified())
            .ok()?;
        let mut cached = self.cached.lock();
        if cached.0 != Some(modified) {
            let record = std::fs::read(&self.path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
            *cached = (Some(modified), record);
        }
        cached.1.clone()
    }
}

/// The inventory the facts state of `record`, under `endpoint` and `node_instance`, at
/// `now_ms`: none once it is no longer valid.
pub fn stated(
    record: &ProviderInventoryRecord,
    endpoint: &NodePeerEndpoint,
    node_instance: String,
    now_ms: i64,
) -> Option<facts::RangeProviderInventory> {
    let valid_for = record.valid_for_secs.min(MAX_INVENTORY_VALID_SECS);
    if !fresh(record.sampled_at_ms, valid_for, now_ms)
        || valid_for == 0
        || record.generation == 0
        || record.sequence == 0
    {
        return None;
    }
    Some(facts::RangeProviderInventory {
        endpoint_id: endpoint.endpoint_id.clone(),
        node_instance,
        direct_addresses: endpoint
            .direct_addresses
            .iter()
            .take(limits::PROVIDER_ADDRESSES)
            .cloned()
            .collect(),
        generation: record.generation,
        sequence: record.sequence,
        manifest_digests: record
            .manifests
            .iter()
            .map(|digest| digest.as_bytes().to_vec())
            .collect(),
        truncated: record.truncated,
        available_read_permits: record.read_permits,
        available_buffer_bytes: record.buffer_bytes,
        draining: record.draining,
        sampled_at_ms: record.sampled_at_ms,
        valid_for_secs: valid_for,
        artifact_bindings: record
            .bindings
            .iter()
            .map(|(artifact, manifest)| {
                let hex: String = manifest
                    .as_bytes()
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                (artifact.to_string(), hex)
            })
            .collect(),
        root_manifests: record
            .roots
            .iter()
            .map(|digest| digest.as_bytes().to_vec())
            .collect(),
        document_digests: record
            .documents
            .iter()
            .map(|digest| digest.as_bytes().to_vec())
            .collect(),
    })
}

#[cfg(test)]
#[path = "provider.test.rs"]
mod tests;
