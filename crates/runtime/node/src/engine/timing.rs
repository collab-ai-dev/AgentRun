//! The time a start takes: its timeline begins when its request came, not when a thread of its
//! lane ran it, and one that was slow, or failed on its way, is told stage by stage in one line.

use std::cell::Cell;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_telemetry::Timed;
use agentrun_vmm_driver::Driver;

use super::Core;
use crate::error::Result;
use crate::metrics::{METRICS, OperationLabel, PHASES, PhaseLabel, SlowStartLine, Timeline};

/// Where a call of a lane comes from: what it did before it was put to its lane.
#[derive(Clone, Copy, Debug)]
pub struct Received {
    /// When its request came.
    pub at: Instant,
    /// What of the time since then it waited for what the node had to fetch first.
    pub fetching: Duration,
}

impl Received {
    /// A request that came at `at` and fetched nothing.
    pub fn at(at: Instant) -> Received {
        Received {
            at,
            fetching: Duration::ZERO,
        }
    }

    /// A call that is put to its lane as it comes.
    pub fn now() -> Received {
        Received::at(Instant::now())
    }
}

/// What a call waited for before its first line ran.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Waited {
    /// Where it comes from.
    pub received: Received,
    /// When it was put to its lane.
    pub submitted: Instant,
}

thread_local! {
    /// What the lane call of this thread waited for, until its first timeline takes it.
    static WAITED: Cell<Option<Waited>> = const { Cell::new(None) };
}

/// Runs `call` on this thread as one that waited so long.
pub(crate) fn having_waited<R>(waited: Waited, call: impl FnOnce() -> R) -> R {
    /// Takes back what no timeline took, also where the call panics: the thread serves others.
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            WAITED.set(None);
        }
    }
    WAITED.set(Some(waited));
    let _clear = Clear;
    call()
}

/// The timeline of a start, or of a kill, from the receipt of its request: what the call of this
/// thread waited for are its first phases. A second timeline of the call begins now.
pub(crate) fn timeline(operation: OperationLabel) -> Timeline<'static> {
    let Some(waited) = WAITED.take() else {
        return PHASES.start(operation);
    };
    let Waited {
        received: Received { at, fetching },
        submitted,
    } = waited;
    let mut timeline = PHASES.start_at(operation, at);
    let queued = submitted.checked_sub(fetching).unwrap_or(at);
    if queued > at {
        timeline.lap_until(PhaseLabel::QueueWait, queued);
    }
    if !fetching.is_zero() {
        timeline.lap_until(PhaseLabel::FetchWait, submitted);
    }
    timeline.lap(PhaseLabel::LaneWait);
    timeline
}

/// The time between two lines of slow starts: 20 a second at the most.
pub(super) const SLOW_START_GAP: Duration = Duration::from_millis(50);

/// Ends the timeline of what ended with `result`, and answers it with whether it failed. It is an
/// operation from the end of its phase `begun` on: what came to its answer or its refusal before,
/// a replay of an earlier one among them, is none and counts as none.
pub(crate) fn recorded<T>(
    timeline: Timeline<'_>,
    begun: PhaseLabel,
    result: &Result<T>,
) -> (Timed<PhaseLabel>, bool) {
    if !timeline.reached(begun) {
        return (timeline.discard(), false);
    }
    match result {
        Ok(_) => (timeline.finish(), false),
        Err(_) => (timeline.fail(), true),
    }
}

/// [`recorded`] of a start of `sandbox` that began `from` something. One that failed, and
/// whatever took as long as `node.slow_start_ms`, is told with its stages.
pub(crate) fn ended<D: Driver + 'static, T>(
    core: &Core<D>,
    timeline: Timeline<'_>,
    sandbox: Option<SandboxId>,
    from: &str,
    begun: PhaseLabel,
    result: &Result<T>,
) {
    let operation = timeline.operation();
    let (timed, failed) = recorded(timeline, begun, result);
    if timed.total < core.settings.slow_start && !failed {
        return;
    }
    let Some(left_out) = core.slow_starts.admit(Instant::now()) else {
        METRICS.slow_starts_total.with(SlowStartLine::LeftOut).inc();
        return;
    };
    METRICS.slow_starts_total.with(SlowStartLine::Told).inc();
    let sandbox = sandbox.map(|sandbox| sandbox.to_string());
    tracing::warn!(
        operation = operation.as_str(),
        sandbox = sandbox.as_deref().unwrap_or_default(),
        from,
        total_ms = millis(timed.total),
        unattributed_ms = millis(timed.unattributed),
        stages = %timed.parts_text(),
        facts = %timed.facts_text(),
        error = result.as_ref().err().map(tracing::field::display),
        left_out,
        "{}",
        if failed {
            "a start failed on its way"
        } else {
            "a start was slow"
        }
    );
}

fn millis(took: Duration) -> u64 {
    u64::try_from(took.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "timing.test.rs"]
mod tests;
