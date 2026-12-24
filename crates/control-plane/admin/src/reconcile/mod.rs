//! Operation reconciliation, on every replica: each round reads the open operations and the node
//! registry, ends those past their deadline, and starts a pass (a task of its own, under its own
//! lease) for each coordinated operation with no pass running in this process, at most 32 at once.
//!
//! | Kind | Driver | A pass |
//! |---|---|---|
//! | `fork` | Coordinator | [`fork`] |
//! | `template_prepare` | Coordinator | [`prepare`] |
//! | `template_publish` | Coordinator | [`publish`] |
//! | `toolkit_build` | Coordinator | [`toolkit`] |
//! | `pause`, `migrate` | Node | None: failed at the deadline only |
//!
//! Nothing re-sends an accepted node-driven operation, and a pass never repeats a side effect
//! only because time passed: each node call is idempotent under the operation's ID or fence.

use std::collections::BTreeSet;
use std::sync::Arc;

use agentrun_internal_api::models::{
    InternalError, InternalErrorCode, InternalOperationView, OperationChildState,
    OperationFailureRequest, OperationKind, OperationPhase, OperationStatus,
    OperationUpdateRequest,
};
use parking_lot::Mutex;

use crate::context::{Context, Ports};
use crate::error::{AdminError, CallError, Result};
use crate::metrics::PassKind;
use crate::registry::Registry;
use crate::store::StoreApi;

pub mod fork;
pub mod lease;
pub mod prepare;
pub mod publication;
pub mod publish;
pub mod toolkit;

pub use lease::{Acquired, Lease};

/// Passes running at once in one process.
pub const PASSES_MAX: usize = 32;

/// Open operations one page of a round's sweep reads at most.
pub const PENDING_PAGE: u32 = 1024;

/// Pages of open operations one round reads at most; the next round goes on where it stopped.
pub const PENDING_PAGES: usize = 16;

/// Expired operations one page reads at most.
pub const EXPIRED_PAGE: u32 = 256;

/// Pages of expired operations one round reads at most.
pub const EXPIRED_PAGES: usize = 4;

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

/// What the round does with an open operation past its deadline at `now_ms`: fail it with a code,
/// or leave it (`None`) to its own coordinator.
pub fn expiry(view: &InternalOperationView, now_ms: i64) -> Option<InternalErrorCode> {
    if terminal(view.status) || view.deadline.is_none_or(|d| d > now_ms) {
        return None;
    }
    match view.kind {
        OperationKind::Pause | OperationKind::Migrate => {
            Some(InternalErrorCode::OperationOutcomeAmbiguous)
        }
        OperationKind::Fork => {
            // A fork with a child whose outcome is unknown ends through its coordinator, which
            // owes the child's cancel first.
            let unknown = view.children.iter().any(|c| {
                c.state == OperationChildState::Indeterminate
                    || (c.state == OperationChildState::Pending && c.sandbox_id.is_some())
            });
            (!unknown).then_some(InternalErrorCode::AttemptExpired)
        }
        OperationKind::TemplatePrepare
        | OperationKind::TemplatePublish
        | OperationKind::ToolkitBuild => Some(InternalErrorCode::AttemptExpired),
    }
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

/// Writes a milestone of a pass, fenced by the operation's revision and the pass's lease. A
/// refusal of the lease marks it lost, so the pass sends nothing more.
pub async fn milestone<S: StoreApi>(
    store: &S,
    lease: &Lease,
    view: &InternalOperationView,
    change: impl FnOnce(&mut OperationUpdateRequest),
) -> Result<InternalOperationView> {
    lease.check()?;
    let mut update = OperationUpdateRequest {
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
    };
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

/// Where the next round goes on: an operation nobody can finish keeps its place at the front of
/// every read that starts at the beginning, and would hide the ones behind it.
#[derive(Debug, Default)]
struct Places {
    /// The stamp the next page of open operations starts after.
    open: i64,
    /// The cursor the next page of expired operations starts after.
    expired: Option<String>,
}

/// The reconciliation loop of one process.
pub struct Reconciler<P: Ports> {
    ctx: Arc<Context<P>>,
    holder: String,
    running: Arc<Mutex<BTreeSet<agentrun_identity::Uuid>>>,
    places: Mutex<Places>,
}

impl<P: Ports> std::fmt::Debug for Reconciler<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reconciler")
            .field("holder", &self.holder)
            .field("running", &self.running.lock().len())
            .finish()
    }
}

struct Running {
    id: agentrun_identity::Uuid,
    set: Arc<Mutex<BTreeSet<agentrun_identity::Uuid>>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.set.lock().remove(&self.id);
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
            running: Arc::new(Mutex::new(BTreeSet::new())),
            places: Mutex::new(Places::default()),
        }
    }

    /// The operations whose pass runs in this process.
    pub fn running(&self) -> BTreeSet<agentrun_identity::Uuid> {
        self.running.lock().clone()
    }

    /// One round: the operations past their deadline end, then the sweep of the coordinated ones
    /// goes on and starts their passes.
    pub async fn round(&self) -> Result<RoundReport> {
        let mut report = RoundReport::default();
        self.end_expired(&mut report).await?;
        let followed = self.ctx.registry.refresh(&self.ctx.store).await;
        let registry = followed.map_err(call("read the node registry"))?;
        let mut after = self.places.lock().open;
        for _ in 0..PENDING_PAGES {
            let page = self
                .ctx
                .store
                .pending_operations(&COORDINATED, after, PENDING_PAGE)
                .await
                .map_err(call("read pending operations"))?;
            for event in page.events {
                if !self.start(event.operation, &registry, &mut report) {
                    // Every pass the process may run runs: the next round goes on from here.
                    self.places.lock().open = after;
                    return Ok(report);
                }
                after = i64::try_from(event.global_revision).unwrap_or(after);
            }
            after = page.next.unwrap_or(0);
            if page.next.is_none() {
                break;
            }
        }
        self.places.lock().open = after;
        Ok(report)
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
            for view in &page.operations {
                if let Some(code) = expiry(view, now) {
                    self.expire(view, code).await;
                    report.expired.push(view.operation_id);
                }
            }
            let last = page.next.is_none();
            self.places.lock().expired = page.next;
            if last {
                break;
            }
        }
        Ok(())
    }

    /// Starts the pass of one open operation, where none runs; `false` where the process already
    /// runs every pass it may.
    fn start(
        &self,
        view: InternalOperationView,
        registry: &Arc<Registry>,
        report: &mut RoundReport,
    ) -> bool {
        if terminal(view.status) || expiry(&view, self.ctx.now_ms()).is_some() {
            return true;
        }
        let Some(kind) = pass_kind(view.kind) else {
            return true;
        };
        let guard = {
            let mut running = self.running.lock();
            if running.contains(&view.operation_id) {
                return true;
            }
            if running.len() >= PASSES_MAX {
                return false;
            }
            running.insert(view.operation_id);
            Running {
                id: view.operation_id,
                set: Arc::clone(&self.running),
            }
        };
        self.ctx.metrics.passes_total.with(kind).inc();
        report.started.push(view.operation_id);
        let ctx = Arc::clone(&self.ctx);
        let registry = Arc::clone(registry);
        let holder = self.holder.clone();
        tokio::spawn(async move {
            let _guard = guard;
            let id = view.operation_id;
            if let Err(error) = run_pass(&ctx, &registry, view, &holder).await {
                // The whole chain: a call's context alone does not say what refused it.
                tracing::debug!(operation_id = %id, error = ?error, "a pass ended early");
            }
        });
        true
    }

    async fn expire(&self, view: &InternalOperationView, code: InternalErrorCode) {
        let ctx = &self.ctx;
        if view.kind == OperationKind::ToolkitBuild
            && let Some(stage) = &view.artifact_stage
        {
            let request = agentrun_internal_api::models::ToolkitFailRequest {
                operation_id: view.operation_id,
                error: "the build did not end before its deadline".to_owned(),
            };
            let _ = ctx.store.toolkit_fail(&stage.artifact_id, &request).await;
        }
        let failure = OperationFailureRequest {
            error: internal_error(code, "the operation passed its deadline", false),
            caller: None,
        };
        match ctx.store.fail_operation(view.operation_id, &failure).await {
            Ok(_) => ctx.metrics.operations_expired_total.inc(),
            Err(error) => {
                tracing::debug!(operation_id = %view.operation_id, error = %error, "an expired operation was not failed");
            }
        }
    }
}

/// One pass of a coordinated operation: acquire its lease, then drive it as far as it goes now.
pub async fn run_pass<P: Ports>(
    ctx: &Arc<Context<P>>,
    registry: &Registry,
    view: InternalOperationView,
    holder: &str,
) -> Result<()>
where
    P::Store: Clone,
{
    let lease = match Lease::acquire(
        &ctx.store,
        Arc::clone(&ctx.clock),
        view.operation_id,
        holder,
        ctx.settings.lease_ttl,
    )
    .await?
    {
        Acquired::Held(lease) => lease,
        Acquired::Elsewhere => return Ok(()),
    };
    match view.kind {
        OperationKind::Fork => fork::pass(ctx, registry, &lease, view).await,
        OperationKind::TemplatePrepare => prepare::pass(ctx, registry, &lease, view).await,
        OperationKind::TemplatePublish => publish::pass(ctx, registry, &lease, view).await,
        OperationKind::ToolkitBuild => toolkit::pass(ctx, registry, &lease, view).await,
        OperationKind::Pause | OperationKind::Migrate => Ok(()),
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
