//! The cell tenure: a lease in the control store that every replica claims every third of its
//! lifetime. Only the holder runs the master round and the warm controller, and only while its
//! lease is in the future by this process's monotonic clock; every write it makes carries its
//! fence, so an old holder that wakes from a pause is refused where the write lands.
//!
//! | Claim answer | Outcome |
//! |---|---|
//! | Another holder | Not held |
//! | This holder, remaining time within 2 s of the asked TTL | Held until the claim's send time plus the smaller of the two |
//! | This holder, remaining time off by more than 2 s | Refused: the clocks disagree, not held |
//! | No answer, or one that took the whole lease | The held tenure stays until its lease runs out |
//!
//! The remaining time is taken at the claim's send. The store stamps the lease between the send
//! and the answer, so clocks that agree leave it between the TTL and the TTL plus the time the
//! answer took: a store that answers late is slow, and its tenure is kept. The held lease counts
//! from the send by the monotonic clock, so it always ends before the store's.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::ReapLeaseClaim;
use parking_lot::Mutex;
use tokio::sync::watch;

use crate::clock::Clock;
use crate::store::StoreApi;

/// The most a lease's remaining time at the claim's send may differ from the asked TTL, beside
/// the time the answer took.
pub const TTL_SKEW_MS: i64 = 2_000;

/// A tenure this process holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// The monotonic fence; it travels on every write of the tenure.
    pub fence: u64,
    /// The lease's end in the store's clock (Unix milliseconds).
    pub lease_until_ms: i64,
    /// When the store started this tenure: silence counts only after it.
    pub observer_resumed_at_ms: i64,
    /// The lease's end by this process's monotonic clock.
    pub until: Duration,
}

/// What a claim did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Claim {
    /// A new tenure: the fence moved (a takeover when another holder had one before).
    Acquired {
        /// The new fence.
        fence: u64,
    },
    /// The held tenure was renewed.
    Renewed,
    /// Another replica holds the tenure.
    Elsewhere,
    /// The answer's lease disagrees with the asked TTL by more than 2 s.
    Refused,
    /// No answer within the lease it asked: the held tenure (if any) stays until its lease runs
    /// out.
    Unanswered,
}

/// The cell tenure as one replica sees it.
pub struct Tenure {
    cell_id: String,
    holder: String,
    ttl: Duration,
    clock: Arc<dyn Clock>,
    held: Mutex<Option<Held>>,
    /// When the store last answered a claim, by this process's monotonic clock.
    answered: Mutex<Option<Duration>>,
    /// The fence of the held tenure, 0 while none is held, for who waits for its end.
    fence: watch::Sender<u64>,
}

impl std::fmt::Debug for Tenure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tenure")
            .field("cell_id", &self.cell_id)
            .field("holder", &self.holder)
            .field("held", &*self.held.lock())
            .finish()
    }
}

impl Tenure {
    /// The tenure of `cell_id` as `holder` claims it, for `ttl`.
    pub fn new(cell_id: String, holder: String, ttl: Duration, clock: Arc<dyn Clock>) -> Self {
        Tenure {
            cell_id,
            holder,
            ttl,
            clock,
            held: Mutex::new(None),
            answered: Mutex::new(None),
            fence: watch::Sender::new(0),
        }
    }

    /// Changes what is held, and tells who waits for it, before anybody else can read it.
    fn keep(&self, held: &mut Option<Held>, next: Option<Held>) {
        *held = next;
        self.fence.send_if_modified(|fence| {
            let now = next.map_or(0, |held| held.fence);
            std::mem::replace(fence, now) != now
        });
    }

    /// The cell.
    pub fn cell_id(&self) -> &str {
        &self.cell_id
    }

    /// This replica's holder name.
    pub fn holder(&self) -> &str {
        &self.holder
    }

    /// Whether the store answered a claim within the last lease, whoever holds the tenure.
    pub fn hears_the_store(&self) -> bool {
        let answered = *self.answered.lock();
        answered.is_some_and(|at| self.clock.monotonic().saturating_sub(at) <= self.ttl)
    }

    /// Claims or renews the tenure; its only call is the claim.
    pub async fn claim<S: StoreApi>(&self, store: &S) -> Claim {
        let sent = self.clock.monotonic();
        let ttl_ms = i64::try_from(self.ttl.as_millis()).unwrap_or(i64::MAX);
        let request = ReapLeaseClaim {
            holder: self.holder.clone(),
            lease_ttl_secs: self.ttl.as_secs(),
            release: None,
        };
        let lease = match store.claim_tenure(&self.cell_id, &request).await {
            Ok(lease) => lease,
            Err(error) => {
                tracing::debug!(error = %error, "the tenure claim was not answered");
                return Claim::Unanswered;
            }
        };
        let answered = self.clock.monotonic();
        *self.answered.lock() = Some(answered);
        let mut held = self.held.lock();
        if !lease.granted {
            self.keep(&mut held, None);
            return Claim::Elsewhere;
        }
        let waited = i64::try_from(answered.saturating_sub(sent).as_millis()).unwrap_or(i64::MAX);
        let remaining = lease
            .lease_until
            .saturating_sub(self.clock.now_ms())
            .saturating_add(waited);
        let over = remaining.saturating_sub(ttl_ms);
        if over < -TTL_SKEW_MS || over > waited.saturating_add(TTL_SKEW_MS) {
            tracing::warn!(
                remaining_ms = remaining,
                ttl_ms,
                waited_ms = waited,
                "the tenure's lease disagrees with its TTL: the clocks differ; not held"
            );
            self.keep(&mut held, None);
            return Claim::Refused;
        }
        let kept = u64::try_from(remaining.clamp(0, ttl_ms)).unwrap_or(0);
        let next = Held {
            fence: lease.fence,
            lease_until_ms: lease.lease_until,
            observer_resumed_at_ms: lease.observer_resumed_at,
            until: sent + Duration::from_millis(kept),
        };
        if next.until <= answered {
            return Claim::Unanswered;
        }
        let before = *held;
        self.keep(&mut held, Some(next));
        match before {
            Some(b) if b.fence == next.fence => Claim::Renewed,
            _ => Claim::Acquired { fence: next.fence },
        }
    }

    /// The tenure, while its lease is in the future.
    pub fn current(&self) -> Option<Held> {
        let now = self.clock.monotonic();
        let mut held = self.held.lock();
        match *held {
            Some(h) if h.until > now => Some(h),
            Some(_) => {
                self.keep(&mut held, None);
                None
            }
            None => None,
        }
    }

    /// Whether this replica holds the tenure now.
    pub fn holds(&self) -> bool {
        self.current().is_some()
    }

    /// Whether this replica holds the tenure at `fence` now.
    pub fn holds_fence(&self, fence: u64) -> bool {
        self.current().is_some_and(|h| h.fence == fence)
    }

    /// How long the held lease lasts from now.
    pub fn remaining(&self) -> Option<Duration> {
        let now = self.clock.monotonic();
        self.current().map(|h| h.until.saturating_sub(now))
    }

    /// Runs `work` while this replica holds the tenure at `fence`. Once the tenure is lost the
    /// work is dropped where it waits, and `None` is answered.
    pub async fn while_held<F: Future>(&self, fence: u64, work: F) -> Option<F::Output> {
        let mut now = self.fence.subscribe();
        let lost = async move {
            while *now.borrow_and_update() == fence {
                if now.changed().await.is_err() {
                    return;
                }
            }
        };
        tokio::select! {
            biased;
            () = lost => None,
            done = work => Some(done),
        }
    }

    /// Runs `work` as [`Tenure::while_held`] does, and drops it `margin` before the lease ends as
    /// it was renewed last: for work whose calls carry no fence, so none is sent that may arrive
    /// under the next holder.
    pub async fn while_sure<F: Future>(
        &self,
        fence: u64,
        margin: Duration,
        work: F,
    ) -> Option<F::Output> {
        let ends = async {
            while let Some(held) = self.current() {
                let left = (held.until).saturating_sub(self.clock.monotonic() + margin);
                if held.fence != fence || left.is_zero() {
                    return;
                }
                // The lease may be renewed meanwhile: it is looked at again then.
                tokio::time::sleep(left).await;
            }
        };
        let sure = async {
            tokio::select! {
                biased;
                () = ends => None,
                done = work => Some(done),
            }
        };
        self.while_held(fence, sure).await.flatten()
    }

    /// Does `act` if this replica holds the tenure at `fence`, with no moment in between in which
    /// the tenure could be lost: what `act` opens is there to be closed when the loss is seen.
    pub fn if_held<T>(&self, fence: u64, act: impl FnOnce() -> T) -> Option<T> {
        let now = self.clock.monotonic();
        let held = self.held.lock();
        let is_held = held.is_some_and(|h| h.fence == fence && h.until > now);
        is_held.then(act)
    }

    /// Gives the tenure up locally (the process stops). Answers whether it was held.
    pub fn drop_held(&self) -> bool {
        let was_held = self.holds();
        self.keep(&mut self.held.lock(), None);
        was_held
    }

    /// Gives the tenure back to the store, so that the next holder need not wait until the lease
    /// runs out. Nothing follows from the answer: without one the lease runs out.
    pub async fn give_back<S: StoreApi>(&self, store: &S) {
        let request = ReapLeaseClaim {
            holder: self.holder.clone(),
            lease_ttl_secs: 1,
            release: Some(true),
        };
        match store.claim_tenure(&self.cell_id, &request).await {
            Ok(_) => tracing::info!("the cell tenure was given back"),
            Err(error) => tracing::info!(%error, "the cell tenure was not given back"),
        }
    }
}

#[cfg(test)]
#[path = "tenure.test.rs"]
mod tests;
