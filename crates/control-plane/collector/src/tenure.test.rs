use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentrun_internal_api::models::{
    Condemnation, CondemnationDecisionRequest, CondemnationList, CondemnationPurgeRequest,
    CondemnationRecordRequest, LostArtifactPage, ObjectReachAnswer, ObjectReachQuery,
    OriginCopyPage, OriginMissingAnswer, OriginMissingCopies, ReapLease, ReapLeaseClaim,
};
use agentrun_origin::Tenure;
use parking_lot::Mutex;

use super::*;
use crate::error::CallError;
use crate::store::{AdmittedNode, ControlStore};

fn lease(holder: &str, fence: u64, until: SystemTime) -> ReapLease {
    ReapLease::new(
        "collector:o1".to_owned(),
        holder == "c1",
        holder.to_owned(),
        fence,
        unix_ms(until),
        0,
    )
}

#[test]
fn unix_milliseconds_round_trip() {
    let now = SystemTime::now();
    let back = from_unix_ms(unix_ms(now));
    assert!(now.duration_since(back).unwrap() < Duration::from_millis(1));
    assert_eq!(from_unix_ms(0), UNIX_EPOCH);
    assert_eq!(unix_ms(UNIX_EPOCH - Duration::from_millis(5)), -5);
    assert_eq!(from_unix_ms(-5), UNIX_EPOCH - Duration::from_millis(5));
}

#[test]
fn a_lease_of_ours_with_its_ttl_is_held() {
    let now = SystemTime::now();
    let ttl = Duration::from_secs(60);
    let verdict = judge(&lease("c1", 7, now + ttl), "c1", ttl, now, now);
    assert_eq!(
        verdict,
        Claimed::Held(HeldTenure {
            holder: "c1".to_owned(),
            fence: 7,
            lease_until: from_unix_ms(unix_ms(now + ttl)),
        })
    );
    let within = judge(
        &lease("c1", 7, now + ttl - Duration::from_millis(1500)),
        "c1",
        ttl,
        now,
        now,
    );
    assert!(matches!(within, Claimed::Held(_)));
}

#[test]
fn another_holders_lease_is_not_held() {
    let now = SystemTime::now();
    let ttl = Duration::from_secs(60);
    assert_eq!(
        judge(&lease("c2", 8, now + ttl), "c1", ttl, now, now),
        Claimed::Other {
            holder: "c2".to_owned(),
            fence: 8
        }
    );
}

#[test]
fn a_lease_whose_time_disagrees_with_this_clock_is_refused() {
    let now = SystemTime::now();
    let ttl = Duration::from_secs(60);
    assert!(matches!(
        judge(&lease("c1", 1, now + ttl * 2), "c1", ttl, now, now),
        Claimed::Skewed { remaining: Some(_) }
    ));
    assert!(matches!(
        judge(&lease("c1", 1, now + ttl / 2), "c1", ttl, now, now),
        Claimed::Skewed { .. }
    ));
    assert_eq!(
        judge(
            &lease("c1", 1, now - Duration::from_secs(1)),
            "c1",
            ttl,
            now,
            now
        ),
        Claimed::Skewed { remaining: None }
    );
}

#[test]
fn a_slow_answer_is_not_a_clock_that_differs() {
    let asked = SystemTime::now();
    let ttl = Duration::from_secs(60);
    let secs = Duration::from_secs;
    // The store stamped the lease at once, or just before its answer came 20 s later: either way
    // the lease is held until the TTL after the send.
    for stamped_after in [Duration::ZERO, secs(20)] {
        let answer = lease("c1", 7, asked + stamped_after + ttl);
        let verdict = judge(&answer, "c1", ttl, asked, asked + secs(20));
        let Claimed::Held(held) = verdict else {
            panic!("refused a slow answer: {verdict:?}");
        };
        assert!(
            held.lease_until <= asked + ttl,
            "it never outlasts the store's"
        );
        assert!(held.lease_until > asked + ttl - Duration::from_millis(2));
    }
    // The clocks are still compared, whatever the answer took.
    for until in [asked + ttl + secs(23), asked + ttl - secs(3)] {
        assert!(matches!(
            judge(&lease("c1", 7, until), "c1", ttl, asked, asked + secs(20)),
            Claimed::Skewed { .. }
        ));
    }
    // An answer that took the whole lease holds nothing.
    assert_eq!(
        judge(&lease("c1", 7, asked + ttl), "c1", ttl, asked, asked + ttl),
        Claimed::Skewed { remaining: None }
    );
}

/// A store whose only working call is the claim, answering from a script.
#[derive(Default)]
struct Claims {
    answers: Mutex<Vec<Result<ReapLease, CallError>>>,
    asked: Mutex<Vec<(String, ReapLeaseClaim)>>,
}

impl ControlStore for Claims {
    async fn copies(&self, _: &str, _: i64, _: Option<&str>) -> Result<OriginCopyPage, CallError> {
        Err(CallError::timed_out("unused", Duration::ZERO))
    }

    async fn missing(
        &self,
        _: &str,
        _: OriginMissingCopies,
    ) -> Result<OriginMissingAnswer, CallError> {
        Err(CallError::timed_out("unused", Duration::ZERO))
    }

    async fn lost_artifacts(
        &self,
        _: &str,
        _: Option<&str>,
    ) -> Result<LostArtifactPage, CallError> {
        Err(CallError::timed_out("unused", Duration::ZERO))
    }

    async fn claim_tenure(
        &self,
        name: &str,
        claim: ReapLeaseClaim,
    ) -> Result<ReapLease, CallError> {
        self.asked.lock().push((name.to_owned(), claim));
        let mut answers = self.answers.lock();
        if answers.is_empty() {
            return Err(CallError::timed_out("a tenure claim", Duration::ZERO));
        }
        answers.remove(0)
    }

    async fn condemnations(&self, _: &str) -> Result<CondemnationList, CallError> {
        Err(CallError::timed_out("unused", Duration::ZERO))
    }

    async fn reached(&self, _: &str, _: ObjectReachQuery) -> Result<ObjectReachAnswer, CallError> {
        Err(CallError::timed_out("unused", Duration::ZERO))
    }

    async fn record(
        &self,
        _: &str,
        _: CondemnationRecordRequest,
    ) -> Result<Condemnation, CallError> {
        Err(CallError::timed_out("unused", Duration::ZERO))
    }

    async fn decide(
        &self,
        _: &str,
        _: u64,
        _: CondemnationDecisionRequest,
    ) -> Result<Condemnation, CallError> {
        Err(CallError::timed_out("unused", Duration::ZERO))
    }

    async fn purge(
        &self,
        _: &str,
        _: u64,
        _: CondemnationPurgeRequest,
    ) -> Result<Condemnation, CallError> {
        Err(CallError::timed_out("unused", Duration::ZERO))
    }

    async fn admitted_nodes(&self) -> Result<Vec<AdmittedNode>, CallError> {
        Ok(Vec::new())
    }
}

#[tokio::test]
async fn the_fenced_delete_reads_the_tenure_by_a_renewal() {
    let now = SystemTime::now();
    let store = Arc::new(Claims::default());
    store
        .answers
        .lock()
        .push(Ok(lease("c2", 9, now + Duration::from_secs(60))));
    let tenure = StoreTenure::new(
        Arc::clone(&store),
        "collector:o1".to_owned(),
        "c1".to_owned(),
        Duration::from_secs(60),
    );
    let state = tenure.read().await.unwrap();
    assert_eq!(state.holder, "c2");
    assert_eq!(state.fence, 9);
    {
        let asked = store.asked.lock();
        assert_eq!(asked[0].0, "collector:o1");
        assert_eq!(asked[0].1.holder, "c1");
        assert_eq!(asked[0].1.lease_ttl_secs, 60);
    }
    assert!(tenure.read().await.is_err(), "a failed read is an error");
}

fn held(fence: u64, until: SystemTime) -> HeldTenure {
    HeldTenure {
        holder: "c1".to_owned(),
        fence,
        lease_until: until,
    }
}

#[tokio::test]
async fn the_keeper_renews_and_notices_another_holder() {
    let ttl = Duration::from_secs(3);
    let now = SystemTime::now();
    let store = Arc::new(Claims::default());
    {
        let mut answers = store.answers.lock();
        answers.push(Ok(lease("c1", 4, now + ttl + Duration::from_secs(1))));
        answers.push(Ok(lease("c2", 5, now + ttl * 2)));
    }
    let keeper = TenureKeeper::start(
        Arc::clone(&store),
        "collector:o1".to_owned(),
        held(4, now + ttl),
        ttl,
        Arc::new(SystemClock),
    );
    assert_eq!(keeper.lost(), None);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while keeper.lost().is_none() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        keeper.lost(),
        Some(Lost {
            holder: "c2".to_owned(),
            fence: 5
        })
    );
    assert!(store.asked.lock().len() >= 2, "renewed before it lost");
}

#[tokio::test]
async fn a_lease_that_runs_out_unrenewed_is_lost() {
    let store = Arc::new(Claims::default());
    let keeper = TenureKeeper::start(
        store,
        "collector:o1".to_owned(),
        held(1, SystemTime::now() - Duration::from_millis(1)),
        Duration::from_secs(60),
        Arc::new(SystemClock),
    );
    assert!(keeper.lost().is_some());
}

#[tokio::test]
async fn a_new_fence_for_the_same_holder_is_a_lost_tenure() {
    let ttl = Duration::from_secs(3);
    let now = SystemTime::now();
    let store = Arc::new(Claims::default());
    store
        .answers
        .lock()
        .push(Ok(lease("c1", 2, now + ttl + Duration::from_secs(1))));
    let keeper = TenureKeeper::start(
        Arc::clone(&store),
        "collector:o1".to_owned(),
        held(1, now + ttl),
        ttl,
        Arc::new(SystemClock),
    );
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while keeper.lost().is_none() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(keeper.lost().map(|l| l.fence), Some(2));
}
