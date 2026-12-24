//! What a restore reads its checkpoint from: an origin, or the nodes that hold its closure. A
//! sandbox handed from node to node is published nowhere, so until its next archive the nodes that
//! took part in the move are all that has it.

use agentrun_error::PublicCode;
use agentrun_identity::{NodeId, SandboxId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use http::Method;

use crate::convert;
use crate::error::{ApiError, Result};
use crate::metrics::Doubt;
use crate::nodes::{NodeClient, NodeEntry, NodeView};
use crate::owner::{Unresolved, unresolved};
use crate::registry::Incarnation;
use crate::service::ApiService;
use crate::store::encode;

/// The source of a restore of `record`: ready where an origin holds it, with the `peers` that hold
/// it too, else held by them (`peers`, or the ones the record names). None where nobody has it.
pub(crate) fn source_of(
    record: &internal::InternalArtifactRecord,
    peers: Option<&internal::PeerHeld>,
    view: &NodeView,
) -> Option<internal::AuthorizedArtifactDescriptor> {
    // A checkpoint its peers hold reads as sealed; with a durable location it restores as a ready
    // one does.
    let ready = if record.held.is_some() && !record.durable_locations.is_empty() {
        convert::ready_descriptor(&internal::InternalArtifactRecord {
            state: internal::ArtifactState::Ready,
            ..record.clone()
        })
    } else {
        convert::ready_descriptor(record)
    };
    Some(match ready {
        Some(mut ready) => {
            ready.holders = peers.map(|peers| dialled(peers, view));
            internal::AuthorizedArtifactDescriptor {
                kind: internal::AuthorizedArtifactKind::Ready,
                sealed: None,
                committed: None,
                ready: Some(ready),
                held: None,
            }
        }
        None => internal::AuthorizedArtifactDescriptor {
            kind: internal::AuthorizedArtifactKind::Held,
            sealed: None,
            committed: None,
            ready: None,
            held: Some(held_descriptor(
                record,
                peers.or(record.held.as_ref())?,
                view,
            )?),
        },
    })
}

/// The descriptor of a checkpoint only `peers` hold. None where the record lacks what a restore
/// checks.
fn held_descriptor(
    record: &internal::InternalArtifactRecord,
    peers: &internal::PeerHeld,
    view: &NodeView,
) -> Option<internal::HeldArtifactDescriptor> {
    Some(internal::HeldArtifactDescriptor {
        artifact_id: record.artifact_id.clone(),
        kind: record.kind,
        manifest_digest: record.manifest_digest.clone()?,
        tenant_id: record.tenant_id.clone(),
        compatibility_fingerprint: record.compatibility_fingerprint.clone()?,
        cpu_template: record.cpu_template.clone()?,
        restore_format: record.restore_format.clone()?,
        agent_wire: record.agent_wire.clone()?,
        memory_base: record.memory_base.clone(),
        boot_fingerprint: record.boot_fingerprint.clone()?,
        vcpus: record.vcpus?,
        mem_mib: record.mem_mib?,
        disk_mib: record.disk_mib?,
        root: peers.root.clone(),
        holders: dialled(peers, view),
        memory_chain: record.memory_chain.clone(),
        rootfs_chain: record.rootfs_chain.clone(),
    })
}

fn dialled(peers: &internal::PeerHeld, view: &NodeView) -> Vec<internal::PeerHolder> {
    let holders = peers.holders.iter();
    holders.map(|holder| peer_holder(view, holder)).collect()
}

/// A holder as a restore's target dials it: the peer endpoint its incarnation registered. A holder
/// that states none is named by its node, which no peer read reaches: the target then reads the
/// closure from another, or from the origin.
pub(crate) fn peer_holder(
    view: &NodeView,
    holder: &internal::NodeInstanceKey,
) -> internal::PeerHolder {
    let stated = NodeId::parse(&holder.node_id)
        .ok()
        .and_then(|node| view.get(&node).cloned())
        .filter(|entry| entry.instance == holder.instance_uid)
        .and_then(|entry| entry.peer.clone());
    match stated {
        Some(peer) => internal::PeerHolder {
            instance: holder.clone(),
            endpoint_id: peer.endpoint_id,
            direct_addresses: peer.direct_addresses,
        },
        None => internal::PeerHolder {
            instance: holder.clone(),
            endpoint_id: holder.node_id.clone(),
            direct_addresses: Vec::new(),
        },
    }
}

/// Those of `holders` that a restore can read from. A holder that started again has its files
/// still, under another incarnation. Where all are gone for good the archive is too; one that
/// this replica may only not call is worth a repeat.
pub(crate) async fn there(
    service: &ApiService,
    holders: Vec<internal::PeerHolder>,
) -> Result<Vec<internal::PeerHolder>> {
    let registry = service.owner().registry();
    let mut there = Vec::with_capacity(holders.len());
    let mut unsure = None;
    for holder in holders {
        match registry.incarnation(&holder.instance).await {
            Incarnation::Callable(_) => there.push(holder),
            Incarnation::Withdrawn => match registry.newest(&holder.instance.node_id) {
                Some(Incarnation::Callable(node)) => {
                    let view = service.nodes().view();
                    there.push(peer_holder(&view, &key_of(&node)));
                }
                Some(_) => unsure = Some(Doubt::NotAdmitted),
                None => {}
            },
            Incarnation::NotCallable => unsure = Some(Doubt::NotAdmitted),
            Incarnation::Unknown => unsure = Some(Doubt::OwnerNotInTable),
        }
    }
    match unsure {
        _ if !there.is_empty() => Ok(there),
        Some(doubt) => Err(unresolved(Unresolved::OwnerUnavailable(doubt))),
        None => Err(ApiError::refused(
            PublicCode::LifecycleConflict,
            "the sandbox's checkpoint is lost: the nodes that held it are gone",
        )),
    }
}

/// The incarnation `node`, as the wire names it.
pub(crate) fn key_of(node: &NodeEntry) -> internal::NodeInstanceKey {
    internal::NodeInstanceKey {
        node_id: node.node_id.to_string(),
        instance_uid: node.instance,
    }
}

/// Whether `node` is the incarnation that `holder` names.
pub(crate) fn is_holder(holder: &internal::NodeInstanceKey, node: &NodeEntry) -> bool {
    holder.node_id == node.node_id.as_str() && holder.instance_uid == node.instance
}

/// `source` as `node` is told of it: a node reads nothing from itself. A list of itself alone
/// stays as it is.
pub(crate) fn told(
    source: &internal::AuthorizedArtifactDescriptor,
    node: &NodeEntry,
) -> internal::AuthorizedArtifactDescriptor {
    let mut source = source.clone();
    if let Some(held) = &mut source.held {
        leave_out_itself(&mut held.holders, node);
    }
    source
}

fn leave_out_itself(holders: &mut Vec<internal::PeerHolder>, node: &NodeEntry) {
    let itself = |holder: &internal::PeerHolder| is_holder(&holder.instance, node);
    if !holders.iter().all(itself) {
        holders.retain(|holder| !itself(holder));
    }
}

/// Which restore a closure is held for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HeldFor<'a> {
    /// The migration or the attempt that needs it.
    pub operation: agentrun_identity::Uuid,
    pub sandbox: SandboxId,
    pub tenancy: &'a str,
    /// Until when, Unix milliseconds.
    pub until: i64,
}

/// Has `target` hold the closure that only its peers have, before it is asked to restore from it:
/// one that has it answers at once, another imports it from a holder within `patience`.
pub(crate) async fn hold(
    client: &NodeClient,
    target: &NodeEntry,
    held: &internal::HeldArtifactDescriptor,
    restore: HeldFor<'_>,
    patience: std::time::Duration,
) -> Result<()> {
    let path = InternalPath::new("/internal/v1/artifacts")
        .segment(&held.artifact_id)
        .verb("hold");
    let hold = internal::NodeArtifactHoldRequest {
        migration_id: restore.operation,
        sandbox_id: restore.sandbox.to_string(),
        tenancy: restore.tenancy.to_owned(),
        held: held.clone(),
        deadline_at: u64::try_from(restore.until).unwrap_or(0),
    };
    let body = Some(encode("closure hold", &hold)?);
    client
        .verb::<internal::NodeArtifactHoldResult>(target, Method::POST, &path, body, patience)
        .await?;
    Ok(())
}

#[cfg(test)]
#[path = "sources.test.rs"]
mod tests;
