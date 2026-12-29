//! Lanes: every engine call runs in a lane. A call waits for its lane's place on the async side,
//! where it holds no thread, then runs on a blocking thread holding the place until it returns,
//! even where its caller stops waiting. A burst of one kind never takes the threads another
//! needs.

use std::any::Any;
use std::sync::Arc;
use std::time::Instant;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use agentrun_identity::TenantId;
use snafu::{Location, Snafu};
use tokio::sync::Semaphore;

use super::shares::Shares;
use crate::metrics::{LaneLabel, METRICS};
use crate::settings::LaneBounds;

/// A lane of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LaneKind {
    /// Get, query, metrics.
    Reads,
    /// Kill, delete, touch, pause, snapshot, cancel, resize.
    Mutations,
    /// Everything that starts a guest: a create, a resume, a rollback.
    Starts,
    /// The worker of an operation after its answer.
    Background,
    /// A take of a disk version: it waits for its guest, so it shares no place with a kill.
    Versions,
}

impl LaneKind {
    /// The lane's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            LaneKind::Reads => "reads",
            LaneKind::Mutations => "mutations",
            LaneKind::Starts => "starts",
            LaneKind::Background => "background",
            LaneKind::Versions => "versions",
        }
    }

    const fn label(self) -> LaneLabel {
        match self {
            LaneKind::Reads => LaneLabel::Reads,
            LaneKind::Mutations => LaneLabel::Mutations,
            LaneKind::Starts => LaneLabel::Starts,
            LaneKind::Background => LaneLabel::Background,
            LaneKind::Versions => LaneLabel::Versions,
        }
    }
}

/// A lane call that did not run its body to its end.
#[stack_trace_debug]
#[derive(Snafu)]
pub enum LaneError {
    /// The lane was closed: the process stops.
    #[snafu(display("the {lane} lane is closed"))]
    Closed {
        /// The lane.
        lane: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
    /// The call's body panicked.
    #[snafu(display("a call of the {lane} lane panicked"))]
    Panicked {
        /// The lane.
        lane: &'static str,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for LaneError {
    fn status_code(&self) -> StatusCode {
        match self {
            LaneError::Closed { .. } => StatusCode::Public(PublicCode::OwnerUnavailable.answer()),
            LaneError::Panicked { .. } => StatusCode::Public(PublicCode::Internal.answer()),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Which gauge of a lane a guard holds up.
#[derive(Clone, Copy, Debug)]
enum Gauged {
    Waiting,
    Running,
}

/// One call counted in a gauge of its lane until this goes.
#[derive(Debug)]
struct Counted(Gauged, LaneLabel);

impl Counted {
    fn up(gauge: Gauged, label: LaneLabel) -> Self {
        match gauge {
            Gauged::Waiting => METRICS.lane_waiting.with(label).inc(),
            Gauged::Running => METRICS.lane_running.with(label).inc(),
        }
        Counted(gauge, label)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        match self.0 {
            Gauged::Waiting => METRICS.lane_waiting.with(self.1).dec(),
            Gauged::Running => METRICS.lane_running.with(self.1).dec(),
        }
    }
}

/// One lane: a bound of places.
#[derive(Debug)]
pub struct Lane {
    kind: LaneKind,
    bound: usize,
    places: Arc<Semaphore>,
}

impl Lane {
    fn new(kind: LaneKind, bound: usize) -> Self {
        let bound = bound.max(1);
        METRICS
            .lane_limit
            .with(kind.label())
            .set(i64::try_from(bound).unwrap_or(i64::MAX));
        Lane {
            kind,
            bound,
            places: Arc::new(Semaphore::new(bound)),
        }
    }

    /// The lane's kind.
    pub fn kind(&self) -> LaneKind {
        self.kind
    }

    /// The lane's bound.
    pub fn bound(&self) -> usize {
        self.bound
    }

    /// The places free now.
    pub fn available(&self) -> usize {
        self.places.available_permits()
    }

    /// The calls that hold a place now. A closed lane still counts each until it returns: its
    /// place comes back only then.
    pub fn busy(&self) -> usize {
        self.bound.saturating_sub(self.places.available_permits())
    }

    /// Waits for a place, holding no thread, then runs `call` on a blocking thread of the
    /// runtime with the place held until it returns.
    pub async fn run<R, F>(&self, call: F) -> Result<R, LaneError>
    where
        R: Send + 'static,
        F: FnOnce() -> R + Send + 'static,
    {
        let label = self.kind.label();
        let lane = self.kind.as_str();
        let waited = Instant::now();
        // Each gauge comes down when its guard goes: where the caller stops waiting, and where
        // the call panics.
        let waiting = Counted::up(Gauged::Waiting, label);
        let place = Arc::clone(&self.places).acquire_owned().await;
        drop(waiting);
        let place = place.map_err(|_| ClosedSnafu { lane }.build())?;
        METRICS
            .lane_wait_seconds
            .with(label)
            .observe_duration(waited.elapsed());
        let running = Counted::up(Gauged::Running, label);
        let ran = tokio::task::spawn_blocking(move || {
            let _place = place;
            let _running = running;
            call()
        })
        .await;
        ran.map_err(|_| PanickedSnafu { lane }.build())
    }

    /// Closes the lane: waiting and later calls answer [`LaneError::Closed`]; calls that hold
    /// a place run to their end.
    pub fn close(&self) {
        self.places.close();
    }
}

/// Every lane's kind.
const LANES: [LaneKind; 5] = [
    LaneKind::Reads,
    LaneKind::Mutations,
    LaneKind::Starts,
    LaneKind::Background,
    LaneKind::Versions,
];

/// The engine's lanes.
#[derive(Debug)]
pub struct Lanes {
    reads: Lane,
    mutations: Lane,
    starts: Lane,
    background: Lane,
    versions: Lane,
    takes: Shares,
}

impl Lanes {
    /// Lanes of these bounds.
    pub fn new(bounds: LaneBounds) -> Self {
        Lanes {
            reads: Lane::new(LaneKind::Reads, bounds.reads),
            mutations: Lane::new(LaneKind::Mutations, bounds.mutations),
            starts: Lane::new(LaneKind::Starts, bounds.starts),
            background: Lane::new(LaneKind::Background, bounds.background),
            versions: Lane::new(LaneKind::Versions, bounds.versions),
            takes: Shares::half_of(bounds.versions),
        }
    }

    /// The lane of `kind`.
    pub fn lane(&self, kind: LaneKind) -> &Lane {
        match kind {
            LaneKind::Reads => &self.reads,
            LaneKind::Mutations => &self.mutations,
            LaneKind::Starts => &self.starts,
            LaneKind::Background => &self.background,
            LaneKind::Versions => &self.versions,
        }
    }

    /// Runs `call` in the lane of `kind`.
    pub async fn run<R, F>(&self, kind: LaneKind, call: F) -> Result<R, LaneError>
    where
        R: Send + 'static,
        F: FnOnce() -> R + Send + 'static,
    {
        self.lane(kind).run(call).await
    }

    /// Runs the take of a disk version of `tenant`. One tenant has half of the lane at the most,
    /// also where places are free: a take waits for its guest, and the slow guests of one tenant
    /// must not hold up the takes of all others.
    pub async fn run_take<R, F>(&self, tenant: TenantId, call: F) -> Result<R, LaneError>
    where
        R: Send + 'static,
        F: FnOnce() -> R + Send + 'static,
    {
        let waiting = Counted::up(Gauged::Waiting, self.versions.kind.label());
        let share = self.takes.enter(tenant).await;
        drop(waiting);
        let Some(share) = share else {
            let lane = self.versions.kind.as_str();
            return ClosedSnafu { lane }.fail();
        };
        self.versions
            .run(move || {
                let _share = share;
                call()
            })
            .await
    }

    /// Closes every lane.
    pub fn close(&self) {
        self.takes.close();
        for kind in LANES {
            self.lane(kind).close();
        }
    }

    /// The calls that hold a place of any lane now, closed or not.
    pub fn busy(&self) -> usize {
        LANES.iter().map(|kind| self.lane(*kind).busy()).sum()
    }
}

#[cfg(test)]
#[path = "lanes.test.rs"]
mod tests;
