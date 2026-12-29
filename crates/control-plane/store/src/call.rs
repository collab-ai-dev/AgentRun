//! Store calls: a call decodes its request, runs its transactions and encodes its answer on one
//! call thread, within the call bounds and a deadline.
//!
//! `call_threads` calls run at once and `call_queue` wait, holding no thread; a call past both, and
//! one whose deadline passes while it waits, answers `503`. The deadline counts from the admission:
//! no statement is sent after it, so a caller that waits longer always learns the outcome. A
//! `contended` or `unavailable` transaction runs again inside the call, at most 4 times, the first
//! after 5 ms and each later one four times longer. A transaction body changes nothing outside its
//! transaction, so a rerun is safe.
//!
//! A call of the index of disk versions takes one of a few turns of its own before it asks for one
//! of the store's: however many of them come at once, the store has two of them at a time.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_metrics::GaugeSeries;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::backend::{Access, Database, Tx};
use crate::error::{OverloadedSnafu, PanickedSnafu, Result, StoreError, invariant};
use crate::http::CallName;
use crate::logic::Limits;
use crate::logic::policy_feed::PolicyFeed;
use crate::metrics::{CallOutcome, METRICS, RerunCause};

/// Reruns of one transaction inside its call.
pub const RERUNS: u32 = 4;
/// The wait before the first rerun.
pub const FIRST_RERUN: Duration = Duration::from_millis(5);
/// How long after its admission a call sends statements.
pub const DEADLINE: Duration = Duration::from_secs(10);
/// How often the store asks its database whether it answers.
const PROBE_EVERY: Duration = Duration::from_secs(2);
/// How long one answer of the database counts.
const PROBE_HOLDS: Duration = Duration::from_secs(5);

/// How many calls of the index run at once, where the store has threads for at least four times
/// as many calls.
pub const INDEX_THREADS: usize = 2;
/// How many calls of the index wait for one of its turns, holding none of the store's.
pub const INDEX_QUEUE: usize = 256;

/// Whose turns a call takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CallClass {
    /// One of the store's.
    #[default]
    Ordinary,
    /// One of the index's own few first, and one of the store's after it. What the nodes tell of
    /// their disk versions, and what a tenant reads of that: after a restart of a cell all nodes
    /// tell everything at once, and no create, archive or resume may wait behind them.
    Index,
}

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
    index_permits: Arc<Semaphore>,
    index_admitted: AtomicUsize,
    opened: Instant,
    /// Whether the process stops: it serves on, and is not ready.
    is_leaving: AtomicBool,
    /// Milliseconds after `opened` until which the database counts as reached.
    ready_until: AtomicU64,
}

/// The store: a database and the bounds its calls run within. Cloning shares it.
#[derive(Clone, Debug)]
pub struct Store {
    inner: Arc<Inner>,
}

/// A place among the calls that run or wait.
struct Admitted(Arc<Inner>);

impl Drop for Admitted {
    fn drop(&mut self) {
        self.0.admitted.fetch_sub(1, Ordering::AcqRel);
    }
}

/// A place among the calls of the index that run or wait.
struct IndexAdmitted(Arc<Inner>);

impl Drop for IndexAdmitted {
    fn drop(&mut self) {
        self.0.index_admitted.fetch_sub(1, Ordering::AcqRel);
    }
}

/// One of the index's turns: held while its call waits for the store's and while it runs.
struct IndexTurn {
    _admitted: IndexAdmitted,
    _permit: OwnedSemaphorePermit,
}

/// One of the things a gauge counts, while it lasts.
pub(crate) struct Counted(GaugeSeries<'static>);

impl Counted {
    pub(crate) fn one(gauge: GaugeSeries<'static>) -> Self {
        gauge.inc();
        Counted(gauge)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.dec();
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
        StoreError::Invariant { .. } | StoreError::Corrupt { .. } => CallOutcome::Invariant,
        StoreError::Refused { .. }
        | StoreError::Decode { .. }
        | StoreError::StaleCopies { .. }
        | StoreError::Unproven { .. } => CallOutcome::Refused,
        _ => CallOutcome::Backend,
    }
}

/// A call on its thread.
#[derive(Debug)]
pub struct Running<'a> {
    store: &'a Store,
    name: CallName,
    deadline: Option<Instant>,
}

impl Running<'_> {
    /// The store.
    pub fn store(&self) -> &Store {
        self.store
    }

    /// Runs one transaction body, again on `contended` or `unavailable`, within the reruns and the
    /// deadline.
    pub fn transaction<T>(
        &self,
        access: Access,
        body: &dyn Fn(&mut dyn Tx) -> Result<T>,
    ) -> Result<T> {
        let mut delay = FIRST_RERUN;
        let mut attempt = 0;
        loop {
            let error = match self.attempt(access, body) {
                Ok(out) => return Ok(out),
                Err(error) => error,
            };
            let unavailable = matches!(error, StoreError::Unavailable { .. });
            if unavailable {
                self.store.inner.db.drop_idle();
            }
            let late = self.deadline.is_some_and(|by| Instant::now() + delay >= by);
            if !error.reruns() || attempt >= RERUNS || late {
                return Err(error);
            }
            let cause = if unavailable {
                RerunCause::Unavailable
            } else {
                RerunCause::Contended
            };
            METRICS.reruns_total.with(cause).inc();
            tracing::debug!(call = self.name.as_str(), %error, "a transaction runs again");
            std::thread::sleep(delay);
            delay *= 4;
            attempt += 1;
        }
    }

    fn attempt<T>(&self, access: Access, body: &dyn Fn(&mut dyn Tx) -> Result<T>) -> Result<T> {
        let started = Instant::now();
        let mut out = None;
        let mut statements = 0;
        let db = &self.store.inner.db;
        let ended = db.transaction_by(access, self.deadline, &mut |tx| {
            let answer = body(tx);
            statements = tx.statements();
            out = Some(answer?);
            Ok(())
        });
        let took = METRICS.transaction_seconds.with(self.name);
        took.observe_duration(started.elapsed());
        let sent = METRICS.transaction_statements.with(self.name);
        sent.observe(statements);
        ended?;
        match out {
            Some(out) => Ok(out),
            None => invariant("call", "a committed body answered nothing"),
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
                index_permits: Arc::new(Semaphore::new((threads / 4).clamp(1, INDEX_THREADS))),
                index_admitted: AtomicUsize::new(0),
                opened: Instant::now(),
                is_leaving: AtomicBool::new(false),
                ready_until: AtomicU64::new(0),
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
        F: Fn(&mut dyn Tx) -> Result<T> + Send + 'static,
    {
        self.work(CallName::INTERNAL, move |running| {
            running.transaction(Access::Read, &body)
        })
        .await
    }

    /// Runs a write call.
    pub async fn write<T, F>(&self, body: F) -> Result<T>
    where
        T: Send + 'static,
        F: Fn(&mut dyn Tx) -> Result<T> + Send + 'static,
    {
        self.work(CallName::INTERNAL, move |running| {
            running.transaction(Access::Write, &body)
        })
        .await
    }

    /// Runs one call: admitted within the bounds, on a call thread, by its deadline.
    pub async fn work<T, F>(&self, name: CallName, job: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Running<'_>) -> Result<T> + Send + 'static,
    {
        self.work_in(name.class(), name, job).await
    }

    /// As [`Store::work`], with the turns of `class`.
    pub(crate) async fn work_in<T, F>(&self, class: CallClass, name: CallName, job: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Running<'_>) -> Result<T> + Send + 'static,
    {
        let result = self.admit_and_run(class, name, job).await;
        let outcome = match &result {
            Ok(_) => CallOutcome::Committed,
            Err(StoreError::Overloaded { .. }) if class == CallClass::Index => {
                CallOutcome::IndexFull
            }
            Err(e) => outcome_of(e),
        };
        METRICS.calls_total.with(outcome).inc();
        result
    }

    /// One of the index's own turns, by `deadline`.
    async fn index_turn(&self, deadline: Instant) -> Result<IndexTurn> {
        let inner = &self.inner;
        if inner.index_admitted.fetch_add(1, Ordering::AcqRel) >= INDEX_THREADS + INDEX_QUEUE {
            inner.index_admitted.fetch_sub(1, Ordering::AcqRel);
            return OverloadedSnafu.fail();
        }
        let admitted = IndexAdmitted(Arc::clone(inner));
        let _waiting = Counted::one(METRICS.index_calls_waiting.with(()));
        let permit = Arc::clone(&inner.index_permits).acquire_owned();
        let Ok(Ok(permit)) = tokio::time::timeout_at(deadline.into(), permit).await else {
            return OverloadedSnafu.fail();
        };
        Ok(IndexTurn {
            _admitted: admitted,
            _permit: permit,
        })
    }

    async fn admit_and_run<T, F>(&self, class: CallClass, name: CallName, job: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Running<'_>) -> Result<T> + Send + 'static,
    {
        let deadline = Instant::now() + DEADLINE;
        let index_turn = match class {
            CallClass::Ordinary => None,
            CallClass::Index => Some(self.index_turn(deadline).await?),
        };
        let queued = Instant::now();
        let inner = &self.inner;
        let bound = inner.bounds.call_threads + inner.bounds.call_queue;
        if inner.admitted.fetch_add(1, Ordering::AcqRel) >= bound {
            inner.admitted.fetch_sub(1, Ordering::AcqRel);
            return OverloadedSnafu.fail();
        }
        let admitted = Admitted(Arc::clone(inner));
        let waiting = Counted::one(METRICS.calls_waiting.with(()));
        let permit = Arc::clone(&inner.permits).acquire_owned();
        let Ok(Ok(permit)) = tokio::time::timeout_at(deadline.into(), permit).await else {
            return OverloadedSnafu.fail();
        };
        drop(waiting);
        let waited = METRICS.queue_seconds.with(());
        waited.observe_duration(queued.elapsed());
        let store = self.clone();
        // A caller that goes away while its call runs leaves the call its place and its thread.
        let ran = tokio::task::spawn_blocking(move || {
            let _held = (
                index_turn,
                admitted,
                permit,
                Counted::one(METRICS.calls_running.with(())),
            );
            job(&Running {
                store: &store,
                name,
                deadline: Some(deadline),
            })
        });
        ran.await.unwrap_or_else(|_| PanickedSnafu.fail())
    }

    /// Runs one transaction on the calling thread, outside the bounds: for start-up and tools.
    pub fn call_blocking<T>(
        &self,
        access: Access,
        body: &dyn Fn(&mut dyn Tx) -> Result<T>,
    ) -> Result<T> {
        let running = Running {
            store: self,
            name: CallName::INTERNAL,
            deadline: None,
        };
        running.transaction(access, body)
    }

    /// Whether callers may be sent here: the database answered a moment ago
    /// ([`Store::watch_database`] asks it), and the process does not stop.
    pub fn is_ready(&self) -> bool {
        !self.inner.is_leaving.load(Ordering::Relaxed)
            && self.uptime_ms(Duration::ZERO) < self.inner.ready_until.load(Ordering::Relaxed)
    }

    /// The first step of a stop: the store answers its calls as before, and is not ready.
    pub fn leaves(&self) {
        self.inner.is_leaving.store(true, Ordering::Relaxed);
    }

    fn uptime_ms(&self, more: Duration) -> u64 {
        let uptime = self.inner.opened.elapsed() + more;
        u64::try_from(uptime.as_millis()).unwrap_or(u64::MAX)
    }

    /// Asks the database every 2 s whether it answers, outside the call bounds: a store that is
    /// full is ready, and one that reaches no database is not.
    pub async fn watch_database(self) {
        let mut every = tokio::time::interval(PROBE_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            let store = self.clone();
            let asked = tokio::task::spawn_blocking(move || {
                let db = store.database();
                let asked = db.transaction(Access::Read, &mut |tx| tx.horizon().map(drop));
                if matches!(asked, Err(StoreError::Unavailable { .. })) {
                    db.drop_idle();
                }
                asked
            });
            match asked.await {
                Ok(Ok(())) => {
                    let until = self.uptime_ms(PROBE_HOLDS);
                    self.inner.ready_until.store(until, Ordering::Relaxed);
                }
                Ok(Err(error)) => tracing::warn!(%error, "the database does not answer"),
                Err(error) => tracing::warn!(%error, "the question to the database ended"),
            }
        }
    }
}

#[cfg(test)]
#[path = "call.test.rs"]
mod tests;
