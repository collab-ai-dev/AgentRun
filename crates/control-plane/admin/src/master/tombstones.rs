//! Pruning: every prune interval, ask the store for a pass over what it keeps for a time (the
//! tombstones written more than the retention ago, and every other row past its own), and for
//! another while it finds more than it may drop, at most 16. The store reads its own clock.

use std::time::Duration;

use agentrun_internal_api::models::AnchorPruneRequest;

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::master::call;
use crate::store::StoreApi;
use crate::tenure::Held;

/// The rows of one kind that one batch drops at most.
pub const BATCH: u32 = 1024;

/// Batches one prune sends at most.
pub const BATCHES: usize = 16;

/// What the step remembers between rounds.
#[derive(Debug, Default)]
pub struct PruneMemory {
    last: Option<Duration>,
}

/// One step; answers the tombstones dropped.
pub async fn run<P: Ports>(ctx: &Context<P>, memory: &mut PruneMemory, held: Held) -> Result<u64> {
    let now = ctx.clock.monotonic();
    if memory
        .last
        .is_some_and(|last| now.saturating_sub(last) < ctx.settings.tombstone_prune_interval)
    {
        return Ok(0);
    }
    memory.last = Some(now);
    let request = AnchorPruneRequest {
        retention_secs: ctx.settings.tombstone_retention.as_secs(),
        limit: BATCH,
    };
    let mut pruned = 0;
    for _ in 0..BATCHES {
        if !ctx.tenure.holds_fence(held.fence) {
            break;
        }
        let answer = ctx
            .store
            .prune(&request)
            .await
            .map_err(call("prune tombstones"))?;
        pruned += answer.pruned;
        if !answer.more {
            break;
        }
    }
    Ok(pruned)
}

#[cfg(test)]
#[path = "tombstones.test.rs"]
mod tests;
