//! The handoff round: for each handoff whose recovery is unfinished and whose current attempt has
//! waited 10 s, ask an API server to advance the migration. The API server holds what placing a
//! restore needs, so the worker decides nothing about where a sandbox goes.
//!
//! An attempt's wait counts from when the store assigned it. A recovery with no attempt under way
//! waits for nobody: its guest is stopped everywhere, and it is advanced at once.
//!
//! A migration that is open for 30 s without a committed handoff is advanced too: the API server
//! that accepted it may be gone, and the one that is asked then starts it again. One that goes on
//! joins the start under way.
//!
//! The ones that were asked for longest ago go first, so a round whose time runs out leaves those
//! that the next round begins with.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_internal_api::models::{
    HandoffRecovery, InternalOperationView, OperationKind, SandboxAnchor,
};
use parking_lot::Mutex;

use crate::api::MigratorApi;
use crate::context::{Context, Ports};
use crate::error::Result;
use crate::join::each;
use crate::master::{STEP_CONCURRENCY, call};
use crate::store::StoreApi;
use crate::tenure::Held;

/// How long an attempt waits before the round advances it.
pub const WAIT_MS: i64 = 10_000;

/// How long a migration is open before one without a handoff is advanced, and between two times.
pub const START_WAIT_MS: i64 = 30_000;

/// Recoveries one page reads.
pub const PAGE: u32 = 256;

/// Pages one round reads at most.
pub const PAGES: usize = 16;

/// When this process last had each attempt advanced: one that goes on is not asked for again in
/// each round.
#[derive(Debug, Default)]
pub struct HandoffMemory {
    advanced: BTreeMap<String, (usize, i64)>,
}

impl HandoffMemory {
    /// Whether the current attempt of `recovery` has waited long enough at `now_ms`.
    pub fn due(&self, recovery: &HandoffRecovery, now_ms: i64) -> bool {
        let assigned_at = match &recovery.anchor {
            SandboxAnchor::ActiveAnchor(anchor) => anchor.pending.as_ref().map(|p| p.assigned_at),
            _ => None,
        };
        let advanced = self.advanced.get(&recovery.sandbox_id);
        let advanced = advanced.filter(|(attempt, _)| *attempt == recovery.attempts.len());
        [assigned_at, advanced.map(|(_, at)| *at)]
            .into_iter()
            .flatten()
            .all(|since| now_ms.saturating_sub(since) >= WAIT_MS)
    }

    /// Whether the start of a migration of `sandbox_id`, open since `created_at`, is to be looked
    /// at.
    fn start_due(&self, sandbox_id: &str, created_at: i64, now_ms: i64) -> bool {
        [Some(created_at), self.last(sandbox_id)]
            .into_iter()
            .flatten()
            .all(|since| now_ms.saturating_sub(since) >= START_WAIT_MS)
    }

    /// When the recovery of `sandbox_id` was last asked for; none goes before all.
    fn last(&self, sandbox_id: &str) -> Option<i64> {
        self.advanced.get(sandbox_id).map(|(_, at)| *at)
    }

    /// Restarts the wait of an advanced recovery.
    pub fn advanced(&mut self, sandbox_id: &str, attempt: usize, now_ms: i64) {
        self.advanced
            .insert(sandbox_id.to_owned(), (attempt, now_ms));
    }

    /// Forgets recoveries that are no longer listed.
    pub fn keep_only(&mut self, listed: &BTreeSet<String>) {
        self.advanced.retain(|id, _| listed.contains(id));
    }
}

/// The handoffs of the cell that are not finished. `None` where they were not all read.
pub async fn unfinished<P: Ports>(ctx: &Context<P>) -> Option<Vec<HandoffRecovery>> {
    let mut all = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..PAGES {
        match ctx.store.handoffs(after.as_deref(), PAGE).await {
            Ok(page) => {
                all.extend(page.recoveries);
                after = page.next;
            }
            Err(error) => {
                tracing::debug!(%error, "the unfinished handoffs were not read");
                return None;
            }
        }
        if after.is_none() {
            return Some(all);
        }
    }
    None
}

/// The open migrations of the cell. `None` where they were not all read.
pub async fn open_migrations<P: Ports>(ctx: &Context<P>) -> Option<Vec<InternalOperationView>> {
    let mut open = Vec::new();
    let mut after = 0;
    loop {
        let page = ctx
            .store
            .pending_operations(&[OperationKind::Migrate], after, PAGE)
            .await;
        match page {
            Ok(page) => {
                open.extend(page.events.into_iter().map(|event| event.operation));
                match page.next {
                    Some(next) => after = next,
                    None => return Some(open),
                }
            }
            Err(error) => {
                tracing::debug!(%error, "the open migrations were not read");
                return None;
            }
        }
    }
}

/// One step; answers the migrations advanced.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    migrator: &P::Migrator,
    memory: &mut HandoffMemory,
    held: Held,
) -> Result<usize> {
    let now = ctx.now_ms();
    let mut after: Option<String> = None;
    let mut listed = BTreeSet::new();
    let mut due = Vec::new();
    for _ in 0..PAGES {
        if !ctx.tenure.holds_fence(held.fence) {
            return Ok(0);
        }
        let page = ctx
            .store
            .handoffs(after.as_deref(), PAGE)
            .await
            .map_err(call("read handoffs"))?;
        for recovery in &page.recoveries {
            listed.insert(recovery.sandbox_id.clone());
            if memory.due(recovery, now) {
                let attempt = recovery.attempts.len();
                due.push((recovery.sandbox_id.clone(), attempt, recovery.migration_id));
            }
        }
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    // What was not read may still be there, and its handoff may have committed.
    if after.is_none() {
        for operation in open_migrations(ctx).await.unwrap_or_default() {
            let Some(sandbox) = operation.sandbox_id else {
                continue;
            };
            if listed.insert(sandbox.clone())
                && memory.start_due(&sandbox, operation.created_at, now)
            {
                due.push((sandbox, 0, operation.operation_id));
            }
        }
        memory.keep_only(&listed);
    }
    due.sort_by_key(|(sandbox_id, ..)| memory.last(sandbox_id));
    let memory = Mutex::new(memory);
    let mut calls = Vec::with_capacity(due.len());
    for (sandbox_id, attempt, id) in due {
        let memory = &memory;
        calls.push(async move {
            if !ctx.tenure.holds_fence(held.fence) {
                return false;
            }
            // Its wait begins again also after a refusal: no node has room, or the server that was
            // asked cannot tell.
            memory.lock().advanced(&sandbox_id, attempt, ctx.now_ms());
            match migrator.advance(id).await {
                Ok(_) => true,
                Err(error) => {
                    tracing::debug!(sandbox_id, error = %error, "a handoff was not advanced");
                    false
                }
            }
        });
    }
    let mut advanced = 0;
    each(calls, STEP_CONCURRENCY, |is_advanced| {
        if is_advanced {
            advanced += 1;
            ctx.metrics.advances_total.inc();
        }
    })
    .await;
    Ok(advanced)
}

#[cfg(test)]
#[path = "handoffs.test.rs"]
mod tests;
