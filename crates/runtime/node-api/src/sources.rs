//! The fork sources this process took: `POST …:fork-source` answers `202` before anything waits,
//! and the capture runs after it, in the lane of the background.
//!
//! A capture waits for the guest's `before_checkpoint` hook, for minutes where its template says
//! so, and whoever asks for a fork asks again every few seconds. So the capture holds no place
//! among the calls that a kill waits behind, and a source that is asked for again meanwhile starts
//! nothing. What the table says of it:
//!
//! - It runs, or waits for its place: `prepared`, its outcome open.
//! - The node refused it for good and its journal has nothing of it (the hook aborted, a mount
//!   forbids the capture): it failed and nothing was applied, with the reason, for [`KEPT`].
//! - Nothing: the journal says how it stands, or nobody knows it and it is asked for again. So it
//!   is after a refusal that passes, and after a restart of the process.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::Uuid;
use agentrun_internal_api::models as internal;
use parking_lot::Mutex;

use crate::answer::{node_answer, request_id};
use crate::error::{NodeApiError, Result};

/// How long a refused source is answered from memory.
pub const KEPT: Duration = Duration::from_secs(3_600);

/// The sources that run or wait at once on a node; one more is refused, retryable.
pub const TAKEN_AT_ONCE: usize = 64;

#[derive(Clone, Debug)]
enum Source {
    Taken,
    Refused(Box<internal::InternalError>, Instant),
}

/// The fork sources this process took.
#[derive(Debug, Default)]
pub struct ForkSources {
    sources: Mutex<ahash::AHashMap<Uuid, Source>>,
}

/// A source that was taken. It is forgotten where this goes, however its capture ends.
#[derive(Debug)]
pub(crate) struct Taken {
    sources: Arc<ForkSources>,
    operation: Uuid,
}

impl Taken {
    /// The node refused it for good, and its journal has nothing of it.
    pub(crate) fn refuse(self, error: &NodeApiError) {
        let body = node_answer(error, agentrun_error::OperationKind::Other).body(request_id());
        let refused = Source::Refused(Box::new(body), Instant::now());
        self.sources.sources.lock().insert(self.operation, refused);
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        let mut sources = self.sources.sources.lock();
        if matches!(sources.get(&self.operation), Some(Source::Taken)) {
            sources.remove(&self.operation);
        }
    }
}

fn live(source: &Source) -> bool {
    match source {
        Source::Taken => true,
        Source::Refused(_, at) => at.elapsed() < KEPT,
    }
}

impl ForkSources {
    /// None yet.
    pub(crate) fn new() -> Arc<ForkSources> {
        Arc::new(ForkSources::default())
    }

    /// Takes the source of `operation`; none where it was taken or refused already. Refused,
    /// retryable, where too many run and wait.
    pub(crate) fn take(self: &Arc<Self>, operation: Uuid) -> Result<Option<Taken>> {
        let mut sources = self.sources.lock();
        sources.retain(|_, source| live(source));
        if sources.contains_key(&operation) {
            return Ok(None);
        }
        let taken = sources.values().filter(|s| matches!(s, Source::Taken));
        if taken.count() >= TAKEN_AT_ONCE {
            return Err(NodeApiError::refused(
                agentrun_error::InternalCode::CapacityUnavailable,
                format!("{TAKEN_AT_ONCE} fork sources run or wait on this node: ask again"),
            ));
        }
        sources.insert(operation, Source::Taken);
        Ok(Some(Taken {
            sources: Arc::clone(self),
            operation,
        }))
    }

    /// The disposition of `operation`, where this holds it.
    pub(crate) fn disposition(
        &self,
        operation: Uuid,
    ) -> Option<internal::NodeOperationDisposition> {
        let source = self.sources.lock().get(&operation).cloned()?;
        let (disposition, phase, error) = match source {
            Source::Taken => (
                internal::Disposition::Indeterminate,
                internal::NodeOperationPhase::Prepared,
                None,
            ),
            Source::Refused(error, _) => (
                internal::Disposition::NotApplied,
                internal::NodeOperationPhase::Failed,
                Some(*error),
            ),
        };
        Some(internal::NodeOperationDisposition {
            operation_id: operation,
            disposition,
            phase,
            execution_id: None,
            sandbox: None,
            pause_sealed: None,
            fork_source_sealed: None,
            checkpoint_failure: None,
            error,
            updated_at: crate::prepare::now_ms(),
            template_published: None,
        })
    }
}

#[cfg(test)]
#[path = "sources.test.rs"]
mod tests;
