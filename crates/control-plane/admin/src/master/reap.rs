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

use agentrun_cp_derived::{DeadlineEntry, DeadlineView};
use agentrun_internal_api::models::{
    AbsentAnchorExpectation, ActiveAnchorExpectation, AnchorCommand, AnchorExpectation,
    DeleteAnchorCommand, DeletedReason, InternalErrorCode, NodeAnchorFence, NodeContactQuery,
    NodeContactState, NodeInstanceKey, NodeProbe, NodeRecord, SandboxAnchor,
    absent_anchor_expectation, active_anchor_expectation, delete_anchor_command, node_probe,
};
use ahash::AHashMap;

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::{FactView, NodeIdentity, NodeView, Probe};
use crate::join::join_all;
use crate::master::RoundFacts;
use crate::master::contact::{CONTACTS_MAX, write_contacts};
use crate::metrics::{ProbeOutcome, Target};
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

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
    views: &[NodeView],
    observer_resumed_at_ms: i64,
    now_ms: i64,
    evict_after_ms: i64,
) -> Vec<NodeRecord> {
    registry
        .admitted_records()
        .into_iter()
        .filter(|record| {
            let node = NodeIdentity::of(record);
            let heard = views
                .iter()
                .find(|v| v.node == node)
                .and_then(|v| v.last_frame_ms)
                .unwrap_or(0);
            now_ms.saturating_sub(heard.max(observer_resumed_at_ms)) >= evict_after_ms
        })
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

/// What the tombstone expects: no anchor, or a confirmed `Active` anchor at the node and the
/// row's tenancy. Anything else is no authority to reap.
pub fn expectation(
    anchor: Option<&SandboxAnchor>,
    node: &NodeInstanceKey,
    tenancy: u64,
) -> Option<AnchorExpectation> {
    match anchor {
        None => Some(AnchorExpectation::AbsentAnchorExpectation(
            AbsentAnchorExpectation {
                kind: absent_anchor_expectation::Kind::Absent,
            },
        )),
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
    let views = ctx.facts.views();
    let evict_ms = i64::try_from(s.evict_after.as_millis()).unwrap_or(i64::MAX);
    let silent = silent(registry, &views, held.observer_resumed_at_ms, now, evict_ms);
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
    let probes = futures_join(ctx, &suspects).await;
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
    let admitted = registry.admitted_records().len();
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
    let snapshot_ms = i64::try_from(s.snapshot_interval.as_millis()).unwrap_or(30_000);
    let mut written = 0usize;
    'nodes: for (suspect, probed_at_ms) in failed {
        let record = &suspect.record;
        let instance = record.instance.instance_uid.to_string();
        let DeadlineView::Known { entries, .. } = ctx
            .deadlines
            .read(&record.instance.node_id, &instance)
            .await
        else {
            continue;
        };
        for (sandbox_id, entry) in due(&entries, ctx.now_ms(), snapshot_ms) {
            if written >= s.tombstone_rate_limit {
                break 'nodes;
            }
            if !ctx.tenure.holds_fence(held.fence) {
                break 'nodes;
            }
            let anchor = match ctx.store.anchor(&sandbox_id).await {
                Ok(a) => Some(a),
                Err(e) if e.is(InternalErrorCode::NotFound) => None,
                Err(_) => continue,
            };
            let Some(expect) = expectation(anchor.as_ref(), &record.instance, entry.tenancy) else {
                continue;
            };
            let command = tombstone(
                expect,
                &suspect,
                &entry,
                probed_at_ms,
                ctx.tenure.cell_id(),
                held.fence,
            );
            match ctx.store.put_anchor(&sandbox_id, &command).await {
                Ok(_) => {
                    written += 1;
                    ctx.metrics.tombstones_total.inc();
                }
                Err(error) => {
                    tracing::debug!(sandbox_id, error = %error, "a tombstone was refused");
                }
            }
        }
    }
    Ok(written)
}

async fn futures_join<P: Ports>(ctx: &Context<P>, suspects: &[Suspect]) -> Vec<Probe> {
    let timeout = ctx.settings.probe_timeout;
    let probes = suspects.iter().map(|suspect| {
        let node = NodeIdentity::of(&suspect.record);
        async move { ctx.facts.probe(&node, timeout).await }
    });
    join_all(probes).await
}

#[cfg(test)]
#[path = "reap.test.rs"]
mod tests;
