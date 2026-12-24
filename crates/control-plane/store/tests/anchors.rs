#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The anchors model: the seven anchor transitions under concurrent callers and lost replies.
//! Every command is sent again as a caller does when its answer was lost; the store must apply
//! it at most once, and the tenancy must rise only on a Resume, by one, and never be given twice.

mod support;

use std::collections::BTreeSet;
use std::sync::Arc;

use agentrun_cp_store::Refusal;
use agentrun_cp_store::backend::Lock;
use agentrun_cp_store::logic::{anchors, archives, artifacts};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{
    AnchorCommand, AnchorWrite, NodeInstanceKey, ReplicaCommitOutcome, ReplicaReleaseOutcome,
    SandboxAnchor, StoreArchiveCommit, StoreReplicaCommit, StoreReplicaRelease,
};
use parking_lot::Mutex;
use serde_json::{Value, json};
use support::*;

fn command(body: Value) -> AnchorCommand {
    boundary::from_value(body).unwrap()
}

fn put(
    h: &Harness,
    sandbox_id: &str,
    body: &Value,
) -> Result<AnchorWrite, agentrun_cp_store::StoreError> {
    let c = command(body.clone());
    let id = sandbox_id.to_owned();
    h.write(move |tx| anchors::put(tx, &id, &c))
}

fn read(h: &Harness, sandbox_id: &str) -> Option<SandboxAnchor> {
    let id = sandbox_id.to_owned();
    h.read(move |tx| anchors::load(tx, &id, Lock::None))
        .unwrap()
}

fn tenancy(anchor: &SandboxAnchor) -> u64 {
    match anchor {
        SandboxAnchor::ActiveAnchor(a) => a.tenancy.parse().unwrap(),
        SandboxAnchor::ArchivedAnchor(a) => a.tenancy.parse().unwrap(),
        SandboxAnchor::DeletedAnchor(a) => a.tenancy.parse().unwrap(),
    }
}

/// Registers nodes on the harness's own runtime-free path.
fn register_sync(h: &Harness, n: &NodeInstanceKey, tag: &str) {
    let record = boundary::from_value(node_record(n, tag)).unwrap();
    h.write(move |tx| agentrun_cp_store::logic::nodes::register(tx, &record))
        .unwrap();
}

fn commit_sync(h: &Harness, commit: &Commit, caller: &NodeInstanceKey) {
    let request: StoreArchiveCommit = boundary::from_value(commit.body(caller)).unwrap();
    let outcome = h.write(move |tx| archives::commit(tx, &request)).unwrap();
    assert_eq!(serde_json::to_value(outcome).unwrap(), "committed");
}

fn resume(
    artifact: &str,
    tenancy: u64,
    target: &NodeInstanceKey,
    op: agentrun_identity::Uuid,
) -> Value {
    json!({
        "command": "resume",
        "expect_artifact_id": artifact,
        "expect_tenancy": tenancy.to_string(),
        "target": node_json(target),
        "operation_id": op.to_string(),
        "lease_until": START_MS + 900_000
    })
}

fn settle(verb: &str, owner: &NodeInstanceKey, tenancy: u64, op: agentrun_identity::Uuid) -> Value {
    json!({"command": verb, "owner": node_json(owner), "tenancy": tenancy.to_string(), "operation_id": op.to_string()})
}

/// A deterministic generator: a test's interleaving is reproducible from its seed.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

#[test]
fn concurrent_resumes_give_each_tenancy_once_and_lost_replies_apply_at_most_once() {
    let h = Arc::new(Harness::new());
    let source = node("node-src", 1);
    register_sync(&h, &source, "tagsrc00");
    let sb = sandbox("tagsrc00", 1);
    let commit = Commit::new(&sb, 0, 1);
    commit_sync(&h, &commit, &source);
    let artifact = commit.artifact_id();
    for i in 0..6u128 {
        register_sync(
            &h,
            &node(&format!("node-{i}"), 10 + i),
            &format!("tagt000{i}"),
        );
    }
    let granted = Arc::new(Mutex::new(Vec::<u64>::new()));
    let threads: Vec<_> = (0..6u128)
        .map(|i| {
            let h = h.clone();
            let sb = sb.clone();
            let artifact = artifact.clone();
            let granted = granted.clone();
            std::thread::spawn(move || {
                let target = node(&format!("node-{i}"), 10 + i);
                let mut rng = Lcg(0x5eed + i as u64);
                for round in 0..25u128 {
                    let Some(SandboxAnchor::ArchivedAnchor(a)) = read(&h, &sb) else {
                        std::thread::yield_now();
                        continue;
                    };
                    let t: u64 = a.tenancy.parse().unwrap();
                    let operation = op(1_000 * i + round);
                    let body = resume(&artifact, t, &target, operation);
                    let first = put(&h, &sb, &body);
                    // The answer is lost: the caller sends the same command again.
                    let second = put(&h, &sb, &body);
                    let Ok(write) = first else {
                        let e = first.unwrap_err();
                        assert_eq!(e.refusal(), Some(Refusal::AnchorSuperseded), "{e:?}");
                        continue;
                    };
                    assert!(
                        write.replaced.is_some(),
                        "a first application replaces an anchor"
                    );
                    granted.lock().push(tenancy(&write.anchor));
                    match second {
                        Ok(again) => {
                            assert!(
                                again.replaced.is_none(),
                                "a lost reply is never applied twice"
                            );
                            assert_eq!(again.anchor, write.anchor);
                        }
                        Err(e) => assert_eq!(e.refusal(), Some(Refusal::AnchorSuperseded)),
                    }
                    let verb = if rng.below(4) == 0 {
                        "confirm"
                    } else {
                        "revert"
                    };
                    let settle_body = settle(verb, &target, t + 1, operation);
                    let settled = put(&h, &sb, &settle_body).unwrap();
                    // Its answer is lost too. Once a revert archived the checkpoint, another
                    // caller may resume before the replay arrives (the order "revert, resume,
                    // revert again"): the replay is then refused, and never applied twice.
                    match put(&h, &sb, &settle_body) {
                        Ok(replay) => {
                            assert!(replay.replaced.is_none());
                            assert_eq!(replay.anchor, settled.anchor);
                        }
                        Err(e) => {
                            assert_eq!(verb, "revert", "a confirmed run is the owner's alone");
                            assert_eq!(e.refusal(), Some(Refusal::AnchorSuperseded), "{e:?}");
                        }
                    }
                    if verb == "confirm" {
                        // The run is confirmed: archive it again from its new owner.
                        let next = Commit::new(&sb, t + 1, 100 + 1_000 * i + round);
                        let request: StoreArchiveCommit = boundary::from_value(next.body(&target))
                            .unwrap_or_else(|e| panic!("{e:?}"));
                        let outcome = h.write(move |tx| archives::commit(tx, &request)).unwrap();
                        let outcome = serde_json::to_value(outcome).unwrap();
                        assert!(
                            outcome == "committed" || outcome == "superseded",
                            "{outcome}"
                        );
                        if outcome == "committed" {
                            return Some(next.artifact_id());
                        }
                    }
                }
                None
            })
        })
        .collect();
    let mut rearchived = Vec::new();
    for t in threads {
        if let Some(a) = t.join().unwrap() {
            rearchived.push(a);
        }
    }
    let mut granted = granted.lock().clone();
    granted.sort_unstable();
    let unique: BTreeSet<u64> = granted.iter().copied().collect();
    assert_eq!(
        unique.len(),
        granted.len(),
        "a tenancy was given twice: {granted:?}"
    );
    if let Some(max) = granted.last() {
        assert_eq!(
            *max as usize,
            granted.len(),
            "tenancies rise by one: {granted:?}"
        );
    }
    let final_anchor = read(&h, &sb).unwrap();
    assert_eq!(tenancy(&final_anchor), granted.len() as u64);
    assert!(
        rearchived.len() <= 1,
        "only the first confirmed owner's archive can apply here"
    );
}

#[test]
fn every_transition_sent_again_after_a_lost_reply_is_a_replay() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let b = node("node-b", 2);
    register_sync(&h, &a, "tagaaaaa");
    register_sync(&h, &b, "tagbbbbb");

    // Replicate and Release.
    let sb = sandbox("tagaaaaa", 1);
    let round = |r: u64| -> StoreReplicaCommit {
        let artifact_id = checkpoint_id(&sb, 0, round_operation(&sb, 0, r));
        boundary::from_value(json!({
            "caller": node_json(&a),
            "commit": {
                "sandbox_id": sb, "tenancy": "0", "round": r,
                "artifact": archive_artifact(&artifact_id, round_operation(&sb, 0, r), &format!("rr{r}")),
                "resume_mode": "cold_boot", "restore_spec": restore_spec(), "expires_at": 1
            }
        }))
        .unwrap()
    };
    let replicate = round(1);
    let r1 = replicate.clone();
    assert_eq!(
        h.write(move |tx| archives::replica_commit(tx, &r1))
            .unwrap(),
        ReplicaCommitOutcome::Committed
    );
    let before = read(&h, &sb);
    let r1 = replicate.clone();
    assert_eq!(
        h.write(move |tx| archives::replica_commit(tx, &r1))
            .unwrap(),
        ReplicaCommitOutcome::Committed
    );
    assert_eq!(
        read(&h, &sb),
        before,
        "a replayed replica commit writes nothing"
    );
    let release: StoreReplicaRelease = boundary::from_value(
        json!({"caller": node_json(&a), "release": {"sandbox_id": sb, "tenancy": "0"}}),
    )
    .unwrap();
    let r = release.clone();
    assert_eq!(
        h.write(move |tx| archives::replica_release(tx, &r))
            .unwrap(),
        ReplicaReleaseOutcome::Released
    );
    let r = release.clone();
    assert_eq!(
        h.write(move |tx| archives::replica_release(tx, &r))
            .unwrap(),
        ReplicaReleaseOutcome::Released
    );
    assert_eq!(read(&h, &sb), None);
    // A late copy of the first round finds its record and writes nothing.
    let r1 = replicate.clone();
    assert_eq!(
        h.write(move |tx| archives::replica_commit(tx, &r1))
            .unwrap(),
        ReplicaCommitOutcome::Committed
    );
    assert_eq!(read(&h, &sb), None);

    // Archive, Resume, Revert, Resume, Confirm, Delete.
    let sb = sandbox("tagaaaaa", 2);
    let commit = Commit::new(&sb, 0, 7);
    commit_sync(&h, &commit, &a);
    let archived = read(&h, &sb);
    commit_sync(&h, &commit, &a);
    assert_eq!(read(&h, &sb), archived);
    let steps = [
        resume(&commit.artifact_id(), 0, &b, op(1)),
        settle("revert", &b, 1, op(1)),
        resume(&commit.artifact_id(), 1, &a, op(2)),
        settle("confirm", &a, 2, op(2)),
        json!({
            "command": "delete",
            "expect": {"kind": "active", "owner": node_json(&a), "tenancy": "2"},
            "reason": "killed", "operation_id": op(3).to_string(),
            "source": null, "restore_spec": null, "expires_at": 0
        }),
    ];
    for step in &steps {
        let first = put(&h, &sb, step).unwrap();
        assert!(first.replaced.is_some(), "{step}");
        let stored = read(&h, &sb);
        let again = put(&h, &sb, step).unwrap();
        assert!(again.replaced.is_none(), "{step}");
        assert_eq!(Some(again.anchor), stored, "{step}");
        assert_eq!(read(&h, &sb), stored, "a replay writes nothing: {step}");
    }
    // After the tombstone, every earlier step is refused rather than applied.
    for step in &steps[..4] {
        let e = put(&h, &sb, step).unwrap_err();
        assert_eq!(e.refusal(), Some(Refusal::Gone), "{step}");
    }
}

#[test]
fn random_command_sequences_keep_the_anchor_invariants() {
    for seed in 1..=12u64 {
        let h = Harness::new();
        let nodes: Vec<_> = (0..3u128)
            .map(|i| node(&format!("n{i}"), 100 + i))
            .collect();
        register_sync(&h, &nodes[0], "tagn0000");
        register_sync(&h, &nodes[1], "tagn1111");
        register_sync(&h, &nodes[2], "tagn2222");
        let sb = sandbox("tagn0000", u128::from(seed));
        let commit = Commit::new(&sb, 0, u128::from(seed));
        commit_sync(&h, &commit, &nodes[0]);
        let artifact = commit.artifact_id();
        let mut rng = Lcg(seed);
        let mut highest = 0u64;
        let mut sent: Vec<Value> = Vec::new();
        for step in 0..80u128 {
            let current = read(&h, &sb);
            let target = &nodes[rng.below(3) as usize];
            let t = current.as_ref().map_or(0, tenancy);
            let body = match rng.below(6) {
                0 | 1 => resume(&artifact, t.saturating_sub(rng.below(2)), target, op(step)),
                2 => settle("revert", target, t, op(rng.below(step as u64 + 1) as u128)),
                3 => settle("confirm", target, t, op(rng.below(step as u64 + 1) as u128)),
                4 if !sent.is_empty() => sent[rng.below(sent.len() as u64) as usize].clone(),
                _ => match &current {
                    Some(SandboxAnchor::ActiveAnchor(a)) if rng.below(8) == 0 => json!({
                        "command": "delete",
                        "expect": {"kind": "active", "owner": node_json(&a.owner), "tenancy": a.tenancy},
                        "reason": "expired", "operation_id": op(9_000 + step).to_string(),
                        "source": null, "restore_spec": null, "expires_at": 0
                    }),
                    _ => resume(&artifact, t, target, op(step)),
                },
            };
            sent.push(body.clone());
            let before = current.clone();
            match put(&h, &sb, &body) {
                Ok(write) => {
                    let after = read(&h, &sb).unwrap();
                    assert_eq!(write.anchor, after);
                    let t_after = tenancy(&after);
                    if write.replaced.is_none() {
                        assert_eq!(
                            Some(after.clone()),
                            before,
                            "seed {seed}: a replay changed the anchor"
                        );
                    } else if body["command"] == "resume" {
                        assert_eq!(
                            t_after,
                            t + 1,
                            "seed {seed}: a resume raises the tenancy by one"
                        );
                    } else {
                        assert_eq!(t_after, t, "seed {seed}: only a resume moves the tenancy");
                    }
                    assert!(t_after >= highest, "seed {seed}: the tenancy went down");
                    highest = highest.max(t_after);
                }
                Err(e) => {
                    let r = e.refusal();
                    assert!(
                        matches!(
                            r,
                            Some(
                                Refusal::AnchorSuperseded
                                    | Refusal::Gone
                                    | Refusal::LifecycleConflict
                            )
                        ),
                        "seed {seed}: {e:?}"
                    );
                    assert_eq!(read(&h, &sb), before, "seed {seed}: a refusal wrote");
                }
            }
            if let Some(SandboxAnchor::ArchivedAnchor(a)) = read(&h, &sb) {
                let held = h
                    .read(|tx| artifacts::load(tx, &a.artifact_id, Lock::None, false))
                    .unwrap()
                    .unwrap();
                assert_eq!(held.state, "ready", "seed {seed}");
                assert_eq!(held.record.manifest_digest, Some(a.manifest_digest.clone()));
                assert_eq!(held.record.recovery.unwrap().sandbox_id, sb, "seed {seed}");
            }
            if matches!(read(&h, &sb), Some(SandboxAnchor::DeletedAnchor(_))) {
                // A tombstone is terminal: nothing but its own replay is applied.
                let e = put(&h, &sb, &resume(&artifact, highest, target, op(99_999))).unwrap_err();
                assert_eq!(e.refusal(), Some(Refusal::Gone));
                break;
            }
        }
        // The archive's references follow the anchor: held once while it holds it.
        let id = artifact.clone();
        let refcount = h
            .read(move |tx| {
                agentrun_cp_store::logic::artifacts::load(tx, &id, Lock::None, false)
                    .map(|a| a.unwrap().record.refcount)
            })
            .unwrap();
        let held = match read(&h, &sb) {
            Some(SandboxAnchor::ArchivedAnchor(_)) => 1,
            Some(SandboxAnchor::ActiveAnchor(a)) if a.pending.is_some() => 1,
            _ => 0,
        };
        assert_eq!(refcount, held, "seed {seed}");
    }
}
