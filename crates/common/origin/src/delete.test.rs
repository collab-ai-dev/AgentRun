use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentrun_artifact_format::ObjectName;
use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use agentrun_identity::{CopyId, ObjectDigest};
use bytes::Bytes;
use parking_lot::Mutex;
use snafu::{Location, Snafu};

use super::*;
use crate::directory::DirectoryOrigin;
use crate::key::PhysicalCopy;

#[stack_trace_debug]
#[derive(Snafu)]
enum TestTenureError {
    #[snafu(display("the store is down"))]
    Down {
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for TestTenureError {
    fn status_code(&self) -> StatusCode {
        StatusCode::Internal(InternalCode::StoreFailed)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// A tenure that answers a scripted state for each read, the last one after the script ends.
struct Script {
    states: Mutex<Vec<Option<TenureState>>>,
    reads: Mutex<usize>,
}

impl Script {
    fn new(states: Vec<Option<TenureState>>) -> Self {
        Script {
            states: Mutex::new(states),
            reads: Mutex::new(0),
        }
    }
}

impl Tenure for Script {
    async fn read(&self) -> Result<TenureState, BoxError> {
        let mut reads = self.reads.lock();
        let states = self.states.lock();
        let state = states
            .get(*reads)
            .or_else(|| states.last())
            .cloned()
            .flatten();
        *reads += 1;
        state.ok_or_else(|| BoxError::new(DownSnafu.build()))
    }
}

fn ours() -> Tenancy {
    Tenancy {
        holder: "c1".to_owned(),
        fence: 7,
        ttl: Duration::from_secs(60),
    }
}

fn held(holder: &str, fence: u64, left: Duration) -> Option<TenureState> {
    Some(TenureState {
        holder: holder.to_owned(),
        fence,
        lease_until: SystemTime::now() + left,
    })
}

async fn stored_copies(origin: &Origin, n: u8) -> Vec<DeleteCandidate> {
    let mut out = Vec::new();
    for i in 0..n {
        let copy = PhysicalCopy::new(
            ObjectName::Content(ObjectDigest::from_bytes([i; 32])),
            CopyId::new_v7(),
        );
        origin
            .put(&copy.key(), Bytes::from(vec![i; 4]))
            .await
            .unwrap();
        out.push(DeleteCandidate {
            copy: CopyKey::Object(copy),
            tag: None,
        });
    }
    out
}

fn directory() -> (tempfile::TempDir, Origin) {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin::Directory(DirectoryOrigin::new("drill", dir.path()).unwrap());
    (dir, origin)
}

#[tokio::test]
async fn a_run_deletes_in_batches_each_behind_a_tenure_read() {
    let (_dir, origin) = directory();
    let candidates = stored_copies(&origin, 10).await;
    let tenure = Script::new(vec![held("c1", 7, Duration::from_secs(50))]);
    let report = FencedDelete::new(&origin, &tenure, ours(), 4)
        .run(candidates.clone())
        .await;
    assert!(report.stopped.is_none());
    assert_eq!(report.outcomes.len(), 10);
    assert!(report.outcomes.iter().all(|(_, o)| o.is_gone()));
    assert_eq!(*tenure.reads.lock(), 3, "batches of 4, 4 and 2");
    for (i, (key, _)) in report.outcomes.iter().enumerate() {
        assert_eq!(*key, candidates[i].copy);
        assert!(origin.head(&key.key()).await.unwrap().is_none());
    }
    // A late second run finds every key absent: success either way.
    let again = FencedDelete::new(&origin, &tenure, ours(), 16)
        .run(candidates)
        .await;
    assert!(
        again
            .outcomes
            .iter()
            .all(|(_, o)| matches!(o, CopyDeletion::Absent))
    );
}

#[tokio::test]
async fn a_short_lease_stops_before_the_next_batch() {
    let (_dir, origin) = directory();
    let candidates = stored_copies(&origin, 6).await;
    let tenure = Script::new(vec![
        held("c1", 7, Duration::from_secs(50)),
        held("c1", 7, Duration::from_secs(19)),
    ]);
    let report = FencedDelete::new(&origin, &tenure, ours(), 3)
        .run(candidates.clone())
        .await;
    assert!(matches!(report.stopped, Some(Stop::LeaseShort { .. })));
    let gone = report.outcomes.iter().filter(|(_, o)| o.is_gone()).count();
    let unsent = report
        .outcomes
        .iter()
        .filter(|(_, o)| matches!(o, CopyDeletion::NotSent))
        .count();
    assert_eq!((gone, unsent), (3, 3));
    for candidate in &candidates[3..] {
        assert!(origin.head(&candidate.copy.key()).await.unwrap().is_some());
    }
}

#[tokio::test]
async fn a_higher_fence_or_another_holder_stops_the_run() {
    let (_dir, origin) = directory();
    for state in [
        held("c2", 8, Duration::from_secs(60)),
        held("c1", 9, Duration::from_secs(60)),
        held("c2", 7, Duration::from_secs(60)),
    ] {
        let candidates = stored_copies(&origin, 2).await;
        let tenure = Script::new(vec![state]);
        let report = FencedDelete::new(&origin, &tenure, ours(), 16)
            .run(candidates.clone())
            .await;
        assert!(matches!(report.stopped, Some(Stop::Superseded { .. })));
        assert!(
            report
                .outcomes
                .iter()
                .all(|(_, o)| matches!(o, CopyDeletion::NotSent))
        );
        for candidate in &candidates {
            assert!(origin.head(&candidate.copy.key()).await.unwrap().is_some());
        }
    }
}

#[tokio::test]
async fn an_unreadable_tenure_sends_nothing() {
    let (_dir, origin) = directory();
    let candidates = stored_copies(&origin, 2).await;
    let tenure = Script::new(vec![None]);
    let report = FencedDelete::new(&origin, &tenure, ours(), 16)
        .run(candidates)
        .await;
    let Some(Stop::Unreadable(error)) = &report.stopped else {
        panic!("{:?}", report.stopped);
    };
    assert!(error.to_string().contains("tenure"));
    assert_eq!(report.outcomes.len(), 2);
}

#[tokio::test]
async fn a_recorded_tag_that_differs_leaves_the_copy() {
    let (_dir, origin) = directory();
    let mut candidates = stored_copies(&origin, 2).await;
    let real = origin
        .head(&candidates[1].copy.key())
        .await
        .unwrap()
        .unwrap()
        .etag;
    candidates[0].tag = Some("\"stale\"".to_owned());
    candidates[1].tag = real;
    let tenure = Script::new(vec![held("c1", 7, Duration::from_secs(60))]);
    let report = FencedDelete::new(&origin, &tenure, ours(), 16)
        .run(candidates.clone())
        .await;
    assert!(matches!(report.outcomes[0].1, CopyDeletion::NotDeleted));
    assert!(matches!(report.outcomes[1].1, CopyDeletion::Deleted));
    assert!(
        origin
            .head(&candidates[0].copy.key())
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn a_delete_of_one_copy_never_reaches_another_copy_of_its_object() {
    let (_dir, origin) = directory();
    let name = ObjectName::Content(ObjectDigest::from_bytes([42; 32]));
    let c1 = PhysicalCopy::mint(name);
    let c2 = PhysicalCopy::mint(name);
    origin
        .put(&c1.key(), Bytes::from_static(b"one"))
        .await
        .unwrap();
    origin
        .put(&c2.key(), Bytes::from_static(b"two"))
        .await
        .unwrap();
    let tenure = Arc::new(Script::new(vec![held("c1", 7, Duration::from_secs(60))]));
    let report = FencedDelete::new(&origin, tenure.as_ref(), ours(), 16)
        .run(vec![DeleteCandidate {
            copy: CopyKey::Object(c1),
            tag: None,
        }])
        .await;
    assert!(report.outcomes[0].1.is_gone());
    assert!(origin.head(&c1.key()).await.unwrap().is_none());
    assert!(origin.head(&c2.key()).await.unwrap().is_some());
}

#[test]
fn the_check_takes_a_third_of_the_ttl() {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin::Directory(DirectoryOrigin::new("drill", dir.path()).unwrap());
    let tenure = Script::new(vec![]);
    let run = FencedDelete::new(&origin, &tenure, ours(), 16);
    let now = SystemTime::now();
    let at = |left: u64| TenureState {
        holder: "c1".to_owned(),
        fence: 7,
        lease_until: now + Duration::from_secs(left),
    };
    assert!(run.check(&at(20), now).is_ok());
    assert!(matches!(
        run.check(&at(19), now),
        Err(Stop::LeaseShort { .. })
    ));
    let expired = TenureState {
        lease_until: now - Duration::from_secs(1),
        ..at(0)
    };
    assert!(run.check(&expired, now).is_err());
    let lower = TenureState { fence: 6, ..at(60) };
    assert!(run.check(&lower, now).is_ok());
}
