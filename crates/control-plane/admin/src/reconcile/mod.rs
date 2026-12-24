//! Operation reconciliation, on every replica. [`Reconciler::round`] ends the operations past
//! their deadline and refreshes the set of open ones; [`Reconciler::dispatch`] looks each second
//! for new ones and starts a pass (a task of its own, under its own lease) for each coordinated
//! operation that is due, at most 32 at once. [`queue`] says which operation is due, so one that
//! waits for its node takes no place, and a place that a pass gives back is taken at once.
//!
//! | Kind | Driver | A pass | At its deadline |
//! |---|---|---|---|
//! | `fork` | Coordinator | [`fork`] | The pass settles each child and ends the fork |
//! | `template_prepare` | Coordinator | [`prepare`] | The pass fails it `attempt_expired` |
//! | `template_publish` | Coordinator | [`publish`] | The pass fails it `operation_outcome_ambiguous`: the node may have finished |
//! | `toolkit_build` | Coordinator | [`toolkit`] | The pass fails it `attempt_expired`; the store fails its toolkit in the same write |
//! | `pause`, `migrate` | Node | None | The round fails it `operation_outcome_ambiguous` |
//!
//! The round is the last resort of the coordinated kinds, a minute after their deadline. Nothing
//! re-sends an accepted node-driven operation, and a pass never repeats a side effect only
//! because time passed: each node call is idempotent under the operation's ID or fence.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{
    InternalError, InternalErrorCode, InternalOperationView, NodeNoticeBatch, OperationEventBatch,
    OperationFailureRequest, OperationKind, OperationPhase, OperationStatus,
    OperationUpdateRequest, StoreTemplateRecord,
};
use parking_lot::Mutex;
use serde_json::Value;
use tokio::sync::{Notify, watch};

use crate::context::{Context, Ports};
use crate::error::{AdminError, CallError, Result};
use crate::join::join_limited;
use crate::metrics::PassKind;
use crate::registry::Registry;
use crate::store::StoreApi;

pub mod fork;
pub mod lease;
pub mod prepare;
pub mod publication;
pub mod publish;
pub mod queue;
pub mod toolkit;

pub use lease::{Acquired, Lease};
pub use queue::{Outcome, PASSES_MAX, Queue};

/// Open operations one page of a round's sweep reads at most.
pub const PENDING_PAGE: u32 = 1024;

/// Pages of open operations one round reads at most; the next round goes on where it stopped.
pub const PENDING_PAGES: usize = 16;

/// Expired operations one page reads at most.
pub const EXPIRED_PAGE: u32 = 256;

/// Pages of expired operations one round reads at most.
pub const EXPIRED_PAGES: usize = 4;

/// Expired operations a round ends at once.
pub const EXPIRE_CONCURRENCY: usize = 16;

/// How long after its deadline the round ends an operation that a pass coordinates: the pass has
/// this long to end it first, under its lease.
pub const LAST_RESORT_MS: i64 = 60_000;

/// How often a process looks for operations accepted since it last looked. The read is an index
/// scan behind the last horizon, which is empty where nothing was accepted.
pub const FEED_PERIOD: Duration = Duration::from_secs(1);

/// The kinds of operation the worker coordinates: the only ones its sweep reads, so a crowd of
/// open pauses or migrations, which nodes and API servers drive, never hides a fork.
pub const COORDINATED: [OperationKind; 4] = [
    OperationKind::Fork,
    OperationKind::TemplatePrepare,
    OperationKind::TemplatePublish,
    OperationKind::ToolkitBuild,
];

/// Whether the worker coordinates operations of `kind`.
pub fn coordinated(kind: OperationKind) -> bool {
    COORDINATED.contains(&kind)
}

/// Whether an operation has ended.
pub fn terminal(status: OperationStatus) -> bool {
    matches!(status, OperationStatus::Completed | OperationStatus::Failed)
}

/// An error the worker writes in its own `words`, which the operation's tenant reads too.
pub fn internal_error(
    code: InternalErrorCode,
    words: &'static str,
    retryable: bool,
) -> InternalError {
    InternalError {
        public_detail: Some(words.to_owned()),
        ..untold_error(code, words, retryable)
    }
}

/// What a refusal said, for the operation it ends; `words` where it says nothing.
pub fn told(refusal: &crate::error::CallError, words: &'static str) -> InternalError {
    let body = refusal.body().cloned();
    body.unwrap_or_else(|| internal_error(InternalErrorCode::Internal, words, false))
}

/// An error whose `message` another process wrote or that quotes one: it is for the operator, and
/// the tenant reads the text of `code`.
pub fn untold_error(
    code: InternalErrorCode,
    message: impl Into<String>,
    retryable: bool,
) -> InternalError {
    InternalError {
        code,
        message: message.into(),
        public_detail: None,
        retryable,
        request_id: agentrun_identity::Uuid::now_v7(),
    }
}

/// The code that an operation of `kind` ends with at its deadline.
pub fn deadline_code(kind: OperationKind) -> InternalErrorCode {
    match kind {
        // The node may have finished without anybody hearing it.
        OperationKind::Pause | OperationKind::Migrate | OperationKind::TemplatePublish => {
            InternalErrorCode::OperationOutcomeAmbiguous
        }
        OperationKind::Fork | OperationKind::TemplatePrepare | OperationKind::ToolkitBuild => {
            InternalErrorCode::AttemptExpired
        }
    }
}

/// Whether an operation is past its deadline at `now_ms`.
pub fn past_deadline(view: &InternalOperationView, now_ms: i64) -> bool {
    view.deadline.is_some_and(|deadline| deadline <= now_ms)
}

/// The error of an operation that its pass or the round ends at its deadline.
pub(crate) fn deadline_error(kind: OperationKind) -> InternalError {
    internal_error(
        deadline_code(kind),
        "the operation passed its deadline",
        false,
    )
}

/// Whether the round ends an open operation at `now_ms`, and with which code: at its deadline
/// where nobody coordinates it, else [`LAST_RESORT_MS`] later.
pub fn expiry(view: &InternalOperationView, now_ms: i64) -> Option<InternalErrorCode> {
    let grace = if coordinated(view.kind) {
        LAST_RESORT_MS
    } else {
        0
    };
    let past = past_deadline(view, now_ms.saturating_sub(grace));
    (past && !terminal(view.status)).then(|| deadline_code(view.kind))
}

fn pass_kind(kind: OperationKind) -> Option<PassKind> {
    match kind {
        OperationKind::Fork => Some(PassKind::Fork),
        OperationKind::TemplatePrepare => Some(PassKind::TemplatePrepare),
        OperationKind::TemplatePublish => Some(PassKind::TemplatePublish),
        OperationKind::ToolkitBuild => Some(PassKind::ToolkitBuild),
        OperationKind::Pause | OperationKind::Migrate => None,
    }
}

pub(crate) fn call(what: &'static str) -> impl FnOnce(CallError) -> AdminError {
    move |source| AdminError::Call {
        what,
        source,
        location: snafu::location!(),
    }
}

/// The write of an operation as `view` has it, under `lease`.
pub(crate) fn update_of(lease: &Lease, view: &InternalOperationView) -> OperationUpdateRequest {
    OperationUpdateRequest {
        expected_revision: view.revision,
        holder: lease.holder().to_owned(),
        lease_fence: lease.fence(),
        status: view.status,
        phase: view.phase,
        artifact_progress: view.artifact_progress.clone(),
        sandbox_progress: view.sandbox_progress,
        children: view.children.clone(),
        result: view.result.clone(),
        error: view.error.clone(),
    }
}

/// Writes a milestone of a pass, fenced by the operation's revision and the pass's lease. A
/// refusal of the lease marks it lost, so the pass sends nothing more. The result of work already
/// sent is written also while a renewal is unanswered: the store checks the holder and the fence.
pub async fn milestone<S: StoreApi>(
    store: &S,
    lease: &Lease,
    view: &InternalOperationView,
    change: impl FnOnce(&mut OperationUpdateRequest),
) -> Result<InternalOperationView> {
    lease.check_write()?;
    let mut update = update_of(lease, view);
    change(&mut update);
    match store.update_operation(view.operation_id, &update).await {
        Ok(next) => Ok(next),
        Err(error) => {
            if error.is(InternalErrorCode::LifecycleConflict) {
                lease.lose();
            }
            Err(call("write an operation's milestone")(error))
        }
    }
}

/// The result of an operation that ends with a template version: which one it made, or gave its
/// startup checkpoint `startup`. A caller starts from it without a look at the versions of the
/// name, the newest of which may be another build's.
fn version_result(version: &StoreTemplateRecord, startup: &str) -> HashMap<String, Value> {
    let template = serde_json::json!({
        "owner": version.owner,
        "name": version.name,
        "version": version.version,
        "artifact_id": version.artifact_id,
        "startup_artifact_id": startup,
    });
    HashMap::from([("template".to_owned(), template)])
}

/// Ends an operation as failed through its lease.
pub async fn fail_with<S: StoreApi>(
    store: &S,
    lease: &Lease,
    view: &InternalOperationView,
    error: InternalError,
) -> Result<InternalOperationView> {
    milestone(store, lease, view, |u| {
        u.status = OperationStatus::Failed;
        u.phase = OperationPhase::Finalizing;
        u.error = Some(error);
    })
    .await
}

/// What one round did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoundReport {
    /// Operations failed at their deadline.
    pub expired: Vec<agentrun_identity::Uuid>,
    /// Passes started.
    pub started: Vec<agentrun_identity::Uuid>,
}

/// The open operations of one kind that a sweep read.
#[derive(Clone, Copy, Debug, Default)]
struct Open {
    count: i64,
    oldest_ms: Option<i64>,
}

/// Where the reads go on.
#[derive(Debug, Default)]
struct Places {
    /// The stamp the next page of the sweep starts after.
    open: i64,
    /// The cursor the next page of expired operations starts after.
    expired: Option<String>,
    /// The horizon that the last look for new operations answered.
    fed: i64,
    /// What the sweep under way read so far, by kind.
    swept: [Open; COORDINATED.len()],
}

/// What the running passes share with the loop that starts them.
#[derive(Debug, Default)]
struct Running {
    queue: Mutex<Queue>,
    /// Told when a pass ended.
    ended: Notify,
}

/// The place of one running pass, which it gives back however it ends.
struct Seat {
    id: agentrun_identity::Uuid,
    running: Arc<Running>,
    clock: Arc<dyn crate::clock::Clock>,
    /// How the pass ended, and by which wall clock time its operation is to be looked at again.
    /// A pass that panicked set nothing.
    ended: (Outcome, Option<i64>),
}

impl Seat {
    fn end(&mut self, ended: (Outcome, Option<i64>)) {
        self.ended = ended;
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let now = self.clock.monotonic();
        let (outcome, by) = self.ended;
        let by = by.map(|by| {
            let left = by.saturating_sub(self.clock.now_ms());
            now + Duration::from_millis(u64::try_from(left).unwrap_or(0))
        });
        self.running.queue.lock().end(self.id, outcome, now, by);
        self.running.ended.notify_one();
    }
}

/// The reconciliation loop of one process.
pub struct Reconciler<P: Ports> {
    ctx: Arc<Context<P>>,
    holder: String,
    running: Arc<Running>,
    places: Mutex<Places>,
    /// The registry that a pass starts with; none until it was read once.
    registry: Mutex<Option<Arc<Registry>>>,
}

impl<P: Ports> std::fmt::Debug for Reconciler<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reconciler")
            .field("holder", &self.holder)
            .field("known", &self.running.queue.lock().len())
            .finish()
    }
}

impl<P: Ports> Reconciler<P>
where
    P::Store: Clone,
{
    /// The loop of `ctx`, whose passes hold leases as `holder`.
    pub fn new(ctx: Arc<Context<P>>, holder: String) -> Self {
        Reconciler {
            ctx,
            holder,
            running: Arc::new(Running::default()),
            places: Mutex::new(Places::default()),
            registry: Mutex::new(None),
        }
    }

    /// The operations whose pass runs in this process.
    pub fn running(&self) -> BTreeSet<agentrun_identity::Uuid> {
        self.running.queue.lock().running()
    }

    /// One round: the operations past their deadline end, the set of open ones is refreshed, and
    /// what is due starts. A part that fails holds up no other one; the first failure is
    /// answered.
    pub async fn round(&self) -> Result<RoundReport> {
        let mut report = RoundReport::default();
        let expired = self.end_expired(&mut report).await;
        let followed = self.follow().await;
        let swept = self.sweep().await;
        report.started = self.pump();
        expired.and(followed).and(swept).map(|()| report)
    }

    async fn follow(&self) -> Result<()> {
        let followed = self.ctx.registry.refresh(&self.ctx.store).await;
        let registry = followed.map_err(call("read the node registry"))?;
        *self.registry.lock() = Some(registry);
        Ok(())
    }

    /// Reads the open operations on from where the last round stopped. Once the sweep is whole,
    /// what it did not read has ended.
    async fn sweep(&self) -> Result<()> {
        for _ in 0..PENDING_PAGES {
            let after = self.places.lock().open;
            let page = self
                .ctx
                .store
                .pending_operations(&COORDINATED, after, PENDING_PAGE)
                .await
                .map_err(call("read pending operations"))?;
            self.offer(&page);
            let mut places = self.places.lock();
            for event in &page.events {
                let Some(kind) = COORDINATED.iter().position(|k| *k == event.operation.kind) else {
                    continue;
                };
                let open = &mut places.swept[kind];
                let created = event.operation.created_at;
                open.count += 1;
                open.oldest_ms = Some(open.oldest_ms.map_or(created, |at| at.min(created)));
            }
            places.open = page.next.unwrap_or(0);
            if page.next.is_none() {
                self.running.queue.lock().swept();
                let swept = std::mem::take(&mut places.swept);
                self.tell(&swept);
                return Ok(());
            }
        }
        Ok(())
    }

    fn tell(&self, swept: &[Open; COORDINATED.len()]) {
        let now = self.ctx.now_ms();
        for (kind, open) in COORDINATED.iter().zip(swept) {
            let Some(kind) = pass_kind(*kind) else {
                continue;
            };
            let age = open.oldest_ms.map_or(0, |at| now.saturating_sub(at).max(0));
            let metrics = self.ctx.metrics;
            metrics.open_operations.with(kind).set(open.count);
            metrics
                .oldest_open_operation_age_seconds
                .with(kind)
                .set(age / 1_000);
        }
    }

    /// Tells the queue of the operations of a page; answers how many are new to it.
    fn offer(&self, page: &OperationEventBatch) -> usize {
        let mut queue = self.running.queue.lock();
        let open = page.events.iter().map(|event| &event.operation);
        open.filter(|view| !terminal(view.status))
            .filter_map(|view| Some((view, pass_kind(view.kind)?)))
            .filter(|(view, kind)| queue.offer(view.operation_id, *kind, &view.tenant_id))
            .count()
    }

    /// Looks for operations accepted since the last look; answers how many it found. A crowd
    /// that one page does not hold is left to the sweep.
    pub async fn feed(&self) -> Result<usize> {
        let after = self.places.lock().fed;
        let page = self
            .ctx
            .store
            .pending_operations(&COORDINATED, after, PENDING_PAGE)
            .await
            .map_err(call("read new operations"))?;
        self.places.lock().fed = i64::try_from(page.current_revision).unwrap_or(after);
        let new = self.offer(&page);
        if new > 0 {
            // A node that a new operation names may be new too.
            self.follow().await?;
        }
        Ok(new)
    }

    /// Ends the operations past their deadline, read by their deadline and not from the sweep: the
    /// sweep does not read a pause or a migration, and live work must hide no expired one.
    async fn end_expired(&self, report: &mut RoundReport) -> Result<()> {
        let now = self.ctx.now_ms();
        for _ in 0..EXPIRED_PAGES {
            let after = self.places.lock().expired.clone();
            let page = self
                .ctx
                .store
                .expired_operations(now, after.as_deref(), EXPIRED_PAGE)
                .await
                .map_err(call("read expired operations"))?;
            let over = page
                .operations
                .iter()
                .filter(|view| expiry(view, now).is_some());
            let ends: Vec<_> = over.map(|view| self.expire(view)).collect();
            let ended = join_limited(ends, EXPIRE_CONCURRENCY).await;
            report.expired.extend(ended.into_iter().flatten());
            let last = page.next.is_none();
            self.places.lock().expired = page.next;
            if last {
                break;
            }
        }
        Ok(())
    }

    /// Starts the pass of every operation that is due while a place is free; answers them.
    pub fn pump(&self) -> Vec<agentrun_identity::Uuid> {
        let mut started = Vec::new();
        let Some(registry) = self.registry.lock().clone() else {
            return started;
        };
        loop {
            let now = self.ctx.clock.monotonic();
            let Some((id, kind)) = self.running.queue.lock().take(now) else {
                return started;
            };
            let mut seat = Seat {
                id,
                running: Arc::clone(&self.running),
                clock: Arc::clone(&self.ctx.clock),
                ended: (Outcome::Unanswered, None),
            };
            self.ctx.metrics.passes_total.with(kind).inc();
            started.push(id);
            let ctx = Arc::clone(&self.ctx);
            let registry = Arc::clone(&registry);
            let holder = self.holder.clone();
            tokio::spawn(async move {
                match run_pass(&ctx, &registry, id, &holder).await {
                    Ok(ended) => seat.end(ended),
                    // The whole chain: a call's context alone does not say what refused it.
                    Err(error) => {
                        tracing::debug!(operation_id = %id, error = ?error, "a pass ended early");
                    }
                }
            });
        }
    }

    /// Waits until no pass runs.
    pub async fn settled(&self) {
        loop {
            let ended = self.running.ended.notified();
            if self.running.queue.lock().running().is_empty() {
                return;
            }
            ended.await;
        }
    }

    /// Starts passes as they fall due, until `stop` says so.
    pub async fn dispatch(&self, mut stop: watch::Receiver<bool>) {
        let mut feed = tokio::time::interval(FEED_PERIOD);
        feed.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while !*stop.borrow() {
            self.pump();
            let next = self.running.queue.lock().next_due();
            let now = self.ctx.clock.monotonic();
            let wait = next.map_or(FEED_PERIOD, |at| at.saturating_sub(now));
            tokio::select! {
                changed = stop.changed() => if changed.is_err() {
                    return;
                },
                () = self.running.ended.notified() => {}
                () = tokio::time::sleep(wait) => {}
                _ = feed.tick() => {
                    if let Err(error) = self.feed().await {
                        tracing::debug!(error = %error, "new operations were not read");
                    }
                }
            }
        }
    }

    /// Ends one operation past its deadline; answers it where the store took the end. What a
    /// fork still owes its nodes is owed first: once it has ended, nobody looks at it again.
    async fn expire(&self, view: &InternalOperationView) -> Option<agentrun_identity::Uuid> {
        let ctx = &self.ctx;
        let ended = async {
            if view.kind == OperationKind::Fork {
                let notices = fork::owed_at_the_end(view);
                if !notices.is_empty() {
                    ctx.store.owe_notices(&NodeNoticeBatch { notices }).await?;
                }
            }
            let failure = OperationFailureRequest {
                error: deadline_error(view.kind),
                caller: None,
            };
            ctx.store.fail_operation(view.operation_id, &failure).await
        };
        match ended.await {
            Ok(_) => {
                ctx.metrics.operations_expired_total.inc();
                Some(view.operation_id)
            }
            Err(error) => {
                tracing::debug!(operation_id = %view.operation_id, error = %error, "an expired operation was not failed");
                None
            }
        }
    }
}

/// One pass of a coordinated operation: acquire its lease, read it, then drive it as far as it
/// goes now, or end it where its deadline passed. Answers how the pass ended, and the wall clock
/// time by which the operation is to be looked at again.
pub async fn run_pass<P: Ports>(
    ctx: &Arc<Context<P>>,
    registry: &Registry,
    id: agentrun_identity::Uuid,
    holder: &str,
) -> Result<(Outcome, Option<i64>)>
where
    P::Store: Clone,
{
    let acquired = Lease::acquire(
        &ctx.store,
        Arc::clone(&ctx.clock),
        id,
        holder,
        ctx.settings.lease_ttl,
    )
    .await;
    let lease = match acquired {
        Ok(Acquired::Held(lease)) => lease,
        Ok(Acquired::Elsewhere(left)) => return Ok((Outcome::Elsewhere(left), None)),
        // It ended meanwhile. Were it still open, the next sweep would read it.
        Err(AdminError::Call { source, .. }) if source.is_final() => {
            return Ok((Outcome::Done, None));
        }
        Err(error) => return Err(error),
    };
    // Read under the lease: the set that named the operation may be older than its last pass.
    let read = ctx.store.operation(id).await;
    let view = read.map_err(call("read an operation"))?;
    if terminal(view.status) {
        return Ok((Outcome::Done, None));
    }
    let by = next_deadline(ctx, &view);
    let ended = coordinate(ctx, registry, &lease, view).await;
    if !lease.valid() {
        ctx.metrics.passes_lease_lost_total.inc();
        tracing::warn!(
            operation_id = %id,
            "a pass ended without its lease: the store did not renew it, or gave it to another worker"
        );
    }
    ended.map(|outcome| (outcome, by))
}

/// The next time at which an operation needs a pass, whatever its last one waits for.
fn next_deadline<P: Ports>(ctx: &Context<P>, view: &InternalOperationView) -> Option<i64> {
    let children = match view.kind {
        OperationKind::Fork => Some(fork::child_deadline(ctx, view)),
        OperationKind::Pause
        | OperationKind::Migrate
        | OperationKind::TemplatePrepare
        | OperationKind::TemplatePublish
        | OperationKind::ToolkitBuild => None,
    };
    let now = ctx.now_ms();
    let deadlines = [children, view.deadline].into_iter().flatten();
    deadlines.filter(|at| *at > now).min()
}

async fn coordinate<P: Ports>(
    ctx: &Context<P>,
    registry: &Registry,
    lease: &Lease,
    view: InternalOperationView,
) -> Result<Outcome>
where
    P::Store: Clone,
{
    let past = past_deadline(&view, ctx.now_ms());
    match view.kind {
        OperationKind::Fork => fork::pass(ctx, registry, lease, view).await,
        OperationKind::TemplatePrepare
        | OperationKind::TemplatePublish
        | OperationKind::ToolkitBuild
            if past =>
        {
            fail_with(&ctx.store, lease, &view, deadline_error(view.kind)).await?;
            Ok(Outcome::Done)
        }
        OperationKind::TemplatePrepare => prepare::pass(ctx, registry, lease, view).await,
        OperationKind::TemplatePublish => publish::pass(ctx, registry, lease, view).await,
        OperationKind::ToolkitBuild => toolkit::pass(ctx, registry, lease, view).await,
        OperationKind::Pause | OperationKind::Migrate => Ok(Outcome::Done),
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
