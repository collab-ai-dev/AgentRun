//! The share of a lane that one tenant may hold. A call waits for its share before it waits for a
//! place of the lane: a tenant whose calls waited for their share inside the lane would fill it,
//! and the share would protect nobody.

use std::sync::Arc;

use agentrun_identity::TenantId;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The shares of the tenants that have a call in the lane or waiting for it.
#[derive(Debug)]
pub(crate) struct Shares {
    /// The calls of one tenant at once.
    each: usize,
    held: Arc<Mutex<Held>>,
}

#[derive(Debug, Default)]
struct Held {
    closed: bool,
    tenants: AHashMap<TenantId, Share>,
}

#[derive(Debug)]
struct Share {
    places: Arc<Semaphore>,
    /// The calls that wait for a place or have one: the entry goes with the last.
    calls: usize,
}

/// A call counted at its tenant's share until this goes.
#[derive(Debug)]
struct Call {
    held: Arc<Mutex<Held>>,
    tenant: TenantId,
}

impl Drop for Call {
    fn drop(&mut self) {
        let mut held = self.held.lock();
        if let Some(share) = held.tenants.get_mut(&self.tenant) {
            share.calls -= 1;
            if share.calls == 0 {
                held.tenants.remove(&self.tenant);
            }
        }
    }
}

/// A place in a tenant's share; it is given back when this goes.
#[derive(Debug)]
pub(crate) struct SharePlace {
    // The place goes back before the call is counted off: an entry that goes has all its places.
    _place: OwnedSemaphorePermit,
    _call: Call,
}

impl Shares {
    /// For each tenant one of `parts` parts of a lane of `bound` places, and one place at the
    /// least.
    pub(crate) fn part_of(bound: usize, parts: usize) -> Self {
        Shares {
            each: bound.div_ceil(parts.max(1)).max(1),
            held: Arc::default(),
        }
    }

    /// Waits for a place in the share of `tenant`, holding no thread; none once the shares are
    /// closed.
    pub(crate) async fn enter(&self, tenant: TenantId) -> Option<SharePlace> {
        let (places, call) = {
            let mut held = self.held.lock();
            if held.closed {
                return None;
            }
            let share = held.tenants.entry(tenant).or_insert_with(|| Share {
                places: Arc::new(Semaphore::new(self.each)),
                calls: 0,
            });
            share.calls += 1;
            let call = Call {
                held: Arc::clone(&self.held),
                tenant,
            };
            (Arc::clone(&share.places), call)
        };
        let place = places.acquire_owned().await.ok()?;
        Some(SharePlace {
            _place: place,
            _call: call,
        })
    }

    /// Lets nobody in any more, the calls that wait included.
    pub(crate) fn close(&self) {
        let mut held = self.held.lock();
        held.closed = true;
        for share in held.tenants.values() {
            share.places.close();
        }
    }

    /// The tenants that have a call here.
    #[cfg(test)]
    pub(crate) fn tenants(&self) -> usize {
        self.held.lock().tenants.len()
    }
}
