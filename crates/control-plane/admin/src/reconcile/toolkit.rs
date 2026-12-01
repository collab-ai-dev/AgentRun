//! A toolkit build's pass: read the build's result from the node its plan names and settle the
//! toolkit `ready` or `failed`. A node that keeps no result 30 s past the operation's start fails
//! it; a build still running, or a node that does not answer, waits for the next pass.

use agentrun_internal_api::models::{
    ArtifactProgress, ArtifactProgressState, InternalErrorCode, InternalOperationView,
    NodeToolkitBuild, NodeToolkitBuildState, OperationPhase, OperationStatus, ToolkitFailRequest,
    ToolkitReadyRequest,
};

use crate::context::{Context, Ports};
use crate::error::{CallError, MalformedSnafu, Result};
use crate::nodes::NodeApi;
use crate::reconcile::{Lease, call, fail_with, internal_error, milestone};
use crate::registry::Registry;
use crate::store::StoreApi;

/// How long past the start a node may keep no result of the build.
pub const NO_RESULT_GRACE_MS: i64 = 30_000;

/// What the node's answer means for the build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The image is ready.
    Ready {
        digest: String,
        size_bytes: u64,
        origin: String,
    },
    /// The build failed.
    Failed(String),
    /// Ask again next pass.
    Wait,
}

/// Judges the node's answer at `now_ms` for an operation created at `created_at_ms`.
pub fn judge(
    answer: Option<std::result::Result<&NodeToolkitBuild, &CallError>>,
    created_at_ms: i64,
    now_ms: i64,
) -> Verdict {
    let past_grace = now_ms.saturating_sub(created_at_ms) > NO_RESULT_GRACE_MS;
    let no_result = || {
        if past_grace {
            Verdict::Failed("the node keeps no result of the build".to_owned())
        } else {
            Verdict::Wait
        }
    };
    match answer {
        // The plan's node is no longer admitted: nothing will answer.
        None => no_result(),
        Some(Ok(build)) => match build.state {
            NodeToolkitBuildState::Building => Verdict::Wait,
            NodeToolkitBuildState::Failed => Verdict::Failed(
                build
                    .error
                    .clone()
                    .unwrap_or_else(|| "the build failed".to_owned()),
            ),
            NodeToolkitBuildState::Ready => {
                match (&build.digest, build.size_bytes, &build.origin) {
                    (Some(digest), Some(size_bytes), Some(origin)) => Verdict::Ready {
                        digest: digest.clone(),
                        size_bytes,
                        origin: origin.clone(),
                    },
                    _ => Verdict::Failed(
                        "the node answered a ready build without its image".to_owned(),
                    ),
                }
            }
        },
        Some(Err(error)) if error.is(InternalErrorCode::NotFound) => no_result(),
        Some(Err(_)) => Verdict::Wait,
    }
}

/// Drives one toolkit build.
pub async fn pass<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    view: InternalOperationView,
) -> Result<()> {
    let Some(stage) = view.artifact_stage.clone() else {
        return MalformedSnafu {
            what: "a toolkit build",
            reason: "the operation stages no artifact".to_owned(),
        }
        .fail();
    };
    let node = view
        .coordinator_plan
        .as_ref()
        .and_then(|p| p.target_node.clone());
    let target = node.as_ref().and_then(|n| registry.target(n));
    let answer = match &target {
        Some(target) => Some(ctx.nodes.toolkit_build(target, view.operation_id).await),
        None => None,
    };
    let verdict = judge(
        answer.as_ref().map(|a| a.as_ref()),
        view.created_at,
        ctx.now_ms(),
    );
    lease.check()?;
    match verdict {
        Verdict::Wait => Ok(()),
        Verdict::Ready {
            digest,
            size_bytes,
            origin,
        } => {
            let request = ToolkitReadyRequest {
                operation_id: view.operation_id,
                digest: digest.clone(),
                size_bytes,
                origin,
            };
            ctx.store
                .toolkit_ready(&stage.artifact_id, &request)
                .await
                .map_err(call("settle a toolkit ready"))?;
            milestone(&ctx.store, lease, &view, |u| {
                u.status = OperationStatus::Completed;
                u.phase = OperationPhase::Finalizing;
                u.artifact_progress = Some(ArtifactProgress {
                    state: ArtifactProgressState::Ready,
                    manifest_digest: Some(digest),
                    ready_revision: None,
                    error: None,
                });
            })
            .await
            .map(|_| ())
        }
        Verdict::Failed(message) => {
            let request = ToolkitFailRequest {
                operation_id: view.operation_id,
                error: message.clone(),
            };
            ctx.store
                .toolkit_fail(&stage.artifact_id, &request)
                .await
                .map_err(call("settle a toolkit failed"))?;
            let error = internal_error(InternalErrorCode::ArtifactUnavailable, message, false);
            fail_with(&ctx.store, lease, &view, error).await.map(|_| ())
        }
    }
}

#[cfg(test)]
#[path = "toolkit.test.rs"]
mod tests;
