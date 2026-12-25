//! Deleting copies from an origin: what a condemnation takes, what a transition that names one of
//! its copies is answered, and that no order of the two leaves a ready record without its bytes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_cp_store::backend::{Clock, Cond, Lock, Select, Value as Cell};
use agentrun_cp_store::error::{Refusal, StoreError};
use agentrun_cp_store::logic::{artifacts, condemnations, retention, templates};
use agentrun_cp_store::schema::Table;
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{
    CondemnationDecisionRequest, CondemnationRecordRequest, StoreTemplateRegistration,
};
use serde_json::{Value, json};
use support::*;

const ORIGIN: &str = "/internal/v1/origins/o1";
const HOUR_MS: i64 = 3_600_000;

/// An object named by `seed`.
fn object(seed: &str) -> String {
    digest(seed)
}

/// A candidate: an object and the copies of it that a listing took.
fn candidate(name: &str, copies: &[String]) -> Value {
    json!({"key": format!("blobs/{name}"), "copies": copies})
}

/// A second copy of an object, later than the first.
fn next_copy(name: &str) -> String {
    format!("01900001{}", &copy(name)[8..])
}

/// The state of a copy's row, none where the store knows nothing of the copy.
fn state(h: &Harness, name: &str, copy: &str) -> Option<String> {
    let key = [
        Cell::text("o1"),
        Cell::text(format!("objects/{name}.{copy}")),
    ];
    h.read(|tx| {
        let row = tx.get(Table::ArtifactCopies, &key, Lock::None)?;
        row.map(|row| row.text("state").map(str::to_owned))
            .transpose()
    })
    .unwrap()
}

fn rows(h: &Harness, table: Table) -> i64 {
    h.read(|tx| tx.count(table, &[])).unwrap()
}

/// Takes or renews the collector's tenure; answers its fence.
async fn tenure(h: &Harness, holder: &str) -> u64 {
    let lease = h
        .put(
            "/internal/v1/reap-leases/collector:o1",
            COLLECTOR,
            json!({"holder": holder, "lease_ttl_secs": 60}),
        )
        .await;
    lease.expect(200)["fence"].as_u64().unwrap()
}

fn record_body(
    holder: &str,
    fence: u64,
    mode: &str,
    listed_at: i64,
    candidates: &[Value],
) -> Value {
    json!({
        "holder": holder, "fence": fence, "mode": mode,
        "listed_at": listed_at, "candidates": candidates
    })
}

/// Records a condemnation as collector `c1`.
async fn record(h: &Harness, mode: &str, listed_at: i64, candidates: &[Value]) -> Value {
    let fence = tenure(h, "c1").await;
    let body = record_body("c1", fence, mode, listed_at, candidates);
    h.post(&format!("{ORIGIN}/condemnations"), COLLECTOR, body)
        .await
        .expect(200)
        .clone()
}

/// Decides it with the answers of `nodes`, who claim `claimed`.
async fn decide(h: &Harness, c: &Value, nodes: &[Value], claimed: &[&str]) -> Reply {
    let fence = tenure(h, "c1").await;
    h.put(
        &format!("{ORIGIN}/condemnations/{}/decision", c["condemnation_id"]),
        COLLECTOR,
        json!({"holder": "c1", "fence": fence, "acknowledged": nodes, "claimed": claimed}),
    )
    .await
}

async fn purge(h: &Harness, c: &Value, deleted: bool) -> Reply {
    let fence = tenure(h, "c1").await;
    h.put(
        &format!("{ORIGIN}/condemnations/{}/purge", c["condemnation_id"]),
        COLLECTOR,
        json!({"holder": "c1", "fence": fence, "deleted": deleted}),
    )
    .await
}

/// The copy a publication would reuse of `name`.
async fn reusable(h: &Harness, name: &str) -> Value {
    let answer = h
        .post(
            &format!("{ORIGIN}/present-copies"),
            API,
            json!({"names": [name]}),
        )
        .await;
    answer.expect(200)["copies"][0]["copy"].clone()
}

/// A registration that also names `name` by its copy `copy`, reused or new.
fn registration_naming(owner: &str, n: u128, name: &str, copy: &str, new: bool) -> Value {
    let mut body = registration(owner, &format!("t{n}"), &template_artifact(owner, n), "o1");
    body["object_digests"]
        .as_array_mut()
        .unwrap()
        .push(json!(name));
    body["copies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": name, "copy": copy, "new": new}));
    body
}

fn typed(body: Value) -> StoreTemplateRegistration {
    boundary::from_value(body).unwrap()
}

/// Registers a version of `owner` that names `name`, and deletes it for the next one's sake: the
/// one record of `name` is released.
async fn released(h: &Harness, owner: &str, n: u128, name: &str) {
    let body = registration_naming(owner, n, name, &copy(name), true);
    h.post("/internal/v1/templates", API, body)
        .await
        .expect(201);
    let next = template_artifact(owner, 1_000_000 + n);
    let next = registration(owner, &format!("t{n}"), &next, "o1");
    h.post("/internal/v1/templates", API, next)
        .await
        .expect(201);
    let path = format!("/internal/v1/templates/{owner}/t{n}?version=1");
    let gone = h.delete(&path, API).await;
    assert!(gone.status.is_success(), "{:#}", gone.body);
}

#[tokio::test]
async fn a_condemnation_is_recorded_decided_and_purged_under_the_origin_tenure() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let t = tenant(&h, "acme").await;
    let (live, gone, stray) = (object("live"), object("gone"), object("stray"));
    let live_one = registration_naming(&t, 1, &live, &copy(&live), true);
    h.post("/internal/v1/templates", API, live_one)
        .await
        .expect(201);
    released(&h, &t, 2, &gone).await;
    let keys = [&live, &gone, &stray].map(|name| format!("blobs/{name}"));
    let reached = async |h: &Harness| {
        let path = format!("{ORIGIN}/reached");
        let answer = h.post(&path, COLLECTOR, json!({"keys": keys})).await;
        answer.expect(200)["reached"].clone()
    };
    // A start from a kept record may still read what the store released a moment ago.
    assert_eq!(reached(&h).await, json!([keys[0], keys[1]]));
    h.clock.advance(HOUR_MS + 1);
    assert_eq!(reached(&h).await, json!([keys[0]]));

    let taken = [&live, &gone, &stray].map(|name| candidate(name, &[copy(name)]));
    let listed_at = START_MS + HOUR_MS;
    let fence = tenure(&h, "c1").await;
    let path = format!("{ORIGIN}/condemnations");
    h.post(
        &path,
        COLLECTOR,
        record_body("c1", fence + 1, "enforce", listed_at, &[]),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let released_now = h.get(&path, COLLECTOR).await;
    assert_eq!(released_now.expect(200)["released"], 1);
    let c = record(&h, "enforce", listed_at, &taken).await;
    assert_eq!(c["condemnation_id"], 1);
    let mut kept = [taken[1].clone(), taken[2].clone()];
    kept.sort_by_key(|c| c["key"].to_string());
    assert_eq!(
        c["candidates"],
        json!(kept),
        "what a record reaches is dropped"
    );
    assert_eq!(c["candidate_count"], 2);
    let artifact = c["artifacts"][0].as_str().unwrap().to_owned();
    assert_eq!(artifact, template_artifact(&t, 2));
    // The same request is the same condemnation, and the origin has no other beside it.
    assert_eq!(record(&h, "enforce", listed_at, &taken).await, c);
    h.post(
        &path,
        COLLECTOR,
        record_body("c1", fence, "enforce", listed_at + 1, &[]),
    )
    .await
    .refused(409, "lifecycle_conflict");
    assert_eq!(state(&h, &live, &copy(&live)).unwrap(), "present");
    assert_eq!(state(&h, &gone, &copy(&gone)).unwrap(), "condemned");
    assert_eq!(state(&h, &stray, &copy(&stray)).unwrap(), "condemned");
    let of = async |h: &Harness| {
        let path = format!("/internal/v1/artifacts/{artifact}");
        h.get(&path, ADMIN).await.expect(200)["state"].clone()
    };
    assert_eq!(of(&h).await, "purging");

    // The decision needs exactly the admitted incarnations.
    decide(&h, &c, &[], &[])
        .await
        .refused(409, "lifecycle_conflict");
    assert_eq!(state(&h, &gone, &copy(&gone)).unwrap(), "condemned");
    let claimed = format!("blobs/{stray}");
    let decided = decide(&h, &c, &[node_json(&a)], &[&claimed]).await;
    let decided = decided.expect(200).clone();
    assert_eq!(decided["state"], "decided");
    assert_eq!(decided["doomed"], json!([format!("blobs/{gone}")]));
    assert_eq!(decided["doomed_count"], 1);
    // From the decision on the copy may be gone; a claimed one nobody had named is unknown again.
    assert_eq!(state(&h, &gone, &copy(&gone)).unwrap(), "deleted");
    assert_eq!(state(&h, &stray, &copy(&stray)), None);
    assert_eq!(
        decide(&h, &c, &[node_json(&a)], &[&claimed])
            .await
            .expect(200),
        &decided
    );
    let hold = async |h: &Harness| {
        let answer = h.get("/internal/v1/decided-condemnations", API).await;
        answer.expect(200)["condemnations"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(hold(&h).await, 1);
    let purged = purge(&h, &c, true).await.expect(200).clone();
    assert_eq!(purged["state"], "purged");
    assert_eq!(purged["deleted"], true);
    assert_eq!(purge(&h, &c, true).await.expect(200), &purged);
    purge(&h, &c, false)
        .await
        .refused(409, "lifecycle_conflict");
    assert_eq!(of(&h).await, "purged");
    let left = h
        .read(|tx| {
            let of = Cond::Eq("artifact_id", Cell::text(&artifact));
            tx.count(Table::ArtifactBlobs, &[of])
        })
        .unwrap();
    assert_eq!(left, 0, "a purged record reaches nothing");
    assert_eq!(hold(&h).await, 0);
    h.put(
        &format!("{ORIGIN}/condemnations/x/purge"),
        COLLECTOR,
        json!({"holder": "c1", "fence": fence, "deleted": true}),
    )
    .await
    .refused(400, "invalid_request");
    h.get(&path, API).await.refused(403, "forbidden");
}

/// The answer to a commit that names a taken copy, by the kind of commit.
#[tokio::test]
async fn a_commit_that_names_a_taken_copy_is_told_which_and_writes_nothing() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let t = tenant(&h, "acme").await;
    let shared = object("shared");
    released(&h, &t, 1, &shared).await;
    h.clock.advance(HOUR_MS + 1);
    let c = record(&h, "enforce", 1, &[candidate(&shared, &[copy(&shared)])]).await;
    let reuse = |body: &mut Value, copy: &str, new: bool| {
        body["object_digests"]
            .as_array_mut()
            .unwrap()
            .push(json!(shared));
        body["object_count"] = json!(3);
        body["copies"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name": shared, "copy": copy, "new": new}));
    };

    let sb = sandbox("tagaaaaa", 1);
    let mut commit = Commit::new(&sb, 0, 1);
    commit.commit_not_after = START_MS + 2 * HOUR_MS;
    let mut archive = commit.body(&a);
    reuse(&mut archive["commit"]["artifact"], &copy(&shared), false);
    let before = rows(&h, Table::Artifacts);
    let post = "/internal/v1/archives/commits";
    // Before the decision and after it, whether the copy is called new or reused.
    for round in 0..2 {
        for new in [false, true] {
            let mut archive = archive.clone();
            archive["commit"]["artifact"]["copies"][2]["new"] = json!(new);
            let answer = h.post(post, API, archive).await;
            assert_eq!(
                answer.expect(200),
                &json!({"outcome": "stale_copies", "stale": [shared]}),
                "round {round}, new {new}"
            );
        }
        assert_eq!(rows(&h, Table::Artifacts), before);
        assert_eq!(rows(&h, Table::Anchors), 0);
        assert_eq!(rows(&h, Table::ArchiveAttempts), 0, "the attempt is open");
        if round == 0 {
            decide(&h, &c, &[node_json(&a)], &[]).await.expect(200);
        }
    }
    // The API server's own publications are told the same way, a tool's registration by a
    // conflict that names the objects.
    let mut fork = json!({
        "artifact_id": template_artifact(TENANT, 70), "tenant_id": TENANT, "created_by": "api",
        "kind": "snapshot", "parent_id": null, "operation_id": op(70).to_string()
    });
    let id = fork["artifact_id"].as_str().unwrap().to_owned();
    fork["parent_id"] = Value::Null;
    h.post("/internal/v1/artifacts", ADMIN, fork)
        .await
        .expect(201);
    h.post(
        &format!("/internal/v1/artifacts/{id}:seal"),
        ADMIN,
        json!({
            "operation_id": op(70).to_string(), "compatibility_fingerprint": "fp",
            "cpu_template": "t1", "restore_format": {"family": "firecracker", "revision": 1},
            "agent_wire": "1.0", "memory_base": null, "boot_fingerprint": digest("boot"),
            "origin": node_json(&a)
        }),
    )
    .await
    .expect(200);
    let mut ready = archive_artifact(&id, op(70), "fork");
    let stored = [
        "manifest",
        "manifest_digest",
        "durable_locations",
        "memory_chain",
        "rootfs_chain",
        "object_digests",
        "object_count",
        "copies",
        "vcpus",
        "mem_mib",
        "disk_mib",
    ];
    ready
        .as_object_mut()
        .unwrap()
        .retain(|k, _| stored.contains(&k.as_str()));
    ready["operation_id"] = json!(op(70).to_string());
    reuse(&mut ready, &copy(&shared), false);
    let path = format!("/internal/v1/artifacts/{id}:ready");
    assert_eq!(
        h.post(&path, ADMIN, ready.clone()).await.expect(200),
        &json!({"outcome": "stale_copies", "record": null, "stale": [shared]})
    );
    let registered = h
        .post(
            "/internal/v1/templates",
            API,
            registration_naming(&t, 9, &shared, &copy(&shared), true),
        )
        .await;
    registered.refused(409, "lifecycle_conflict");
    assert!(
        registered.body["message"]
            .as_str()
            .unwrap()
            .contains(&shared)
    );

    // With a new copy of the object each goes through, while the old copy is being deleted.
    let newer = next_copy(&shared);
    archive["commit"]["artifact"]["copies"][2] =
        json!({"name": shared, "copy": newer, "new": true});
    let answer = h.post(post, API, archive).await;
    assert_eq!(answer.expect(200), &json!({"outcome": "committed"}));
    ready["copies"][2] = json!({"name": shared, "copy": newer, "new": false});
    let answer = h.post(&path, ADMIN, ready).await;
    assert_eq!(answer.expect(200)["outcome"], "ready");
    purge(&h, &c, true).await.expect(200);
    assert_eq!(state(&h, &shared, &copy(&shared)).unwrap(), "deleted");
    assert_eq!(state(&h, &shared, &newer).unwrap(), "present");
    assert_eq!(
        reusable(&h, &shared).await,
        json!(newer),
        "the next publication uploads nothing"
    );
}

/// A bind that is open while a condemnation is recorded: the condemnation waits, and sees it.
#[tokio::test]
async fn a_condemnation_sees_the_record_that_binds_while_it_is_recorded() {
    for new in [false, true] {
        let h = Harness::new();
        let t = tenant(&h, "acme").await;
        let name = object("base");
        if !new {
            released(&h, &t, 1, &name).await;
            h.clock.advance(HOUR_MS + 1);
        }
        let fence = tenure(&h, "c1").await;
        let register = typed(registration_naming(&t, 2, &name, &copy(&name), new));
        let request: CondemnationRecordRequest = boundary::from_value(record_body(
            "c1",
            fence,
            "enforce",
            1,
            &[candidate(&name, &[copy(&name)])],
        ))
        .unwrap();
        let bound = AtomicBool::new(false);
        let took = h.race(2, |i, tx| {
            if i == 0 {
                templates::register(tx, &register)?;
                bound.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(150));
                return Ok(0);
            }
            while !bound.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
                if h.race_is_serial() {
                    break;
                }
            }
            condemnations::record(tx, "o1", &request).map(|c| c.candidate_count)
        });
        let [registered, recorded] = took.try_into().unwrap();
        // Where the store has one writer at a time, either may be first.
        match (registered, recorded) {
            (Ok(_), Ok(0)) => assert_eq!(state(&h, &name, &copy(&name)).unwrap(), "present"),
            (Err(StoreError::StaleCopies { objects, .. }), Ok(1)) => {
                assert!(h.race_is_serial());
                assert_eq!(objects, std::slice::from_ref(&name));
            }
            other => panic!("new {new}: {other:?}"),
        }
    }
}

/// The other order: a condemnation that is open while a record binds. The bind waits and is
/// refused, a new copy's too.
#[tokio::test]
async fn a_bind_waits_for_the_condemnation_that_takes_its_copy() {
    for new in [false, true] {
        let h = Harness::new();
        let t = tenant(&h, "acme").await;
        let name = object("base");
        if !new {
            released(&h, &t, 1, &name).await;
            h.clock.advance(HOUR_MS + 1);
        }
        let fence = tenure(&h, "c1").await;
        let register = typed(registration_naming(&t, 2, &name, &copy(&name), new));
        let taken = [candidate(&name, &[copy(&name)])];
        let request: CondemnationRecordRequest =
            boundary::from_value(record_body("c1", fence, "enforce", 1, &taken)).unwrap();
        let took = AtomicBool::new(false);
        let answers = h.race(2, |i, tx| {
            if i == 0 {
                let c = condemnations::record(tx, "o1", &request)?;
                took.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(150));
                return Ok(c.candidate_count);
            }
            while !took.load(Ordering::SeqCst) && !h.race_is_serial() {
                std::thread::sleep(Duration::from_millis(1));
            }
            templates::register(tx, &register).map(|_| 0)
        });
        let [recorded, registered] = answers.try_into().unwrap();
        match (recorded, registered) {
            (Ok(1), Err(StoreError::StaleCopies { objects, .. })) => {
                assert_eq!(objects, std::slice::from_ref(&name));
                assert_eq!(state(&h, &name, &copy(&name)).unwrap(), "condemned");
            }
            (Ok(0), Ok(_)) => assert!(h.race_is_serial()),
            other => panic!("new {new}: {other:?}"),
        }
    }
}

/// Registrations, records and decisions of the same copies at random moments: whatever the order,
/// a version that was accepted names only copies that no decision took.
#[tokio::test]
async fn no_order_of_a_registration_and_a_round_loses_a_ready_version() {
    let rounds: u128 = std::env::var("AGENTRUN_TEST_COLLECTION_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(100);
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let (mut accepted, mut refused) = (0, 0);
    for n in 0..rounds {
        let names = [object(&format!("x{n}")), object(&format!("y{n}"))];
        // One copy a released record named, and one an operator's tool stored and never registered.
        released(&h, &t, 10_000 + n, &names[0]).await;
        h.clock.advance(HOUR_MS + 1);
        let fence = tenure(&h, "c1").await;
        let mut body = registration_naming(&t, 20_000 + n, &names[0], &copy(&names[0]), false);
        for (list, entry) in [
            ("object_digests", json!(names[1])),
            (
                "copies",
                json!({"name": names[1], "copy": copy(&names[1]), "new": true}),
            ),
        ] {
            body[list].as_array_mut().unwrap().push(entry);
        }
        let register = typed(body);
        let taken: Vec<Value> = names
            .iter()
            .map(|name| candidate(name, &[copy(name)]))
            .collect();
        let request: CondemnationRecordRequest =
            boundary::from_value(record_body("c1", fence, "enforce", 1, &taken)).unwrap();
        let answers = h.race(2, |i, tx| {
            std::thread::sleep(Duration::from_micros(delay(n, i)));
            if i == 0 {
                return templates::register(tx, &register).map(|_| 0);
            }
            condemnations::record(tx, "o1", &request).map(|c| c.condemnation_id)
        });
        let [registered, recorded] = answers.try_into().unwrap();
        let id = i64::try_from(recorded.unwrap()).unwrap();
        let decision = CondemnationDecisionRequest {
            holder: "c1".to_owned(),
            fence,
            acknowledged: Vec::new(),
            claimed: Vec::new(),
        };
        let decided = h
            .write(|tx| condemnations::decide(tx, "o1", id, &decision))
            .unwrap();
        let doomed: BTreeSet<&str> = decided
            .doomed
            .iter()
            .filter_map(|key| key.strip_prefix("blobs/"))
            .collect();
        for name in &names {
            let state = state(&h, name, &copy(name)).unwrap();
            assert_eq!(
                doomed.contains(name.as_str()),
                state == "deleted",
                "{state}"
            );
            assert_eq!(registered.is_ok(), state == "present", "{state}");
        }
        match registered {
            Ok(_) => accepted += 1,
            Err(StoreError::StaleCopies { objects, .. }) => {
                assert_eq!(objects.len(), 2, "every copy of the round is named");
                refused += 1;
            }
            Err(other) => panic!("{other}"),
        }
        purge(&h, &json!({"condemnation_id": id}), true)
            .await
            .expect(200);
    }
    assert_eq!(accepted + refused, rounds);
    if !h.race_is_serial() && rounds >= 100 {
        assert!(accepted > 0 && refused > 0, "{accepted} against {refused}");
    }
}

/// Up to 3 ms, by the round and the racer.
fn delay(round: u128, racer: usize) -> u64 {
    let seed = digest(&format!("{round}-{racer}"));
    u64::from_str_radix(&seed[7..11], 16).unwrap() % 3_000
}

#[tokio::test]
async fn an_upload_that_no_record_named_is_refused_once_a_round_took_it() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let name = object("upload");
    let c = record(&h, "enforce", 1, &[candidate(&name, &[copy(&name)])]).await;
    let register = || {
        h.post(
            "/internal/v1/templates",
            API,
            registration_naming(&t, 1, &name, &copy(&name), true),
        )
    };
    register().await.refused(409, "lifecycle_conflict");
    decide(&h, &c, &[], &[]).await.expect(200);
    register().await.refused(409, "lifecycle_conflict");
    purge(&h, &c, true).await.expect(200);
    h.clock.advance(30 * 24 * HOUR_MS);
    register().await.refused(409, "lifecycle_conflict");
    // The tool stores the file again and registers that copy.
    let again = registration_naming(&t, 1, &name, &next_copy(&name), true);
    h.post("/internal/v1/templates", API, again)
        .await
        .expect(201);
}

#[tokio::test]
async fn a_condemnation_given_up_before_its_decision_changes_nothing() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let (named, stray) = (object("named"), object("stray"));
    released(&h, &t, 1, &named).await;
    h.clock.advance(HOUR_MS + 1);
    let taken = [&named, &stray].map(|name| candidate(name, &[copy(name)]));
    let before = rows(&h, Table::ArtifactCopies);
    let c = record(&h, "enforce", 1, &taken).await;
    assert_eq!(rows(&h, Table::ArtifactCopies), before + 1);
    purge(&h, &c, false).await.expect(200);
    assert_eq!(state(&h, &named, &copy(&named)).unwrap(), "present");
    assert_eq!(state(&h, &stray, &copy(&stray)), None);
    let artifact = h
        .read(|tx| artifacts::load(tx, &template_artifact(&t, 1), Lock::None, false))
        .unwrap()
        .unwrap();
    assert_eq!(artifact.state, "deleting", "a later round takes it again");
    assert_eq!(reusable(&h, &named).await, json!(copy(&named)));
}

/// A collector that dies after the decision, before or between its deletes: what the decision
/// took stays deleted, whoever ends the condemnation and in whatever mode.
#[tokio::test]
async fn what_a_decision_took_stays_deleted_when_its_collector_dies() {
    for another_mode in [false, true] {
        let h = Harness::new();
        let t = tenant(&h, "acme").await;
        let name = object("base");
        released(&h, &t, 1, &name).await;
        h.clock.advance(HOUR_MS + 1);
        let taken = [candidate(&name, &[copy(&name)])];
        let c = record(&h, "enforce", 1, &taken).await;
        decide(&h, &c, &[], &[]).await.expect(200);
        // Another collector takes over once the tenure has run out, and finds what to delete.
        h.clock.advance(61_000);
        let fence = tenure(&h, "c2").await;
        let path = format!("{ORIGIN}/condemnations");
        let open = h.get(&path, COLLECTOR).await;
        let open = &open.expect(200)["condemnations"][0];
        assert_eq!(open["state"], "decided");
        assert_eq!(open["candidates"], json!(taken));
        let late = json!({"holder": "c1", "fence": fence - 1, "deleted": true});
        h.put(&format!("{path}/1/purge"), COLLECTOR, late)
            .await
            .refused(409, "lifecycle_conflict");
        if another_mode {
            let body = record_body("c2", fence, "dry_run", 2, &taken);
            let next = h.post(&path, COLLECTOR, body).await;
            assert_eq!(next.expect(200)["condemnation_id"], 2);
        } else {
            let end = json!({"holder": "c2", "fence": fence, "deleted": true});
            h.put(&format!("{path}/1/purge"), COLLECTOR, end)
                .await
                .expect(200);
        }
        assert_eq!(state(&h, &name, &copy(&name)).unwrap(), "deleted");
        assert_eq!(reusable(&h, &name).await, Value::Null);
        h.post(
            "/internal/v1/templates",
            API,
            registration_naming(&t, 2, &name, &copy(&name), false),
        )
        .await
        .refused(409, "lifecycle_conflict");
    }
}

#[tokio::test]
async fn a_record_that_commits_between_the_round_s_steps_keeps_its_objects() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let name = object("base");
    released(&h, &t, 1, &name).await;
    h.clock.advance(HOUR_MS + 1);
    let c = record(&h, "enforce", 1, &[candidate(&name, &[copy(&name)])]).await;
    // The publication stores its own copy, so the name is reached again: nothing of it goes.
    let newer = next_copy(&name);
    h.post(
        "/internal/v1/templates",
        API,
        registration_naming(&t, 2, &name, &newer, true),
    )
    .await
    .expect(201);
    let decided = decide(&h, &c, &[], &[]).await;
    assert_eq!(decided.expect(200)["doomed"], json!([]));
    assert_eq!(state(&h, &name, &copy(&name)).unwrap(), "present");
    assert_eq!(state(&h, &name, &newer).unwrap(), "present");
}

#[tokio::test]
async fn only_an_enforcing_condemnation_changes_a_copy_or_a_record() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let (named, stray) = (object("named"), object("stray"));
    released(&h, &t, 1, &named).await;
    h.clock.advance(HOUR_MS + 1);
    let dump = || {
        h.read(|tx| {
            let mut out = Vec::new();
            for table in [
                Table::ArtifactCopies,
                Table::Artifacts,
                Table::ArtifactBlobs,
            ] {
                out.push(tx.select(&Select::from(table))?);
            }
            Ok(format!("{out:?}"))
        })
        .unwrap()
    };
    let before = dump();
    let taken = [&named, &stray].map(|name| candidate(name, &[copy(name)]));
    for round in 0..6 {
        let mode = ["dry_run", "observe"][round % 2];
        let c = record(&h, mode, i64::try_from(round).unwrap(), &taken).await;
        assert_eq!(c["artifacts"], json!([]));
        assert_eq!(dump(), before, "{mode}");
        if mode == "observe" {
            decide(&h, &c, &[], &[]).await.expect(200);
            assert_eq!(dump(), before, "{mode}");
        }
        purge(&h, &c, true).await.refused(409, "lifecycle_conflict");
        purge(&h, &c, false).await.expect(200);
        assert_eq!(dump(), before, "{mode}");
    }
}

#[tokio::test]
async fn an_origin_has_one_unfinished_condemnation() {
    let h = Harness::new();
    let fence = tenure(&h, "c1").await;
    let answers = h.race(4, |i, tx| {
        let listed_at = i64::try_from(i).unwrap();
        let body = record_body("c1", fence, "enforce", listed_at, &[]);
        condemnations::record(tx, "o1", &boundary::from_value(body).unwrap())
            .map(|c| c.condemnation_id)
    });
    let first = answers.iter().filter(|a| a.is_ok()).count();
    assert_eq!(first, 1, "{answers:?}");
    for refused in answers.iter().filter_map(|a| a.as_ref().err()) {
        assert_eq!(
            refused.refusal(),
            Some(Refusal::LifecycleConflict),
            "{refused}"
        );
    }
    assert_eq!(rows(&h, Table::Condemnations), 1);
}

#[tokio::test]
async fn rounds_that_find_the_same_cost_a_number_and_not_a_list() {
    let h = Harness::new();
    let taken: Vec<Value> = (0..1_000)
        .map(|i| object(&format!("c{i}")))
        .map(|name| candidate(&name, &[copy(&name)]))
        .collect();
    let bytes = || {
        h.read(|tx| {
            let rows = tx.select(&Select::from(Table::Condemnations))?;
            rows.iter().map(|r| r.text("body").map(str::len)).sum()
        })
        .unwrap()
    };
    let mut first: usize = 0;
    for round in 0..20 {
        let c = record(&h, "dry_run", round, &taken).await;
        purge(&h, &c, false).await.expect(200);
        if round == 0 {
            first = bytes();
        }
    }
    let after: usize = bytes();
    assert!(after < first + 20 * 1_024, "{first} bytes, then {after}");
    let list = h.get(&format!("{ORIGIN}/condemnations"), COLLECTOR).await;
    let list = &list.expect(200)["condemnations"];
    assert_eq!(list.as_array().unwrap().len(), 1, "the latest purged one");
    assert_eq!(list[0]["condemnation_id"], 20);
    assert_eq!(list[0]["candidate_count"], 1_000);
    // The list of a dry run is what its operator reads: whole, from the first round and the last.
    for (id, status) in [(1, 200), (20, 200), (21, 404)] {
        let read = h
            .get(&format!("{ORIGIN}/condemnations/{id}"), COLLECTOR)
            .await;
        if status == 404 {
            read.refused(404, "not_found");
            continue;
        }
        let read = read.expect(status);
        assert_eq!(read["condemnation_id"], id);
        assert_eq!(read["mode"], "dry_run");
        let mut wanted = taken.clone();
        wanted.sort_by(|a, b| a["key"].as_str().cmp(&b["key"].as_str()));
        assert_eq!(read["candidates"], json!(wanted), "round {id}");
        assert_eq!(read["doomed"], json!([]), "a dry run dooms nothing");
    }
    // An observing round takes the same and dooms it: its lists are not the dry run's.
    for round in [21, 22] {
        let c = record(&h, "observe", round, &taken).await;
        decide(&h, &c, &[], &[]).await.expect(200);
        purge(&h, &c, false).await.expect(200);
        let id = &c["condemnation_id"];
        let path = format!("{ORIGIN}/condemnations/{id}");
        let read = h.get(&path, COLLECTOR).await.expect(200).clone();
        for list in ["candidates", "doomed"] {
            assert_eq!(
                read[list].as_array().unwrap().len(),
                1_000,
                "{list} of {id}"
            );
        }
    }
}

#[tokio::test]
async fn a_toolkit_and_a_tools_release_bind_the_copies_they_name() {
    let h = Harness::new();
    let (kit, drive) = (object("kit"), object("drive"));
    let taken = [&kit, &drive].map(|name| candidate(name, &[copy(name)]));
    let c = record(&h, "enforce", 1, &taken).await;
    decide(&h, &c, &[], &[]).await.expect(200);
    purge(&h, &c, true).await.expect(200);
    let id = toolkit_build(&h, 1).await;
    let settle = async |copy: &str| {
        let path = format!("/internal/v1/toolkits/{id}:ready");
        h.post(&path, ADMIN, toolkit_ready(1, &kit, copy)).await
    };
    settle(&copy(&kit)).await.refused(409, "lifecycle_conflict");
    assert_eq!(settle(&next_copy(&kit)).await.expect(200)["state"], "ready");
    assert_eq!(state(&h, &kit, &next_copy(&kit)).unwrap(), "present");

    let stage = async |copy: &str, origin: Option<&str>| {
        let body = json!({"origin_id": origin, "images": [{
            "system": "linux", "architecture": "x86_64", "flavor": "plain", "digest": drive,
            "size_bytes": 1024, "format": "tools-erofs", "agent_wire": "1.0", "copy": copy
        }]});
        let mut body = body;
        if origin.is_none() {
            body.as_object_mut().unwrap().remove("origin_id");
        }
        h.put("/internal/v1/tools-releases/r1", ADMIN, body).await
    };
    stage(&next_copy(&drive), None)
        .await
        .refused(400, "invalid_request");
    stage(&copy(&drive), Some("o1"))
        .await
        .refused(409, "lifecycle_conflict");
    let staged = stage(&next_copy(&drive), Some("o1")).await;
    assert_eq!(staged.expect(200)["state"], "staged");
    assert_eq!(state(&h, &drive, &next_copy(&drive)).unwrap(), "present");
    // Both are reached by their digest from now on.
    let keys = [&kit, &drive].map(|name| format!("blobs/{name}"));
    let reached = h
        .post(
            &format!("{ORIGIN}/reached"),
            COLLECTOR,
            json!({"keys": keys}),
        )
        .await;
    assert_eq!(reached.expect(200)["reached"], json!(keys));
}

/// A short list would make a ready record whose other objects the next round deletes.
#[tokio::test]
async fn a_commit_that_does_not_name_every_object_is_refused() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&sb, 0, 1);
    let whole = {
        let mut body = commit.body(&a);
        let artifact = &mut body["commit"]["artifact"];
        let (memory, rootfs) = (digest("memory"), digest("rootfs"));
        artifact["memory_chain"] = json!({"document_digest": memory});
        artifact["rootfs_chain"] = json!({"document_digest": rootfs});
        for name in [memory, rootfs] {
            let entry = json!({"name": name, "copy": copy(&name), "new": true});
            artifact["copies"].as_array_mut().unwrap().push(entry);
            artifact["object_digests"]
                .as_array_mut()
                .unwrap()
                .push(json!(name));
        }
        artifact["object_count"] = json!(4);
        body
    };
    let post = "/internal/v1/archives/commits";
    let drop_object = |artifact: &mut Value, i: usize| {
        artifact["object_digests"].as_array_mut().unwrap().remove(i);
        artifact["copies"].as_array_mut().unwrap().remove(i);
        artifact["object_count"] = json!(3);
    };
    type Break<'a> = Box<dyn Fn(&mut Value) + 'a>;
    let breaks: [(&str, Break<'_>); 9] = [
        ("no object", Box::new(|a| a["object_digests"] = json!([]))),
        ("the manifest's blob", Box::new(|a| drop_object(a, 0))),
        ("the memory chain", Box::new(|a| drop_object(a, 2))),
        ("the rootfs chain", Box::new(|a| drop_object(a, 3))),
        ("the count", Box::new(|a| a["object_count"] = json!(5))),
        (
            "a copy too few",
            Box::new(|a| drop(a["copies"].as_array_mut().unwrap().pop())),
        ),
        (
            "no copies",
            Box::new(|a| drop(a.as_object_mut().unwrap().remove("copies"))),
        ),
        (
            "no location",
            Box::new(|a| a["durable_locations"] = json!([])),
        ),
        (
            "a location that is no copy of a root",
            Box::new(|a| {
                a["durable_locations"] = json!([format!("origin://o1/roots/{}", digest("r"))]);
            }),
        ),
    ];
    for (what, break_it) in breaks {
        let mut body = whole.clone();
        break_it(&mut body["commit"]["artifact"]);
        let answer = h.post(post, API, body).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
        assert_eq!(rows(&h, Table::Artifacts), 0, "{what}");
        assert_eq!(rows(&h, Table::ArtifactCopies), 0, "{what}");
    }
    let done = h.post(post, API, whole.clone()).await;
    assert_eq!(done.expect(200)["outcome"], "committed");
    // The record reaches every object and its root.
    let artifact = &whole["commit"]["artifact"];
    let mut keys: Vec<String> = artifact["object_digests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| format!("blobs/{}", name.as_str().unwrap()))
        .collect();
    let location = artifact["durable_locations"][0].as_str().unwrap();
    let root = location.strip_prefix("origin://o1/").unwrap();
    keys.push(root.split_once('.').unwrap().0.to_owned());
    let reached = h
        .post(
            &format!("{ORIGIN}/reached"),
            COLLECTOR,
            json!({"keys": keys}),
        )
        .await;
    assert_eq!(reached.expect(200)["reached"], json!(keys));
    assert_eq!(
        rows(&h, Table::ArtifactCopies),
        5,
        "with the root's own copy"
    );
}

/// A checkpoint its peers hold is no origin's: it names nothing there, and its release leaves
/// nothing for a round to purge.
#[tokio::test]
async fn a_checkpoint_its_peers_hold_names_no_object_and_is_purged_at_its_release() {
    let h = Harness::new();
    let (a, b) = (node("node-a", 1), node("node-b", 2));
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    h.post(
        "/internal/v1/operations",
        API,
        create_migration(op(40), &sb, &b),
    )
    .await
    .expect(201);
    let commit = Commit::new(&sb, 0, 1);
    let post = "/internal/v1/archives/handoffs";
    let whole = handoff_body(&commit, &a, &b, op(40));
    let stored = commit.request();
    for field in ["object_digests", "copies", "durable_locations"] {
        let mut body = whole.clone();
        body["request"]["commit"]["artifact"][field] = stored["artifact"][field].clone();
        h.post(post, API, body)
            .await
            .refused(400, "invalid_request");
        assert_eq!(rows(&h, Table::Artifacts), 0, "{field}");
    }
    let done = h.post(post, API, whole).await;
    assert_eq!(done.expect(200)["outcome"], "committed");
    // The target restored it: the sandbox has no use for the checkpoint any more.
    let confirm = json!({
        "owner": node_json(&b), "tenancy": "1", "operation_id": op(50).to_string(),
        "mode": "paused", "execution_id": null, "activated_at_ms": START_MS, "after_commit_ms": 20
    });
    let confirmed = h
        .post(&format!("/internal/v1/handoffs/{sb}:confirm"), API, confirm)
        .await;
    confirmed.expect(200);
    let path = format!("/internal/v1/artifacts/{}", commit.artifact_id());
    let record = h.get(&path, ADMIN).await;
    assert_eq!(record.expect(200)["state"], "purged");
    assert_eq!(rows(&h, Table::ArtifactBlobs), 0);
}

const DAY_MS: i64 = 24 * HOUR_MS;

/// One pass of the store's prune; whether it left more.
fn prune(h: &Harness, limit: i32) -> bool {
    let request = serde_json::from_value(json!({"retention_secs": 86_400, "limit": limit}));
    let request = request.unwrap();
    h.write(|tx| retention::prune(tx, &request)).unwrap().more
}

/// One whole round that takes `name`'s copy.
async fn collect(h: &Harness, name: &str) -> Value {
    let taken = [candidate(name, &[copy(name)])];
    let c = record(h, "enforce", h.clock.now_ms(), &taken).await;
    decide(h, &c, &[], &[]).await.expect(200);
    purge(h, &c, true).await.expect(200).clone()
}

#[tokio::test]
async fn what_a_round_purged_is_forgotten_by_its_age() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let gone = object("gone");
    released(&h, &t, 1, &gone).await;
    h.clock.advance(HOUR_MS + 1);
    let of = template_artifact(&t, 1);
    let held = |table: Table| {
        let id = [Cond::Eq("artifact_id", Cell::text(&of))];
        h.read(|tx| tx.count(table, &id)).unwrap()
    };
    let numbers = || {
        let all = Select::from(Table::Condemnations).asc("condemnation_id");
        let ids = h.read(|tx| tx.pluck(&all, "condemnation_id")).unwrap();
        ids.iter()
            .map(|id| match id {
                Cell::Int(id) => *id,
                other => panic!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(collect(&h, &gone).await["artifacts"], json!([of]));
    assert_eq!(held(Table::ArtifactBlobs), 0, "it reaches nothing any more");
    h.clock.advance(retention::PURGED_RETENTION_MS);
    assert!(!prune(&h, 10));
    assert_eq!(held(Table::Artifacts), 1, "at its retention to the letter");
    assert_eq!(held(Table::ArtifactContents), 1);
    h.clock.advance(1);
    assert!(!prune(&h, 10));
    for table in [
        Table::Artifacts,
        Table::ArtifactContents,
        Table::ArtifactGrants,
        Table::ArtifactBlobs,
        Table::ArtifactRefs,
    ] {
        assert_eq!(held(table), 0, "{table:?}");
    }
    // The latest condemnation stays for its number, and the copy's row as the proof against who
    // binds it late.
    assert_eq!(numbers(), [1]);
    assert_eq!(state(&h, &gone, &copy(&gone)).as_deref(), Some("deleted"));
    let late = registration_naming(&t, 7, &gone, &copy(&gone), true);
    let late = h.post("/internal/v1/templates", API, late).await;
    late.refused(409, "lifecycle_conflict");
    collect(&h, &object("stray")).await;
    prune(&h, 10);
    assert_eq!(numbers(), [2]);
    // Ninety days after the decision the copy's row goes, but never beside an unfinished round.
    h.clock.advance(83 * DAY_MS);
    let open = record(&h, "observe", h.clock.now_ms(), &[]).await;
    assert_eq!(open["condemnation_id"], 3);
    prune(&h, 10);
    assert_eq!(state(&h, &gone, &copy(&gone)).as_deref(), Some("deleted"));
    purge(&h, &open, false).await.expect(200);
    prune(&h, 10);
    assert_eq!(state(&h, &gone, &copy(&gone)), None);
    let stray = object("stray");
    assert_eq!(state(&h, &stray, &copy(&stray)).as_deref(), Some("deleted"));
}

#[tokio::test]
async fn a_purged_parent_is_forgotten_with_its_last_child() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    released(&h, &t, 1, &object("first")).await;
    h.clock.advance(retention::PURGED_RETENTION_MS + DAY_MS);
    let now = h.clock.now_ms();
    let old = now - retention::PURGED_RETENTION_MS - 1;
    // Each is the parent of the one after it, and the last was purged a moment ago. The parents
    // fill the first pages, and hide nothing behind them.
    let id = |n: i64| template_artifact(&t, 500 + u128::try_from(n).unwrap());
    h.write(|tx| {
        let first = tx.select(&Select::from(Table::Artifacts).limit(1))?;
        for n in 0..6 {
            let mut row = first[0].clone();
            row.set("artifact_id", id(n))?;
            row.set("state", "purged")?;
            row.set("purged_at", if n == 4 { now } else { old - 10 + n })?;
            let parent = (1..5).contains(&n).then(|| id(n - 1));
            row.set("parent_id", Cell::opt_text(parent))?;
            tx.insert(&row)?;
        }
        Ok(())
    })
    .unwrap();
    let left = || {
        let is = |n: &i64| {
            let key = [Cell::text(id(*n))];
            let row = h.read(|tx| tx.get(Table::Artifacts, &key, Lock::None));
            row.unwrap().is_some()
        };
        (0..6).filter(is).collect::<Vec<_>>()
    };
    assert!(!prune(&h, 2));
    assert_eq!(left(), [0, 1, 2, 3, 4]);
    h.clock.advance(retention::PURGED_RETENTION_MS + 1);
    while prune(&h, 5) {}
    assert_eq!(left(), Vec::<i64>::new());
}
