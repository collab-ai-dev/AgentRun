//! What became of each create and of each resume of an archived sandbox, and where its time went.
//!
//! The clock is read once at each border between two steps, so the end of a step is the start of
//! the next, and the steps add up to the whole.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_api::models::ServedFrom;
use agentrun_cp_placement::engine::Reason;
use agentrun_error::{HttpStatus, OperationKind, PublicCode};
use agentrun_identity::OperationId;
use agentrun_metrics::{Collection, Counter, Histogram, LabelSet};
use agentrun_scheduling::{FailureClass, RejectionCode, Unplaced};
use agentrun_telemetry::current_request_id;
use tokio::time::Instant;

use crate::error::ApiError;

/// A create that took this long is worth a line of the log.
const SLOW: Duration = Duration::from_secs(2);

/// Of the creates that are neither slow nor failed, one in this many is.
const ONE_OF: u64 = 128;

/// A step of a create.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "step")]
pub enum CreateStep {
    /// The request's checks, and the reads of what it names.
    Resolve,
    /// Its limits, its network and the start as its node reads it.
    Prepare,
    /// The take of warm stock.
    Take,
    /// The quota's charge.
    Quota,
    /// The wait for a node, and the node's start.
    Place,
    /// The answer, with the look at the credential and the ticket.
    Answer,
}

impl CreateStep {
    const ALL: [CreateStep; CreateStep::CARDINALITY] = [
        CreateStep::Resolve,
        CreateStep::Prepare,
        CreateStep::Take,
        CreateStep::Quota,
        CreateStep::Place,
        CreateStep::Answer,
    ];
}

/// How a create ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "result")]
pub enum CreateEnd {
    /// Its sandbox runs.
    Created,
    /// The request cannot be served as it is.
    Invalid,
    /// What it names does not exist, or not for its caller.
    Denied,
    /// The checkpoint it restores is not ready, or no node restores it.
    NotRestorable,
    /// The tenant is at its running limit or its quota.
    Quota,
    /// The tenant's queue is full, or it calls too often.
    QueueFull,
    /// No node had room.
    NoCapacity,
    /// The nodes tried failed it.
    HostFaults,
    /// Its guest did not become ready.
    GuestFault,
    /// What became of an attempt is not known.
    Ambiguous,
    /// Its time ended.
    Deadline,
    /// Its caller left.
    Cancelled,
    /// Anything else, a dependency that did not answer among it.
    Internal,
}

/// Where the sandbox came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "served_from")]
pub enum Served {
    /// A boot, or a restore of a startup checkpoint.
    Template,
    /// A checkpoint of the caller's.
    Snapshot,
    /// Warm stock.
    Warm,
    /// None came.
    None,
}

/// What warm stock did for a create. A create is counted once, however many nodes were asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "result")]
pub enum WarmTake {
    /// Its tenant keeps no stock.
    NoProfile,
    /// No profile of its tenant covers what it asks.
    Uncovered,
    /// No node reports idle stock of its key.
    NoStock,
    /// The nodes asked had none left, or refused.
    Refused,
    /// A node picked a sandbox, and the take failed and lost it.
    Lost,
    /// A node did not give an answer that can be used.
    Unanswered,
    /// A sandbox came whose application did not start again.
    RestartFailed,
    /// Its share of the caller's time ended.
    Late,
    /// It got a running sandbox.
    Running,
    /// It got a frozen sandbox.
    Frozen,
    /// A node offered it a sandbox that became idle while it waited.
    Offered,
}

/// What became of a replacement of stock that a take was to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "result")]
pub enum Refill {
    /// The nodes report enough stock, with this replica's refills.
    AtCount,
    /// As many refills as this replica builds at once are under way.
    AtBound,
    /// It was built.
    Built,
    /// It was not: the warm controller builds it.
    Failed,
}

/// Why a create whose data disk begins as a version went with the version's record to whichever
/// node can start it, and not to the node that took the version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "reason")]
pub enum VersionElsewhere {
    /// That node is full, takes no creates, or is not heard.
    NoRoom,
    /// It left the cell.
    Left,
    /// This replica could not tell which node it is, or may not call it.
    Doubt,
    /// A node said that the version is not there: the create was placed a second time.
    NotHere,
}

const EDGES: [f64; 19] = [
    0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5,
    5.0, 10.0, 30.0, 60.0, 120.0,
];

/// The families of a create.
#[derive(Collection, Debug)]
#[metrics(prefix = "agentrun_")]
pub struct CreateMetrics {
    /// The time from a create's arrival to its answer, by where its sandbox came from.
    #[metric(buckets = EDGES)]
    pub create_seconds: Histogram<19, Served, { Served::CARDINALITY }>,
    /// The time of each step of a create. Its steps add up to the whole.
    #[metric(buckets = EDGES)]
    pub create_step_seconds: Histogram<19, CreateStep, { CreateStep::CARDINALITY }>,
    /// Creates, by how they ended.
    pub creates_total: Counter<CreateEnd, { CreateEnd::CARDINALITY }>,
    /// Creates, by what warm stock did for them.
    pub warm_takes_total: Counter<WarmTake, { WarmTake::CARDINALITY }>,
    /// Replacements of taken stock, by what became of them.
    pub warm_refills_total: Counter<Refill, { Refill::CARDINALITY }>,
    /// Creates that started a data disk from the record of its version, by why.
    pub create_version_elsewhere_total:
        Counter<VersionElsewhere, { VersionElsewhere::CARDINALITY }>,
}

/// The process's families of creates.
pub static CREATE_METRICS: CreateMetrics = CreateMetrics::new();

/// A step of the resume of an archived sandbox, which one task does for all who wait for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "step")]
pub enum RestoreStep {
    /// The look at the archive, and the choice of a node.
    Plan,
    /// The way of a checkpoint that only nodes hold to the node chosen.
    Bring,
    /// The write of that node on the sandbox's anchor.
    Assign,
    /// The node's restore, until its answer.
    Restore,
    /// What became of a restore that gave no answer or that another resume sent, and its reversal.
    Settle,
    /// The store's confirm of the run, as long as the answer waits for it.
    Confirm,
}

impl RestoreStep {
    const ALL: [RestoreStep; RestoreStep::CARDINALITY] = [
        RestoreStep::Plan,
        RestoreStep::Bring,
        RestoreStep::Assign,
        RestoreStep::Restore,
        RestoreStep::Settle,
        RestoreStep::Confirm,
    ];
}

/// How the resume of an archived sandbox ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "result")]
pub enum RestoreEnd {
    /// A node runs it.
    Ready,
    /// It was somewhere else by then.
    Moved,
    /// No node restored it.
    Failed,
}

/// The families of the resumes of archived sandboxes.
#[derive(Collection, Debug)]
#[metrics(prefix = "agentrun_")]
pub struct RestoreMetrics {
    /// The time of the resume of an archived sandbox, by how it ended. Callers who wait for the
    /// same one are one resume.
    #[metric(buckets = EDGES)]
    pub archived_resume_seconds: Histogram<19, RestoreEnd, { RestoreEnd::CARDINALITY }>,
    /// The time of each step of the resume of an archived sandbox. Its steps add up to the whole.
    #[metric(buckets = EDGES)]
    pub archived_resume_step_seconds: Histogram<19, RestoreStep, { RestoreStep::CARDINALITY }>,
}

/// The process's families of the resumes of archived sandboxes.
pub static RESTORE_METRICS: RestoreMetrics = RestoreMetrics::new();

/// The times of one resume of an archived sandbox.
#[derive(Debug)]
pub struct RestoreTimes {
    laps: Laps<{ RestoreStep::CARDINALITY }>,
}

impl RestoreTimes {
    /// Those of a resume that begins now.
    pub fn begin() -> Self {
        RestoreTimes {
            laps: Laps::begin(RestoreStep::Plan.index()),
        }
    }

    /// Ends the step under way and begins `step`.
    pub fn enter(&mut self, step: RestoreStep) {
        self.laps.enter(step.index());
    }

    /// Ends it.
    pub fn ended(mut self, end: RestoreEnd) {
        let whole = self.laps.end();
        RESTORE_METRICS
            .archived_resume_seconds
            .with(end)
            .observe_duration(whole);
        for step in RestoreStep::ALL {
            let spent = self.laps.spent[step.index()];
            if !spent.is_zero() {
                RESTORE_METRICS
                    .archived_resume_step_seconds
                    .with(step)
                    .observe_duration(spent);
            }
        }
    }
}

/// The time spent in each of `N` steps.
#[derive(Debug)]
struct Laps<const N: usize> {
    began: Instant,
    /// When the step under way began.
    since: Instant,
    step: usize,
    spent: [Duration; N],
}

impl<const N: usize> Laps<N> {
    fn begin(step: usize) -> Self {
        let now = Instant::now();
        Laps {
            began: now,
            since: now,
            step,
            spent: [Duration::ZERO; N],
        }
    }

    fn enter(&mut self, step: usize) {
        self.end();
        self.step = step;
    }

    /// Ends the step under way; answers the time since the first began.
    fn end(&mut self) -> Duration {
        let now = Instant::now();
        self.spent[self.step] += now.duration_since(self.since);
        self.since = now;
        now.duration_since(self.began)
    }
}

/// The times of one create, from its arrival to its answer. One that is dropped before it ends
/// is counted as cancelled.
#[derive(Debug)]
pub struct CreateTimes {
    laps: Laps<{ CreateStep::CARDINALITY }>,
    /// What warm stock did for it; none while it was not asked.
    take: Option<WarmTake>,
    operation: Option<OperationId>,
    /// How its placement ended, where it failed there.
    placement: Option<CreateEnd>,
    /// Whether it is counted: a build of stock is not a create of a caller.
    counted: bool,
}

impl CreateTimes {
    /// The times of a create of a caller, which arrives now.
    pub fn arrival() -> Self {
        CreateTimes {
            laps: Laps::begin(CreateStep::Resolve.index()),
            take: None,
            operation: None,
            placement: None,
            counted: true,
        }
    }

    /// Those of a build of stock, which nobody counts.
    pub fn of_a_build() -> Self {
        CreateTimes {
            laps: Laps::begin(CreateStep::Resolve.index()),
            take: None,
            operation: None,
            placement: None,
            counted: false,
        }
    }

    /// Ends the step under way and begins `step`.
    pub fn enter(&mut self, step: CreateStep) {
        self.laps.enter(step.index());
    }

    /// What warm stock did for it.
    pub fn take(&mut self, take: WarmTake) {
        self.take = Some(take);
    }

    /// The operation it runs under.
    pub fn runs_as(&mut self, operation: OperationId) {
        self.operation = Some(operation);
    }

    /// Why no node took it.
    pub fn not_placed(&mut self, why: &Reason) {
        self.placement = Some(match why {
            Reason::QueueFull => CreateEnd::QueueFull,
            Reason::QuotaExceeded => CreateEnd::Quota,
            Reason::Rejected {
                code: RejectionCode::DiskVersionNotFound,
                ..
            } => CreateEnd::Denied,
            Reason::Unsupported | Reason::Rejected { .. } => CreateEnd::Invalid,
            Reason::Unplaced(Unplaced::OutcomeAmbiguous)
            | Reason::Failed {
                class: FailureClass::Ambiguous,
                ..
            } => CreateEnd::Ambiguous,
            Reason::Unplaced(Unplaced::HostFaults)
            | Reason::Failed {
                class: FailureClass::HostFault,
                ..
            } => CreateEnd::HostFaults,
            Reason::Unplaced(Unplaced::SnapshotNotReady) => CreateEnd::NotRestorable,
            Reason::Unplaced(_) => CreateEnd::NoCapacity,
            Reason::Failed {
                class: FailureClass::GuestFault,
                ..
            } => CreateEnd::GuestFault,
            Reason::Failed { .. } | Reason::Duplicate => CreateEnd::Internal,
            Reason::DeadlineExceeded => CreateEnd::Deadline,
            Reason::Cancelled => CreateEnd::Cancelled,
        });
    }

    /// Ends it with its answer.
    pub fn answered(mut self, answer: Result<ServedFrom, &ApiError>) {
        let (end, served) = match answer {
            Ok(from) => (
                CreateEnd::Created,
                match from {
                    ServedFrom::Template => Served::Template,
                    ServedFrom::Snapshot => Served::Snapshot,
                    ServedFrom::Warm => Served::Warm,
                },
            ),
            Err(error) => (
                self.placement.unwrap_or_else(|| end_of(error)),
                Served::None,
            ),
        };
        self.finish(end, served);
    }

    fn finish(&mut self, end: CreateEnd, served: Served) {
        if !std::mem::take(&mut self.counted) {
            return;
        }
        let whole = self.laps.end();
        CREATE_METRICS.creates_total.with(end).inc();
        CREATE_METRICS
            .create_seconds
            .with(served)
            .observe_duration(whole);
        for step in CreateStep::ALL {
            let spent = self.laps.spent[step.index()];
            // A step a create did not come to is none of its steps.
            if !spent.is_zero() {
                CREATE_METRICS
                    .create_step_seconds
                    .with(step)
                    .observe_duration(spent);
            }
        }
        if let Some(take) = self.take {
            CREATE_METRICS.warm_takes_total.with(take).inc();
        }
        if self.is_logged(end, whole) {
            let ms = |step: CreateStep| self.laps.spent[step.index()].as_secs_f64() * 1_000.0;
            tracing::info!(
                operation = self.operation.map(tracing::field::display),
                request_id = current_request_id().map(tracing::field::display),
                end = ?end,
                take = ?self.take,
                whole_ms = whole.as_secs_f64() * 1_000.0,
                resolve_ms = ms(CreateStep::Resolve),
                prepare_ms = ms(CreateStep::Prepare),
                take_ms = ms(CreateStep::Take),
                quota_ms = ms(CreateStep::Quota),
                place_ms = ms(CreateStep::Place),
                answer_ms = ms(CreateStep::Answer),
                "a create ended"
            );
        }
    }

    /// Each create that took long or that the cell failed, and one of many others: a tenant that
    /// repeats a create it may not have fills no log.
    fn is_logged(&self, end: CreateEnd, whole: Duration) -> bool {
        static OTHERS: AtomicU64 = AtomicU64::new(0);
        let failed = matches!(
            end,
            CreateEnd::NoCapacity
                | CreateEnd::HostFaults
                | CreateEnd::GuestFault
                | CreateEnd::Ambiguous
                | CreateEnd::Deadline
                | CreateEnd::Internal
        );
        failed
            || whole >= SLOW
            || OTHERS
                .fetch_add(1, Ordering::Relaxed)
                .is_multiple_of(ONE_OF)
    }
}

impl Drop for CreateTimes {
    fn drop(&mut self) {
        self.finish(CreateEnd::Cancelled, Served::None);
    }
}

/// How a create ended that was refused before its placement.
fn end_of(error: &ApiError) -> CreateEnd {
    let answer = error.public_answer(OperationKind::Create);
    match answer.code {
        PublicCode::InvalidRequest | PublicCode::UnsupportedCombination => CreateEnd::Invalid,
        PublicCode::NotFound | PublicCode::Forbidden | PublicCode::Unauthenticated => {
            CreateEnd::Denied
        }
        PublicCode::SnapshotNotReady | PublicCode::SnapshotNotRestorable => {
            CreateEnd::NotRestorable
        }
        PublicCode::QuotaExceeded => CreateEnd::Quota,
        PublicCode::RateLimited => CreateEnd::QueueFull,
        PublicCode::CapacityUnavailable if answer.status == HttpStatus::TOO_MANY_REQUESTS => {
            CreateEnd::QueueFull
        }
        PublicCode::CapacityUnavailable => CreateEnd::NoCapacity,
        PublicCode::SandboxNotReady => CreateEnd::GuestFault,
        PublicCode::CreateOutcomeAmbiguous => CreateEnd::Ambiguous,
        _ => CreateEnd::Internal,
    }
}

#[cfg(test)]
#[path = "times.test.rs"]
mod tests;
