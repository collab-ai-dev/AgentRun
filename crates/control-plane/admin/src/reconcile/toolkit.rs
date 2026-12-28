//! A toolkit build's pass: read the build's result from the node its plan names and settle the
//! toolkit `ready` or `failed`. A build still running, or a node that does not answer, waits for
//! the next pass, until a minute past the build's deadline.
//!
//! A node that keeps no result of the build (its first send failed, or never left its API
//! server) is sent the build again where the plan keeps the build's sealed source and this
//! worker holds the key that sealed it: the worker opens the source and sends the build as the
//! operation records it, which the node starts or answers as the build its operation started,
//! until the build's deadline, past which it fails. Without a sealed source it can open, only the
//! caller's retry sends the build, and a node that keeps no result 30 s past the operation's
//! start fails it. Where the plan's node is no longer admitted, the build is another's: each pass
//! finds the same one of the nodes that build toolkits, by the operation's ID, and a build that
//! two of them run makes the same bytes.

use std::time::Duration;

use agentrun_domain::{NodeCapability, turn_of};
use agentrun_error::{PUBLIC_DETAIL_MAX, bounded};
use agentrun_internal_api::models::{
    InternalError, InternalErrorCode, InternalOperationView, NodeToolkitBuild,
    NodeToolkitBuildState, ToolkitBuildPlan, ToolkitReadyRequest,
};

use crate::context::{Context, Ports};
use crate::error::{CallError, MalformedSnafu, Result};
use crate::metrics::{BuildOutcome, METRICS};
use crate::nodes::{NodeApi, NodeTarget};
use crate::reconcile::{Lease, Outcome, call, fail_with, untold_error};
use crate::registry::Registry;
use crate::store::StoreApi;

/// How long past the start a node may keep no result of a build the worker cannot send.
pub const NO_RESULT_GRACE_MS: i64 = 30_000;

/// How long past the build's deadline its node may still build, or answer nothing: a build that
/// ended just in time settles as it ended.
pub const OVERDUE_GRACE_MS: i64 = 60_000;

/// What the node's answer means for the build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The image is ready.
    Ready {
        digest: String,
        size_bytes: u64,
        origin_id: String,
        origin: String,
    },
    /// The build failed.
    Failed(String),
    /// Ask again next pass.
    Wait,
    /// The node keeps no result of a build the worker can send: send it again.
    Send,
}

/// Judges the node's answer at `now_ms` for an operation created at `created_at_ms`.
/// `ends_by` is the build's deadline, where its plan names one, and `resend_until` the same where
/// the worker can send the build again.
pub fn judge(
    answer: Option<std::result::Result<&NodeToolkitBuild, &CallError>>,
    created_at_ms: i64,
    now_ms: i64,
    ends_by: Option<i64>,
    resend_until: Option<i64>,
) -> Verdict {
    let unended = || {
        if ends_by.is_some_and(|at| now_ms.saturating_sub(at) > OVERDUE_GRACE_MS) {
            Verdict::Failed("the build did not end before its deadline".to_owned())
        } else {
            Verdict::Wait
        }
    };
    let past_grace = now_ms.saturating_sub(created_at_ms) > NO_RESULT_GRACE_MS;
    let lost = || {
        if past_grace {
            Verdict::Failed("the node keeps no result of the build".to_owned())
        } else {
            Verdict::Wait
        }
    };
    let no_result = || match resend_until {
        Some(deadline) if now_ms < deadline => Verdict::Send,
        Some(_) => Verdict::Failed("the build did not end before its deadline".to_owned()),
        None => lost(),
    };
    match answer {
        // The plan's node is no longer admitted, and no other builds toolkits.
        None => match ends_by {
            Some(_) if resend_until.is_some() => unended(),
            _ => lost(),
        },
        Some(Ok(build)) => match build.state {
            NodeToolkitBuildState::Building => unended(),
            NodeToolkitBuildState::Failed => Verdict::Failed(
                build
                    .error
                    .clone()
                    .unwrap_or_else(|| "the build failed".to_owned()),
            ),
            NodeToolkitBuildState::Ready => {
                let origin = build.origin_id.as_ref().zip(build.origin.as_ref());
                match (&build.digest, build.size_bytes, origin) {
                    (Some(digest), Some(size_bytes), Some((origin_id, origin))) => Verdict::Ready {
                        digest: digest.clone(),
                        size_bytes,
                        origin_id: origin_id.clone(),
                        origin: origin.clone(),
                    },
                    _ => Verdict::Failed(
                        "the node answered a ready build without its image".to_owned(),
                    ),
                }
            }
        },
        Some(Err(error)) if error.is(InternalErrorCode::NotFound) => no_result(),
        Some(Err(_)) => unended(),
    }
}

/// The deadline of the build the plan keeps.
fn deadline_of(view: &InternalOperationView) -> Option<i64> {
    let plan = view.coordinator_plan.as_ref()?.toolkit_build.as_ref()?;
    i64::try_from(plan.request.deadline_ms).ok()
}

/// The build a worker holding `ctx`'s keys can send again: the plan keeps it with a sealed
/// source under a key held.
fn resendable<'a, P: Ports>(
    ctx: &Context<P>,
    view: &'a InternalOperationView,
) -> Option<&'a ToolkitBuildPlan> {
    view.coordinator_plan
        .as_ref()
        .and_then(|plan| plan.toolkit_build.as_ref())
        .filter(|build| {
            build
                .sealed_source
                .as_ref()
                .is_some_and(|sealed| ctx.toolkit_seal.load().holds(&sealed.key_id))
        })
}

/// Opens the build's sealed source and sends the build again to `target`; judges the node's
/// answer. The opened source lives only in the request sent.
async fn send<P: Ports>(
    ctx: &Context<P>,
    lease: &Lease,
    target: &NodeTarget,
    kept: &ToolkitBuildPlan,
    created_at_ms: i64,
) -> Result<Verdict> {
    let Some(sealed) = &kept.sealed_source else {
        return Ok(Verdict::Wait);
    };
    let mut request = kept.request.clone();
    request.source = match ctx.toolkit_seal.load().open(&kept.request, sealed) {
        Ok(source) => source,
        Err(error) => {
            return Ok(Verdict::Failed(format!(
                "the build cannot be sent again: {error}"
            )));
        }
    };
    lease.check()?;
    tracing::info!(
        operation_id = %request.operation_id,
        node = %target.node_id,
        "a toolkit build the node keeps no result of is sent again"
    );
    Ok(match ctx.nodes.send_toolkit_build(target, &request).await {
        Ok(build) => judge(Some(Ok(&build)), created_at_ms, ctx.now_ms(), None, None),
        Err(error) if error.is_final() || error.is(InternalErrorCode::UnsupportedCombination) => {
            Verdict::Failed(error.to_string())
        }
        Err(_) => Verdict::Wait,
    })
}

/// The node that runs the build: the plan's while it is admitted, else the one whose turn it is.
fn builder(registry: &Registry, view: &InternalOperationView) -> Option<NodeTarget> {
    let planned = view.coordinator_plan.as_ref()?.target_node.as_ref()?;
    registry.target(planned).or_else(|| {
        let able = NodeCapability::ToolkitBuild.to_string();
        registry
            .records()
            .filter(|node| node.admitted && node.capabilities.contains(&able))
            .max_by_key(|node| {
                let name = &node.instance.node_id;
                (turn_of(view.operation_id.as_bytes(), name), name)
            })
            .map(NodeTarget::of)
    })
}

/// Counts a build that is settled as `outcome`.
fn settled(view: &InternalOperationView, now_ms: i64, outcome: BuildOutcome) {
    let took = u64::try_from(now_ms.saturating_sub(view.created_at)).unwrap_or(0);
    let series = METRICS.toolkit_build_seconds.with(outcome);
    series.observe_duration(Duration::from_millis(took));
}

/// Drives one toolkit build.
pub async fn pass<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    view: InternalOperationView,
) -> Result<Outcome> {
    let Some(stage) = view.artifact_stage.clone() else {
        return MalformedSnafu {
            what: "a toolkit build",
            reason: "the operation stages no artifact".to_owned(),
        }
        .fail();
    };
    let target = builder(registry, &view);
    let kept = resendable(ctx, &view);
    let answer = match &target {
        Some(target) => Some(ctx.nodes.toolkit_build(target, view.operation_id).await),
        None => None,
    };
    let ends_by = deadline_of(&view);
    let mut verdict = judge(
        answer.as_ref().map(|a| a.as_ref()),
        view.created_at,
        ctx.now_ms(),
        ends_by,
        kept.and(ends_by),
    );
    if verdict == Verdict::Send {
        verdict = match (kept, &target) {
            (Some(kept), Some(target)) => send(ctx, lease, target, kept, view.created_at).await?,
            _ => Verdict::Wait,
        };
    }
    lease.check()?;
    match verdict {
        // A node that answers nothing is asked less often than one that still builds.
        Verdict::Wait | Verdict::Send => Ok(match &answer {
            Some(Err(error)) if error.unknown() => Outcome::Unanswered,
            _ => Outcome::Waiting,
        }),
        Verdict::Ready {
            digest,
            size_bytes,
            origin_id,
            origin,
        } => {
            let request = ToolkitReadyRequest {
                operation_id: view.operation_id,
                holder: lease.holder().to_owned(),
                lease_fence: lease.fence(),
                digest,
                size_bytes,
                origin_id,
                origin,
            };
            ctx.store
                .toolkit_ready(&stage.artifact_id, &request)
                .await
                .map_err(call("settle a toolkit ready"))?;
            settled(&view, ctx.now_ms(), BuildOutcome::Ready);
            Ok(Outcome::Done)
        }
        Verdict::Failed(message) => {
            // The operation's end settles the toolkit as failed too.
            let code = InternalErrorCode::ArtifactUnavailable;
            let error = InternalError {
                public_detail: Some(bounded(&message, PUBLIC_DETAIL_MAX).to_owned()),
                ..untold_error(code, message, false)
            };
            fail_with(&ctx.store, lease, &view, error).await?;
            settled(&view, ctx.now_ms(), BuildOutcome::Failed);
            Ok(Outcome::Done)
        }
    }
}

#[cfg(test)]
#[path = "toolkit.test.rs"]
mod tests;
