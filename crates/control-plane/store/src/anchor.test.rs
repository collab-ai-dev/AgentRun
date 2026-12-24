use agentrun_internal_api::models::{
    AbsentAnchorExpectation, ActiveAnchorExpectation, ArchivedAnchorExpectation,
    PendingAnchorExpectation, absent_anchor_expectation, active_anchor_expectation,
    archived_anchor_expectation, pending_anchor_expectation,
};

use super::*;

const SANDBOX: &str = "ar1-tenant01-0000000000000000000000001-tagaaaaa";
const NOW: i64 = 1_000_000;

fn node(name: &str, n: u128) -> NodeInstanceKey {
    NodeInstanceKey {
        node_id: name.to_owned(),
        instance_uid: Uuid::from_bytes(u128::to_be_bytes(n)),
    }
}

fn ctx() -> Context {
    Context {
        now: NOW,
        sandbox_id: SANDBOX.to_owned(),
        tenant_id: "tenant01".to_owned(),
        caller_bears_tag: true,
        caller_withdrawn: false,
        owner_withdrawn: false,
        handoff: false,
    }
}

fn op(n: u128) -> Uuid {
    Uuid::from_bytes(u128::to_be_bytes(0xabc0 + n))
}

fn archive_cmd(caller: &NodeInstanceKey, tenancy: i64, artifact: &str) -> Command {
    Command::Archive(Archive {
        caller: caller.clone(),
        tenancy,
        artifact_id: artifact.to_owned(),
        manifest_digest: format!("sha256:{}", "a".repeat(64)),
        resume_mode: ResumeMode::MemoryRestore,
        restore_spec: SandboxRestoreSpec::default(),
        expires_at: 99,
    })
}

fn resume_cmd(artifact: &str, tenancy: i64, target: &NodeInstanceKey, operation: Uuid) -> Command {
    Command::Resume(Resume {
        expect_artifact_id: artifact.to_owned(),
        expect_tenancy: tenancy,
        target: target.clone(),
        operation_id: operation,
        lease_until: NOW + 60_000,
        replica_of: None,
        via_handoff: false,
    })
}

fn settle(owner: &NodeInstanceKey, tenancy: i64, operation: Uuid) -> Settle {
    Settle {
        owner: owner.clone(),
        tenancy,
        operation_id: operation,
        via_handoff: false,
    }
}

fn written(decision: Result<Decision, Refused>) -> SandboxAnchor {
    match decision {
        Ok(Decision::Write(Some(a))) => a,
        other => panic!("expected a write, got {other:?}"),
    }
}

fn archived(caller: &NodeInstanceKey, tenancy: i64, artifact: &str) -> SandboxAnchor {
    let current = if tenancy == 0 {
        None
    } else {
        Some(active(caller, tenancy, None))
    };
    written(apply(
        current.as_ref(),
        &archive_cmd(caller, tenancy, artifact),
        &ctx(),
    ))
}

fn active(owner: &NodeInstanceKey, tenancy: i64, pending: Option<PendingRestore>) -> SandboxAnchor {
    SandboxAnchor::ActiveAnchor(ActiveAnchor {
        state: models::active_anchor::State::Active,
        sandbox_id: SANDBOX.to_owned(),
        tenant_id: "tenant01".to_owned(),
        tenancy: tenancy.to_string(),
        owner: owner.clone(),
        restore_spec: SandboxRestoreSpec::default(),
        pending,
        replica: None,
        expires_at: 99,
        updated_at: 1,
    })
}

fn with_replica(anchor: SandboxAnchor, artifact: &str, round: u64) -> SandboxAnchor {
    match anchor {
        SandboxAnchor::ActiveAnchor(mut a) => {
            a.replica = Some(AnchorReplica {
                artifact_id: artifact.to_owned(),
                manifest_digest: format!("sha256:{}", "b".repeat(64)),
                resume_mode: ResumeMode::ColdBoot,
                round,
                committed_at: 5,
            });
            SandboxAnchor::ActiveAnchor(a)
        }
        other => other,
    }
}

#[test]
fn the_birth_node_archives_a_sandbox_with_no_anchor() {
    let a = node("a", 1);
    let anchor = archived(&a, 0, "art-1");
    let SandboxAnchor::ArchivedAnchor(x) = &anchor else {
        panic!()
    };
    assert_eq!(x.tenancy, "0");
    assert_eq!(x.source, a);
    assert_eq!(x.artifact_id, "art-1");
    assert_eq!(x.reverted_owner, None);
    assert_eq!(x.updated_at, NOW);
    assert_eq!(held_artifacts(Some(&anchor)), vec!["art-1".to_owned()]);
}

#[test]
fn an_archive_is_refused_from_another_node_or_tenancy() {
    let a = node("a", 1);
    let b = node("b", 2);
    let mut c = ctx();
    c.caller_bears_tag = false;
    assert_eq!(
        apply(None, &archive_cmd(&a, 0, "x"), &c),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(None, &archive_cmd(&a, 1, "x"), &ctx()),
        Err(Refused::Superseded)
    );
    let owned = active(&a, 3, None);
    assert_eq!(
        apply(Some(&owned), &archive_cmd(&b, 3, "x"), &ctx()),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(Some(&owned), &archive_cmd(&a, 2, "x"), &ctx()),
        Err(Refused::Superseded)
    );
    let mut withdrawn = ctx();
    withdrawn.caller_withdrawn = true;
    assert_eq!(
        apply(Some(&owned), &archive_cmd(&a, 3, "x"), &withdrawn),
        Err(Refused::Superseded)
    );
    let mut handoff = ctx();
    handoff.handoff = true;
    assert_eq!(
        apply(Some(&owned), &archive_cmd(&a, 3, "x"), &handoff),
        Err(Refused::Superseded)
    );
}

#[test]
fn an_archive_of_the_same_artifact_is_a_replay_and_another_is_superseded() {
    let a = node("a", 1);
    let anchor = archived(&a, 0, "art-1");
    assert_eq!(
        apply(Some(&anchor), &archive_cmd(&a, 0, "art-1"), &ctx()),
        Ok(Decision::Replay)
    );
    assert_eq!(
        apply(Some(&anchor), &archive_cmd(&a, 0, "art-2"), &ctx()),
        Err(Refused::Superseded)
    );
}

#[test]
fn a_resume_assigns_the_next_tenancy_with_the_restore_pending() {
    let a = node("a", 1);
    let b = node("b", 2);
    let anchor = archived(&a, 0, "art-1");
    let next = written(apply(
        Some(&anchor),
        &resume_cmd("art-1", 0, &b, op(1)),
        &ctx(),
    ));
    let SandboxAnchor::ActiveAnchor(x) = &next else {
        panic!()
    };
    assert_eq!(x.tenancy, "1");
    assert_eq!(x.owner, b);
    let p = x.pending.as_ref().unwrap();
    assert_eq!(p.artifact_id, "art-1");
    assert_eq!(p.source, a);
    assert_eq!(p.operation_id, op(1));
    assert_eq!(p.assigned_at, NOW);
    assert_eq!(p.lease_until, NOW + 60_000);
    // Replay: the same command finds its own result, whatever the lease says now.
    let mut later = ctx();
    later.now = NOW + 120_000;
    assert_eq!(
        apply(Some(&next), &resume_cmd("art-1", 0, &b, op(1)), &later),
        Ok(Decision::Replay)
    );
    // Another operation, artifact or target is superseded.
    assert_eq!(
        apply(Some(&next), &resume_cmd("art-1", 0, &b, op(2)), &ctx()),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(Some(&next), &resume_cmd("art-1", 0, &a, op(1)), &ctx()),
        Err(Refused::Superseded)
    );
}

#[test]
fn a_resume_needs_the_expected_archive_a_live_lease_and_room_for_the_tenancy() {
    let a = node("a", 1);
    let anchor = archived(&a, 0, "art-1");
    assert_eq!(
        apply(Some(&anchor), &resume_cmd("art-2", 0, &a, op(1)), &ctx()),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(Some(&anchor), &resume_cmd("art-1", 1, &a, op(1)), &ctx()),
        Err(Refused::Superseded)
    );
    let Command::Resume(mut late) = resume_cmd("art-1", 0, &a, op(1)) else {
        panic!()
    };
    late.lease_until = NOW;
    assert_eq!(
        apply(Some(&anchor), &Command::Resume(late), &ctx()),
        Err(Refused::LeaseOver)
    );
    assert_eq!(
        apply(None, &resume_cmd("art-1", 0, &a, op(1)), &ctx()),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(
            Some(&anchor),
            &resume_cmd("art-1", i64::MAX, &a, op(1)),
            &ctx()
        ),
        Err(Refused::Overflow)
    );
    let mut handoff = ctx();
    handoff.handoff = true;
    assert_eq!(
        apply(Some(&anchor), &resume_cmd("art-1", 0, &a, op(1)), &handoff),
        Err(Refused::Superseded)
    );
    let Command::Resume(mut own) = resume_cmd("art-1", 0, &a, op(1)) else {
        panic!()
    };
    own.via_handoff = true;
    assert!(matches!(
        apply(Some(&anchor), &Command::Resume(own), &handoff),
        Ok(Decision::Write(Some(_)))
    ));
}

#[test]
fn a_revert_archives_the_pending_artifact_at_the_same_tenancy() {
    let a = node("a", 1);
    let b = node("b", 2);
    let anchor = archived(&a, 0, "art-1");
    let pending = written(apply(
        Some(&anchor),
        &resume_cmd("art-1", 0, &b, op(1)),
        &ctx(),
    ));
    let reverted = written(apply(
        Some(&pending),
        &Command::Revert(settle(&b, 1, op(1))),
        &ctx(),
    ));
    let SandboxAnchor::ArchivedAnchor(x) = &reverted else {
        panic!()
    };
    assert_eq!(x.tenancy, "1", "a revert never lowers the tenancy");
    assert_eq!(x.artifact_id, "art-1");
    assert_eq!(x.reverted_owner.as_ref(), Some(&b));
    assert_eq!(x.source, a);
    assert_eq!(
        apply(
            Some(&reverted),
            &Command::Revert(settle(&b, 1, op(1))),
            &ctx()
        ),
        Ok(Decision::Replay)
    );
    assert_eq!(
        apply(
            Some(&pending),
            &Command::Revert(settle(&b, 1, op(9))),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(
            Some(&pending),
            &Command::Revert(settle(&a, 1, op(1))),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
    // The next resume after a revert takes a higher tenancy still.
    let again = written(apply(
        Some(&reverted),
        &resume_cmd("art-1", 1, &a, op(2)),
        &ctx(),
    ));
    assert_eq!(tenancy_of(&again), 2);
}

#[test]
fn a_confirm_settles_the_exact_pending_assignment() {
    let a = node("a", 1);
    let b = node("b", 2);
    let anchor = archived(&a, 0, "art-1");
    let pending = written(apply(
        Some(&anchor),
        &resume_cmd("art-1", 0, &b, op(1)),
        &ctx(),
    ));
    assert_eq!(
        apply(
            Some(&pending),
            &Command::Confirm(settle(&b, 1, op(2))),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
    // The lease bounds the start of a restore, and not when a finished one may be recorded.
    let late = Context {
        now: NOW + 86_400_000,
        ..ctx()
    };
    let confirmed = written(apply(
        Some(&pending),
        &Command::Confirm(settle(&b, 1, op(1))),
        &late,
    ));
    let SandboxAnchor::ActiveAnchor(x) = &confirmed else {
        panic!()
    };
    assert!(x.pending.is_none());
    assert!(held_artifacts(Some(&confirmed)).is_empty());
    assert_eq!(owner_of(Some(&confirmed)), Some(&b));
    assert_eq!(
        apply(
            Some(&confirmed),
            &Command::Confirm(settle(&b, 1, op(1))),
            &ctx()
        ),
        Ok(Decision::Replay)
    );
    let mut handoff = ctx();
    handoff.handoff = true;
    assert_eq!(
        apply(
            Some(&pending),
            &Command::Confirm(settle(&b, 1, op(1))),
            &handoff
        ),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(None, &Command::Confirm(settle(&b, 1, op(1))), &ctx()),
        Err(Refused::Superseded)
    );
}

fn delete_cmd(expect: AnchorExpectation, operation: Option<Uuid>) -> Command {
    Command::Delete(Delete {
        expect,
        reason: DeletedReason::Killed,
        operation_id: operation,
        source: None,
        restore_spec: None,
        expires_at: 7,
    })
}

fn absent() -> AnchorExpectation {
    AnchorExpectation::AbsentAnchorExpectation(AbsentAnchorExpectation {
        kind: absent_anchor_expectation::Kind::Absent,
    })
}

#[test]
fn a_delete_writes_the_tombstone_its_expectation_names() {
    let a = node("a", 1);
    let b = node("b", 2);
    let tomb = written(apply(None, &delete_cmd(absent(), Some(op(1))), &ctx()));
    let SandboxAnchor::DeletedAnchor(d) = &tomb else {
        panic!()
    };
    assert_eq!(d.tenancy, "0");
    assert_eq!(d.operation_id, Some(op(1)));
    assert_eq!(d.reason, DeletedReason::Killed);
    // The same delete again is a replay; another or an anonymous one is gone.
    assert_eq!(
        apply(Some(&tomb), &delete_cmd(absent(), Some(op(1))), &ctx()),
        Ok(Decision::Replay)
    );
    assert_eq!(
        apply(Some(&tomb), &delete_cmd(absent(), Some(op(2))), &ctx()),
        Err(Refused::Deleted)
    );
    assert_eq!(
        apply(Some(&tomb), &delete_cmd(absent(), None), &ctx()),
        Err(Refused::Deleted)
    );

    let archive = archived(&a, 0, "art-1");
    let expect_archived = |artifact: &str, tenancy: &str| {
        AnchorExpectation::ArchivedAnchorExpectation(ArchivedAnchorExpectation {
            kind: archived_anchor_expectation::Kind::Archived,
            artifact_id: artifact.to_owned(),
            tenancy: tenancy.to_owned(),
        })
    };
    assert_eq!(
        apply(Some(&archive), &delete_cmd(absent(), None), &ctx()),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(
            Some(&archive),
            &delete_cmd(expect_archived("art-2", "0"), None),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
    let t = written(apply(
        Some(&archive),
        &delete_cmd(expect_archived("art-1", "0"), None),
        &ctx(),
    ));
    assert_eq!(tenancy_of(&t), 0);

    let pending = written(apply(
        Some(&archive),
        &resume_cmd("art-1", 0, &b, op(3)),
        &ctx(),
    ));
    let expect_active = AnchorExpectation::ActiveAnchorExpectation(ActiveAnchorExpectation {
        kind: active_anchor_expectation::Kind::Active,
        owner: b.clone(),
        tenancy: "1".to_owned(),
    });
    // Who ends it does not know whether the resume was confirmed, and need not.
    let ended = delete_cmd(expect_active.clone(), None);
    let t = written(apply(Some(&pending), &ended, &ctx()));
    assert_eq!(tenancy_of(&t), 1);
    assert_eq!(
        apply(Some(&t), &Command::Confirm(settle(&b, 1, op(3))), &ctx()),
        Err(Refused::Deleted)
    );
    let expect_pending = AnchorExpectation::PendingAnchorExpectation(PendingAnchorExpectation {
        kind: pending_anchor_expectation::Kind::Pending,
        owner: b.clone(),
        tenancy: "1".to_owned(),
        operation_id: op(3),
    });
    let t = written(apply(
        Some(&pending),
        &delete_cmd(expect_pending, None),
        &ctx(),
    ));
    assert_eq!(tenancy_of(&t), 1);
    let confirmed = written(apply(
        Some(&pending),
        &Command::Confirm(settle(&b, 1, op(3))),
        &ctx(),
    ));
    assert!(matches!(
        apply(Some(&confirmed), &delete_cmd(expect_active, None), &ctx()),
        Ok(Decision::Write(Some(SandboxAnchor::DeletedAnchor(_))))
    ));
}

#[test]
fn every_other_command_on_a_tombstone_is_refused_as_deleted() {
    let a = node("a", 1);
    let tomb = written(apply(None, &delete_cmd(absent(), Some(op(1))), &ctx()));
    for command in [
        archive_cmd(&a, 0, "x"),
        resume_cmd("x", 0, &a, op(2)),
        Command::Revert(settle(&a, 0, op(2))),
        Command::Confirm(settle(&a, 0, op(2))),
        Command::Replicate(replicate_cmd(&a, 0, 1, "r1")),
    ] {
        assert_eq!(
            apply(Some(&tomb), &command, &ctx()),
            Err(Refused::Deleted),
            "{command:?}"
        );
    }
    assert_eq!(
        apply(
            Some(&tomb),
            &Command::Release(Release {
                caller: a.clone(),
                tenancy: 0
            }),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
}

fn replicate_cmd(caller: &NodeInstanceKey, tenancy: i64, round: i64, artifact: &str) -> Replicate {
    Replicate {
        caller: caller.clone(),
        tenancy,
        round,
        artifact_id: artifact.to_owned(),
        manifest_digest: format!("sha256:{}", "c".repeat(64)),
        resume_mode: ResumeMode::MemoryRestore,
        restore_spec: SandboxRestoreSpec::default(),
        expires_at: 42,
    }
}

#[test]
fn the_owner_replicates_round_by_round() {
    let a = node("a", 1);
    let b = node("b", 2);
    let first = written(apply(
        None,
        &Command::Replicate(replicate_cmd(&a, 0, 1, "r1")),
        &ctx(),
    ));
    let SandboxAnchor::ActiveAnchor(x) = &first else {
        panic!()
    };
    assert_eq!(x.owner, a);
    assert_eq!(x.tenancy, "0");
    assert_eq!(x.replica.as_ref().unwrap().round, 1);
    assert_eq!(x.expires_at, 42);
    assert_eq!(
        apply(
            Some(&first),
            &Command::Replicate(replicate_cmd(&a, 0, 1, "r1")),
            &ctx()
        ),
        Ok(Decision::Replay)
    );
    let second = written(apply(
        Some(&first),
        &Command::Replicate(replicate_cmd(&a, 0, 2, "r2")),
        &ctx(),
    ));
    assert_eq!(held_artifacts(Some(&second)), vec!["r2".to_owned()]);
    assert_eq!(
        apply(
            Some(&second),
            &Command::Replicate(replicate_cmd(&a, 0, 1, "r1b")),
            &ctx()
        ),
        Err(Refused::Stale)
    );
    assert_eq!(
        apply(
            Some(&second),
            &Command::Replicate(replicate_cmd(&b, 0, 3, "r3")),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
    assert_eq!(
        apply(
            Some(&second),
            &Command::Replicate(replicate_cmd(&a, 1, 3, "r3")),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
    let mut withdrawn = ctx();
    withdrawn.caller_withdrawn = true;
    assert_eq!(
        apply(
            Some(&second),
            &Command::Replicate(replicate_cmd(&a, 0, 3, "r3")),
            &withdrawn
        ),
        Err(Refused::Superseded)
    );
    let pending = active(
        &a,
        2,
        Some(PendingRestore {
            artifact_id: "p".to_owned(),
            ..Default::default()
        }),
    );
    assert_eq!(
        apply(
            Some(&pending),
            &Command::Replicate(replicate_cmd(&a, 2, 1, "r")),
            &ctx()
        ),
        Err(Refused::Pending)
    );
    let archive = archived(&a, 0, "art-1");
    assert_eq!(
        apply(
            Some(&archive),
            &Command::Replicate(replicate_cmd(&a, 0, 1, "r")),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
    let mut stranger = ctx();
    stranger.caller_bears_tag = false;
    assert_eq!(
        apply(
            None,
            &Command::Replicate(replicate_cmd(&a, 0, 1, "r")),
            &stranger
        ),
        Err(Refused::Superseded)
    );
}

#[test]
fn a_replica_restore_needs_the_owner_withdrawn() {
    let a = node("a", 1);
    let b = node("b", 2);
    let replicated = with_replica(active(&a, 4, None), "rep", 3);
    let command = Command::Resume(Resume {
        expect_artifact_id: "rep".to_owned(),
        expect_tenancy: 4,
        target: b.clone(),
        operation_id: op(1),
        lease_until: NOW + 1,
        replica_of: Some(a.clone()),
        via_handoff: false,
    });
    assert_eq!(
        apply(Some(&replicated), &command, &ctx()),
        Err(Refused::Superseded)
    );
    let mut withdrawn = ctx();
    withdrawn.owner_withdrawn = true;
    let next = written(apply(Some(&replicated), &command, &withdrawn));
    let SandboxAnchor::ActiveAnchor(x) = &next else {
        panic!()
    };
    assert_eq!(x.tenancy, "5");
    assert_eq!(x.owner, b);
    assert!(x.replica.is_none(), "the replica is cleared");
    let p = x.pending.as_ref().unwrap();
    assert_eq!(p.artifact_id, "rep");
    assert_eq!(p.source, a, "the pending restore names the old owner");
    assert_eq!(p.resume_mode, ResumeMode::ColdBoot);
    assert_eq!(
        apply(Some(&next), &command, &withdrawn),
        Ok(Decision::Replay)
    );
    // A revert of it leaves the replica as the archive.
    let reverted = written(apply(
        Some(&next),
        &Command::Revert(settle(&b, 5, op(1))),
        &ctx(),
    ));
    let SandboxAnchor::ArchivedAnchor(r) = &reverted else {
        panic!()
    };
    assert_eq!(r.artifact_id, "rep");
    // Without a replica, or with another one, there is nothing to restore.
    assert_eq!(
        apply(Some(&active(&a, 4, None)), &command, &withdrawn),
        Err(Refused::Superseded)
    );
    let other = with_replica(active(&a, 4, None), "other", 3);
    assert_eq!(
        apply(Some(&other), &command, &withdrawn),
        Err(Refused::Superseded)
    );
}

#[test]
fn a_release_removes_the_replica_and_at_tenancy_zero_the_anchor() {
    let a = node("a", 1);
    let release = |tenancy| {
        Command::Release(Release {
            caller: node("a", 1),
            tenancy,
        })
    };
    let at_zero = with_replica(active(&a, 0, None), "r", 1);
    assert_eq!(
        apply(Some(&at_zero), &release(0), &ctx()),
        Ok(Decision::Write(None))
    );
    assert_eq!(apply(None, &release(0), &ctx()), Ok(Decision::Replay));
    let mut stranger = ctx();
    stranger.caller_bears_tag = false;
    assert_eq!(
        apply(None, &release(0), &stranger),
        Err(Refused::Superseded)
    );
    let later = with_replica(active(&a, 3, None), "r", 1);
    let next = written(apply(Some(&later), &release(3), &ctx()));
    assert!(held_artifacts(Some(&next)).is_empty());
    assert_eq!(tenancy_of(&next), 3);
    assert_eq!(
        apply(Some(&next), &release(3), &ctx()),
        Ok(Decision::Replay)
    );
    assert_eq!(
        apply(Some(&later), &release(2), &ctx()),
        Err(Refused::Superseded)
    );
}

#[test]
fn tenancy_rises_only_on_resume_by_one() {
    let a = node("a", 1);
    let b = node("b", 2);
    let mut anchor = archived(&a, 0, "art");
    let mut tenancy = 0;
    for round in 0..20u128 {
        let target = if round % 2 == 0 { &b } else { &a };
        let pending = written(apply(
            Some(&anchor),
            &resume_cmd("art", tenancy, target, op(round)),
            &ctx(),
        ));
        assert_eq!(tenancy_of(&pending), tenancy + 1);
        tenancy += 1;
        anchor = written(apply(
            Some(&pending),
            &Command::Revert(settle(target, tenancy, op(round))),
            &ctx(),
        ));
        assert_eq!(tenancy_of(&anchor), tenancy);
    }
}

#[test]
fn a_stored_tenancy_that_does_not_parse_never_matches() {
    let mut anchor = active(&node("a", 1), 0, None);
    if let SandboxAnchor::ActiveAnchor(a) = &mut anchor {
        a.tenancy = "x".to_owned();
    }
    assert_eq!(tenancy_of(&anchor), -1);
    assert_eq!(owner_of(None), None);
    assert!(held_artifacts(None).is_empty());
}

/// An archive after an assignment was taken back or run: `artifact` at `tenancy`, from `source`.
fn archive_at(source: &NodeInstanceKey, tenancy: i64, artifact: &str) -> SandboxAnchor {
    written(apply(
        Some(&active(source, tenancy, None)),
        &archive_cmd(source, tenancy, artifact),
        &ctx(),
    ))
}

/// `target` at `tenancy`, with the restore of `artifact` from `source` pending as `operation`.
fn pending_at(
    source: &NodeInstanceKey,
    target: &NodeInstanceKey,
    tenancy: i64,
    artifact: &str,
    operation: Uuid,
) -> SandboxAnchor {
    written(apply(
        Some(&archive_at(source, tenancy - 1, artifact)),
        &resume_cmd(artifact, tenancy - 1, target, operation),
        &ctx(),
    ))
}

fn as_archived(anchor: &SandboxAnchor) -> &ArchivedAnchor {
    match anchor {
        SandboxAnchor::ArchivedAnchor(x) => x,
        other => panic!("not archived: {other:?}"),
    }
}

fn as_active(anchor: &SandboxAnchor) -> &ActiveAnchor {
    match anchor {
        SandboxAnchor::ActiveAnchor(x) => x,
        other => panic!("not active: {other:?}"),
    }
}

#[test]
fn only_the_owner_at_its_very_tenancy_archives() {
    let (a, b) = (node("a", 1), node("b", 2));
    let owned = active(&b, 3, None);
    let next = written(apply(Some(&owned), &archive_cmd(&b, 3, "new"), &ctx()));
    let next = as_archived(&next);
    assert_eq!((next.tenancy.as_str(), &next.source), ("3", &b));
    assert_eq!(next.artifact_id, "new");
    for (caller, tenancy) in [(&a, 3), (&b, 2), (&b, 4)] {
        assert_eq!(
            apply(Some(&owned), &archive_cmd(caller, tenancy, "new"), &ctx()),
            Err(Refused::Superseded),
            "{} at {tenancy}",
            caller.node_id
        );
    }
}

#[test]
fn an_archive_of_the_owner_settles_a_resume_nobody_confirmed() {
    let (a, b) = (node("a", 1), node("b", 2));
    let pending = pending_at(&a, &b, 3, "seven", op(9));
    let next = written(apply(Some(&pending), &archive_cmd(&b, 3, "eight"), &ctx()));
    let archive = as_archived(&next);
    assert_eq!((archive.tenancy.as_str(), &archive.source), ("3", &b));
    assert_eq!(archive.reverted_owner, None);
    assert_eq!(held_artifacts(Some(&next)), ["eight"]);
    // The confirm that was lost comes after all, and finds nothing to settle.
    assert_eq!(
        apply(Some(&next), &Command::Confirm(settle(&b, 3, op(9))), &ctx()),
        Err(Refused::Superseded)
    );
}

#[test]
fn a_resume_names_the_archive_and_its_tenancy_exactly() {
    let (a, b, c) = (node("a", 1), node("b", 2), node("c", 3));
    let archive = archive_at(&a, 4, "seven");
    for (artifact, tenancy) in [("eight", 4), ("seven", 3), ("seven", 5)] {
        assert_eq!(
            apply(
                Some(&archive),
                &resume_cmd(artifact, tenancy, &b, op(9)),
                &ctx()
            ),
            Err(Refused::Superseded),
            "{artifact} at {tenancy}"
        );
    }
    let won = written(apply(
        Some(&archive),
        &resume_cmd("seven", 4, &b, op(9)),
        &ctx(),
    ));
    for (target, operation) in [(&c, op(9)), (&b, op(10))] {
        assert_eq!(
            apply(
                Some(&won),
                &resume_cmd("seven", 4, target, operation),
                &ctx()
            ),
            Err(Refused::Superseded)
        );
    }
}

#[test]
fn a_revert_sent_again_matches_the_archive_it_left_and_no_other() {
    let (a, b, c) = (node("a", 1), node("b", 2), node("c", 3));
    let revert = |owner: &NodeInstanceKey, tenancy| Command::Revert(settle(owner, tenancy, op(9)));
    let pending = pending_at(&a, &b, 5, "seven", op(9));
    let reverted = written(apply(Some(&pending), &revert(&b, 5), &ctx()));
    assert_eq!(
        apply(Some(&reverted), &revert(&b, 5), &ctx()),
        Ok(Decision::Replay)
    );
    for (owner, tenancy) in [(&c, 5), (&b, 4), (&b, 6)] {
        assert_eq!(
            apply(Some(&reverted), &revert(owner, tenancy), &ctx()),
            Err(Refused::Superseded),
            "{} at {tenancy}",
            owner.node_id
        );
    }
    // The archive that node wrote itself at that tenancy looks alike, and no revert left it.
    assert_eq!(
        apply(Some(&archive_at(&b, 5, "seven")), &revert(&b, 5), &ctx()),
        Err(Refused::Superseded)
    );
    let resumed = written(apply(
        Some(&reverted),
        &resume_cmd("seven", 5, &c, op(11)),
        &ctx(),
    ));
    assert_eq!(
        apply(Some(&resumed), &revert(&b, 5), &ctx()),
        Err(Refused::Superseded)
    );
}

#[test]
fn only_a_revert_names_an_owner_that_was_passed_over() {
    let (a, b, c) = (node("a", 1), node("b", 2), node("c", 3));
    let pending = pending_at(&a, &b, 5, "seven", op(9));
    let reverted = written(apply(
        Some(&pending),
        &Command::Revert(settle(&b, 5, op(9))),
        &ctx(),
    ));
    assert_eq!(as_archived(&reverted).reverted_owner.as_ref(), Some(&b));
    let resumed = written(apply(
        Some(&reverted),
        &resume_cmd("seven", 5, &c, op(10)),
        &ctx(),
    ));
    let settled = written(apply(
        Some(&resumed),
        &Command::Confirm(settle(&c, 6, op(10))),
        &ctx(),
    ));
    let archived = written(apply(Some(&settled), &archive_cmd(&c, 6, "eight"), &ctx()));
    assert_eq!(as_archived(&archived).reverted_owner, None);
}

#[test]
fn a_settlement_names_the_exact_assignment_that_is_pending() {
    let (a, b, c) = (node("a", 1), node("b", 2), node("c", 3));
    let pending = pending_at(&a, &b, 5, "seven", op(9));
    let settled = written(apply(
        Some(&pending),
        &Command::Confirm(settle(&b, 5, op(9))),
        &ctx(),
    ));
    let kept = as_active(&settled);
    assert_eq!((kept.tenancy.as_str(), &kept.owner), ("5", &b));
    let both = |named: Settle| [Command::Revert(named.clone()), Command::Confirm(named)];
    let refused = |current: Option<&SandboxAnchor>, command: &Command| {
        assert_eq!(
            apply(current, command, &ctx()),
            Err(Refused::Superseded),
            "{command:?} at {current:?}"
        );
    };
    for named in [
        settle(&c, 5, op(9)),
        settle(&b, 4, op(9)),
        settle(&b, 6, op(9)),
        settle(&b, 5, op(10)),
    ] {
        for command in both(named) {
            refused(Some(&pending), &command);
        }
    }
    let plain = archive_at(&b, 5, "seven");
    for command in both(settle(&b, 5, op(9))) {
        refused(None, &command);
        refused(Some(&plain), &command);
    }
    // The revert of a slow settler comes after the confirm won: the run stays.
    refused(Some(&settled), &Command::Revert(settle(&b, 5, op(9))));
    refused(Some(&settled), &Command::Confirm(settle(&c, 5, op(9))));
}

#[test]
fn a_delete_applies_to_the_very_anchor_it_expects_and_to_no_other() {
    let (a, b, c) = (node("a", 1), node("b", 2), node("c", 3));
    let archived = |artifact: &str, tenancy: &str| {
        AnchorExpectation::ArchivedAnchorExpectation(ArchivedAnchorExpectation {
            kind: archived_anchor_expectation::Kind::Archived,
            artifact_id: artifact.to_owned(),
            tenancy: tenancy.to_owned(),
        })
    };
    let running = |owner: &NodeInstanceKey, tenancy: &str| {
        AnchorExpectation::ActiveAnchorExpectation(ActiveAnchorExpectation {
            kind: active_anchor_expectation::Kind::Active,
            owner: owner.clone(),
            tenancy: tenancy.to_owned(),
        })
    };
    let restoring = |owner: &NodeInstanceKey, tenancy: &str, operation| {
        AnchorExpectation::PendingAnchorExpectation(PendingAnchorExpectation {
            kind: pending_anchor_expectation::Kind::Pending,
            owner: owner.clone(),
            tenancy: tenancy.to_owned(),
            operation_id: operation,
        })
    };
    let anchors = [
        ("no anchor", None),
        ("archived 7 at 4", Some(archive_at(&a, 4, "seven"))),
        ("archived 7 at 5", Some(archive_at(&b, 5, "seven"))),
        ("settled at 5", Some(active(&b, 5, None))),
        (
            "pending 9 at 5",
            Some(pending_at(&a, &b, 5, "seven", op(9))),
        ),
    ];
    // Each expectation with the anchors it is met by. Who expects a run need not know whether
    // its resume was confirmed.
    let expectations: [(AnchorExpectation, &[&str]); 13] = [
        (absent(), &["no anchor"]),
        (archived("seven", "4"), &["archived 7 at 4"]),
        (archived("seven", "5"), &["archived 7 at 5"]),
        (archived("eight", "4"), &[]),
        (archived("seven", "3"), &[]),
        (running(&b, "5"), &["settled at 5", "pending 9 at 5"]),
        (running(&b, "0"), &[]),
        (running(&b, "4"), &[]),
        (running(&c, "5"), &[]),
        (restoring(&b, "5", op(9)), &["pending 9 at 5"]),
        (restoring(&b, "5", op(10)), &[]),
        (restoring(&c, "5", op(9)), &[]),
        (restoring(&b, "4", op(9)), &[]),
    ];
    for (expect, met_by) in &expectations {
        for (name, anchor) in &anchors {
            let decision = apply(
                anchor.as_ref(),
                &delete_cmd(expect.clone(), Some(op(1))),
                &ctx(),
            );
            if met_by.contains(name) {
                let tomb = written(decision);
                assert!(
                    matches!(tomb, SandboxAnchor::DeletedAnchor(_)),
                    "{expect:?} at {name}"
                );
            } else {
                assert_eq!(decision, Err(Refused::Superseded), "{expect:?} at {name}");
            }
        }
    }
}

#[test]
fn two_deletes_that_name_no_operation_are_not_one() {
    let expired = written(apply(None, &delete_cmd(absent(), None), &ctx()));
    assert_eq!(
        apply(Some(&expired), &delete_cmd(absent(), None), &ctx()),
        Err(Refused::Deleted)
    );
    assert_eq!(
        apply(Some(&expired), &delete_cmd(absent(), Some(op(1))), &ctx()),
        Err(Refused::Deleted)
    );
}

#[test]
fn a_replica_moves_forward_and_moves_nothing_else() {
    let a = node("a", 1);
    // Where there is no anchor the sandbox is at its birth, and nowhere else.
    assert_eq!(
        apply(
            None,
            &Command::Replicate(replicate_cmd(&a, 2, 1, "r1")),
            &ctx()
        ),
        Err(Refused::Superseded)
    );
    let fourth = with_replica(active(&a, 3, None), "seven", 4);
    let round = |n, artifact| Command::Replicate(replicate_cmd(&a, 3, n, artifact));
    let fifth = written(apply(Some(&fourth), &round(5, "eight"), &ctx()));
    let next = as_active(&fifth);
    assert_eq!((next.tenancy.as_str(), &next.owner), ("3", &a));
    assert_eq!(next.replica.as_ref().unwrap().round, 5);
    assert_eq!(held_artifacts(Some(&fifth)), ["eight"]);
    // Two captures of one round exist where the node restarted between them: the first holds.
    assert_eq!(
        apply(Some(&fourth), &round(4, "other"), &ctx()),
        Err(Refused::Stale)
    );
    assert_eq!(
        apply(Some(&fourth), &round(3, "other"), &ctx()),
        Err(Refused::Stale)
    );
    assert_eq!(
        apply(Some(&fourth), &round(4, "seven"), &ctx()),
        Ok(Decision::Replay)
    );
}

#[test]
fn a_restore_of_a_replica_names_the_owner_that_was_lost_and_its_tenancy() {
    let (a, b, c) = (node("a", 1), node("b", 2), node("c", 3));
    let replicated = with_replica(active(&a, 3, None), "seven", 4);
    let restore = |artifact: &str, tenancy, lost: Option<&NodeInstanceKey>| {
        let Command::Resume(resume) = resume_cmd(artifact, tenancy, &b, op(5)) else {
            unreachable!()
        };
        Command::Resume(Resume {
            replica_of: lost.cloned(),
            ..resume
        })
    };
    let mut lost = ctx();
    lost.owner_withdrawn = true;
    for command in [
        restore("seven", 3, None),
        restore("eight", 3, Some(&a)),
        restore("seven", 2, Some(&a)),
        restore("seven", 4, Some(&a)),
        restore("seven", 3, Some(&c)),
    ] {
        assert_eq!(
            apply(Some(&replicated), &command, &lost),
            Err(Refused::Superseded),
            "{command:?}"
        );
    }
    let pending = written(apply(
        Some(&replicated),
        &restore("seven", 3, Some(&a)),
        &lost,
    ));
    assert_eq!(as_active(&pending).pending.as_ref().unwrap().source, a);
    let reverted = written(apply(
        Some(&pending),
        &Command::Revert(settle(&b, 4, op(5))),
        &ctx(),
    ));
    let archive = as_archived(&reverted);
    assert_eq!(
        (archive.artifact_id.as_str(), &archive.source),
        ("seven", &a)
    );
}

/// A deterministic generator: a failure is reproduced from its seed.
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }

    fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        let n = self.below(all.len() as u64);
        &all[usize::try_from(n).unwrap()]
    }
}

/// One command of any kind: with the fields of `current`, so that it can apply, or drawn.
fn any_command(
    draw: &mut Draw,
    current: Option<&SandboxAnchor>,
    nodes: &[NodeInstanceKey],
) -> Command {
    let fits = draw.below(2) == 0;
    let artifacts = ["x", "y", "z"];
    let (mut owner, mut tenancy) = (draw.of(nodes).clone(), draw.below(4) as i64);
    let mut held = (*draw.of(&artifacts)).to_owned();
    let mut operation = op(u128::from(draw.below(3)));
    let mut expect = match draw.below(2) {
        0 => absent(),
        _ => AnchorExpectation::ActiveAnchorExpectation(ActiveAnchorExpectation {
            kind: active_anchor_expectation::Kind::Active,
            owner: owner.clone(),
            tenancy: tenancy.to_string(),
        }),
    };
    if fits {
        tenancy = current.map_or(0, tenancy_of);
        held = held_artifacts(current).pop().unwrap_or(held);
        match current {
            Some(SandboxAnchor::ActiveAnchor(a)) => {
                owner = a.owner.clone();
                operation = a.pending.as_ref().map_or(operation, |p| p.operation_id);
                expect = AnchorExpectation::ActiveAnchorExpectation(ActiveAnchorExpectation {
                    kind: active_anchor_expectation::Kind::Active,
                    owner: a.owner.clone(),
                    tenancy: a.tenancy.clone(),
                });
            }
            Some(SandboxAnchor::ArchivedAnchor(a)) => {
                expect = AnchorExpectation::ArchivedAnchorExpectation(ArchivedAnchorExpectation {
                    kind: archived_anchor_expectation::Kind::Archived,
                    artifact_id: a.artifact_id.clone(),
                    tenancy: a.tenancy.clone(),
                });
            }
            Some(SandboxAnchor::DeletedAnchor(_)) => {}
            None => expect = absent(),
        }
    }
    let resume = |target: &NodeInstanceKey, replica_of| {
        Command::Resume(Resume {
            expect_artifact_id: held.clone(),
            expect_tenancy: tenancy,
            target: target.clone(),
            operation_id: operation,
            lease_until: NOW + 60_000,
            replica_of,
            via_handoff: false,
        })
    };
    // A delete ends the history, so it is drawn less often than the others.
    match draw.below(29) {
        0..4 => archive_cmd(&owner, tenancy, draw.of(&artifacts)),
        4..8 => resume(draw.of(nodes), None),
        8..12 => Command::Revert(settle(&owner, tenancy, operation)),
        12..16 => Command::Confirm(settle(&owner, tenancy, operation)),
        16..20 => {
            let round = i64::try_from(draw.below(6)).unwrap();
            Command::Replicate(replicate_cmd(&owner, tenancy, round, draw.of(&artifacts)))
        }
        20..24 => Command::Release(Release {
            caller: owner,
            tenancy,
        }),
        24..28 => resume(draw.of(nodes), Some(owner)),
        _ => delete_cmd(expect, (draw.below(2) == 0).then_some(operation)),
    }
}

/// Over any history: a tenancy has one owner, it rises by one on a resume and never else, and
/// what a command does not name it does not move.
#[test]
fn over_any_history_two_owners_never_share_a_tenancy() {
    let nodes = [node("a", 1), node("b", 2), node("c", 3)];
    let mut applied = std::collections::BTreeMap::<&str, u32>::new();
    for seed in 0..4_000u64 {
        let mut draw = Draw(seed);
        // Of a sandbox that has no anchor, or of one that its birth node archived.
        let mut current = (seed % 2 == 0).then(|| archived(&nodes[0], 0, "x"));
        let mut owners = std::collections::BTreeMap::from([(0, nodes[0].clone())]);
        for step in 0..=draw.below(63) {
            let command = any_command(&mut draw, current.as_ref(), &nodes);
            let mut now = ctx();
            now.owner_withdrawn = draw.below(2) == 0;
            // The caller bears the tag where it is the birth node, as the store derives it.
            now.caller_bears_tag = match &command {
                Command::Archive(c) => c.caller == nodes[0],
                Command::Replicate(c) => c.caller == nodes[0],
                Command::Release(c) => c.caller == nodes[0],
                _ => false,
            };
            let what = format!("seed {seed}, step {step}: {command:?} at {current:?}");
            let next = match apply(current.as_ref(), &command, &now) {
                Ok(Decision::Write(next)) => next,
                Ok(Decision::Replay) | Err(_) => continue,
            };
            let kind = match &command {
                Command::Archive(_) => "archive",
                Command::Resume(r) if r.replica_of.is_some() => "restore of a replica",
                Command::Resume(_) => "resume",
                Command::Revert(_) => "revert",
                Command::Confirm(_) => "confirm",
                Command::Delete(_) => "delete",
                Command::Replicate(_) => "replicate",
                Command::Release(_) => "release",
            };
            *applied.entry(kind).or_default() += 1;
            assert!(
                !matches!(current, Some(SandboxAnchor::DeletedAnchor(_))),
                "a tombstone moved: {what}"
            );
            let held = current.as_ref().map_or(0, tenancy_of);
            let Some(next) = next else {
                let left = as_active(current.as_ref().unwrap());
                assert_eq!(kind, "release", "{what}");
                assert_eq!((held, left.replica.is_some()), (0, true), "{what}");
                current = None;
                continue;
            };
            let raised = i64::from(matches!(command, Command::Resume(_)));
            assert_eq!(tenancy_of(&next), held + raised, "{what}");
            if let SandboxAnchor::ActiveAnchor(a) = &next {
                let first = owners
                    .entry(held + raised)
                    .or_insert_with(|| a.owner.clone());
                assert_eq!(*first, a.owner, "a tenancy of two owners: {what}");
                assert!(a.pending.is_none() || a.replica.is_none(), "{what}");
            }
            if matches!(kind, "replicate" | "release" | "confirm")
                && let (Some(SandboxAnchor::ActiveAnchor(before)), SandboxAnchor::ActiveAnchor(a)) =
                    (&current, &next)
            {
                assert_eq!(before.owner, a.owner, "{what}");
            }
            current = Some(next);
        }
    }
    // The histories reach every kind of step many times, or they would prove nothing.
    assert_eq!(applied.len(), 8, "{applied:?}");
    assert!(applied.values().all(|n| *n > 100), "{applied:?}");
}
