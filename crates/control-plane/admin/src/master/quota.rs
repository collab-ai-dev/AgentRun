//! Quota reconciliation, every quota interval, by the tenure holder only:
//!
//! 1. Take the tenants with an approximate quota from the policy snapshot; without one, write
//!    nothing.
//! 2. Take the admitted incarnations from the registry.
//! 3. Keep those whose stream here delivered its inventory, a report and a roster reset, and
//!    spoke within three beats.
//! 4. Write nothing when that set is empty: seeing nothing is not a count of zero.
//! 5. Count unique sandboxes per tenant: every sandbox in the live rosters, plus archived
//!    anchors, less deleted anchors. The store is asked about the runs that moved once or are on
//!    their way out; no other can have such an anchor for longer than a beat. The rosters are read
//!    again behind the store's answers: what the round read as it began may be many seconds old,
//!    and each sandbox started since would lose its charge.
//! 6. Write the count of each of those tenants under the tenure fence, zeros included: a tenant
//!    whose sandboxes all ended between two rounds appears in no roster, and its counter is what
//!    refuses its next create. A node that is admitted and not live holds nothing.
//!
//! A roster entry whose tenant differs from the tenant its sandbox ID encodes fails the round.
//!
//! A round that was due and wrote nothing is counted by why. The first of a row is logged, and so
//! is the one that ends the row.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_internal_api::models::{AnchorStateQuery, QuotaMode};

use crate::context::{Context, Ports};
use crate::error::{AdminError, MalformedSnafu, Result};
use crate::facts::{FactView, RosterSandbox, RosterState};
use crate::join::join_limited;
use crate::master::{Policies, call};
use crate::metrics::{AdminMetrics, QuotaFailure};
use crate::quota::QuotaSink;
use crate::registry::Registry;
use crate::store::StoreApi;
use crate::tenure::Held;

/// Sandbox IDs one anchor state query names at most.
pub const STATE_QUERY: usize = 1024;

/// Anchor state queries sent at once.
const QUERIES: usize = 4;

/// The time of one round, below the step's own, so that one that runs out is counted by its
/// reason.
const WITHIN: Duration = Duration::from_millis(4_500);

/// Whether a run that a roster names may be archived or ended elsewhere: one that moved once, or
/// one that is on its way out.
fn may_have_left(s: &RosterSandbox) -> bool {
    let stays = matches!(
        s.state,
        RosterState::Creating
            | RosterState::Running
            | RosterState::Snapshotting
            | RosterState::Forking
            | RosterState::RollingBack
            | RosterState::Warm
    );
    s.tenancy > 0 || !stays
}

/// What the step remembers between rounds.
#[derive(Debug, Default)]
pub struct QuotaMemory {
    last: Option<Duration>,
    /// Why the last round that was due wrote nothing.
    failing: Option<QuotaFailure>,
}

impl QuotaMemory {
    /// Counts a round that ended as `failure` says; whether it is told, for it is unlike the last.
    fn ended(&mut self, metrics: &AdminMetrics, failure: Option<QuotaFailure>) -> bool {
        match failure {
            Some(why) => metrics.quota_rounds_failed_total.with(why).inc(),
            None => metrics.quota_reconciles_total.inc(),
        }
        std::mem::replace(&mut self.failing, failure) != failure
    }
}

/// A round that wrote nothing.
struct Failure {
    why: QuotaFailure,
    error: Option<AdminError>,
}

impl Failure {
    fn plain(why: QuotaFailure) -> Self {
        Failure { why, error: None }
    }

    fn of(why: QuotaFailure) -> impl Fn(AdminError) -> Self {
        move |error| Failure {
            why,
            error: Some(error),
        }
    }
}

/// The roster sandboxes of the live admitted streams, by sandbox ID; `None` with no live stream.
pub fn live_rosters<'a>(
    registry: &Registry,
    views: &'a [crate::facts::NodeView],
    now_ms: i64,
) -> Option<BTreeMap<&'a str, &'a RosterSandbox>> {
    let mut live = false;
    let mut out = BTreeMap::new();
    for view in views {
        let admitted = registry
            .get_identity(&view.node)
            .is_some_and(|r| r.admitted);
        let Some(roster) = view.fresh_roster(now_ms).filter(|_| admitted) else {
            continue;
        };
        live = true;
        for s in roster {
            out.insert(s.sandbox_id.as_str(), s);
        }
    }
    live.then_some(out)
}

/// Checks that each entry's tenant is the one its ID encodes.
pub fn check_tenants(roster: &BTreeMap<&str, &RosterSandbox>) -> Result<()> {
    for (id, s) in roster {
        let encoded = SandboxId::parse(id).map(|i| i.tenant().to_string());
        if encoded.as_deref().ok() != Some(s.tenant_id.as_str()) {
            return MalformedSnafu {
                what: "a roster entry",
                reason: format!("{id} is reported for tenant {}", s.tenant_id),
            }
            .fail();
        }
    }
    Ok(())
}

/// The counts to write: for each `approximate` tenant its live roster sandboxes neither archived
/// nor ended, plus its archived anchors, zero where it has none.
pub fn counts(
    approximate: &BTreeSet<&str>,
    roster: &BTreeMap<&str, &RosterSandbox>,
    archived: &BTreeSet<String>,
    ended: &BTreeSet<String>,
    archived_counts: &BTreeMap<String, u64>,
) -> BTreeMap<String, u64> {
    let mut out: BTreeMap<String, u64> = approximate
        .iter()
        .map(|tenant| ((*tenant).to_owned(), 0))
        .collect();
    for (id, s) in roster {
        if archived.contains(*id) || ended.contains(*id) {
            continue;
        }
        if let Some(count) = out.get_mut(&s.tenant_id) {
            *count += 1;
        }
    }
    for (tenant, n) in archived_counts {
        if let Some(count) = out.get_mut(tenant) {
            *count += n;
        }
    }
    out
}

/// How long the written counts are believed: two intervals, and never under a minute, so one round
/// that is late or lost does not turn a counter into one nobody maintains.
fn trusted_ms<P: Ports>(ctx: &Context<P>) -> i64 {
    let interval = ctx.settings.quota_reconcile_interval;
    i64::try_from((interval * 2).as_millis())
        .unwrap_or(i64::MAX)
        .max(60_000)
}

/// One step.
pub async fn run<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    policies: &Policies,
    memory: &mut QuotaMemory,
    held: Held,
) -> Result<()> {
    let now = ctx.clock.monotonic();
    if memory
        .last
        .is_some_and(|last| now.saturating_sub(last) < ctx.settings.quota_reconcile_interval)
    {
        return Ok(());
    }
    let counted = round(ctx, registry, policies, memory, held, now);
    let counted = tokio::time::timeout(WITHIN, counted).await;
    match counted.unwrap_or_else(|_| Err(Failure::plain(QuotaFailure::Time))) {
        Ok(false) => {}
        Ok(true) => {
            if memory.ended(ctx.metrics, None) {
                tracing::info!("the tenants' quota counters are written again");
            }
        }
        Err(Failure { why, error }) => {
            if memory.ended(ctx.metrics, Some(why)) {
                let error = error.map(|error| error.to_string());
                tracing::warn!(?why, error, "no quota counter was written");
            }
        }
    }
    Ok(())
}

/// Counts and writes; `false` where there was nobody to count or the tenure ended meanwhile.
async fn round<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    policies: &Policies,
    memory: &mut QuotaMemory,
    held: Held,
    now: Duration,
) -> std::result::Result<bool, Failure> {
    let snapshot = policies
        .get()
        .ok_or_else(|| Failure::plain(QuotaFailure::Policies))?;
    let approximate: BTreeSet<&str> = snapshot
        .policies
        .iter()
        .filter(|p| p.quota_mode == QuotaMode::Approx)
        .map(|p| p.tenant_id.as_str())
        .collect();
    memory.last = Some(now);
    if approximate.is_empty() {
        return Ok(false);
    }
    let views = ctx.facts.views();
    let roster = live_rosters(registry, &views, ctx.now_ms())
        .ok_or_else(|| Failure::plain(QuotaFailure::Facts))?;
    let mut archived = BTreeSet::new();
    let mut ended = BTreeSet::new();
    // Only a sandbox that moved, or one on its way out of the node, can be archived or ended
    // while a roster names it: most of them are neither, and are not asked for.
    let ids: Vec<&str> = roster
        .iter()
        .filter(|(_, s)| may_have_left(s))
        .map(|(id, _)| *id)
        .collect();
    let mut queries = Vec::new();
    for chunk in ids.chunks(STATE_QUERY) {
        let sandbox_ids = chunk.iter().map(|s| (*s).to_owned()).collect();
        let query = AnchorStateQuery { sandbox_ids };
        queries.push(async move { ctx.store.anchor_states(&query).await });
    }
    for states in join_limited(queries, QUERIES).await {
        let states = states
            .map_err(call("read anchor states"))
            .map_err(Failure::of(QuotaFailure::Store))?;
        archived.extend(states.archived);
        ended.extend(states.ended);
    }
    let archived_counts: BTreeMap<String, u64> = ctx
        .store
        .archived_counts()
        .await
        .map_err(call("read archived counts"))
        .map_err(Failure::of(QuotaFailure::Store))?
        .tenants
        .into_iter()
        .map(|t| (t.tenant_id, t.archived))
        .collect();
    // The store took its time: what the counters are given is what the nodes say now.
    let views = ctx.facts.views();
    let roster = live_rosters(registry, &views, ctx.now_ms())
        .ok_or_else(|| Failure::plain(QuotaFailure::Facts))?;
    check_tenants(&roster).map_err(Failure::of(QuotaFailure::Roster))?;
    let out = counts(&approximate, &roster, &archived, &ended, &archived_counts);
    if !ctx.tenure.holds_fence(held.fence) {
        return Ok(false);
    }
    match ctx
        .quota
        .reconcile(&out, held.fence, held.lease_until_ms, trusted_ms(ctx))
        .await
    {
        Ok(true) => Ok(true),
        Ok(false) => Err(Failure::plain(QuotaFailure::Fence)),
        Err(error) => {
            tracing::debug!(%error, "the quota counters were not written");
            Err(Failure::plain(QuotaFailure::Redis))
        }
    }
}

#[cfg(test)]
#[path = "quota.test.rs"]
mod tests;
