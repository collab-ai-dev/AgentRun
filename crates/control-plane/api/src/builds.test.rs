use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{NodeTag, OperationId, SandboxId, TenantId};

use super::{Builds, KEPT_FOR, KEPT_MAX};
use crate::error::{ApiError, Result};

fn sandbox(n: u128) -> SandboxId {
    SandboxId::new(
        TenantId::parse("tenant01").unwrap(),
        n,
        NodeTag::parse("node0001").unwrap(),
    )
}

/// A build that counts its runs and ends after a second.
fn build(
    runs: &Arc<AtomicU32>,
    end: Result<SandboxId>,
) -> impl Future<Output = Result<SandboxId>> + use<> {
    let runs = Arc::clone(runs);
    async move {
        runs.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_secs(1)).await;
        end
    }
}

#[tokio::test(start_paused = true)]
async fn calls_of_one_operation_share_one_build_and_its_end() {
    let builds = Builds::default();
    let runs = Arc::new(AtomicU32::new(0));
    let operation = OperationId::new_create();
    let (first, second) = tokio::join!(
        builds.once(operation, build(&runs, Ok(sandbox(1)))),
        builds.once(operation, build(&runs, Ok(sandbox(2)))),
    );
    assert_eq!((first.unwrap(), second.unwrap()), (sandbox(1), sandbox(1)));
    // A repeat after the end, for a while; then the operation is new again.
    let again = builds.once(operation, build(&runs, Ok(sandbox(3)))).await;
    assert_eq!(again.unwrap(), sandbox(1));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    tokio::time::advance(KEPT_FOR).await;
    let later = builds.once(operation, build(&runs, Ok(sandbox(4)))).await;
    assert_eq!(later.unwrap(), sandbox(4));
    // Another operation is another build.
    let other = OperationId::new_create();
    let other = builds.once(other, build(&runs, Ok(sandbox(5)))).await;
    assert_eq!(other.unwrap(), sandbox(5));
}

#[tokio::test(start_paused = true)]
async fn a_build_goes_on_when_its_caller_leaves() {
    let builds = Builds::default();
    let runs = Arc::new(AtomicU32::new(0));
    let operation = OperationId::new_create();
    let call = builds.once(operation, build(&runs, Ok(sandbox(1))));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), call)
            .await
            .is_err()
    );
    let repeat = builds.once(operation, build(&runs, Ok(sandbox(2)))).await;
    assert_eq!(repeat.unwrap(), sandbox(1));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_repeat_of_a_failed_build_is_told_the_same() {
    let builds = Builds::default();
    let runs = Arc::new(AtomicU32::new(0));
    let operation = OperationId::new_create();
    let refused = || {
        Err(
            ApiError::refused(PublicCode::CapacityUnavailable, "no room")
                .with_sandbox_ids(vec![sandbox(9)]),
        )
    };
    for _ in 0..2 {
        let error = builds
            .once(operation, build(&runs, refused()))
            .await
            .unwrap_err();
        assert_eq!(
            error.public_code(OperationKind::Create),
            PublicCode::CapacityUnavailable
        );
        assert_eq!(error.public_message(OperationKind::Create), "no room");
        assert_eq!(error.sandbox_ids(), [sandbox(9)]);
    }
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_bounded_number_of_ends_is_kept() {
    let builds = Builds::default();
    for n in 0..KEPT_MAX as u128 + 10 {
        let end = async move { Ok(sandbox(n)) };
        builds.once(OperationId::new_create(), end).await.unwrap();
    }
    let ended = builds.ended.lock();
    assert_eq!(ended.order.len(), KEPT_MAX);
    assert_eq!(ended.by_operation.len(), KEPT_MAX);
}
