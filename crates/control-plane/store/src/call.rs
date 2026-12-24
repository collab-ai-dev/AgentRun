//! Store calls: each call is one transaction, run on a blocking thread within the call bounds.
//!
//! `call_threads` calls run at once and `call_queue` wait, holding no thread; a call past both
//! answers `503`. A `contended` or `unavailable` transaction runs again inside the call, at most 4
//! times, the first after 5 ms and each later one four times longer. A transaction body changes
//! nothing outside its transaction, so a rerun is safe.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use crate::backend::{Access, Database, Tx};
use crate::error::{InvariantSnafu, OverloadedSnafu, PanickedSnafu, Result, StoreError};
use crate::logic::Limits;
use crate::logic::policy_feed::PolicyFeed;
use crate::metrics::{CallAccess, CallOutcome, METRICS, RerunCause};

/// Reruns of one transaction inside its call.
pub const RERUNS: u32 = 4;
/// The wait before the first rerun.
pub const FIRST_RERUN: Duration = Duration::from_millis(5);

/// The bounds of the calls one replica runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallBounds {
    /// Calls that run at once, each on a blocking thread.
    pub call_threads: usize,
    /// Calls that wait for a thread, holding none.
    pub call_queue: usize,
}

impl Default for CallBounds {
    fn default() -> Self {
        CallBounds {
            call_threads: 16,
            call_queue: 4096,
        }
    }
}

#[derive(Debug)]
struct Inner {
    db: Database,
    bounds: CallBounds,
    limits: Limits,
    policy_feed: PolicyFeed,
    permits: Arc<Semaphore>,
    admitted: AtomicUsize,
}

/// The store: a database and the bounds its calls run within. Cloning shares it.
#[derive(Clone, Debug)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Admitted<'a>(&'a AtomicUsize);

impl Drop for Admitted<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn outcome_of(error: &StoreError) -> CallOutcome {
    match error {
        StoreError::Unavailable { .. } => CallOutcome::Unavailable,
        StoreError::Contended { .. } => CallOutcome::Contended,
        StoreError::TimedOut { .. } => CallOutcome::TimedOut,
        StoreError::CommitUnknown { .. } => CallOutcome::CommitUnknown,
        StoreError::Overloaded { .. } => CallOutcome::Overloaded,
        StoreError::Panicked { .. } => CallOutcome::Panicked,
        StoreError::Refused { .. } | StoreError::Decode { .. } => CallOutcome::Refused,
        _ => CallOutcome::Backend,
    }
}

/// Runs one transaction body, again on `contended` or `unavailable`, within the reruns.
pub fn run<T>(db: &Database, access: Access, body: &dyn Fn(&mut dyn Tx) -> Result<T>) -> Result<T> {
    let mut delay = FIRST_RERUN;
    let mut attempt = 0;
    loop {
        let mut out = None;
        let result = db.transaction(access, &mut |tx| {
            out = Some(body(tx)?);
            Ok(())
        });
        match result {
            Ok(()) => {
                return out.ok_or_else(|| {
                    InvariantSnafu {
                        what: "call",
                        detail: "a committed body answered nothing",
                    }
                    .build()
                });
            }
            Err(error) => {
                let unavailable = matches!(error, StoreError::Unavailable { .. });
                if unavailable {
                    db.drop_idle();
                }
                if !error.reruns() || attempt >= RERUNS {
                    return Err(error);
                }
                METRICS
                    .reruns_total
                    .with(if unavailable {
                        RerunCause::Unavailable
                    } else {
                        RerunCause::Contended
                    })
                    .inc();
                std::thread::sleep(delay);
                delay *= 4;
                attempt += 1;
            }
        }
    }
}

impl Store {
    /// A store over an open database, with the default limits of a tenant.
    pub fn new(db: Database, bounds: CallBounds) -> Self {
        Self::with_limits(db, bounds, Limits::default())
    }

    /// A store over an open database whose tenants hold at most `limits`.
    pub fn with_limits(db: Database, bounds: CallBounds, limits: Limits) -> Self {
        let threads = bounds.call_threads.max(1);
        Store {
            inner: Arc::new(Inner {
                db,
                bounds: CallBounds {
                    call_threads: threads,
                    call_queue: bounds.call_queue,
                },
                limits,
                policy_feed: PolicyFeed::default(),
                permits: Arc::new(Semaphore::new(threads)),
                admitted: AtomicUsize::new(0),
            }),
        }
    }

    /// The database.
    pub fn database(&self) -> &Database {
        &self.inner.db
    }

    /// What one tenant may hold open at once.
    pub fn limits(&self) -> Limits {
        self.inner.limits
    }

    /// What the polls of the tenant policies learned.
    pub fn policy_feed(&self) -> &PolicyFeed {
        &self.inner.policy_feed
    }

    /// The call bounds.
    pub fn bounds(&self) -> CallBounds {
        self.inner.bounds
    }

    /// Runs a read call.
    pub async fn read<T, F>(&self, body: F) -> Result<T>
    where
        T: Send + 'static,
        F: Fn(&mut dyn Tx) -> Result<T> + Send + Sync + 'static,
    {
        self.call(Access::Read, body).await
    }

    /// Runs a write call.
    pub async fn write<T, F>(&self, body: F) -> Result<T>
    where
        T: Send + 'static,
        F: Fn(&mut dyn Tx) -> Result<T> + Send + Sync + 'static,
    {
        self.call(Access::Write, body).await
    }

    /// Runs one call: admitted within the bounds, on a blocking thread, as one transaction.
    pub async fn call<T, F>(&self, access: Access, body: F) -> Result<T>
    where
        T: Send + 'static,
        F: Fn(&mut dyn Tx) -> Result<T> + Send + Sync + 'static,
    {
        let started = Instant::now();
        let result = self.admit_and_run(access, body).await;
        let label = match access {
            Access::Read => CallAccess::Read,
            Access::Write => CallAccess::Write,
        };
        METRICS
            .call_seconds
            .with(label)
            .observe_duration(started.elapsed());
        let outcome = match &result {
            Ok(_) => CallOutcome::Committed,
            Err(e) => outcome_of(e),
        };
        METRICS.calls_total.with(outcome).inc();
        result
    }

    async fn admit_and_run<T, F>(&self, access: Access, body: F) -> Result<T>
    where
        T: Send + 'static,
        F: Fn(&mut dyn Tx) -> Result<T> + Send + Sync + 'static,
    {
        let bound = self.inner.bounds.call_threads + self.inner.bounds.call_queue;
        if self.inner.admitted.fetch_add(1, Ordering::AcqRel) >= bound {
            self.inner.admitted.fetch_sub(1, Ordering::AcqRel);
            return OverloadedSnafu.fail();
        }
        let _admitted = Admitted(&self.inner.admitted);
        let permit = match self.inner.permits.clone().acquire_owned().await {
            Ok(permit) => permit,
            Err(_) => return OverloadedSnafu.fail(),
        };
        let inner = Arc::clone(&self.inner);
        let joined = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            run(&inner.db, access, &body)
        })
        .await;
        match joined {
            Ok(result) => result,
            Err(_) => PanickedSnafu.fail(),
        }
    }

    /// Runs one call on the calling thread, outside the bounds: for start-up and tools.
    pub fn call_blocking<T>(
        &self,
        access: Access,
        body: &dyn Fn(&mut dyn Tx) -> Result<T>,
    ) -> Result<T> {
        run(&self.inner.db, access, body)
    }
}

#[cfg(test)]
#[path = "call.test.rs"]
mod tests;
