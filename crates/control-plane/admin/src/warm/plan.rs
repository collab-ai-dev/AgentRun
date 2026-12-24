//! The warm controller's decisions, from memory and the facts, with no call:
//!
//! - **A key's target** is the sum of the counts of every profile that names it: two profiles of a
//!   tenant may resolve to one key.
//! - **A shortfall** is created once the key stood at the same total in the round before, or the
//!   key is backing off and its probe is due. A total that moves is a refill at work.
//! - **A surplus** counts ready stock alone: what is being built is none yet. It asks for a list of
//!   the key, and the list says how many go. A profile that names no key this round keeps its count
//!   out of reach of every surplus of its tenant.
//! - **A key at its full count whose oldest idle sandbox passed the renewal age** gets its
//!   replacement first; the surplus then ends the oldest. Stock is never ended to be renewed.
//! - **Stock on a node that drains** cannot be taken, so it is not counted: it is built elsewhere,
//!   and then ended there.
//! - **Kills** go by ID only, from a fresh list, ranked: never one an offer holds; those past the
//!   renewal age first, oldest first, over all nodes; then from the node that holds most of the
//!   key, counted again after each; those this controller made lately last.
//! - **A failing create** backs its key off from 10 s, doubling to 600 s, with one probe create a
//!   window.
//! - **Ages** are the node's own, grown by the time since its report on the controller's clock; a
//!   node not heard from recently holds nothing.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_internal_api::models::{StoreWarmProfile, WarmStockListed};

use crate::facts::{Drain, NodeView};

/// The most stock of one key nobody names that a round ends, so a wrong decision can be stopped.
pub const RETIRED_AT_ONCE: usize = 64;

/// A key's stock as the live nodes report it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyStock {
    /// Idle stock ready to take, on nodes that admit.
    pub ready: u64,
    /// Stock being built, on nodes that admit.
    pub creating: u64,
    /// The oldest ready stock's age now, on nodes that admit.
    pub oldest_age_secs: Option<u64>,
    /// Idle stock on nodes that drain, which no create can take.
    pub drained: u64,
    /// Where stock is being built: the view's place and how much.
    creating_on: Vec<(usize, u64)>,
}

impl KeyStock {
    /// A create of this controller that the node at `view` made and has not reported: a report may
    /// still show it as being built.
    pub fn made_on(&mut self, view: usize) {
        for (at, creating) in &mut self.creating_on {
            if *at == view && *creating > 0 {
                *creating -= 1;
                self.creating -= 1;
                return;
            }
        }
    }
}

/// Every tenant's stock on the live nodes, by tenant and key: one pass over the nodes builds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StockTable<'a> {
    tenants: BTreeMap<&'a str, BTreeMap<&'a str, KeyStock>>,
}

impl<'a> StockTable<'a> {
    /// The stock that `views` report at `now_ms`.
    pub fn build(views: &'a [NodeView], now_ms: i64) -> Self {
        let mut table = StockTable::default();
        for (at, view) in views.iter().enumerate() {
            if !view.live(now_ms) {
                continue;
            }
            let since = view.report_ms.map_or(0, |ms| now_ms.saturating_sub(ms));
            let since_report = u64::try_from(since / 1_000).unwrap_or(0);
            for holding in view.warm.iter() {
                let keys = table.tenants.entry(&holding.tenant_id).or_default();
                let stock = keys.entry(&holding.key).or_default();
                if view.drain != Drain::Open {
                    stock.drained += holding.ready;
                    continue;
                }
                stock.ready += holding.ready;
                if holding.creating > 0 {
                    stock.creating += holding.creating;
                    stock.creating_on.push((at, holding.creating));
                }
                if let Some(age) = holding.oldest_ready_age_secs {
                    let age = age.saturating_add(since_report);
                    stock.oldest_age_secs = stock.oldest_age_secs.max(Some(age));
                }
            }
        }
        table
    }

    /// The stock of `key`, where a live node reports any.
    pub fn get(&self, tenant: &str, key: &str) -> Option<&KeyStock> {
        self.tenants.get(tenant)?.get(key)
    }

    /// The stock of `key`, to correct it.
    pub fn get_mut(&mut self, tenant: &str, key: &str) -> Option<&mut KeyStock> {
        self.tenants.get_mut(tenant)?.get_mut(key)
    }

    /// Every key of `tenant` a live node reports.
    pub fn keys_of(&self, tenant: &str) -> impl Iterator<Item = (&'a str, &KeyStock)> {
        let keys = self.tenants.get(tenant).into_iter().flatten();
        keys.map(|(key, stock)| (*key, stock))
    }

    /// Every tenant a live node reports stock of.
    pub fn tenants(&self) -> impl Iterator<Item = &'a str> {
        self.tenants.keys().copied()
    }
}

/// What the profiles of a tenant want of one key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Want {
    /// The sum of the counts.
    pub count: u64,
    /// The key is a frozen one: running keys are filled before it.
    pub frozen: bool,
    /// The places of the profiles that name it, in the order of the profiles.
    pub owners: Vec<usize>,
}

/// What the profiles of one tenant want.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TenantWants<'a> {
    /// The target of every key a profile names, also where it is 0.
    pub keys: BTreeMap<&'a str, Want>,
    /// The counts of the profiles that want stock and name no key this round.
    pub unresolved: u64,
}

impl<'a> TenantWants<'a> {
    /// Adds the profile at `owner`, which names `running` and `frozen`, or no key this round.
    pub fn add(
        &mut self,
        owner: usize,
        profile: &StoreWarmProfile,
        keys: Option<(&'a str, &'a str)>,
    ) {
        let (running, frozen) = tiers(profile);
        let Some((running_key, frozen_key)) = keys else {
            self.unresolved += running + frozen;
            return;
        };
        let mut want = |key: &'a str, count: u64, is_frozen: bool| {
            let want = self.keys.entry(key).or_default();
            want.count += count;
            want.frozen = is_frozen;
            want.owners.push(owner);
        };
        // A profile that keeps frozen stock alone still names its running key: what runs under it
        // is a surplus.
        want(running_key, running, false);
        if frozen > 0 {
            want(frozen_key, frozen, true);
        }
    }

    /// Whether it is known which keys the tenant wants: every profile that wants stock named one.
    /// Stock that nobody names is unwanted only then.
    pub fn attributable(&self) -> bool {
        self.unresolved == 0
    }
}

/// A profile's counts: its running sandboxes and its local checkpoints. A frozen count above the
/// count is the count.
pub fn tiers(profile: &StoreWarmProfile) -> (u64, u64) {
    let count = u64::from(profile.count);
    let frozen = u64::from(profile.frozen_count.unwrap_or(0)).min(count);
    (count - frozen, frozen)
}

/// The inputs of one key's plan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyInputs {
    /// The key's target.
    pub count: u64,
    /// What a surplus leaves: the target and the counts of the tenant's profiles that name no key.
    pub floor: u64,
    /// Idle stock ready to take.
    pub ready: u64,
    /// Stock being built.
    pub creating: u64,
    /// Creates of this controller that were answered and that their node has not reported.
    pub pending: u64,
    /// Idle stock on nodes that drain.
    pub drained: u64,
    /// The oldest ready stock's age now.
    pub oldest_age_secs: Option<u64>,
    /// The key was as short in the round before.
    pub is_standing: bool,
    /// The key's creates failed lately.
    pub backoff: Backoff,
    /// The key has a create of which nobody knows what became.
    pub in_doubt: bool,
    /// The tenant's quota refused the key's last create.
    pub at_quota: bool,
    /// A renewal of the key met the quota or found no room lately.
    pub renewal_paused: bool,
}

/// What is the same for every key of a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// The round's time.
    pub now_ms: i64,
    /// The renewal age; 0 never renews.
    pub max_idle_age_secs: u64,
    /// How long one renewal takes: the round that creates and the round that ends the old one.
    pub renewal_secs: u64,
}

/// What one key needs this round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyPlan {
    /// Creates to send.
    pub create: u64,
    /// The creates renew stock that is there.
    pub renewal: bool,
    /// Ready stock above the floor, by the reports.
    pub surplus: u64,
    /// Idle stock on nodes that drain that may be ended now.
    pub drained: u64,
}

impl KeyPlan {
    /// Whether the key's stock has to be listed.
    pub fn lists(&self) -> bool {
        self.surplus > 0 || self.drained > 0
    }
}

/// Plans one key.
pub fn plan_key(i: KeyInputs, rules: &Rules) -> KeyPlan {
    let held = i.ready + i.pending;
    let short = i.count.saturating_sub(held + i.creating);
    let mut plan = KeyPlan {
        surplus: held.saturating_sub(i.floor),
        ..KeyPlan::default()
    };
    if i.drained > 0 {
        plan.drained = if held >= i.floor {
            i.drained
        } else if i.at_quota {
            // The old stock still counts for the tenant, so its replacement is refused. It serves
            // nobody: nothing is lost by ending it first.
            short.min(i.drained)
        } else {
            0
        };
    }
    if short > 0 {
        if i.is_standing || i.backoff.active() {
            plan.create = i.backoff.allow(short, rules.now_ms);
        }
        return plan;
    }
    let is_full = i.ready == i.count && i.count > 0 && i.creating == 0 && i.pending == 0;
    let is_aged = rules.max_idle_age_secs > 0
        && (i.oldest_age_secs).is_some_and(|age| age >= rules.max_idle_age_secs);
    if is_full && is_aged && !i.in_doubt && !i.renewal_paused {
        // One at a time renews a small stock in time; a large one needs more of them.
        let at_once = (i.count.saturating_mul(rules.renewal_secs))
            .div_ceil(rules.max_idle_age_secs)
            .clamp(1, i.count);
        plan.create = i.backoff.allow(at_once, rules.now_ms);
        plan.renewal = plan.create > 0;
    }
    plan
}

/// Why and how far a key's stock is ended, for its list to be judged by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trim {
    /// Nobody names the key: all of it goes.
    pub unwanted: bool,
    /// What stays.
    pub floor: u64,
    /// The surplus the reports show, once two rounds showed the same one: what a list that does
    /// not name all of the stock is judged by.
    pub confirmed: u64,
    /// Idle stock on nodes that drain that may be ended.
    pub drained: u64,
    /// The key met the tenant's quota, so stock of nodes that drain goes before it is replaced.
    pub at_quota: bool,
    /// Creates of this controller that a list may not name yet.
    pub pending: Vec<String>,
}

/// What a list is judged with.
#[derive(Clone, Copy, Debug)]
pub struct Judging<'a> {
    /// The nodes that drain.
    pub draining: &'a BTreeSet<&'a str>,
    /// What this controller made lately.
    pub recent: &'a BTreeMap<String, i64>,
    /// The renewal age; 0 never renews.
    pub max_idle_age_secs: u64,
}

/// The sandboxes to end, from a fresh list of the key.
pub fn choose_kills(
    listed: &[WarmStockListed],
    truncated: bool,
    trim: &Trim,
    judging: &Judging<'_>,
) -> Vec<String> {
    let (drained, open): (Vec<_>, Vec<_>) =
        (listed.iter()).partition(|stock| judging.draining.contains(stock.node.as_str()));
    let mut drained: Vec<&WarmStockListed> =
        drained.into_iter().filter(|s| !s.held_for_offer).collect();
    drained.sort_by(|a, b| older_first(a, b));
    if trim.unwanted {
        let mut all = ids(&drained);
        all.extend(rank_kills(&open, usize::MAX, judging));
        all.truncate(RETIRED_AT_ONCE);
        return all;
    }
    let is_listed = |id: &String| listed.iter().any(|stock| stock.sandbox_id == *id);
    let unseen = trim.pending.iter().filter(|id| !is_listed(id)).count();
    let held = u64::try_from(open.len() + unseen).unwrap_or(u64::MAX);
    let (surplus, off_draining) = if truncated {
        // The list's length is no count: the reports have the number, the list only the IDs.
        (trim.confirmed, trim.drained)
    } else if held >= trim.floor {
        (held - trim.floor, u64::MAX)
    } else if trim.at_quota {
        (0, trim.floor - held)
    } else {
        (0, 0)
    };
    let most = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
    drained.truncate(most(off_draining));
    let mut kills = ids(&drained);
    kills.extend(rank_kills(&open, most(surplus), judging));
    kills
}

fn ids(stock: &[&WarmStockListed]) -> Vec<String> {
    stock.iter().map(|s| s.sandbox_id.clone()).collect()
}

fn older_first(a: &WarmStockListed, b: &WarmStockListed) -> std::cmp::Ordering {
    (b.ready_age_secs.cmp(&a.ready_age_secs)).then_with(|| a.sandbox_id.cmp(&b.sandbox_id))
}

/// The `n` sandboxes of `listed` that go first.
fn rank_kills(listed: &[&WarmStockListed], n: usize, judging: &Judging<'_>) -> Vec<String> {
    let mut free: Vec<&WarmStockListed> = (listed.iter().copied())
        .filter(|stock| !stock.held_for_offer)
        .collect();
    free.sort_by(|a, b| older_first(a, b));
    let (recent, settled): (Vec<_>, Vec<_>) =
        (free.into_iter()).partition(|stock| judging.recent.contains_key(&stock.sandbox_id));
    let max_age = judging.max_idle_age_secs;
    let (aged, young): (Vec<_>, Vec<_>) =
        (settled.into_iter()).partition(|stock| max_age > 0 && stock.ready_age_secs >= max_age);
    let mut out: Vec<String> = aged.iter().take(n).map(|s| s.sandbox_id.clone()).collect();
    // What a node holds of the key still, every kind of it: the kills keep the nodes level.
    let mut held: BTreeMap<&str, usize> = BTreeMap::new();
    for stock in listed {
        *held.entry(stock.node.as_str()).or_insert(0) += 1;
    }
    for stock in aged.iter().take(n) {
        if let Some(count) = held.get_mut(stock.node.as_str()) {
            *count -= 1;
        }
    }
    for group in [young, recent] {
        let mut by_node: BTreeMap<&str, std::collections::VecDeque<&WarmStockListed>> =
            BTreeMap::new();
        for stock in group {
            by_node.entry(&stock.node).or_default().push_back(stock);
        }
        while out.len() < n {
            // The node that holds most; of equal ones the one whose next is oldest, then the
            // lower ID.
            let next = by_node.iter().max_by(|(a, mine), (b, theirs)| {
                let age = |stock: &std::collections::VecDeque<&WarmStockListed>| {
                    stock.front().map_or(0, |s| s.ready_age_secs)
                };
                (held.get(*a).cmp(&held.get(*b)))
                    .then_with(|| age(mine).cmp(&age(theirs)))
                    .then_with(|| b.cmp(a))
            });
            let Some(node) = next.map(|(node, _)| *node) else {
                break;
            };
            let Some(stock) = by_node.get_mut(node) else {
                break;
            };
            if let Some(pick) = stock.pop_front() {
                out.push(pick.sandbox_id.clone());
            }
            if stock.is_empty() {
                by_node.remove(node);
            }
            if let Some(count) = held.get_mut(node) {
                *count -= 1;
            }
        }
    }
    out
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
    /// Creates failed at `now_ms`.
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

    /// How long no create is allowed from `now_ms` on.
    pub fn left(&self, now_ms: i64) -> std::time::Duration {
        let left = self.until_ms.saturating_sub(now_ms);
        std::time::Duration::from_millis(u64::try_from(left).unwrap_or(0))
    }

    /// The creates allowed at `now_ms` out of `wanted`: all with no backoff, one probe once the
    /// window passed, none inside it.
    pub fn allow(&self, wanted: u64, now_ms: i64) -> u64 {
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
