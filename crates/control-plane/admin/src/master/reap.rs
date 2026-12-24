//! The lost-node reap. A node that stops answering is suspected, never declared dead: a sandbox
//! on it gets an `expired` tombstone only when all five hold:
//!
//! 1. The node has been silent for `evict_after` since the later of its last contact and the
//!    tenure's `observer_resumed_at`.
//! 2. The sandbox's bucketed expiry plus the snapshot interval has passed (a sandbox with no
//!    expiry never passes).
//! 3. A fresh probe on the held stream found the node unreachable; no stream is not evidence.
//! 4. Fewer than the limit share of admitted nodes failed their probes, once the floor failed.
//! 5. This round has written fewer than the rate limit of tombstones.
//!
//! Every suspect is probed before the first tombstone (the ratio check is a barrier); a node that
//! answers gets a fenced contact write and its reap stops for the round; a deadline row that
//! cannot be read is no authority to reap. The store checks again, inside its transaction, the
//! tenure, the probe's age, the incarnation and the contact the decision saw.
//!
//! The rows of what ended leave the node's hash: the node that would take them out is dead, and
//! else each round would read them again. A round makes a bounded number of store calls, whatever
//! became of the sandboxes it asks about.

use std::collections::BTreeSet;

use agentrun_cp_derived::{DeadlineEntry, DeadlineView};
use agentrun_internal_api::models::{
    AbsentAnchorExpectation, ActiveAnchorExpectation, AnchorCommand, AnchorExpectation,
    AnchorStateQuery, DeleteAnchorCommand, DeletedReason, InternalErrorCode, NodeAnchorFence,
    NodeContactQuery, NodeContactState, NodeInstanceKey, NodeProbe, NodeRecord, SandboxAnchor,
    absent_anchor_expectation, active_anchor_expectation, delete_anchor_command, node_probe,
};
use ahash::AHashMap;

use crate::context::{Context, Ports};
use crate::error::{CallResult, Result};
use crate::facts::{FactView, NodeIdentity, Probe};
use crate::join::join_limited;
use crate::master::RoundFacts;
use crate::master::contact::{CONTACTS_MAX, write_contacts};
use crate::metrics::{ProbeOutcome, Target};
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Tombstones written at once.
const REAPS: usize = 16;

/// Store calls one round makes about sandboxes at most.
const CALLS: usize = 256;

/// The calls that one sandbox costs at most: a tombstone for one that never moved, its anchor,
/// and the tombstone that fits it.
const CALLS_EACH: usize = 3;

/// Sandboxes whose states one call reads.
const STATE_QUERY: usize = 1_024;

/// Probes sent at once.
const PROBES: usize = 256;

/// A node whose silence the store confirmed, and the contact the decision about it saw.
#[derive(Clone, Debug, PartialEq)]
pub struct Suspect {
    pub record: NodeRecord,
    pub last_contact_at: i64,
}

/// The admitted nodes this worker heard nothing of for `evict_after_ms` at `now_ms`. Another
/// worker may have: the store knows ([`confirmed`]).
pub fn silent(
    registry: &Registry,
    facts: &RoundFacts,
    observer_resumed_at_ms: i64,
    now_ms: i64,
    evict_after_ms: i64,
) -> Vec<NodeRecord> {
    registry
        .admitted_records()
        .filter(|record| {
            let node = NodeIdentity::of(record);
            let heard = facts.view(&node).and_then(|v| v.last_frame_ms).unwrap_or(0);
            now_ms.saturating_sub(heard.max(observer_resumed_at_ms)) >= evict_after_ms
        })
        .cloned()
        .collect()
}

/// The silent nodes whose last contact in the store is as old, and that are still admitted.
pub fn confirmed(
    silent: Vec<NodeRecord>,
    states: &[NodeContactState],
    now_ms: i64,
    evict_after_ms: i64,
) -> Vec<Suspect> {
    silent
        .into_iter()
        .filter_map(|record| {
            let state = states.iter().find(|s| s.instance == record.instance)?;
            let old = now_ms.saturating_sub(state.last_contact_at) >= evict_after_ms;
            (state.admitted && old).then_some(Suspect {
                record,
                last_contact_at: state.last_contact_at,
            })
        })
        .collect()
}

/// Whether the cell stops judging: at least the floor failed and their share reached the limit.
pub fn halted(failed: usize, admitted: usize, limit: f64, floor: usize) -> bool {
    if failed < floor || admitted == 0 {
        return false;
    }
    #[allow(clippy::cast_precision_loss)]
    let share = failed as f64 / admitted as f64;
    share >= limit
}

/// The sandboxes whose bucketed expiry plus the snapshot interval has passed, in ID order.
pub fn due(
    entries: &AHashMap<String, DeadlineEntry>,
    now_ms: i64,
    snapshot_ms: i64,
) -> Vec<(String, DeadlineEntry)> {
    let mut out: Vec<(String, DeadlineEntry)> = entries
        .iter()
        .filter(|(_, e)| e.expiry_bucket_ms.saturating_add(snapshot_ms) <= now_ms)
        .map(|(k, e)| (k.clone(), e.clone()))
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn absent() -> AnchorExpectation {
    AnchorExpectation::AbsentAnchorExpectation(AbsentAnchorExpectation {
        kind: absent_anchor_expectation::Kind::Absent,
    })
}

/// Whether `anchor` says that the run of a row at `node` is over, or is another node's by now.
fn is_over(anchor: Option<&SandboxAnchor>, node: &NodeInstanceKey) -> bool {
    match anchor {
        None => false,
        Some(SandboxAnchor::ActiveAnchor(a)) => &a.owner != node,
        Some(SandboxAnchor::ArchivedAnchor(_) | SandboxAnchor::DeletedAnchor(_)) => true,
    }
}

/// What the tombstone expects: no anchor, or a confirmed `Active` anchor at the node and the
/// row's tenancy. Anything else is no authority to reap.
pub fn expectation(
    anchor: Option<&SandboxAnchor>,
    node: &NodeInstanceKey,
    tenancy: u64,
) -> Option<AnchorExpectation> {
    match anchor {
        None => Some(absent()),
        Some(SandboxAnchor::ActiveAnchor(a))
            if &a.owner == node && a.pending.is_none() && a.tenancy == tenancy.to_string() =>
        {
            Some(AnchorExpectation::ActiveAnchorExpectation(
                ActiveAnchorExpectation {
                    kind: active_anchor_expectation::Kind::Active,
                    owner: node.clone(),
                    tenancy: a.tenancy.clone(),
                },
            ))
        }
        Some(_) => None,
    }
}

/// The tombstone of one expired sandbox on an unreachable node.
pub fn tombstone(
    expect: AnchorExpectation,
    suspect: &Suspect,
    entry: &DeadlineEntry,
    probed_at_ms: i64,
    cell_id: &str,
    fence: u64,
) -> AnchorCommand {
    AnchorCommand::DeleteAnchorCommand(DeleteAnchorCommand {
        command: delete_anchor_command::Command::Delete,
        expect,
        reason: DeletedReason::Expired,
        operation_id: None,
        source: Some(suspect.record.instance.clone()),
        restore_spec: None,
        expires_at: entry.expiry_bucket_ms,
        node_fence: Some(NodeAnchorFence {
            instance: suspect.record.instance.clone(),
            probe: NodeProbe {
                probed_at: probed_at_ms,
                outcome: node_probe::Outcome::Unreachable,
            },
            last_contact_at: suspect.last_contact_at,
            cell_id: cell_id.to_owned(),
            reap_fence: fence,
        }),
    })
}

/// One step; answers the tombstones written.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    facts: &mut RoundFacts,
    held: Held,
) -> Result<usize> {
    let s = &ctx.settings;
    let now = ctx.now_ms();
    let evict_ms = i64::try_from(s.evict_after.as_millis()).unwrap_or(i64::MAX);
    let silent = silent(registry, facts, held.observer_resumed_at_ms, now, evict_ms);
    // The registry says nothing of contacts: the store is asked, for these few nodes only. In a
    // healthy cell there are none.
    let mut states = Vec::new();
    for batch in silent.chunks(CONTACTS_MAX) {
        let instances = batch.iter().map(|record| record.instance.clone()).collect();
        let query = NodeContactQuery { instances };
        match ctx.store.last_contacts(&query).await {
            Ok(answer) => states.extend(answer.contacts),
            Err(error) => {
                ctx.metrics.call_failures_total.with(Target::Store).inc();
                tracing::debug!(%error, "the silent nodes' contacts could not be read");
            }
        }
    }
    let suspects = confirmed(silent, &states, now, evict_ms);
    if suspects.is_empty() {
        return Ok(0);
    }
    // Every suspect is probed before the first tombstone.
    let probes = probe_all(ctx, &suspects).await;
    let mut failed = Vec::new();
    let mut answered = Vec::new();
    for (suspect, probe) in suspects.iter().zip(probes) {
        let node = NodeIdentity::of(&suspect.record);
        match probe {
            Probe::Answered { at_ms } => {
                ctx.metrics.probes_total.with(ProbeOutcome::Answered).inc();
                answered.push((node, at_ms));
            }
            Probe::Unreachable { probed_at_ms } => {
                ctx.metrics
                    .probes_total
                    .with(ProbeOutcome::Unreachable)
                    .inc();
                failed.push((suspect.clone(), probed_at_ms));
            }
            Probe::NoStream => {
                ctx.metrics.probes_total.with(ProbeOutcome::NoStream).inc();
            }
        }
    }
    write_contacts(ctx, held, &answered).await;
    let admitted = registry.admitted_records().count();
    if halted(
        failed.len(),
        admitted,
        s.probe_failure_fraction_limit,
        s.probe_failure_floor,
    ) {
        ctx.metrics.reap_halts_total.inc();
        tracing::error!(
            failed = failed.len(),
            admitted,
            "too many nodes failed their probes: the reap stops judging this round"
        );
        return Ok(0);
    }
    // Only now is a failed probe evidence about its node: where too many fail at once, it is the
    // worker that is cut off, and no step of the round may act on what it cannot reach.
    let lost = failed.iter().map(|(s, _)| NodeIdentity::of(&s.record));
    facts.unreachable.extend(lost);
    let mut left = Left {
        calls: CALLS,
        tombstones: s.tombstone_rate_limit,
    };
    for (suspect, probed_at_ms) in &failed {
        if left.places() == 0 || !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let node = Node {
            ctx,
            held,
            suspect,
            probed_at_ms: *probed_at_ms,
        };
        node.reap(&mut left).await;
    }
    Ok(s.tombstone_rate_limit.saturating_sub(left.tombstones))
}

/// What a round may still do.
#[derive(Clone, Copy, Debug)]
struct Left {
    calls: usize,
    tombstones: usize,
}

impl Left {
    /// The sandboxes that may be reaped at once now.
    fn places(self) -> usize {
        REAPS.min(self.tombstones).min(self.calls / CALLS_EACH)
    }
}

/// What became of one expired sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reaped {
    /// Its tombstone is written.
    Written,
    /// It ended before, or runs elsewhere: its row says nothing any more.
    Over,
    /// It is left as it is: its anchor gives no authority, or was not read.
    Left,
    /// The store refused its tombstone.
    Refused,
}

/// One node that failed its probe.
struct Node<'a, P: Ports> {
    ctx: &'a Context<P>,
    held: Held,
    suspect: &'a Suspect,
    probed_at_ms: i64,
}

impl<P: Ports> Node<'_, P> {
    /// Writes the tombstones of the node's expired sandboxes, as far as the round's bounds go.
    async fn reap(&self, left: &mut Left) {
        let ctx = self.ctx;
        let instance = &self.suspect.record.instance;
        let instance_uid = instance.instance_uid.to_string();
        let rows = ctx.deadlines.read(&instance.node_id, &instance_uid).await;
        let DeadlineView::Known { entries, .. } = rows else {
            return;
        };
        let interval = ctx.settings.snapshot_interval.as_millis();
        let snapshot_ms = i64::try_from(interval).unwrap_or(30_000);
        let due = due(&entries, ctx.now_ms(), snapshot_ms);
        let mut over = Vec::new();
        'due: for batch in due.chunks(STATE_QUERY) {
            if left.places() == 0 {
                break;
            }
            left.calls -= 1;
            let sandbox_ids = batch.iter().map(|(id, _)| id.clone()).collect();
            let query = AnchorStateQuery { sandbox_ids };
            let ended: BTreeSet<String> = match ctx.store.anchor_states(&query).await {
                Ok(states) => states.ended.into_iter().chain(states.archived).collect(),
                Err(error) => {
                    tracing::debug!(%error, "the states of expired sandboxes were not read");
                    break;
                }
            };
            let mut open: Vec<&(String, DeadlineEntry)> = Vec::new();
            for row in batch {
                if ended.contains(&row.0) {
                    over.push(row.0.clone());
                } else {
                    open.push(row);
                }
            }
            let mut open = open.as_slice();
            while !open.is_empty() {
                let places = left.places().min(open.len());
                if places == 0 {
                    break 'due;
                }
                let (now, later) = open.split_at(places);
                open = later;
                let reaps = now.iter().map(|(id, entry)| self.reap_one(id, entry));
                let answers = join_limited(reaps, REAPS).await;
                let mut refused = 0;
                for ((id, _), (reaped, calls)) in now.iter().zip(answers) {
                    left.calls = left.calls.saturating_sub(calls);
                    match reaped {
                        Reaped::Written => {
                            left.tombstones = left.tombstones.saturating_sub(1);
                            over.push(id.clone());
                        }
                        Reaped::Over => over.push(id.clone()),
                        Reaped::Left => {}
                        Reaped::Refused => refused += 1,
                    }
                }
                // What it refuses all of them by is the node's: its contact, its probe, the tenure.
                if refused == now.len() {
                    break 'due;
                }
            }
        }
        let fence = self.held.fence;
        let (node_id, rows) = (&instance.node_id, entries.len());
        let removed = (ctx.deadlines).remove(node_id, &instance_uid, fence, rows, over);
        if let Err(error) = removed.await {
            tracing::debug!(node = node_id, %error, "the rows of ended sandboxes stay a round longer");
        }
    }

    /// Writes the tombstone of one expired sandbox; answers what became of it, and the store
    /// calls that took.
    async fn reap_one(&self, sandbox_id: &str, entry: &DeadlineEntry) -> (Reaped, usize) {
        let store = &self.ctx.store;
        let node = &self.suspect.record.instance;
        let mut calls = 0;
        // One that never moved has no anchor, unless it is replicated: the store compares, so
        // that is tried before it is asked.
        if entry.tenancy == 0 {
            calls += 1;
            match self.write(sandbox_id, entry, absent()).await {
                Err(error) if error.is(InternalErrorCode::AnchorSuperseded) => {}
                answer => return (reaped(sandbox_id, answer), calls),
            }
        }
        calls += 1;
        let anchor = match store.anchor(sandbox_id).await {
            Ok(anchor) => Some(anchor),
            Err(error) if error.is(InternalErrorCode::NotFound) => None,
            Err(_) => return (Reaped::Left, calls),
        };
        if is_over(anchor.as_ref(), node) {
            return (Reaped::Over, calls);
        }
        // The anchor may hold a later deadline than the row, which the store goes by.
        let lives_on = matches!(&anchor, Some(SandboxAnchor::ActiveAnchor(a)) if a.expires_at > self.ctx.now_ms());
        let expect = expectation(anchor.as_ref(), node, entry.tenancy);
        let Some(expect) = expect.filter(|_| !lives_on) else {
            return (Reaped::Left, calls);
        };
        calls += 1;
        let answer = self.write(sandbox_id, entry, expect).await;
        (reaped(sandbox_id, answer), calls)
    }

    async fn write(
        &self,
        sandbox_id: &str,
        entry: &DeadlineEntry,
        expect: AnchorExpectation,
    ) -> CallResult<()> {
        let ctx = self.ctx;
        let cell_id = ctx.tenure.cell_id();
        let probed_at_ms = self.probed_at_ms;
        let command = tombstone(
            expect,
            self.suspect,
            entry,
            probed_at_ms,
            cell_id,
            self.held.fence,
        );
        ctx.store.put_anchor(sandbox_id, &command).await?;
        ctx.metrics.tombstones_total.inc();
        Ok(())
    }
}

/// What the store's answer to a tombstone says of the sandbox.
fn reaped(sandbox_id: &str, answer: CallResult<()>) -> Reaped {
    match answer {
        Ok(()) => Reaped::Written,
        Err(error) if error.is(InternalErrorCode::Gone) => Reaped::Over,
        Err(error) => {
            tracing::debug!(sandbox_id, %error, "a tombstone was refused");
            Reaped::Refused
        }
    }
}

async fn probe_all<P: Ports>(ctx: &Context<P>, suspects: &[Suspect]) -> Vec<Probe> {
    let timeout = ctx.settings.probe_timeout;
    let probes = suspects.iter().map(|suspect| {
        let node = NodeIdentity::of(&suspect.record);
        async move { ctx.facts.probe(&node, timeout).await }
    });
    join_limited(probes, PROBES).await
}

#[cfg(test)]
#[path = "reap.test.rs"]
mod tests;
