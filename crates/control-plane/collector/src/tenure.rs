//! The origin's tenure as the collector holds it: the claim's verdict, the renewal every third of
//! the lease while a round runs, and the reads the fenced delete makes before each batch.
//!
//! A claim answers whoever holds the tenure. The collector holds it only when the answer names it,
//! its lease is still running, and the lease's remaining time at the claim's send is the asked TTL
//! within 2 s, beside the time the answer took: a larger difference means the two clocks disagree,
//! and every check of a lease against this process's clock would mean nothing. A store that
//! answers late is slow, and its tenure is held. The held lease ends no later than the TTL after
//! the send, which the store's stamp follows, so it never outlasts the store's.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agentrun_error::BoxError;
use agentrun_internal_api::models::{ReapLease, ReapLeaseClaim};
use agentrun_origin::{Tenure, TenureState};
use parking_lot::Mutex;
use tokio::task::JoinHandle;

use crate::store::ControlStore;

/// How far a lease's remaining time at the claim's send may be from the asked TTL, beside the time
/// the answer took.
pub const LEASE_SKEW_MAX: Duration = Duration::from_secs(2);

/// The time this process reads.
pub trait Clock: Send + Sync + 'static {
    /// Now.
    fn now(&self) -> SystemTime;
}

/// The system's clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// Milliseconds since the Unix epoch, as the store writes times.
pub fn unix_ms(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_millis())
            .map(|ms| -ms)
            .unwrap_or(i64::MIN),
    }
}

/// The time of `ms` milliseconds since the Unix epoch.
pub fn from_unix_ms(ms: i64) -> SystemTime {
    let magnitude = Duration::from_millis(ms.unsigned_abs());
    if ms >= 0 {
        UNIX_EPOCH.checked_add(magnitude).unwrap_or(UNIX_EPOCH)
    } else {
        UNIX_EPOCH.checked_sub(magnitude).unwrap_or(UNIX_EPOCH)
    }
}

/// A tenure this collector holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldTenure {
    /// This collector's holder name.
    pub holder: String,
    /// The fence its writes carry.
    pub fence: u64,
    /// Until when the lease runs.
    pub lease_until: SystemTime,
}

/// What a claim's answer means for this collector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Claimed {
    /// This collector holds the tenure.
    Held(HeldTenure),
    /// Another holder's lease runs.
    Other { holder: String, fence: u64 },
    /// The answer names this collector but its lease is past, or its remaining time is not the
    /// asked TTL: the clocks disagree.
    Skewed { remaining: Option<Duration> },
}

/// Judges the answer, come at `now`, of a claim sent at `asked`.
pub fn judge(
    lease: &ReapLease,
    holder: &str,
    ttl: Duration,
    asked: SystemTime,
    now: SystemTime,
) -> Claimed {
    if lease.holder != holder {
        return Claimed::Other {
            holder: lease.holder.clone(),
            fence: lease.fence,
        };
    }
    let stamped = from_unix_ms(lease.lease_until);
    let Ok(remaining) = stamped.duration_since(asked) else {
        return Claimed::Skewed { remaining: None };
    };
    let waited = now.duration_since(asked).unwrap_or_default();
    if remaining + LEASE_SKEW_MAX < ttl || remaining > ttl + waited + LEASE_SKEW_MAX {
        return Claimed::Skewed {
            remaining: Some(remaining),
        };
    }
    let lease_until = stamped.min(asked + ttl);
    if lease_until <= now {
        return Claimed::Skewed { remaining: None };
    }
    Claimed::Held(HeldTenure {
        holder: holder.to_owned(),
        fence: lease.fence,
        lease_until,
    })
}

/// The tenure as the fenced delete reads it before each batch: a renewal by this holder, which
/// answers whoever holds it.
#[derive(Debug)]
pub struct StoreTenure<S> {
    store: Arc<S>,
    name: String,
    holder: String,
    ttl: Duration,
}

impl<S: ControlStore> StoreTenure<S> {
    /// The tenure `name` as `holder` renews it with `ttl`.
    pub fn new(store: Arc<S>, name: String, holder: String, ttl: Duration) -> Self {
        StoreTenure {
            store,
            name,
            holder,
            ttl,
        }
    }
}

impl<S: ControlStore> Tenure for StoreTenure<S> {
    fn read(&self) -> impl Future<Output = Result<TenureState, BoxError>> + Send {
        let claim = ReapLeaseClaim::new(self.holder.clone(), self.ttl.as_secs());
        async move {
            let lease = self
                .store
                .claim_tenure(&self.name, claim)
                .await
                .map_err(BoxError::new)?;
            Ok(TenureState {
                holder: lease.holder,
                fence: lease.fence,
                lease_until: from_unix_ms(lease.lease_until),
            })
        }
    }
}

/// Why a kept tenure was lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    /// Who holds it now, as far as this collector knows.
    pub holder: String,
    /// At which fence.
    pub fence: u64,
}

#[derive(Debug)]
struct Kept {
    lease_until: SystemTime,
    lost: Option<Lost>,
}

/// Renews a held tenure every third of its lease while a round runs, and says once it is lost:
/// to another holder, at another fence, or by a lease that ran out unrenewed.
pub struct TenureKeeper {
    kept: Arc<Mutex<Kept>>,
    clock: Arc<dyn Clock>,
    task: JoinHandle<()>,
}

impl TenureKeeper {
    /// Starts renewing `held` on the current runtime.
    pub fn start<S: ControlStore>(
        store: Arc<S>,
        name: String,
        held: HeldTenure,
        ttl: Duration,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let kept = Arc::new(Mutex::new(Kept {
            lease_until: held.lease_until,
            lost: None,
        }));
        let task = tokio::spawn(renew(
            store,
            name,
            held,
            ttl,
            Arc::clone(&clock),
            Arc::clone(&kept),
        ));
        TenureKeeper { kept, clock, task }
    }

    /// Whether the tenure is lost, and to whom.
    pub fn lost(&self) -> Option<Lost> {
        let kept = self.kept.lock();
        if let Some(lost) = &kept.lost {
            return Some(lost.clone());
        }
        if kept.lease_until <= self.clock.now() {
            return Some(Lost {
                holder: String::new(),
                fence: 0,
            });
        }
        None
    }
}

impl std::fmt::Debug for TenureKeeper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TenureKeeper")
            .field("kept", &*self.kept.lock())
            .finish_non_exhaustive()
    }
}

impl Drop for TenureKeeper {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn renew<S: ControlStore>(
    store: Arc<S>,
    name: String,
    held: HeldTenure,
    ttl: Duration,
    clock: Arc<dyn Clock>,
    kept: Arc<Mutex<Kept>>,
) {
    let period = (ttl / 3).max(Duration::from_millis(100));
    loop {
        tokio::time::sleep(period).await;
        let claim = ReapLeaseClaim::new(held.holder.clone(), ttl.as_secs());
        let asked = clock.now();
        let answer = match store.claim_tenure(&name, claim).await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::warn!(tenure = %name, error = %error, "cannot renew the tenure; the lease runs on");
                continue;
            }
        };
        let mut guard = kept.lock();
        match judge(&answer, &held.holder, ttl, asked, clock.now()) {
            Claimed::Held(renewed) if renewed.fence == held.fence => {
                guard.lease_until = renewed.lease_until;
            }
            Claimed::Held(renewed) => {
                guard.lost = Some(Lost {
                    holder: renewed.holder,
                    fence: renewed.fence,
                });
                return;
            }
            Claimed::Other { holder, fence } => {
                guard.lost = Some(Lost { holder, fence });
                return;
            }
            Claimed::Skewed { .. } => {
                guard.lost = Some(Lost {
                    holder: answer.holder,
                    fence: answer.fence,
                });
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "tenure.test.rs"]
mod tests;
