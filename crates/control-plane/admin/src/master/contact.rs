//! Contacts and deadlines: at most once per snapshot interval, write each node's last contact to
//! the store under the tenure's fence, then its sandbox expiry rows to the deadline mirror. A
//! node's contact goes first, so the mirror never holds what the store's contact does not back.
//!
//! The round is apart from the others: a store or a Redis that is slow delays the contacts, and
//! nothing that a user waits for. A node whose roster did not change since its rows were written
//! costs nothing. A pass whose time runs out goes on behind the last node it served, and one that
//! finds Redis not answering twice leaves the rest to the next interval.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use agentrun_cp_derived::DeadlineEntry;
use agentrun_cp_derived::deadlines::bucket;
use agentrun_internal_api::models::{NodeContact, NodeContacts};
use ahash::AHashMap;

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::{FactView, NodeIdentity, NodeView, RosterSandbox};
use crate::join::each;
use crate::master::{Remembered, Round, STEP_CONCURRENCY};
use crate::metrics::{Step, Target};
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// The nodes one contact call names at most.
pub(super) const CONTACTS_MAX: usize = 1_024;

/// The passes of which one also looks after the mirror's hashes.
const TEND_EVERY: u32 = 10;

/// The time of each of the round's two steps.
const BUDGET: Duration = Duration::from_secs(5);

/// The Redis calls that fail in one pass before it leaves the rest.
const REDIS_FAILURES: u32 = 2;

/// What the round remembers.
#[derive(Debug, Default)]
struct ContactMemory {
    last_run: Option<Duration>,
    passes: u32,
    written: BTreeMap<NodeIdentity, i64>,
    /// The roster whose rows the mirror holds, of each node.
    mirrored: BTreeMap<NodeIdentity, Arc<Vec<RosterSandbox>>>,
    /// The last node served by a pass that had no time for the others.
    after: Option<NodeIdentity>,
}

/// The round of contacts and deadlines of one process.
pub struct ContactRound<P: Ports> {
    ctx: Arc<Context<P>>,
    memory: tokio::sync::Mutex<Remembered<ContactMemory>>,
}

impl<P: Ports> std::fmt::Debug for ContactRound<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContactRound").finish_non_exhaustive()
    }
}

impl<P: Ports> ContactRound<P> {
    /// The round of `ctx`.
    pub fn new(ctx: Arc<Context<P>>) -> Self {
        ContactRound {
            ctx,
            memory: tokio::sync::Mutex::default(),
        }
    }

    /// One round, while the tenure is held.
    pub async fn round(&self) -> Result<()> {
        let ctx = &*self.ctx;
        let round = Round::begin(ctx)?;
        let held = round.held;
        let mut memory = self.memory.lock().await;
        let (memory, is_new) = memory.under(held.fence);
        if is_new {
            // What the mirror wrote before is another tenure's, or gone with it.
            ctx.deadlines.forget();
        }
        let now = ctx.clock.monotonic();
        let interval = ctx.settings.snapshot_interval;
        let is_due = (memory.last_run).is_none_or(|last| now.saturating_sub(last) >= interval);
        if !is_due && memory.after.is_none() {
            return Ok(());
        }
        let registry = round.registry().await?;
        let mut views = ctx.facts.views();
        views.retain(|view| {
            let record = registry.get_identity(&view.node);
            view.verified && record.is_some_and(|record| record.admitted)
        });
        if is_due {
            memory.last_run = Some(now);
            memory.passes = memory.passes.wrapping_add(1);
            memory.after = None;
            let is_admitted =
                |node: &NodeIdentity| registry.get_identity(node).is_some_and(|r| r.admitted);
            memory.written.retain(|node, _| is_admitted(node));
            memory.mirrored.retain(|node, _| is_admitted(node));
            let body = contacts(ctx, &views, memory, held);
            if round.step(Step::Contacts, BUDGET, body).await?.is_none() {
                memory.last_run = None;
            }
        }
        let body = deadlines(ctx, &registry, &views, memory, held);
        round.step(Step::Deadlines, BUDGET, body).await?;
        Ok(())
    }
}

/// The deadline rows of a node's roster: each sandbox that states an expiry, bucketed up to the
/// snapshot interval so a mirrored deadline is never earlier than the node's.
pub fn deadline_rows(
    view: &NodeView,
    now_ms: i64,
    bucket_ms: i64,
) -> Option<AHashMap<String, DeadlineEntry>> {
    let roster = view.fresh_roster(now_ms)?;
    Some(
        roster
            .iter()
            .filter_map(|s| {
                let expires = s.expires_at_ms?;
                Some((
                    s.sandbox_id.clone(),
                    DeadlineEntry {
                        tenancy: s.tenancy,
                        execution: s.execution.map(|e| e.to_string()).unwrap_or_default(),
                        state: s.state.as_str().to_owned(),
                        expiry_bucket_ms: bucket(expires, bucket_ms),
                    },
                ))
            })
            .collect(),
    )
}

/// Writes contacts under the tenure's fence, a batch at a time; answers the nodes whose contact
/// was not taken.
pub(super) async fn write_contacts<P: Ports>(
    ctx: &Context<P>,
    held: Held,
    contacts: &[(NodeIdentity, i64)],
) -> BTreeSet<NodeIdentity> {
    let mut refused = BTreeSet::new();
    for batch in contacts.chunks(CONTACTS_MAX) {
        let request = NodeContacts {
            cell_id: ctx.tenure.cell_id().to_owned(),
            fence: held.fence,
            contacts: batch
                .iter()
                .map(|(node, observed_at)| NodeContact {
                    instance: node.key(),
                    observed_at: *observed_at,
                })
                .collect(),
        };
        match ctx.store.record_contacts(&request).await {
            Ok(answer) => refused.extend(answer.not_admitted.iter().map(NodeIdentity::of_key)),
            Err(error) => {
                ctx.metrics.call_failures_total.with(Target::Store).inc();
                tracing::debug!(nodes = batch.len(), %error, "a write of contacts failed");
                refused.extend(batch.iter().map(|(node, _)| node.clone()));
            }
        }
    }
    refused
}

/// Writes the contacts that moved since the last pass, a batch at a time. A node whose contact the
/// store did not take has none, and gets no deadlines.
async fn contacts<P: Ports>(
    ctx: &Context<P>,
    views: &[NodeView],
    memory: &mut ContactMemory,
    held: Held,
) -> Result<()> {
    let new: Vec<(NodeIdentity, i64)> = views
        .iter()
        .filter_map(|view| Some((view.node.clone(), view.last_frame_ms?)))
        .filter(|(node, observed)| memory.written.get(node) != Some(observed))
        .collect();
    // Until the store answers, nobody knows which of them it holds.
    for (node, _) in &new {
        memory.written.remove(node);
    }
    let refused = write_contacts(ctx, held, &new).await;
    let taken = new.into_iter().filter(|(node, _)| !refused.contains(node));
    memory.written.extend(taken);
    Ok(())
}

/// Mirrors the deadlines of the nodes whose rosters changed.
async fn deadlines<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    views: &[NodeView],
    memory: &mut ContactMemory,
    held: Held,
) -> Result<()> {
    if memory.after.is_none()
        && memory.passes.is_multiple_of(TEND_EVERY)
        && tend_mirror(ctx, registry, held).await
    {
        // The hashes it lost are written whole again by the next sync of their node.
        memory.mirrored.clear();
    }
    let now_ms = ctx.now_ms();
    let interval = ctx.settings.snapshot_interval.as_millis();
    let bucket_ms = i64::try_from(interval).unwrap_or(30_000);
    let ContactMemory {
        written,
        mirrored,
        after,
        ..
    } = memory;
    let changed = |view: &&NodeView| {
        let is_mirrored = view.roster.as_ref().is_some_and(|roster| {
            (mirrored.get(&view.node)).is_some_and(|known| Arc::ptr_eq(known, roster))
        });
        written.contains_key(&view.node) && !is_mirrored
    };
    let mut owed: Vec<&NodeView> = views.iter().filter(changed).collect();
    owed.sort_by(|a, b| a.node.cmp(&b.node));
    if let Some(last) = after.as_ref() {
        let behind = owed.partition_point(|view| view.node <= *last);
        owed.rotate_left(behind);
    }
    let failures = AtomicU32::new(0);
    let mut syncs = Vec::with_capacity(owed.len());
    for view in owed {
        let failures = &failures;
        syncs.push(async move {
            let is_cut_off = failures.load(Ordering::Relaxed) >= REDIS_FAILURES;
            if is_cut_off || !ctx.tenure.holds_fence(held.fence) {
                return (view, false);
            }
            let Some(rows) = deadline_rows(view, now_ms, bucket_ms) else {
                return (view, false);
            };
            let instance = view.node.instance_uid.to_string();
            let synced = ctx
                .deadlines
                .sync(&view.node.node_id, &instance, held.fence, &rows)
                .await;
            match synced {
                Ok(synced) => (view, synced.applied),
                Err(error) => {
                    failures.fetch_add(1, Ordering::Relaxed);
                    ctx.metrics.call_failures_total.with(Target::Redis).inc();
                    tracing::debug!(node = %view.node.node_id, error = %error, "a deadline sync failed");
                    (view, false)
                }
            }
        });
    }
    each(syncs, STEP_CONCURRENCY, |(view, is_applied)| {
        // Where the time runs out, the next pass goes on here.
        *after = Some(view.node.clone());
        if let Some(roster) = view.roster.as_ref().filter(|_| is_applied) {
            mirrored.insert(view.node.clone(), Arc::clone(roster));
        }
    })
    .await;
    *after = None;
    Ok(())
}

/// Finds the hashes that the store lost, which this pass then writes again, and deletes those of
/// incarnations the registry no longer admits: the reap reads the deadlines of admitted ones only.
/// Answers whether some were lost.
async fn tend_mirror<P: Ports>(ctx: &Context<P>, registry: &Registry, held: Held) -> bool {
    let tended = async {
        let lost = ctx.deadlines.check().await?;
        let admitted = registry.admitted_records();
        let keep = admitted.map(|record| {
            let instance = &record.instance;
            (instance.node_id.as_str(), instance.instance_uid.to_string())
        });
        let retired = ctx.deadlines.retire(held.fence, keep).await?;
        Ok::<_, agentrun_cp_derived::DerivedError>((lost, retired))
    };
    match tended.await {
        Ok((0, 0)) => false,
        Ok((lost, retired)) => {
            tracing::info!(
                lost,
                retired,
                "deadline hashes are written again or deleted"
            );
            lost > 0
        }
        Err(error) => {
            ctx.metrics.call_failures_total.with(Target::Redis).inc();
            tracing::debug!(%error, "the deadline hashes were not checked");
            false
        }
    }
}

#[cfg(test)]
#[path = "contact.test.rs"]
mod tests;
