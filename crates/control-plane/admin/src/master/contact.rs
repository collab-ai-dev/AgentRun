//! Contact and deadlines: at most once per snapshot interval, write each node's last contact to
//! the store under the tenure's fence, then its sandbox expiry rows to the deadline mirror. The
//! contact goes first, so the mirror never holds what the store's contact does not back.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use agentrun_cp_derived::DeadlineEntry;
use agentrun_cp_derived::deadlines::bucket;
use agentrun_internal_api::models::{NodeContact, NodeContacts};
use ahash::AHashMap;

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::{FactView, NodeIdentity, NodeView};
use crate::metrics::Target;
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// The nodes one contact call names at most.
pub(super) const CONTACTS_MAX: usize = 1_024;

/// The passes of which one also looks after the mirror's hashes.
const TEND_EVERY: u32 = 10;

/// What the step remembers between rounds.
#[derive(Debug, Default)]
pub struct ContactMemory {
    last_run: Option<Duration>,
    passes: u32,
    written: BTreeMap<NodeIdentity, i64>,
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

/// One step.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    memory: &mut ContactMemory,
    held: Held,
) -> Result<()> {
    let now = ctx.clock.monotonic();
    let interval = ctx.settings.snapshot_interval;
    if memory
        .last_run
        .is_some_and(|last| now.saturating_sub(last) < interval)
    {
        return Ok(());
    }
    memory.last_run = Some(now);
    memory.passes = memory.passes.wrapping_add(1);
    if memory.passes.is_multiple_of(TEND_EVERY) {
        tend_mirror(ctx, registry, held).await;
    }
    let now_ms = ctx.now_ms();
    let bucket_ms = i64::try_from(interval.as_millis()).unwrap_or(30_000);
    let mut views = ctx.facts.views();
    views.retain(|view| {
        let record = registry.get_identity(&view.node);
        view.verified && record.is_some_and(|record| record.admitted)
    });
    // One write for the round's new contacts. A node whose contact the store did not take gets
    // no deadline write.
    let new: Vec<(NodeIdentity, i64)> = views
        .iter()
        .filter_map(|view| Some((view.node.clone(), view.last_frame_ms?)))
        .filter(|(node, observed)| memory.written.get(node) != Some(observed))
        .collect();
    let refused = write_contacts(ctx, held, &new).await;
    for (node, observed) in new {
        if !refused.contains(&node) {
            memory.written.insert(node, observed);
        }
    }
    for view in views {
        if refused.contains(&view.node) {
            continue;
        }
        let Some(rows) = deadline_rows(&view, now_ms, bucket_ms) else {
            continue;
        };
        let instance = view.node.instance_uid.to_string();
        if let Err(error) = ctx
            .deadlines
            .sync(&view.node.node_id, &instance, held.fence, &rows)
            .await
        {
            ctx.metrics.call_failures_total.with(Target::Redis).inc();
            tracing::debug!(node = %view.node.node_id, error = %error, "a deadline sync failed");
        }
    }
    memory
        .written
        .retain(|node, _| registry.get_identity(node).is_some_and(|r| r.admitted));
    Ok(())
}

/// Finds the hashes that the store lost, which this pass then writes again, and deletes those of
/// incarnations the registry no longer admits: the reap reads the deadlines of admitted ones only.
async fn tend_mirror<P: Ports>(ctx: &Context<P>, registry: &Registry, held: Held) {
    let tended = async {
        let lost = ctx.deadlines.check().await?;
        let admitted = registry.admitted_records();
        let keep = admitted.iter().map(|record| {
            let instance = &record.instance;
            (instance.node_id.as_str(), instance.instance_uid.to_string())
        });
        let retired = ctx.deadlines.retire(held.fence, keep).await?;
        Ok::<_, agentrun_cp_derived::DerivedError>((lost, retired))
    };
    match tended.await {
        Ok((0, 0)) => {}
        Ok((lost, retired)) => {
            tracing::info!(
                lost,
                retired,
                "deadline hashes are written again or deleted"
            );
        }
        Err(error) => {
            ctx.metrics.call_failures_total.with(Target::Redis).inc();
            tracing::debug!(%error, "the deadline hashes were not checked");
        }
    }
}

#[cfg(test)]
#[path = "contact.test.rs"]
mod tests;
