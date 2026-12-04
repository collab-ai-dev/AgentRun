//! Coalescing: the spans in flight, none overlapping. A fault on a page a span in flight covers
//! waits for that span; any other fault owns a span of its own, cut at the next span in flight.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::Semaphore;

/// The spans in flight, by first page.
#[derive(Debug, Default)]
pub struct InFlight {
    spans: Mutex<BTreeMap<u64, (u64, Arc<Semaphore>)>>,
}

/// A fault's claim.
#[derive(Debug)]
pub enum Claim {
    /// The fault owns this span: fetch and install it; the guard's drop releases it.
    Owner(SpanGuard),
    /// A span in flight covers the page: wait for its release, then wake the page.
    Wait(Released),
}

impl InFlight {
    /// No span in flight.
    pub fn new() -> Arc<Self> {
        Arc::new(InFlight::default())
    }

    /// Claims `span` (which starts at the faulting page).
    pub fn claim(self: &Arc<Self>, span: Range<u64>) -> Claim {
        let mut spans = self.spans.lock();
        if let Some((_, (end, released))) = spans.range(..=span.start).next_back()
            && *end > span.start
        {
            return Claim::Wait(Released(Arc::clone(released)));
        }
        let end = spans
            .range(span.start + 1..)
            .next()
            .map_or(span.end, |(&next, _)| span.end.min(next))
            .max(span.start + 1);
        // A semaphore of no permits, closed on release: a closed semaphore fails every
        // acquire, including one that starts later, so no waiter misses the release.
        let released = Arc::new(Semaphore::new(0));
        spans.insert(span.start, (end, Arc::clone(&released)));
        Claim::Owner(SpanGuard {
            inflight: Arc::clone(self),
            span: span.start..end,
            released,
        })
    }

    /// The spans in flight.
    pub fn len(&self) -> usize {
        self.spans.lock().len()
    }

    /// Whether no span is in flight.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// An owned span in flight.
#[derive(Debug)]
pub struct SpanGuard {
    inflight: Arc<InFlight>,
    span: Range<u64>,
    released: Arc<Semaphore>,
}

impl SpanGuard {
    /// The pages the owner installs.
    pub fn span(&self) -> Range<u64> {
        self.span.clone()
    }
}

impl Drop for SpanGuard {
    fn drop(&mut self) {
        // However the fault ended: the span leaves the map, then its waiters are released.
        self.inflight.spans.lock().remove(&self.span.start);
        self.released.close();
    }
}

/// The release of a span in flight.
#[derive(Clone, Debug)]
pub struct Released(Arc<Semaphore>);

impl Released {
    /// Waits until the span is released.
    pub async fn wait(&self) {
        let _ = self.0.acquire().await;
    }

    /// Whether the span has been released.
    pub fn is_released(&self) -> bool {
        self.0.is_closed()
    }
}

#[cfg(test)]
#[path = "inflight.test.rs"]
mod tests;
