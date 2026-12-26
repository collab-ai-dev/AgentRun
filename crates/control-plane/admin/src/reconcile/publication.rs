//! A coordinator-driven publication: the API server staged the artifact with the operation; the
//! worker asks the node that holds it to publish it under the pass's fence, reads its status
//! until the node answers its manifest, chains, object digests and durable location, and then
//! readies the artifact on the store itself.

use agentrun_internal_api::models::{
    ArtifactReadyRequest, ArtifactSealRequest, ArtifactState, InternalArtifactRecord,
    InternalError, InternalErrorCode, NodePublicationPhase, NodePublicationRequest,
    NodePublicationStatus, PeerHolder, SealedArtifactDescriptor,
};

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::nodes::{NodeApi, NodeTarget};
use crate::reconcile::{Lease, call, told, untold_error};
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
            let (
                Some(manifest),
                Some(manifest_digest),
                Some(location),
                Some(copies),
                Some(object_count),
            ) = (
                status.manifest.clone(),
                status.manifest_digest.clone(),
                status.durable_location.clone(),
                status.copies.clone(),
                status.object_count,
            )
            else {
                return Some(Err(
                    "the node answered a publication without its manifest, location or copies"
                        .to_owned(),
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
                object_count,
                copies,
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
fn seal_request(sealed: &SealedArtifactDescriptor) -> ArtifactSealRequest {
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
/// artifact on the store. Where a collection took a copy the publication names, the node is told
/// at once which objects need a new one, and publishes the artifact again.
pub async fn drive<P: Ports>(
    ctx: &Context<P>,
    lease: &Lease,
    node: &NodeTarget,
    artifact_id: &str,
) -> Result<Published> {
    lease.check()?;
    let mut request = NodePublicationRequest {
        operation_id: lease.operation_id(),
        fence: lease.fence(),
        stale: None,
        ready: None,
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
            let answer = match ctx.store.ready_artifact(artifact_id, &ready).await {
                Ok(answer) => answer,
                // The same ready is refused again on every pass: the publication ends here
                // rather than asking forever.
                Err(e) if e.is_final() => {
                    // A node that gave the files of a ready artifact up names no copies of it.
                    match ctx.store.artifact(artifact_id).await {
                        Ok(held)
                            if held.state == ArtifactState::Ready
                                && held.operation_id == Some(ready.operation_id) =>
                        {
                            return Ok(Published::Ready(Box::new(held), status.holder));
                        }
                        Err(read) if !read.is_final() => {
                            return Err(call("read a refused artifact")(read));
                        }
                        _ => {}
                    }
                    let reason = e
                        .body()
                        .map_or_else(|| e.to_string(), |body| body.message.clone());
                    return Ok(Published::Failed(format!(
                        "the store refused the artifact's ready: {reason}"
                    )));
                }
                Err(e) => return Err(call("ready an artifact")(e)),
            };
            let Some(record) = answer.record else {
                lease.check()?;
                let stale = answer.stale.unwrap_or_default();
                tracing::info!(
                    artifact_id,
                    objects = stale.len(),
                    "a collection took copies a publication names; the node stores new ones"
                );
                request.stale = Some(stale);
                let again = ctx.nodes.start_publication(node, artifact_id, &request);
                let status = again.await.map_err(call("repeat a publication"))?;
                return Ok(match judge(&status) {
                    Some(Err(reason)) => Published::Failed(reason),
                    _ => Published::Waiting(status.phase),
                });
            };
            // The node ends its job. Where it does not hear this, it does so by itself, later.
            request.ready = Some(true);
            let told = ctx.nodes.start_publication(node, artifact_id, &request);
            if let Err(error) = told.await {
                tracing::debug!(
                    artifact_id,
                    ?error,
                    "a node was not told that an artifact it published is ready"
                );
            }
            Ok(Published::Ready(Box::new(record), status.holder.clone()))
        }
    }
}

/// Seals the staged artifact `artifact_id` as the checkpoint that the node answered: none once it
/// is sealed, or the final refusal, which ends what the seal is for. A descriptor of another
/// artifact is refused here: under this name it would be read as what it is not. A lifecycle conflict is read back: the
/// artifact sealed or ready under the request's operation is a seal whose answer was lost;
/// anything else is the conflict itself (a seal that names another operation than the one
/// that staged the artifact is refused again on every pass, and the artifact never readies).
pub async fn seal<P: Ports>(
    ctx: &Context<P>,
    artifact_id: &str,
    sealed: &SealedArtifactDescriptor,
) -> Result<Option<InternalError>> {
    if sealed.artifact_id != artifact_id {
        return Ok(Some(untold_error(
            InternalErrorCode::Internal,
            format!(
                "the node answered the checkpoint {}, not {artifact_id}",
                sealed.artifact_id
            ),
            false,
        )));
    }
    let request = &seal_request(sealed);
    let refused = match ctx.store.seal_artifact(artifact_id, request).await {
        Ok(_) => return Ok(None),
        Err(e) if e.is(InternalErrorCode::LifecycleConflict) => e,
        Err(e) if e.is_final() => {
            return Ok(Some(told(&e, "the store refused an artifact's seal")));
        }
        Err(e) => return Err(call("seal an artifact")(e)),
    };
    let record = ctx
        .store
        .artifact(artifact_id)
        .await
        .map_err(call("read a conflicting seal's artifact"))?;
    if matches!(record.state, ArtifactState::Sealed | ArtifactState::Ready)
        && record.operation_id == Some(request.operation_id)
    {
        return Ok(None);
    }
    tracing::warn!(
        artifact_id,
        state = ?record.state,
        error = ?refused.body(),
        "the store refused an artifact's seal"
    );
    Ok(Some(refused.body().cloned().unwrap_or_else(|| {
        untold_error(
            InternalErrorCode::LifecycleConflict,
            format!("artifact {artifact_id} was not sealed"),
            false,
        )
    })))
}

#[cfg(test)]
#[path = "publication.test.rs"]
mod tests;
