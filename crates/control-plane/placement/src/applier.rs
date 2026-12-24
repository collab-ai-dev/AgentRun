//! The view's lock, and the task that moves the slots into it.

use std::sync::Arc;
use std::time::Duration;

use agentrun_scheduling::UnixMs;
use parking_lot::{Mutex, MutexGuard};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::metrics::PLACEMENT_METRICS;
use crate::slot::{Slot, Update};
use crate::view::NodeView;

/// The states applied before the task gives way.
const STATES_PER_BATCH: usize = 128;

/// The longest the task rests after a batch.
const LONGEST_REST: Duration = Duration::from_millis(10);

/// The view behind its lock. Only the engine's task, the applier and the supervisor take it, each
/// for one node or for the first half of a round.
#[derive(Debug)]
pub(crate) struct SharedView(Mutex<NodeView>);

impl SharedView {
    pub(crate) fn new(view: NodeView) -> Self {
        SharedView(Mutex::new(view))
    }

    #[cfg(test)]
    pub(crate) fn lock(&self) -> MutexGuard<'_, NodeView> {
        self.0.lock()
    }

    /// Runs `with` under the lock and hands it on: the applier takes it so often that whoever
    /// waits beside it would wait long.
    pub(crate) fn with<R>(&self, with: impl FnOnce(&mut NodeView) -> R) -> R {
        let mut view = self.0.lock();
        let result = with(&mut view);
        MutexGuard::unlock_fair(view);
        result
    }
}

/// Applies the slots of `inbox` one after the other until the inbox closes. After a batch it
/// rests as long as the batch took: under load the states take half of its time at most, and at
/// rest nothing waits.
pub(crate) async fn apply_slots(
    mut inbox: mpsc::UnboundedReceiver<Arc<Slot>>,
    now: impl Fn() -> UnixMs,
    apply: impl Fn(&Slot, Update),
) {
    let mut batch = Vec::with_capacity(STATES_PER_BATCH);
    while inbox.recv_many(&mut batch, STATES_PER_BATCH).await > 0 {
        let began = Instant::now();
        for slot in batch.drain(..) {
            let Some((update, since)) = slot.take() else {
                continue;
            };
            let waited = i64::try_from(now().since(since)).unwrap_or(i64::MAX);
            PLACEMENT_METRICS
                .fact_slot_oldest_milliseconds
                .record(waited);
            apply(&slot, update);
        }
        if !inbox.is_empty() {
            tokio::time::sleep(began.elapsed().min(LONGEST_REST)).await;
        }
    }
}

#[cfg(test)]
#[path = "applier.test.rs"]
mod tests;
