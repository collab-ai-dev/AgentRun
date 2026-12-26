//! Every order of the steps that charge, count and lose a tenant's quota, over the production
//! counter.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_cp_derived::quota::Acquire;
use agentrun_cp_derived::{DerivedConfig, MemoryBackend, QuotaCounter};
use agentrun_cp_sim::exec::poll_once;
use agentrun_cp_sim::schedules::every_order;

const TENANT: &str = "tenant01";
const LIMIT: u64 = 2;
/// How long a count is believed.
const TRUSTED_MS: i64 = 60_000;

/// Two creates, a reconcile and the loss of the derived state, over one tenant of two sandboxes.
struct Cell {
    backend: Arc<MemoryBackend>,
    counter: QuotaCounter<MemoryBackend>,
    /// The creates that were let through and have no sandbox yet.
    admitted: [bool; 3],
    live: u64,
    /// What the reconcile read of the rosters, before it writes.
    read: u64,
    /// How often a count was written that holds less than was charged: the loss, and a reconcile
    /// that read before a create it did not see was charged.
    forgot: u64,
}

impl Cell {
    fn new() -> Self {
        let backend = Arc::new(MemoryBackend::new(1_000));
        let config = DerivedConfig::api_server("orders");
        let counter = QuotaCounter::new(Arc::clone(&backend), config).unwrap();
        Cell {
            backend,
            counter,
            admitted: [false; 3],
            live: 0,
            read: 0,
            forgot: 0,
        }
    }

    fn used(&self) -> u64 {
        let counter = self.backend.quota(&self.counter.key(TENANT));
        counter.map_or(0, |counter| counter.used)
    }

    fn acquire(&mut self, create: usize) {
        let answer = poll_once(self.counter.acquire(TENANT, LIMIT, 0, 1, 0));
        let answer = answer.unwrap().unwrap();
        self.admitted[create] = matches!(answer, Acquire::Granted { .. });
    }

    /// The sandbox of a create that was let through runs.
    fn start(&mut self, create: usize) {
        if std::mem::take(&mut self.admitted[create]) {
            self.live += 1;
        }
    }

    fn count(&mut self) {
        self.read = self.live;
    }

    fn write(&mut self) {
        self.forgot += self.used().saturating_sub(self.read);
        let counts = BTreeMap::from([(TENANT.to_owned(), self.read)]);
        let written = poll_once(self.counter.reconcile(&counts, 1, i64::MAX, TRUSTED_MS));
        assert!(written.unwrap().unwrap());
    }

    fn lose(&mut self) {
        self.forgot += self.used();
        self.backend.flush();
    }
}

/// After any order of two creates, a reconcile in two steps and one loss of all counters, the
/// tenant never runs more than its limit and what the counter forgot; and once the creates end, one
/// more reconcile leaves the counter at exactly the sandboxes that run.
#[test]
fn a_quota_that_lost_its_counters_holds_and_converges_in_every_order() {
    let mut past_the_limit = 0;
    let mut full = 0;
    let walked = every_order(&[2, 2, 2, 1], 1_000, |order| {
        let mut cell = Cell::new();
        let mut steps = [0; 4];
        for actor in order {
            let step = steps[*actor];
            steps[*actor] += 1;
            match (actor, step) {
                (0 | 1, 0) => cell.acquire(*actor),
                (0 | 1, _) => cell.start(*actor),
                (2, 0) => cell.count(),
                (2, _) => cell.write(),
                _ => cell.lose(),
            }
            assert!(cell.live <= LIMIT + cell.forgot, "{order:?}");
        }
        // A third create, as the counter stands: it may pass only for a charge that was forgotten.
        cell.acquire(2);
        full += usize::from(!cell.admitted[2]);
        cell.start(2);
        past_the_limit += usize::from(cell.live > LIMIT);
        assert!(cell.live <= LIMIT + cell.forgot, "{order:?}");
        cell.count();
        cell.write();
        assert_eq!(cell.used(), cell.live, "{order:?}");
        // Whatever happened before: a tenant that holds its limit is refused.
        cell.acquire(2);
        assert_eq!(cell.admitted[2], cell.live < LIMIT, "{order:?}");
    });
    assert_eq!(walked, Some(630));
    // Both ends are reached: a third sandbox after a loss, and a refusal where nothing was lost.
    assert!(past_the_limit > 0 && full > 0, "{past_the_limit}, {full}");
}
