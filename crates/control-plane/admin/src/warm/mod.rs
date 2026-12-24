//! The warm controller: while this process holds the tenure, each round plans every tenant with
//! a warm profile and creates, retires or renews stock through the API server's warm-stock
//! routes, at most `warm_max_in_flight` calls at once, shared among tenants by deficit round
//! robin (quantum 1, cost 1, resuming after the tenant served last; listings take at most 2
//! places and resolutions 4).
//!
//! It is the slow path: a take refills its own stock in the API server that served it, and this
//! loop catches what that missed. Each round reads the profiles, the idle stock live nodes report
//! per tenant and key, and which key each profile's source resolves to now; it plans every tenant
//! from memory ([`plan`]) and acts on the difference, in stages: list, then kill, then create.
//! Stock under a key no resolution names is retired after two consecutive rounds. A round is cut
//! off before its tenure lapses; what it did not reach, the next plans again.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_identity::{OperationId, ProcessEpoch, TenantId};
use agentrun_internal_api::models::{
    InternalErrorCode, StoreWarmFailureRecord, StoreWarmProfile, WarmCreateRequest, WarmFailure,
    WarmResolutionState, WarmResolveRequest, WarmStockKillRequest, WarmStockListRequest,
    warm_failure,
};
use agentrun_scheduling::{DeficitRoundRobin, DrrItem};

use crate::api::WarmApi;
use crate::context::{Context, Ports};
use crate::error::{CallError, MalformedSnafu, Result};
use crate::facts::FactView;
use crate::join::join_all;
use crate::master::Policies;
use crate::metrics::WarmAction;
use crate::store::{PolicyRead, StoreApi};

pub mod plan;

use plan::{
    Backoff, KeyStock, ProfileInputs, clip, plan_profile, rank_kills, stock, stocked_keys,
    stocked_tenants,
};

/// IDs one kill names at most.
pub const KILL_BATCH: usize = 64;

/// A kind of call, for the places it may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CallClass {
    Resolve,
    List,
    Kill,
    Create,
}

type KeyOf = (String, String);

#[derive(Clone, Debug)]
struct Resolution {
    updated_at: i64,
    key: Option<String>,
    at: Duration,
    moved: bool,
}

#[derive(Clone, Debug)]
struct Pending {
    request: WarmCreateRequest,
    /// When the create was answered, or, for one in doubt, when it was first sent: an attempt
    /// in doubt is asked about for the replay window from its first send, and no longer.
    sent_ms: i64,
    in_doubt: bool,
}

/// One create a round sends: its key, its profile (empty for an attempt in doubt), the request,
/// whether it renews stock, and when an attempt in doubt was first sent.
type CreateCall = (KeyOf, String, WarmCreateRequest, bool, Option<i64>);

/// What the controller keeps between rounds.
#[derive(Debug)]
pub struct WarmState {
    drr: Option<DeficitRoundRobin<String>>,
    resolutions: BTreeMap<KeyOf, Resolution>,
    short_rounds: BTreeMap<KeyOf, u32>,
    orphan_rounds: BTreeMap<KeyOf, u32>,
    backoff: BTreeMap<KeyOf, Backoff>,
    quota_blocked: BTreeSet<KeyOf>,
    pending: BTreeMap<KeyOf, Vec<Pending>>,
    just_created: BTreeSet<String>,
}

impl Default for WarmState {
    fn default() -> Self {
        WarmState {
            drr: DeficitRoundRobin::new(1).ok(),
            resolutions: BTreeMap::new(),
            short_rounds: BTreeMap::new(),
            orphan_rounds: BTreeMap::new(),
            backoff: BTreeMap::new(),
            quota_blocked: BTreeSet::new(),
            pending: BTreeMap::new(),
            just_created: BTreeSet::new(),
        }
    }
}

/// What one round did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WarmReport {
    pub resolved: usize,
    pub created: usize,
    pub killed: usize,
    pub failures: usize,
}

/// A warm stock create's operation: derived from the tenant, the tenure's fence, this process's
/// start and a counter, never a clock; `None` for an invalid tenant.
pub fn create_operation(
    tenant: &str,
    fence: u64,
    epoch: ProcessEpoch,
    counter: u64,
) -> Option<OperationId> {
    let tenant = TenantId::parse(tenant).ok()?;
    Some(OperationId::warm_stock_create(
        tenant, fence, epoch, counter,
    ))
}

/// A tenant's fixed jitter of a resolution's lifetime: up to half as long again.
pub fn jitter(tenant: &str, ttl: Duration) -> Duration {
    let half = ttl.as_millis() / 2;
    if half == 0 {
        return Duration::ZERO;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in tenant.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    Duration::from_millis(u64::try_from(u128::from(h) % (half + 1)).unwrap_or(0))
}

/// The failure a create's refusal records on its profile.
pub fn failure_reason(error: &CallError) -> warm_failure::Reason {
    match error.code() {
        Some(InternalErrorCode::QuotaExceeded) => warm_failure::Reason::QuotaExhausted,
        Some(InternalErrorCode::CapacityUnavailable) => warm_failure::Reason::CapacityUnavailable,
        Some(InternalErrorCode::SnapshotNotReady) => warm_failure::Reason::SnapshotNotReady,
        Some(InternalErrorCode::SnapshotNotRestorable) => {
            warm_failure::Reason::SnapshotNotRestorable
        }
        Some(InternalErrorCode::NotFound) => warm_failure::Reason::TemplateUnavailable,
        Some(InternalErrorCode::WarmNotReady) => warm_failure::Reason::NotReady,
        _ => warm_failure::Reason::CreateFailed,
    }
}

fn resolution_failure(state: WarmResolutionState) -> Option<warm_failure::Reason> {
    match state {
        WarmResolutionState::Ready => None,
        WarmResolutionState::SnapshotNotReady => Some(warm_failure::Reason::SnapshotNotReady),
        WarmResolutionState::SnapshotNotRestorable => {
            Some(warm_failure::Reason::SnapshotNotRestorable)
        }
        WarmResolutionState::TemplateUnavailable => Some(warm_failure::Reason::TemplateUnavailable),
    }
}

/// The warm controller of one process.
pub struct WarmController<P: Ports> {
    ctx: Arc<Context<P>>,
    policies: Arc<Policies>,
    epoch: ProcessEpoch,
    counter: AtomicU64,
    state: tokio::sync::Mutex<WarmState>,
}

impl<P: Ports> std::fmt::Debug for WarmController<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WarmController")
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

/// The frozen key of a running key: the domain key's frozen form, else the running text and
/// `:frozen`, as the API servers derive it.
pub fn frozen_key(running: &str) -> String {
    match agentrun_domain::WarmKey::parse(running).and_then(|key| key.frozen()) {
        Ok(frozen) => frozen.as_str().to_owned(),
        Err(_) => format!("{running}:frozen"),
    }
}

/// The keys a profile keeps stock under, with the count of each: its running key and the
/// frozen key of its `frozen_count` (at most its count).
fn tiers(profile: &StoreWarmProfile, running: &str) -> [(String, u64); 2] {
    let count = u64::from(profile.count);
    let frozen = u64::from(profile.frozen_count.unwrap_or(0)).min(count);
    [
        (running.to_owned(), count - frozen),
        (frozen_key(running), frozen),
    ]
}

struct Profile<'a> {
    record: &'a StoreWarmProfile,
    key: KeyOf,
}

impl<P: Ports> WarmController<P> {
    /// The controller of `ctx`, reading profiles from `policies`.
    pub fn new(ctx: Arc<Context<P>>, policies: Arc<Policies>, epoch: ProcessEpoch) -> Self {
        WarmController {
            ctx,
            policies,
            epoch,
            counter: AtomicU64::new(0),
            state: tokio::sync::Mutex::new(WarmState::default()),
        }
    }

    /// Forgets everything (the tenure ended).
    pub async fn release(&self) {
        *self.state.lock().await = WarmState::default();
    }

    fn time_left(&self, fence: u64) -> bool {
        self.ctx.tenure.holds_fence(fence)
            && self
                .ctx
                .tenure
                .remaining()
                .is_some_and(|r| r > self.ctx.settings.call_timeout)
    }

    #[allow(clippy::too_many_arguments)]
    async fn stage<T, R, F, Fut>(
        &self,
        drr: &mut DeficitRoundRobin<String>,
        fence: u64,
        mut items: BTreeMap<String, VecDeque<T>>,
        class: CallClass,
        call: F,
    ) -> Vec<(String, T, R)>
    where
        T: Clone,
        F: Fn(T) -> Fut,
        Fut: Future<Output = R>,
    {
        let w = &self.ctx.settings.warm;
        let caps: BTreeMap<CallClass, usize> = [
            (CallClass::List, w.max_lists_in_flight),
            (CallClass::Resolve, w.max_resolves_in_flight),
        ]
        .into_iter()
        .collect();
        let mut out = Vec::new();
        items.retain(|_, v| !v.is_empty());
        while !items.is_empty() && self.time_left(fence) {
            let demands: BTreeMap<String, Vec<DrrItem<CallClass>>> = items
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.iter().map(|_| DrrItem { class, cost: 1 }).collect(),
                    )
                })
                .collect();
            let Ok(served) = drr.share(w.max_in_flight, &demands, &caps) else {
                break;
            };
            if served.is_empty() {
                break;
            }
            let mut batch = Vec::new();
            for s in served {
                if let Some(t) = items.get_mut(&s.key).and_then(VecDeque::pop_front) {
                    batch.push((s.key, t));
                }
            }
            let results = join_all(batch.into_iter().map(|(k, t)| {
                let fut = call(t.clone());
                async move { (k, t, fut.await) }
            }))
            .await;
            out.extend(results);
            items.retain(|_, v| !v.is_empty());
        }
        out
    }

    /// One round.
    pub async fn round(&self) -> Result<WarmReport> {
        let ctx = &self.ctx;
        let Some(warm) = &ctx.warm else {
            return Ok(WarmReport::default());
        };
        let Some(held) = ctx.tenure.current() else {
            return Ok(WarmReport::default());
        };
        let fence = held.fence;
        let snapshot = match self.policies.get() {
            Some(s) => s,
            None => match ctx.store.policy_snapshot(None).await {
                Ok(PolicyRead::Changed(s)) => {
                    self.policies.set(*s);
                    self.policies.get().ok_or_else(|| {
                        MalformedSnafu {
                            what: "the policy snapshot",
                            reason: "not kept".to_owned(),
                        }
                        .build()
                    })?
                }
                Ok(PolicyRead::Unchanged { .. }) | Err(_) => return Ok(WarmReport::default()),
            },
        };
        let mut state = self.state.lock().await;
        let state = &mut *state;
        let Some(drr) = state.drr.as_mut() else {
            return Ok(WarmReport::default());
        };
        let mut report = WarmReport::default();
        let now_ms = ctx.now_ms();
        let mono = ctx.clock.monotonic();
        let views = ctx.facts.views();
        let w = ctx.settings.warm;

        // Pending creates count as stock until every live node reported after them, for at most
        // the replay window.
        let replay_ms = i64::try_from(w.replay_window.as_millis()).unwrap_or(i64::MAX);
        let oldest_report = views
            .iter()
            .filter(|v| v.live(now_ms))
            .filter_map(|v| v.report_ms)
            .min();
        for list in state.pending.values_mut() {
            list.retain(|p| {
                now_ms.saturating_sub(p.sent_ms) < replay_ms
                    && (p.in_doubt || oldest_report.is_none_or(|r| r <= p.sent_ms))
            });
        }
        state.pending.retain(|_, l| !l.is_empty());

        // Resolutions.
        // A revoked tenant keeps no stock: its profiles name nothing, so what it has is retired.
        let revoked: BTreeSet<&str> = (snapshot.policies.iter())
            .filter(|policy| policy.revoked)
            .map(|policy| policy.tenant_id.as_str())
            .collect();
        let profiles: Vec<&StoreWarmProfile> = (snapshot.warm_profiles.iter())
            .filter(|profile| !revoked.contains(profile.tenant_id.as_str()))
            .collect();
        tracing::debug!(
            profiles = profiles.len(),
            revision = snapshot.revision,
            time_left = self.time_left(fence),
            "a warm round plans"
        );
        let mut to_resolve: BTreeMap<String, VecDeque<&StoreWarmProfile>> = BTreeMap::new();
        for p in &profiles {
            let id = (p.tenant_id.clone(), p.id.clone());
            let ttl = w.resolve_ttl + jitter(&p.tenant_id, w.resolve_ttl);
            let fresh = state.resolutions.get(&id).is_some_and(|r| {
                !w.resolve_ttl.is_zero()
                    && r.updated_at == p.updated_at
                    && !r.moved
                    && r.key.is_some()
                    && mono.saturating_sub(r.at) < ttl
                    && p.last_failure.is_none()
                    && r.key.as_ref().is_some_and(|k| {
                        let held: u64 = tiers(p, k)
                            .iter()
                            .map(|(key, _)| {
                                let s = stock(&views, now_ms, &p.tenant_id, key);
                                s.ready + s.creating
                            })
                            .sum();
                        held >= u64::from(p.count)
                    })
            });
            if !fresh {
                to_resolve
                    .entry(p.tenant_id.clone())
                    .or_default()
                    .push_back(p);
            }
        }
        let resolved = self
            .stage(
                drr,
                fence,
                to_resolve,
                CallClass::Resolve,
                |p: &StoreWarmProfile| {
                    let request = WarmResolveRequest {
                        tenant_id: p.tenant_id.clone(),
                        source: p.source.clone(),
                    };
                    async move { warm.resolve(&request).await }
                },
            )
            .await;
        for (_, p, result) in resolved {
            report.resolved += 1;
            let id = (p.tenant_id.clone(), p.id.clone());
            match result {
                Ok(r) => {
                    let failure = resolution_failure(r.state);
                    let key = if failure.is_none() {
                        r.key.clone()
                    } else {
                        None
                    };
                    let previous = state.resolutions.get(&id).and_then(|x| x.key.clone());
                    let moved = previous.is_some() && key.is_some() && previous != key;
                    if moved {
                        ctx.metrics
                            .warm_actions_total
                            .with(WarmAction::SourceMove)
                            .inc();
                    }
                    state.resolutions.insert(
                        id,
                        Resolution {
                            updated_at: p.updated_at,
                            key,
                            at: mono,
                            moved,
                        },
                    );
                    if let Some(reason) = failure {
                        self.record_failure(p, reason, &r.message, now_ms).await;
                    }
                }
                Err(error) => {
                    tracing::debug!(tenant = %p.tenant_id, profile = %p.id, error = %error, "a warm resolution failed");
                }
            }
        }
        state
            .resolutions
            .retain(|(t, id), _| profiles.iter().any(|p| &p.tenant_id == t && &p.id == id));

        // Plans.
        let mut named: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut planned: Vec<(Profile<'_>, plan::ProfilePlan)> = Vec::new();
        for p in &profiles {
            let id = (p.tenant_id.clone(), p.id.clone());
            let Some(running) = state.resolutions.get(&id).and_then(|r| r.key.clone()) else {
                continue;
            };
            // A profile keeps `count - frozen_count` running sandboxes under its running key and
            // `frozen_count` local checkpoints under the frozen key.
            for (key, count) in tiers(p, &running) {
                named
                    .entry(p.tenant_id.clone())
                    .or_default()
                    .insert(key.clone());
                let k = (p.tenant_id.clone(), key.clone());
                let s: KeyStock = stock(&views, now_ms, &p.tenant_id, &key);
                let pending = state.pending.get(&k).map_or(0, |l| l.len() as u64);
                let short = s.ready + s.creating + pending < count;
                let rounds = state.short_rounds.entry(k.clone()).or_insert(0);
                *rounds = if short { rounds.saturating_add(1) } else { 0 };
                let inputs = ProfileInputs {
                    count,
                    stock: s,
                    pending,
                    short_rounds: *rounds,
                    max_idle_age_secs: w.max_idle_age.as_secs(),
                    quota_blocked: state.quota_blocked.contains(&k),
                    max_creates: w.max_creates_per_profile,
                };
                planned.push((Profile { record: p, key: k }, plan_profile(inputs)));
            }
        }
        // Every tenant with stock, not those with a profile alone: the stock of the last profile a
        // tenant removed is named by none, and nothing else ends it.
        let tenants = stocked_tenants(&views, now_ms);
        let mut retire: Vec<KeyOf> = Vec::new();
        let mut seen_orphans = BTreeSet::new();
        for tenant in &tenants {
            let names = named.get(tenant).cloned().unwrap_or_default();
            for key in stocked_keys(&views, now_ms, tenant) {
                if names.contains(&key) {
                    continue;
                }
                let k = (tenant.clone(), key);
                let rounds = state.orphan_rounds.entry(k.clone()).or_insert(0);
                *rounds = rounds.saturating_add(1);
                seen_orphans.insert(k.clone());
                if *rounds >= 2 {
                    retire.push(k);
                }
            }
        }
        state.orphan_rounds.retain(|k, _| seen_orphans.contains(k));

        // Stage 1: listings, for every key with something to kill.
        let mut kills_wanted: BTreeMap<KeyOf, (u64, bool)> = BTreeMap::new();
        for (p, plan) in &planned {
            if plan.trim > 0 {
                kills_wanted.insert(p.key.clone(), (plan.trim, false));
            }
        }
        for k in retire {
            kills_wanted.insert(k, (u64::MAX, true));
        }
        let mut lists: BTreeMap<String, VecDeque<KeyOf>> = BTreeMap::new();
        for k in kills_wanted.keys() {
            lists.entry(k.0.clone()).or_default().push_back(k.clone());
        }
        let listed = self
            .stage(drr, fence, lists, CallClass::List, |k: KeyOf| {
                let request = WarmStockListRequest {
                    tenant_id: k.0,
                    key: k.1,
                };
                async move { warm.list(&request).await }
            })
            .await;

        // Stage 2: kills, by ID from the fresh listings.
        let mut kills: BTreeMap<String, VecDeque<(KeyOf, Vec<String>, bool)>> = BTreeMap::new();
        for (_, k, result) in listed {
            let Ok(list) = result else {
                continue;
            };
            // How many go is told by the nodes' reports, so a list that misses some only picks
            // among fewer; the rest of a key nobody names goes in the next rounds.
            if list.truncated {
                ctx.metrics.warm_lists_truncated_total.inc();
            }
            let Some((n, retiring)) = kills_wanted.get(&k).copied() else {
                continue;
            };
            let n = usize::try_from(n).unwrap_or(usize::MAX);
            let ids = rank_kills(&list.sandboxes, n, &state.just_created);
            for chunk in ids.chunks(KILL_BATCH) {
                kills.entry(k.0.clone()).or_default().push_back((
                    k.clone(),
                    chunk.to_vec(),
                    retiring,
                ));
            }
        }
        let killed = self
            .stage(
                drr,
                fence,
                kills,
                CallClass::Kill,
                |(k, ids, _): (KeyOf, Vec<String>, bool)| {
                    let request = WarmStockKillRequest {
                        tenant_id: k.0,
                        sandbox_ids: ids,
                    };
                    async move { warm.kill(&request).await }
                },
            )
            .await;
        for (_, (_, _, retiring), result) in killed {
            if let Ok(answer) = result {
                let n = answer
                    .results
                    .iter()
                    .filter(|r| {
                        r.outcome == agentrun_internal_api::models::WarmStockKillOutcome::Killed
                    })
                    .count();
                report.killed += n;
                let action = if retiring {
                    WarmAction::Retire
                } else {
                    WarmAction::Trim
                };
                ctx.metrics.warm_actions_total.with(action).add(n as u64);
            }
        }

        // Stage 3: creates; an attempt in doubt is asked again under its own operation, within
        // the replay window from its first send.
        let mut creates: BTreeMap<String, VecDeque<CreateCall>> = BTreeMap::new();
        for list in state.pending.values() {
            for p in list.iter().filter(|p| p.in_doubt) {
                let k = (p.request.tenant_id.clone(), p.request.key.clone());
                creates.entry(k.0.clone()).or_default().push_back((
                    k,
                    String::new(),
                    p.request.clone(),
                    false,
                    Some(p.sent_ms),
                ));
            }
        }
        for (p, plan) in &planned {
            let backoff = state.backoff.get(&p.key).copied().unwrap_or_default();
            let n = backoff.allow(plan.create, now_ms);
            for _ in 0..n {
                let counter = self.counter.fetch_add(1, Ordering::Relaxed);
                let Some(operation) =
                    create_operation(&p.record.tenant_id, fence, self.epoch, counter)
                else {
                    continue;
                };
                let request = WarmCreateRequest {
                    tenant_id: p.record.tenant_id.clone(),
                    operation_id: operation.uuid(),
                    source: p.record.source.clone(),
                    key: p.key.1.clone(),
                };
                creates.entry(p.key.0.clone()).or_default().push_back((
                    p.key.clone(),
                    p.record.id.clone(),
                    request,
                    plan.renewal,
                    None,
                ));
            }
        }
        let created = self
            .stage(
                drr,
                fence,
                creates,
                CallClass::Create,
                |(_, _, request, _, _): CreateCall| async move { warm.create(&request).await },
            )
            .await;
        for (_, (k, profile_id, request, renewal, first_sent), result) in created {
            let list = state.pending.entry(k.clone()).or_default();
            list.retain(|x| x.request.operation_id != request.operation_id);
            let profile = profiles
                .iter()
                .find(|p| p.tenant_id == k.0 && (p.id == profile_id || profile_id.is_empty()));
            match result {
                Ok(created) => {
                    report.created += 1;
                    state.just_created.insert(created.sandbox_id);
                    list.push(Pending {
                        request,
                        sent_ms: now_ms,
                        in_doubt: false,
                    });
                    state.backoff.entry(k.clone()).or_default().succeed();
                    state.quota_blocked.remove(&k);
                    let action = if renewal {
                        WarmAction::Renewal
                    } else {
                        WarmAction::Create
                    };
                    ctx.metrics.warm_actions_total.with(action).inc();
                    if let Some(p) = profile
                        && p.last_failure.is_some()
                    {
                        self.clear_failure(p).await;
                    }
                }
                Err(error) if error.unknown() => {
                    // Still in doubt: its replay window runs from its first send, so it is not
                    // asked about for ever.
                    list.push(Pending {
                        request,
                        sent_ms: first_sent.unwrap_or(now_ms),
                        in_doubt: true,
                    });
                }
                Err(error) => {
                    report.failures += 1;
                    ctx.metrics
                        .warm_actions_total
                        .with(WarmAction::CreateFailure)
                        .inc();
                    let reason = failure_reason(&error);
                    if reason == warm_failure::Reason::QuotaExhausted {
                        state.quota_blocked.insert(k.clone());
                    }
                    state.backoff.entry(k.clone()).or_default().fail(now_ms);
                    if let Some(p) = profile {
                        let message = error
                            .body()
                            .map_or_else(|| error.to_string(), |b| b.message.clone());
                        self.record_failure(p, reason, &message, now_ms).await;
                    }
                }
            }
        }
        state.pending.retain(|_, l| !l.is_empty());
        if state.just_created.len() > 4096 {
            state.just_created.clear();
        }
        ctx.metrics
            .rounds_total
            .with(crate::metrics::Loop::Warm)
            .inc();
        Ok(report)
    }

    async fn record_failure(
        &self,
        p: &StoreWarmProfile,
        reason: warm_failure::Reason,
        message: &str,
        now_ms: i64,
    ) {
        let record = StoreWarmFailureRecord {
            failure: Some(WarmFailure {
                reason,
                message: clip(message),
                at: now_ms,
            }),
        };
        if let Err(error) = self
            .ctx
            .store
            .put_warm_failure(&p.tenant_id, &p.id, &record)
            .await
        {
            tracing::debug!(error = %error, "a warm profile's failure was not recorded");
        }
    }

    async fn clear_failure(&self, p: &StoreWarmProfile) {
        let record = StoreWarmFailureRecord { failure: None };
        if let Err(error) = self
            .ctx
            .store
            .put_warm_failure(&p.tenant_id, &p.id, &record)
            .await
        {
            tracing::debug!(error = %error, "a warm profile's failure was not cleared");
        }
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
