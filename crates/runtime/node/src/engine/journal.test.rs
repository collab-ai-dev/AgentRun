use agentrun_error::{Disposition, InternalCode};
use agentrun_identity::{OperationId, SemanticDigest, Uuid};
use agentrun_node_store::{OperationEntry, OperationKind, OperationPhase};

use super::*;
use crate::testing::sandbox;

fn entry_of(draft: &agentrun_node_store::OperationDraft) -> OperationEntry {
    OperationEntry {
        operation_id: draft.operation_id,
        request_operation_id: draft.request_operation_id,
        completed_at_ms: draft.completed_at_ms,
        seq: None,
        record: draft.record.clone(),
    }
}

#[test]
fn an_operation_replays_its_result_or_its_failure() {
    let id = OperationId::from_uuid(Uuid::now_v7());
    let request = OperationRequest::Touch;
    let started = begin(
        id,
        sandbox(),
        &request,
        Some(SemanticDigest::of_bytes(b"t")),
    )
    .unwrap();
    assert_eq!(started.record.kind, OperationKind::Touch);
    assert_eq!(started.record.phase, OperationPhase::Prepared);
    assert_eq!(OperationRequest::of(&entry_of(&started)).unwrap(), request);
    assert!(replay(&entry_of(&started)).is_err(), "in flight");

    let done = applied(&started, Some(serde_json::json!({ "x": 1 })), 5);
    assert_eq!(
        replay(&entry_of(&done)).unwrap(),
        Some(serde_json::json!({ "x": 1 }))
    );

    let error = ErrorRecord::new(InternalCode::VmmFailed, "the VMM failed", true);
    let refused = failed(&started, Disposition::NotApplied, &error, 6).unwrap();
    let answer = replay(&entry_of(&refused)).unwrap_err();
    assert!(answer.to_string().contains("the VMM failed"), "{answer}");
    assert!(agentrun_error::ErrorExt::is_retryable(&answer));

    let doubt = in_doubt(&started, OperationPhase::Prepared);
    assert_eq!(doubt.record.disposition, Some(Disposition::Indeterminate));
    assert!(doubt.completed_at_ms.is_none());
}

#[test]
fn every_request_kind_round_trips_through_its_section() {
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    let size = agentrun_domain::Size::new(2, 2_048).unwrap();
    for request in [
        OperationRequest::Kill,
        OperationRequest::Pause {
            filesystem_only: false,
            drop_page_cache: true,
            hook_timeout_ms: Some(5),
            own: true,
            artifact_id: artifact,
            directory: "/d".into(),
            generation: 3,
            archive: None,
            handoff: None,
        },
        OperationRequest::Resume {
            artifact_id: artifact,
            generation: 4,
            restart_application: true,
        },
        OperationRequest::ForkSource {
            artifact_id: artifact,
            directory: "/d".into(),
            child_plan: None,
            hook_wait_ms: Some(1_500),
        },
        OperationRequest::Rollback {
            artifact_id: artifact,
            from_generation: 1,
            generation: 2,
        },
        OperationRequest::Resize {
            from: size,
            target: size,
        },
        OperationRequest::Touch,
    ] {
        let draft = begin(OperationId::new_create(), sandbox(), &request, None).unwrap();
        assert_eq!(OperationRequest::of(&entry_of(&draft)).unwrap(), request);
    }
}
