//! Lanes: every engine call runs in a lane. A call waits for its lane's place on the async side,
//! where it holds no thread, then runs on a blocking thread holding the place until it returns,
//! even where its caller stops waiting. A burst of one kind never takes the threads another
//! needs.

use std::any::Any;
use std::sync::Arc;
use std::time::Instant;

use agentrun_error::{ErrorExt, PublicCode, StatusCode, stack_trace_debug};
use snafu::{Location, Snafu};
use tokio::sync::Semaphore;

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
}

impl LaneKind {
    /// The lane's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            LaneKind::Reads => "reads",
            LaneKind::Mutations => "mutations",
            LaneKind::Starts => "starts",
            LaneKind::Background => "background",
        }
    }

    const fn label(self) -> LaneLabel {
        match self {
            LaneKind::Reads => LaneLabel::Reads,
            LaneKind::Mutations => LaneLabel::Mutations,
            LaneKind::Starts => LaneLabel::Starts,
            LaneKind::Background => LaneLabel::Background,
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
        METRICS.lane_waiting.with(label).inc();
        let place = Arc::clone(&self.places).acquire_owned().await;
        METRICS.lane_waiting.with(label).dec();
        let place = place.map_err(|_| ClosedSnafu { lane }.build())?;
        METRICS
            .lane_wait_seconds
            .with(label)
            .observe_duration(waited.elapsed());
        METRICS.lane_running.with(label).inc();
        let ran = tokio::task::spawn_blocking(move || {
            let _place = place;
            let answer = call();
            METRICS.lane_running.with(label).dec();
            answer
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
const LANES: [LaneKind; 4] = [
    LaneKind::Reads,
    LaneKind::Mutations,
    LaneKind::Starts,
    LaneKind::Background,
];

/// The engine's four lanes.
#[derive(Debug)]
pub struct Lanes {
    reads: Lane,
    mutations: Lane,
    starts: Lane,
    background: Lane,
}

impl Lanes {
    /// Lanes of these bounds.
    pub fn new(bounds: LaneBounds) -> Self {
        Lanes {
            reads: Lane::new(LaneKind::Reads, bounds.reads),
            mutations: Lane::new(LaneKind::Mutations, bounds.mutations),
            starts: Lane::new(LaneKind::Starts, bounds.starts),
            background: Lane::new(LaneKind::Background, bounds.background),
        }
    }

    /// The lane of `kind`.
    pub fn lane(&self, kind: LaneKind) -> &Lane {
        match kind {
            LaneKind::Reads => &self.reads,
            LaneKind::Mutations => &self.mutations,
            LaneKind::Starts => &self.starts,
            LaneKind::Background => &self.background,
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

    /// Closes every lane.
    pub fn close(&self) {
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
