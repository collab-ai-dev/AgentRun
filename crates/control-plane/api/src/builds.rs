//! The builds of warm stock this replica runs and ran lately, by their operation.
//!
//! The warm controller asks again, under the same operation, for a build whose answer it did not
//! get. A repeat that comes while the build runs waits for its end; one that comes after it, for
//! two minutes, is given what the build ended with. Neither places anything, and neither is
//! charged. A build outlives the call that asked for it, so the controller's timeout does not end
//! one that is about to succeed. A repeat at another replica may build one more: stock is a count,
//! and the controller retires what is above it.

use std::collections::VecDeque;
use std::time::Duration;

use agentrun_error::{OperationKind, PublicAnswer, PublicCode};
use agentrun_identity::{OperationId, SandboxId};
use agentrun_singleflight::{Flight, FlightGroup};
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::time::Instant;

use crate::error::{ApiError, Result};

/// How long a repeat of an ended build is given its end: the warm controller's own time for it.
const KEPT_FOR: Duration = Duration::from_secs(120);

/// The ends kept at once.
const KEPT_MAX: usize = 1_024;

/// Why a build made nothing, as each of its callers is told.
#[derive(Clone, Debug)]
struct Failure {
    answer: PublicAnswer,
    message: String,
    sandboxes: Vec<SandboxId>,
}

type End = std::result::Result<SandboxId, Failure>;

#[derive(Debug, Default)]
struct Ends {
    by_operation: AHashMap<OperationId, End>,
    /// When each ended, oldest first.
    order: VecDeque<(Instant, OperationId)>,
}

impl Ends {
    fn forget(&mut self, now: Instant) {
        while let Some((ended, operation)) = self.order.front().copied() {
            if self.order.len() <= KEPT_MAX && now.duration_since(ended) < KEPT_FOR {
                break;
            }
            self.order.pop_front();
            self.by_operation.remove(&operation);
        }
    }
}

/// The builds of a replica.
#[derive(Debug, Default)]
pub struct Builds {
    running: FlightGroup<OperationId, End>,
    ended: std::sync::Arc<Mutex<Ends>>,
}

impl Builds {
    /// What the build of `operation` ends with: `build`, on a task of its own, for the first call,
    /// and the end of the first call's for every other.
    pub async fn once<F>(&self, operation: OperationId, build: F) -> Result<SandboxId>
    where
        F: Future<Output = Result<SandboxId>> + Send + 'static,
    {
        let leader = match self.running.join(operation) {
            Flight::Leader(leader) => leader,
            Flight::Follower(follower) => return answer(follower.await),
        };
        // Read once the flight is this call's: a build keeps its end before its flight is over.
        let kept = {
            let mut ended = self.ended.lock();
            ended.forget(Instant::now());
            ended.by_operation.get(&operation).cloned()
        };
        if let Some(end) = kept {
            return answer(Some(leader.complete(end)));
        }
        let ended = std::sync::Arc::clone(&self.ended);
        let run = tokio::spawn(async move {
            let end = build.await.map_err(|error| Failure {
                answer: error.public_answer(OperationKind::Create),
                message: error.public_message(OperationKind::Create),
                sandboxes: error.sandbox_ids().to_vec(),
            });
            {
                let mut ended = ended.lock();
                let now = Instant::now();
                ended.by_operation.insert(operation, end.clone());
                ended.order.push_back((now, operation));
                ended.forget(now);
            }
            leader.complete(end)
        });
        answer(run.await.ok())
    }
}

/// `end` as a call answers it; none where the build broke off with no end.
fn answer(end: Option<End>) -> Result<SandboxId> {
    match end {
        Some(Ok(sandbox)) => Ok(sandbox),
        Some(Err(failure)) => {
            Err(ApiError::answer(failure.answer, failure.message)
                .with_sandbox_ids(failure.sandboxes))
        }
        None => Err(ApiError::refused(
            PublicCode::Internal,
            "the build of warm stock ended with no answer",
        )),
    }
}

#[cfg(test)]
#[path = "builds.test.rs"]
mod tests;
