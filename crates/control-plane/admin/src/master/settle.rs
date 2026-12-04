//! The pending-resume settler: an anchor whose archived resume nobody finished. It reads pending
//! anchors 256 at a time, skips an attempt younger than 10 s, asks each target's restore status
//! 16 at a time, and acts on the answer:
//!
//! | The target says | The settler |
//! |---|---|
//! | `running` | Confirms |
//! | `restoring` | Waits |
//! | `failed` | Reverts |
//! | `unknown`, lease passed | Fences the target and acts on the fence's answer |
//! | `unknown`, lease not passed | Waits |
//! | Withdrawn by the registry, or unreachable by this round's probe | Passes over: reverts |
//! | No answer | Asks again next round |
//!
//! Confirm and revert are exact compare-and-sets on owner, tenancy and operation.

use agentrun_internal_api::models::{
    ActiveAnchor, AnchorCommand, ConfirmAnchorCommand, NodeRestoreAttempt, NodeRestoreFence,
    NodeRestoreFenceOutcome, NodeRestoreState, RevertAnchorCommand, SandboxAnchor,
    confirm_anchor_command, revert_anchor_command,
};

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::NodeIdentity;
use crate::join::join_chunked;
use crate::master::{RoundFacts, STEP_CONCURRENCY, call};
use crate::nodes::NodeApi;
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Pending anchors one page reads.
pub const PAGE: u32 = 256;

/// Pages one round reads at most.
pub const PAGES: usize = 16;

/// How young an attempt the settler leaves to its own resume.
pub const MIN_AGE_MS: i64 = 10_000;

/// What the settler does with one pending anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Confirm,
    Revert,
    Wait,
    /// Fence the target, then act on its answer.
    Fence,
}

/// The action a restore status asks for at `now_ms`.
pub fn on_status(state: NodeRestoreState, lease_until_ms: i64, now_ms: i64) -> Action {
    match state {
        NodeRestoreState::Running => Action::Confirm,
        NodeRestoreState::Restoring => Action::Wait,
        NodeRestoreState::Failed => Action::Revert,
        NodeRestoreState::Unknown if now_ms > lease_until_ms => Action::Fence,
        NodeRestoreState::Unknown => Action::Wait,
    }
}

/// The action a fence's answer asks for.
pub fn on_fence(outcome: NodeRestoreFenceOutcome) -> Action {
    match outcome {
        NodeRestoreFenceOutcome::Running => Action::Confirm,
        NodeRestoreFenceOutcome::Restoring => Action::Wait,
        NodeRestoreFenceOutcome::Failed | NodeRestoreFenceOutcome::Fenced => Action::Revert,
    }
}

fn confirm(a: &ActiveAnchor, operation_id: agentrun_identity::Uuid) -> AnchorCommand {
    AnchorCommand::ConfirmAnchorCommand(ConfirmAnchorCommand {
        command: confirm_anchor_command::Command::Confirm,
        owner: a.owner.clone(),
        tenancy: a.tenancy.clone(),
        operation_id,
    })
}

fn revert(a: &ActiveAnchor, operation_id: agentrun_identity::Uuid) -> AnchorCommand {
    AnchorCommand::RevertAnchorCommand(RevertAnchorCommand {
        command: revert_anchor_command::Command::Revert,
        owner: a.owner.clone(),
        tenancy: a.tenancy.clone(),
        operation_id,
    })
}

async fn settle_one<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    facts: &RoundFacts,
    anchor: &ActiveAnchor,
) -> Option<Action> {
    let pending = anchor.pending.as_ref()?;
    let now = ctx.now_ms();
    if now.saturating_sub(pending.assigned_at) < MIN_AGE_MS {
        return None;
    }
    let node = NodeIdentity {
        node_id: anchor.owner.node_id.clone(),
        instance_uid: anchor.owner.instance_uid,
    };
    let action = if registry.withdrawn(&anchor.owner) || facts.unreachable.contains(&node) {
        Action::Revert
    } else {
        let target = registry.target(&anchor.owner)?;
        let attempt = NodeRestoreAttempt {
            tenancy: anchor.tenancy.clone(),
            operation_id: pending.operation_id,
        };
        let status = ctx
            .nodes
            .restore_status(&target, &anchor.sandbox_id, &attempt)
            .await
            .ok()?;
        match on_status(status.state, pending.lease_until, now) {
            Action::Fence => {
                let fence = NodeRestoreFence {
                    tenancy: anchor.tenancy.clone(),
                    operation_id: pending.operation_id,
                    lease_until: pending.lease_until,
                };
                let answer = ctx
                    .nodes
                    .fence_restore(&target, &anchor.sandbox_id, &fence)
                    .await
                    .ok()?;
                on_fence(answer.outcome)
            }
            other => other,
        }
    };
    let command = match action {
        Action::Confirm => confirm(anchor, pending.operation_id),
        Action::Revert => revert(anchor, pending.operation_id),
        Action::Wait | Action::Fence => return Some(Action::Wait),
    };
    match ctx.store.put_anchor(&anchor.sandbox_id, &command).await {
        Ok(_) => {
            ctx.metrics.settled_total.inc();
            Some(action)
        }
        Err(error) => {
            tracing::debug!(sandbox_id = %anchor.sandbox_id, error = %error, "a settle write was refused");
            None
        }
    }
}

/// One step; answers the anchors confirmed or reverted.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    facts: &RoundFacts,
    held: Held,
) -> Result<usize> {
    let mut after: Option<String> = None;
    let mut settled = 0;
    for _ in 0..PAGES {
        if !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let page = ctx
            .store
            .pending_anchors(after.as_deref(), PAGE)
            .await
            .map_err(call("read pending anchors"))?;
        let short = page.anchors.len() < PAGE as usize;
        let actives: Vec<ActiveAnchor> = page
            .anchors
            .into_iter()
            .filter_map(|a| match a {
                SandboxAnchor::ActiveAnchor(a) => Some(a),
                _ => None,
            })
            .collect();
        after = actives.last().map(|a| a.sandbox_id.clone()).or(after);
        let mut calls = Vec::with_capacity(actives.len());
        for a in &actives {
            calls.push(settle_one(ctx, registry, facts, a));
        }
        let results = join_chunked(calls, STEP_CONCURRENCY).await;
        settled += results
            .iter()
            .filter(|r| matches!(r, Some(Action::Confirm | Action::Revert)))
            .count();
        if short {
            break;
        }
    }
    Ok(settled)
}

#[cfg(test)]
#[path = "settle.test.rs"]
mod tests;
