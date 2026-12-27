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
fn a_view_shows_what_the_guest_mounts_running_archived_or_gone() {
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let mut node = record(ID, "node-a", instance);
    let bare = record_of(&node);
    assert_eq!(
        (bare.mounts, bare.toolkits, bare.exports),
        (None, None, None)
    );

    let toolkit = "ar1-tenant01-0000000000000000000000002-node0001";
    let digest = format!("sha256:{}", "0".repeat(64));
    node.mounts = serde_json::from_value(serde_json::json!([{
        "name": "work", "guest_path": "/work", "snapshot_policy": "excluded",
        "source": {"kind": "provider", "provider": "s3", "volume": "team/work",
            "secret_ref": "store-key", "access": "exclusive"},
    }]))
    .unwrap();
    node.toolkit_mounts = serde_json::from_value(serde_json::json!([{
        "toolkit": toolkit, "digest": digest, "size_bytes": 4096, "path": "/opt/tools",
        "mode": "rw", "index": 0, "copy": "0".repeat(32),
    }]))
    .unwrap();
    node.export_path = Some("/exports".to_owned());
    let shown = |view: &public::Sandbox| {
        let mounts = view.mounts.as_deref().unwrap();
        let toolkits = view.toolkits.as_deref().unwrap();
        assert_eq!(mounts.len(), 1);
        assert_eq!(mounts[0].name, "work");
        assert_eq!(mounts[0].guest_path.as_deref(), Some("/work"));
        assert_eq!(toolkits.len(), 1);
        assert_eq!(
            (&*toolkits[0].toolkit, &*toolkits[0].path),
            (toolkit, "/opt/tools")
        );
        assert_eq!(toolkits[0].mode, Some(public::ToolkitMountMode::Rw));
        assert_eq!(view.exports.as_deref(), Some("/exports"));
    };
    shown(&record_of(&node));

    let spec = internal::SandboxRestoreSpec {
        mounts: node.mounts.clone(),
        toolkit_mounts: node.toolkit_mounts.clone(),
        export_path: node.export_path.clone(),
        effective_network: node.effective_network.clone(),
        ..Default::default()
    };
    shown(&without_a_run(ID, &node.tenant_id, &spec, 1).unwrap());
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
fn a_protected_record_says_when_its_last_replica_was_committed() {
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let mut node = record(ID, "node-a", instance);
    let told = |node: &internal::NodeSandboxRecord| {
        let sandbox = record_of(node);
        (sandbox.survives_node_failure, sandbox.replicated_at_ms)
    };
    assert_eq!(told(&node), (false, None));
    node.replica_period_secs = Some(300);
    assert_eq!(told(&node), (true, None), "before its first replica");
    node.replicated_at = Some(1_700_000_000_123);
    assert_eq!(told(&node), (true, Some(1_700_000_000_123)));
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
            public_detail: None,
            retryable: false,
            request_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        }),
        deadline: None,
        created_at: 10,
        updated_at: 20,
        template_write: None,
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

fn child(
    slot: u32,
    state: internal::OperationChildState,
    node: &str,
    incarnation: u128,
    error: Option<internal::InternalErrorCode>,
) -> internal::InternalOperationChild {
    internal::InternalOperationChild {
        slot,
        state,
        sandbox_id: Some(ID.into()),
        nodes: vec![internal::NodeInstanceKey {
            node_id: node.to_owned(),
            instance_uid: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(incarnation)),
        }],
        error: error.map(|code| internal::InternalError {
            code,
            message: format!("{node} said no"),
            retryable: code == internal::InternalErrorCode::CapacityUnavailable,
            ..internal::InternalError::default()
        }),
        ..internal::InternalOperationChild::default()
    }
}

fn fork(
    status: internal::OperationStatus,
    children: Vec<internal::InternalOperationChild>,
) -> public::ForkProgress {
    let view = internal::InternalOperationView {
        kind: internal::OperationKind::Fork,
        sandbox_id: Some(ID.into()),
        status,
        children,
        ..internal::InternalOperationView::default()
    };
    let answer = operation(&view).unwrap();
    let text = serde_json::to_string(&answer).unwrap();
    assert!(!text.contains("node-"), "a node is named: {text}");
    answer.fork.unwrap()
}

#[test]
fn a_fork_says_what_became_of_each_child_and_how_they_are_spread() {
    use internal::InternalErrorCode as Code;
    use internal::OperationChildState as State;
    let children = vec![
        child(0, State::Ready, "node-a", 1, None),
        // The same machine after its node started again: what fails it fails both.
        child(1, State::Ready, "node-a", 2, None),
        child(2, State::Ready, "node-b", 3, None),
        child(
            3,
            State::Rejected,
            "node-c",
            4,
            Some(Code::CapacityUnavailable),
        ),
        child(
            4,
            State::Rejected,
            "node-d",
            5,
            Some(Code::CapacityUnavailable),
        ),
        child(5, State::Rejected, "node-e", 6, Some(Code::InvalidRequest)),
        child(6, State::Pending, "node-f", 7, None),
        child(7, State::Indeterminate, "node-g", 8, None),
    ];
    let running = fork(internal::OperationStatus::Running, children.clone());
    let failure = |code, retryable, count| public::ForkFailure {
        code,
        retryable,
        count,
    };
    let full = public::ErrorCode::CapacityUnavailable;
    let wrong = public::ErrorCode::InvalidRequest;
    assert_eq!(
        running,
        public::ForkProgress {
            requested: 8,
            ready: 3,
            failed: 3,
            pending: 2,
            ready_nodes: 2,
            max_ready_per_node: 2,
            failures: vec![failure(full, true, 2), failure(wrong, false, 1)],
        }
    );
    // Once the operation ended, nothing is still to come.
    let ended = fork(internal::OperationStatus::Completed, children);
    assert_eq!((ended.failed, ended.pending), (5, 0));
}

#[test]
fn a_snapshot_has_no_children_to_tell_of() {
    let view = internal::InternalOperationView {
        kind: internal::OperationKind::Fork,
        sandbox_id: Some(ID.into()),
        ..internal::InternalOperationView::default()
    };
    assert_eq!(operation(&view).unwrap().fork, None);
}
