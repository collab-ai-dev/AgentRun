//! The round of the moves: what asks API servers to start sandboxes elsewhere. Those starts take
//! seconds each, so the round is apart from the one that judges nodes and settles resumes.

use std::sync::Arc;
use std::time::Duration;

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::master::{Remembered, Round, RoundFacts, evacuation, handoffs, replicas};
use crate::metrics::Step;

/// The time of each step.
const BUDGET: Duration = Duration::from_secs(15);

#[derive(Debug, Default)]
struct Memory {
    replicas: replicas::ReplicaMemory,
    handoffs: handoffs::HandoffMemory,
    evacuation: evacuation::EvacuationMemory,
}

/// The round of the moves of one process.
pub struct MoveRound<P: Ports> {
    ctx: Arc<Context<P>>,
    memory: tokio::sync::Mutex<Remembered<Memory>>,
}

impl<P: Ports> std::fmt::Debug for MoveRound<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MoveRound").finish_non_exhaustive()
    }
}

impl<P: Ports> MoveRound<P> {
    /// The round of `ctx`.
    pub fn new(ctx: Arc<Context<P>>) -> Self {
        MoveRound {
            ctx,
            memory: tokio::sync::Mutex::default(),
        }
    }

    /// One round, while the tenure is held. A worker without a migrator's token does nothing.
    pub async fn round(&self) -> Result<()> {
        let ctx = &*self.ctx;
        let round = Round::begin(ctx)?;
        let held = round.held;
        let Some(migrator) = &ctx.migrator else {
            return Ok(());
        };
        let mut memory = self.memory.lock().await;
        let (memory, _) = memory.under(held.fence);
        let registry = round.registry().await?;
        let body = replicas::run(ctx, migrator, &registry, &mut memory.replicas, held);
        round.step(Step::Replicas, BUDGET, body).await?;
        let body = handoffs::run(ctx, migrator, &mut memory.handoffs, held);
        round.step(Step::Handoffs, BUDGET, body).await?;
        let facts = RoundFacts::of(ctx);
        let seen = (&*registry, &facts);
        let body = evacuation::run(ctx, migrator, seen, &mut memory.evacuation, held);
        round.step(Step::Evacuations, BUDGET, body).await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "moves.test.rs"]
mod tests;
