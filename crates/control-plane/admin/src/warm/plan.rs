//! The warm controller's decisions, from memory and the facts, with no call:
//!
//! - **A shortfall** is created only once two consecutive rounds saw it.
//! - **A surplus** of reported stock is trimmed at once: it only ever means a duplicate.
//! - **A key at its full count whose oldest idle sandbox passed the renewal age** gets one
//!   replacement first; the surplus rule then trims the oldest once it is ready. At a quota limit
//!   the renewal is skipped: stock is never destroyed to be renewed.
//! - **Kills** go by ID only, from a fresh listing, ranked: never one an offer holds; from the
//!   node holding most of the key first; within a node the oldest first; one this controller just
//!   created last.
//! - **A failing create** backs its key off from 10 s, doubling to 600 s, with one probe create a
//!   window.
//! - **Ages** are the node's own, grown by the time since its report on the controller's clock; a
//!   node not heard from recently holds nothing.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_internal_api::models::WarmStockListed;

use crate::facts::NodeView;

/// A key's stock as the live nodes report it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyStock {
    /// Idle stock ready to take.
    pub ready: u64,
    /// Stock being built.
    pub creating: u64,
    /// The oldest ready stock's age now.
    pub oldest_age_secs: Option<u64>,
}

/// The stock of `(tenant, key)` across the live nodes at `now_ms`.
pub fn stock(views: &[NodeView], now_ms: i64, tenant: &str, key: &str) -> KeyStock {
    let mut out = KeyStock::default();
    for view in views.iter().filter(|v| v.live(now_ms)) {
        let since_report = view.report_ms.map_or(0, |at| {
            u64::try_from(now_ms.saturating_sub(at) / 1000).unwrap_or(0)
        });
        for h in view
            .warm
            .iter()
            .filter(|h| h.tenant_id == tenant && h.key == key)
        {
            out.ready += h.ready;
            out.creating += h.creating;
            if let Some(age) = h.oldest_ready_age_secs {
                let age = age.saturating_add(since_report);
                out.oldest_age_secs = Some(out.oldest_age_secs.map_or(age, |o| o.max(age)));
            }
        }
    }
    out
}

/// The tenants with stock on the live nodes.
pub fn stocked_tenants(views: &[NodeView], now_ms: i64) -> BTreeSet<String> {
    views
        .iter()
        .filter(|v| v.live(now_ms))
        .flat_map(|v| v.warm.iter())
        .filter(|h| h.ready + h.creating > 0)
        .map(|h| h.tenant_id.clone())
        .collect()
}

/// The keys of a tenant's stock on the live nodes.
pub fn stocked_keys(views: &[NodeView], now_ms: i64, tenant: &str) -> BTreeSet<String> {
    views
        .iter()
        .filter(|v| v.live(now_ms))
        .flat_map(|v| v.warm.iter())
        .filter(|h| h.tenant_id == tenant && h.ready + h.creating > 0)
        .map(|h| h.key.clone())
        .collect()
}

/// What one profile's key needs this round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfilePlan {
    /// Creates to send.
    pub create: u32,
    /// Ready stock to trim.
    pub trim: u64,
    /// One of the creates is a renewal.
    pub renewal: bool,
}

/// The inputs of one profile's plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileInputs {
    /// The profile's count.
    pub count: u64,
    /// The key's reported stock.
    pub stock: KeyStock,
    /// Creates of this controller that still count as stock.
    pub pending: u64,
    /// Consecutive rounds, this one included, that saw a shortfall.
    pub short_rounds: u32,
    /// The renewal age; 0 never renews.
    pub max_idle_age_secs: u64,
    /// The last create of the key met the tenant's quota.
    pub quota_blocked: bool,
    /// Creates of one profile a round at most.
    pub max_creates: u32,
}

/// Plans one profile.
pub fn plan_profile(i: ProfileInputs) -> ProfilePlan {
    let reported = i.stock.ready + i.stock.creating;
    let total = reported + i.pending;
    let mut plan = ProfilePlan::default();
    if reported > i.count {
        plan.trim = reported - i.count;
    }
    if total < i.count {
        if i.short_rounds >= 2 {
            let shortfall = u32::try_from(i.count - total).unwrap_or(u32::MAX);
            plan.create = shortfall.min(i.max_creates);
        }
        return plan;
    }
    let full = total == i.count && i.stock.ready >= i.count && i.pending == 0;
    let aged = i.max_idle_age_secs > 0
        && i.stock
            .oldest_age_secs
            .is_some_and(|age| age >= i.max_idle_age_secs);
    if full && aged && !i.quota_blocked && i.count > 0 {
        plan.create = 1;
        plan.renewal = true;
    }
    plan
}

/// Chooses `n` sandboxes to kill from a fresh listing.
pub fn rank_kills(
    listed: &[WarmStockListed],
    n: usize,
    just_created: &BTreeSet<String>,
) -> Vec<String> {
    let candidates: Vec<&WarmStockListed> = listed.iter().filter(|s| !s.held_for_offer).collect();
    let mut per_node: BTreeMap<&str, usize> = BTreeMap::new();
    for s in &candidates {
        *per_node.entry(s.node.as_str()).or_insert(0) += 1;
    }
    let mut ranked = candidates;
    ranked.sort_by(|a, b| {
        let mine = |s: &WarmStockListed| just_created.contains(&s.sandbox_id);
        mine(a)
            .cmp(&mine(b))
            .then_with(|| per_node[b.node.as_str()].cmp(&per_node[a.node.as_str()]))
            .then_with(|| a.node.cmp(&b.node))
            .then_with(|| b.ready_age_secs.cmp(&a.ready_age_secs))
            .then_with(|| a.sandbox_id.cmp(&b.sandbox_id))
    });
    ranked
        .into_iter()
        .take(n)
        .map(|s| s.sandbox_id.clone())
        .collect()
}

/// A key's create backoff.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Backoff {
    delay_ms: i64,
    until_ms: i64,
}

/// The first backoff.
pub const BACKOFF_MIN_MS: i64 = 10_000;
/// The longest backoff.
pub const BACKOFF_MAX_MS: i64 = 600_000;

impl Backoff {
    /// A create failed at `now_ms`.
    pub fn fail(&mut self, now_ms: i64) {
        self.delay_ms = if self.delay_ms == 0 {
            BACKOFF_MIN_MS
        } else {
            (self.delay_ms * 2).min(BACKOFF_MAX_MS)
        };
        self.until_ms = now_ms.saturating_add(self.delay_ms);
    }

    /// A create succeeded.
    pub fn succeed(&mut self) {
        *self = Backoff::default();
    }

    /// Whether the key is backing off.
    pub fn active(&self) -> bool {
        self.delay_ms > 0
    }

    /// The creates allowed at `now_ms` out of `wanted`: all with no backoff, one probe once the
    /// window passed, none inside it.
    pub fn allow(&self, wanted: u32, now_ms: i64) -> u32 {
        if !self.active() {
            wanted
        } else if now_ms >= self.until_ms {
            wanted.min(1)
        } else {
            0
        }
    }
}

/// A failure message, at most 512 bytes on a character boundary.
pub fn clip(message: &str) -> String {
    if message.len() <= 512 {
        return message.to_owned();
    }
    let mut end = 512;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    message[..end].to_owned()
}

#[cfg(test)]
#[path = "plan.test.rs"]
mod tests;
