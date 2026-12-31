//! The tenure holder's rounds. Each has a loop of its own, so that what is slow in one delays
//! nothing in another.
//!
//! | Round | Steps, in order |
//! |---|---|
//! | Contacts ([`contact`]) | Each node's last contact to the store, then its deadlines to the mirror |
//! | Judgement ([`MasterRound`]) | Watch the admitted nodes; [`reap`]; [`settle`]; [`targets`]; [`quota`]; [`tombstones`]; [`expiry`]; [`retired`]; [`notices`] |
//! | Moves ([`moves`]) | [`replicas`]; [`handoffs`]; [`evacuation`] |
//!
//! Each step has a time budget. One that needs more ends where it is, keeps where it stopped, and
//! the next round goes on there. A step that fails is logged and the next one runs. A round is
//! dropped where it waits once its tenure is lost; every call it sent carries the fence, or is
//! one that a repeat does not double.
//!
//! What a round remembers belongs to the fence it was learned under: the first round of another
//! fence begins with nothing.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;
use std::sync::RwLock;
use std::time::Duration;

use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{NodeRecord, TenantPolicySnapshot};

use crate::context::{Context, Ports};
use crate::error::{AdminError, CallError, NotHolderSnafu, Result};
use crate::facts::{FactView, NodeIdentity, NodeView};
use crate::metrics::Step;
use crate::nodes::NodeApi;
use crate::registry::Registry;
use crate::tenure::Held;

pub mod contact;
pub mod evacuation;
pub mod expiry;
pub mod handoffs;
pub mod moves;
pub mod notices;
pub mod quota;
pub mod reap;
pub mod replicas;
pub mod retired;
pub mod settle;
pub mod targets;
pub mod tombstones;

/// Calls one step sends at once.
pub const STEP_CONCURRENCY: usize = 16;

/// How long a step waits for a node's answer to a question that costs the node nothing. A node
/// that needs longer is silent for this round.
pub const ASK_WITHIN: Duration = Duration::from_secs(2);

/// The time of each step of the judgement round. A reap waits for its probes besides.
mod budget {
    use std::time::Duration;

    pub const REAP: Duration = Duration::from_secs(5);
    pub const SETTLE: Duration = Duration::from_secs(10);
    pub const TARGETS: Duration = Duration::from_secs(5);
    pub const QUOTA: Duration = Duration::from_secs(5);
    pub const PRUNE: Duration = Duration::from_secs(2);
    pub const EXPIRE: Duration = Duration::from_secs(5);
    pub const RETIRED: Duration = Duration::from_secs(5);
    pub const NOTICES: Duration = Duration::from_secs(10);
}

/// The last policy snapshot read, shared by the steps and the warm controller.
#[derive(Debug, Default)]
pub struct Policies {
    snapshot: RwLock<Option<Arc<TenantPolicySnapshot>>>,
}

impl Policies {
    /// The snapshot read last.
    pub fn get(&self) -> Option<Arc<TenantPolicySnapshot>> {
        self.snapshot
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Keeps a newer snapshot.
    pub fn set(&self, snapshot: TenantPolicySnapshot) {
        *self
            .snapshot
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(snapshot));
    }

    /// The snapshot's place in the store's feed, for a conditional read.
    pub fn mark(&self) -> Option<FeedMark> {
        self.snapshot
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|s| FeedMark::new(s.epoch.clone(), s.revision))
    }
}

/// What one judgement round saw, shared by its steps.
#[derive(Clone, Debug, Default)]
pub struct RoundFacts {
    /// Every watched node as the round began, in the order of the nodes.
    pub views: Vec<NodeView>,
    /// Nodes that this round's questions found unreachable.
    pub unreachable: BTreeSet<NodeIdentity>,
}

impl RoundFacts {
    /// What `ctx`'s streams say now.
    pub fn of<P: Ports>(ctx: &Context<P>) -> Self {
        let mut views = ctx.facts.views();
        views.sort_by(|a, b| a.node.cmp(&b.node));
        RoundFacts {
            views,
            unreachable: BTreeSet::new(),
        }
    }

    /// The view of `node`, where it is watched.
    pub fn view(&self, node: &NodeIdentity) -> Option<&NodeView> {
        let at = self.views.binary_search_by(|view| view.node.cmp(node));
        at.ok().map(|at| &self.views[at])
    }
}

pub(crate) fn call(what: &'static str) -> impl FnOnce(CallError) -> AdminError {
    move |source| AdminError::Call {
        what,
        source,
        location: snafu::location!(),
    }
}

/// Bounds one call of a step below the client's own deadline.
pub(crate) async fn within<T>(
    what: &'static str,
    limit: Duration,
    call: impl Future<Output = std::result::Result<T, CallError>>,
) -> std::result::Result<T, CallError> {
    match tokio::time::timeout(limit, call).await {
        Ok(answer) => answer,
        Err(_) => Err(CallError::TimedOut {
            what,
            timeout_ms: u64::try_from(limit.as_millis()).unwrap_or(u64::MAX),
            location: snafu::location!(),
        }),
    }
}

/// What a round remembers under one fence.
#[derive(Debug, Default)]
pub(crate) struct Remembered<M> {
    fence: Option<u64>,
    memory: M,
}

impl<M: Default> Remembered<M> {
    /// The memory of `fence`, empty where the last round was of another one. Answers whether it
    /// is.
    pub(crate) fn under(&mut self, fence: u64) -> (&mut M, bool) {
        let is_new = self.fence != Some(fence);
        if is_new {
            *self = Remembered {
                fence: Some(fence),
                memory: M::default(),
            };
        }
        (&mut self.memory, is_new)
    }
}

/// One round under one tenure.
pub(crate) struct Round<'a, P: Ports> {
    pub ctx: &'a Context<P>,
    pub held: Held,
}

impl<'a, P: Ports> Round<'a, P> {
    /// A round of the tenure held now.
    pub(crate) fn begin(ctx: &'a Context<P>) -> Result<Self> {
        match ctx.tenure.current() {
            Some(held) => Ok(Round { ctx, held }),
            None => NotHolderSnafu.fail(),
        }
    }

    /// The registry with what changed since the last read.
    pub(crate) async fn registry(&self) -> Result<Arc<Registry>> {
        let followed = self.ctx.registry.refresh(&self.ctx.store).await;
        followed.map_err(call("read the node registry"))
    }

    /// Runs `body` as `step` for at most `budget`, where the tenure is still held. Answers what
    /// it did, or nothing where it failed or its time ran out.
    pub(crate) async fn step<T>(
        &self,
        step: Step,
        budget: Duration,
        body: impl Future<Output = Result<T>>,
    ) -> Result<Option<T>> {
        let ctx = self.ctx;
        if !ctx.tenure.holds_fence(self.held.fence) {
            return NotHolderSnafu.fail();
        }
        let started = tokio::time::Instant::now();
        let ended = tokio::time::timeout(budget, body).await;
        let took = started.elapsed();
        ctx.metrics.step_seconds.with(step).observe_duration(took);
        match ended {
            Ok(Ok(done)) => {
                let now = ctx.now_ms() / 1_000;
                (ctx.metrics.step_last_success_timestamp_seconds.with(step)).set(now);
                Ok(Some(done))
            }
            Ok(Err(error)) => {
                ctx.metrics.steps_failed_total.with(step).inc();
                tracing::warn!(?step, error = %error, "a step of the tenure holder failed");
                Ok(None)
            }
            Err(_) => {
                ctx.metrics.steps_cut_total.with(step).inc();
                tracing::warn!(
                    ?step,
                    ?budget,
                    "a step's time ran out: the next round goes on"
                );
                Ok(None)
            }
        }
    }
}

/// What the judgement round remembers.
#[derive(Debug, Default)]
struct Memory {
    reap: reap::ReapMemory,
    targets: targets::TargetsMemory,
    tombstones: tombstones::PruneMemory,
    expiry: expiry::ExpiryMemory,
    quota: quota::QuotaMemory,
    settle: settle::SettleMemory,
    retired: retired::RetiredMemory,
    notices: notices::NoticeMemory,
}

/// The judgement round of one process.
pub struct MasterRound<P: Ports> {
    ctx: Arc<Context<P>>,
    policies: Arc<Policies>,
    memory: tokio::sync::Mutex<Remembered<Memory>>,
}

impl<P: Ports> std::fmt::Debug for MasterRound<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterRound").finish_non_exhaustive()
    }
}

impl<P: Ports> MasterRound<P> {
    /// The round of `ctx`, sharing `policies` with the warm controller.
    pub fn new(ctx: Arc<Context<P>>, policies: Arc<Policies>) -> Self {
        MasterRound {
            ctx,
            policies,
            memory: tokio::sync::Mutex::default(),
        }
    }

    /// One round, while the tenure is held.
    pub async fn round(&self) -> Result<()> {
        let ctx = &*self.ctx;
        let round = Round::begin(ctx)?;
        let held = round.held;
        let mut memory = self.memory.lock().await;
        let (memory, _) = memory.under(held.fence);
        let registry = round.registry().await?;
        // A stream that is opened after the loss of the tenure would stay open.
        let admitted: Vec<_> = registry.admitted_records().cloned().collect();
        let watched = (ctx.tenure).if_held(held.fence, || ctx.facts.watch(&admitted));
        if watched.is_none() {
            return NotHolderSnafu.fail();
        }
        let mut facts = RoundFacts::of(ctx);
        let now_ms = ctx.now_ms();
        let speaking = facts.views.iter().filter(|view| view.live(now_ms)).count();
        let silent = admitted.len().saturating_sub(speaking);
        let silent = i64::try_from(silent).unwrap_or(i64::MAX);
        ctx.metrics.nodes_without_stream.set(silent);
        let has_none = |node: &&NodeRecord| !ctx.nodes.holds_token(&node.instance.node_id);
        let without_token = admitted.iter().filter(has_none).count();
        let without_token = i64::try_from(without_token).unwrap_or(i64::MAX);
        ctx.metrics.nodes_without_token.set(without_token);
        let is_open = |node: &&NodeRecord| {
            let stated = node.cpu.meltdown.as_deref();
            stated.is_some_and(|line| line.starts_with("Vulnerable"))
        };
        let open = admitted.iter().filter(is_open).count();
        let open = i64::try_from(open).unwrap_or(i64::MAX);
        ctx.metrics.nodes_open_to_meltdown.set(open);

        let probed = ctx.settings.probe_timeout + budget::REAP;
        let body = reap::run(ctx, &registry, &mut facts, &mut memory.reap, held);
        round.step(Step::Reap, probed, body).await?;
        // The probes took their time: the steps behind them look again.
        facts.views = RoundFacts::of(ctx).views;
        // A resume that is pending has a user who waits: it goes before what no user waits for.
        let body = settle::run(ctx, &registry, &facts, &memory.settle, held);
        round.step(Step::Settle, budget::SETTLE, body).await?;
        let policies = &self.policies;
        let body = targets::run(ctx, &registry, &facts, policies, &mut memory.targets, held);
        round.step(Step::Targets, budget::TARGETS, body).await?;
        let body = quota::run(ctx, &registry, policies, &mut memory.quota, held);
        round.step(Step::Quota, budget::QUOTA, body).await?;
        let body = tombstones::run(ctx, &mut memory.tombstones, held);
        round.step(Step::Prune, budget::PRUNE, body).await?;
        let body = expiry::run(ctx, &mut memory.expiry, held);
        round.step(Step::Expire, budget::EXPIRE, body).await?;
        // What ends with a lost host owes notices, which go out behind it.
        let body = retired::run(ctx, &mut memory.retired, held);
        round.step(Step::Retired, budget::RETIRED, body).await?;
        let body = notices::run(ctx, &registry, &facts, &mut memory.notices, held);
        round.step(Step::Notices, budget::NOTICES, body).await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
