use agentrun_internal_api::models::{InternalOperationView, OperationKind};

use super::*;
use crate::config::Settings;
use crate::testkit::{ManualClock, Rig, T0, operation};

const TTL: Duration = Duration::from_secs(15);

async fn acquire(rig: &Rig, view: &InternalOperationView, holder: &str) -> Acquired {
    let clock = Arc::clone(&rig.ctx.clock);
    let lease = Lease::acquire(&rig.store, clock, view.operation_id, holder, TTL);
    lease.await.unwrap()
}

async fn hold(rig: &Rig, view: &InternalOperationView, holder: &str) -> Lease {
    match acquire(rig, view, holder).await {
        Acquired::Held(lease) => lease,
        Acquired::Elsewhere(left) => panic!("held elsewhere for {left:?}"),
    }
}

fn build(rig: &Rig) -> InternalOperationView {
    let view = operation(OperationKind::ToolkitBuild, 1);
    rig.store.add_operation(view.clone());
    view
}

#[tokio::test]
async fn a_worker_whose_clock_is_a_minute_off_holds_its_lease_in_full() {
    for skew in [-60_000, 60_000] {
        let rig = Rig::new();
        let view = build(&rig);
        // The store's clock differs from the worker's.
        rig.store.state.lock().skew_ms = skew;
        let lease = hold(&rig, &view, "a").await;
        assert!(lease.valid());
        rig.clock.advance(14_999);
        assert!(lease.valid(), "it has its whole TTL");
        rig.clock.advance(1);
        assert!(!lease.valid());
        assert!(lease.writable(), "nobody else was seen: the store decides");
    }
}

#[tokio::test(start_paused = true)]
async fn a_renewal_without_an_answer_stops_new_sends_until_one_is_answered() {
    let rig = Rig::live(Settings::default());
    let view = build(&rig);
    let lease = hold(&rig, &view, "a").await;
    rig.store.state.lock().unavailable.insert("lease_operation");
    tokio::time::sleep(Duration::from_millis(5_100)).await;
    assert!(!lease.valid(), "nothing new is sent");
    assert!(lease.check().is_err());
    assert!(lease.writable(), "what was sent is still written down");
    rig.store.state.lock().unavailable.clear();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(lease.valid(), "the next renewal was answered");
    // It goes on: far past the first TTL the lease still runs.
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert!(lease.valid());
    assert_eq!(rig.store.state.lock().leases[&view.operation_id].1, 1);
}

#[tokio::test(start_paused = true)]
async fn a_lease_that_another_worker_took_is_lost_for_good() {
    let rig = Rig::live(Settings::default());
    let view = build(&rig);
    let lease = hold(&rig, &view, "a").await;
    let other = ("b".to_owned(), 2, T0 + 600_000);
    let id = view.operation_id;
    rig.store.state.lock().leases.insert(id, other);
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(!lease.valid());
    assert!(!lease.writable());
    assert!(lease.check_write().is_err());
}

#[tokio::test(start_paused = true)]
async fn an_operation_that_ended_takes_its_lease_along() {
    let rig = Rig::live(Settings::default());
    let view = build(&rig);
    let lease = hold(&rig, &view, "a").await;
    let mut ended = view.clone();
    ended.status = agentrun_internal_api::models::OperationStatus::Failed;
    rig.store.add_operation(ended);
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(!lease.writable());
}

#[tokio::test]
async fn a_lease_held_elsewhere_says_how_long_to_wait() {
    let rig = Rig::new();
    let view = build(&rig);
    let _lease = hold(&rig, &view, "a").await;
    rig.clock.advance(4_000);
    let Acquired::Elsewhere(left) = acquire(&rig, &view, "b").await else {
        panic!("two workers hold one lease");
    };
    assert_eq!(left, Duration::from_secs(11));
    // Whatever the clocks say, the wait is between a second and a TTL.
    let clock = ManualClock::new();
    let mut answer = OperationLease::default();
    for (until, wait) in [(T0 - 60_000, 1), (T0 + 90_000, 15)] {
        answer.lease_until = until;
        assert_eq!(elsewhere(&*clock, &answer, TTL), Duration::from_secs(wait));
    }
}

/// The store counts from when it wrote, which is before its answer is here: the worker counts from
/// when it asked, and not from the answer.
#[tokio::test(start_paused = true)]
async fn a_lease_and_its_renewal_count_from_the_moment_they_were_asked_for() {
    let rig = Rig::live(Settings::default());
    let view = build(&rig);
    let start = tokio::time::Instant::now();
    let at = async |ms| tokio::time::sleep_until(start + Duration::from_millis(ms)).await;
    let takes = |secs: &[u64]| {
        let takes = secs.iter().map(|secs| Duration::from_secs(*secs));
        rig.store.state.lock().lease_answers_take = takes.collect();
    };
    // Asked for at 0 and answered at 4 s. The first renewal is sent at 9 s and hangs.
    takes(&[4, 3_600]);
    let lease = hold(&rig, &view, "a").await;
    assert_eq!(start.elapsed(), Duration::from_secs(4));
    at(14_999).await;
    assert!(lease.valid());
    at(15_000).await;
    assert!(!lease.valid(), "not until 19 s");
    drop(lease);

    // The next one is asked for at 40 s and renewed at 45 s; that answer comes at 49 s, and the
    // renewal after it hangs.
    at(40_000).await;
    takes(&[0, 4, 3_600]);
    let lease = hold(&rig, &view, "a").await;
    at(59_999).await;
    assert!(lease.valid(), "the renewal's own fifteen seconds");
    at(60_000).await;
    assert!(!lease.valid(), "not until 64 s");
}

/// A renewal that was granted may be answered after another worker was seen to hold the operation:
/// it does not give the lease back.
#[tokio::test(start_paused = true)]
async fn a_late_yes_does_not_bring_a_lost_lease_back() {
    let rig = Rig::live(Settings::default());
    let view = build(&rig);
    rig.store.state.lock().lease_answers_take = [Duration::ZERO, Duration::from_secs(3)].into();
    let lease = hold(&rig, &view, "a").await;
    // The renewal of 5 s is under way when a write of the pass is refused.
    tokio::time::sleep(Duration::from_secs(6)).await;
    lease.lose();
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert!(!lease.valid() && !lease.writable());
    assert!(lease.check().is_err() && lease.check_write().is_err());
}
