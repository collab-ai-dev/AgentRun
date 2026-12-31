//! A startup checkpoint's pass (`template_prepare`): ask the node to build the checkpoint, then
//! seal, publish, ready and record it on the version, with its class, shape and guest network
//! shape. Each pass resumes from the operation's artifact progress:
//!
//! | Progress | The pass |
//! |---|---|
//! | none, `building` | Reads the build's disposition; with none, asks the node to build (idempotent by the operation); once sealed, seals the artifact and moves on |
//! | `sealed`, `publishing` | Drives the publication; once published, readies the artifact, records the startup checkpoint and completes |
//!
//! The worker does not retry a failed build: the operation fails with the code and retryability
//! of the error that ended it, and the caller asks again where it is retryable.

use agentrun_internal_api::models::{
    ArtifactProgress, ArtifactProgressState, Disposition, GuestNetworkShape, InternalError,
    InternalErrorCode, InternalOperationView, NodeClass, NodeOperationDisposition,
    NodeOperationPhase, NodeStart, NodeTemplatePrepareRequest, OperationPhase, OperationStatus,
    SealedArtifactDescriptor, StoreTemplateStartupRecord, TemplateStartup, TemplateStartupProducer,
};

use agentrun_cp_rules::operation::version_result;

use crate::context::{Context, Ports};
use crate::error::{MalformedSnafu, Result};
use crate::nodes::NodeApi;
use crate::reconcile::publication::{self, Published};
use crate::reconcile::{
    Lease, Outcome, call, fail_with, internal_error, milestone, told, untold_error,
};
use crate::registry::Registry;
use crate::store::StoreApi;

/// What a build's disposition says.
#[derive(Clone, Debug, PartialEq)]
pub enum Build {
    /// Still running.
    Running,
    /// Sealed: the checkpoint's descriptor.
    Sealed(Box<SealedArtifactDescriptor>),
    /// Failed with this error.
    Failed(InternalError),
}

/// Reads a build's disposition.
pub fn judge(d: &NodeOperationDisposition) -> Build {
    let sealed = d
        .fork_source_sealed
        .as_ref()
        .map(|s| s.artifact.clone())
        .or_else(|| d.pause_sealed.as_ref().map(|s| s.artifact.clone()));
    let failure = || {
        Build::Failed(d.error.clone().unwrap_or_else(|| {
            internal_error(
                InternalErrorCode::ArtifactUnavailable,
                "the startup build did not apply",
                true,
            )
        }))
    };
    if d.phase == NodeOperationPhase::Failed {
        return failure();
    }
    match d.disposition {
        Disposition::NotApplied | Disposition::Gone => failure(),
        Disposition::Applied => match sealed {
            Some(s) => Build::Sealed(Box::new(s)),
            None => Build::Failed(internal_error(
                InternalErrorCode::Internal,
                "the node answered an applied build without its checkpoint",
                false,
            )),
        },
        Disposition::Indeterminate => match (d.phase, sealed) {
            (NodeOperationPhase::Sealed | NodeOperationPhase::Applied, Some(s)) => {
                Build::Sealed(Box::new(s))
            }
            _ => Build::Running,
        },
    }
}

/// The startup checkpoint a build records on its version.
pub fn startup_record(
    tenant_id: &str,
    request: &NodeTemplatePrepareRequest,
    class: NodeClass,
    built_at_ms: i64,
) -> Option<StoreTemplateStartupRecord> {
    let NodeStart::NodeBootRegistered(boot) = &request.workload.start else {
        return None;
    };
    Some(StoreTemplateStartupRecord {
        owner: tenant_id.to_owned(),
        template: boot.registered.artifact_id.clone(),
        startup: TemplateStartup {
            artifact_id: request.artifact_id.clone(),
            vcpus: request.resources.vcpus,
            mem_mib: request.resources.mem_mib,
            network: GuestNetworkShape {
                egress_mode: request.workload.network.egress_mode,
                adapter_profile_version: request.workload.network.adapter_profile_version,
            },
            class,
            // The drive the guest booted: a version that names none boots the node's own.
            tools_drive_digest: boot.registered.tools.as_ref().map(|t| t.digest.clone()),
            built_at: built_at_ms,
            producer: TemplateStartupProducer::Start,
        },
    })
}

fn progress(state: ArtifactProgressState) -> ArtifactProgress {
    ArtifactProgress {
        state,
        manifest_digest: None,
        ready_revision: None,
        error: None,
        sealed_at: None,
    }
}

/// Drives one startup build.
pub async fn pass<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    view: InternalOperationView,
) -> Result<Outcome> {
    let plan = view.coordinator_plan.clone();
    let (Some(request), Some(node)) = (
        plan.as_ref()
            .and_then(|p| p.template_prepare_request.clone()),
        plan.as_ref().and_then(|p| p.target_node.clone()),
    ) else {
        return MalformedSnafu {
            what: "a startup build",
            reason: "the plan names no request or no node".to_owned(),
        }
        .fail();
    };
    let Some(target) = registry.target(&node) else {
        // A node restart forgets the build: the caller asks again.
        let error = internal_error(
            InternalErrorCode::ArtifactUnavailable,
            "the build's node is no longer admitted",
            true,
        );
        return end(ctx, lease, &view, error).await;
    };
    let state = view
        .artifact_progress
        .as_ref()
        .map_or(ArtifactProgressState::Building, |p| p.state);
    let mut view = view;
    if state == ArtifactProgressState::Building {
        let disposition = match ctx.nodes.disposition(&target, view.operation_id).await {
            Ok(d) => d,
            Err(e) if e.is(InternalErrorCode::NotFound) => {
                lease.check()?;
                match ctx.nodes.prepare_startup(&target, &request).await {
                    Ok(_) => {}
                    // The node is of another class than the one it was chosen for, or cannot boot
                    // the version: asked again it answers the same, and the caller is to hear it.
                    Err(e) if e.is_final() => {
                        let error = told(&e, "the node refused the build");
                        return end(ctx, lease, &view, error).await;
                    }
                    Err(e) => return Err(call("prepare a startup checkpoint")(e)),
                }
                if view.phase != OperationPhase::Checkpointing {
                    milestone(&ctx.store, lease, &view, |u| {
                        u.status = OperationStatus::Running;
                        u.phase = OperationPhase::Checkpointing;
                        u.artifact_progress = Some(progress(ArtifactProgressState::Building));
                    })
                    .await?;
                }
                return Ok(Outcome::Waiting);
            }
            Err(_) => return Ok(Outcome::Unanswered),
        };
        match judge(&disposition) {
            Build::Running => return Ok(Outcome::Waiting),
            Build::Failed(error) => {
                return end(ctx, lease, &view, error).await;
            }
            Build::Sealed(sealed) => {
                lease.check()?;
                if let Some(error) = publication::seal(ctx, &request.artifact_id, &sealed).await? {
                    return end(ctx, lease, &view, error).await;
                }
                view = milestone(&ctx.store, lease, &view, |u| {
                    u.status = OperationStatus::Running;
                    u.phase = OperationPhase::Distributing;
                    u.artifact_progress = Some(progress(ArtifactProgressState::Sealed));
                })
                .await?;
            }
        }
    }
    match publication::drive(ctx, lease, &target, &request.artifact_id).await? {
        Published::Waiting(_) => {
            let current = view.artifact_progress.as_ref().map(|p| p.state);
            if current != Some(ArtifactProgressState::Publishing) {
                milestone(&ctx.store, lease, &view, |u| {
                    u.artifact_progress = Some(progress(ArtifactProgressState::Publishing));
                })
                .await?;
            }
            Ok(Outcome::Waiting)
        }
        Published::Failed(reason) => {
            let error = untold_error(InternalErrorCode::PublicationFailed, reason.clone(), false);
            milestone(&ctx.store, lease, &view, |u| {
                u.status = OperationStatus::Failed;
                u.phase = OperationPhase::Finalizing;
                u.artifact_progress = Some(ArtifactProgress {
                    state: ArtifactProgressState::PublicationFailed,
                    manifest_digest: None,
                    ready_revision: None,
                    error: Some(reason),
                    sealed_at: None,
                });
                u.error = Some(error);
            })
            .await
            .map(|_| Outcome::Done)
        }
        Published::Ready(record, _) => {
            let class = request.class.clone().or_else(|| {
                Some(NodeClass {
                    restore_format: record.restore_format.clone()?,
                    cpu_template: record.cpu_template.clone()?,
                })
            });
            let Some(startup) = class
                .and_then(|class| startup_record(&view.tenant_id, &request, class, ctx.now_ms()))
            else {
                let error = internal_error(
                    InternalErrorCode::Internal,
                    "the build names no registered template or no node class",
                    false,
                );
                return end(ctx, lease, &view, error).await;
            };
            lease.check()?;
            let version = match ctx.store.record_startup(&startup).await {
                Ok(version) => version,
                // The version was deleted, or holds what this checkpoint does not fit: asked again
                // the store answers the same.
                Err(e) if e.is_final() => {
                    let error = told(&e, "the version did not take its startup checkpoint");
                    return end(ctx, lease, &view, error).await;
                }
                Err(e) => return Err(call("record a startup checkpoint")(e)),
            };
            milestone(&ctx.store, lease, &view, |u| {
                u.status = OperationStatus::Completed;
                u.phase = OperationPhase::Finalizing;
                u.result = Some(version_result(&version, &request.artifact_id));
                u.artifact_progress = Some(ArtifactProgress {
                    state: ArtifactProgressState::Ready,
                    manifest_digest: record.manifest_digest.clone(),
                    ready_revision: record.ready_revision,
                    error: None,
                    sealed_at: None,
                });
            })
            .await
            .map(|_| Outcome::Done)
        }
    }
}

/// Ends the operation as failed.
async fn end<P: Ports>(
    ctx: &Context<P>,
    lease: &Lease,
    view: &InternalOperationView,
    error: InternalError,
) -> Result<Outcome> {
    let ended = fail_with(&ctx.store, lease, view, error).await;
    ended.map(|_| Outcome::Done)
}

#[cfg(test)]
#[path = "prepare.test.rs"]
mod tests;
