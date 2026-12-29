#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The records of durable disk versions: what is recorded and what is refused, how a tenant's
//! versions are counted, and when one ends, whichever of a commit, a call and the clock is first.

mod support;

use std::collections::BTreeSet;

use agentrun_cp_store::backend::{Cond, Lock, Select, Value as Cell};
use agentrun_cp_store::logic::disk_versions::{self, ENDED_RETENTION_MS, Usage};
use agentrun_cp_store::logic::{artifacts, copies as stored_copies, retention};
use agentrun_cp_store::schema::Table;
use agentrun_identity::{ArtifactId, DiskVersionId, SandboxId, Uuid};
use agentrun_internal_api::models::{
    DiskVersionCommitOutcome, DiskVersionRecordAmend, DiskVersionRecordOutcome,
    DiskVersionRecordRelease, NodeInstanceKey, StoreDiskVersionCommit,
};
use serde_json::{Value, json};
use support::*;

const COMMITS: &str = "/internal/v1/disk-versions/commits";
const EXPIRATIONS: &str = "/internal/v1/disk-versions/expirations";
const TAG: &str = "tagaaaaa";
const MIB: u64 = 1 << 20;

/// Version `n` of the sandbox `sandbox_id`.
fn version_id(sandbox_id: &str, n: u128) -> String {
    let sandbox = SandboxId::parse(sandbox_id).unwrap();
    DiskVersionId::new(sandbox, instance(n)).to_string()
}

fn artifact_id(version: &str) -> String {
    ArtifactId::disk_version(DiskVersionId::parse(version).unwrap()).to_string()
}

fn layer(tenant: &str, n: u128) -> String {
    format!("uuid7:{tenant}-{}", instance(n))
}

/// What a node commits of one version.
#[derive(Clone)]
struct Take {
    version: String,
    document: String,
    objects: Vec<(String, u64)>,
    expires_at: Option<i64>,
    not_after: i64,
    sent: bool,
    /// Objects that an earlier version stored.
    reused: BTreeSet<String>,
}

impl Take {
    /// A version with a document of its own and one layer of `bytes`.
    fn new(sandbox_id: &str, n: u128, bytes: u64) -> Self {
        let version = version_id(sandbox_id, n);
        let document = digest(&format!("document of {version}"));
        Take {
            objects: vec![(document.clone(), 100), (layer(TENANT, n), bytes)],
            document,
            version,
            expires_at: None,
            not_after: START_MS + 300_000,
            sent: true,
            reused: BTreeSet::new(),
        }
    }

    /// The same version over a layer that another one stored.
    fn over(mut self, name: &str, bytes: u64) -> Self {
        self.objects.push((name.to_owned(), bytes));
        self.reused.insert(name.to_owned());
        self
    }

    fn until(mut self, at: i64) -> Self {
        self.expires_at = Some(at);
        self
    }

    fn view(&self) -> Value {
        let mut view = json!({
            "id": self.version,
            "sequence": 3,
            "taken_at_ms": START_MS,
            "data_disk_bytes": 64 * MIB,
            "labels": {"step": "one"},
            "keep": false,
            "durability": "uploading"
        });
        if let Some(at) = self.expires_at {
            view["expires_at_ms"] = json!(at);
        }
        view
    }

    fn body(&self, caller: &NodeInstanceKey) -> Value {
        let objects: Vec<Value> = self
            .objects
            .iter()
            .map(|(name, bytes)| {
                let mut object = json!({"name": name, "bytes": bytes});
                if self.sent {
                    object["copy"] = json!(copy(name));
                    object["new"] = json!(!self.reused.contains(name));
                }
                object
            })
            .collect();
        json!({
            "caller": node_json(caller),
            "commit": {
                "version": self.view(),
                "origin_id": "o1",
                "document": self.document,
                "objects": objects,
                "commit_not_after": self.not_after,
                "sent": self.sent
            }
        })
    }

    fn typed(&self, caller: &NodeInstanceKey) -> StoreDiskVersionCommit {
        serde_json::from_value(self.body(caller)).unwrap()
    }

    fn bytes(&self) -> u64 {
        self.objects.iter().map(|(_, bytes)| bytes).sum()
    }
}

/// A cell with one node, and [`TENANT`] with bounds of its own.
async fn cell(gib: u64, versions: u64) -> (Harness, NodeInstanceKey) {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, TAG).await;
    allow_versions(&h, gib, versions);
    (h, a)
}

async fn outcome(h: &Harness, a: &NodeInstanceKey, take: &Take) -> String {
    let answer = h.post(COMMITS, API, take.body(a)).await;
    answer.expect(200)["outcome"].as_str().unwrap().to_owned()
}

fn used(h: &Harness) -> (i64, i64) {
    let Usage {
        versions,
        stored_bytes,
    } = h.read(|tx| disk_versions::usage(tx, TENANT)).unwrap();
    (versions, stored_bytes)
}

/// The rows of [`Table::DiskVersions`].
fn rows(h: &Harness) -> i64 {
    h.read(|tx| tx.count(Table::DiskVersions, &[])).unwrap()
}

fn sound(h: &Harness) {
    let off = h.read(disk_versions::miscounted).unwrap();
    assert!(off.is_empty(), "{off:?}");
}

fn record_path(version: &str) -> String {
    format!("/internal/v1/disk-versions/{version}?tenant_id={TENANT}")
}

/// A call that changes a record: its key, and what it asks for.
fn call(n: u128, what: Value) -> Value {
    let mut body = json!({
        "tenant_id": TENANT,
        "operation_id": op(n).to_string(),
        "request_digest": digest(&format!("request {n}")),
    });
    let fields = body.as_object_mut().unwrap();
    fields.extend(what.as_object().unwrap().clone());
    body
}

async fn amend(h: &Harness, version: &str, body: Value) -> Value {
    let path = format!("/internal/v1/disk-versions/{version}:amend");
    h.post(&path, API, body).await.expect(200).clone()
}

async fn release(h: &Harness, version: &str, body: Value) -> Value {
    let path = format!("/internal/v1/disk-versions/{version}:release");
    h.post(&path, API, body).await.expect(200).clone()
}

#[tokio::test]
async fn a_version_is_asked_for_then_recorded_once_and_read_by_its_tenant_alone() {
    let (h, a) = cell(1, 10).await;
    let take = Take::new(&sandbox(TAG, 1), 1, 5 * MIB).until(START_MS + 90_001);

    // The question writes nothing.
    let asked = Take {
        sent: false,
        ..take.clone()
    };
    assert_eq!(outcome(&h, &a, &asked).await, "fits");
    assert_eq!((used(&h), rows(&h)), ((0, 0), 0));
    h.get(&record_path(&take.version), API)
        .await
        .refused(404, "not_found");

    let first = h.post(COMMITS, API, take.body(&a)).await;
    assert_eq!(
        first.expect(200),
        &json!({"outcome": "committed", "document": take.document})
    );
    let bytes = i64::try_from(take.bytes()).unwrap();
    assert_eq!(used(&h), (1, bytes));

    // The same commit again, the question again, and a commit of another document: each is told
    // what is recorded, and nothing is counted twice.
    let mut other = take.clone();
    other.document = digest("another document");
    other.objects[0].0 = other.document.clone();
    for again in [&take, &asked, &other] {
        let answer = h.post(COMMITS, API, again.body(&a)).await;
        assert_eq!(answer.body, first.body);
    }
    assert_eq!((used(&h), rows(&h)), ((1, bytes), 1));
    sound(&h);

    let record = h.get(&record_path(&take.version), API).await;
    let record = record.expect(200);
    assert_eq!(record["origin_id"], "o1");
    assert_eq!(record["document"], take.document);
    assert_eq!(record["version"]["durability"], "durable");
    assert_eq!(record["version"]["labels"]["step"], "one");
    // The end is told in whole seconds, and never before the time that the node said.
    assert_eq!(record["version"]["expires_at_ms"], START_MS + 91_000);
    let objects: BTreeSet<(String, u64, String)> = record["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            let text = |name: &str| o[name].as_str().unwrap().to_owned();
            (text("name"), o["bytes"].as_u64().unwrap(), text("copy"))
        })
        .collect();
    let sent = take.objects.iter();
    assert_eq!(
        objects,
        sent.map(|(name, bytes)| (name.clone(), *bytes, copy(name)))
            .collect()
    );
    let path = record_path(&take.version).replace(TENANT, "tenant02");
    let path = path.replacen("tenant02", TENANT, 1);
    h.get(&path, API).await.refused(404, "not_found");

    // At its end time no create is told of it, long before anything releases it.
    h.clock.set(START_MS + 91_000);
    h.get(&record_path(&take.version), API)
        .await
        .refused(404, "not_found");
}

#[tokio::test]
async fn a_version_is_no_snapshot_and_no_other_artifact() {
    let (h, a) = cell(1, 10).await;
    let take = Take::new(&sandbox(TAG, 1), 1, MIB);
    assert_eq!(outcome(&h, &a, &take).await, "committed");
    let artifact = artifact_id(&take.version);
    let path = format!("/internal/v1/artifacts/{artifact}");
    assert_eq!(
        h.get(&path, ADMIN).await.expect(200)["kind"],
        "disk_version"
    );
    h.delete(&format!("{path}?tenant_id={TENANT}"), API)
        .await
        .refused(404, "not_found");
    for kind in [None, Some("snapshot"), Some("rootfs"), Some("toolkit")] {
        let query = json!({"tenant_id": TENANT, "kind": kind, "limit": 10});
        let found = h.post("/internal/v1/artifacts/query", API, query).await;
        assert_eq!(found.expect(200)["artifacts"], json!([]), "{kind:?}");
    }
    let stage = json!({
        "artifact_id": artifact_id(&version_id(&sandbox(TAG, 1), 2)),
        "tenant_id": TENANT,
        "created_by": "nobody",
        "kind": "disk_version",
        "parent_id": null,
        "operation_id": op(1).to_string()
    });
    h.post("/internal/v1/artifacts", ADMIN, stage)
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn only_the_sandbox_s_own_node_records_a_version_and_only_a_whole_one() {
    let (h, a) = cell(1, 10).await;
    let b = node("node-b", 2);
    register(&h, &b, "tagbbbbb").await;
    let good = Take::new(&sandbox(TAG, 1), 1, MIB);
    // An answer and no refusal: a node takes no refusal for a word about its version.
    assert_eq!(outcome(&h, &b, &good).await, "foreign");
    let old = node("node-a", 9);
    assert_eq!(outcome(&h, &old, &good).await, "superseded");

    type Break = fn(&mut Value);
    let broken: [(&str, Break); 7] = [
        ("no document among the objects", |c| {
            c["document"] = json!(digest("elsewhere"));
        }),
        ("no object", |c| c["objects"] = json!([])),
        ("a layer that another tenant named", |c| {
            c["objects"][1]["name"] = json!(layer("tenant02", 1));
        }),
        ("an object twice", |c| {
            let first = c["objects"][0].clone();
            c["objects"].as_array_mut().unwrap().push(first);
        }),
        ("an object without its copy", |c| {
            c["objects"][1].as_object_mut().unwrap().remove("copy");
        }),
        ("the root", |c| {
            c["version"]["root_disk_bytes"] = json!(4096);
        }),
        ("no disk", |c| {
            let version = c["version"].as_object_mut().unwrap();
            version.remove("data_disk_bytes");
        }),
    ];
    for (what, change) in broken {
        let mut body = good.body(&a);
        change(&mut body["commit"]);
        let answer = h.post(COMMITS, API, body).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {}", answer.body);
    }
    assert_eq!((used(&h), rows(&h)), ((0, 0), 0));
}

#[tokio::test]
async fn a_commit_past_its_own_time_is_late_and_one_past_the_version_s_has_expired() {
    let (h, a) = cell(1, 10).await;
    let mut take = Take::new(&sandbox(TAG, 1), 1, MIB);
    // A clock that is behind, and one that is two days ahead: both are told the store's.
    for not_after in [START_MS - 1, START_MS + 2 * 86_400_000] {
        take.not_after = not_after;
        let answer = h.post(COMMITS, API, take.body(&a)).await;
        assert_eq!(
            answer.expect(200),
            &json!({"outcome": "late", "store_time_ms": START_MS})
        );
    }
    take.not_after = START_MS;
    take.expires_at = Some(START_MS - 1_000);
    assert_eq!(outcome(&h, &a, &take).await, "expired");
    assert_eq!((used(&h), rows(&h)), ((0, 0), 0));
    // The upload took longer than the version had: the question before it was answered well.
    let asked = Take {
        sent: false,
        ..take.clone().until(START_MS + 60_000)
    };
    assert_eq!(outcome(&h, &a, &asked).await, "fits");
    h.clock.advance(60_000);
    let sent = Take {
        sent: true,
        not_after: START_MS + 300_000,
        ..asked
    };
    assert_eq!(outcome(&h, &a, &sent).await, "expired");
}

#[tokio::test]
async fn a_tenant_has_its_bounds_exactly() {
    let gib = 1_u64 << 30;
    let (h, a) = cell(1, 2).await;
    let sb = sandbox(TAG, 1);
    let whole = |n: u128, bytes: u64| Take::new(&sb, n, bytes - 100);
    let asked = |take: &Take| Take {
        sent: false,
        ..take.clone()
    };
    // One byte over, by the question and by the commit; then exactly at the bound.
    for take in [whole(1, gib + 1), whole(2, gib)] {
        let fits = take.bytes() <= gib;
        let (question, commit) = if fits {
            ("fits", "committed")
        } else {
            ("over_quota", "over_quota")
        };
        assert_eq!(outcome(&h, &a, &asked(&take)).await, question);
        assert_eq!(outcome(&h, &a, &take).await, commit);
    }
    assert_eq!(used(&h), (1, 1 << 30));
    // Full by the bytes: a version that adds none fits, but for the second bound.
    let mut same = whole(3, 200);
    same.objects = vec![(whole(2, gib).document, 100)];
    same.document = same.objects[0].0.clone();
    same.reused.insert(same.document.clone());
    assert_eq!(outcome(&h, &a, &same).await, "committed");
    let mut third = same.clone();
    third.version = version_id(&sb, 4);
    assert_eq!(outcome(&h, &a, &third).await, "over_quota");
    assert_eq!(used(&h), (2, 1 << 30));
    // Lower numbers end nothing that is there.
    allow_versions(&h, 0, 0);
    h.get(&record_path(&same.version), API).await.expect(200);
    assert_eq!(outcome(&h, &a, &third).await, "over_quota");
    sound(&h);
}

#[tokio::test]
async fn a_tenant_without_a_policy_has_no_durable_version() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, TAG).await;
    let take = Take::new(&sandbox(TAG, 1), 1, MIB);
    assert_eq!(outcome(&h, &a, &take).await, "over_quota");
}

#[tokio::test]
async fn an_object_that_versions_share_counts_once_and_goes_with_the_last_of_them() {
    let (h, a) = cell(1, 100).await;
    let sb = sandbox(TAG, 1);
    let base = layer(TENANT, 1);
    let mut takes = vec![Take::new(&sb, 1, 200 * MIB)];
    for n in 2..=20_u128 {
        // Every version stands on the first layer and on the one before it.
        let below = layer(TENANT, n - 1);
        let mut take = Take::new(&sb, n, MIB).over(&base, 200 * MIB);
        if below != base {
            take = take.over(&below, MIB);
        }
        takes.push(take);
    }
    for take in &takes {
        assert_eq!(outcome(&h, &a, take).await, "committed");
    }
    let every = i64::try_from(20 * 100 + 200 * MIB + 19 * MIB).unwrap();
    assert_eq!(used(&h), (20, every));
    sound(&h);
    // Deleted in an order that is neither the oldest nor the newest first.
    for i in 0..takes.len() {
        let take = &takes[(i * 7 + 3) % takes.len()];
        let answer = release(&h, &take.version, call(100 + i as u128, json!({}))).await;
        assert_eq!(answer["outcome"], "done");
        sound(&h);
    }
    assert_eq!(used(&h), (0, 0));
    let left = h.read(|tx| tx.count(Table::DiskVersionObjects, &[]));
    assert_eq!(left.unwrap(), 0);
}

#[tokio::test]
async fn a_copy_that_was_taken_refuses_the_commit_whole() {
    let (h, a) = cell(1, 10).await;
    let sb = sandbox(TAG, 1);
    let first = Take::new(&sb, 1, MIB);
    assert_eq!(outcome(&h, &a, &first).await, "committed");
    let shared = layer(TENANT, 1);
    let lost = serde_json::from_value(json!({
        "keys": [format!("objects/{shared}.{}", copy(&shared))]
    }))
    .unwrap();
    h.write(|tx| stored_copies::lose(tx, "o1", &lost)).unwrap();
    let before = (used(&h), rows(&h));
    let second = Take::new(&sb, 2, MIB).over(&shared, MIB);
    let answer = h.post(COMMITS, API, second.body(&a)).await;
    assert_eq!(
        answer.expect(200),
        &json!({"outcome": "stale_copies", "stale": [shared]})
    );
    assert_eq!((used(&h), rows(&h)), before);
    sound(&h);
    // The record of the first says that this object has no copy left.
    let record = h.get(&record_path(&first.version), API).await;
    let objects = record.expect(200)["objects"].as_array().unwrap();
    let without: Vec<_> = objects.iter().filter(|o| o.get("copy").is_none()).collect();
    assert_eq!(without.len(), 1);
    assert_eq!(without[0]["name"], shared);
    // A name that only another tenant's record reaches is told as one that was taken.
    let other = SandboxId::from_uuid(
        agentrun_identity::TenantId::parse("tenant02").unwrap(),
        instance(7),
        agentrun_identity::NodeTag::parse(TAG).unwrap(),
    );
    let mut foreign = Take::new(&other.to_string(), 5, MIB);
    foreign.objects = vec![(first.document.clone(), 100)];
    foreign.document = first.document.clone();
    foreign.reused.insert(first.document.clone());
    // That tenant has no policy: with one it would be told of the copy.
    assert_eq!(outcome(&h, &a, &foreign).await, "over_quota");
}

#[tokio::test]
async fn a_new_time_is_the_record_s_and_a_repeat_of_the_call_changes_nothing() {
    let (h, a) = cell(1, 10).await;
    let take = Take::new(&sandbox(TAG, 1), 1, MIB).until(START_MS + 60_000);
    let version = &take.version;
    let unknown = amend(
        &h,
        version,
        call(1, json!({"alone": {"only_later": false}})),
    )
    .await;
    assert_eq!(unknown, json!({"outcome": "not_found"}));
    assert_eq!(outcome(&h, &a, &take).await, "committed");

    // As its node has it now.
    let mut held = take.view();
    held["expires_at_ms"] = json!(START_MS + 120_500);
    held["labels"] = json!({"step": "two"});
    held["keep"] = json!(true);
    let given = call(2, json!({"version": held}));
    let answer = amend(&h, version, given.clone()).await;
    assert_eq!(answer["outcome"], "done");
    assert_eq!(answer["version"]["expires_at_ms"], START_MS + 121_000);
    assert_eq!(answer["version"]["labels"], json!({"step": "two"}));
    assert_eq!(answer["version"]["keep"], true);

    // The store counts by its own clock where no node is there to ask, and once for each key.
    let alone = |n, what: Value| call(n, json!({"alone": what}));
    let more = alone(
        3,
        json!({"only_later": false, "expires_after_secs": 600, "labels": {"x": "y"}}),
    );
    let answer = amend(&h, version, more.clone()).await;
    assert_eq!(answer["version"]["expires_at_ms"], START_MS + 600_000);
    assert_eq!(
        answer["version"]["labels"],
        json!({"step": "two", "x": "y"})
    );
    h.clock.advance(30_000);
    for repeat in [more.clone(), given] {
        let again = amend(&h, version, repeat).await;
        assert_eq!(again["version"], answer["version"]);
        assert_eq!(again["replayed"], true);
    }
    let mut another = more;
    another["request_digest"] = json!(digest("another request"));
    let path = format!("/internal/v1/disk-versions/{version}:amend");
    h.post(&path, API, another)
        .await
        .refused(409, "idempotency_conflict");

    // A node that is silent may hold the version: only a later end is safe to promise.
    let later = |n, secs| alone(n, json!({"only_later": true, "expires_after_secs": secs}));
    assert_eq!(
        amend(&h, version, later(4, 60)).await,
        json!({"outcome": "earlier"})
    );
    let answer = amend(&h, version, later(5, 3_600)).await;
    assert_eq!(answer["version"]["expires_at_ms"], START_MS + 3_630_000);
    let answer = amend(&h, version, later(6, 0)).await;
    assert_eq!(answer["version"].get("expires_at_ms"), None);
    assert_eq!(amend(&h, version, later(7, 60)).await["outcome"], "earlier");
    let labels = json!({"only_later": true, "keep": true});
    h.post(&path, API, alone(8, labels))
        .await
        .refused(400, "invalid_request");
    let body = alone(9, json!({"only_later": false, "expires_after_secs": 10}));
    assert_eq!(amend(&h, version, body).await["outcome"], "done");

    // From the end time on nothing gives it more, though nothing has released it yet.
    h.clock.advance(10_000);
    let body = alone(10, json!({"only_later": false, "expires_after_secs": 600}));
    assert_eq!(amend(&h, version, body).await, json!({"outcome": "ended"}));
    let mut foreign = later(11, 600);
    foreign["tenant_id"] = json!("tenant02");
    assert_eq!(
        amend(&h, version, foreign).await,
        json!({"outcome": "not_found"})
    );
}

#[tokio::test]
async fn a_deleted_version_is_never_recorded_again() {
    let (h, a) = cell(1, 10).await;
    let sb = sandbox(TAG, 1);
    let late = |take: &Take, at: i64| Take {
        not_after: at + 300_000,
        ..take.clone()
    };
    // One that was recorded, and one whose commit was still on its way when its node dropped it.
    let recorded = Take::new(&sb, 1, MIB);
    assert_eq!(outcome(&h, &a, &recorded).await, "committed");
    let answer = release(&h, &recorded.version, call(1, json!({}))).await;
    assert_eq!(answer["outcome"], "done");
    assert_eq!(answer["version"]["id"], recorded.version);
    let on_its_way = Take::new(&sb, 2, MIB);
    let dropped = call(2, json!({"version": on_its_way.view()}));
    let answer = release(&h, &on_its_way.version, dropped.clone()).await;
    assert_eq!(answer["outcome"], "done");
    assert_eq!(used(&h), (0, 0));

    // Its own repeat is answered; another delete is told that nothing is there.
    let again = release(&h, &on_its_way.version, dropped).await;
    assert_eq!(again["version"], answer["version"]);
    assert_eq!(again["replayed"], true);
    let other = release(&h, &recorded.version, call(3, json!({}))).await;
    assert_eq!(other, json!({"outcome": "ended"}));
    let more = json!({"alone": {"only_later": true, "expires_after_secs": 0}});
    for take in [&recorded, &on_its_way] {
        let answer = amend(&h, &take.version, call(4, more.clone())).await;
        assert_eq!(answer, json!({"outcome": "ended"}));
    }

    // The artifact is forgotten after a week; the row that says "ended" is not.
    let day = 86_400_000;
    for days in [0, 8, 29] {
        h.clock.set(START_MS + days * day);
        let prune = serde_json::from_value(json!({"retention_secs": 0, "limit": 100})).unwrap();
        h.write(|tx| retention::prune(tx, &prune)).unwrap();
        for take in [&recorded, &on_its_way] {
            let take = late(take, h.clock_ms());
            assert_eq!(outcome(&h, &a, &take).await, "deleted", "after {days} days");
        }
    }
    h.clock.set(START_MS + ENDED_RETENTION_MS + 1);
    h.write(|tx| disk_versions::prune(tx, 100)).unwrap();
    assert_eq!(rows(&h), 0);

    // IDs that a tenant makes up leave nothing.
    for n in 0..40 {
        let made_up = version_id(&sb, 1_000 + n);
        let answer = release(&h, &made_up, call(100 + n, json!({}))).await;
        assert_eq!(answer, json!({"outcome": "not_found"}));
    }
    assert_eq!(rows(&h), 0);
}

#[tokio::test]
async fn what_is_over_ends_after_the_grace_and_a_bad_one_keeps_none_alive() {
    let (h, a) = cell(1, 100).await;
    let sb = sandbox(TAG, 1);
    let at = |secs: i64| START_MS + secs * 1_000;
    let takes: Vec<Take> = (1..=6)
        .map(|n| Take::new(&sb, n as u128, MIB).until(at(10 * n)))
        .chain([Take::new(&sb, 7, MIB)])
        .collect();
    for take in &takes {
        assert_eq!(outcome(&h, &a, take).await, "committed");
    }
    let page = |limit: i64, after: Option<Value>| {
        let mut body = json!({"grace_secs": 600, "limit": limit});
        if let Some(after) = after {
            body["after"] = after;
        }
        body
    };
    // Past its time and within the grace: nothing is released yet.
    h.clock.set(at(609));
    let none = h.post(EXPIRATIONS, ADMIN, page(10, None)).await;
    assert_eq!(none.expect(200), &json!({"ended": 0, "failed": 0}));

    // The first is one that cannot be ended, and the third was given more time.
    let broken = artifact_id(&takes[0].version);
    h.write(|tx| {
        let of = [Cond::Eq("artifact_id", Cell::text(&broken))];
        tx.update_where(Table::Artifacts, &of, &[("state", Cell::text("purged"))])
    })
    .unwrap();
    let mut more = takes[2].view();
    more["expires_at_ms"] = json!(at(3_600));
    // The clock goes back to when that was still allowed.
    h.clock.set(at(20));
    let answer = amend(&h, &takes[2].version, call(1, json!({"version": more}))).await;
    assert_eq!(answer["outcome"], "done");
    h.clock.set(at(650));
    let first = h.post(EXPIRATIONS, ADMIN, page(2, None)).await;
    let first = first.expect(200);
    assert_eq!((&first["ended"], &first["failed"]), (&json!(1), &json!(1)));
    assert_eq!(first["next"]["version"], takes[1].version);
    let next = page(2, Some(first["next"].clone()));
    let second = h.post(EXPIRATIONS, ADMIN, next).await;
    let second = second.expect(200);
    assert_eq!(
        (&second["ended"], &second["failed"]),
        (&json!(2), &json!(0))
    );
    let last = page(2, Some(second["next"].clone()));
    let last = h.post(EXPIRATIONS, ADMIN, last).await;
    // The sixth is ten seconds short of its grace.
    assert_eq!(last.expect(200), &json!({"ended": 0, "failed": 0}));

    let alive: Vec<bool> = {
        let mut alive = Vec::new();
        for take in &takes {
            let entry = h.read(|tx| {
                tx.get(
                    Table::DiskVersions,
                    &[Cell::text(&take.version)],
                    Lock::None,
                )
            });
            alive.push(
                entry
                    .unwrap()
                    .unwrap()
                    .opt_int("ended_at")
                    .unwrap()
                    .is_none(),
            );
        }
        alive
    };
    assert_eq!(alive, [true, false, true, false, false, true, true]);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_commits_at_the_edge_never_pass_the_bound_together() {
    let (h, a) = cell(1, 1_000).await;
    let sb = sandbox(TAG, 1);
    let half = 600 * MIB;
    for round in 0..10_u128 {
        let takes = [0, 1].map(|i| Take::new(&sb, 10 * round + i + 1, half).typed(&a));
        let answers = h.race(2, |i, tx| disk_versions::commit(tx, &takes[i]));
        let outcomes: Vec<_> = answers.into_iter().map(|a| a.unwrap().outcome).collect();
        let committed = |o: &&DiskVersionCommitOutcome| **o == DiskVersionCommitOutcome::Committed;
        assert_eq!(outcomes.iter().filter(committed).count(), 1, "{outcomes:?}");
        assert!(outcomes.contains(&DiskVersionCommitOutcome::OverQuota));
        sound(&h);
        for take in &takes {
            let body = call(1_000 + round, json!({}));
            release(&h, &take.commit.version.id, body).await;
        }
        assert_eq!(used(&h), (0, 0));
    }
}

#[tokio::test]
async fn an_older_answer_of_the_node_changes_nothing_after_a_later_one() {
    let (h, a) = cell(1, 10).await;
    let take = Take::new(&sandbox(TAG, 1), 1, MIB).until(START_MS + 60_000);
    assert_eq!(outcome(&h, &a, &take).await, "committed");
    let as_changed = |times: u64, end: i64| {
        let mut held = take.view();
        held["expires_at_ms"] = json!(end);
        held["amendments"] = json!(times);
        json!({"version": held})
    };
    let (second, first) = (START_MS + 900_000, START_MS + 120_000);
    // Two calls of one version: the store is told of the second one first.
    let answer = amend(&h, &take.version, call(2, as_changed(2, second))).await;
    assert_eq!(answer["version"]["expires_at_ms"], second);
    let answer = amend(&h, &take.version, call(1, as_changed(1, first))).await;
    assert_eq!(answer["outcome"], "done");
    assert_eq!(answer["version"]["expires_at_ms"], second);
    let answer = amend(&h, &take.version, call(3, as_changed(3, first))).await;
    assert_eq!(answer["version"]["expires_at_ms"], first);
}

/// Whether the version is recorded, and whether its row says that it ended.
fn stands(h: &Harness, version: &str) -> (bool, Option<bool>) {
    let artifact = artifact_id(version);
    h.read(|tx| {
        let artifact = artifacts::load(tx, &artifact, Lock::None, false)?;
        let row = tx.get(Table::DiskVersions, &[Cell::text(version)], Lock::None)?;
        let ended = row.map(|row| row.opt_int("ended_at").unwrap().is_some());
        Ok((artifact.is_some_and(|a| a.state == "ready"), ended))
    })
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commit_and_a_delete_at_once_leave_the_version_deleted() {
    let (h, a) = cell(1, 1_000).await;
    let sb = sandbox(TAG, 1);
    for round in 0..20_u128 {
        let take = Take::new(&sb, round + 1, MIB);
        // In every other round a row is there before, as a report leaves one.
        if round % 2 == 0 {
            h.write(|tx| {
                let row = agentrun_cp_store::backend::Row::new(
                    Table::DiskVersions,
                    vec![
                        Cell::text(&take.version),
                        Cell::text(TENANT),
                        Cell::Int(START_MS),
                        Cell::text("uploading"),
                        Cell::Null,
                        Cell::Null,
                        Cell::Null,
                        Cell::text("[]"),
                        Cell::text(take.view().to_string()),
                    ],
                )?;
                tx.insert(&row)
            })
            .unwrap();
        }
        let commit = take.typed(&a);
        let delete: DiskVersionRecordRelease =
            serde_json::from_value(call(round + 1, json!({"version": take.view()}))).unwrap();
        let answers = h.race(2, |i, tx| {
            if i == 0 {
                disk_versions::commit(tx, &commit).map(|a| format!("{:?}", a.outcome))
            } else {
                let released = disk_versions::release(tx, &take.version, &delete)?;
                assert_eq!(released.outcome, DiskVersionRecordOutcome::Done);
                Ok(String::new())
            }
        });
        let answers: Vec<_> = answers.into_iter().map(Result::unwrap).collect();
        assert!(
            ["Committed", "Deleted"].contains(&&*answers[0]),
            "{answers:?}"
        );
        assert_eq!(
            stands(&h, &take.version),
            (false, Some(true)),
            "round {round}"
        );
        assert_eq!(used(&h), (0, 0), "round {round}");
        sound(&h);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_time_and_the_expiry_at_once_agree_on_what_is_left() {
    let (h, a) = cell(1, 1_000).await;
    let sb = sandbox(TAG, 1);
    for round in 0..20_u128 {
        let now = h.clock_ms();
        let mut take = Take::new(&sb, round + 1, MIB).until(now + 1_000);
        take.not_after = now + 300_000;
        assert_eq!(outcome(&h, &a, &take).await, "committed");
        // No grace here, so the call and the expiry are both allowed at one time and no other:
        // the row is due from the time itself on, and the call is refused from it on.
        h.clock.advance(if round % 2 == 0 { 999 } else { 1_000 });
        let more: DiskVersionRecordAmend = serde_json::from_value(call(
            round + 1,
            json!({"alone": {"only_later": false, "expires_after_secs": 600}}),
        ))
        .unwrap();
        let answers = h.race(2, |i, tx| {
            if i == 0 {
                let answer = disk_versions::amend(tx, &take.version, &more)?;
                Ok(answer.outcome == DiskVersionRecordOutcome::Done)
            } else {
                disk_versions::expire(tx, &take.version, 0)
            }
        });
        let answers: Vec<bool> = answers.into_iter().map(Result::unwrap).collect();
        let [longer, ended] = answers[..] else {
            panic!("two answers")
        };
        assert_ne!(longer, ended, "round {round}");
        assert_eq!(stands(&h, &take.version), (longer, Some(ended)));
        sound(&h);
    }
}

#[tokio::test]
async fn a_commit_costs_the_same_whatever_the_tenant_has() {
    let (h, a) = cell(1_000, 10_000).await;
    let sb = sandbox(TAG, 1);
    let base = layer(TENANT, 1);
    let mut cost = BTreeSet::new();
    for n in 1..=40_u128 {
        let mut take = Take::new(&sb, n, MIB);
        if n > 1 {
            take = take.over(&base, MIB);
        }
        for more in 2..n.min(30) {
            take = take.over(&layer(TENANT, more), MIB);
        }
        let commit = take.typed(&a);
        let statements = h
            .write(|tx| {
                let answer = disk_versions::commit(tx, &commit)?;
                assert_eq!(answer.outcome, DiskVersionCommitOutcome::Committed);
                Ok(tx.statements())
            })
            .unwrap();
        if n > 2 {
            cost.insert(statements);
        }
    }
    assert_eq!(cost.len(), 1, "{cost:?}");
    assert!(cost.iter().all(|cost| *cost <= 24), "{cost:?}");
    let ids = h.read(|tx| tx.pluck(&Select::from(Table::DiskVersions), "version_id"));
    assert_eq!(ids.unwrap().len(), 40);
    let _: Uuid = op(1);
}
