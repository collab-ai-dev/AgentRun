use agentrun_api::models as public;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_internal_api::models as internal;

use super::*;
use crate::testkit::record;

const ID: &str = "ar1-tenant01-0000000000000000000000001-node0001";

#[test]
fn every_node_state_has_one_public_meaning() {
    use internal::NodeSandboxLifecycle as N;
    assert_eq!(
        visibility(N::CreatingFromArtifact),
        Visibility::Visible(public::SandboxState::Restoring)
    );
    assert_eq!(
        visibility(N::PausedLocalReady),
        Visibility::Visible(public::SandboxState::Paused)
    );
    assert_eq!(visibility(N::Warm), Visibility::WarmStock);
    assert_eq!(visibility(N::TerminalLocal), Visibility::Ended);
    for state in [
        public::SandboxState::Creating,
        public::SandboxState::Running,
        public::SandboxState::Paused,
        public::SandboxState::Quarantined,
    ] {
        for node in node_states(state) {
            assert_eq!(visibility(*node), Visibility::Visible(state));
        }
    }
}

#[test]
fn a_running_record_carries_its_owner_s_data_plane() {
    let node = record(
        ID,
        "node-a",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    );
    let sandbox = record_of(&node);
    assert_eq!(sandbox.state, public::SandboxState::Running);
    assert_eq!(sandbox.vcpus, 2);
    assert!(!sandbox.archived);
    assert_eq!(sandbox.cpu_template.as_deref(), Some("t2"));
    assert_eq!(sandbox.expires_at_ms, Some(3_000));
    assert_eq!(sandbox.data_plane.unwrap().endpoint, "10.0.0.1:443");
    let listed = super::record(&node, None).unwrap();
    assert!(listed.data_plane.is_none());
}

fn record_of(node: &internal::NodeSandboxRecord) -> public::Sandbox {
    super::record(node, Some("10.0.0.1:443")).unwrap()
}

#[test]
fn a_record_whose_node_counts_no_deadline_states_no_expiry() {
    let mut node = record(
        ID,
        "node-a",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    );
    // What a node states of a row with no running deadline.
    node.expires_at = i64::MAX;
    assert_eq!(record_of(&node).expires_at_ms, None);
}

#[test]
fn a_paused_record_has_no_expiry_and_warm_stock_is_absent() {
    let mut node = record(
        ID,
        "node-a",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    );
    node.state = internal::NodeSandboxLifecycle::PausedLocalReady;
    assert_eq!(record_of(&node).expires_at_ms, None);
    node.state = internal::NodeSandboxLifecycle::Warm;
    let absent = super::record(&node, None).unwrap_err();
    assert_eq!(
        absent.public_code(OperationKind::Other),
        PublicCode::NotFound
    );
    node.state = internal::NodeSandboxLifecycle::TerminalLocal;
    let gone = super::record(&node, None).unwrap_err();
    assert_eq!(gone.public_code(OperationKind::Other), PublicCode::Gone);
}

#[test]
fn an_operation_maps_its_status_and_error() {
    let view = internal::InternalOperationView {
        operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(9)),
        tenant_id: "tenant01".into(),
        idempotency_key: "k".into(),
        request_digest: format!("sha256:{}", "0".repeat(64)),
        sandbox_id: Some(ID.into()),
        kind: internal::OperationKind::Pause,
        status: internal::OperationStatus::Failed,
        phase: internal::OperationPhase::Finalizing,
        revision: 4,
        requested_completion: internal::RequestedCompletion::ArchiveCommitted,
        coordinator_plan: None,
        artifact_stage: None,
        artifact_progress: None,
        sandbox_progress: None,
        children: Vec::new(),
        result: None,
        error: Some(internal::InternalError {
            code: internal::InternalErrorCode::AnchorSuperseded,
            message: "superseded".into(),
            retryable: false,
            request_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        }),
        deadline: None,
        created_at: 10,
        updated_at: 20,
    };
    let public = operation(&view).unwrap();
    assert_eq!(public.state, public::OperationState::Failed);
    assert_eq!(public.kind, public::OperationKind::Pause);
    assert_eq!(public.resource.id, ID);
    let error = public.error.unwrap();
    assert_eq!(error.code, public::ErrorCode::LifecycleConflict);
    assert_eq!(
        operation_state(internal::OperationStatus::Reconciling),
        public::OperationState::Running
    );
    assert_eq!(
        operation_state(internal::OperationStatus::Completed),
        public::OperationState::Succeeded
    );
}
