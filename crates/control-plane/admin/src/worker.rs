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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use agentrun_identity::ProcessEpoch;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::config::Settings;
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

/// How long after the holder's last round its tenure is given back. What that round sent last has
/// arrived by then: a warm create carries no fence, and a claim would take the tenure again.
const GIVE_BACK_AFTER: Duration = Duration::from_secs(1);

/// How long the store has to take the tenure back.
const GIVE_BACK_WITHIN: Duration = Duration::from_secs(2);

/// How many periods a loop may let pass before its next round ends, besides the time of the
/// longest call.
const QUIET_PERIODS: u32 = 6;

/// When each loop last ended a round. A replica without the tenure ends the holder's rounds at
/// once, so a loop that is silent hangs, whichever it is.
#[derive(Debug)]
struct Pulses {
    since: Instant,
    loops: [Pulse; 6],
}

#[derive(Debug)]
struct Pulse {
    of: Loop,
    period: Duration,
    /// The most time from one end to the next.
    within: Duration,
    /// Milliseconds after `since`.
    ended_at: AtomicU64,
}

impl Pulses {
    fn new(settings: &Settings) -> Self {
        let tenure = (settings.lease_ttl / 3).max(Duration::from_millis(100));
        let interval = settings.interval;
        let pulse = |(of, period)| Pulse {
            of,
            period,
            within: period * QUIET_PERIODS + settings.start_timeout,
            ended_at: AtomicU64::new(0),
        };
        let loops = [
            (Loop::Tenure, tenure),
            (Loop::Reconcile, interval),
            (Loop::Contacts, interval),
            (Loop::Master, interval),
            (Loop::Moves, interval),
            (Loop::Warm, settings.warm.interval),
        ];
        Pulses {
            since: Instant::now(),
            loops: loops.map(pulse),
        }
    }

    fn now(&self) -> u64 {
        u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// The loop that ended no round in its time.
    fn silent(&self) -> Option<Loop> {
        let now = self.now();
        let is_silent = |pulse: &&Pulse| {
            let quiet = now.saturating_sub(pulse.ended_at.load(Ordering::Relaxed));
            Duration::from_millis(quiet) > pulse.within
        };
        self.loops.iter().find(is_silent).map(|pulse| pulse.of)
    }
}

/// The worker of one process.
pub struct Worker<P: Ports> {
    ctx: Arc<Context<P>>,
    reconciler: Arc<Reconciler<P>>,
    contacts: ContactRound<P>,
    master: MasterRound<P>,
    moves: MoveRound<P>,
    warm: WarmController<P>,
    held: AtomicBool,
    pulses: Pulses,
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
            pulses: Pulses::new(&ctx.settings),
            ctx,
        }
    }

    /// Whether every loop ended a round within its time, or why this process is started again. One
    /// that holds no tenure is as live as the one that does.
    pub fn is_live(&self) -> std::result::Result<(), &'static str> {
        let Some(silent) = self.pulses.silent() else {
            return Ok(());
        };
        tracing::error!(which = ?silent, "a loop ended no round in its time");
        Err("a loop ended no round in its time")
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
        let round = async {
            let report = self.warm.round().await?;
            tracing::debug!(?report, "a warm round ended");
            Ok(())
        };
        self.holding(Loop::Warm, round).await;
    }

    /// One round of `which`.
    async fn round(&self, which: Loop) {
        match which {
            Loop::Tenure => drop(self.claim().await),
            Loop::Reconcile => self.reconcile().await,
            Loop::Contacts => self.contacts().await,
            Loop::Master => self.master().await,
            Loop::Moves => self.moves().await,
            Loop::Warm => self.warm().await,
        }
    }

    /// Runs the `nth` loop, a round every period of it, until `stop`, which also drops the round
    /// that runs then.
    async fn repeat(self: Arc<Self>, nth: usize, mut stop: watch::Receiver<bool>) {
        let pulse = &self.pulses.loops[nth];
        let mut ticker = tokio::time::interval(pulse.period);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let rounds = async {
            loop {
                ticker.tick().await;
                self.round(pulse.of).await;
                pulse.ended_at.store(self.pulses.now(), Ordering::Relaxed);
            }
        };
        tokio::select! {
            () = rounds => {}
            _ = stop.wait_for(|is_stopping| *is_stopping) => {}
        }
    }

    /// Runs every loop until `shutdown` completes. The holder's rounds end at once then; the
    /// passes that run have [`STOP_GRACE`], and the tenure goes back to the store beside them.
    pub async fn run(self: Arc<Self>, shutdown: impl Future<Output = ()> + Send) {
        let (stop_tx, stop_rx) = watch::channel(false);
        let loops: Vec<_> = (0..self.pulses.loops.len())
            .map(|nth| tokio::spawn(Arc::clone(&self).repeat(nth, stop_rx.clone())))
            .collect();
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
        let was_held = self.ctx.tenure.drop_held();
        self.release();
        let settle = async {
            let passes = self.reconciler.settled();
            if tokio::time::timeout(STOP_GRACE, passes).await.is_err() {
                tracing::warn!("passes still run at the end of the stop: their leases run out");
            }
        };
        let give_back = async {
            if was_held {
                tokio::time::sleep(GIVE_BACK_AFTER).await;
                let given = self.ctx.tenure.give_back(&self.ctx.store);
                let _ = tokio::time::timeout(GIVE_BACK_WITHIN, given).await;
            }
        };
        tokio::join!(settle, give_back);
    }
}

#[cfg(test)]
#[path = "worker.test.rs"]
mod tests;
