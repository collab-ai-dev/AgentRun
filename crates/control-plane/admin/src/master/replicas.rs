//! Replica restores: a replicated sandbox's anchor holds its latest replica. The holder restores
//! the replicated sandboxes whose owner's incarnation is **withdrawn**: it reads them through the
//! store's owner index (pages of 256) and asks an API server to restore each, 16 at once and 64 a
//! round. The store admits such a resume only while the owner's incarnation is withdrawn, so this
//! round never gives a run a second owner; a node that is only silent is not withdrawn.

use agentrun_internal_api::models::SandboxAnchor;

use crate::api::MigratorApi;
use crate::context::{Context, Ports};
use crate::error::Result;
use crate::join::join_chunked;
use crate::master::{STEP_CONCURRENCY, call};
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Replicated anchors one page reads.
pub const PAGE: u32 = 256;

/// Restores one round asks at most.
pub const PER_ROUND: usize = 64;

/// One step; answers the restores the API servers accepted.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    migrator: &P::Migrator,
    registry: &Registry,
    held: Held,
) -> Result<usize> {
    let mut wanted: Vec<String> = Vec::new();
    'nodes: for record in registry.withdrawn_records() {
        let mut after: Option<String> = None;
        loop {
            if wanted.len() >= PER_ROUND || !ctx.tenure.holds_fence(held.fence) {
                break 'nodes;
            }
            let page = ctx
                .store
                .replicated_anchors(
                    &record.instance.node_id,
                    record.instance.instance_uid,
                    after.as_deref(),
                    PAGE,
                )
                .await
                .map_err(call("read replicated anchors"))?;
            let short = page.anchors.len() < PAGE as usize;
            for anchor in &page.anchors {
                if let SandboxAnchor::ActiveAnchor(a) = anchor
                    && a.replica.is_some()
                    && a.owner == record.instance
                    && wanted.len() < PER_ROUND
                {
                    wanted.push(a.sandbox_id.clone());
                }
            }
            after = page.anchors.last().map(|a| match a {
                SandboxAnchor::ActiveAnchor(a) => a.sandbox_id.clone(),
                SandboxAnchor::ArchivedAnchor(a) => a.sandbox_id.clone(),
                SandboxAnchor::DeletedAnchor(a) => a.sandbox_id.clone(),
            });
            if short || after.is_none() {
                break;
            }
        }
    }
    let mut calls = Vec::with_capacity(wanted.len());
    for id in &wanted {
        calls.push(migrator.recover(id));
    }
    let results = join_chunked(calls, STEP_CONCURRENCY).await;
    let mut accepted = 0;
    for (id, result) in wanted.iter().zip(results) {
        match result {
            Ok(()) => {
                accepted += 1;
                ctx.metrics.recoveries_total.inc();
            }
            Err(error) => {
                tracing::debug!(sandbox_id = %id, error = %error, "a replica restore was not accepted")
            }
        }
    }
    Ok(accepted)
}

#[cfg(test)]
#[path = "replicas.test.rs"]
mod tests;
