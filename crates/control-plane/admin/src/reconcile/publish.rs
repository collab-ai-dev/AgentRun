//! A template publication's pass (`template_publish`): ask the source's node to publish the
//! sandbox, then seal, publish and ready the version's startup checkpoint, and register the
//! version with it in one registration. Each pass resumes from the operation's artifact
//! progress, which follows the startup checkpoint:
//!
//! | Progress | The pass |
//! |---|---|
//! | none, `building` | Reads the publication's disposition; with none, asks the node to publish (one publication an operation); once applied, seals the checkpoint and moves on |
//! | `sealed`, `publishing` | Drives the checkpoint's publication; once published and ready, reads the publication's outcome again and registers the version with its startup checkpoint, then completes |
//!
//! The registration answers the version that already holds the same content, so a pass that
//! registered and lost its answer registers the same version again. A node that restarts forgets
//! a publication in flight: its disposition is gone, and the pass asks again, which starts from a
//! fresh cut. The worker does not retry a failed publication: the operation fails with the code
//! and retryability of the error that ended it.

use agentrun_internal_api::models::{
    ArtifactProgress, ArtifactProgressState, Disposition, InternalError, InternalErrorCode,
    InternalOperationView, NodeClass, NodeOperationDisposition, NodeOperationPhase,
    NodeTemplatePublished, OperationPhase, OperationStatus, StartupSnapshotOf,
    StoreTemplateRegistration, TemplatePublishPlan, TemplateStartup, TemplateStartupProducer,
};

use crate::context::{Context, Ports};
use crate::error::{MalformedSnafu, Result};
use crate::nodes::NodeApi;
use crate::reconcile::publication::{self, Published, seal_request};
use crate::reconcile::{Lease, Outcome, call, fail_with, internal_error, milestone, untold_error};
use crate::registry::Registry;
use crate::store::StoreApi;

/// What a publication's disposition says.
#[derive(Clone, Debug, PartialEq)]
pub enum Publication {
    /// Still running.
    Running,
    /// Applied: the version's images and its sealed startup checkpoint.
    Applied(Box<NodeTemplatePublished>),
    /// Failed with this error.
    Failed(agentrun_internal_api::models::InternalError),
}

/// Reads a publication's disposition.
pub fn judge(d: &NodeOperationDisposition) -> Publication {
    let failure = || {
        Publication::Failed(d.error.clone().unwrap_or_else(|| {
            internal_error(
                InternalErrorCode::PublicationFailed,
                "the template publication did not apply",
                false,
            )
        }))
    };
    if d.phase == NodeOperationPhase::Failed {
        return failure();
    }
    match d.disposition {
        Disposition::NotApplied | Disposition::Gone => failure(),
        Disposition::Applied => match &d.template_published {
            Some(published) if published.startup.is_some() => {
                Publication::Applied(Box::new(published.clone()))
            }
            _ => Publication::Failed(internal_error(
                InternalErrorCode::Internal,
                "the node answered an applied publication without its version or its startup checkpoint",
                false,
            )),
        },
        Disposition::Indeterminate => Publication::Running,
    }
}

/// The registration of the published version with its startup checkpoint: the plan's name,
/// audience and start, the node's images and copies, and the checkpoint's class.
pub fn registration(
    tenant_id: &str,
    plan: &TemplatePublishPlan,
    published: &NodeTemplatePublished,
    class: NodeClass,
    built_at_ms: i64,
) -> Option<StoreTemplateRegistration> {
    let startup = plan.startup.as_ref()?;
    let mut object_digests: Vec<String> = published.copies.iter().map(|c| c.name.clone()).collect();
    object_digests.sort();
    object_digests.dedup();
    Some(StoreTemplateRegistration {
        runtime: plan.request.source.runtime.clone(),
        artifact_id: plan.artifact_id.clone(),
        owner: tenant_id.to_owned(),
        name: plan.name.clone(),
        created_by: tenant_id.to_owned(),
        backend: plan.backend,
        manifest_digest: published.manifest_digest.clone(),
        origin: plan.request.origin.clone(),
        durable_location: published.durable_location.clone(),
        object_digests,
        copies: published.copies.clone(),
        lower_manifests: Some(published.lower_manifests.clone()),
        virtual_size: published.virtual_size,
        grants: (!plan.grants.is_empty()).then(|| plan.grants.clone()),
        start: plan.start.clone(),
        startup: Some(TemplateStartup {
            artifact_id: startup.snapshot_artifact_id.clone(),
            vcpus: startup.vcpus,
            mem_mib: startup.mem_mib,
            network: startup.network.clone(),
            class,
            tools_drive_digest: published.tools_drive_digest.clone(),
            built_at: built_at_ms,
            producer: match startup.snapshot_of {
                StartupSnapshotOf::Source => TemplateStartupProducer::Source,
                StartupSnapshotOf::Version => TemplateStartupProducer::Start,
            },
        }),
        // What the source version's creates bind, the new version's do.
        mount_slots: plan.request.source.mount_slots.clone(),
        verified: None,
        source_artifact_id: Some(plan.request.source.artifact_id.clone()),
        tools_release: plan
            .request
            .startup
            .as_ref()
            .and_then(|s| s.tools.as_ref())
            .map(|t| t.release.clone()),
    })
}

fn progress(state: ArtifactProgressState) -> ArtifactProgress {
    ArtifactProgress {
        state,
        manifest_digest: None,
        ready_revision: None,
        error: None,
    }
}

/// Drives one template publication as far as the worker can.
pub async fn pass<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    view: InternalOperationView,
) -> Result<Outcome> {
    let plan = view.coordinator_plan.as_ref();
    let (Some(publish), Some(source)) = (
        plan.and_then(|p| p.template_publish.clone()),
        plan.and_then(|p| p.source_node.clone()),
    ) else {
        return MalformedSnafu {
            what: "a template publication",
            reason: "the plan names no publication or no source node".to_owned(),
        }
        .fail();
    };
    let Some(startup) = publish.startup.clone() else {
        return MalformedSnafu {
            what: "a template publication",
            reason: "the plan names no startup checkpoint".to_owned(),
        }
        .fail();
    };
    let Some(target) = registry.target(&source) else {
        // A node restart forgets the publication: the caller asks again.
        let error = internal_error(
            InternalErrorCode::ArtifactUnavailable,
            "the publication's node is no longer admitted",
            true,
        );
        return end(ctx, lease, &view, error).await;
    };
    // The node knows the publication by the operation its request names, the operation's own.
    let operation = view.operation_id;
    let checkpoint = startup.snapshot_artifact_id.clone();
    let state = view
        .artifact_progress
        .as_ref()
        .map_or(ArtifactProgressState::Building, |p| p.state);
    let mut view = view;
    if state == ArtifactProgressState::Building {
        let disposition = match ctx.nodes.disposition(&target, operation).await {
            Ok(d) => d,
            Err(e) if e.is(InternalErrorCode::NotFound) => {
                lease.check()?;
                ctx.nodes
                    .publish_template(&target, &publish.request.sandbox_id, &publish.request)
                    .await
                    .map_err(call("publish a template"))?;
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
            Publication::Running => return Ok(Outcome::Waiting),
            Publication::Failed(error) => {
                return end(ctx, lease, &view, error).await;
            }
            Publication::Applied(published) => {
                let Some(sealed) = published.startup.as_ref() else {
                    return Ok(Outcome::Waiting);
                };
                lease.check()?;
                if let Some(error) =
                    publication::seal(ctx, &checkpoint, &seal_request(sealed)).await?
                {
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
    match publication::drive(ctx, lease, &target, &checkpoint).await? {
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
                });
                u.error = Some(error);
            })
            .await
            .map(|_| Outcome::Done)
        }
        Published::Ready(record, _) => {
            // The version's images, as the node's journal keeps the publication's outcome.
            let published = match ctx.nodes.disposition(&target, operation).await {
                Ok(d) => match judge(&d) {
                    Publication::Applied(published) => published,
                    Publication::Running => return Ok(Outcome::Waiting),
                    Publication::Failed(error) => {
                        return end(ctx, lease, &view, error).await;
                    }
                },
                Err(e) if e.is(InternalErrorCode::NotFound) => {
                    let error = internal_error(
                        InternalErrorCode::ArtifactUnavailable,
                        "the node no longer holds the publication's outcome",
                        true,
                    );
                    return end(ctx, lease, &view, error).await;
                }
                Err(_) => return Ok(Outcome::Unanswered),
            };
            let class = record.restore_format.clone().and_then(|restore_format| {
                Some(NodeClass {
                    restore_format,
                    cpu_template: record.cpu_template.clone()?,
                })
            });
            let Some(registration) = class.and_then(|class| {
                registration(&view.tenant_id, &publish, &published, class, ctx.now_ms())
            }) else {
                let error = internal_error(
                    InternalErrorCode::Internal,
                    "the startup checkpoint names no node class",
                    false,
                );
                return end(ctx, lease, &view, error).await;
            };
            lease.check()?;
            let version = match ctx.store.register_template(&registration).await {
                Ok(version) => version,
                Err(e) if e.is_final() => {
                    let error = e.body().cloned().unwrap_or_else(|| {
                        internal_error(
                            InternalErrorCode::Internal,
                            "the version's registration was refused",
                            false,
                        )
                    });
                    return end(ctx, lease, &view, error).await;
                }
                Err(e) => return Err(call("register a template")(e)),
            };
            tracing::info!(
                operation_id = %view.operation_id,
                template = %format!("{}/{}@{}", version.owner, version.name, version.version),
                "a template publication registered its version"
            );
            milestone(&ctx.store, lease, &view, |u| {
                u.status = OperationStatus::Completed;
                u.phase = OperationPhase::Finalizing;
                u.artifact_progress = Some(ArtifactProgress {
                    state: ArtifactProgressState::Ready,
                    manifest_digest: record.manifest_digest.clone(),
                    ready_revision: record.ready_revision,
                    error: None,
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
#[path = "publish.test.rs"]
mod tests;
