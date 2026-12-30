#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_chains::versions::VersionSource;
use agentrun_identity::{DiskVersionId, ObjectDigest, SandboxId, Uuid};
use agentrun_node::versions::{CommitObject, Durability, VersionRecord};
use axum::Json;
use axum::routing::post;
use http::StatusCode;
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::*;

/// What the cell answers next, and what it was asked.
#[derive(Debug, Default)]
struct Cell {
    answers: Mutex<Vec<(StatusCode, Value)>>,
    asked: Mutex<Vec<Value>>,
}

impl Cell {
    fn next(&self, body: Value) -> (StatusCode, Json<Value>) {
        self.asked.lock().push(body);
        let (status, answer) = self.answers.lock().remove(0);
        (status, Json(answer))
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

fn serve(runtime: &tokio::runtime::Runtime) -> (Arc<Cell>, CellVersions) {
    let cell = Arc::new(Cell::default());
    let route = || {
        let cell = Arc::clone(&cell);
        post(move |Json(body): Json<Value>| async move { cell.next(body) })
    };
    let router = axum::Router::new()
        .route(COMMIT, route())
        .route(REPORT, route())
        .route(ROSTER, route())
        .route("/internal/v1/origins/o1/copies:present", route());
    let address = runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    });
    let url = format!("http://{address}");
    let client = CellClient::new(&url, "token".into(), None, Duration::from_secs(5)).unwrap();
    let versions = CellVersions::new(client, "o1", runtime.handle().clone());
    (cell, versions)
}

fn record() -> VersionRecord {
    let sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    VersionRecord {
        id: DiskVersionId::new(sandbox, Uuid::now_v7()),
        sequence: 7,
        cuts: BTreeMap::new(),
        source: VersionSource::Call,
        taken_at_ms: 5,
        labels: BTreeMap::from([("step".to_owned(), "one".to_owned())]),
        keep: true,
        durability: Durability::Uploading {},
        expires_at_ms: Some(90_000),
        upload_refused: None,
        amendments: 2,
    }
}

fn copy() -> CopyId {
    CopyId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap()
}

#[test]
fn a_commit_names_the_version_and_its_copies_and_its_question_no_copy() {
    let runtime = runtime();
    let (cell, versions) = serve(&runtime);
    let version = record();
    let document = ObjectDigest::of_bytes(b"document");
    let object = CommitObject {
        name: ObjectName::Content(document),
        bytes: 8,
        copy: None,
        new: false,
    };
    let mut commit = VersionCommit {
        version: &version,
        document,
        objects: vec![object],
        not_after_ms: 70_000,
        sent: false,
    };
    *cell.answers.lock() = vec![
        (StatusCode::OK, json!({"outcome": "fits"})),
        (
            StatusCode::OK,
            json!({"outcome": "committed", "document": document.to_string()}),
        ),
    ];
    assert_eq!(versions.commit(&commit).unwrap(), CommitAnswer::Fits);
    commit.sent = true;
    commit.objects[0].copy = Some(copy());
    let committed = CommitAnswer::Committed { document };
    assert_eq!(versions.commit(&commit).unwrap(), committed);

    let asked = cell.asked.lock().clone();
    let name = document.to_string();
    assert_eq!(
        asked[0],
        json!({
            "version": {
                "id": version.id.to_string(), "sequence": 7, "taken_at_ms": 5,
                "labels": {"step": "one"}, "keep": true, "durability": "uploading",
                "expires_at_ms": 90_000, "amendments": 2,
            },
            "origin_id": "o1",
            "document": name,
            "objects": [{"name": name, "bytes": 8}],
            "commit_not_after": 70_000,
            "sent": false,
        })
    );
    let sent = json!([{"name": name, "bytes": 8, "copy": copy().to_string(), "new": false}]);
    assert_eq!(asked[1]["objects"], sent);
    assert_eq!(asked[1]["sent"], true);
}

#[test]
fn every_outcome_is_read_and_no_refusal_is_an_answer() {
    let runtime = runtime();
    let (cell, versions) = serve(&runtime);
    let version = record();
    let ask = |status: StatusCode, answer: Value| {
        *cell.answers.lock() = vec![(status, answer)];
        versions.commit(&VersionCommit {
            version: &version,
            document: ObjectDigest::of_bytes(b"document"),
            objects: Vec::new(),
            not_after_ms: 70_000,
            sent: true,
        })
    };
    for (answer, read) in [
        (json!({"outcome": "over_quota"}), CommitAnswer::OverQuota),
        (json!({"outcome": "deleted"}), CommitAnswer::Deleted),
        (json!({"outcome": "expired"}), CommitAnswer::Expired),
        (json!({"outcome": "superseded"}), CommitAnswer::Superseded),
        (json!({"outcome": "foreign"}), CommitAnswer::Foreign),
        (
            json!({"outcome": "late", "store_time_ms": 9}),
            CommitAnswer::Late { store_time_ms: 9 },
        ),
        (
            json!({"outcome": "stale_copies", "stale": ["a"]}),
            CommitAnswer::StaleCopies(vec!["a".to_owned()]),
        ),
    ] {
        assert_eq!(ask(StatusCode::OK, answer).unwrap(), read);
    }
    // What an outcome lacks is not made up.
    for answer in ["committed", "late"] {
        ask(StatusCode::OK, json!({"outcome": answer})).unwrap_err();
    }
    ask(StatusCode::OK, json!({"outcome": "maybe"})).unwrap_err();
    for status in [
        StatusCode::FORBIDDEN,
        StatusCode::BAD_REQUEST,
        StatusCode::SERVICE_UNAVAILABLE,
    ] {
        ask(status, json!({"outcome": "deleted"})).unwrap_err();
    }
}

#[test]
fn a_copy_is_asked_for_at_the_origin_of_the_node() {
    let runtime = runtime();
    let (cell, versions) = serve(&runtime);
    let [here, gone] = [b"a", b"b"].map(|bytes| ObjectName::Content(ObjectDigest::of_bytes(bytes)));
    let copies = json!({"copies": [{"name": here.to_string(), "copy": copy().to_string()}]});
    *cell.answers.lock() = vec![(StatusCode::OK, copies)];
    let present = versions.present(&[here, gone]).unwrap();
    assert_eq!(present, [Some(copy()), None]);
    *cell.answers.lock() = vec![(StatusCode::FORBIDDEN, json!({}))];
    versions.present(&[here]).unwrap_err();
}

#[test]
fn a_node_without_an_origin_or_a_cell_keeps_its_versions() {
    let runtime = runtime();
    let _entered = runtime.enter();
    let client = CellClient::new("http://cell", String::new(), None, Duration::from_secs(1));
    let client = client.unwrap();
    assert!(cell_versions(Some(&client), Some("o1")).is_some_and(|cell| cell.available()));
    assert!(cell_versions(Some(&client), None).is_none());
    assert!(cell_versions(None, Some("o1")).is_none());
}

#[test]
fn a_report_and_a_roster_name_what_the_store_reads_and_answer_what_it_asks_for() {
    let runtime = runtime();
    let (cell, versions) = serve(&runtime);
    let index = CellIndex::new(versions.client.clone(), runtime.handle().clone());
    assert!(index.available() && index.ready());
    let version = record();
    let id = version.id.to_string();
    let sandbox = version.id.sandbox();
    let dropped = DiskVersionId::new(sandbox, Uuid::now_v7());
    let digest = |of: &str| ObjectDigest::of_bytes(of.as_bytes()).to_string();
    let changes = [
        (
            sandbox,
            ListChange {
                base: Some(digest("before")),
                digest: digest("now"),
                size_bytes: 9,
                held_bytes: 4,
                gone: false,
                versions: vec![version.clone()],
                ended: vec![agentrun_node::versions::EndedVersion {
                    record: version.clone(),
                    ended_at_ms: 6,
                }],
                dropped: vec![dropped],
            },
        ),
        (
            sandbox,
            ListChange {
                digest: digest(""),
                size_bytes: 1,
                gone: true,
                ..ListChange::default()
            },
        ),
    ];
    let whole = || json!({"whole": [sandbox.to_string()]});
    *cell.answers.lock() = vec![
        (StatusCode::OK, whole()),
        (StatusCode::OK, json!({"whole": ["none"]})),
        (StatusCode::SERVICE_UNAVAILABLE, json!({})),
        (StatusCode::OK, whole()),
    ];
    assert_eq!(index.report(&changes).unwrap(), [sandbox]);
    assert!(index.report(&changes).is_err());
    assert!(index.report(&changes).is_err());
    let page = RosterPage {
        after: Some(sandbox),
        upto: None,
        disks: vec![(sandbox, digest("now"))],
    };
    assert_eq!(index.roster(&page).unwrap(), [sandbox]);

    let asked = cell.asked.lock().clone();
    let shown = json!({
        "id": id, "sequence": 7, "taken_at_ms": 5, "labels": {"step": "one"}, "keep": true,
        "durability": "uploading", "expires_at_ms": 90_000, "amendments": 2,
    });
    let first = json!({
        "sandbox_id": sandbox.to_string(), "base": digest("before"), "digest": digest("now"),
        "size_bytes": 9, "held_bytes": 4, "versions": [shown],
        "ended": [{"version": shown, "ended_at_ms": 6}], "dropped": [dropped.to_string()],
    });
    let gone = json!({
        "sandbox_id": sandbox.to_string(), "digest": digest(""), "size_bytes": 1,
        "held_bytes": 0, "gone": true,
    });
    assert_eq!(asked[0], json!({"disks": [first, gone]}));
    let named = json!({"sandbox_id": sandbox.to_string(), "digest": digest("now")});
    assert_eq!(
        asked[3],
        json!({"after": sandbox.to_string(), "disks": [named]})
    );
}
