//! A coordinator-driven publication: the API server staged the artifact with the operation; the
//! worker asks the node that holds it to publish it under the pass's fence, reads its status
//! until the node answers its manifest, chains, object digests and durable location, and then
//! readies the artifact on the store itself.

use agentrun_internal_api::models::{
    ArtifactReadyRequest, ArtifactSealRequest, InternalArtifactRecord, NodePublicationPhase,
    NodePublicationRequest, NodePublicationStatus, PeerHolder, SealedArtifactDescriptor,
};

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::nodes::{NodeApi, NodeTarget};
use crate::reconcile::{Lease, call};
use crate::store::StoreApi;

/// Where a publication stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Published {
    /// The artifact is ready on the store; the node that holds it serves as a peer.
    Ready(Box<InternalArtifactRecord>, Option<PeerHolder>),
    /// The publication failed or was cancelled.
    Failed(String),
    /// The node is still publishing; ask again next pass.
    Waiting(NodePublicationPhase),
}

/// What a status means, before any store call.
pub fn judge(
    status: &NodePublicationStatus,
) -> Option<std::result::Result<ArtifactReadyRequest, String>> {
    match status.phase {
        NodePublicationPhase::Published => {
            let (Some(manifest), Some(manifest_digest), Some(location)) = (
                status.manifest.clone(),
                status.manifest_digest.clone(),
                status.durable_location.clone(),
            ) else {
                return Some(Err(
                    "the node answered a publication without its manifest or location".to_owned(),
                ));
            };
            Some(Ok(ArtifactReadyRequest {
                operation_id: status.operation_id,
                manifest,
                manifest_digest,
                durable_locations: vec![location],
                memory_chain: status.memory_chain.clone(),
                rootfs_chain: status.rootfs_chain.clone(),
                object_digests: status.object_digests.clone(),
                copies: status.copies.clone(),
                vcpus: status.vcpus,
                mem_mib: status.mem_mib,
                disk_mib: status.disk_mib,
            }))
        }
        NodePublicationPhase::Failed | NodePublicationPhase::Cancelled => Some(Err(status
            .failure
            .as_ref()
            .map(|f| f.reason.clone())
            .unwrap_or_else(|| format!("the publication ended {:?}", status.phase)))),
        NodePublicationPhase::LocalCheckpointSealed
        | NodePublicationPhase::Encoding
        | NodePublicationPhase::Encoded
        | NodePublicationPhase::Uploading => None,
    }
}

/// The seal request of a sealed checkpoint's descriptor.
pub fn seal_request(sealed: &SealedArtifactDescriptor) -> ArtifactSealRequest {
    ArtifactSealRequest {
        operation_id: sealed.operation_id,
        compatibility_fingerprint: sealed.compatibility_fingerprint.clone(),
        cpu_template: sealed.cpu_template.clone(),
        restore_format: sealed.restore_format.clone(),
        agent_wire: sealed.agent_wire.clone(),
        memory_base: sealed.memory_base.clone(),
        boot_fingerprint: sealed.boot_fingerprint.clone(),
        origin: sealed.origin.clone(),
    }
}

/// Starts or joins the publication of `artifact_id` at `node` and, once published, readies the
/// artifact on the store.
pub async fn drive<P: Ports>(
    ctx: &Context<P>,
    lease: &Lease,
    node: &NodeTarget,
    artifact_id: &str,
) -> Result<Published> {
    lease.check()?;
    let request = NodePublicationRequest {
        operation_id: lease.operation_id(),
        fence: lease.fence(),
    };
    let status = ctx
        .nodes
        .start_publication(node, artifact_id, &request)
        .await
        .map_err(call("start a publication"))?;
    match judge(&status) {
        None => Ok(Published::Waiting(status.phase)),
        Some(Err(reason)) => Ok(Published::Failed(reason)),
        Some(Ok(ready)) => {
            lease.check()?;
            let record = ctx
                .store
                .ready_artifact(artifact_id, &ready)
                .await
                .map_err(call("ready an artifact"))?;
            Ok(Published::Ready(Box::new(record), status.holder.clone()))
        }
    }
}

#[cfg(test)]
#[path = "publication.test.rs"]
mod tests;
