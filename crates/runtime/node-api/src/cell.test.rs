use agentrun_identity::{ArtifactId, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::{ArchiveAnswer, ArchiveAttempt};

use super::{
    abandon_answer, archive_abandon, archive_fail, commit_answer, committed_expiry, handoff_root,
    restore_spec,
};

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
        held_root: None,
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
    let answer = |outcome| commit_answer(&internal::ArchiveCommitAnswer::new(outcome));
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
    assert_eq!(answer(internal::ArchiveCommitOutcome::StaleCopies), None);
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
        diagnostics: Some(internal::SandboxDiagnosticsRequest::new(true)),
        ..internal::NodeSandboxRecord::default()
    };
    let spec = restore_spec(&record).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(spec.template_ref, "t0a1b2c3/base:1");
    assert_eq!(spec.cpu_template, "t2");
    assert_eq!(spec.created_at, 5);
    // The resumed run is recorded as its create asked.
    assert_eq!(
        spec.diagnostics,
        Some(internal::SandboxDiagnosticsRequest::new(true))
    );
}

#[test]
fn a_running_handoff_s_commit_states_the_deadline_its_run_had() {
    let mut handoff = agentrun_node::HandoffRecord {
        plan: serde_json::Value::Null,
        migration: Uuid::now_v7(),
        running: true,
        stop_timeout_secs: 20,
        stopped_at_ms: 5,
        running_deadline_ms: Some(9_000),
    };
    // The row is paused by the commit: it states no deadline of its own.
    assert_eq!(committed_expiry(Some(&handoff), i64::MAX), 9_000);
    handoff.running_deadline_ms = None;
    assert_eq!(committed_expiry(Some(&handoff), i64::MAX), i64::MAX);
    assert_eq!(committed_expiry(None, 7), 7);
}

#[test]
fn a_handoff_names_the_root_its_publication_kept_for_the_peers() {
    let root = "sha256:807fc2c0680a9e3b1c9f0427a58aa9e86d00740f3bdf714b5c1f97c31cea3e27";
    // Kept for the peers: no location, no copies.
    let held = ArchiveAttempt {
        held_root: Some(root.to_owned()),
        ..attempt(None)
    };
    assert_eq!(handoff_root(&held).as_deref(), Some(root));
    // Sent by an earlier process: the location names it.
    let sent = ArchiveAttempt {
        location: Some(format!(
            "origin://o1/roots/{root}.01a23c5efb7b71bc920fc4460d8f3ac8"
        )),
        ..attempt(None)
    };
    assert_eq!(handoff_root(&sent).as_deref(), Some(root));
    assert_eq!(handoff_root(&attempt(None)), None);
}
