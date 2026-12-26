//! The pending-resume settler: an anchor whose archived resume nobody finished. It reads pending
//! anchors 256 at a time, skips an attempt younger than 10 s and one of a move, whose own driver
//! settles it, and asks each target how the restore stands, each for two seconds at most: 16 at a
//! time of those that speak, and beside them 64 at a time of those that do not, so that no caller
//! whose node would answer waits behind one that is gone. A target that did not answer is not
//! asked about another run in the same round, and a round whose time runs out goes on there. What
//! is known of the target decides, by the rule that a resume uses too
//! ([`agentrun_cp_rules::settle`]):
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
use std::time::Duration;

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
use crate::facts::{NodeIdentity, NodeView, RosterState};
use crate::join::each;
use crate::master::{ASK_WITHIN, RoundFacts, STEP_CONCURRENCY, call, handoffs, reap, within};
use crate::nodes::NodeApi;
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;
use parking_lot::Mutex;

/// Pending anchors one page reads.
pub const PAGE: u32 = 256;

/// Pages one round reads at most.
pub const PAGES: usize = 16;

/// Targets that are silent to this worker asked at once: such a question costs little but its wait.
const SILENT_CONCURRENCY: usize = 64;

/// How young an attempt the settler leaves to its own resume. Whoever wrote it sent its restore
/// long before, so one that its target does not know by then never comes.
pub const MIN_AGE_MS: i64 = 10_000;

/// How long a target without a stream leaves every question unanswered before it is passed over.
pub const SILENT_AFTER_MS: i64 = 10_000;

/// How long a target has to write that it refuses a restore.
const FENCE_WITHIN: Duration = Duration::from_secs(4);

/// How long a question that a target left unanswered counts, once it is asked no more.
const FORGET_AFTER_MS: i64 = 60_000;

/// What the settler remembers.
#[derive(Debug, Default)]
pub struct SettleMemory {
    /// The rounds that each target left a question unanswered in, in a row, by this process.
    unanswered: Mutex<BTreeMap<NodeIdentity, Missed>>,
    /// The last sandbox that a round came to, while there are some behind it.
    after: Mutex<Option<String>>,
}

#[derive(Clone, Copy, Debug)]
struct Missed {
    count: u32,
    since_ms: i64,
    /// The last round that it left one unanswered in.
    round_ms: i64,
}

impl SettleMemory {
    /// Forgets what is long ago at `now_ms`: a target that nobody asked since did not stay silent.
    fn age(&self, now_ms: i64) {
        let is_recent = |missed: &Missed| now_ms.saturating_sub(missed.round_ms) < FORGET_AFTER_MS;
        self.unanswered.lock().retain(|_, missed| is_recent(missed));
    }

    /// Whether `node` left a question unanswered in the round of `round_ms`.
    fn is_silent_in(&self, node: &NodeIdentity, round_ms: i64) -> bool {
        let unanswered = self.unanswered.lock();
        (unanswered.get(node)).is_some_and(|missed| missed.round_ms == round_ms)
    }

    /// Takes that `node` answered nothing in the round of `round_ms`, which counts once however
    /// often it is asked; answers what it left unanswered.
    fn missed(&self, node: &NodeIdentity, round_ms: i64) -> Missed {
        let mut unanswered = self.unanswered.lock();
        let missed = unanswered.entry(node.clone()).or_insert(Missed {
            count: 0,
            since_ms: round_ms,
            round_ms: i64::MIN,
        });
        if missed.round_ms != round_ms {
            missed.count = missed.count.saturating_add(1);
            missed.round_ms = round_ms;
        }
        *missed
    }

    /// Takes that `node` answered.
    fn answered(&self, node: &NodeIdentity) {
        self.unanswered.lock().remove(node);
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
    fn of(facts: &RoundFacts, pending: &[ActiveAnchor]) -> Self {
        let asked: BTreeSet<&str> = pending.iter().map(|a| a.sandbox_id.as_str()).collect();
        let mut finished = BTreeSet::new();
        for view in facts.views.iter().filter(|view| view.verified) {
            for row in view.roster.iter().flat_map(|roster| roster.iter()) {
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

/// The sandbox that each of a page's two queues came to last; none behind its end.
type Begun = Mutex<[Option<String>; 2]>;

/// One of a page's two queues.
#[derive(Clone, Copy)]
struct Queue<'a> {
    begun: &'a Begun,
    /// Its place in `begun`.
    own: usize,
    /// The anchors that are settled at once.
    limit: usize,
}

/// What a round settles by.
struct Look<'a, P: Ports> {
    ctx: &'a Context<P>,
    registry: &'a Registry,
    facts: &'a RoundFacts,
    memory: &'a SettleMemory,
    /// So many nodes are silent that the worker is the one that is cut off.
    is_cut_off: bool,
    /// The sandboxes on their way in a move; none where that was not read.
    moving: Option<BTreeSet<String>>,
    now_ms: i64,
    /// When the round began, by which its questions are told from another's.
    round_ms: i64,
}

impl<'a, P: Ports> Look<'a, P> {
    async fn of(
        ctx: &'a Context<P>,
        registry: &'a Registry,
        facts: &'a RoundFacts,
        memory: &'a SettleMemory,
        round_ms: i64,
    ) -> Self {
        let now_ms = ctx.now_ms();
        let speaks = |node: &NodeIdentity| contact(facts.view(node), now_ms) == Contact::Live;
        let admitted = registry.admitted_records().count();
        let silent = registry
            .admitted_records()
            .filter(|record| !speaks(&NodeIdentity::of(record)));
        let s = &ctx.settings;
        let (limit, floor) = (s.probe_failure_fraction_limit, s.probe_failure_floor);
        let is_cut_off = reap::halted(silent.count(), admitted, limit, floor);
        let moving = handoffs::unfinished(ctx).await.map(|recoveries| {
            let sandboxes = recoveries.into_iter().map(|recovery| recovery.sandbox_id);
            sandboxes.collect()
        });
        Look {
            ctx,
            registry,
            facts,
            memory,
            is_cut_off,
            moving,
            now_ms,
            round_ms,
        }
    }

    /// Takes that `queue` came to `sandbox`, or to its end. A round that is cut goes on behind the
    /// queue that is less far.
    fn come_to(&self, queue: Queue<'_>, sandbox: Option<&String>) {
        let mut begun = queue.begun.lock();
        begun[queue.own] = sandbox.cloned();
        if let Some(least) = begun.iter().flatten().min() {
            *self.memory.after.lock() = Some(least.clone());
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

    /// What is known of the target of `anchor`'s pending restore.
    async fn evidence(
        &self,
        anchor: &ActiveAnchor,
        pending: &PendingRestore,
        finished: &Finished,
    ) -> Evidence {
        let node = NodeIdentity::of_key(&anchor.owner);
        if self.registry.withdrawn(&anchor.owner) {
            return Evidence::Withdrawn;
        }
        if finished.shows(&node, anchor) {
            return Evidence::Shown;
        }
        let mut is_silent_now = self.facts.unreachable.contains(&node);
        if !is_silent_now {
            let Some(target) = self.registry.target(&anchor.owner) else {
                return Evidence::Unclear;
            };
            // One question is enough to learn that a target says nothing in this round.
            if !self.memory.is_silent_in(&node, self.round_ms) {
                let attempt = NodeRestoreAttempt {
                    tenancy: anchor.tenancy.clone(),
                    operation_id: pending.operation_id,
                };
                let nodes = &self.ctx.nodes;
                let asked = nodes.restore_status(&target, &anchor.sandbox_id, &attempt);
                match within("ask how a restore stands", ASK_WITHIN, asked).await {
                    Ok(status) => {
                        self.memory.answered(&node);
                        return Evidence::Status(status.state);
                    }
                    Err(error) if !is_unanswered(&error) => {
                        self.memory.answered(&node);
                        return Evidence::Unclear;
                    }
                    Err(_) => {}
                }
            }
            let missed = self.memory.missed(&node, self.round_ms);
            let unanswered = Unanswered {
                count: missed.count,
                for_ms: self.now_ms.saturating_sub(missed.since_ms),
            };
            let contact = contact(self.facts.view(&node), self.now_ms);
            is_silent_now = !self.is_cut_off && is_silent(contact, unanswered, SILENT_AFTER_MS);
        }
        match is_silent_now {
            false => Evidence::Unclear,
            true if self.was_mirrored(anchor).await => Evidence::Shown,
            true => Evidence::Silent,
        }
    }

    /// Settles `anchors`, as many at once as their queue has; answers of each whether it was, and
    /// whether its lease is over.
    async fn settle_all(
        &self,
        anchors: Vec<&ActiveAnchor>,
        finished: &Finished,
        queue: Queue<'_>,
    ) -> Vec<(bool, bool)> {
        let mut steps = Vec::with_capacity(anchors.len());
        for anchor in anchors {
            steps.push(self.take_on(anchor, finished, queue));
        }
        let mut ended = Vec::with_capacity(steps.len());
        each(steps, queue.limit, |step| ended.push(step)).await;
        self.come_to(queue, None);
        ended
    }

    async fn take_on(
        &self,
        anchor: &ActiveAnchor,
        finished: &Finished,
        queue: Queue<'_>,
    ) -> (bool, bool) {
        self.come_to(queue, Some(&anchor.sandbox_id));
        let pending = anchor.pending.as_ref();
        let is_late = pending.is_some_and(|p| p.lease_until <= self.now_ms);
        (self.settle(anchor, finished).await, is_late)
    }

    /// Settles one pending anchor where it can be; answers whether it did.
    async fn settle(&self, anchor: &ActiveAnchor, finished: &Finished) -> bool {
        let Some(pending) = anchor.pending.as_ref() else {
            return false;
        };
        let evidence = self.evidence(anchor, pending, finished).await;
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
            SettleAction::Wait | SettleAction::Fence => return false,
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
                true
            }
            Err(error) => {
                tracing::debug!(sandbox_id = %anchor.sandbox_id, error = %error, "a settle write was refused");
                false
            }
        }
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
        let answer = within("fence a restore", FENCE_WITHIN, answer).await;
        Some(Evidence::Fenced(answer.ok()?.outcome))
    }
}

/// One step; answers the anchors confirmed or reverted.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    facts: &RoundFacts,
    memory: &SettleMemory,
    held: Held,
) -> Result<usize> {
    let round_ms = ctx.now_ms();
    memory.age(round_ms);
    let mut from = memory.after.lock().take();
    let mut settled = 0;
    let mut waiting = 0i64;
    let mut in_doubt = 0i64;
    let is_whole = from.is_none();
    let mut is_read = false;
    for _ in 0..PAGES {
        if !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let page = ctx
            .store
            .pending_anchors(from.as_deref(), PAGE)
            .await
            .map_err(call("read pending anchors"))?;
        from = page.next;
        let now = ctx.now_ms();
        let old = |a: &ActiveAnchor| {
            let pending = a.pending.as_ref();
            pending.is_some_and(|p| now.saturating_sub(p.assigned_at) >= MIN_AGE_MS)
        };
        let actives = page.anchors.into_iter().filter_map(|a| match a {
            SandboxAnchor::ActiveAnchor(a) => Some(a),
            _ => None,
        });
        let mut actives: Vec<ActiveAnchor> = actives.collect();
        waiting += i64::try_from(actives.len()).unwrap_or(i64::MAX);
        actives.retain(old);
        // The moves are read after the page: one that began since has an attempt too young to be on
        // it.
        if !actives.is_empty() {
            let look = Look::of(ctx, registry, facts, memory, round_ms).await;
            let finished = Finished::of(facts, &actives);
            let (speaking, silent) = actives.iter().partition(|a| {
                let view = facts.view(&NodeIdentity::of_key(&a.owner));
                contact(view, now) == Contact::Live
            });
            let begun = Mutex::default();
            let of = |own, limit| Queue {
                begun: &begun,
                own,
                limit,
            };
            let (speaking, silent) = tokio::join!(
                look.settle_all(speaking, &finished, of(0, STEP_CONCURRENCY)),
                look.settle_all(silent, &finished, of(1, SILENT_CONCURRENCY)),
            );
            for (is_settled, is_late) in speaking.into_iter().chain(silent) {
                settled += usize::from(is_settled);
                in_doubt += i64::from(is_late && !is_settled);
            }
        }
        memory.after.lock().clone_from(&from);
        if from.is_none() {
            is_read = true;
            break;
        }
    }
    if is_whole && is_read {
        let left = waiting.saturating_sub(i64::try_from(settled).unwrap_or(0));
        ctx.metrics.pending_restores.set(left);
        ctx.metrics.restores_in_doubt.set(in_doubt);
    }
    Ok(settled)
}

#[cfg(test)]
#[path = "settle.test.rs"]
mod tests;
