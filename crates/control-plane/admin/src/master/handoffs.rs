//! The handoff round: for each handoff whose recovery is unfinished and whose current attempt has
//! waited 10 s, ask an API server to advance the migration. The API server holds what placing a
//! restore needs, so the worker decides nothing about where a sandbox goes.
//!
//! The recovery row does not say when its attempt was assigned, so the round counts an attempt's
//! wait from when this process first saw it.

use std::collections::BTreeMap;

use agentrun_internal_api::models::HandoffRecovery;

use crate::api::MigratorApi;
use crate::context::{Context, Ports};
use crate::error::Result;
use crate::join::join_chunked;
use crate::master::{STEP_CONCURRENCY, call};
use crate::store::StoreApi;
use crate::tenure::Held;

/// How long an attempt waits before the round advances it.
pub const WAIT_MS: i64 = 10_000;

/// Recoveries one page reads.
pub const PAGE: u32 = 256;

/// Pages one round reads at most.
pub const PAGES: usize = 16;

/// When this process first saw each recovery at its current attempt.
#[derive(Debug, Default)]
pub struct HandoffMemory {
    seen: BTreeMap<String, (usize, i64)>,
}

impl HandoffMemory {
    /// Whether `recovery` has waited long enough at `now_ms`; records a new attempt.
    pub fn due(&mut self, recovery: &HandoffRecovery, now_ms: i64) -> bool {
        let attempt = recovery.attempts.len();
        let entry = self
            .seen
            .entry(recovery.sandbox_id.clone())
            .or_insert((attempt, now_ms));
        if entry.0 != attempt {
            *entry = (attempt, now_ms);
        }
        now_ms.saturating_sub(entry.1) >= WAIT_MS
    }

    /// Restarts the wait of an advanced recovery.
    pub fn advanced(&mut self, sandbox_id: &str, now_ms: i64) {
        if let Some(entry) = self.seen.get_mut(sandbox_id) {
            entry.1 = now_ms;
        }
    }

    /// Forgets recoveries that are no longer listed.
    pub fn keep_only(&mut self, listed: &[String]) {
        self.seen.retain(|id, _| listed.contains(id));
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
    let mut listed = Vec::new();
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
            listed.push(recovery.sandbox_id.clone());
            if memory.due(recovery, now) {
                due.push((recovery.sandbox_id.clone(), recovery.migration_id));
            }
        }
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    memory.keep_only(&listed);
    let mut calls = Vec::with_capacity(due.len());
    for (_, id) in &due {
        calls.push(migrator.advance(*id));
    }
    let results = join_chunked(calls, STEP_CONCURRENCY).await;
    let mut advanced = 0;
    for ((sandbox_id, _), result) in due.iter().zip(results) {
        match result {
            Ok(_) => {
                advanced += 1;
                memory.advanced(sandbox_id, now);
                ctx.metrics.advances_total.inc();
            }
            Err(error) => tracing::debug!(sandbox_id, error = %error, "a handoff was not advanced"),
        }
    }
    Ok(advanced)
}

#[cfg(test)]
#[path = "handoffs.test.rs"]
mod tests;
