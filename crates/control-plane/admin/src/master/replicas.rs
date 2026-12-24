//! Replica restores: a replicated sandbox's anchor holds its latest replica. The holder restores
//! the replicated sandboxes whose owner's incarnation is **withdrawn**: it reads them through the
//! store's owner index (pages of 256) and asks an API server to restore each, 16 at once and 64 a
//! round. The store admits such a resume only while the owner's incarnation is withdrawn, so this
//! round never gives a run a second owner; a node that is only silent is not withdrawn.
//!
//! One that cannot be restored holds up nobody: each round goes on behind the last sandbox that
//! was asked for, a refused one waits from 10 s doubling to 600 s, and the owners take turns. An
//! owner with nothing left is not read again under the tenure, for the store takes no replica of
//! a withdrawn incarnation.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_internal_api::models::{InternalErrorCode, SandboxAnchor};
use parking_lot::Mutex;

use crate::api::MigratorApi;
use crate::context::{Context, Ports};
use crate::error::{CallError, Result};
use crate::facts::NodeIdentity;
use crate::join::each;
use crate::master::{STEP_CONCURRENCY, call};
use crate::metrics::ReplicaRefusal;
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Replicated anchors one page reads.
pub const PAGE: u32 = 256;

/// Restores one round asks at most.
pub const PER_ROUND: usize = 64;

/// Pages of one owner that one round reads at most, where all on them wait.
const PAGES: usize = 4;

/// How long a refused restore waits: the first time, and at most.
pub const AGAIN_MS: (i64, i64) = (10_000, 600_000);

/// The refused restores that are remembered at most.
const REFUSED_MAX: usize = 4_096;

/// Where the reads of one withdrawn incarnation stand.
#[derive(Clone, Debug, Default)]
struct Owner {
    /// The last sandbox asked for, while there are some behind it.
    after: Option<String>,
    /// The sandboxes this pass over the owner's list read.
    listed: usize,
    /// The sandboxes that the last whole pass read.
    waiting: usize,
    is_drained: bool,
}

/// A restore that was refused.
#[derive(Clone, Copy, Debug)]
struct Refused {
    times: u32,
    again_at: i64,
}

/// What the step remembers.
#[derive(Debug, Default)]
pub struct ReplicaMemory {
    owners: BTreeMap<NodeIdentity, Owner>,
    refused: BTreeMap<String, Refused>,
    /// The owner that the last round came to last.
    last: Option<NodeIdentity>,
}

impl ReplicaMemory {
    fn waits(&self, sandbox_id: &str, now_ms: i64) -> bool {
        let refused = self.refused.get(sandbox_id);
        refused.is_some_and(|refused| refused.again_at > now_ms)
    }

    fn refuse(&mut self, sandbox_id: &str, now_ms: i64) {
        if self.refused.len() >= REFUSED_MAX && !self.refused.contains_key(sandbox_id) {
            let first = self
                .refused
                .iter()
                .min_by_key(|(_, refused)| refused.again_at);
            if let Some(first) = first.map(|(id, _)| id.clone()) {
                self.refused.remove(&first);
            }
        }
        let refused = self.refused.entry(sandbox_id.to_owned());
        let refused = refused.or_insert(Refused {
            times: 0,
            again_at: 0,
        });
        let pause = AGAIN_MS.0.saturating_mul(1 << refused.times.min(8));
        refused.times = refused.times.saturating_add(1);
        refused.again_at = now_ms.saturating_add(pause.min(AGAIN_MS.1));
    }
}

/// Why a restore was refused.
fn reason(error: &CallError) -> ReplicaRefusal {
    use InternalErrorCode as Code;
    match error.code() {
        None => ReplicaRefusal::Unanswered,
        Some(Code::CapacityUnavailable) => ReplicaRefusal::Capacity,
        Some(Code::ArtifactUnavailable | Code::SnapshotNotRestorable | Code::SnapshotNotReady) => {
            ReplicaRefusal::Artifact
        }
        Some(Code::QuotaExceeded | Code::Forbidden) => ReplicaRefusal::Tenant,
        Some(Code::LifecycleConflict | Code::AnchorSuperseded | Code::Restoring | Code::Gone) => {
            ReplicaRefusal::Conflict
        }
        Some(_) => ReplicaRefusal::Other,
    }
}

/// The restores one round asks for, each with its owner, and where each owner that was read
/// stands once they are asked for.
#[derive(Debug, Default)]
struct Wanted {
    restores: Vec<(NodeIdentity, String)>,
    owners: BTreeMap<NodeIdentity, Owner>,
}

async fn read<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    memory: &mut ReplicaMemory,
    held: Held,
) -> Result<Wanted> {
    let withdrawn = registry.withdrawn_records();
    let mut owners: Vec<NodeIdentity> = withdrawn.map(NodeIdentity::of).collect();
    let known: BTreeSet<&NodeIdentity> = owners.iter().collect();
    memory.owners.retain(|owner, _| known.contains(owner));
    if let Some(last) = &memory.last {
        let behind = owners.partition_point(|owner| owner <= last);
        owners.rotate_left(behind);
    }
    let now_ms = ctx.now_ms();
    let mut wanted = Wanted::default();
    for owner in owners {
        if wanted.restores.len() >= PER_ROUND || !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let mut at = memory.owners.get(&owner).cloned().unwrap_or_default();
        if at.is_drained {
            continue;
        }
        for _ in 0..PAGES {
            let page = ctx.store.replicated_anchors(
                &owner.node_id,
                owner.instance_uid,
                at.after.as_deref(),
                PAGE,
            );
            let page = page.await.map_err(call("read replicated anchors"))?;
            let is_first = at.after.is_none();
            let mut is_cut = false;
            for anchor in &page.anchors {
                let SandboxAnchor::ActiveAnchor(a) = anchor else {
                    continue;
                };
                if a.replica.is_none() || NodeIdentity::of_key(&a.owner) != owner {
                    continue;
                }
                if !memory.waits(&a.sandbox_id, now_ms) {
                    if wanted.restores.len() >= PER_ROUND {
                        is_cut = true;
                        break;
                    }
                    (wanted.restores).push((owner.clone(), a.sandbox_id.clone()));
                }
                at.listed += 1;
                at.after = Some(a.sandbox_id.clone());
            }
            if is_cut {
                break;
            }
            at.after = page.next;
            if at.after.is_none() {
                at.is_drained = is_first && page.anchors.is_empty();
                at.waiting = std::mem::take(&mut at.listed);
                break;
            }
        }
        // An owner that nothing is asked of is done with here; the others once they are asked.
        if (wanted.restores.last()).is_none_or(|(asked, _)| *asked != owner) {
            memory.last = Some(owner.clone());
            memory.owners.insert(owner, at);
        } else {
            wanted.owners.insert(owner, at);
        }
    }
    Ok(wanted)
}

/// One step; answers the restores the API servers accepted.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    migrator: &P::Migrator,
    registry: &Registry,
    memory: &mut ReplicaMemory,
    held: Held,
) -> Result<usize> {
    let wanted = read(ctx, registry, memory, held).await?;
    let mut accepted: BTreeMap<&NodeIdentity, usize> = BTreeMap::new();
    {
        let memory = Mutex::new(&mut *memory);
        let mut calls = Vec::with_capacity(wanted.restores.len());
        for (owner, id) in &wanted.restores {
            let memory = &memory;
            calls.push(async move {
                {
                    // Where the time runs out, the next round goes on behind this one.
                    let mut memory = memory.lock();
                    memory.last = Some(owner.clone());
                    let at = memory.owners.entry(owner.clone()).or_default();
                    at.after = Some(id.clone());
                }
                if !ctx.tenure.holds_fence(held.fence) {
                    return None;
                }
                let answer = migrator.recover(id).await;
                let mut memory = memory.lock();
                match answer {
                    Ok(()) => {
                        memory.refused.remove(id);
                        ctx.metrics.recoveries_total.inc();
                        Some(owner)
                    }
                    Err(error) => {
                        memory.refuse(id, ctx.now_ms());
                        (ctx.metrics.recoveries_refused_total).with(reason(&error)).inc();
                        tracing::info!(sandbox_id = %id, error = %error, "a replica restore was refused");
                        None
                    }
                }
            });
        }
        each(calls, STEP_CONCURRENCY, |owner| {
            if let Some(owner) = owner {
                *accepted.entry(owner).or_default() += 1;
            }
        })
        .await;
    }
    memory.owners.extend(wanted.owners);
    for (owner, count) in &accepted {
        if let Some(at) = memory.owners.get_mut(owner) {
            at.listed = at.listed.saturating_sub(*count);
            at.waiting = at.waiting.saturating_sub(*count);
        }
    }
    let waiting: usize = memory.owners.values().map(|owner| owner.waiting).sum();
    (ctx.metrics.replicas_waiting).set(i64::try_from(waiting).unwrap_or(i64::MAX));
    Ok(accepted.values().sum())
}

#[cfg(test)]
#[path = "replicas.test.rs"]
mod tests;
