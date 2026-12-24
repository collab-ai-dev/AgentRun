use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{
    ArtifactStageRequest, InternalErrorCode, InternalOperationChild, OperationChildState,
    OperationKind, OperationStatus,
};

use super::*;
use crate::testkit::{Rig, T0, operation};

fn uuid(id: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(id.to_be_bytes())
}

#[test]
fn node_driven_operations_fail_ambiguous_at_their_deadline() {
    let mut pause = operation(OperationKind::Pause, 1);
    pause.deadline = Some(T0);
    assert_eq!(
        expiry(&pause, T0),
        Some(InternalErrorCode::OperationOutcomeAmbiguous)
    );
    assert_eq!(expiry(&pause, T0 - 1), None);
    let mut migrate = operation(OperationKind::Migrate, 2);
    migrate.deadline = Some(T0);
    assert_eq!(
        expiry(&migrate, T0 + 1),
        Some(InternalErrorCode::OperationOutcomeAmbiguous)
    );
}

#[test]
fn an_operation_with_no_deadline_or_ended_is_left() {
    let op = operation(OperationKind::ToolkitBuild, 1);
    assert_eq!(expiry(&op, i64::MAX), None);
    let mut ended = operation(OperationKind::ToolkitBuild, 2);
    ended.deadline = Some(T0);
    ended.status = OperationStatus::Completed;
    assert_eq!(expiry(&ended, T0 + 1), None);
}

#[test]
fn a_fork_with_an_unknown_child_ends_through_its_coordinator() {
    let mut fork = operation(OperationKind::Fork, 1);
    fork.deadline = Some(T0);
    fork.children = vec![InternalOperationChild {
        slot: 0,
        state: OperationChildState::Indeterminate,
        sandbox_id: Some("x".to_owned()),
        ..InternalOperationChild::default()
    }];
    assert_eq!(expiry(&fork, T0 + 1), None);
    fork.children[0].state = OperationChildState::Rejected;
    assert_eq!(
        expiry(&fork, T0 + 1),
        Some(InternalErrorCode::AttemptExpired)
    );
}

#[test]
fn only_four_kinds_are_coordinated() {
    assert!(coordinated(OperationKind::Fork));
    assert!(coordinated(OperationKind::ToolkitBuild));
    assert!(!coordinated(OperationKind::Pause));
    assert!(!coordinated(OperationKind::Migrate));
}

#[tokio::test]
async fn a_round_fails_expired_operations_and_starts_one_pass_each() {
    let rig = Rig::new();
    let mut expired = operation(OperationKind::ToolkitBuild, 1);
    expired.deadline = Some(T0 - 1);
    expired.artifact_stage = Some(ArtifactStageRequest {
        artifact_id: "tk1".to_owned(),
        ..ArtifactStageRequest::default()
    });
    rig.store.add_operation(expired);
    rig.store.add_operation(operation(OperationKind::Pause, 2));
    rig.store
        .add_operation(operation(OperationKind::ToolkitBuild, 3));
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    let report = r.round().await.unwrap();
    assert_eq!(
        report.expired,
        vec![agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1))]
    );
    assert_eq!(
        report.started,
        vec![agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(3))]
    );
    let s = rig.store.state.lock();
    assert_eq!(s.failed.len(), 1);
    assert_eq!(s.failed[0].1.error.code, InternalErrorCode::AttemptExpired);
    assert_eq!(s.toolkit_fail[0].0, "tk1");
}

#[tokio::test]
async fn a_pass_running_here_is_not_started_again() {
    let rig = Rig::new();
    rig.store
        .add_operation(operation(OperationKind::ToolkitBuild, 3));
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    r.running
        .lock()
        .insert(agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(3)));
    assert!(r.round().await.unwrap().started.is_empty());
}

#[tokio::test]
async fn a_crowd_of_open_pauses_hides_no_build() {
    let rig = Rig::new();
    for id in 1..=2_000 {
        rig.store.add_operation(operation(OperationKind::Pause, id));
    }
    rig.store
        .add_operation(operation(OperationKind::ToolkitBuild, 5_000));
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    let started = r.round().await.unwrap().started;
    assert_eq!(started, vec![uuid(5_000)]);
}

#[tokio::test]
async fn a_round_goes_on_after_the_last_pass_the_one_before_could_start() {
    let rig = Rig::new();
    let builds = PASSES_MAX as u128 + 8;
    for id in 1..=builds {
        rig.store
            .add_operation(operation(OperationKind::ToolkitBuild, id));
    }
    let r = Reconciler::new(Arc::clone(&rig.ctx), "w/1".to_owned());
    let all: Vec<_> = (1..=builds).map(uuid).collect();
    let started = r.round().await.unwrap().started;
    assert_eq!(started, all[..PASSES_MAX]);
    while !r.running().is_empty() {
        tokio::task::yield_now().await;
    }
    // The builds past the bound come next, however many before them could start again.
    let started = r.round().await.unwrap().started;
    assert_eq!(started, all[PASSES_MAX..]);
}

#[tokio::test]
async fn a_milestone_without_the_lease_loses_it() {
    let rig = Rig::new();
    let view = operation(OperationKind::ToolkitBuild, 9);
    rig.store.add_operation(view.clone());
    let lease = crate::testkit::lease(&rig, &view).await;
    // Another pass takes the lease over after it lapsed.
    rig.clock.advance(16_000);
    rig.store
        .state
        .lock()
        .leases
        .insert(view.operation_id, ("pass-b".to_owned(), 2, T0 + 60_000));
    let lease_fixed = Lease::fixed(
        view.operation_id,
        "pass-a",
        lease.fence(),
        Duration::from_secs(u64::MAX / 4),
        rig.ctx.clock.clone(),
    );
    assert!(
        milestone(&rig.store, &lease_fixed, &view, |_| {})
            .await
            .is_err()
    );
    assert!(!lease_fixed.valid());
    assert!(lease_fixed.check().is_err());
}

#[tokio::test]
async fn a_lease_held_elsewhere_ends_the_pass_with_nothing_sent() {
    let rig = Rig::new();
    let view = operation(OperationKind::ToolkitBuild, 4);
    rig.store.add_operation(view.clone());
    rig.store
        .state
        .lock()
        .leases
        .insert(view.operation_id, ("other".to_owned(), 1, T0 + 60_000));
    let registry = crate::registry::Registry::default();
    run_pass(&rig.ctx, &registry, view, "w/1").await.unwrap();
    assert!(rig.store.state.lock().updates.is_empty());
    assert!(rig.store.state.lock().toolkit_fail.is_empty());
}
