//! The worker's loops. No loop waits on another:
//!
//! | Loop | Runs on | Period |
//! |---|---|---|
//! | Tenure renewal | Every replica | A third of the lease |
//! | Operation reconciliation | Every replica | `interval` |
//! | Contacts and deadlines | The tenure holder only | `interval`; a pass each snapshot interval |
//! | Judgement of nodes and resumes | The tenure holder only | `interval` |
//! | Moves | The tenure holder only | `interval` |
//! | Warm controller | The tenure holder only | `warm.interval` |
//!
//! A holder's round is dropped where it waits once its tenure is lost, and at a stop: each call
//! that it sent carries the fence, or is one that a repeat does not double.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_identity::ProcessEpoch;
use tokio::sync::watch;

use crate::context::{Context, Ports};
use crate::error::Result;
use crate::facts::FactView;
use crate::master::contact::ContactRound;
use crate::master::moves::MoveRound;
use crate::master::{MasterRound, Policies};
use crate::metrics::{ClaimOutcome, Loop};
use crate::reconcile::Reconciler;
use crate::tenure::Claim;
use crate::warm::WarmController;

/// How long a stop waits for the passes that run: what they did so far they write down. The
/// store takes back the leases of the others by itself.
pub const STOP_GRACE: Duration = Duration::from_secs(10);

/// The worker of one process.
pub struct Worker<P: Ports> {
    ctx: Arc<Context<P>>,
    reconciler: Arc<Reconciler<P>>,
    contacts: ContactRound<P>,
    master: MasterRound<P>,
    moves: MoveRound<P>,
    warm: WarmController<P>,
    held: AtomicBool,
}

impl<P: Ports> std::fmt::Debug for Worker<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Worker").field("ctx", &self.ctx).finish()
    }
}

impl<P: Ports> Worker<P> {
    /// The worker of `ctx`; its passes hold operation leases under `worker_id` and this
    /// process's epoch.
    pub fn new(ctx: Arc<Context<P>>, epoch: ProcessEpoch) -> Self {
        let policies = Arc::new(Policies::default());
        let holder = format!("{}/{}", ctx.settings.worker_id, epoch);
        Worker {
            reconciler: Arc::new(Reconciler::new(Arc::clone(&ctx), holder)),
            contacts: ContactRound::new(Arc::clone(&ctx)),
            master: MasterRound::new(Arc::clone(&ctx), Arc::clone(&policies)),
            moves: MoveRound::new(Arc::clone(&ctx)),
            warm: WarmController::new(Arc::clone(&ctx), policies, epoch),
            held: AtomicBool::new(false),
            ctx,
        }
    }

    /// One tenure claim; a lost tenure closes the holder's streams. It waits for the store and
    /// for nothing else.
    pub async fn claim(&self) -> Claim {
        let ctx = &self.ctx;
        let claim = ctx.tenure.claim(&ctx.store).await;
        let outcome = match claim {
            Claim::Acquired { fence } => {
                tracing::info!(fence, "this replica holds the cell tenure");
                ClaimOutcome::Acquired
            }
            Claim::Renewed => ClaimOutcome::Renewed,
            Claim::Elsewhere => ClaimOutcome::Elsewhere,
            Claim::Refused => ClaimOutcome::Refused,
            Claim::Unanswered => ClaimOutcome::Unanswered,
        };
        ctx.metrics.tenure_claims_total.with(outcome).inc();
        ctx.metrics.rounds_total.with(Loop::Tenure).inc();
        let holds = ctx.tenure.holds();
        ctx.metrics.tenure_held.set(i64::from(holds));
        let was = self.held.swap(holds, Ordering::SeqCst);
        if was && !holds {
            tracing::warn!("this replica lost the cell tenure");
            self.release();
        }
        claim
    }

    fn release(&self) {
        self.ctx.facts.release();
        self.ctx.metrics.forget_cell();
    }

    /// Runs one round of a loop that is the tenure holder's, while it is that.
    async fn holding(&self, which: Loop, round: impl Future<Output = Result<()>>) {
        let ctx = &self.ctx;
        let Some(held) = ctx.tenure.current() else {
            return;
        };
        ctx.metrics.rounds_total.with(which).inc();
        let started = tokio::time::Instant::now();
        let ended = ctx.tenure.while_held(held.fence, round).await;
        let took = started.elapsed();
        ctx.metrics.round_seconds.with(which).observe_duration(took);
        match ended {
            Some(Ok(())) => {}
            Some(Err(error)) => tracing::warn!(?which, error = %error, "a round failed"),
            None => tracing::info!(?which, "a round ended with its tenure"),
        }
    }

    /// One reconciliation round.
    pub async fn reconcile(&self) {
        let metrics = &self.ctx.metrics;
        metrics.rounds_total.with(Loop::Reconcile).inc();
        let started = tokio::time::Instant::now();
        if let Err(error) = self.reconciler.round().await {
            tracing::warn!(error = %error, "a reconciliation round failed");
        }
        let took = started.elapsed();
        (metrics.round_seconds.with(Loop::Reconcile)).observe_duration(took);
    }

    /// One round of contacts and deadlines, when this replica holds the tenure.
    pub async fn contacts(&self) {
        self.holding(Loop::Contacts, self.contacts.round()).await;
    }

    /// One round that judges nodes and settles resumes, when this replica holds the tenure.
    pub async fn master(&self) {
        self.holding(Loop::Master, self.master.round()).await;
    }

    /// One round of the moves, when this replica holds the tenure.
    pub async fn moves(&self) {
        self.holding(Loop::Moves, self.moves.round()).await;
    }

    /// One warm round, when this replica holds the tenure.
    pub async fn warm(&self) {
        if !self.ctx.tenure.holds() {
            return;
        }
        // A round's calls each need a call timeout of tenure left: a renewal first, so a round
        // whose tick meets the renewal's does not find the lease a period short and do nothing.
        if self
            .ctx
            .tenure
            .remaining()
            .is_none_or(|left| left <= self.ctx.settings.call_timeout.saturating_mul(2))
        {
            self.claim().await;
        }
        let round = async {
            let report = self.warm.round().await?;
            tracing::debug!(?report, "a warm round ended");
            Ok(())
        };
        self.holding(Loop::Warm, round).await;
    }

    /// Runs every loop until `shutdown` completes. The holder's rounds end at once then; the
    /// passes that run have [`STOP_GRACE`].
    pub async fn run(self: Arc<Self>, shutdown: impl Future<Output = ()> + Send) {
        let (stop_tx, stop_rx) = watch::channel(false);
        let s = &self.ctx.settings;
        let (interval, warm) = (s.interval, s.warm.interval);
        let tenure = (s.lease_ttl / 3).max(Duration::from_millis(100));
        let start = |period, body| spawn_loop(Arc::clone(&self), period, stop_rx.clone(), body);
        let loops = [
            start(tenure, |w| {
                Box::pin(async move {
                    w.claim().await;
                })
            }),
            start(interval, |w| Box::pin(async move { w.reconcile().await })),
            start(interval, |w| Box::pin(async move { w.contacts().await })),
            start(interval, |w| Box::pin(async move { w.master().await })),
            start(interval, |w| Box::pin(async move { w.moves().await })),
            start(warm, |w| Box::pin(async move { w.warm().await })),
        ];
        // The passes start when they are due, not when a round comes.
        let passes = Arc::clone(&self.reconciler);
        let stop = stop_rx.clone();
        let dispatch = tokio::spawn(async move { passes.dispatch(stop).await });
        shutdown.await;
        stop_tx.send_replace(true);
        for handle in loops {
            let _ = handle.await;
        }
        let _ = dispatch.await;
        self.ctx.tenure.drop_held();
        self.release();
        let passes = self.reconciler.settled();
        if tokio::time::timeout(STOP_GRACE, passes).await.is_err() {
            tracing::warn!("passes still run at the end of the stop: their leases run out");
        }
    }
}

type Body = std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;

/// Runs `body` every `period` until `stop`, which also drops the one that runs then.
fn spawn_loop<P: Ports>(
    worker: Arc<Worker<P>>,
    period: Duration,
    mut stop: watch::Receiver<bool>,
    body: fn(Arc<Worker<P>>) -> Body,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(period);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let rounds = async {
            loop {
                ticker.tick().await;
                body(Arc::clone(&worker)).await;
            }
        };
        tokio::select! {
            () = rounds => {}
            _ = stop.wait_for(|is_stopping| *is_stopping) => {}
        }
    })
}

#[cfg(test)]
#[path = "worker.test.rs"]
mod tests;
