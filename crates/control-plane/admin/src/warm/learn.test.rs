use super::*;
use crate::testkit::{Rig, refused, unanswered};

fn profile(updated_at: i64) -> StoreWarmProfile {
    StoreWarmProfile {
        tenant_id: "tenant01".to_owned(),
        id: "p1".to_owned(),
        updated_at,
        ..StoreWarmProfile::default()
    }
}

#[test]
fn an_answer_teaches_what_it_says() {
    let of = |code| lesson(&refused(code, 409));
    use InternalErrorCode as Code;
    assert_eq!(lesson(&unanswered()), Lesson::InDoubt);
    assert_eq!(of(Code::CreateOutcomeAmbiguous), Lesson::InDoubt);
    assert_eq!(of(Code::LifecycleConflict), Lesson::Moved);
    let full = Lesson::NoRoom(Reason::QuotaExhausted);
    assert_eq!(of(Code::QuotaExceeded), full);
    let room = Lesson::NoRoom(Reason::CapacityUnavailable);
    assert_eq!(of(Code::CapacityUnavailable), room);
    assert_eq!(of(Code::WarmNotReady), Lesson::Refused(Reason::NotReady));
    assert_eq!(of(Code::Internal), Lesson::Refused(Reason::CreateFailed));
}

#[test]
fn a_gist_leaves_out_what_differs_from_one_attempt_to_the_next() {
    let a = gist("node 10.0.0.7:7070 ended sbx-01a after 30001 ms: guest not ready");
    let b = gist("node 10.0.0.9:7070 ended sbx-77c after 30214 ms: guest not ready");
    assert_eq!(a, b);
    assert_ne!(gist("guest not ready"), gist("no such file"));
}

#[tokio::test]
async fn a_failure_is_written_when_it_changes_and_not_when_it_is_seen_again() {
    let rig = Rig::new();
    let mut failures = Failures::default();
    let written = || rig.store.state.lock().warm_failures.len();
    let p = profile(1);
    for attempt in 0..100 {
        let text = format!("attempt {attempt} failed");
        failures.failed(&p, Reason::CreateFailed, &text, attempt);
        failures.write(&rig.ctx.store, 8).await;
    }
    assert_eq!(written(), 1);
    failures.failed(&p, Reason::NotReady, "attempt 7 failed", 200);
    failures.write(&rig.ctx.store, 8).await;
    assert_eq!(written(), 2, "another reason");
    for _ in 0..3 {
        failures.resolved(&p);
        failures.write(&rig.ctx.store, 8).await;
    }
    assert_eq!(written(), 2, "its source named a key all the time");
    for _ in 0..3 {
        failures.over(&p);
        failures.write(&rig.ctx.store, 8).await;
    }
    assert_eq!(written(), 3, "cleared once");
}

#[tokio::test]
async fn a_new_holder_goes_by_what_the_profile_shows() {
    let rig = Rig::new();
    let written = || rig.store.state.lock().warm_failures.len();
    let mut p = profile(5);
    p.last_failure = Some(WarmFailure {
        reason: Reason::SnapshotNotReady,
        message: "version 3 is being prepared".to_owned(),
        at: 1,
    });
    let mut failures = Failures::default();
    let text = "version 4 is being prepared";
    failures.failed(&p, Reason::SnapshotNotReady, text, 9);
    failures.write(&rig.ctx.store, 8).await;
    assert_eq!(written(), 0, "it is shown already");
    failures.resolved(&p);
    failures.write(&rig.ctx.store, 8).await;
    assert_eq!(written(), 1);
    assert!(rig.store.state.lock().warm_failures[0].2.failure.is_none());
    // The tenant writes its profile again, and the policies that say so arrive: they are newer
    // than what this controller wrote.
    p.updated_at = i64::MAX;
    failures.resolved(&p);
    failures.write(&rig.ctx.store, 8).await;
    assert_eq!(written(), 2);
}

#[tokio::test]
async fn a_source_that_names_no_key_shows_its_own_reason_and_a_cut_message() {
    use WarmResolutionState as State;
    let cases = [
        (State::SnapshotNotReady, Reason::SnapshotNotReady),
        (State::SnapshotNotRestorable, Reason::SnapshotNotRestorable),
        (State::TemplateUnavailable, Reason::TemplateUnavailable),
    ];
    let long = "x".repeat(2_000);
    for (state, reason) in cases {
        let rig = Rig::new();
        let mut failures = Failures::default();
        failures.failed(&profile(1), source_failure(state), &long, 7);
        failures.write(&rig.ctx.store, 8).await;
        let written = rig.store.state.lock().warm_failures[0].clone();
        let failure = written.2.failure.unwrap();
        assert_eq!((failure.reason, failure.at), (reason, 7));
        assert_eq!(failure.message, long[..512]);
    }
}
