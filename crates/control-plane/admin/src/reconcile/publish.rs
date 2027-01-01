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
//! A registration that is repeated answers the version that the first one made, so a pass that
//! registered and lost its answer goes on with that version. What the node published is checked
//! before it is registered: a version never changes, and one that no node can read would be the
//! newest of its name until somebody publishes again. A node that restarts forgets
//! a publication in flight: its disposition is gone, and the pass asks again, which starts from a
//! fresh cut. The worker does not retry a failed publication: the operation fails with the code
//! and retryability of the error that ended it.

use std::collections::{BTreeSet, HashMap};

use agentrun_artifact_format::{CHAIN_BLOB, Manifest};
use agentrun_internal_api::models::{
    ArtifactProgress, ArtifactProgressState, Disposition, InternalError, InternalErrorCode,
    InternalOperationView, NodeClass, NodeOperationDisposition, NodeOperationPhase,
    NodeTemplatePublished, OperationPhase, OperationStatus, StartupSnapshotOf,
    StoreTemplateRegistration, TemplatePublishPlan, TemplateStartup, TemplateStartupProducer,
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
use serde_json::Value;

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

/// Checks that what a node published is one version: every manifest parses, the root's is the one
/// that the node names and lies over a layer, there is a copy of exactly the objects that the
/// manifests name, and the version is found by the root's own document.
fn check_published(published: &NodeTemplatePublished) -> std::result::Result<(), String> {
    let manifest = |fields: &HashMap<String, Value>, which: &str| {
        let value = Value::Object(fields.clone().into_iter().collect());
        Manifest::from_json(&value).map_err(|error| format!("{which} is no manifest: {error}"))
    };
    let root = manifest(&published.manifest, "the root's")?;
    let digest = root.digest().to_string();
    if digest != published.manifest_digest {
        let stated = &published.manifest_digest;
        return Err(format!("the root's manifest is {digest}, not {stated}"));
    }
    if published.lower_manifests.is_empty() {
        // Its writable disk alone boots nothing.
        return Err("the root lies over no layer".to_owned());
    }
    let mut named: BTreeSet<String> = BTreeSet::new();
    let mut names = |of: &Manifest| named.extend(of.blobs.iter().map(|b| b.digest.to_string()));
    names(root.document());
    for (lower, n) in published.lower_manifests.iter().zip(1..) {
        names(manifest(lower, &format!("layer {n}'s"))?.document());
    }
    let copied: BTreeSet<&str> = published.copies.iter().map(|c| c.name.as_str()).collect();
    if let Some(missing) = named.iter().find(|name| !copied.contains(name.as_str())) {
        return Err(format!("no copy of {missing} is named"));
    }
    if let Some(stray) = copied.iter().find(|name| !named.contains(**name)) {
        return Err(format!(
            "a copy of {stray} is named, which no manifest names"
        ));
    }
    let is_chain = |name: &str| {
        let mut blobs = root.document().blobs.iter();
        blobs.any(|blob| blob.name == CHAIN_BLOB && blob.digest.to_string() == name)
    };
    let chain = published.copies.iter().find(|copy| is_chain(&copy.name));
    let key = chain.map(|copy| format!("/objects/{}.{}", copy.name, copy.copy));
    if key.is_none_or(|key| !published.durable_location.ends_with(&key)) {
        let found_at = &published.durable_location;
        return Err(format!(
            "{found_at} is no copy of the root's disk chain document"
        ));
    }
    Ok(())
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
        scratch_disks: plan.request.source.scratch_disks.clone(),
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
        sealed_at: None,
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
        // Another incarnation of the node has neither the guest nor its cut: the caller asks again.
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
                let (request, sandbox) = (&publish.request, &publish.request.sandbox_id);
                match ctx.nodes.publish_template(&target, sandbox, request).await {
                    Ok(_) => {}
                    // The node publishes no template, or not this one: asked again it answers the
                    // same, and the caller is to hear it.
                    Err(e) if e.is_final() => {
                        let error = told(&e, "the node refused the publication");
                        return end(ctx, lease, &view, error).await;
                    }
                    Err(e) => return Err(call("publish a template")(e)),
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
            Publication::Running => return Ok(Outcome::Waiting),
            Publication::Failed(error) => {
                return end(ctx, lease, &view, error).await;
            }
            Publication::Applied(published) => {
                let Some(sealed) = published.startup.as_ref() else {
                    return Ok(Outcome::Waiting);
                };
                if published.source_disk_swept == Some(false) {
                    tracing::warn!(
                        %operation,
                        template = publish.name,
                        "the guest did not discard every block it freed before its capture: whoever creates from the version may read deleted files on its disk"
                    );
                }
                lease.check()?;
                if let Some(error) = publication::seal(ctx, &checkpoint, sealed).await? {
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
                    sealed_at: None,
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
            if let Err(reason) = check_published(&published) {
                // The node keeps this outcome, so another look finds the same.
                let error = untold_error(
                    InternalErrorCode::PublicationFailed,
                    format!("the node published no whole version: {reason}"),
                    false,
                );
                return end(ctx, lease, &view, error).await;
            }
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
                    let error = told(&e, "the version's registration was refused");
                    return end(ctx, lease, &view, error).await;
                }
                Err(e) => return Err(call("register a template")(e)),
            };
            if version.artifact_id != publish.artifact_id {
                let error = untold_error(
                    InternalErrorCode::LifecycleConflict,
                    format!(
                        "the registration answered version {} of the artifact {}, not one of {}",
                        version.version, version.artifact_id, publish.artifact_id
                    ),
                    false,
                );
                return end(ctx, lease, &view, error).await;
            }
            tracing::info!(
                operation_id = %view.operation_id,
                template = %format!("{}/{}@{}", version.owner, version.name, version.version),
                "a template publication registered its version"
            );
            milestone(&ctx.store, lease, &view, |u| {
                u.status = OperationStatus::Completed;
                u.phase = OperationPhase::Finalizing;
                u.result = Some(version_result(&version, &checkpoint));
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
#[path = "publish.test.rs"]
mod tests;
