//! The worker's loops. No loop waits on another:
//!
//! | Loop | Runs on | Period |
//! |---|---|---|
//! | Tenure renewal | Every replica | A third of the lease |
//! | Operation reconciliation | Every replica | `interval` |
//! | Master round | The tenure holder only | `interval` |
//! | Warm controller | The tenure holder only | `warm.interval` |

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_identity::ProcessEpoch;
use tokio::sync::watch;

use crate::context::{Context, Ports};
use crate::master::{MasterRound, Policies};
use crate::metrics::{ClaimOutcome, Loop};
use crate::reconcile::Reconciler;
use crate::tenure::Claim;
use crate::warm::WarmController;

/// The worker of one process.
pub struct Worker<P: Ports> {
    ctx: Arc<Context<P>>,
    reconciler: Arc<Reconciler<P>>,
    master: Arc<MasterRound<P>>,
    warm: Arc<WarmController<P>>,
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
            master: Arc::new(MasterRound::new(Arc::clone(&ctx), Arc::clone(&policies))),
            warm: Arc::new(WarmController::new(Arc::clone(&ctx), policies, epoch)),
            held: AtomicBool::new(false),
            ctx,
        }
    }

    /// One tenure claim; a lost tenure releases what the holder held.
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
            self.release().await;
        }
        claim
    }

    async fn release(&self) {
        self.master.release().await;
        self.warm.release().await;
    }

    /// One reconciliation round.
    pub async fn reconcile(&self) {
        self.ctx.metrics.rounds_total.with(Loop::Reconcile).inc();
        if let Err(error) = self.reconciler.round().await {
            tracing::warn!(error = %error, "a reconciliation round failed");
        }
    }

    /// One master round, when this replica holds the tenure.
    pub async fn master(&self) {
        if !self.ctx.tenure.holds() {
            return;
        }
        self.ctx.metrics.rounds_total.with(Loop::Master).inc();
        if let Err(error) = self.master.round().await {
            tracing::warn!(error = %error, "a master round failed");
        }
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
        match self.warm.round().await {
            Ok(report) => tracing::debug!(?report, "a warm round ended"),
            Err(error) => tracing::warn!(error = %error, "a warm round failed"),
        }
    }

    /// Runs every loop until `shutdown` completes.
    pub async fn run(self: Arc<Self>, shutdown: impl Future<Output = ()> + Send) {
        let (stop_tx, stop_rx) = watch::channel(false);
        let dispatch = stop_rx.clone();
        let s = &self.ctx.settings;
        let tenure_period = (s.lease_ttl / 3).max(Duration::from_millis(100));
        let mut handles = vec![
            spawn_loop(
                Arc::clone(&self),
                tenure_period,
                stop_rx.clone(),
                |w| async move {
                    w.claim().await;
                },
            ),
            spawn_loop(
                Arc::clone(&self),
                s.interval,
                stop_rx.clone(),
                |w| async move {
                    w.reconcile().await;
                },
            ),
            spawn_loop(
                Arc::clone(&self),
                s.interval,
                stop_rx.clone(),
                |w| async move {
                    w.master().await;
                },
            ),
            spawn_loop(
                Arc::clone(&self),
                s.warm.interval,
                stop_rx,
                |w| async move {
                    w.warm().await;
                },
            ),
        ];
        // The passes start when they are due, not when a round comes.
        let passes = Arc::clone(&self.reconciler);
        handles.push(tokio::spawn(async move { passes.dispatch(dispatch).await }));
        shutdown.await;
        let _ = stop_tx.send(true);
        for handle in handles {
            let _ = handle.await;
        }
        self.ctx.tenure.drop_held();
        self.release().await;
    }
}

fn spawn_loop<P, F, Fut>(
    worker: Arc<Worker<P>>,
    period: Duration,
    mut stop: watch::Receiver<bool>,
    body: F,
) -> tokio::task::JoinHandle<()>
where
    P: Ports,
    F: Fn(Arc<Worker<P>>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(period);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = ticker.tick() => body(Arc::clone(&worker)).await,
                _ = stop.changed() => return,
            }
        }
    })
}

#[cfg(test)]
#[path = "worker.test.rs"]
mod tests;
