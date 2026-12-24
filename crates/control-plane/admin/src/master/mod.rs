//! The master round: the tenure holder's work, each round, in order.
//!
//! 1. **Adopt**: on a takeover, dial every admitted node's fact stream and forget what the mirror
//!    wrote under the old fence.
//! 2. **Contact and deadlines** ([`contact`]).
//! 3. **Template targets** ([`targets`]).
//! 4. **Tombstones** ([`tombstones`]).
//! 5. **Quota** ([`quota`]).
//! 6. **Reap** ([`reap`]).
//! 7. **Settle** pending archived resumes ([`settle`]).
//! 8. **Notices** ([`notices`]).
//! 9. **Replicas** ([`replicas`]).
//! 10. **Handoffs** and **evacuations** ([`handoffs`], [`evacuation`]).
//!
//! Every step runs only while the tenure is held at the fence the round started with; a step
//! that fails is logged and the next one runs.

use std::collections::BTreeSet;
use std::sync::Arc;

use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::TenantPolicySnapshot;
use std::sync::RwLock;

use crate::context::{Context, Ports};
use crate::error::{AdminError, CallError, NotHolderSnafu, Result};
use crate::facts::{FactView, NodeIdentity};
use crate::tenure::Held;

pub mod contact;
pub mod evacuation;
pub mod handoffs;
pub mod notices;
pub mod quota;
pub mod reap;
pub mod replicas;
pub mod settle;
pub mod targets;
pub mod tombstones;

/// Calls one step sends at once.
pub const STEP_CONCURRENCY: usize = 16;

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

/// What one round saw, shared by its later steps.
#[derive(Clone, Debug, Default)]
pub struct RoundFacts {
    /// Nodes this round's probes found unreachable.
    pub unreachable: BTreeSet<NodeIdentity>,
}

/// What persists between rounds.
#[derive(Debug, Default)]
pub struct Memory {
    adopted_fence: Option<u64>,
    contact: contact::ContactMemory,
    targets: targets::TargetsMemory,
    tombstones: tombstones::PruneMemory,
    quota: quota::QuotaMemory,
    settle: settle::SettleMemory,
    notices: notices::NoticeMemory,
    handoffs: handoffs::HandoffMemory,
    evacuation: evacuation::EvacuationMemory,
}

/// The master round of one process.
pub struct MasterRound<P: Ports> {
    ctx: Arc<Context<P>>,
    policies: Arc<Policies>,
    memory: tokio::sync::Mutex<Memory>,
}

impl<P: Ports> std::fmt::Debug for MasterRound<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterRound").finish_non_exhaustive()
    }
}

pub(crate) fn call(what: &'static str) -> impl FnOnce(CallError) -> AdminError {
    move |source| AdminError::Call {
        what,
        source,
        location: snafu::location!(),
    }
}

impl<P: Ports> MasterRound<P> {
    /// The round of `ctx`, sharing `policies` with the warm controller.
    pub fn new(ctx: Arc<Context<P>>, policies: Arc<Policies>) -> Self {
        MasterRound {
            ctx,
            policies,
            memory: tokio::sync::Mutex::new(Memory::default()),
        }
    }

    fn held(&self, fence: u64) -> Result<Held> {
        match self.ctx.tenure.current() {
            Some(h) if h.fence == fence => Ok(h),
            _ => NotHolderSnafu.fail(),
        }
    }

    /// The tenure ended: close the streams and forget what was written under it.
    pub async fn release(&self) {
        self.ctx.facts.release();
        self.ctx.deadlines.forget();
        let mut memory = self.memory.lock().await;
        // The pushed revision outlives the tenure: the next one may carry the same fence.
        let targets = memory.targets.ended();
        *memory = Memory {
            targets,
            ..Memory::default()
        };
    }

    /// One round, while the tenure is held.
    pub async fn round(&self) -> Result<()> {
        let ctx = &self.ctx;
        let Some(start) = ctx.tenure.current() else {
            return NotHolderSnafu.fail();
        };
        let fence = start.fence;
        let mut memory = self.memory.lock().await;
        let followed = ctx.registry.refresh(&ctx.store).await;
        let registry = followed.map_err(call("read the node registry"))?;

        // 1. Adopt.
        if memory.adopted_fence != Some(fence) {
            ctx.deadlines.forget();
            memory.contact = contact::ContactMemory::default();
            memory.targets.forget_acks();
            memory.adopted_fence = Some(fence);
        }
        ctx.facts.watch(&registry.admitted_records());
        let mut facts = RoundFacts::default();

        macro_rules! step {
            ($name:literal, |$held:ident| $body:expr) => {{
                let $held = self.held(fence)?;
                if let Err(error) = $body.await {
                    tracing::warn!(step = $name, error = %error, "a master round step failed");
                }
            }};
        }

        step!("contact", |held| contact::run(
            ctx,
            &registry,
            &mut memory.contact,
            held
        ));
        step!("targets", |held| targets::run(
            ctx,
            &registry,
            &self.policies,
            &mut memory.targets,
            held
        ));
        step!("tombstones", |held| tombstones::run(
            ctx,
            &mut memory.tombstones,
            held
        ));
        step!("quota", |held| quota::run(
            ctx,
            &registry,
            &self.policies,
            &mut memory.quota,
            held
        ));
        step!("reap", |held| reap::run(ctx, &registry, &mut facts, held));
        step!("settle", |held| settle::run(
            ctx,
            &registry,
            &facts,
            &mut memory.settle,
            held
        ));
        step!("notices", |held| notices::run(
            ctx,
            &registry,
            &mut memory.notices,
            held
        ));
        if let Some(migrator) = &ctx.migrator {
            step!("replicas", |held| replicas::run(
                ctx, migrator, &registry, held
            ));
            step!("handoffs", |held| handoffs::run(
                ctx,
                migrator,
                &mut memory.handoffs,
                held
            ));
            step!("evacuations", |held| evacuation::run(
                ctx,
                migrator,
                &registry,
                &mut memory.evacuation,
                held
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
