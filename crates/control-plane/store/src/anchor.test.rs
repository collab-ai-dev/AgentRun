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
    let confirmed = written(apply(
        Some(&pending),
        &Command::Confirm(settle(&b, 1, op(1))),
        &ctx(),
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
