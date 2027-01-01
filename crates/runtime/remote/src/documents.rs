//! Documents in flight: a document fetch (a chain document, a publication root) is shared by
//! every reader of it, and documents in flight hold at most 2 GiB of budget, counted in KiB.
//!
//! 1. The first reader enters the document in the table and starts its fetch, taking the most a
//!    document of its kind can be (4 MiB for a root, 16 MiB for any other). A reader of a
//!    document already in flight takes nothing and waits for the one fetch, until its own
//!    deadline.
//! 2. A fetch that finds no room waits for budget in order; it is not refused. A reader whose
//!    deadline passes leaves; the fetch is aborted only when its last reader leaves.
//! 3. Once the document arrives it gives back all but its own length, and keeps that until its
//!    last reader (and its store write) release it.
//! 4. At most 512 roots or 128 other documents are fetched at once.
//! 5. A fetch leaves the table before it answers, and with its last reader under the table's
//!    lock: a reader joins a fetch that is still to end, or starts its own. It never takes the
//!    failure of a fetch that ended before it came.
//! 6. A fetch goes on until the latest deadline of its readers ([`Until`]), which each that joins
//!    may move. A reader that joined one which failed for a reason that may pass, and has time
//!    left, reads once more: it joins the next or starts it.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use parking_lot::Mutex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::AbortHandle;
use tokio::time::Instant;

use crate::error::{RemoteError, Result};
use crate::metrics::METRICS;

/// Bytes of budget documents in flight hold, in KiB.
pub const DOCUMENT_BUDGET_KIB: usize = 2 << 20;
/// The most a root can be.
pub const ROOT_BYTES: u64 = 4 << 20;
/// The most any other document can be.
pub const DOCUMENT_BYTES: u64 = 16 << 20;
/// Roots fetched at once.
pub const ROOTS_AT_ONCE: usize = 512;
/// Other documents fetched at once.
pub const DOCUMENTS_AT_ONCE: usize = 128;

/// A document's kind, which bounds its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DocumentKind {
    Root,
    Other,
}

impl DocumentKind {
    /// The most a document of this kind can be.
    pub fn max_bytes(self) -> u64 {
        match self {
            DocumentKind::Root => ROOT_BYTES,
            DocumentKind::Other => DOCUMENT_BYTES,
        }
    }
}

/// A document a reader holds: its bytes and its share of the budget, given back when the last
/// holder drops it.
#[derive(Clone, Debug)]
pub struct HeldDocument {
    bytes: Bytes,
    _budget: Arc<OwnedSemaphorePermit>,
}

impl HeldDocument {
    /// The document's bytes.
    pub fn bytes(&self) -> &Bytes {
        &self.bytes
    }
}

type Outcome = Option<std::result::Result<HeldDocument, (String, bool)>>;

/// Until when a fetch may go on: the latest deadline of its readers, `None` where one of them has
/// none.
#[derive(Clone, Debug)]
pub struct Until(Arc<Mutex<Option<Instant>>>);

impl Until {
    /// Until `deadline`.
    pub fn new(deadline: Option<Instant>) -> Self {
        Until(Arc::new(Mutex::new(deadline)))
    }

    /// The deadline now; a later reader may move it.
    pub fn get(&self) -> Option<Instant> {
        *self.0.lock()
    }

    /// Whether `wait` from now is still before it.
    pub fn has(&self, wait: std::time::Duration) -> bool {
        self.get().is_none_or(|end| Instant::now() + wait < end)
    }

    fn join(&self, deadline: Option<Instant>) {
        let mut until = self.0.lock();
        *until = until.zip(deadline).map(|(own, other)| own.max(other));
    }
}

struct Flight {
    outcome: watch::Receiver<Outcome>,
    until: Until,
    readers: AtomicUsize,
    abort: Mutex<Option<AbortHandle>>,
}

struct Inner {
    budget: Arc<Semaphore>,
    roots: Arc<Semaphore>,
    others: Arc<Semaphore>,
    flights: Mutex<HashMap<String, Arc<Flight>>>,
}

/// The table of documents in flight.
#[derive(Clone)]
pub struct DocumentFetches {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for DocumentFetches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentFetches")
            .field("in_flight", &self.inner.flights.lock().len())
            .field("budget_kib_free", &self.inner.budget.available_permits())
            .finish()
    }
}

impl Default for DocumentFetches {
    fn default() -> Self {
        DocumentFetches::new(DOCUMENT_BUDGET_KIB)
    }
}

fn kib(bytes: u64) -> usize {
    usize::try_from(bytes.div_ceil(1024)).unwrap_or(usize::MAX)
}

struct Leave<'a> {
    fetches: &'a DocumentFetches,
    key: &'a str,
    flight: Arc<Flight>,
}

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        // A fetch that ended has left the table, and another reader keeps one that runs.
        let ended = self.flight.outcome.borrow().is_some();
        let stays = |readers: usize| (ended || readers > 1).then(|| readers - 1);
        if self
            .flight
            .readers
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, stays)
            .is_ok()
        {
            return;
        }
        // The last one leaves under the table's lock, so none joins the fetch it aborts.
        let mut flights = self.fetches.inner.flights.lock();
        if self.flight.readers.fetch_sub(1, Ordering::AcqRel) == 1
            && self.flight.outcome.borrow().is_none()
        {
            if flights
                .get(self.key)
                .is_some_and(|f| Arc::ptr_eq(f, &self.flight))
            {
                flights.remove(self.key);
            }
            drop(flights);
            if let Some(abort) = self.flight.abort.lock().take() {
                abort.abort();
            }
        }
    }
}

/// Takes a fetch out of the table as its task ends, however it ends: one that panicked is joined
/// by nobody.
struct Leaves {
    inner: Arc<Inner>,
    key: String,
    flight: Arc<Flight>,
}

impl Drop for Leaves {
    fn drop(&mut self) {
        let mut flights = self.inner.flights.lock();
        if flights
            .get(&self.key)
            .is_some_and(|flight| Arc::ptr_eq(flight, &self.flight))
        {
            flights.remove(&self.key);
        }
    }
}

impl DocumentFetches {
    /// A table whose documents hold at most `budget_kib` KiB in flight.
    pub fn new(budget_kib: usize) -> Self {
        DocumentFetches {
            inner: Arc::new(Inner {
                budget: Arc::new(Semaphore::new(budget_kib)),
                roots: Arc::new(Semaphore::new(ROOTS_AT_ONCE)),
                others: Arc::new(Semaphore::new(DOCUMENTS_AT_ONCE)),
                flights: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Budget free now, in KiB.
    pub fn free_kib(&self) -> usize {
        self.inner.budget.available_permits()
    }

    /// Documents in flight now.
    pub fn in_flight(&self) -> usize {
        self.inner.flights.lock().len()
    }

    /// Reads the document `key` of `kind`, joining the fetch in flight or starting one with
    /// `fetch`, which is told until when it may go on; gives up at `deadline`.
    pub async fn read<F, Fut>(
        &self,
        key: &str,
        kind: DocumentKind,
        deadline: Option<Instant>,
        fetch: F,
    ) -> Result<HeldDocument>
    where
        F: FnOnce(Until) -> Fut,
        Fut: Future<Output = Result<Bytes>> + Send + 'static,
    {
        let mut fetch = Some(fetch);
        let mut joined_before = false;
        loop {
            let (outcome, joined) = self.read_once(key, kind, deadline, &mut fetch).await;
            let (reason, retryable) = match outcome {
                Ok(document) => return Ok(document),
                Err(failure) => failure,
            };
            let has_time = deadline.is_none_or(|end| Instant::now() < end);
            if joined && !joined_before && retryable && has_time {
                joined_before = true;
                continue;
            }
            return Err(RemoteError::refused(reason, retryable));
        }
    }

    /// One read: the outcome of the fetch in flight, joined (`true`), or of the one that `fetch`
    /// starts.
    async fn read_once<F, Fut>(
        &self,
        key: &str,
        kind: DocumentKind,
        deadline: Option<Instant>,
        fetch: &mut Option<F>,
    ) -> (std::result::Result<HeldDocument, (String, bool)>, bool)
    where
        F: FnOnce(Until) -> Fut,
        Fut: Future<Output = Result<Bytes>> + Send + 'static,
    {
        let (flight, joined) = {
            let mut flights = self.inner.flights.lock();
            match (flights.get(key), fetch.take()) {
                (Some(flight), unused) => {
                    *fetch = unused;
                    flight.readers.fetch_add(1, Ordering::AcqRel);
                    flight.until.join(deadline);
                    (Arc::clone(flight), true)
                }
                (None, Some(fetch)) => {
                    let until = Until::new(deadline);
                    let flight = self.start(key, kind, until.clone(), fetch(until));
                    flights.insert(key.to_string(), Arc::clone(&flight));
                    (flight, false)
                }
                (None, None) => return (Err(("the document was read once".into(), true)), false),
            }
        };
        match joined {
            true => METRICS.documents_joined_total.inc(),
            false => METRICS.documents_fetched_total.inc(),
        }
        let leave = Leave {
            fetches: self,
            key,
            flight: Arc::clone(&flight),
        };
        let mut outcome = flight.outcome.clone();
        let waited = async {
            loop {
                if let Some(outcome) = outcome.borrow_and_update().clone() {
                    return outcome;
                }
                if outcome.changed().await.is_err() {
                    return Err(("the document's fetch ended without an answer".into(), true));
                }
            }
        };
        let result = match deadline {
            Some(deadline) => match tokio::time::timeout_at(deadline, waited).await {
                Ok(outcome) => outcome,
                Err(_) => Err((format!("the deadline passed before {key} arrived"), true)),
            },
            None => waited.await,
        };
        drop(leave);
        (result, joined)
    }

    /// Starts `fetch`; the caller holds the table's lock and enters the flight.
    fn start<Fut>(&self, key: &str, kind: DocumentKind, until: Until, fetch: Fut) -> Arc<Flight>
    where
        Fut: Future<Output = Result<Bytes>> + Send + 'static,
    {
        let (sender, receiver) = watch::channel(None);
        let flight = Arc::new(Flight {
            outcome: receiver,
            until,
            readers: AtomicUsize::new(1),
            abort: Mutex::new(None),
        });
        let inner = Arc::clone(&self.inner);
        let key = key.to_string();
        let leaves = Leaves {
            inner: Arc::clone(&inner),
            key: key.clone(),
            flight: Arc::clone(&flight),
        };
        let task = tokio::spawn(async move {
            let places = match kind {
                DocumentKind::Root => Arc::clone(&inner.roots),
                DocumentKind::Other => Arc::clone(&inner.others),
            };
            let outcome = async {
                let place = places
                    .acquire_owned()
                    .await
                    .map_err(|_| ("the document table closed".to_string(), true))?;
                let needed = u32::try_from(kib(kind.max_bytes())).unwrap_or(u32::MAX);
                if inner.budget.available_permits() < needed as usize {
                    METRICS.documents_waited_total.inc();
                }
                let mut budget = Arc::clone(&inner.budget)
                    .acquire_many_owned(needed)
                    .await
                    .map_err(|_| ("the document table closed".to_string(), true))?;
                let bytes = fetch.await.map_err(|e| e.refusal())?;
                drop(place);
                if bytes.len() as u64 > kind.max_bytes() {
                    return Err((
                        format!(
                            "{key} is {} bytes, more than a document of its kind",
                            bytes.len()
                        ),
                        false,
                    ));
                }
                let own = kib(bytes.len() as u64).max(1);
                // The document keeps its own length; the rest goes back now.
                let kept = match budget.split(own) {
                    Some(kept) => kept,
                    None => budget,
                };
                Ok(HeldDocument {
                    bytes,
                    _budget: Arc::new(kept),
                })
            }
            .await;
            drop(leaves);
            // Out of the lock: a woken reader that reads on would wait for it at once.
            sender.send_replace(Some(outcome));
        });
        *flight.abort.lock() = Some(task.abort_handle());
        flight
    }
}

#[cfg(test)]
#[path = "documents.test.rs"]
mod tests;
