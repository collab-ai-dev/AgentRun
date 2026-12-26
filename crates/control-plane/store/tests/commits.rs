//! What a node's commit may touch: the operation it names is its own, or nothing is written.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use agentrun_cp_store::backend::{Cond, Row, Select, Value as Cell};
use agentrun_cp_store::error::{Refusal, StoreError};
use agentrun_cp_store::logic::{archives, artifacts, copies as stored_copies};
use agentrun_cp_store::schema::Table;
use agentrun_internal_api::models::{ArchiveCommitOutcome, StoreArchiveCommit};
use serde_json::{Value, json};
use support::*;

const COMMITS: &str = "/internal/v1/archives/commits";
const HANDOFFS: &str = "/internal/v1/archives/handoffs";

async fn operation(h: &Harness, id: agentrun_identity::Uuid) -> Value {
    h.get(&format!("/internal/v1/operations/{id}"), API)
        .await
        .expect(200)
        .clone()
}

/// The sandbox's anchor, null where it has none.
async fn anchor(h: &Harness, sandbox_id: &str) -> Value {
    let answer = h
        .get(&format!("/internal/v1/anchors/{sandbox_id}"), API)
        .await;
    match answer.status.as_u16() {
        404 => Value::Null,
        _ => answer.expect(200).clone(),
    }
}

#[tokio::test]
async fn a_commit_ends_only_the_pause_of_its_own_sandbox() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    // Another tenant's fork, another sandbox's pause, and a fork of the sandbox itself.
    let fork = create_operation(op(1), "tenant02", "fork", "f");
    let mut pause = operation_of("pause", op(2), TENANT, "pause", "p");
    pause["sandbox_id"] = json!(sandbox("tagaaaaa", 2));
    let mut own_fork = create_operation(op(3), TENANT, "own", "o");
    own_fork["sandbox_id"] = json!(sb);
    for create in [fork, pause, own_fork] {
        h.post("/internal/v1/operations", API, create)
            .await
            .expect(201);
    }
    let before = anchor(&h, &sb).await;
    for other in [op(1), op(2), op(3)] {
        let mut commit = Commit::new(&sb, 0, 1);
        commit.operation = Some(other);
        // The repeat of a refused commit is refused the same way.
        for _ in 0..2 {
            h.post(COMMITS, API, commit.body(&a))
                .await
                .refused(400, "invalid_request");
        }
        assert_eq!(operation(&h, other).await["status"], "accepted");
        assert_eq!(anchor(&h, &sb).await, before);
    }
    // An operation that ended long ago and was dropped does not hold the sandbox's data back.
    let mut commit = Commit::new(&sb, 0, 1);
    commit.operation = Some(op(9));
    let answer = h.post(COMMITS, API, commit.body(&a)).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
    assert_eq!(anchor(&h, &sb).await["state"], "archived");
}

#[tokio::test]
async fn a_handoff_moves_its_sandbox_only_where_its_migration_says() {
    let h = Harness::new();
    let (a, b, c) = (node("node-a", 1), node("node-b", 2), node("node-c", 3));
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    register(&h, &c, "tagccccc").await;
    let sb = sandbox("tagaaaaa", 1);
    let other = sandbox("tagaaaaa", 2);
    for (n, sandbox_id) in [(40, &sb), (41, &other)] {
        h.post(
            "/internal/v1/operations",
            API,
            create_migration(op(n), sandbox_id, &b),
        )
        .await
        .expect(201);
    }
    let commit = Commit::new(&sb, 0, 1);
    let own = handoff_body(&commit, &a, &b, op(40));
    let changed = |path: &str, value: Value| {
        let mut body = own.clone();
        *body["request"].pointer_mut(path).unwrap() = value;
        body
    };
    let refused = [
        ("another target", handoff_body(&commit, &a, &c, op(40))),
        ("another sandbox", handoff_body(&commit, &a, &b, op(41))),
        (
            "a commit's own operation",
            changed("/commit/operation_id", json!(op(40).to_string())),
        ),
        (
            "a window within the lease",
            changed("/handoff/retry_window_secs", json!(120)),
        ),
        (
            "a stranger as a holder",
            changed("/peers/holders", json!([node_json(&a), node_json(&c)])),
        ),
        ("no holder", changed("/peers/holders", json!([]))),
        (
            "a holder twice",
            changed("/peers/holders", json!([node_json(&a), node_json(&a)])),
        ),
        ("one attempt", changed("/handoff/retry_attempts", json!(1))),
        (
            "holders without the source",
            changed("/peers/holders", json!([node_json(&b)])),
        ),
    ];
    let before = anchor(&h, &sb).await;
    for (what, body) in refused {
        let answer = h.post(HANDOFFS, API, body).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
        assert_eq!(anchor(&h, &sb).await, before, "{what}");
        assert_eq!(operation(&h, op(40)).await["status"], "accepted", "{what}");
    }
    // The source alone is enough: the target fetches the closure from it.
    let alone = changed("/peers/holders", json!([node_json(&a)]));
    let answer = h.post(HANDOFFS, API, alone).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
}

/// A commit of `sandbox_id` whose closure is `objects`, each with a copy it stored.
fn commit_of(sandbox_id: &str, n: u128, objects: &[String]) -> StoreArchiveCommit {
    let mut commit = Commit::new(sandbox_id, 0, n).body(&node("node-a", 1));
    let artifact = &mut commit["commit"]["artifact"];
    let blob = |(i, name): (usize, &String)| {
        let hex = name.strip_prefix("sha256:").unwrap();
        json!({"name": format!("b{i}"), "digest": hex, "size": 1, "media_type": "m"})
    };
    artifact["manifest"]["blobs"] = objects.iter().enumerate().map(blob).collect();
    let manifest = serde_json::from_value(artifact["manifest"].clone()).unwrap();
    artifact["manifest_digest"] = json!(artifacts::manifest_digest(&manifest).unwrap());
    artifact["object_digests"] = json!(objects);
    artifact["object_count"] = json!(objects.len());
    artifact["copies"] = copies(objects);
    serde_json::from_value(commit).unwrap()
}

/// An artifact of `tenant` that reaches `names`, made as a copy of the first artifact there is.
fn holder(h: &Harness, id: &str, tenant: &str, names: &[String]) {
    h.write(|tx| {
        let first = tx.select(&Select::from(Table::Artifacts).limit(1))?;
        let mut row = first[0].clone();
        row.set("artifact_id", id)?;
        row.set("tenant_id", tenant)?;
        tx.insert_new(&row)?;
        let stored = serde_json::from_value::<Vec<_>>(copies(names)).unwrap();
        stored_copies::bind(tx, "o1", &stored, None, id)?;
        artifacts::index_reach(tx, id, names.iter().cloned())
    })
    .unwrap();
}

fn grant(id: &str, reader: &str) -> Row {
    let values = vec![Cell::text(id), Cell::text(reader)];
    Row::new(Table::ArtifactGrants, values).unwrap()
}

fn uuid_of(n: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(n.to_be_bytes())
}

/// Who may name an object: its owner, whoever it was granted to, everybody where it is
/// published, and anybody where nobody holds it.
#[tokio::test]
async fn an_object_is_named_by_who_may_read_an_artifact_that_holds_it() {
    let h = Harness::new();
    register(&h, &node("node-a", 1), "tagaaaaa").await;
    let sandboxes: Vec<_> = (1..=9).map(|n| sandbox("tagaaaaa", n)).collect();
    // A commit that reuses the copies there are, or that brings its own of them.
    let send = |n: usize, objects: &[String], own: bool| {
        let mut commit = commit_of(&sandboxes[n], n as u128 + 1, objects);
        for entry in commit.commit.artifact.copies.iter_mut().flatten() {
            entry.new = Some(own);
            if own && n > 0 {
                entry.copy = copy(&format!("{}-{n}", entry.name));
            }
        }
        h.write(move |tx| archives::commit(tx, &commit))
    };
    let commit = |n: usize, objects: &[String]| send(n, objects, false);
    let untold = |refused: StoreError, name: &str| {
        let StoreError::StaleCopies { objects, .. } = refused else {
            panic!("{refused}");
        };
        assert_eq!(objects, [digest(name)]);
    };
    send(0, &[digest("first")], true).unwrap();
    let foreign = |n: u128| format!("art1-tenant02-{}", uuid_of(n));
    holder(&h, &foreign(1), "tenant02", &[digest("theirs")]);
    holder(&h, &foreign(2), "tenant02", &[digest("granted")]);
    h.write(|tx| tx.insert(&grant(&foreign(2), TENANT)))
        .unwrap();
    let published = format!("art1-pub-tenant02-{}", uuid_of(3));
    holder(&h, &published, "tenant02", &[digest("published")]);
    // The tenant whose ID is a part of another's holds nothing for it.
    let longer = format!("art1-{TENANT}x-{}", uuid_of(4));
    holder(&h, &longer, "tenant01x", &[digest("longer")]);
    for (n, seed) in ["first", "granted", "published"].into_iter().enumerate() {
        let outcome = commit(n + 1, &[digest(seed)]).unwrap();
        assert_eq!(outcome, ArchiveCommitOutcome::Committed, "{seed}");
    }
    for seed in ["theirs", "longer"] {
        // As a copy that is taken: its node stores one of its own, and learns nothing else.
        untold(
            commit(5, &[digest("first"), digest(seed)]).unwrap_err(),
            seed,
        );
    }
    let outcome = send(6, &[digest("longer")], true).unwrap();
    assert_eq!(outcome, ArchiveCommitOutcome::Committed, "its own copy");
    // A name that comes without a copy is no proof of anything.
    let mut bare = commit_of(&sandboxes[7], 8, &[digest("theirs")]);
    bare.commit.artifact.copies = None;
    let refused = h.write(move |tx| archives::commit(tx, &bare)).unwrap_err();
    assert_eq!(refused.refusal(), Some(Refusal::Forbidden));
    assert!(refused.to_string().contains(&digest("theirs")), "{refused}");
    // Its own artifact beside the other's makes it readable again.
    let own = format!("art1-{TENANT}-{}", uuid_of(5));
    holder(&h, &own, TENANT, &[digest("theirs")]);
    commit(5, &[digest("theirs")]).unwrap();
    // A grant taken back: a commit that is done stays done, and a new one is refused.
    h.write(|tx| tx.delete(Table::ArtifactGrants, &grant(&foreign(2), TENANT).key()))
        .unwrap();
    // (Its checkpoint from before the grant went holds the object: take that away too.)
    h.write(|tx| {
        let name = Cond::Eq("digest", Cell::text(digest("granted")));
        let own = Cond::Ne("artifact_id", Cell::text(foreign(2)));
        tx.delete_where(Table::ArtifactBlobs, &[name, own])
    })
    .unwrap();
    let again = commit(2, &[digest("granted")]).unwrap();
    assert_eq!(again, ArchiveCommitOutcome::Committed, "a repeat");
    untold(commit(8, &[digest("granted")]).unwrap_err(), "granted");
}

/// A commit's round trips do not grow with the objects it names, nor its work with the artifacts
/// that hold them.
#[tokio::test]
async fn a_commit_costs_the_same_statements_whatever_it_names() {
    let h = Harness::new();
    register(&h, &node("node-a", 1), "tagaaaaa").await;
    let run = |n: u128, objects: &[String]| {
        let sandbox = sandbox("tagaaaaa", n);
        let commit = commit_of(&sandbox, n, objects);
        let (outcome, statements) = h
            .write(move |tx| {
                let outcome = archives::commit(tx, &commit)?;
                Ok((outcome, tx.statements()))
            })
            .unwrap();
        assert_eq!(outcome, ArchiveCommitOutcome::Committed);
        statements
    };
    let named = |n: usize| -> Vec<String> { (0..n).map(|i| digest(&format!("o{i}"))).collect() };
    let few = run(1, &named(10));
    assert_eq!(run(2, &named(10)), few);
    assert_eq!(run(3, &named(4_000)), few);
}

/// A base object that tens of thousands of other tenants' artifacts hold is looked up as one that
/// a single artifact holds.
#[tokio::test]
async fn an_object_that_many_artifacts_hold_is_looked_up_like_any_other() {
    let h = Harness::new();
    register(&h, &node("node-a", 1), "tagaaaaa").await;
    let first = commit_of(&sandbox("tagaaaaa", 1), 1, &[digest("first")]);
    h.write(|tx| archives::commit(tx, &first)).unwrap();
    let base = digest("base");
    for batch in 0..10u128 {
        h.write(|tx| {
            let first = tx.select(&Select::from(Table::Artifacts).limit(1))?;
            let (mut artifacts, mut blobs) = (Vec::new(), Vec::new());
            for n in 0..2_000 {
                let id = format!("art1-tenant02-{}", uuid_of(batch << 32 | n));
                let mut row = first[0].clone();
                row.set("artifact_id", id.as_str())?;
                row.set("tenant_id", "tenant02")?;
                artifacts.push(row);
                let values = vec![Cell::text(&base), Cell::text(id)];
                blobs.push(Row::new(Table::ArtifactBlobs, values)?);
            }
            tx.insert_all(Table::Artifacts, &artifacts)?;
            tx.insert_all(Table::ArtifactBlobs, &blobs)
        })
        .unwrap();
    }
    let mine = format!("art1-{TENANT}-{}", uuid_of(7));
    holder(&h, &mine, TENANT, &[base.clone(), digest("rare")]);
    let median = |name: String| {
        let names: BTreeSet<String> = [name].into();
        let mut times: Vec<_> = (0..41)
            .map(|_| {
                let begun = Instant::now();
                let unreadable = h.read(|tx| artifacts::unreadable(tx, &names, TENANT));
                assert!(unreadable.unwrap().is_empty());
                begun.elapsed()
            })
            .collect();
        times.sort();
        times[20]
    };
    let (rare, shared) = (median(digest("rare")), median(base));
    let bound = rare * 10 + Duration::from_millis(1);
    assert!(shared < bound, "{shared:?} beside {rare:?}");
}
