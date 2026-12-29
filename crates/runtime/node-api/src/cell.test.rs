#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ArtifactId, CopyId, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::{ArchiveAnswer, ArchiveAttempt, FailedCommit};

use super::{
    Held, SPEC_KEYS, abandon_answer, archive_abandon, archive_fail, commit_answer,
    committed_expiry, handoff_root, restore_spec,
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
fn an_abandon_names_the_attempt() {
    let id = Uuid::now_v7();
    let abandon = archive_abandon(&attempt(None), id);
    assert_eq!(abandon.archive_attempt_id, id);
    assert_eq!(abandon.tenancy, "3");
    assert_eq!(abandon.commit_not_after, 1_000);
}

#[test]
fn a_failure_names_its_operation_its_reason_and_where_a_handoff_left_the_sandbox() {
    use agentrun_node::HandoffOutcome as Left;
    use internal::ArchiveFailure as F;
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let told = |reason: &str, outcome| {
        let fail = archive_fail(&FailedCommit {
            operation,
            sandbox: attempt(None).sandbox,
            reason: reason.to_owned(),
            outcome,
        });
        assert_eq!(fail.operation_id, operation.uuid());
        assert_eq!(fail.sandbox_id, attempt(None).sandbox.to_string());
        assert!(fail.message.contains(reason), "{}", fail.message);
        (fail.failure, fail.outcome)
    };
    for (reason, failure) in [
        ("publication_failed", F::PublicationFailed),
        ("resumed", F::Resumed),
        ("sandbox_ended", F::SandboxEnded),
    ] {
        assert_eq!(told(reason, None), (failure, None));
    }
    let paused = Some(internal::HandoffOutcome::PausedOnSource);
    for (reason, failure) in [
        ("stop_timeout", F::Expired),
        ("source_failed", F::PublicationFailed),
        ("not_converging", F::NotConverging),
        ("aborted", F::Resumed),
        ("target_failed", F::TargetFailed),
    ] {
        let left = Some(Left::PausedOnSource);
        assert_eq!(told(reason, left), (failure, paused));
    }
    let running = Some(internal::HandoffOutcome::RunningOnSource);
    assert_eq!(told("aborted", Some(Left::RunningOnSource)).1, running);
    let ended = Some(internal::HandoffOutcome::Ended);
    assert_eq!(told("aborted", Some(Left::Ended)).1, ended);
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
    let name = ObjectName::parse(&format!("sha256:{}", "ab".repeat(32))).unwrap();
    let mut stale = internal::ArchiveCommitAnswer::new(internal::ArchiveCommitOutcome::StaleCopies);
    assert_eq!(
        commit_answer(&stale),
        Some(ArchiveAnswer::StaleCopies(Vec::new())),
        "only the root's own copy was taken"
    );
    stale.stale = Some(vec![name.to_string()]);
    assert_eq!(
        commit_answer(&stale),
        Some(ArchiveAnswer::StaleCopies(vec![name]))
    );
    stale.stale = Some(vec!["no object".to_owned()]);
    assert_eq!(commit_answer(&stale), None, "asked again");
    assert_eq!(
        abandon_answer(&internal::ArchiveAbandonAnswer {
            outcome: internal::ArchiveAbandonOutcome::Committed
        }),
        ArchiveAnswer::Committed
    );
}

/// A condemnation this incarnation was admitted after: a decided one takes the doomed objects
/// alone, at their copies, and asks for no claim; an open one names every candidate.
#[test]
fn a_registration_s_condemnation_is_held_by_the_copies_it_takes() {
    let object = |byte: &str| internal::CondemnedObject {
        key: format!("blobs/sha256:{}", byte.repeat(32)),
        copies: vec![CopyId::new_v7().to_string()],
    };
    let candidates = vec![object("aa"), object("bb")];
    let mut condemnation = internal::Condemnation {
        origin_id: "origin-a".to_owned(),
        condemnation_id: 7,
        fence: 1,
        holder: "collector".to_owned(),
        mode: internal::CondemnationMode::Enforce,
        state: internal::CondemnationState::Decided,
        listed_at: 1,
        deleted_before: 1,
        candidates: candidates.clone(),
        candidate_count: 2,
        doomed: vec![candidates[1].key.clone()],
        doomed_count: 1,
        acknowledged: Vec::new(),
        artifacts: Vec::new(),
        deleted: false,
        created_at: 1,
        decided_at: Some(2),
        purged_at: None,
    };
    let held = Held::of(&condemnation).unwrap();
    assert!(held.decided);
    assert_eq!(held.objects.len(), 1);
    assert_eq!(held.objects[0].key, candidates[1].key);
    assert_eq!(
        held.objects[0].copies[0].to_string(),
        candidates[1].copies[0]
    );

    condemnation.state = internal::CondemnationState::Recorded;
    let held = Held::of(&condemnation).unwrap();
    assert!(!held.decided);
    assert_eq!(held.objects.len(), 2);

    condemnation.candidates[0].copies = vec!["no copy".to_owned()];
    assert!(Held::of(&condemnation).is_err());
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
        envd: Some(internal::SandboxSdkDaemon {
            user: Some("user".into()),
            cwd: None,
        }),
        ..internal::NodeSandboxRecord::default()
    };
    let spec = restore_spec(&record).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(spec.template_ref, "t0a1b2c3/base:1");
    assert_eq!(spec.cpu_template, "t2");
    assert_eq!(spec.created_at, 5);
    // The resumed guest runs the SDK daemon that it ran.
    assert_eq!(spec.envd, record.envd);
    // The resumed run is recorded as its create asked.
    assert_eq!(
        spec.diagnostics,
        Some(internal::SandboxDiagnosticsRequest::new(true))
    );
}

#[test]
fn a_record_whose_data_disk_keeps_versions_has_no_restore_specification() {
    let disk = |keeps_versions: Option<bool>| -> internal::NodeMountDeclaration {
        let mut mount: serde_json::Value = serde_json::json!({
            "name": "data-disk", "guest_path": "/work", "snapshot_policy": "excluded",
            "source": {"kind": "ephemeral", "size_bytes": 1u64 << 30, "fs": "ext4"},
        });
        if let Some(keeps) = keeps_versions {
            mount["source"]["keeps_versions"] = keeps.into();
        }
        serde_json::from_value(mount).unwrap()
    };
    let record = |mount| internal::NodeSandboxRecord {
        sandbox_id: "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6".into(),
        template_ref: "t0a1b2c3/base:1".into(),
        cpu_template: "t2".into(),
        mounts: Some(vec![mount]),
        ..internal::NodeSandboxRecord::default()
    };
    // A scratch disk is left out of a capture, as it was.
    assert!(restore_spec(&record(disk(None))).is_ok());
    let error = restore_spec(&record(disk(Some(true)))).unwrap_err();
    assert_eq!(
        agentrun_error::ErrorExt::status_code(&error),
        agentrun_error::ErrorExt::status_code(&crate::NodeApiError::unsupported("x"))
    );
    assert!(error.to_string().contains("keeps disk versions"), "{error}");
}

/// The next node sees nothing of the old run but the specification: every field that both have is
/// in it, and nothing of the run.
#[test]
fn a_restore_specification_has_every_field_that_it_shares_with_the_record() {
    let fields = |schema: &str| -> std::collections::BTreeSet<String> {
        let contract = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../specs/openapi/internal.yaml"
        ));
        let from = contract.find(&format!("\n    {schema}:\n")).unwrap();
        let schema = &contract[from + 1..];
        let schema = schema.split_once("      properties:\n").unwrap().1;
        let of_schema = schema.lines().take_while(|line| line.starts_with("      "));
        of_schema
            .filter_map(|line| line.strip_prefix("        "))
            .filter(|line| line.starts_with(|c: char| c.is_ascii_lowercase()))
            .filter_map(|line| line.split_once(':'))
            .map(|(name, _)| name.to_owned())
            .collect()
    };
    let record = fields("NodeSandboxRecord");
    let specification = fields("SandboxRestoreSpec");
    assert!(record.contains("tenancy") && specification.contains("env"));
    let shared: Vec<&String> = record.intersection(&specification).collect();
    let mut kept: Vec<String> = SPEC_KEYS.map(str::to_owned).to_vec();
    kept.sort();
    assert_eq!(kept.iter().collect::<Vec<_>>(), shared);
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
