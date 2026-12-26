use std::sync::Arc;

use agentrun_cp_derived::{DerivedConfig, MemoryBackend, NoBackend};
use agentrun_cp_e2b::{RateGroup, RateVerdict};
use agentrun_identity::TenantId;

use super::*;
use crate::clock::ManualClock;
use crate::config::{RateBudget, RateLimits};
use crate::derived::AnyBackend;

/// Replicas over one shared store, each told that it is alone.
struct Cell {
    store: MemoryBackend,
    clock: ManualClock,
    replicas: Vec<One>,
}

struct One {
    name: String,
    count: Arc<ReplicaCount>,
    derived: Arc<Derived>,
    rate: Arc<TenantRate>,
}

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

fn derived(backend: AnyBackend) -> Arc<Derived> {
    let config = DerivedConfig::api_server("t");
    Arc::new(Derived::new(Arc::new(backend), config).unwrap())
}

impl Cell {
    fn new(replicas: usize) -> Self {
        let mut cell = Cell {
            store: MemoryBackend::new(0),
            clock: ManualClock::new(1_000),
            replicas: Vec::new(),
        };
        cell.scale(replicas);
        cell
    }

    fn scale(&mut self, to: usize) {
        self.replicas.truncate(to);
        while self.replicas.len() < to {
            let rate = Arc::new(TenantRate::new(Arc::new(self.clock.clone())));
            let read = RateBudget {
                rate: 100,
                burst: Some(20),
                period_secs: 1,
            };
            let limits = RateLimits {
                read: Some(read),
                ..RateLimits::default()
            };
            rate.install(1, [(tenant(), limits)]);
            self.replicas.push(One {
                name: format!("api-{}", self.replicas.len()),
                count: Arc::new(ReplicaCount::new(1)),
                derived: derived(AnyBackend::Memory(self.store.clone())),
                rate,
            });
        }
    }

    async fn beat(&self) {
        self.store.advance(BEAT.as_millis() as i64);
        for one in &self.replicas {
            one.count.beat(&one.name, &one.derived, &one.rate).await;
        }
    }

    /// Beats until every replica has read the same count twice: the first to beat reads those
    /// before it alone.
    async fn settle(&self) {
        for _ in 0..3 {
            self.beat().await;
        }
    }

    fn counts(&self) -> Vec<u32> {
        self.replicas.iter().map(|one| one.count.now()).collect()
    }

    /// The requests of ten seconds that all replicas together admit of one tenant that sends a
    /// thousand a second, each to the next replica.
    fn admitted(&self) -> usize {
        (0..10_000)
            .filter(|n| {
                self.clock.advance_ms(1);
                let one = &self.replicas[n % self.replicas.len()];
                one.rate.check(tenant(), RateGroup::Read).verdict == RateVerdict::Admitted
            })
            .count()
    }
}

#[tokio::test]
async fn a_tenant_s_rate_over_all_replicas_is_its_budget() {
    for replicas in [1, 2, 4] {
        let cell = Cell::new(replicas);
        cell.settle().await;
        let admitted = cell.admitted();
        assert!(
            (900..=1_120).contains(&admitted),
            "{admitted} of 1000 with {replicas} replicas"
        );
    }
}

#[tokio::test]
async fn replicas_that_come_and_go_are_counted() {
    let mut cell = Cell::new(2);
    cell.settle().await;
    assert_eq!(cell.counts(), [2, 2]);
    cell.scale(4);
    // The first read of a new count changes nothing.
    cell.beat().await;
    assert_eq!(cell.counts(), [2, 2, 1, 1]);
    cell.beat().await;
    cell.beat().await;
    assert_eq!(cell.counts(), [4, 4, 4, 4]);
    // Two that are killed say nothing more, and count until their last beat is old.
    cell.scale(2);
    cell.beat().await;
    assert_eq!(cell.counts(), [4, 4]);
    for _ in 0..5 {
        cell.beat().await;
    }
    assert_eq!(cell.counts(), [2, 2]);
}

#[tokio::test]
async fn one_read_that_disagrees_changes_nothing() {
    let cell = Cell::new(3);
    cell.settle().await;
    assert_eq!(cell.counts(), [3, 3, 3]);
    // The store starts again without its data: the first to beat counts itself alone.
    cell.store.flush();
    cell.beat().await;
    cell.beat().await;
    cell.beat().await;
    assert_eq!(cell.counts(), [3, 3, 3]);
}

#[tokio::test]
async fn without_the_store_the_last_count_stays_and_before_one_the_configured_number() {
    let cell = Cell::new(2);
    let one = &cell.replicas[0];
    one.count.configure(6);
    cell.store.fail_next(1);
    one.count.beat(&one.name, &one.derived, &one.rate).await;
    assert_eq!(one.count.now(), 6);
    cell.settle().await;
    assert_eq!(one.count.now(), 2);
    cell.store.fail_next(1);
    one.count.beat(&one.name, &one.derived, &one.rate).await;
    // A reload states another number, and the count stands.
    one.count.configure(8);
    assert_eq!(one.count.now(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_replica_that_stops_is_not_counted_from_then_on() {
    let cell = Cell::new(2);
    cell.settle().await;
    let [stays, leaves] = &cell.replicas[..] else {
        panic!("two replicas");
    };
    let stopping = CancellationToken::new();
    let follow = leaves
        .count
        .follow(&leaves.name, &leaves.derived, &leaves.rate, &stopping);
    let mut follow = std::pin::pin!(follow);
    assert!(tokio::time::timeout(BEAT, &mut follow).await.is_err());
    stopping.cancel();
    assert!(tokio::time::timeout(BEAT, &mut follow).await.is_err());
    for _ in 0..2 {
        stays
            .count
            .beat(&stays.name, &stays.derived, &stays.rate)
            .await;
    }
    assert_eq!(stays.count.now(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_replica_without_a_shared_store_counts_nobody() {
    let count = ReplicaCount::new(3);
    let rate = TenantRate::new(Arc::new(ManualClock::new(1_000)));
    let alone = derived(AnyBackend::Alone(NoBackend));
    let stopping = CancellationToken::new();
    let follow = count.follow("api-0", &alone, &rate, &stopping);
    assert!(tokio::time::timeout(BEAT * 4, follow).await.is_err());
    assert_eq!(count.now(), 3);
}
