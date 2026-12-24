//! `TenantRate`: each tenant's request budgets in this replica's own memory, by GCRA.
//!
//! A tenant's `rate_limits` give each route group a budget of `rate` requests a `period_secs` with a
//! `burst`. A replica holds its share: `interval = period × replicas / rate`, `burst_r =
//! ceil(burst / replicas)` (at least 1), `tolerance = interval × burst_r`; a pause budget is per
//! sandbox and is not divided. A check computes `next = max(tat, now) + interval`, refuses where
//! `now < next − tolerance`, and otherwise sets `tat = next` by compare-and-swap: no lock and no
//! allocation on the hot path (a pause budget's map takes one short lock). The table is swapped
//! whole on a reload; a tenant whose limits did not change keeps its buckets, and a changed bucket
//! starts at `now + min((tat − now) × new interval / old interval, new tolerance)`, so a reload gives
//! no free burst.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use agentrun_cp_e2b::{RateDecision, RateGroup, RateHeaders, RateVerdict};
use agentrun_identity::{SandboxId, TenantId};
use ahash::AHashMap;
use arc_swap::ArcSwap;
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;

use crate::clock::Clock;
use crate::config::{PauseBudget, RateBudget, RateLimits, RateMode};
use crate::metrics::{API_METRICS, DecisionLabel, GroupLabel, ModeLabel, RateLabels, Scope};

const NANOS_PER_SEC: u64 = 1_000_000_000;

/// The fewest entries a tenant's pause map holds before it drops any.
pub const PAUSE_PRUNE_AT: usize = 4_096;

/// The most entries a tenant's pause map holds.
pub const PAUSES_MAX: usize = 65_536;

/// How long the entries of a map are not looked through again.
const PAUSE_LOOK_NS: u64 = NANOS_PER_SEC;

/// The groups a budget names, in table order.
const GROUPS: usize = 6;

fn group_index(group: RateGroup) -> Option<usize> {
    match group {
        RateGroup::List => Some(0),
        RateGroup::Read => Some(1),
        RateGroup::Create => Some(2),
        RateGroup::Delete => Some(3),
        RateGroup::Ticket => Some(4),
        RateGroup::Mutate => Some(5),
        RateGroup::Pause(_) => None,
    }
}

fn group_label(group: RateGroup) -> GroupLabel {
    match group {
        RateGroup::List => GroupLabel::List,
        RateGroup::Read => GroupLabel::Read,
        RateGroup::Create => GroupLabel::Create,
        RateGroup::Delete => GroupLabel::Delete,
        RateGroup::Ticket => GroupLabel::Ticket,
        RateGroup::Mutate => GroupLabel::Mutate,
        RateGroup::Pause(_) => GroupLabel::PausePerSandbox,
    }
}

fn budgets(limits: &RateLimits) -> [Option<RateBudget>; GROUPS] {
    [
        limits.list,
        limits.read,
        limits.create,
        limits.delete,
        limits.ticket,
        limits.mutate,
    ]
}

/// One replica's share of a budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gcra {
    /// The emission interval.
    pub interval_ns: u64,
    /// The burst this replica allows.
    pub burst: u64,
    /// `interval × burst`.
    pub tolerance_ns: u64,
}

impl Gcra {
    /// The share of a group's budget a replica of `replicas` holds.
    pub fn of(budget: RateBudget, replicas: u32) -> Gcra {
        let replicas = u64::from(replicas.max(1));
        let rate = budget.rate.max(1);
        let period_ns = u128::from(budget.period_secs) * u128::from(NANOS_PER_SEC);
        let interval =
            u64::try_from(period_ns * u128::from(replicas) / u128::from(rate)).unwrap_or(u64::MAX);
        let burst = budget.burst.unwrap_or(rate).div_ceil(replicas).max(1);
        Gcra::with(interval.max(1), burst)
    }

    /// A pause budget: `limit` a period, a burst of `limit`, never divided.
    pub fn pause(budget: PauseBudget) -> Gcra {
        let limit = budget.limit.max(1);
        let interval = budget.period_secs.saturating_mul(NANOS_PER_SEC) / limit;
        Gcra::with(interval.max(1), limit)
    }

    fn with(interval_ns: u64, burst: u64) -> Gcra {
        Gcra {
            interval_ns,
            burst,
            tolerance_ns: interval_ns.saturating_mul(burst),
        }
    }

    /// What a request at `now` finds a bucket at `tat` holding.
    pub fn check(&self, tat: u64, now: u64) -> Check {
        let next = tat.max(now).saturating_add(self.interval_ns);
        if now < next.saturating_sub(self.tolerance_ns) {
            let wait = next - self.tolerance_ns - now;
            return Check::Limited {
                retry_after_secs: wait.div_ceil(NANOS_PER_SEC).max(1),
                reset_secs: tat.saturating_sub(now).div_ceil(NANOS_PER_SEC),
            };
        }
        let used = next - now;
        Check::Admitted {
            next,
            remaining: self.tolerance_ns.saturating_sub(used) / self.interval_ns,
            reset_secs: used.div_ceil(NANOS_PER_SEC),
        }
    }

    /// Where a bucket of `old` at `tat` starts under this budget at `now`.
    fn carry(&self, old: &Gcra, tat: u64, now: u64) -> u64 {
        if tat <= now {
            return 0;
        }
        let owed = u128::from(tat - now) * u128::from(self.interval_ns)
            / u128::from(old.interval_ns.max(1));
        let owed = u64::try_from(owed)
            .unwrap_or(u64::MAX)
            .min(self.tolerance_ns);
        now.saturating_add(owed)
    }
}

/// What a check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// The request fits; the bucket moves to `next`.
    Admitted {
        next: u64,
        remaining: u64,
        reset_secs: u64,
    },
    /// The budget is spent.
    Limited {
        retry_after_secs: u64,
        reset_secs: u64,
    },
}

#[derive(Debug)]
struct Bucket {
    gcra: Gcra,
    tat: CachePadded<AtomicU64>,
}

impl Bucket {
    fn new(gcra: Gcra, tat: u64) -> Self {
        Bucket {
            gcra,
            tat: CachePadded::new(AtomicU64::new(tat)),
        }
    }

    /// Takes one request: a request that fits moves the bucket; a refused one (counted alone in
    /// the shadow mode) leaves it.
    fn take(&self, now: u64) -> Check {
        let mut tat = self.tat.load(Ordering::Acquire);
        loop {
            let check = self.gcra.check(tat, now);
            let Check::Admitted { next, .. } = check else {
                return check;
            };
            match self
                .tat
                .compare_exchange_weak(tat, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return check,
                Err(current) => tat = current,
            }
        }
    }
}

/// Where the pause bucket of each sandbox stands.
#[derive(Debug)]
struct PauseTats {
    of: AHashMap<SandboxId, u64>,
    /// How many entries it holds before it drops those whose budget is full again: twice what the
    /// last look left, so that a map of sandboxes paused lately is not walked for each pause.
    prune_at: usize,
    /// The last look.
    looked_at: Option<u64>,
}

impl PauseTats {
    fn new(of: AHashMap<SandboxId, u64>) -> Self {
        PauseTats {
            prune_at: (of.len() * 2).clamp(PAUSE_PRUNE_AT, PAUSES_MAX),
            looked_at: None,
            of,
        }
    }

    /// Whether one more sandbox has room, after a look for entries whose budget is full again.
    fn has_room(&mut self, now: u64) -> bool {
        let due = self
            .looked_at
            .is_none_or(|at| now.saturating_sub(at) >= PAUSE_LOOK_NS);
        if self.of.len() >= self.prune_at && due {
            self.of.retain(|_, tat| *tat > now);
            self.prune_at = (self.of.len() * 2).clamp(PAUSE_PRUNE_AT, PAUSES_MAX);
            self.looked_at = Some(now);
        }
        self.of.len() < PAUSES_MAX
    }
}

#[derive(Debug)]
struct PauseBuckets {
    gcra: Gcra,
    tats: Mutex<PauseTats>,
}

impl PauseBuckets {
    /// Takes one pause of `sandbox`; none where as many others were paused lately as a tenant may
    /// have entries for.
    fn take(&self, sandbox: SandboxId, now: u64) -> Option<Check> {
        let mut tats = self.tats.lock();
        let held = tats.of.get(&sandbox).copied();
        if held.is_none() && !tats.has_room(now) {
            return None;
        }
        let check = self.gcra.check(held.unwrap_or(0), now);
        if let Check::Admitted { next, .. } = check {
            tats.of.insert(sandbox, next);
        }
        Some(check)
    }
}

/// The requests of a tenant that are open: its creates, and all others.
type Open = [CachePadded<AtomicUsize>; 2];

/// Whose bound a request met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crowded {
    /// The tenant's.
    Tenant,
    /// The replica's.
    Replica,
}

/// A request that is open, until dropped.
#[derive(Debug)]
pub struct InFlight {
    replica: Arc<AtomicUsize>,
    /// The count of a tenant the table names, and the request's place in it.
    tenant: Option<(Arc<Open>, usize)>,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.replica.fetch_sub(1, Ordering::Relaxed);
        if let Some((open, class)) = &self.tenant {
            open[*class].fetch_sub(1, Ordering::Relaxed);
        }
    }
}

#[derive(Debug)]
struct TenantBuckets {
    limits: RateLimits,
    /// Kept over a reload: the requests that are open give their places back to it.
    open: Arc<Open>,
    groups: [Option<Bucket>; GROUPS],
    pause: Option<PauseBuckets>,
}

impl TenantBuckets {
    fn new(limits: RateLimits, replicas: u32) -> Self {
        TenantBuckets {
            groups: budgets(&limits).map(|b| b.map(|b| Bucket::new(Gcra::of(b, replicas), 0))),
            pause: limits.pause_per_sandbox.map(|p| PauseBuckets {
                gcra: Gcra::pause(p),
                tats: Mutex::new(PauseTats::new(AHashMap::new())),
            }),
            open: Arc::default(),
            limits,
        }
    }

    /// The buckets of `limits`, each starting where the old budget's left it.
    fn carried(limits: RateLimits, replicas: u32, old: &TenantBuckets, now: u64) -> Self {
        let mut fresh = TenantBuckets::new(limits, replicas);
        fresh.open = Arc::clone(&old.open);
        for (new, old) in fresh.groups.iter_mut().zip(old.groups.iter()) {
            if let (Some(new), Some(old)) = (new.as_mut(), old.as_ref()) {
                let tat = old.tat.load(Ordering::Acquire);
                new.tat
                    .store(new.gcra.carry(&old.gcra, tat, now), Ordering::Release);
            }
        }
        if let (Some(new), Some(old)) = (fresh.pause.as_mut(), old.pause.as_ref()) {
            let carried: AHashMap<SandboxId, u64> = old
                .tats
                .lock()
                .of
                .iter()
                .map(|(sandbox, tat)| (*sandbox, new.gcra.carry(&old.gcra, *tat, now)))
                .filter(|(_, tat)| *tat > now)
                .collect();
            *new.tats.lock() = PauseTats::new(carried);
        }
        fresh
    }
}

#[derive(Debug, Default)]
struct RateTable {
    replicas: u32,
    tenants: AHashMap<TenantId, Arc<TenantBuckets>>,
}

/// The tenants' limiters of one replica.
#[derive(Debug)]
pub struct TenantRate {
    table: ArcSwap<RateTable>,
    /// Held while a table is made from the one before.
    installing: Mutex<()>,
    /// The requests of every tenant that are open, and the most there may be.
    open: Arc<AtomicUsize>,
    open_max: usize,
    clock: Arc<dyn Clock>,
}

impl TenantRate {
    /// A limiter with no budget: every request passes.
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        TenantRate {
            table: ArcSwap::from_pointee(RateTable {
                replicas: 1,
                tenants: AHashMap::new(),
            }),
            installing: Mutex::new(()),
            open: Arc::default(),
            open_max: usize::MAX,
            clock,
        }
    }

    /// The limiter of a replica that holds at most `open_max` requests of its tenants at once.
    pub fn with_open_max(mut self, open_max: usize) -> Self {
        self.open_max = open_max;
        self
    }

    /// Installs every tenant's limits for a replica of `replicas`. A tenant whose limits did not
    /// change keeps its buckets; a changed one carries its debt at the new rate; a tenant not
    /// named becomes unlimited.
    pub fn install(&self, replicas: u32, limits: impl IntoIterator<Item = (TenantId, RateLimits)>) {
        let _installing = self.installing.lock();
        self.replace(replicas, limits);
    }

    /// Divides the budgets by `replicas` from here on. A tenant carries its debt, so nobody gets a
    /// burst out of it.
    pub fn divide(&self, replicas: u32) {
        let _installing = self.installing.lock();
        let held = self.table.load_full();
        if held.replicas != replicas {
            let limits = held.tenants.iter();
            self.replace(replicas, limits.map(|(tenant, of)| (*tenant, of.limits)));
        }
    }

    fn replace(&self, replicas: u32, limits: impl IntoIterator<Item = (TenantId, RateLimits)>) {
        let now = self.clock.monotonic_ns();
        let old = self.table.load_full();
        let mut tenants = AHashMap::new();
        for (tenant, limits) in limits {
            let buckets = match old.tenants.get(&tenant) {
                Some(held) if held.limits == limits && old.replicas == replicas => Arc::clone(held),
                Some(held) => Arc::new(TenantBuckets::carried(limits, replicas, held, now)),
                None => Arc::new(TenantBuckets::new(limits, replicas)),
            };
            tenants.insert(tenant, buckets);
        }
        self.table.store(Arc::new(RateTable { replicas, tenants }));
    }

    /// Takes a place for one request of `tenant` in `group`. A create waits for its node and its
    /// guest, so creates have a bound of their own: however many wait, the tenant's other requests
    /// go on.
    pub fn enter(&self, tenant: TenantId, group: RateGroup) -> Result<InFlight, Crowded> {
        let refused = |crowded, scope| {
            API_METRICS.requests_crowded_out_total.with(scope).inc();
            Err(crowded)
        };
        // Each count is raised first and dropped with the place, whatever the answer.
        let before = self.open.fetch_add(1, Ordering::Relaxed);
        let mut place = InFlight {
            replica: Arc::clone(&self.open),
            tenant: None,
        };
        if before >= self.open_max {
            return refused(Crowded::Replica, Scope::Replica);
        }
        let table = self.table.load();
        let Some(buckets) = table.tenants.get(&tenant) else {
            return Ok(place);
        };
        let bounds = buckets.limits.max_in_flight;
        let (class, most) = match group {
            RateGroup::Create => (0, bounds.create),
            _ => (1, bounds.other),
        };
        let before = buckets.open[class].fetch_add(1, Ordering::Relaxed);
        place.tenant = Some((Arc::clone(&buckets.open), class));
        if before >= most as usize {
            return refused(Crowded::Tenant, Scope::Tenant);
        }
        Ok(place)
    }

    /// Checks one request of `tenant` in `group`. A pause that gets no entry of its own, for an ID
    /// of another tenant or past [`PAUSES_MAX`], draws on the budget of the tenant's other changes:
    /// the ID comes from the path, and nobody has looked yet whether there is such a sandbox.
    pub fn check(&self, tenant: TenantId, group: RateGroup) -> RateDecision {
        let table = self.table.load();
        let Some(buckets) = table.tenants.get(&tenant) else {
            return RateDecision::UNLIMITED;
        };
        let enforce = buckets.limits.mode == RateMode::Enforced;
        let now = self.clock.monotonic_ns();
        let own = match (group, &buckets.pause) {
            (RateGroup::Pause(_), None) => return RateDecision::UNLIMITED,
            (RateGroup::Pause(sandbox), Some(pause)) if sandbox.tenant() == tenant => pause
                .take(sandbox, now)
                .map(|check| (check, pause.gcra.burst)),
            _ => None,
        };
        let group = match (group, &own) {
            (RateGroup::Pause(_), None) => RateGroup::Mutate,
            (group, _) => group,
        };
        let shared = || {
            let bucket = buckets.groups[group_index(group)?].as_ref()?;
            Some((bucket.take(now), bucket.gcra.burst))
        };
        let Some((check, burst)) = own.or_else(shared) else {
            return RateDecision::UNLIMITED;
        };
        let decision = match check {
            Check::Admitted { .. } => DecisionLabel::Allowed,
            Check::Limited { .. } => DecisionLabel::Limited,
        };
        API_METRICS
            .rate_limit_requests_total
            .with(RateLabels {
                group: group_label(group),
                mode: if enforce {
                    ModeLabel::Enforced
                } else {
                    ModeLabel::Shadow
                },
                decision,
            })
            .inc();
        if !enforce {
            return RateDecision::UNLIMITED;
        }
        match check {
            Check::Admitted {
                remaining,
                reset_secs,
                ..
            } => RateDecision {
                verdict: RateVerdict::Admitted,
                headers: Some(RateHeaders {
                    limit: burst,
                    remaining,
                    reset_secs,
                }),
            },
            Check::Limited {
                retry_after_secs,
                reset_secs,
            } => RateDecision {
                verdict: RateVerdict::Limited { retry_after_secs },
                headers: Some(RateHeaders {
                    limit: burst,
                    remaining: 0,
                    reset_secs,
                }),
            },
        }
    }
}

#[cfg(test)]
#[path = "rate.test.rs"]
mod tests;
