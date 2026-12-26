use super::*;
use crate::testkit::{FakeStore, ManualClock};

fn tenure(clock: &std::sync::Arc<ManualClock>, holder: &str) -> Tenure {
    Tenure::new(
        "default".to_owned(),
        holder.to_owned(),
        Duration::from_secs(15),
        clock.clone(),
    )
}

#[tokio::test]
async fn a_first_claim_acquires_fence_one_and_renewals_keep_it() {
    let clock = ManualClock::new();
    let store = FakeStore::new(clock.clone());
    let t = tenure(&clock, "a");
    assert_eq!(t.claim(&store).await, Claim::Acquired { fence: 1 });
    clock.advance(5_000);
    assert_eq!(t.claim(&store).await, Claim::Renewed);
    assert!(t.holds_fence(1));
    assert!(t.remaining().is_some_and(|r| r <= Duration::from_secs(15)));
}

#[tokio::test]
async fn another_holder_s_lease_gives_nothing() {
    let clock = ManualClock::new();
    let store = FakeStore::new(clock.clone());
    let a = tenure(&clock, "a");
    let b = tenure(&clock, "b");
    a.claim(&store).await;
    assert_eq!(b.claim(&store).await, Claim::Elsewhere);
    assert!(!b.holds());
}

#[tokio::test]
async fn a_takeover_after_expiry_raises_the_fence() {
    let clock = ManualClock::new();
    let store = FakeStore::new(clock.clone());
    let a = tenure(&clock, "a");
    let b = tenure(&clock, "b");
    a.claim(&store).await;
    clock.advance(16_000);
    assert!(!a.holds(), "the lease ran out by the monotonic clock");
    assert_eq!(b.claim(&store).await, Claim::Acquired { fence: 2 });
    // The old holder that wakes is told another holds it.
    assert_eq!(a.claim(&store).await, Claim::Elsewhere);
}

#[tokio::test]
async fn an_unanswered_claim_keeps_the_tenure_until_its_lease_runs_out() {
    let clock = ManualClock::new();
    let store = FakeStore::new(clock.clone());
    let t = tenure(&clock, "a");
    t.claim(&store).await;
    store.state.lock().claims_fail = true;
    clock.advance(10_000);
    assert_eq!(t.claim(&store).await, Claim::Unanswered);
    assert!(t.holds());
    clock.advance(5_001);
    assert!(!t.holds());
}

#[tokio::test]
async fn a_lease_off_its_ttl_by_more_than_two_seconds_is_refused() {
    let clock = ManualClock::new();
    let store = FakeStore::new(clock.clone());
    store.state.lock().skew_ms = 2_500;
    let t = tenure(&clock, "a");
    assert_eq!(t.claim(&store).await, Claim::Refused);
    assert!(!t.holds());
    store.state.lock().skew_ms = -1_500;
    store.state.lock().tenure = None;
    assert_eq!(t.claim(&store).await, Claim::Acquired { fence: 1 });
}

#[tokio::test]
async fn a_slow_answer_is_not_a_clock_that_differs() {
    let clock = ManualClock::new();
    let store = FakeStore::new(clock.clone());
    let t = tenure(&clock, "a");
    assert_eq!(t.claim(&store).await, Claim::Acquired { fence: 1 });
    for answer_ms in [2_500, 6_000, 9_500] {
        clock.advance(5_000);
        store.state.lock().claim_answer_ms = answer_ms;
        assert_eq!(t.claim(&store).await, Claim::Renewed, "{answer_ms} ms");
        // The lease counts from the claim's send, which the store's stamp follows.
        assert_eq!(
            t.remaining(),
            Some(Duration::from_millis((15_000 - answer_ms).unsigned_abs())),
            "{answer_ms} ms"
        );
    }
    // The clocks are still compared, whatever the answer took.
    store.state.lock().skew_ms = -2_500;
    store.state.lock().tenure = None;
    assert_eq!(t.claim(&store).await, Claim::Refused);
    store.state.lock().skew_ms = 12_000;
    store.state.lock().tenure = None;
    assert_eq!(t.claim(&store).await, Claim::Refused);
    assert!(!t.holds());
}

#[tokio::test]
async fn an_answer_after_its_own_lease_holds_nothing() {
    let clock = ManualClock::new();
    let store = FakeStore::new(clock.clone());
    store.state.lock().claim_answer_ms = 15_000;
    let t = tenure(&clock, "a");
    assert_eq!(t.claim(&store).await, Claim::Unanswered);
    assert!(!t.holds());
}

#[tokio::test]
async fn a_wall_clock_jump_does_not_extend_the_lease() {
    let clock = ManualClock::new();
    let store = FakeStore::new(clock.clone());
    let t = tenure(&clock, "a");
    t.claim(&store).await;
    clock.jump_wall(-60_000);
    clock.advance(15_001);
    assert!(!t.holds());
}

#[tokio::test(start_paused = true)]
async fn work_under_a_tenure_ends_with_it() {
    let rig = crate::testkit::Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let tenure = &rig.ctx.tenure;
    assert_eq!(tenure.while_held(held.fence, async { 7 }).await, Some(7));
    assert_eq!(tenure.while_held(held.fence + 1, async { 7 }).await, None);
    let forever = std::future::pending::<()>();
    let lose = async {
        tokio::time::sleep(Duration::from_secs(3)).await;
        // A renewal changes nothing.
        rig.hold().await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        tenure.drop_held();
    };
    let start = tokio::time::Instant::now();
    let (ended, ()) = tokio::join!(tenure.while_held(held.fence, forever), lose);
    assert_eq!((ended, start.elapsed()), (None, Duration::from_secs(6)));
}

/// Work whose calls carry no fence ends before the lease does, and a renewal moves that end.
#[tokio::test(start_paused = true)]
async fn work_that_must_be_sure_ends_before_the_lease() {
    let rig = crate::testkit::Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let tenure = &rig.ctx.tenure;
    let margin = Duration::from_secs(2);
    let done = tenure.while_sure(held.fence, margin, async { 7 }).await;
    assert_eq!(done, Some(7));
    let forever = std::future::pending::<()>();
    let renew = async {
        tokio::time::sleep(Duration::from_secs(10)).await;
        rig.hold().await;
    };
    let start = tokio::time::Instant::now();
    let work = tenure.while_sure(held.fence, margin, forever);
    let (ended, ()) = tokio::join!(work, renew);
    assert_eq!((ended, start.elapsed()), (None, Duration::from_secs(23)));
    // Nothing starts in the last seconds.
    let none = tenure.while_sure(held.fence, margin, async { 7 }).await;
    assert_eq!(none, None);
}
