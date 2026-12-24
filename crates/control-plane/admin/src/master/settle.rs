//! The pending-resume settler: an anchor whose archived resume nobody finished. It reads pending
//! anchors 256 at a time, skips an attempt younger than 10 s and one of a move, whose own driver
//! settles it, and asks each target how the restore stands, 16 at a time. What is known of the
//! target decides, by the rule that a resume uses too ([`agentrun_cp_rules::settle`]):
//!
//! | The evidence | The settler |
//! |---|---|
//! | Withdrawn by the registry | Passes over: reverts |
//! | A roster showed the run at the pending tenancy, past its start | Confirms |
//! | `running` | Confirms |
//! | `restoring` | Waits |
//! | `failed` | Reverts |
//! | `unknown` | Fences the target and acts on the fence's answer |
//! | Unreachable by this round's probe, or silent to this worker too | Passes over: reverts |
//! | The same, and callers were led to its run already | Waits: what the run did since is only there |
//! | One call without an answer | Asks again next round |
//!
//! Silence is a node's only while most of the cell speaks: where many nodes are silent at once it
//! is the worker that is cut off, and nobody is passed over. Confirm and revert are exact
//! compare-and-sets on owner, tenancy and operation.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_cp_derived::DeadlineView;
use agentrun_cp_rules::settle::{
    Attempt, Contact, Evidence, SettleAction, Unanswered, is_silent, settle,
};
use agentrun_internal_api::models::{
    ActiveAnchor, AnchorCommand, ConfirmAnchorCommand, NodeRestoreAttempt, NodeRestoreFence,
    PendingRestore, RevertAnchorCommand, SandboxAnchor, confirm_anchor_command,
    revert_anchor_command,
};

use crate::context::{Context, Ports};
use crate::error::{CallError, Result};
use crate::facts::{FactView, NodeIdentity, NodeView, RosterState};
use crate::join::join_chunked;
use crate::master::{RoundFacts, STEP_CONCURRENCY, call, handoffs, reap};
use crate::nodes::NodeApi;
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Pending anchors one page reads.
pub const PAGE: u32 = 256;

/// Pages one round reads at most.
pub const PAGES: usize = 16;

/// How young an attempt the settler leaves to its own resume. Whoever wrote it sent its restore
/// long before, so one that its target does not know by then never comes.
pub const MIN_AGE_MS: i64 = 10_000;

/// How long a target without a stream leaves every question unanswered before it is passed over.
pub const SILENT_AFTER_MS: i64 = 10_000;

/// The questions that each target left unanswered in a row, by this process.
#[derive(Debug, Default)]
pub struct SettleMemory {
    unanswered: BTreeMap<NodeIdentity, Missed>,
}

#[derive(Clone, Copy, Debug)]
struct Missed {
    count: u32,
    since_ms: i64,
}

impl SettleMemory {
    /// What `node` left unanswered, with the question it did not answer at `now_ms`.
    fn with_one_more(&self, node: &NodeIdentity, now_ms: i64) -> Missed {
        match self.unanswered.get(node) {
            Some(missed) => Missed {
                count: missed.count.saturating_add(1),
                ..*missed
            },
            None => Missed {
                count: 1,
                since_ms: now_ms,
            },
        }
    }

    /// Takes what a round heard: the nodes that it asked and that answered nothing.
    fn heard(&mut self, silent: &BTreeSet<NodeIdentity>, now_ms: i64) {
        let missed = silent
            .iter()
            .map(|node| (node.clone(), self.with_one_more(node, now_ms)));
        self.unanswered = missed.collect();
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

/// The restores the nodes' rosters show finished: each run's node, sandbox and tenancy.
///
/// A roster that shows the run at its pending tenancy past its start is proof whatever became of
/// the node since: such a restore is confirmed, never reverted, or a second copy starts from the
/// old checkpoint. How old the roster is does not matter for that; what it does not show proves
/// nothing.
#[derive(Debug, Default)]
struct Finished(BTreeSet<(NodeIdentity, String, u64)>);

impl Finished {
    fn of<P: Ports>(ctx: &Context<P>, pending: &[ActiveAnchor]) -> Self {
        let asked: BTreeSet<&str> = pending.iter().map(|a| a.sandbox_id.as_str()).collect();
        let mut finished = BTreeSet::new();
        for view in ctx.facts.views().into_iter().filter(|view| view.verified) {
            for row in view.roster.iter().flatten() {
                if row.state.shows_finished_restore() && asked.contains(row.sandbox_id.as_str()) {
                    finished.insert((view.node.clone(), row.sandbox_id.clone(), row.tenancy));
                }
            }
        }
        Finished(finished)
    }

    fn shows(&self, node: &NodeIdentity, anchor: &ActiveAnchor) -> bool {
        anchor.tenancy.parse().is_ok_and(|tenancy: u64| {
            let run = (node.clone(), anchor.sandbox_id.clone(), tenancy);
            self.0.contains(&run)
        })
    }
}

/// Whether the mirror of a node's deadlines, which has a run's state as its text, shows one that is
/// past its start.
fn is_past_its_start(state: &str) -> bool {
    let mut states = (0..=u8::MAX).map(RosterState::of);
    states.any(|known| known.shows_finished_restore() && known.as_str() == state)
}

/// Whether a call ended without a word of its peer.
fn is_unanswered(error: &CallError) -> bool {
    matches!(
        error,
        CallError::Transport { .. } | CallError::TimedOut { .. }
    )
}

/// What the worker's stream of facts shows of a node.
fn contact(view: Option<&NodeView>, now_ms: i64) -> Contact {
    match view {
        Some(view) if view.live(now_ms) => Contact::Live,
        Some(view) if view.verified && view.open => Contact::Stale,
        _ => Contact::Unseen,
    }
}

/// What a round settles by.
struct Look<'a, P: Ports> {
    ctx: &'a Context<P>,
    registry: &'a Registry,
    facts: &'a RoundFacts,
    memory: &'a SettleMemory,
    views: BTreeMap<NodeIdentity, NodeView>,
    /// So many nodes are silent that the worker is the one that is cut off.
    is_cut_off: bool,
    /// The sandboxes on their way in a move; none where that was not read.
    moving: Option<BTreeSet<String>>,
    now_ms: i64,
}

/// What became of one pending anchor.
#[derive(Clone, Copy, Debug, Default)]
struct Outcome {
    is_settled: bool,
    /// Its target left the question unanswered.
    is_unanswered: bool,
}

impl<'a, P: Ports> Look<'a, P> {
    async fn of(
        ctx: &'a Context<P>,
        registry: &'a Registry,
        facts: &'a RoundFacts,
        memory: &'a SettleMemory,
    ) -> Self {
        let now_ms = ctx.now_ms();
        let views = ctx.facts.views().into_iter();
        let views: BTreeMap<_, _> = views.map(|view| (view.node.clone(), view)).collect();
        let admitted = registry.admitted_records();
        let speaks = |node: &NodeIdentity| contact(views.get(node), now_ms) == Contact::Live;
        let silent = admitted
            .iter()
            .filter(|record| !speaks(&NodeIdentity::of(record)));
        let s = &ctx.settings;
        let (limit, floor) = (s.probe_failure_fraction_limit, s.probe_failure_floor);
        let is_cut_off = reap::halted(silent.count(), admitted.len(), limit, floor);
        let moving = handoffs::unfinished(ctx).await.map(|recoveries| {
            let sandboxes = recoveries.into_iter().map(|recovery| recovery.sandbox_id);
            sandboxes.collect()
        });
        Look {
            ctx,
            registry,
            facts,
            memory,
            views,
            is_cut_off,
            moving,
            now_ms,
        }
    }

    /// Whether the run was past its start when the worker, or the one before it, last mirrored the
    /// deadlines of its node.
    async fn was_mirrored(&self, anchor: &ActiveAnchor) -> bool {
        let instance = anchor.owner.instance_uid.to_string();
        let rows = (self.ctx.deadlines)
            .read(&anchor.owner.node_id, &instance)
            .await;
        let DeadlineView::Known { entries, .. } = rows else {
            return false;
        };
        entries.get(&anchor.sandbox_id).is_some_and(|row| {
            anchor.tenancy.parse() == Ok(row.tenancy) && is_past_its_start(&row.state)
        })
    }

    /// What is known of the target of `anchor`'s pending restore, and whether it left the question
    /// about it unanswered.
    async fn evidence(
        &self,
        anchor: &ActiveAnchor,
        pending: &PendingRestore,
        finished: &Finished,
    ) -> (Evidence, bool) {
        let node = NodeIdentity {
            node_id: anchor.owner.node_id.clone(),
            instance_uid: anchor.owner.instance_uid,
        };
        if self.registry.withdrawn(&anchor.owner) {
            return (Evidence::Withdrawn, false);
        }
        if finished.shows(&node, anchor) {
            return (Evidence::Shown, false);
        }
        let mut is_silent_now = self.facts.unreachable.contains(&node);
        if !is_silent_now {
            let Some(target) = self.registry.target(&anchor.owner) else {
                return (Evidence::Unclear, false);
            };
            let attempt = NodeRestoreAttempt {
                tenancy: anchor.tenancy.clone(),
                operation_id: pending.operation_id,
            };
            let nodes = &self.ctx.nodes;
            let asked = nodes.restore_status(&target, &anchor.sandbox_id, &attempt);
            match asked.await {
                Ok(status) => return (Evidence::Status(status.state), false),
                Err(error) if !is_unanswered(&error) => return (Evidence::Unclear, false),
                Err(_) => {}
            }
            let missed = self.memory.with_one_more(&node, self.now_ms);
            let unanswered = Unanswered {
                count: missed.count,
                for_ms: self.now_ms.saturating_sub(missed.since_ms),
            };
            let contact = contact(self.views.get(&node), self.now_ms);
            is_silent_now = !self.is_cut_off && is_silent(contact, unanswered, SILENT_AFTER_MS);
        }
        let evidence = match is_silent_now {
            false => Evidence::Unclear,
            true if self.was_mirrored(anchor).await => Evidence::Shown,
            true => Evidence::Silent,
        };
        (evidence, true)
    }

    async fn settle(&self, anchor: &ActiveAnchor, finished: &Finished) -> Outcome {
        let mut outcome = Outcome::default();
        let Some(pending) = anchor.pending.as_ref() else {
            return outcome;
        };
        let evidence;
        (evidence, outcome.is_unanswered) = self.evidence(anchor, pending, finished).await;
        let moving = self.moving.as_ref();
        let attempt = Attempt {
            age_ms: self.now_ms.saturating_sub(pending.assigned_at),
            lease_over: self.now_ms >= pending.lease_until,
            of_migration: moving.is_none_or(|moving| moving.contains(&anchor.sandbox_id)),
            answered: evidence == Evidence::Silent
                && self.ctx.directory.was_handed_out(anchor).await,
        };
        let mut action = settle(evidence, attempt, MIN_AGE_MS);
        if action == SettleAction::Fence {
            action = match self.fence(anchor, pending).await {
                Some(evidence) => settle(evidence, attempt, MIN_AGE_MS),
                None => SettleAction::Wait,
            };
        }
        let command = match action {
            SettleAction::Confirm => confirm(anchor, pending.operation_id),
            SettleAction::Revert | SettleAction::PassOver => revert(anchor, pending.operation_id),
            SettleAction::Wait | SettleAction::Fence => return outcome,
        };
        if action == SettleAction::PassOver {
            tracing::warn!(
                sandbox_id = %anchor.sandbox_id, node = %anchor.owner.node_id, ?evidence,
                "a restore's target is lost: the sandbox goes back to its archive"
            );
        }
        let written = (self.ctx.store).put_anchor(&anchor.sandbox_id, &command);
        match written.await {
            Ok(_) => {
                self.ctx.metrics.settled_total.inc();
                outcome.is_settled = true;
            }
            Err(error) => {
                tracing::debug!(sandbox_id = %anchor.sandbox_id, error = %error, "a settle write was refused");
            }
        }
        outcome
    }

    /// Has the target refuse the restore, where it holds none.
    async fn fence(&self, anchor: &ActiveAnchor, pending: &PendingRestore) -> Option<Evidence> {
        let target = self.registry.target(&anchor.owner)?;
        let fence = NodeRestoreFence {
            tenancy: anchor.tenancy.clone(),
            operation_id: pending.operation_id,
            lease_until: pending.lease_until,
        };
        let nodes = &self.ctx.nodes;
        let answer = nodes.fence_restore(&target, &anchor.sandbox_id, &fence);
        Some(Evidence::Fenced(answer.await.ok()?.outcome))
    }
}

/// One step; answers the anchors confirmed or reverted.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    facts: &RoundFacts,
    memory: &mut SettleMemory,
    held: Held,
) -> Result<usize> {
    let mut after: Option<String> = None;
    let mut settled = 0;
    let mut silent = BTreeSet::new();
    for _ in 0..PAGES {
        if !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let page = ctx
            .store
            .pending_anchors(after.as_deref(), PAGE)
            .await
            .map_err(call("read pending anchors"))?;
        after = page.next;
        let now = ctx.now_ms();
        let old = |a: &ActiveAnchor| {
            let pending = a.pending.as_ref();
            pending.is_some_and(|p| now.saturating_sub(p.assigned_at) >= MIN_AGE_MS)
        };
        let actives = page.anchors.into_iter().filter_map(|a| match a {
            SandboxAnchor::ActiveAnchor(a) if old(&a) => Some(a),
            _ => None,
        });
        let actives: Vec<ActiveAnchor> = actives.collect();
        // The moves are read after the page: one that began since has an attempt too young to be on
        // it.
        if !actives.is_empty() {
            let look = Look::of(ctx, registry, facts, memory).await;
            let finished = Finished::of(ctx, &actives);
            let mut steps = Vec::with_capacity(actives.len());
            for a in &actives {
                steps.push(look.settle(a, &finished));
            }
            let outcomes = join_chunked(steps, STEP_CONCURRENCY).await;
            for (anchor, outcome) in actives.iter().zip(outcomes) {
                settled += usize::from(outcome.is_settled);
                if outcome.is_unanswered {
                    silent.insert(NodeIdentity {
                        node_id: anchor.owner.node_id.clone(),
                        instance_uid: anchor.owner.instance_uid,
                    });
                }
            }
        }
        if after.is_none() {
            break;
        }
    }
    memory.heard(&silent, ctx.now_ms());
    Ok(settled)
}

#[cfg(test)]
#[path = "settle.test.rs"]
mod tests;
