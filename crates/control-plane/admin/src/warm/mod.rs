//! The warm controller: while this process holds the tenure, each round plans every tenant with a
//! warm profile or with stock on a live node, and creates, ends or renews stock through the API
//! servers' warm-stock routes.
//!
//! It is the slow path: a take refills its own stock in the API server that served it, and this
//! loop catches what that missed. It reads a state and corrects it; nothing it remembers is needed
//! to be right. A round has four parts:
//!
//! 1. **Resolve** ([`resolve`]): which key each profile's source names now, `max_resolves_in_flight`
//!    at once. A round that is cut here plans nothing: an answer that is missing would look like
//!    stock nobody wants.
//! 2. **Plan** ([`plan`]): every tenant from memory, with no call, against one table of the stock.
//! 3. **Act** ([`queue`]): lists, kills and creates, `max_in_flight` at once, shared among the
//!    tenants in turn. What a call answers is remembered as it comes ([`learn`]).
//! 4. **Record**: the failures of profiles that changed.
//!
//! The routes carry no fence, so no call goes out in the last seconds of the lease as it was
//! renewed last. With no node to be heard, or too few, the controller does nothing at all: every
//! key would look empty.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_identity::{OperationId, ProcessEpoch, SandboxId, TenantId};
use agentrun_internal_api::models::{
    StoreWarmProfile, TenantPolicySnapshot, WarmCreateRequest, WarmCreated, WarmResolution,
    WarmResolveRequest, WarmStockKillOutcome, WarmStockKillRequest, WarmStockKilled, WarmStockList,
    WarmStockListRequest,
};

use crate::api::WarmApi;
use crate::context::{Context, Ports};
use crate::error::{CallResult, Result};
use crate::facts::{Drain, FactView, NodeIdentity, NodeView};
use crate::join::{Running, each};
use crate::master::{Policies, Remembered};
use crate::metrics::{WarmAction, WarmCreateFailure};
use crate::registry::Registry;
use crate::store::{PolicyRead, StoreApi};

pub mod gauges;
pub mod learn;
pub mod plan;
pub mod queue;
pub mod resolve;

use gauges::Rows;
use learn::{Failures, Lesson, lesson, source_failure};
use plan::{Backoff, Judging, KeyInputs, Rules, StockTable, Trim, choose_kills, plan_key};
use queue::{Queue, Stage, Turns};
use resolve::{Named, Question, Sources};

/// IDs one kill names at most.
pub const KILL_BATCH: usize = 64;

/// What is left of the lease when the last call may go out: longer than a call takes to arrive.
const LEASE_MARGIN: Duration = Duration::from_secs(2);

/// How long the controller waits to hear half of the admitted nodes. What it does not hear by then
/// is taken as gone: where half the cell is lost, the rest must have its stock.
const HEARS_FEW_FOR: Duration = Duration::from_secs(600);

/// A tenant and a key of its stock, or a profile of it.
pub(crate) type KeyOf = (String, String);

/// What one round did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WarmReport {
    /// Questions about a source that were answered.
    pub resolved: usize,
    pub created: usize,
    pub killed: usize,
    pub failures: usize,
    /// Too few nodes were heard, so the round did nothing.
    pub blind: bool,
    /// The lease ran out: what the round did not reach, the next plans again.
    pub cut: bool,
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

/// The frozen key of a running key: the domain key's frozen form, else the running text and
/// `:frozen`, as the API servers derive it.
pub fn frozen_key(running: &str) -> String {
    match agentrun_domain::WarmKey::parse(running).and_then(|key| key.frozen()) {
        Ok(frozen) => frozen.as_str().to_owned(),
        Err(_) => format!("{running}:frozen"),
    }
}

/// A create that was answered, which the reports of its node may not show yet.
#[derive(Clone, Debug)]
struct Made {
    sandbox_id: String,
    /// Its node, where the sandbox's tag names one that is admitted.
    node: Option<NodeIdentity>,
    at_ms: i64,
}

/// A create that was sent, until its answer says what became of it. It is no stock: the next
/// create of its profile asks about it, under its own operation.
#[derive(Clone, Debug)]
struct Sent {
    profile: String,
    request: WarmCreateRequest,
    first_ms: i64,
}

/// What the controller remembers of one key between rounds.
#[derive(Clone, Debug, Default)]
struct KeyMemory {
    /// The key's total when it was short last, with this controller's own creates since. A round
    /// that finds the same one knows that nobody fills it.
    short_at: Option<u64>,
    /// The surplus the last round's reports showed.
    surplus: u64,
    /// The rounds in a row in which nobody named the key.
    unwanted: u32,
    backoff: Backoff,
    at_quota_until_ms: i64,
    no_renewal_until_ms: i64,
    made: Vec<Made>,
    sent: Vec<Sent>,
}

impl KeyMemory {
    /// What stays of a key that this round did not plan: what a run of rounds adds up is over.
    fn unplanned(&mut self, attributable: bool) {
        self.short_at = None;
        self.surplus = 0;
        self.unwanted = 0;
        if attributable {
            self.backoff = Backoff::default();
            self.at_quota_until_ms = 0;
            self.no_renewal_until_ms = 0;
        }
    }

    fn is_empty(&self) -> bool {
        self.short_at.is_none()
            && self.surplus == 0
            && self.unwanted == 0
            && !self.backoff.active()
            && self.at_quota_until_ms == 0
            && self.no_renewal_until_ms == 0
            && self.made.is_empty()
            && self.sent.is_empty()
    }
}

/// What the controller keeps between rounds of one tenure.
#[derive(Debug, Default)]
struct WarmState {
    rounds: u64,
    turns: Turns,
    sources: Sources,
    failures: Failures,
    keys: BTreeMap<String, BTreeMap<String, KeyMemory>>,
    /// The stock this controller made within the replay window.
    recent: BTreeMap<String, i64>,
    /// Since when it hears some nodes and less than half of them.
    hears_few_since: Option<Duration>,
    /// No API server answered the last questions.
    is_unanswered: bool,
}

impl WarmState {
    fn key(&mut self, tenant: &str, key: &str) -> &mut KeyMemory {
        let keys = self.keys.entry(tenant.to_owned()).or_default();
        keys.entry(key.to_owned()).or_default()
    }

    fn pending(&self, tenant: &str, key: &str) -> u64 {
        let memory = self.keys.get(tenant).and_then(|keys| keys.get(key));
        memory.map_or(0, |memory| memory.made.len() as u64)
    }

    /// The stock as `views` show it now, with this controller's own creates told apart: one stays
    /// pending until its own node reported after its answer, for at most `window_ms`.
    fn look<'a>(&mut self, views: &'a [NodeView], now_ms: i64, window_ms: i64) -> StockTable<'a> {
        let mut table = StockTable::build(views, now_ms);
        let is_recent = |at_ms: i64| now_ms.saturating_sub(at_ms) < window_ms;
        for (tenant, keys) in &mut self.keys {
            for (key, memory) in keys {
                memory.sent.retain(|sent| is_recent(sent.first_ms));
                memory.made.retain(|made| {
                    let view = made
                        .node
                        .as_ref()
                        .and_then(|node| views.binary_search_by(|view| view.node.cmp(node)).ok());
                    let is_reported = view
                        .is_some_and(|at| views[at].report_ms.is_some_and(|ms| ms > made.at_ms));
                    let is_pending = is_recent(made.at_ms) && !is_reported;
                    if is_pending
                        && let Some(at) = view
                        && let Some(stock) = table.get_mut(tenant, key)
                    {
                        stock.made_on(at);
                    }
                    is_pending
                });
            }
        }
        self.recent.retain(|_, at_ms| is_recent(*at_ms));
        table
    }

    /// Whether too few nodes are heard for the stock to be judged: none, or less than half of the
    /// admitted ones and not for long.
    fn is_blind(
        &mut self,
        views: &[NodeView],
        admitted: usize,
        now_ms: i64,
        now: Duration,
    ) -> bool {
        let live = views.iter().filter(|view| view.live(now_ms)).count();
        if live == 0 {
            self.hears_few_since = None;
            return true;
        }
        if live * 2 >= admitted {
            self.hears_few_since = None;
            return false;
        }
        let since = *self.hears_few_since.get_or_insert(now);
        now.saturating_sub(since) < HEARS_FEW_FOR
    }
}

/// One create.
#[derive(Clone, Debug)]
struct Create {
    /// The place of its profile among the round's.
    profile: usize,
    request: WarmCreateRequest,
    renewal: bool,
}

/// One call of a round.
#[derive(Clone, Debug)]
enum Call {
    List { key: String, trim: Trim },
    Kill { ids: Vec<String>, unwanted: bool },
    Create(Create),
}

/// What a call was answered.
#[derive(Debug)]
enum Answer {
    List(String, Trim, CallResult<WarmStockList>),
    Kill(bool, CallResult<WarmStockKilled>),
    Create(Create, CallResult<WarmCreated>),
}

async fn send<W: WarmApi>(warm: &W, tenant: &str, call: Call) -> Answer {
    match call {
        Call::List { key, trim } => {
            let request = WarmStockListRequest {
                tenant_id: tenant.to_owned(),
                key,
            };
            let answer = warm.list(&request).await;
            Answer::List(request.key, trim, answer)
        }
        Call::Kill { ids, unwanted } => {
            let request = WarmStockKillRequest {
                tenant_id: tenant.to_owned(),
                sandbox_ids: ids,
            };
            Answer::Kill(unwanted, warm.kill(&request).await)
        }
        Call::Create(create) => {
            let answer = warm.create(&create.request).await;
            Answer::Create(create, answer)
        }
    }
}

/// Asks what a profile's source names, not before `at`.
async fn ask<'a, W: WarmApi>(
    warm: &W,
    question: Question<'a>,
    at: tokio::time::Instant,
) -> (&'a StoreWarmProfile, CallResult<WarmResolution>) {
    if at > tokio::time::Instant::now() {
        tokio::time::sleep_until(at).await;
    }
    let request = WarmResolveRequest {
        tenant_id: question.profile.tenant_id.clone(),
        source: question.profile.source.clone(),
    };
    let answer = warm.resolve(&request, question.pin).await;
    (question.profile, answer)
}

/// A round whose calls run.
struct Acting<'a, P: Ports> {
    ctx: &'a Context<P>,
    state: &'a mut WarmState,
    report: &'a mut WarmReport,
    profiles: &'a [&'a StoreWarmProfile],
    queue: Queue<Call>,
    draining: BTreeSet<&'a str>,
    /// The admitted nodes by the tag their sandboxes carry.
    tags: BTreeMap<&'a str, NodeIdentity>,
    /// The keys a create of this round was made for, and those whose creates failed.
    made: BTreeSet<KeyOf>,
    failed: BTreeSet<KeyOf>,
}

impl<P: Ports> Acting<'_, P> {
    async fn run<W: WarmApi>(&mut self, warm: &W) {
        let mut running = Running::default();
        loop {
            while let Some((tenant, stage, call)) = self.queue.take(&mut self.state.turns) {
                if let Call::Create(create) = &call {
                    self.sends(create);
                }
                running.push(async move {
                    let answer = send(warm, &tenant, call).await;
                    (tenant, stage, answer)
                });
            }
            let Some((tenant, stage, answer)) = running.next().await else {
                return;
            };
            match answer {
                Answer::List(key, trim, answer) => self.listed(&tenant, key, &trim, answer),
                Answer::Kill(unwanted, answer) => self.killed(unwanted, answer),
                Answer::Create(create, answer) => self.created(&create, answer),
            }
            self.queue.ended(&tenant, stage);
        }
    }

    /// A create goes out: nobody knows what becomes of it until it is answered, also where the
    /// round ends before that.
    fn sends(&mut self, create: &Create) {
        let request = &create.request;
        let first_ms = self.ctx.now_ms();
        let sent = &mut self.state.key(&request.tenant_id, &request.key).sent;
        if !(sent.iter()).any(|sent| sent.request.operation_id == request.operation_id) {
            sent.push(Sent {
                profile: self.profiles[create.profile].id.clone(),
                request: request.clone(),
                first_ms,
            });
        }
    }

    fn listed(
        &mut self,
        tenant: &str,
        key: String,
        trim: &Trim,
        answer: CallResult<WarmStockList>,
    ) {
        let list = match answer {
            Ok(list) => list,
            Err(error) => {
                tracing::debug!(tenant, key, error = %error, "warm stock was not listed");
                return;
            }
        };
        if list.truncated {
            self.ctx.metrics.warm_lists_truncated_total.inc();
        }
        let judging = Judging {
            draining: &self.draining,
            recent: &self.state.recent,
            max_idle_age_secs: self.ctx.settings.warm.max_idle_age.as_secs(),
        };
        let ids = choose_kills(&list.sandboxes, list.truncated, trim, &judging);
        for ids in ids.chunks(KILL_BATCH) {
            let call = Call::Kill {
                ids: ids.to_vec(),
                unwanted: trim.unwanted,
            };
            self.queue.push(tenant, Stage::Kill, call);
        }
    }

    fn killed(&mut self, unwanted: bool, answer: CallResult<WarmStockKilled>) {
        let answer = match answer {
            Ok(answer) => answer,
            Err(error) => {
                tracing::debug!(error = %error, "warm stock was not ended");
                return;
            }
        };
        let is_killed = |outcome| outcome == WarmStockKillOutcome::Killed;
        let ended = answer.results.iter().filter(|r| is_killed(r.outcome));
        let ended = ended.count();
        self.report.killed += ended;
        let action = if unwanted {
            WarmAction::Retire
        } else {
            WarmAction::Trim
        };
        (self.ctx.metrics.warm_actions_total.with(action)).add(ended as u64);
    }

    fn created(&mut self, create: &Create, answer: CallResult<WarmCreated>) {
        let now_ms = self.ctx.now_ms();
        let actions = &self.ctx.metrics.warm_actions_total;
        let profile = self.profiles[create.profile];
        let request = &create.request;
        let (tenant, key) = (request.tenant_id.as_str(), request.key.as_str());
        let id = (tenant.to_owned(), key.to_owned());
        let window = self.ctx.settings.warm.replay_window;
        let window_ms = i64::try_from(window.as_millis()).unwrap_or(i64::MAX);
        let memory = self.state.key(tenant, key);
        let lesson = answer.as_ref().err().map(lesson);
        if lesson != Some(Lesson::InDoubt) {
            (memory.sent).retain(|sent| sent.request.operation_id != request.operation_id);
        }
        let error = match answer {
            Ok(created) => {
                self.report.created += 1;
                let tag = SandboxId::parse(&created.sandbox_id).map(|sandbox| sandbox.tag());
                let node = tag.ok().and_then(|tag| self.tags.get(tag.as_str()));
                memory.made.push(Made {
                    sandbox_id: created.sandbox_id.clone(),
                    node: node.cloned(),
                    at_ms: now_ms,
                });
                memory.short_at = memory.short_at.map(|total| total + 1);
                memory.backoff.succeed();
                memory.at_quota_until_ms = 0;
                self.state.recent.insert(created.sandbox_id, now_ms);
                self.state.failures.over(profile);
                self.made.insert(id);
                let action = if create.renewal {
                    WarmAction::Renewal
                } else {
                    WarmAction::Create
                };
                actions.with(action).inc();
                return;
            }
            Err(error) => error,
        };
        // A key whose creates do not all succeed waits its two rounds again.
        memory.short_at = None;
        let of_profile =
            |call: &Call| matches!(call, Call::Create(c) if c.profile == create.profile);
        let of_key = |call: &Call| matches!(call, Call::Create(c) if c.request.key == request.key);
        let reason = match lesson {
            None | Some(Lesson::InDoubt) => return,
            Some(Lesson::Moved) => {
                self.state.sources.forget(tenant);
                self.queue.drop_queued(tenant, Stage::Create, of_profile);
                return;
            }
            Some(Lesson::NoRoom(reason)) => {
                if reason == agentrun_internal_api::models::warm_failure::Reason::QuotaExhausted {
                    memory.at_quota_until_ms = now_ms.saturating_add(window_ms);
                }
                if create.renewal {
                    memory.no_renewal_until_ms = now_ms.saturating_add(window_ms);
                }
                self.queue.drop_queued(tenant, Stage::Create, of_profile);
                reason
            }
            Some(Lesson::Refused(reason)) => {
                if !self.made.contains(&id) && self.failed.insert(id.clone()) {
                    memory.backoff.fail(now_ms);
                }
                self.queue.drop_queued(tenant, Stage::Create, of_key);
                reason
            }
        };
        self.report.failures += 1;
        actions.with(WarmAction::CreateFailure).inc();
        let failures = &self.ctx.metrics.warm_create_failures_total;
        failures.with(WarmCreateFailure::of(reason)).inc();
        if !create.renewal && !self.made.contains(&id) {
            let text = error.body().map(|body| body.message.clone());
            let text = text.unwrap_or_else(|| error.to_string());
            self.state.failures.failed(profile, reason, &text, now_ms);
        }
    }
}

/// The warm controller of one process.
pub struct WarmController<P: Ports> {
    ctx: Arc<Context<P>>,
    policies: Arc<Policies>,
    epoch: ProcessEpoch,
    counter: AtomicU64,
    state: tokio::sync::Mutex<Remembered<WarmState>>,
}

impl<P: Ports> std::fmt::Debug for WarmController<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WarmController")
            .field("epoch", &self.epoch)
            .finish_non_exhaustive()
    }
}

/// The profiles of every tenant that may have stock, each with its place, in the order of their
/// IDs. A revoked tenant asks for none: what it has is wanted by nobody.
type Tenants<'a> = BTreeMap<&'a str, Vec<(usize, &'a StoreWarmProfile)>>;

fn profiles_of(snapshot: &TenantPolicySnapshot) -> Vec<&StoreWarmProfile> {
    let revoked: BTreeSet<&str> = (snapshot.policies.iter())
        .filter(|policy| policy.revoked)
        .map(|policy| policy.tenant_id.as_str())
        .collect();
    let mut profiles: Vec<&StoreWarmProfile> = (snapshot.warm_profiles.iter())
        .filter(|profile| !revoked.contains(profile.tenant_id.as_str()))
        .collect();
    profiles.sort_by(|a, b| (&a.tenant_id, &a.id).cmp(&(&b.tenant_id, &b.id)));
    profiles
}

impl<P: Ports> WarmController<P> {
    /// The controller of `ctx`, reading profiles from `policies`.
    pub fn new(ctx: Arc<Context<P>>, policies: Arc<Policies>, epoch: ProcessEpoch) -> Self {
        WarmController {
            ctx,
            policies,
            epoch,
            counter: AtomicU64::new(0),
            state: tokio::sync::Mutex::default(),
        }
    }

    async fn snapshot(&self) -> Option<Arc<TenantPolicySnapshot>> {
        if let Some(snapshot) = self.policies.get() {
            return Some(snapshot);
        }
        if let Ok(PolicyRead::Changed(read)) = self.ctx.store.policy_snapshot(None).await {
            self.policies.set(*read);
        }
        self.policies.get()
    }

    /// One round.
    pub async fn round(&self) -> Result<WarmReport> {
        let ctx = &self.ctx;
        let mut report = WarmReport::default();
        let (Some(warm), Some(held)) = (&ctx.warm, ctx.tenure.current()) else {
            return Ok(report);
        };
        let mut state = self.state.lock().await;
        let (state, _) = state.under(held.fence);
        let round = self.run(warm, held.fence, state, &mut report);
        let ended = ctx.tenure.while_sure(held.fence, LEASE_MARGIN, round).await;
        report.cut = ended.is_none();
        Ok(report)
    }

    async fn run(
        &self,
        warm: &P::Warm,
        fence: u64,
        state: &mut WarmState,
        report: &mut WarmReport,
    ) {
        let ctx = &*self.ctx;
        let settings = &ctx.settings.warm;
        let Some(snapshot) = self.snapshot().await else {
            return;
        };
        state.rounds += 1;
        let profiles = profiles_of(&snapshot);
        let mut tenants = Tenants::new();
        for (at, profile) in profiles.iter().copied().enumerate() {
            tenants
                .entry(&profile.tenant_id)
                .or_default()
                .push((at, profile));
        }
        let ids: BTreeSet<(&str, &str)> = (profiles.iter())
            .map(|profile| (profile.tenant_id.as_str(), profile.id.as_str()))
            .collect();
        state.sources.keep(&ids);
        (state.failures).keep(|(tenant, id)| ids.contains(&(tenant.as_str(), id.as_str())));

        let registry = ctx.registry.known().await;
        let mut views = self.views();
        if self.is_blind(state, &views, &registry, report) {
            self.show(fence, &profiles, &tenants, None, state);
            return;
        }
        if self.resolve(warm, &tenants, &views, state, report).await {
            // The questions took their time: the stock is looked at again.
            views = self.views();
            if self.is_blind(state, &views, &registry, report) {
                self.show(fence, &profiles, &tenants, None, state);
                return;
            }
        }
        state
            .failures
            .write(&ctx.store, settings.max_in_flight)
            .await;

        let queue = self.plan(fence, &profiles, &tenants, &views, state);
        // Before the calls, which may take their time, and once more with what they did.
        self.show(fence, &profiles, &tenants, Some(&views), state);
        let mut acting = Acting {
            ctx,
            state,
            report,
            profiles: &profiles,
            queue,
            draining: (views.iter())
                .filter(|view| view.drain != Drain::Open)
                .map(|view| view.node.node_id.as_str())
                .collect(),
            tags: (registry.admitted_records())
                .map(|record| (record.node_tag.as_str(), NodeIdentity::of(record)))
                .collect(),
            made: BTreeSet::new(),
            failed: BTreeSet::new(),
        };
        acting.run(warm).await;
        self.show(fence, &profiles, &tenants, Some(&views), state);
        state
            .failures
            .write(&ctx.store, settings.max_in_flight)
            .await;
    }

    /// States what each profile asks for and has, by what `views` said and the controller did since;
    /// the targets alone without them. A replica that lost the tenure meanwhile states nothing.
    fn show(
        &self,
        fence: u64,
        profiles: &[&StoreWarmProfile],
        tenants: &Tenants<'_>,
        views: Option<&[NodeView]>,
        state: &mut WarmState,
    ) {
        let now_ms = self.ctx.now_ms();
        let mut rows = Rows::of(profiles);
        if let Some(views) = views {
            let table = state.look(views, now_ms, self.window_ms());
            for (tenant, own) in tenants {
                let memory = state.keys.get(*tenant);
                for (key, want) in &state.sources.wants(own).keys {
                    let stock = table.get(tenant, key);
                    let (ready, building) = stock.map_or((0, 0), |s| (s.ready, s.creating));
                    let creating = building + state.pending(tenant, key);
                    let of_key = memory.and_then(|keys| keys.get(*key));
                    let backoff = of_key.map(|of_key| of_key.backoff.left(now_ms));
                    rows.share(want, ready, creating, backoff.unwrap_or_default());
                }
            }
        }
        let series = rows.series();
        let show = || self.ctx.metrics.show_warm(series);
        self.ctx.tenure.if_held(fence, show);
    }

    /// What the streams say now, in the order of the nodes.
    fn views(&self) -> Vec<NodeView> {
        let mut views = self.ctx.facts.views();
        views.sort_by(|a, b| a.node.cmp(&b.node));
        views
    }

    fn is_blind(
        &self,
        state: &mut WarmState,
        views: &[NodeView],
        registry: &Registry,
        report: &mut WarmReport,
    ) -> bool {
        let ctx = &self.ctx;
        let admitted = registry.admitted_records().count();
        let was_blind = ctx.metrics.warm_blind.get(()) != 0;
        report.blind = state.is_blind(views, admitted, ctx.now_ms(), ctx.clock.monotonic());
        ctx.metrics.warm_blind.set(i64::from(report.blind));
        if report.blind && !was_blind {
            tracing::warn!(
                admitted,
                "the warm controller hears no node, or too few of them: it makes and ends no stock"
            );
        }
        report.blind
    }

    fn window_ms(&self) -> i64 {
        i64::try_from(self.ctx.settings.warm.replay_window.as_millis()).unwrap_or(i64::MAX)
    }

    /// Asks about the sources of every tenant that is due. Answers whether it asked anything.
    async fn resolve(
        &self,
        warm: &P::Warm,
        tenants: &Tenants<'_>,
        views: &[NodeView],
        state: &mut WarmState,
        report: &mut WarmReport,
    ) -> bool {
        let ctx = &*self.ctx;
        let settings = &ctx.settings.warm;
        let table = state.look(views, ctx.now_ms(), self.window_ms());
        let questions = {
            let state = &*state;
            let pending = |tenant: &str, key: &str| state.pending(tenant, key);
            let (now, ttl) = (ctx.clock.monotonic(), settings.resolve_ttl);
            (state.sources).questions(tenants, &table, pending, now, ttl, state.rounds)
        };
        let asked = questions.len();
        if asked == 0 {
            return false;
        }
        // A new holder remembers nothing and asks about every source of the cell: it takes its
        // time. Later the tenants come due apart.
        let spread = if state.rounds == 1 {
            settings.resolve_spread
        } else {
            Duration::ZERO
        };
        let apart = spread / u32::try_from(asked).unwrap_or(u32::MAX);
        let started = tokio::time::Instant::now();
        let mut answered = 0;
        let calls: Vec<_> = (questions.into_iter().zip(0u32..))
            .map(|(question, at)| ask(warm, question, started + apart * at))
            .collect();
        each(
            calls,
            settings.max_resolves_in_flight,
            |(profile, answer)| {
                answered += usize::from(answer.as_ref().map_or_else(|e| e.answered(), |_| true));
                let now = ctx.clock.monotonic();
                match state.sources.answered(profile, answer, now) {
                    Named::Key { moved } => {
                        if moved {
                            (ctx.metrics.warm_actions_total.with(WarmAction::SourceMove)).inc();
                        }
                        state.failures.resolved(profile);
                    }
                    Named::Refused(why, text) => {
                        let reason = source_failure(why);
                        (state.failures).failed(profile, reason, &text, ctx.now_ms());
                    }
                    Named::Silent => {}
                }
            },
        )
        .await;
        report.resolved += answered;
        let is_unanswered = answered == 0;
        if is_unanswered != state.is_unanswered {
            state.is_unanswered = is_unanswered;
            if is_unanswered {
                tracing::warn!(
                    asked,
                    "no API server answers what the warm profiles name: no stock is built"
                );
            } else {
                tracing::info!("the API servers answer what the warm profiles name again");
            }
        }
        true
    }

    /// The calls of a round, from memory.
    fn plan(
        &self,
        fence: u64,
        profiles: &[&StoreWarmProfile],
        tenants: &Tenants<'_>,
        views: &[NodeView],
        state: &mut WarmState,
    ) -> Queue<Call> {
        let settings = &self.ctx.settings.warm;
        let now_ms = self.ctx.now_ms();
        let table = state.look(views, now_ms, self.window_ms());
        let rules = Rules {
            now_ms,
            max_idle_age_secs: settings.max_idle_age.as_secs(),
            renewal_secs: settings.interval.as_secs().saturating_mul(2),
        };
        let mut queue = Queue::new(settings.max_in_flight, settings.max_lists_in_flight);
        // The creates each profile may still have this round.
        let mut left = vec![u64::from(settings.max_creates_per_profile); profiles.len()];
        let mut memories = std::mem::take(&mut state.keys);
        let named: BTreeSet<&str> = tenants.keys().copied().chain(table.tenants()).collect();
        for tenant in named {
            let mut memory = memories.remove(tenant).unwrap_or_default();
            let own = tenants.get(tenant).map_or(&[][..], Vec::as_slice);
            let wants = state.sources.wants(own);
            let mut kept: BTreeMap<String, KeyMemory> = BTreeMap::new();
            // Running keys before frozen ones, so running stock is filled first where a profile
            // meets its bound of creates.
            let mut in_order: Vec<_> = wants.keys.iter().collect();
            in_order.sort_by_key(|(_, want)| want.frozen);
            let mut not_full: BTreeSet<usize> = BTreeSet::new();
            for (key, want) in in_order {
                let stock = table.get(tenant, key).cloned().unwrap_or_default();
                let mut of_key = memory.remove(*key).unwrap_or_default();
                let pending = of_key.made.len() as u64;
                let total = stock.ready + stock.creating + pending;
                let floor = want.count + wants.unresolved;
                let at_quota = of_key.at_quota_until_ms > now_ms;
                let inputs = KeyInputs {
                    count: want.count,
                    floor,
                    ready: stock.ready,
                    creating: stock.creating,
                    pending,
                    drained: stock.drained,
                    oldest_age_secs: stock.oldest_age_secs,
                    is_standing: of_key.short_at == Some(total),
                    backoff: of_key.backoff,
                    in_doubt: !of_key.sent.is_empty(),
                    at_quota,
                    renewal_paused: of_key.no_renewal_until_ms > now_ms,
                };
                let plan = plan_key(inputs, &rules);
                if stock.ready < want.count {
                    not_full.extend(&want.owners);
                }
                if plan.lists() {
                    let is_confirmed = of_key.surplus == plan.surplus;
                    let trim = Trim {
                        unwanted: false,
                        floor,
                        confirmed: if is_confirmed { plan.surplus } else { 0 },
                        drained: plan.drained,
                        at_quota,
                        pending: of_key.made.iter().map(|m| m.sandbox_id.clone()).collect(),
                    };
                    let key = (*key).to_owned();
                    queue.push(tenant, Stage::List, Call::List { key, trim });
                }
                of_key.surplus = plan.surplus;
                of_key.unwanted = 0;
                of_key.short_at = (total < want.count).then_some(total);
                let mut create = plan.create;
                for owner in &want.owners {
                    let n = create.min(left[*owner]);
                    create -= n;
                    left[*owner] -= n;
                    for request in self.requests(profiles[*owner], key, &of_key, fence, n) {
                        let call = Create {
                            profile: *owner,
                            request,
                            renewal: plan.renewal,
                        };
                        queue.push(tenant, Stage::Create, Call::Create(call));
                    }
                }
                kept.insert((*key).to_owned(), of_key);
            }
            let attributable = wants.attributable();
            for (key, stock) in table.keys_of(tenant) {
                if wants.keys.contains_key(key) || stock.ready + stock.drained == 0 {
                    continue;
                }
                let mut of_key = memory.remove(key).unwrap_or_default();
                let rounds = of_key.unwanted;
                of_key.unplanned(attributable);
                if attributable {
                    of_key.unwanted = rounds.saturating_add(1);
                }
                if of_key.unwanted >= 2 {
                    let trim = Trim {
                        unwanted: true,
                        ..Trim::default()
                    };
                    let key = key.to_owned();
                    queue.push(tenant, Stage::List, Call::List { key, trim });
                }
                kept.insert(key.to_owned(), of_key);
            }
            for (key, mut of_key) in memory {
                of_key.unplanned(attributable);
                kept.insert(key, of_key);
            }
            kept.retain(|_, of_key| !of_key.is_empty());
            for (at, profile) in own {
                // Somebody filled its keys: what failed before is over.
                if state.sources.keys(profile).is_some() && !not_full.contains(at) {
                    state.failures.over(profile);
                }
            }
            if !kept.is_empty() {
                state.keys.insert(tenant.to_owned(), kept);
            }
        }
        queue
    }

    /// `n` creates of `profile` under `key`: those of which nobody knows what became first, under
    /// the operation they had.
    fn requests(
        &self,
        profile: &StoreWarmProfile,
        key: &str,
        memory: &KeyMemory,
        fence: u64,
        n: u64,
    ) -> Vec<WarmCreateRequest> {
        let is_its_own =
            |sent: &&Sent| sent.profile == profile.id && sent.request.source == profile.source;
        let n = usize::try_from(n).unwrap_or(usize::MAX);
        let mut requests: Vec<WarmCreateRequest> = (memory.sent.iter().filter(is_its_own))
            .take(n)
            .map(|sent| sent.request.clone())
            .collect();
        while requests.len() < n {
            let counter = self.counter.fetch_add(1, Ordering::Relaxed);
            let operation = create_operation(&profile.tenant_id, fence, self.epoch, counter);
            let Some(operation) = operation else {
                break;
            };
            requests.push(WarmCreateRequest {
                tenant_id: profile.tenant_id.clone(),
                operation_id: operation.uuid(),
                source: profile.source.clone(),
                key: key.to_owned(),
            });
        }
        requests
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
