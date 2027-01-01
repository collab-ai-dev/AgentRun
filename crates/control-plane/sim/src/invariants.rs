//! The invariants a run checks after every step, and at its end.
//!
//! | Invariant | Broken when |
//! |---|---|
//! | No sandbox placed twice | a sandbox ID is admitted while it lives, given to two creates, or a create is answered twice; a create keeps a second running sandbox past the grace a stray's kill needs |
//! | Quota within its margin | a tenant's sandboxes on live nodes, less those no reconcile could count, those their creates went on without, and what is left of both at the reconcile that counted them, exceed its limit plus its margin |
//! | No quota held for nothing | after a reconcile a tenant's counter holds more than the sandboxes that lived when the rosters were read and the charges taken since: its creates would be refused for sandboxes nobody has; or no reconcile was written although every fault healed |
//! | Fair share within the policy | a replica's filed order decides other than the decision that compares every tenant; a grant takes a tenant past its maximum share |
//! | Every create resolved | a create is not answered by its timeout; a refused create leaves a running sandbox past the grace; an ambiguous answer omits a sandbox its create left |
//! | One tenure holder | two admin workers hold the cell tenure at one fence |
//! | Silence never ends a sandbox | a tombstone names a sandbox whose node answered within the eviction window, or whose expiry had not passed |
//! | Warm stock a profile names is kept | the warm controller ends more of a key than the last list held above its profiles' count |

use std::collections::{BTreeMap, BTreeSet};

use agentrun_cp_admin::facts::FactView;
use agentrun_identity::{OperationId, SandboxId, TenantId};
use agentrun_scheduling::{QuotaMode, ResourceVector, UnixMs};

use crate::client::{Charge, ClientOutcome, CreateRecord};
use crate::node::{Life, SandboxState};
use crate::sim::{BEAT_SECS, SandboxLife, Simulation, millis};

/// How long a create may hold a second running sandbox, or a refused one a running sandbox,
/// once its node is reachable: a stray's kill lands well within it.
pub const ORPHAN_GRACE_MS: u64 = 10_000;
/// How long after its answer a create's local charge may still be held: every report that
/// can end it arrives well within it.
pub const CHARGE_GRACE_MS: u64 = 20_000;
/// How long after a create's last moment an engine may hold its operation: it forgets one ten
/// minutes after its end, at its next look.
pub const OPERATION_LIFE_MS: u64 = 601_000;
/// How old the rosters are at most that a reconcile counted: a node counts until three beats after
/// its last word.
pub const COUNTED_AGE_MS: u64 = 3 * BEAT_SECS * 1_000;
/// How long after every fault healed a reconcile may take: the tenure of a holder that died runs
/// out, another worker takes it and hears the nodes, and one interval passes.
pub const RECONCILE_LATE_MS: u64 = 60_000;
/// How far past its timeout a caller may wait for its answer.
pub const ANSWER_SLACK_MS: u64 = 50;

/// The kind of a broken invariant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ViolationKind {
    /// A sandbox was placed twice.
    PlacedTwice,
    /// A tenant went above its quota beyond the margin.
    Quota,
    /// A tenant's counter held charges for sandboxes nobody has, or nobody corrected it.
    QuotaCounter,
    /// A decision broke the fair order or a tenant's maximum share.
    Fairness,
    /// A create was not resolved as placed, refused with its code, or ambiguous with its IDs.
    Unresolved,
    /// A create left a running sandbox it was not answered with.
    Orphan,
    /// Two admin workers held the tenure at one fence.
    Tenure,
    /// A tombstone was written for a sandbox silence alone did not end.
    Tombstone,
    /// The warm controller ended stock that a profile keeps.
    WarmStock,
    /// A production state machine refused what it was handed.
    Engine,
    /// The Redis beside the memory backend answered or held something else.
    Derived,
}

impl ViolationKind {
    /// The kind's name.
    pub fn name(self) -> &'static str {
        match self {
            ViolationKind::PlacedTwice => "placed-twice",
            ViolationKind::Quota => "quota",
            ViolationKind::QuotaCounter => "quota-counter",
            ViolationKind::Fairness => "fairness",
            ViolationKind::Unresolved => "unresolved",
            ViolationKind::Orphan => "orphan",
            ViolationKind::Tenure => "tenure",
            ViolationKind::Tombstone => "tombstone",
            ViolationKind::WarmStock => "warm-stock",
            ViolationKind::Engine => "engine",
            ViolationKind::Derived => "derived",
        }
    }
}

/// A broken invariant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// When it was found.
    pub at: UnixMs,
    /// What broke.
    pub kind: ViolationKind,
    /// The details.
    pub detail: String,
}

/// What the last applied quota reconcile counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counted {
    /// When it was written.
    pub at: Option<UnixMs>,
    /// The sandboxes the live rosters it read held.
    pub sandboxes: BTreeSet<SandboxId>,
    /// The charges that went back since for sandboxes it did not count: each lowered a counter
    /// that no longer held it.
    pub returned: BTreeMap<TenantId, u64>,
}

/// A tenant's sandboxes as its quota sees them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct QuotaCount {
    /// Those on live nodes.
    pub live: u64,
    /// Those of them that no charge covers, and the charges that went back twice.
    pub live_excused: u64,
    /// Those on nodes that run, silent ones too: what the tenant holds again once each speaks.
    pub running: u64,
    /// As `live_excused`, of `running`.
    pub running_excused: u64,
}

/// The state of the incremental checks.
#[derive(Clone, Debug, Default)]
pub struct Checks {
    /// Whether sandboxes or outcomes changed since the last full sandbox check.
    pub dirty: bool,
    /// Tombstones checked so far.
    pub tombstones: usize,
    /// Reconciles seen so far.
    pub reconciles: usize,
    /// What the last applied reconcile counted.
    pub counted: Counted,
    /// Each node's life changes, oldest first.
    pub history: BTreeMap<usize, Vec<(UnixMs, Life)>>,
    /// The excess that was excused when the last applied reconcile counted it. Nothing is admitted
    /// on its account, so it only falls, and a node that is silent for a while takes none of it
    /// away.
    pub quota_carried: BTreeMap<TenantId, u64>,
    /// The largest excess over a tenant's limit plus margin no reconcile excuses, per tenant.
    pub quota_excess: BTreeMap<TenantId, u64>,
    /// Sandboxes excused from the quota count at the last check, largest seen.
    pub quota_excused: u64,
    /// When the time-bound checks last ran.
    pub timed_at: UnixMs,
    /// When each create not looked at yet must have its answer, soonest first.
    pub answers_due: BTreeSet<(UnixMs, OperationId)>,
    /// When each replica process that crashed ended, by replica and start.
    pub replica_ends: BTreeMap<(usize, u64), UnixMs>,
    /// Sandboxes already reported, so a sandbox breaks an invariant once in a report.
    pub reported: BTreeSet<SandboxId>,
    /// How much of each key a profile names may still be ended by its last list.
    pub warm_surplus: BTreeMap<(TenantId, String), u64>,
}

impl Simulation {
    /// What the profile of `tenant` keeps of `key`; `None` where no profile names it.
    fn warm_count(&self, tenant: TenantId, key: &str) -> Option<u64> {
        let of = self.tenants.iter().find(|t| {
            t.id == tenant && (t.warm_key.as_ref()).is_some_and(|named| named.as_str() == key)
        });
        of.map(|t| u64::from(t.plan.warm_count))
    }

    /// A list of `key` held `held` sandboxes on nodes that admit.
    pub(crate) fn warm_listed(&mut self, tenant: TenantId, key: &str, held: u64) {
        if let Some(count) = self.warm_count(tenant, key) {
            let surplus = held.saturating_sub(count);
            (self.checks.warm_surplus).insert((tenant, key.to_owned()), surplus);
        }
    }

    /// The warm controller ended a sandbox of `key` on a node that admits.
    pub(crate) fn warm_ended(&mut self, tenant: TenantId, key: &str) {
        let Some(count) = self.warm_count(tenant, key) else {
            return;
        };
        let id = (tenant, key.to_owned());
        match self.checks.warm_surplus.get_mut(&id) {
            Some(surplus) if *surplus > 0 => *surplus -= 1,
            _ => self.violate(
                ViolationKind::WarmStock,
                format!("stock of {tenant} under {key} was ended below its count of {count}"),
            ),
        }
    }

    /// Every check of one step.
    pub(crate) fn check_step(&mut self) {
        for difference in self.derived.take_differences() {
            self.violate(ViolationKind::Derived, difference);
        }
        self.check_tenure();
        self.check_reconciles();
        self.check_tombstones();
        let now = self.clock.now();
        let timed = now.since(self.checks.timed_at) >= 1_000;
        if self.checks.dirty || timed {
            self.check_quota();
            self.check_sandboxes();
            self.checks.dirty = false;
        }
        if timed {
            self.check_answers();
            self.checks.timed_at = now;
        }
    }

    /// The checks of a run's end, once every fault healed and the creates settled.
    pub(crate) fn check_end(&mut self) {
        self.check_answers();
        self.check_reconciled();
        let now = self.clock.now();
        let unanswered: Vec<OperationId> = self
            .creates
            .values()
            .filter(|c| {
                let timeout = if c.stock.is_some() {
                    crate::client::STOCK_BUILD_TIMEOUT_MS
                } else {
                    self.config.create_timeout_ms
                };
                c.outcome.is_none() && c.arrival.plus(timeout) < now
            })
            .map(|c| c.operation)
            .collect();
        for op in unanswered {
            self.violate(
                ViolationKind::Unresolved,
                format!("create {op} was never answered"),
            );
        }
        // Every create ended long ago and every node reports again: a replica's local charges
        // must have left with the reports, or the fairness counts sandboxes no node holds.
        let mut leaks = Vec::new();
        for replica in self.replicas.iter().filter(|r| r.up) {
            let held = replica.engine().fairness().unreported_charges();
            if !held.is_zero() {
                let fairness = replica.engine().fairness();
                // A charge of a create answered long ago, every fault healed since: nothing
                // will end it.
                let holders: Vec<String> = self
                    .creates
                    .values()
                    .filter(|c| c.replica == (replica.index, replica.generation))
                    .filter(|c| {
                        c.answered_at
                            .is_some_and(|at| now.since(at) >= CHARGE_GRACE_MS)
                    })
                    .filter_map(|c| {
                        fairness
                            .charge_phase(c.operation)
                            .map(|phase| format!("{} {phase:?}", c.operation))
                    })
                    .take(4)
                    .collect();
                // Some create may still be under way; where none is, nothing may be held.
                let settled = self.creates.values().all(|c| {
                    c.answered_at
                        .is_some_and(|at| now.since(at) >= CHARGE_GRACE_MS)
                });
                if holders.is_empty() && !settled {
                    continue;
                }
                leaks.push(format!(
                    "replica {} still holds local charges ({held:?} in all) of creates answered long ago: {}",
                    replica.index,
                    holders.join(", ")
                ));
            }
        }
        for detail in leaks {
            self.violate(ViolationKind::Fairness, detail);
        }
        // A claim is of an attempt on its way: with none on its way nothing is claimed.
        let at_rest = self.creates.values().all(|c| {
            c.answered_at
                .is_some_and(|at| now.since(at) >= CHARGE_GRACE_MS)
        });
        let claimed: Vec<usize> = self
            .replicas
            .iter()
            .filter(|r| r.up && at_rest && !r.claims().is_empty())
            .map(|r| r.index)
            .collect();
        for replica in claimed {
            self.violate(
                ViolationKind::Fairness,
                format!("replica {replica} still holds claims, and no create is on its way"),
            );
        }
        // An engine forgets every operation, whatever became of the nodes it asked.
        let mut kept = Vec::new();
        for replica in self.replicas.iter().filter(|r| r.up) {
            for c in self.creates.values() {
                if c.replica == (replica.index, replica.generation)
                    && now.since(c.not_after) >= OPERATION_LIFE_MS
                    && let Some(state) = replica.engine().state(c.operation)
                {
                    kept.push(format!(
                        "replica {} still holds operation {} {state:?}, {} ms old",
                        replica.index,
                        c.operation,
                        now.since(c.arrival)
                    ));
                }
            }
        }
        for detail in kept {
            self.violate(ViolationKind::Unresolved, detail);
        }
        // Room offered goes back when its offer ends.
        let mut offered = Vec::new();
        for node in self.nodes.iter().filter(|n| n.runs()) {
            let late = node.offers_past(now);
            if late > 0 {
                offered.push(format!(
                    "{} holds room for {late} ended offers",
                    node.node_id
                ));
            }
        }
        for detail in offered {
            self.violate(ViolationKind::Unresolved, detail);
        }
    }

    /// A node's life changed.
    pub(crate) fn life_changed(&mut self, n: usize) {
        let now = self.clock.now();
        let life = self.nodes[n].life;
        self.checks.history.entry(n).or_default().push((now, life));
        self.checks.dirty = true;
    }

    /// Whether node `n` was up at any instant of `(from, to]`.
    fn up_within(&self, n: usize, from: u64, to: u64) -> bool {
        let Some(history) = self.checks.history.get(&n) else {
            // A node whose life never changed ran the whole run.
            return true;
        };
        let mut life = Life::Up;
        let mut since = self.start.0;
        for (at, next) in history {
            // The interval [since, at) had `life`.
            if life == Life::Up && since <= to && at.0 > from {
                return true;
            }
            life = *next;
            since = at.0;
        }
        life == Life::Up && since <= to
    }

    fn check_tenure(&mut self) {
        let mut held: BTreeMap<u64, usize> = BTreeMap::new();
        let mut found = None;
        for admin in self.admins.iter().filter(|a| a.up) {
            if let Some(tenure) = admin.tenure()
                && let Some(other) = held.insert(tenure.fence, admin.index)
            {
                found = Some((tenure.fence, other, admin.index));
            }
        }
        if let Some((fence, a, b)) = found {
            self.violate(
                ViolationKind::Tenure,
                format!("admin workers {a} and {b} both hold the tenure at fence {fence}"),
            );
        }
    }

    /// Notes what a newly applied reconcile counted: the live rosters its holder read in the
    /// same poll. So this follows every step, however seldom a run checks the rest: a moment later
    /// the rosters hold sandboxes that the reconcile did not count.
    pub(crate) fn check_reconciles(&mut self) {
        let fresh = self.quota_log.since(self.checks.reconciles);
        self.checks.reconciles += fresh.len();
        for entry in fresh.into_iter().filter(|e| e.applied) {
            let now_ms = self.clock.now_i64();
            self.check_counters(UnixMs(u64::try_from(entry.at_ms).unwrap_or(0)));
            let holder = self
                .admins
                .iter()
                .find(|a| a.up && a.tenure().is_some_and(|t| t.fence == entry.fence));
            let Some(holder) = holder else {
                continue;
            };
            let mut sandboxes = BTreeSet::new();
            for view in holder.facts().views() {
                if let Some(roster) = view.fresh_roster(now_ms) {
                    sandboxes.extend(
                        roster
                            .iter()
                            .filter_map(|s| SandboxId::parse(&s.sandbox_id).ok()),
                    );
                }
            }
            self.carry_excess();
            self.checks.counted = Counted {
                at: Some(UnixMs(u64::try_from(entry.at_ms).unwrap_or(0))),
                sandboxes,
                returned: BTreeMap::new(),
            };
            self.stats.reconciles += 1;
            self.checks.dirty = true;
        }
    }

    /// A charge of `operation` went back to its tenant's counter, for `sandbox` where it had one.
    /// A reconcile that did not count the charge lowered the counter already.
    pub(crate) fn returned_past_the_count(
        &mut self,
        tenant: TenantId,
        operation: OperationId,
        sandbox: Option<SandboxId>,
    ) {
        let counted = &mut self.checks.counted;
        let taken_at = self.creates.get(&operation).and_then(|r| r.acquired_at);
        let before = match (taken_at, counted.at) {
            (Some(taken), Some(at)) => taken <= at,
            // A run that took no charge gives one back all the same.
            (None, _) => true,
            (Some(_), None) => false,
        };
        if before && !sandbox.is_some_and(|id| counted.sandboxes.contains(&id)) {
            *counted.returned.entry(tenant).or_default() += 1;
        }
    }

    /// No counter holds a charge for nothing: the reconcile of `at` wrote what the rosters showed,
    /// so each counter holds at most the sandboxes that lived shortly before it or since, and the
    /// charges of creates that have none yet.
    fn check_counters(&mut self, at: UnixMs) {
        let now = self.clock.now();
        let since = UnixMs(at.0.saturating_sub(COUNTED_AGE_MS));
        let mut held: BTreeMap<TenantId, u64> = BTreeMap::new();
        let mut started: BTreeSet<OperationId> = BTreeSet::new();
        for life in self.lives.values() {
            if life.ended.is_none_or(|(ended, _)| ended >= since)
                && self.up_within(life.node, since.0, now.0)
            {
                *held.entry(life.tenant).or_default() += 1;
                started.insert(life.operation);
            }
        }
        for create in self.creates.values() {
            let taken = create.acquired_at.is_some_and(|taken| taken >= since);
            if taken && !started.contains(&create.operation) {
                *held.entry(create.tenant).or_default() += 1;
            }
        }
        let mut found = Vec::new();
        for tenant in &self.tenants {
            if tenant.quota.mode != QuotaMode::Approx {
                continue;
            }
            let key = self.quota.key(tenant.id.as_str());
            let used = self.derived.quota_used(&key);
            self.stats.quota_counters_checked += 1;
            let most = held.get(&tenant.id).copied().unwrap_or(0);
            if used > most {
                found.push(format!(
                    "the counter of tenant {} holds {used} charges after a reconcile, and at most {most} sandboxes and creates were there to count",
                    tenant.id
                ));
            }
        }
        for detail in found {
            self.violate(ViolationKind::QuotaCounter, detail);
        }
    }

    /// Every fault healed long enough ago: a reconcile was written since.
    fn check_reconciled(&mut self) {
        let counts = (self.tenants.iter()).any(|t| t.quota.mode == QuotaMode::Approx);
        let now = self.clock.now();
        let healed = now.since(self.load_end);
        if !counts || self.admins.is_empty() || healed < RECONCILE_LATE_MS {
            return;
        }
        let last = self.quota_log.last_applied().map(|r| r.at_ms).unwrap_or(0);
        let last = UnixMs(u64::try_from(last).unwrap_or(0));
        if last < self.load_end {
            self.violate(
                ViolationKind::QuotaCounter,
                format!(
                    "no quota reconcile was written in the {healed} ms since every fault healed"
                ),
            );
            return;
        }
        self.check_counters(last);
    }

    /// No tenant above its quota beyond the margin. A tenant's count is its sandboxes on live
    /// nodes; the sandboxes no reconcile could count are excused: those its last reconcile did not
    /// see although their charge was taken before it (on a node the reconcile did not hear from,
    /// or not yet on any roster), those a replica admitted from its local bucket, those that took
    /// the place of a charge which went back twice: by a reconcile that did not count it any more,
    /// and by its own return after that, and those that their creates went on without
    /// ([`Self::went_on_without`]).
    fn check_quota(&mut self) {
        let counts = self.quota_counts();
        let mut found = Vec::new();
        for tenant in &self.tenants {
            if tenant.quota.mode != QuotaMode::Approx {
                continue;
            }
            let held = counts.get(&tenant.id).copied().unwrap_or_default();
            let (count, excused) = (held.live, held.live_excused);
            self.checks.quota_excused = self.checks.quota_excused.max(excused);
            let bound = tenant.quota.bound();
            let excess = count.saturating_sub(bound);
            let carried = self.checks.quota_carried.entry(tenant.id).or_default();
            *carried = (*carried).min(held.running.saturating_sub(bound));
            let unexcused = excess.saturating_sub(excused + *carried);
            if excess > 0 {
                let worst = self.checks.quota_excess.entry(tenant.id).or_default();
                *worst = (*worst).max(unexcused);
            }
            if unexcused > 0 {
                found.push(format!(
                    "tenant {} holds {count} sandboxes on live nodes ({excused} no reconcile could count, {carried} more than its bound since the last one counted them) over its limit {} plus margin {}",
                    tenant.id, tenant.quota.limit, tenant.quota.margin
                ));
            }
        }
        for detail in found {
            self.violate(ViolationKind::Quota, detail);
        }
    }

    /// Each tenant's sandboxes, and how many of them are excused.
    fn quota_counts(&self) -> BTreeMap<TenantId, QuotaCount> {
        let mut counts: BTreeMap<TenantId, QuotaCount> = BTreeMap::new();
        let (mut running, mut live) = (BTreeSet::new(), BTreeSet::new());
        let counted = &self.checks.counted;
        for id in &self.alive {
            let Some(life) = self.lives.get(id) else {
                continue;
            };
            let node = self.nodes[life.node].life;
            if life.ended.is_some() || node == Life::Down {
                continue;
            }
            let record = self.creates.get(&life.operation);
            let local = record.is_some_and(|r| r.charge == Charge::Local);
            let before = match (record.and_then(|r| r.acquired_at), counted.at) {
                (Some(acquired), Some(at)) => acquired <= at,
                _ => false,
            };
            let is_counted = counted.sandboxes.contains(id);
            let uncovered = before || self.went_on_without(id, life);
            // One charge covers one sandbox of a create that has no answer yet.
            let waits = record.is_some_and(|r| r.outcome.is_none());
            let excused = |seen: &mut BTreeSet<OperationId>| {
                let second = waits && !seen.insert(life.operation);
                u64::from(local || ((uncovered || second) && !is_counted))
            };
            let entry = counts.entry(life.tenant).or_default();
            entry.running += 1;
            entry.running_excused += excused(&mut running);
            if node == Life::Up {
                entry.live += 1;
                entry.live_excused += excused(&mut live);
            }
        }
        for (tenant, returned) in &counted.returned {
            let entry = counts.entry(*tenant).or_default();
            entry.live_excused += returned;
            entry.running_excused += returned;
        }
        counts
    }

    /// Whether the create of sandbox `id` was given another one, and the kill of this one is on
    /// its way: its node fell silent over the attempt, and the create went on to another node. The
    /// create took one charge, which the sandbox it was given holds. Past the grace that a stray's
    /// kill needs this one counts like any other.
    fn went_on_without(&self, id: &SandboxId, life: &SandboxLife) -> bool {
        let outcome = (self.creates.get(&life.operation)).and_then(|r| r.outcome.as_ref());
        let Some(
            ClientOutcome::Placed { sandbox: given, .. }
            | ClientOutcome::Taken { sandbox: given, .. },
        ) = outcome
        else {
            return false;
        };
        let node = &self.nodes[life.node];
        let heard = node.life_since.max(life.born);
        given != id
            && (node.life == Life::Silent || self.clock.now().since(heard) < ORPHAN_GRACE_MS)
    }

    /// A reconcile counts from here on what was excused until now: what of it is over a tenant's
    /// bound lives on, and its counter admits nothing until that has ended.
    fn carry_excess(&mut self) {
        let counts = self.quota_counts();
        for tenant in &self.tenants {
            let held = counts.get(&tenant.id).copied().unwrap_or_default();
            let carried = self.checks.quota_carried.entry(tenant.id).or_default();
            let excess = held.running.saturating_sub(tenant.quota.bound());
            *carried = excess.min(held.running_excused + *carried);
        }
    }

    /// Every sandbox a create left is the one it was answered with, one its refusal or ambiguous
    /// answer lists, or a stray being killed.
    fn check_sandboxes(&mut self) {
        let now = self.clock.now();
        let mut left = Vec::new();
        let mut found = Vec::new();
        for id in &self.alive {
            let Some(life) = self.lives.get(id) else {
                continue;
            };
            if life.ended.is_some() || self.checks.reported.contains(id) {
                continue;
            }
            let node = &self.nodes[life.node];
            let Some(sandbox) = node.sandbox(id) else {
                continue;
            };
            let op = life.taken_by.unwrap_or(life.operation);
            if self.unsettled_takes.contains(&op) {
                continue;
            }
            let op = self.create_of(op);
            let Some(record) = self.creates.get(&op) else {
                continue;
            };
            let Some(outcome) = &record.outcome else {
                continue;
            };
            let settled = sandbox.state == SandboxState::Running
                && life
                    .taken_at
                    .or(life.ready)
                    .is_some_and(|at| now.since(at) >= ORPHAN_GRACE_MS)
                && node.life == Life::Up
                && now.since(node.life_since) >= ORPHAN_GRACE_MS
                && !self.killing.contains(id);
            match outcome {
                ClientOutcome::Placed { sandbox: given, .. }
                | ClientOutcome::Taken { sandbox: given, .. } => {
                    if given != id && settled {
                        if self.died_untold(record, life.node) {
                            left.push(*id);
                            continue;
                        }
                        found.push((
                            *id,
                            ViolationKind::Orphan,
                            format!(
                                "create {op} was answered {given} and still holds running sandbox {id} on {} (stray reported: {})",
                                node.node_id,
                                self.strays.contains(id)
                            ),
                        ));
                    }
                }
                ClientOutcome::Refused { answer, .. } => {
                    if settled {
                        found.push((
                            *id,
                            ViolationKind::Orphan,
                            format!(
                                "create {op} was refused {} and left running sandbox {id} on {} (stray reported: {})",
                                answer.code.as_str(),
                                node.node_id,
                                self.strays.contains(id)
                            ),
                        ));
                    }
                }
                ClientOutcome::Ambiguous { sandboxes } | ClientOutcome::Lost { sandboxes } => {
                    if !sandboxes.contains(id) && life.taken_by.is_none() {
                        found.push((
                            *id,
                            ViolationKind::Unresolved,
                            format!(
                                "create {op} was answered {} without sandbox {id} it left on {}",
                                outcome.name(),
                                node.node_id
                            ),
                        ));
                    }
                }
            }
        }
        for id in left {
            self.checks.reported.insert(id);
            self.stats.orphans_of_dead_replicas += 1;
        }
        for (id, kind, detail) in found {
            self.checks.reported.insert(id);
            self.violate(kind, detail);
        }
    }

    /// Whether the process that sent an attempt to node `n` ended before it could tell the node
    /// that the create went on without it. Nobody else knows of the attempt: its sandbox lives
    /// until its expiry. A node that was up long enough in between was told.
    fn died_untold(&self, record: &CreateRecord, n: usize) -> bool {
        let (Some(answered), Some(ended)) = (
            record.answered_at,
            self.checks.replica_ends.get(&record.replica),
        ) else {
            return false;
        };
        self.longest_up(n, answered, *ended) < ORPHAN_GRACE_MS
    }

    /// The longest stretch of `[from, to]` through which node `n` was up.
    fn longest_up(&self, n: usize, from: UnixMs, to: UnixMs) -> u64 {
        let mut longest = 0;
        let (mut life, mut since) = (Life::Up, self.start);
        let changes = self.checks.history.get(&n).into_iter().flatten().copied();
        for (at, next) in changes.chain([(to.max(self.start), Life::Down)]) {
            if life == Life::Up {
                longest = longest.max(at.min(to).since(since.max(from)));
            }
            (life, since) = (next, at);
        }
        longest
    }

    /// A create that arrived must be answered by `timeout_ms` from now.
    pub(crate) fn answer_due(&mut self, operation: OperationId, timeout_ms: u64) {
        let due = self.clock.now().plus(timeout_ms + ANSWER_SLACK_MS);
        self.checks.answers_due.insert((due, operation));
    }

    /// Every create is answered by its timeout. Each is looked at once, when its answer is due, so
    /// the check costs a long run no more a second than a short one.
    fn check_answers(&mut self) {
        let now = self.clock.now();
        while let Some((due, operation)) = self.checks.answers_due.first().copied()
            && due < now
        {
            self.checks.answers_due.pop_first();
            let operation = self.create_of(operation);
            if self
                .creates
                .get(&operation)
                .is_some_and(|c| c.outcome.is_none())
            {
                self.violate(
                    ViolationKind::Unresolved,
                    format!("create {operation} is unanswered past its timeout"),
                );
            }
        }
    }

    /// Silence never ends a sandbox: each tombstone names a sandbox of an incarnation that was
    /// not up through the eviction window up to its probe, and whose expiry had passed.
    fn check_tombstones(&mut self) {
        let log = self.store.log();
        if log.tombstones.len() == self.checks.tombstones {
            return;
        }
        let evict = millis(self.admin_settings.evict_after);
        let fresh = log.tombstones[self.checks.tombstones..].to_vec();
        self.checks.tombstones = log.tombstones.len();
        for tombstone in fresh {
            self.stats.tombstones += 1;
            let Ok(sandbox) = SandboxId::parse(&tombstone.sandbox_id) else {
                continue;
            };
            let Some(life) = self.lives.get(&sandbox).cloned() else {
                self.violate(
                    ViolationKind::Tombstone,
                    format!("a tombstone names {sandbox}, which no node ever held"),
                );
                continue;
            };
            let at = u64::try_from(tombstone.at_ms).unwrap_or(0);
            let probed = u64::try_from(tombstone.probed_at_ms).unwrap_or(0);
            // A frame in flight when the node went quiet may still have arrived: one beat's slack.
            let from = at.saturating_sub(evict).saturating_add(2_000);
            if self.up_within(life.node, from, probed) {
                self.violate(
                    ViolationKind::Tombstone,
                    format!(
                        "a tombstone of {sandbox} at {at} follows a probe at {probed} of node {} that was up within the eviction window",
                        self.nodes[life.node].node_id
                    ),
                );
            }
            if life.expires_at.is_none_or(|e| e.0 > at) {
                self.violate(
                    ViolationKind::Tombstone,
                    format!(
                        "a tombstone of {sandbox} at {at} precedes its expiry {:?}",
                        life.expires_at
                    ),
                );
            }
        }
    }

    /// After a round of replica `r`: the filed order decides as the reference does, and each
    /// tenant granted stays within its maximum share.
    pub(crate) fn check_grants(&mut self, r: usize, granted: &[OperationId]) {
        let fairness = self.replicas[r].engine().fairness();
        let capacity = fairness.capacity().clone();
        let headroom = self.replicas[r].view().totals().headroom.clone();
        let unreported = fairness.unreported_charges();
        let rooms = [
            headroom.saturating_sub(unreported),
            capacity.clone(),
            ResourceVector::new(),
        ];
        let mut found = Vec::new();
        for room in &rooms {
            let filed = fairness.decide(room);
            let reference = fairness.decide_by_scan(room);
            match (filed, reference) {
                (Ok(a), Ok(b)) if a == b => {}
                (a, b) => found.push(format!(
                    "replica {r}: the filed order decided {a:?} where every tenant compared decides {b:?} (room {room:?})"
                )),
            }
        }
        let mut tenants = BTreeSet::new();
        for op in granted {
            if let Some(record) = self.creates.get(op) {
                tenants.insert(record.tenant);
            }
        }
        for tenant in tenants {
            let terms = fairness.terms(tenant);
            let Ok(usage) = fairness.usage(tenant) else {
                continue;
            };
            if !terms.within_max_share(&usage, &capacity) {
                found.push(format!(
                    "replica {r} granted tenant {tenant} past its maximum share: {usage:?} of {capacity:?}"
                ));
            }
        }
        for detail in found {
            self.violate(ViolationKind::Fairness, detail);
        }
    }

    /// A node admitted a create of `tenant`.
    pub(crate) fn admitted(&mut self, node: usize, tenant: TenantId) {
        *self.stats.admitted_by_node.entry(node).or_default() += 1;
        *self.stats.admitted_by_tenant.entry(tenant).or_default() += 1;
        self.checks.dirty = true;
    }
}

#[cfg(test)]
#[path = "invariants.test.rs"]
mod tests;
