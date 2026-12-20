//! Objects restores are still settling: a memory device's prefault holds its chain's objects,
//! an image device's playback its images' layers, until it ends. A fill of a held object waits
//! for it to settle, at most [`SETTLE_WAIT_LIMIT`], so what the restore fetched is what the
//! fill then finds in the sparse cache, rather than a second fetch of the same bytes beside it.

use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::Notify;

/// The longest a fill waits for the restores settling its object.
pub const SETTLE_WAIT_LIMIT: Duration = Duration::from_secs(60);

/// The objects held, each with the holds on it; on the engine every broker draws from.
#[derive(Debug, Default)]
pub struct Settling {
    held: Mutex<AHashMap<ObjectName, usize>>,
    changed: Notify,
}

impl Settling {
    /// No object held.
    pub fn new() -> Arc<Self> {
        Arc::new(Settling::default())
    }

    /// Holds `objects` until the answer drops.
    pub fn hold(self: &Arc<Self>, objects: impl IntoIterator<Item = ObjectName>) -> SettlingHold {
        let mut objects: Vec<ObjectName> = objects.into_iter().collect();
        objects.sort_unstable();
        objects.dedup();
        let mut held = self.held.lock();
        for object in &objects {
            *held.entry(*object).or_default() += 1;
        }
        drop(held);
        SettlingHold {
            settling: Arc::clone(self),
            objects,
        }
    }

    /// Whether a restore still settles `object`.
    pub fn is_held(&self, object: &ObjectName) -> bool {
        self.held.lock().contains_key(object)
    }

    /// The objects held now.
    pub fn held(&self) -> usize {
        self.held.lock().len()
    }

    /// Waits until no restore holds `object`, at most `limit`; answers whether it settled.
    pub async fn settled(&self, object: &ObjectName, limit: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + limit;
        loop {
            let notified = self.changed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if !self.is_held(object) {
                return true;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return !self.is_held(object);
            }
        }
    }

    fn release(&self, objects: &[ObjectName]) {
        let mut held = self.held.lock();
        let mut settled = false;
        for object in objects {
            if let Some(holds) = held.get_mut(object) {
                *holds -= 1;
                if *holds == 0 {
                    held.remove(object);
                    settled = true;
                }
            }
        }
        drop(held);
        // A waiter wakes only when an object settled: a hold let go beside another wakes none.
        if settled {
            self.changed.notify_waiters();
        }
    }
}

/// A restore's hold on objects it still settles; it lets go on drop.
#[derive(Debug)]
pub struct SettlingHold {
    settling: Arc<Settling>,
    objects: Vec<ObjectName>,
}

impl SettlingHold {
    /// The objects held.
    pub fn objects(&self) -> &[ObjectName] {
        &self.objects
    }
}

impl Drop for SettlingHold {
    fn drop(&mut self) {
        self.settling.release(&self.objects);
    }
}

#[cfg(test)]
#[path = "settling.test.rs"]
mod tests;
