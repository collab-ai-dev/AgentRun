use agentrun_identity::{ArtifactId, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::{ArchiveAnswer, ArchiveAttempt};

use super::{abandon_answer, archive_abandon, archive_fail, commit_answer, restore_spec};

fn attempt(operation: Option<OperationId>) -> ArchiveAttempt {
    let tenant = TenantId::parse("t0a1b2c3").unwrap_or_else(|_| unreachable!());
    ArchiveAttempt {
        sandbox: SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6")
            .unwrap_or_else(|_| unreachable!()),
        artifact: ArtifactId::new_v7(false, tenant),
        tenancy: 3,
        attempt: 1,
        operation,
        commit_not_after_ms: 1_000,
        location: None,
        copies: Vec::new(),
        manifest_digest: None,
        handoff: None,
    }
}

#[test]
fn an_abandon_names_the_attempt_and_a_fail_only_an_operation_s_archive() {
    let id = Uuid::now_v7();
    let node_own = attempt(None);
    let abandon = archive_abandon(&node_own, id);
    assert_eq!(abandon.archive_attempt_id, id);
    assert_eq!(abandon.tenancy, "3");
    assert_eq!(abandon.commit_not_after, 1_000);
    assert!(archive_fail(&node_own, "lost").is_none());
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let fail = archive_fail(&attempt(Some(operation)), "lost");
    assert!(
        fail.is_some_and(|fail| fail.operation_id == operation.uuid()
            && fail.failure == internal::ArchiveFailure::PublicationFailed)
    );
}

#[test]
fn every_decided_answer_moves_the_archive_and_a_refusal_does_not() {
    let answer = |outcome| commit_answer(&internal::ArchiveCommitAnswer { outcome });
    assert_eq!(
        answer(internal::ArchiveCommitOutcome::Committed),
        Some(ArchiveAnswer::Committed)
    );
    assert_eq!(
        answer(internal::ArchiveCommitOutcome::Superseded),
        Some(ArchiveAnswer::Superseded)
    );
    assert_eq!(
        answer(internal::ArchiveCommitOutcome::Deleted),
        Some(ArchiveAnswer::Deleted)
    );
    assert_eq!(
        answer(internal::ArchiveCommitOutcome::Expired),
        Some(ArchiveAnswer::Expired)
    );
    assert_eq!(answer(internal::ArchiveCommitOutcome::Refused), None);
    assert_eq!(
        abandon_answer(&internal::ArchiveAbandonAnswer {
            outcome: internal::ArchiveAbandonOutcome::Committed
        }),
        ArchiveAnswer::Committed
    );
}

#[test]
fn a_restore_specification_keeps_the_record_s_start_and_nothing_of_its_run() {
    let record = internal::NodeSandboxRecord {
        sandbox_id: "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6".into(),
        template_ref: "t0a1b2c3/base:1".into(),
        cpu_template: "t2".into(),
        tenancy: "3".into(),
        seq: "9".into(),
        created_at: 5,
        expires_at: 9,
        ..internal::NodeSandboxRecord::default()
    };
    let spec = restore_spec(&record).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(spec.template_ref, "t0a1b2c3/base:1");
    assert_eq!(spec.cpu_template, "t2");
    assert_eq!(spec.created_at, 5);
}
