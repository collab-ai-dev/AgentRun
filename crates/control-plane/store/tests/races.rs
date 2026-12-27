#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Pairs of writes that meet on one row, many rounds of each with an order of its own. Every round
//! is judged by what is stored when both have ended. On SQLite the two run one after the other, so
//! what this can find is found on PostgreSQL.

mod support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_cp_store::StoreError;
use agentrun_cp_store::backend::{Cond, Lock, Select, Tx};
use agentrun_cp_store::error::{Refusal, Result};
use agentrun_cp_store::logic::{
    Pushed, anchors, archives, artifacts, condemnations, copies, network, nodes, operations,
    retention, templates, tenants, tenures,
};
use agentrun_cp_store::schema::Table;
use agentrun_identity::Uuid;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    AnchorCommand, AnchorPruneRequest, ArchiveAbandonOutcome, ArchiveCommitOutcome,
    CondemnationRecordRequest, InternalError, InternalErrorCode, NetworkPolicyDocument, NodeRecord,
    ObjectCopyRef, OperationFailureRequest, OperationLease, OperationLeaseRequest, OperationStatus,
    OriginMissingCopies, ReapLeaseClaim, SandboxAnchor, StoreWarmProfileSet,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use support::*;

/// The rounds of a pair: enough for both orders on a server that runs them together.
const ROUNDS: u128 = 24;

fn typed<T: DeserializeOwned>(body: Value) -> T {
    serde_json::from_value(body).unwrap()
}

/// Lets one side of round `round` go first, by an amount that differs from round to round.
fn stagger(round: u128, side: usize) {
    let steps = (round * 7 + side as u128 * 5) % 11;
    std::thread::sleep(Duration::from_micros(150 * u64::try_from(steps).unwrap()));
}

/// Whether a write lost its race: it was refused, and not for want of the database.
fn is_lost<T>(answer: &Result<T>) -> bool {
    matches!(answer, Err(e) if e.refusal().is_some())
}

fn registered(h: &Harness, id: &str, n: u128, tag: &str) {
    let record: NodeRecord = typed(node_record(&node(id, n), tag));
    h.write(|tx| nodes::register(tx, &record)).unwrap();
}

fn anchor(h: &Harness, sandbox_id: &str) -> Option<SandboxAnchor> {
    h.read(|tx| anchors::load(tx, sandbox_id, Lock::None))
        .unwrap()
}

/// What the store says of an artifact: its state and its references.
fn artifact(h: &Harness, id: &str) -> Option<(String, i64)> {
    let found = h.read(|tx| artifacts::load(tx, id, Lock::None, false));
    found
        .unwrap()
        .map(|a| (a.state, i64::try_from(a.record.refcount).unwrap()))
}

#[test]
fn a_tag_has_one_node_whoever_registers_first() {
    let h = Harness::new();
    for round in 0..ROUNDS {
        let tag = format!("tag{round:05}");
        let answers = h.race(4, |i, tx| {
            stagger(round, i);
            let id = format!("node-{round}-{i}");
            let record: NodeRecord = typed(node_record(&node(&id, i as u128 + 1), &tag));
            nodes::register(tx, &record)
        });
        let kept = answers.iter().filter(|answer| answer.is_ok()).count();
        assert_eq!(kept, 1, "{answers:?}");
        assert_eq!(answers.iter().filter(|a| is_lost(a)).count(), 3);
    }
}

#[test]
fn a_retirement_withdraws_its_own_incarnation_and_no_later_one() {
    let h = Harness::new();
    for round in 0..ROUNDS {
        let (id, tag) = (format!("node-{round}"), format!("tag{round:05}"));
        registered(&h, &id, 1, &tag);
        let later: NodeRecord = typed(node_record(&node(&id, 2), &tag));
        let answers = h.race(2, |i, tx| {
            stagger(round, i);
            if i == 0 {
                nodes::retire(tx, &id, &instance(1).to_string()).map(drop)
            } else {
                nodes::register(tx, &later).map(drop)
            }
        });
        assert!(answers.iter().all(Result::is_ok), "{answers:?}");
        let rows = h.read(nodes::snapshot).unwrap().nodes;
        let admitted: Vec<Uuid> = rows
            .iter()
            .filter(|n| n.instance.node_id == id && n.admitted)
            .map(|n| n.instance.instance_uid)
            .collect();
        assert_eq!(admitted, [instance(2)]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_operation_has_one_holder_and_one_end() {
    let h = Harness::new();
    for round in 1..=ROUNDS {
        toolkit_build(&h, round).await;
        let id = op(round);
        // The lease of the build runs out; two workers and a failure want it at once.
        h.clock.advance(61_000);
        let answers = h.race(3, |i, tx| {
            stagger(round, i);
            if i == 2 {
                let failure = OperationFailureRequest {
                    error: InternalError {
                        code: InternalErrorCode::AttemptExpired,
                        message: "late".to_owned(),
                        public_detail: None,
                        retryable: false,
                        request_id: id,
                    },
                    caller: None,
                };
                return operations::fail(tx, &id, &failure).map(|_| None);
            }
            let lease = OperationLeaseRequest {
                holder: format!("w-{i}"),
                ttl_secs: 30,
            };
            operations::lease(tx, &id, &lease).map(Some)
        });
        let granted =
            |a: &&Result<Option<OperationLease>>| matches!(a, Ok(Some(lease)) if lease.granted);
        let leases = answers[..2].iter().filter(granted).count();
        assert!(leases <= 1, "{answers:?}");
        assert!(answers[2].is_ok(), "{answers:?}");
        let stored = h
            .read(|tx| operations::load(tx, &id, Lock::None))
            .unwrap()
            .unwrap();
        assert_eq!(stored.view.status, OperationStatus::Failed);
        let kit = stored.view.artifact_stage.unwrap().artifact_id;
        let toolkit = h.read(|tx| artifacts::load(tx, &kit, Lock::None, false));
        let state = toolkit.unwrap().unwrap().toolkit_state;
        assert_eq!(serde_json::to_value(state).unwrap(), "failed");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn profiles_that_are_too_many_only_together_are_not_all_kept() {
    let h = Harness::new();
    for round in 0..4u32 {
        let tenant = tenant(&h, &format!("t{round}")).await;
        let set = |name: &str| -> StoreWarmProfileSet {
            typed(json!({
                "source": {"kind": "boot", "template": format!("{tenant}/{name}")},
                "count": 1, "budget": 1_000
            }))
        };
        let answers = h.race(12, |i, tx| {
            let name = format!("p{i}");
            tenants::put_profile(tx, &tenant, &name, &set(&name))
        });
        let kept = answers.iter().filter(|a| a.is_ok()).count();
        assert_eq!(kept, 8, "{answers:?}");
        let stored = h
            .read(|tx| {
                let own = [Cond::Eq("tenant_id", tenant.as_str().into())];
                tx.count(Table::WarmProfiles, &own)
            })
            .unwrap();
        assert_eq!(stored, 8);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_two_holders_let_go_of_an_artifact_and_one_releases_it() {
    let h = Harness::new();
    for round in 1..=ROUNDS {
        let id = ready_startup(&h, TENANT, round).await;
        let holder = |i: usize| format!("anchor:{round}-{i}");
        h.write(|tx| {
            for i in 0..2 {
                artifacts::add_ref(tx, &id, &holder(i), artifacts::refs::ANCHOR)?;
            }
            Ok(())
        })
        .unwrap();
        let released = h.race(2, |i, tx| {
            stagger(round, i);
            artifacts::drop_ref(tx, &id, &holder(i))?;
            artifacts::release_if_unreferenced(tx, &id)
        });
        let released: Vec<bool> = released.into_iter().map(Result::unwrap).collect();
        assert_eq!(released.iter().filter(|r| **r).count(), 1, "{released:?}");
        assert_eq!(artifact(&h, &id), Some(("deleting".to_owned(), 0)));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_child_is_ready_only_while_its_parent_is() {
    let h = Harness::new();
    let source = node("node-a", 1);
    for round in 1..=ROUNDS {
        let parent = ready_startup(&h, TENANT, 2 * round).await;
        let child = template_artifact(TENANT, 0x800 + round);
        let operation = op(2 * round + 1);
        let mut staged = stage(&child, operation, "snapshot");
        staged["parent_id"] = json!(parent);
        let (staged, sealed) = (typed(staged), typed(seal(operation, &source)));
        let mut body = ready(&child, operation, &format!("child-{round}"));
        let held = h.read(|tx| artifacts::load(tx, &parent, Lock::None, false));
        let of_parent = held.unwrap().unwrap().record.manifest_digest.unwrap();
        body["manifest"]["parent"] = json!(of_parent.trim_start_matches("sha256:"));
        let digest = artifacts::manifest_digest(&typed(body["manifest"].clone())).unwrap();
        body["manifest_digest"] = json!(digest);
        let ready_request = typed(body);
        h.write(|tx| {
            artifacts::stage(tx, &staged, Pushed::default())?;
            artifacts::seal(tx, &child, &sealed)
        })
        .unwrap();
        let answers = h.race(2, |i, tx| {
            stagger(round, i);
            if i == 0 {
                artifacts::ready(tx, &child, &ready_request).map(drop)
            } else {
                artifacts::delete(tx, &parent, TENANT).map(drop)
            }
        });
        let won = answers.iter().filter(|a| a.is_ok()).count();
        assert_eq!(
            (won, answers.iter().filter(|a| is_lost(a)).count()),
            (1, 1),
            "{answers:?}"
        );
        let (parent, child) = (
            artifact(&h, &parent).unwrap(),
            artifact(&h, &child).unwrap(),
        );
        if answers[0].is_ok() {
            assert_eq!(
                (parent.0.as_str(), parent.1, child.0.as_str()),
                ("ready", 1, "ready")
            );
        } else {
            assert_eq!(
                (parent.0.as_str(), child.0.as_str()),
                ("deleting", "sealed")
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_version_of_a_policy_says_one_thing() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let documents = ["203.0.113.0/24", "198.51.100.0/24"].map(policy_document);
    let documents = documents.map(typed::<NetworkPolicyDocument>);
    for round in 0..ROUNDS {
        let version = format!("v{round}");
        let answers = h.race(4, |i, tx| {
            stagger(round, i);
            network::publish(tx, &t, "p", &version, &documents[i % 2])
                .map(|r| r.metadata.content_digest)
        });
        let stored = h
            .read(|tx| network::read(tx, &t, "p", &version))
            .unwrap()
            .metadata
            .content_digest;
        for (i, answer) in answers.iter().enumerate() {
            let own = network::digest_of(&documents[i % 2]).unwrap();
            match answer {
                Ok(digest) => assert_eq!((digest, &own), (&stored, &stored)),
                Err(_) => assert!(is_lost(answer) && own != stored, "{answer:?}"),
            }
        }
    }
}

#[test]
fn an_archive_is_committed_or_given_up() {
    let h = Harness::new();
    registered(&h, "node-a", 1, "tagaaaaa");
    let owner = node("node-a", 1);
    for round in 1..=ROUNDS {
        let sandbox_id = sandbox("tagaaaaa", round);
        let commit = Commit::new(&sandbox_id, 0, round);
        let (body, abandon) = (typed(commit.body(&owner)), typed(commit.abandon(&owner)));
        let committed = AtomicBool::new(false);
        let answers = h.race(2, |i, tx| {
            stagger(round, i);
            if i == 0 {
                let outcome = archives::commit(tx, &body)?;
                let is = outcome == ArchiveCommitOutcome::Committed;
                committed.store(is, Ordering::SeqCst);
                return Ok(is);
            }
            archives::abandon(tx, &abandon).map(|o| o == ArchiveAbandonOutcome::Abandoned)
        });
        let [commit_won, abandon_won] = [0, 1].map(|i| *answers[i].as_ref().unwrap());
        assert_ne!(commit_won, abandon_won, "round {round}");
        let anchored = anchor(&h, &sandbox_id).is_some();
        let of = artifact(&h, &commit.artifact_id());
        assert_eq!(
            (anchored, of.is_some_and(|a| a.0 == "ready")),
            (commit_won, commit_won)
        );
    }
}

/// Two kills of a sandbox that never moved both find no anchor, and one writes it. The other is
/// told that the sandbox is gone, and not to ask again.
#[test]
fn a_sandbox_with_no_anchor_is_killed_once() {
    let h = Harness::new();
    for round in 1..=ROUNDS {
        let sandbox_id = sandbox("tagaaaaa", round);
        let kills: [AnchorCommand; 2] = [0, 1].map(|side| {
            typed(json!({
                "command": "delete", "expect": {"kind": "absent"}, "reason": "killed",
                "operation_id": op(2 * round + side).to_string(), "source": null,
                "restore_spec": null, "expires_at": START_MS, "node_fence": null
            }))
        });
        let answers = h.race(2, |i, tx| {
            stagger(round, i);
            anchors::put(tx, &sandbox_id, &kills[i])
        });
        let won: Vec<_> = (0..2).filter(|i| answers[*i].is_ok()).collect();
        assert_eq!(won.len(), 1, "round {round}: {answers:?}");
        let lost = answers[1 - won[0]].as_ref().unwrap_err();
        assert_eq!(lost.refusal(), Some(Refusal::Gone), "round {round}: {lost}");
        assert!(!lost.retryable());
        let Some(SandboxAnchor::DeletedAnchor(kept)) = anchor(&h, &sandbox_id) else {
            panic!("a kill was committed");
        };
        assert_eq!(kept.operation_id, Some(op(2 * round + won[0] as u128)));
    }
}

#[test]
fn an_archived_sandbox_is_resumed_or_deleted() {
    let h = Harness::new();
    registered(&h, "node-a", 1, "tagaaaaa");
    registered(&h, "node-b", 2, "tagbbbbb");
    let (owner, target) = (node("node-a", 1), node("node-b", 2));
    for round in 1..=ROUNDS {
        let sandbox_id = sandbox("tagaaaaa", round);
        let commit = Commit::new(&sandbox_id, 0, round);
        let body = typed(commit.body(&owner));
        h.write(|tx| archives::commit(tx, &body)).unwrap();
        let Some(SandboxAnchor::ArchivedAnchor(held)) = anchor(&h, &sandbox_id) else {
            panic!("the archive was committed");
        };
        let resume: AnchorCommand = typed(json!({
            "command": "resume", "expect_artifact_id": commit.artifact_id(),
            "expect_tenancy": held.tenancy, "target": node_json(&target),
            "operation_id": op(round).to_string(), "lease_until": START_MS + 900_000
        }));
        let delete: AnchorCommand = typed(json!({
            "command": "delete",
            "expect": {"kind": "archived", "artifact_id": commit.artifact_id(), "tenancy": held.tenancy},
            "reason": "killed", "operation_id": op(1_000 + round).to_string(), "source": null,
            "restore_spec": null, "expires_at": START_MS + 86_400_000, "node_fence": null
        }));
        let answers = h.race(2, |i, tx| {
            stagger(round, i);
            anchors::put(tx, &sandbox_id, if i == 0 { &resume } else { &delete })
        });
        let won: Vec<bool> = answers.iter().map(Result::is_ok).collect();
        assert_eq!(won.iter().filter(|w| **w).count(), 1, "{answers:?}");
        let (after, of) = (anchor(&h, &sandbox_id), artifact(&h, &commit.artifact_id()));
        let state = of.unwrap().0;
        match after.unwrap() {
            SandboxAnchor::ActiveAnchor(_) => assert!(won[0] && state == "ready"),
            SandboxAnchor::DeletedAnchor(_) => assert!(won[1] && state == "deleting"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn an_origin_has_one_unfinished_condemnation_whoever_records_it() {
    let h = Harness::new();
    let claim = ReapLeaseClaim::new("c1".to_owned(), 300);
    let name = "collector:o1";
    let fence = h
        .write(|tx| tenures::claim(tx, name, &claim))
        .unwrap()
        .fence;
    for round in 1..=u64::try_from(ROUNDS).unwrap() {
        // The second is the same call, sent again before the first was answered, or another list.
        let request = |i: usize| -> CondemnationRecordRequest {
            let object = digest(&format!("{round}-{}", i % 2));
            typed(json!({
                "holder": "c1", "fence": fence, "mode": "enforce", "listed_at": round,
                "candidates": [{"key": format!("blobs/{object}"), "copies": [copy(&object)]}]
            }))
        };
        let answers = h.race(4, |i, tx| {
            stagger(u128::from(round), i);
            condemnations::record(tx, "o1", &request(i))
        });
        let ids: Vec<u64> = answers
            .iter()
            .filter_map(|a| a.as_ref().ok().map(|c| c.condemnation_id))
            .collect();
        assert!(!ids.is_empty(), "{answers:?}");
        assert!(ids.iter().all(|id| *id == ids[0]), "{answers:?}");
        assert!(
            answers.iter().all(|a| a.is_ok() || is_lost(a)),
            "{answers:?}"
        );
        let list = h.read(|tx| condemnations::list(tx, "o1")).unwrap();
        let open = list
            .condemnations
            .iter()
            .filter(|c| c.purged_at.is_none())
            .count();
        assert_eq!(open, 1);
        // It is given up, for the next round.
        let id = i64::try_from(ids[0]).unwrap();
        let purge = typed(json!({"holder": "c1", "fence": fence, "deleted": false}));
        h.write(|tx| condemnations::purge(tx, "o1", id, &purge))
            .unwrap();
    }
}

#[test]
fn a_copy_is_bound_or_found_lost_and_two_reports_are_one_loss() {
    let h = Harness::new();
    for round in 0..ROUNDS {
        // Two objects, named by the reports in the order that is not the one of the records.
        let names = [digest(&format!("a-{round}")), digest(&format!("b-{round}"))];
        let refs = |new: bool| -> Vec<ObjectCopyRef> {
            let of = |name: &String| ObjectCopyRef {
                name: name.clone(),
                copy: copy(name),
                new: Some(new),
            };
            names.iter().map(of).collect()
        };
        h.write(|tx| copies::bind(tx, "o1", &refs(true), None, "first"))
            .unwrap();
        let keys = names
            .iter()
            .rev()
            .map(|name| format!("objects/{name}.{}", copy(name)));
        let missing = OriginMissingCopies::new(keys.collect());
        let answers = h.race(4, |i, tx| {
            stagger(round, i);
            if i % 2 == 0 {
                copies::lose(tx, "o1", &missing).map(|a| a.lost)
            } else {
                copies::bind(tx, "o1", &refs(false), None, "second").map(|()| 0)
            }
        });
        let mut lost: Vec<u64> = [&answers[0], &answers[2]]
            .map(|a| *a.as_ref().unwrap())
            .to_vec();
        lost.sort_unstable();
        assert_eq!(lost, [0, 2]);
        for bound in [&answers[1], &answers[3]] {
            assert!(
                matches!(bound, Ok(0) | Err(StoreError::StaleCopies { .. })),
                "{bound:?}"
            );
        }
        let late = h.write(|tx| copies::bind(tx, "o1", &refs(false), None, "late"));
        assert!(
            matches!(late, Err(StoreError::StaleCopies { .. })),
            "{late:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn prunes_at_once_remove_each_row_once_and_wait_for_none() {
    let h = Harness::new();
    for n in 1..=120u128 {
        let failure = json!({"error": {
            "code": "attempt_expired", "message": "late", "retryable": false,
            "request_id": op(n).to_string()
        }});
        let create = create_operation(op(n), TENANT, &format!("k{n}"), "a");
        let path = "/internal/v1/operations";
        h.post(path, API, create).await.expect(201);
        h.post(&format!("{path}/{}/failure", op(n)), ADMIN, failure)
            .await
            .expect(200);
    }
    h.clock.advance(operations::RETENTION_MS + 1);
    let request: AnchorPruneRequest = typed(json!({"retention_secs": 86_400, "limit": 50}));
    let left = || {
        let all = Select::from(Table::Operations);
        h.read(|tx| tx.count(Table::Operations, &all.filter))
            .unwrap()
    };
    for _ in 0..4 {
        let answers = h.race(4, |_, tx: &mut dyn Tx| retention::prune(tx, &request));
        for answer in answers {
            // One that met the rows of another may run again, and never fails.
            assert!(
                !matches!(answer, Err(StoreError::TimedOut { .. })),
                "{answer:?}"
            );
            answer.unwrap();
        }
    }
    assert_eq!(left(), 0);
}

#[test]
fn a_watcher_beside_four_writers_misses_no_last_row() {
    let h = Harness::new();
    let (writers, writes) = (4u128, 40u128);
    let of = |w: u128, n: u128| -> NodeRecord {
        let mut record = node_record(&node(&format!("node-{w}"), 1), &format!("tag{w:05}"));
        record["fact_address"] = json!(format!("node-{w}.cell:{}", 3_000 + n));
        typed(record)
    };
    let done = AtomicUsize::new(0);
    let first = h.read(nodes::snapshot).unwrap();
    let mut mark = FeedMark::new(first.epoch, first.revision);
    let mut rows = BTreeMap::new();
    std::thread::scope(|scope| {
        for w in 0..writers {
            let (h, done, of) = (&h, &done, &of);
            scope.spawn(move || {
                for n in 0..writes {
                    // A transaction that began first may commit last.
                    h.write(|tx| {
                        let stored = nodes::register(tx, &of(w, n));
                        stagger(n, usize::try_from(w).unwrap());
                        stored
                    })
                    .unwrap();
                }
                done.fetch_add(1, Ordering::SeqCst);
            });
        }
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let ended = done.load(Ordering::SeqCst) == usize::try_from(writers).unwrap();
            let page = h.read(|tx| nodes::watch(tx, &mark, 3)).unwrap();
            assert!(!page.reset && page.current_revision >= mark.revision);
            for event in &page.events {
                rows.insert(event.node.instance.node_id.clone(), event.node.clone());
            }
            mark = FeedMark::new(page.epoch, page.current_revision);
            // Another transaction of the server may hold the feed back for a while.
            let last = |w: u128| of(w, writes - 1).fact_address;
            let has = |w| rows.get(&format!("node-{w}")).map(|n| &n.fact_address) == Some(&last(w));
            if ended && (0..writers).all(has) {
                break;
            }
            assert!(Instant::now() < until, "a last row never came: {rows:?}");
        }
    });
}

#[test]
fn a_row_that_is_held_too_long_is_given_up_once() {
    let h = Harness::new();
    if h.race_is_serial() {
        return;
    }
    let record: NodeRecord = typed(node_record(&node("node-a", 1), "tagaaaaa"));
    h.write(|tx| nodes::register(tx, &record)).unwrap();
    let runs = AtomicUsize::new(0);
    let locked = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            h.write(|tx| {
                nodes::register(tx, &record)?;
                locked.wait();
                std::thread::sleep(Duration::from_secs(8));
                Ok(())
            })
            .unwrap();
        });
        locked.wait();
        let began = Instant::now();
        let waited = h.write(|tx| {
            runs.fetch_add(1, Ordering::SeqCst);
            nodes::register(tx, &record)
        });
        assert!(
            matches!(waited, Err(StoreError::TimedOut { .. })),
            "{waited:?}"
        );
        assert!(
            (4..8).contains(&began.elapsed().as_secs()),
            "{:?}",
            began.elapsed()
        );
    });
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

/// A new version, a checkpoint for the version before it and a delete of that version all take
/// the name's row first, so that none waits for another in a circle.
/// The end of a build past its deadline meets the worker that has its version start from its
/// checkpoint: the operation ends as what the store holds then says.
#[tokio::test(flavor = "multi_thread")]
async fn a_build_ends_as_failed_or_has_its_version() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let base = template_artifact(&t, 1);
    let version = typed(registration(&t, "base", &base, "o1"));
    h.write(|tx| templates::register(tx, &version)).unwrap();
    let mut ends = BTreeMap::new();
    for round in 1..=ROUNDS {
        let id = op(round);
        let is_publication = round % 2 == 0;
        let checkpoint = if is_publication {
            made_by_a_publication(&h, &t, round).await
        } else {
            made_by_a_build(&h, &t, &base, round).await
        };
        let made = version_of(&t, round);
        let mut next = registration(&t, "next", &made, "o1");
        next["startup"] = startup_record(&t, &made, &checkpoint)["startup"].clone();
        next["startup"]["tools_drive_digest"] = json!(digest(TOOLS));
        let next = typed(next);
        let record = typed(startup_record(&t, &base, &checkpoint));
        let answers = h.race(2, |i, tx| {
            stagger(round, i);
            if i == 0 {
                let failure = OperationFailureRequest {
                    error: InternalError {
                        code: InternalErrorCode::AttemptExpired,
                        message: "late".to_owned(),
                        public_detail: None,
                        retryable: false,
                        request_id: id,
                    },
                    caller: None,
                };
                operations::fail(tx, &id, &failure).map(drop)
            } else if is_publication {
                templates::register(tx, &next).map(drop)
            } else {
                templates::record_startup(tx, &record).map(drop)
            }
        });
        assert!(answers[0].is_ok(), "{answers:?}");
        let ended = h.read(|tx| operations::get(tx, &id)).unwrap();
        let named = if is_publication { &made } else { &base };
        let starts = h
            .read(|tx| templates::starting_from(tx, named, &checkpoint))
            .unwrap()
            .is_some();
        let state = artifact(&h, &checkpoint).unwrap();
        match ended.status {
            OperationStatus::Completed => {
                assert!(answers[1].is_ok() && starts, "{answers:?}");
                assert_eq!(state, ("ready".to_owned(), 1));
            }
            _ => {
                assert!(is_lost(&answers[1]) && !starts, "{answers:?}");
                assert_eq!(state, ("deleting".to_owned(), 0));
                let left = h.read(|tx| artifacts::load(tx, &made, Lock::None, false));
                assert!(left.unwrap().is_none());
            }
        }
        *ends.entry(format!("{:?}", ended.status)).or_insert(0) += 1;
    }
    eprintln!("a build's end against its version: {ends:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_versions_of_a_name_are_written_from_three_sides() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let register = |n: u128| typed(registration(&t, "base", &template_artifact(&t, n), "o1"));
    let first = register(0x500);
    h.write(|tx| templates::register(tx, &first)).unwrap();
    for round in 1..=ROUNDS {
        let before = template_artifact(&t, 0x500 + round - 1);
        let startup = ready_startup(&h, &t, round).await;
        let (next, record) = (
            register(0x500 + round),
            typed(startup_record(&t, &before, &startup)),
        );
        let version = i64::try_from(round).unwrap();
        let answers = h.race(3, |i, tx| {
            stagger(round, i);
            match i {
                0 => templates::register(tx, &next).map(drop),
                1 => templates::record_startup(tx, &record).map(drop),
                _ => templates::delete(tx, &t, "base", version).map(drop),
            }
        });
        assert!(answers[0].is_ok(), "{answers:?}");
        for answer in &answers[1..] {
            assert!(answer.is_ok() || is_lost(answer), "{answers:?}");
        }
        // The version is gone with its checkpoint's hold, or both stand.
        let is_held = artifact(&h, &startup).unwrap().1 > 0;
        let versions = h
            .read(|tx| {
                tx.count(
                    Table::TemplateStartups,
                    &[Cond::Eq("version", version.into())],
                )
            })
            .unwrap();
        assert!(!is_held || versions == 1, "{answers:?}");
        assert!(answers[2].is_err() || versions == 0, "{answers:?}");
    }
}
