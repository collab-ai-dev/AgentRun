//! Durable disk versions behind the API server: a change and a delete go to the node that took
//! the version and then to its record at the control store, and each answer says what holds,
//! whatever became of the node, of its copy and of the record. A create from one goes to that
//! node, and with the record to another one where that node cannot take it. The store is the
//! real one.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::HashMap;
use std::sync::Arc;

use agentrun_cp_api::registry::TagNode;
use agentrun_cp_placement::engine::{PlaceRequest, Reason};
use agentrun_identity::{DiskVersionId, ObjectDigest, SandboxId, Uuid};
use agentrun_scheduling::{RejectionCode, ResourceVector};
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use serde_json::{Value, json};
use support::life::now_ms;
use support::*;

const GIB: u64 = 1 << 30;
const HOUR: i64 = 3_600_000;

/// A node with a store of versions, which knows a call again by its operation.
#[derive(Default)]
struct Versions {
    held: Mutex<HashMap<String, Value>>,
    journal: Mutex<HashMap<String, Value>>,
    asked: Mutex<Vec<Method>>,
}

impl Versions {
    /// Holds `version` with `durability`, ending at `until`.
    fn hold(&self, version: DiskVersionId, durability: &str, until: Option<i64>) -> Value {
        let mut view = json!({
            "id": version, "sequence": 3, "taken_at_ms": 1_000, "data_disk_bytes": GIB,
            "labels": {"step": "1"}, "keep": false, "durability": durability,
        });
        if let Some(until) = until {
            view["expires_at_ms"] = json!(until);
        }
        self.held.lock().insert(version.to_string(), view.clone());
        view
    }

    fn holds(&self, version: DiskVersionId) -> bool {
        self.held.lock().contains_key(&version.to_string())
    }

    /// The methods that reached it since the last look.
    fn asked(&self) -> Vec<Method> {
        std::mem::take(&mut *self.asked.lock())
    }
}

async fn on_version(State(node): State<Arc<Versions>>, request: Request) -> Response {
    let (method, path) = (request.method().clone(), request.uri().path().to_owned());
    let bytes = axum::body::to_bytes(request.into_body(), 1 << 20).await;
    let body: Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
    let version = path.rsplit('/').next().unwrap().to_owned();
    node.asked.lock().push(method.clone());
    let operation = body["mutation"]["operation_id"]
        .as_str()
        .unwrap()
        .to_owned();
    if let Some(answer) = node.journal.lock().get(&operation) {
        let replayed = [("idempotency-replayed", "true")];
        return (replayed, axum::Json(answer.clone())).into_response();
    }
    let mut held = node.held.lock();
    let answer = match method {
        Method::DELETE => held.remove(&version),
        _ => held.get_mut(&version).map(|view| {
            let amend = &body["amend"];
            view["amendments"] = json!(view["amendments"].as_u64().unwrap_or(0) + 1);
            for (name, value) in amend["labels"].as_object().into_iter().flatten() {
                view["labels"][name] = value.clone();
            }
            if !amend["keep"].is_null() {
                view["keep"] = amend["keep"].clone();
            }
            if let Some(secs) = amend["expires_after_secs"].as_i64() {
                view["expires_at_ms"] = json!(ends_in(secs));
            }
            view.clone()
        }),
    };
    match answer {
        Some(answer) => {
            node.journal.lock().insert(operation, answer.clone());
            axum::Json(answer).into_response()
        }
        None => refusal(StatusCode::NOT_FOUND, "not_found"),
    }
}

/// The time that a node gives a version which is to end in `secs`.
fn ends_in(secs: i64) -> i64 {
    let now = u64::try_from(now_ms()).unwrap();
    let ends = agentrun_domain::version_expiry_ms(now, u64::try_from(secs).unwrap());
    i64::try_from(ends.unwrap()).unwrap()
}

/// A cell whose first node keeps the versions of one sandbox.
struct Bed {
    cell: Cell,
    node: Arc<Versions>,
    sandbox: SandboxId,
}

impl Bed {
    async fn new() -> Bed {
        let cell = Cell::new().await;
        cell.placer.push(Script::Ready { on: 0 });
        let sandbox = cell.create().await;
        let node = Arc::new(Versions::default());
        let bed = Bed {
            cell,
            node,
            sandbox,
        };
        bed.wakes();
        bed
    }

    fn version(&self, n: u128) -> DiskVersionId {
        let mut bytes = n.to_be_bytes();
        bytes[6] |= 0x70;
        bytes[8] |= 0x80;
        DiskVersionId::new(self.sandbox, Uuid::from_bytes(bytes))
    }

    /// The node answers.
    fn wakes(&self) {
        let node = &self.cell.nodes[0];
        let router = Router::new()
            .route(
                "/internal/v1/sandboxes/{id}/disk-versions/{version}",
                axum::routing::any(on_version),
            )
            .with_state(Arc::clone(&self.node))
            .merge(node.router());
        self.cell.transport.serve(node.origin.clone(), router);
    }

    /// The node answers no more, and may come back.
    fn sleeps(&self) {
        self.cell.transport.remove(&self.cell.nodes[0].origin);
    }

    /// An operator retired the node, and this replica read the registry when the sandbox was
    /// older than two clocks may differ: only then does a tag that is not there prove anything.
    async fn retired(&self) {
        self.cell.host_gone(0).await;
        let registry = self.cell.server.state().service.owner().registry();
        for _ in 0..100 {
            if matches!(registry.tag_node(&self.sandbox).await, TagNode::Unknown) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            registry.refresh().await.unwrap();
        }
        panic!("the retired node stays in the replica's table");
    }

    /// The node's commit of what it holds of `version`: `sent`, or the question before a send.
    async fn commit(&self, view: &Value, sent: bool) -> Value {
        let version: DiskVersionId = view["id"].as_str().unwrap().parse().unwrap();
        let bytes = version.to_string();
        let document = ObjectDigest::of_bytes(bytes.as_bytes()).to_string();
        let instance = version.uuid().to_string().replace('-', "");
        let layer = format!("uuid7:{}-{instance}", version.sandbox().tenant());
        let objects = [(&document, 100), (&layer, GIB)].map(|(name, bytes)| {
            let mut object = json!({"name": name, "bytes": bytes});
            if sent {
                object["copy"] = json!(version.uuid());
                object["new"] = json!(true);
            }
            object
        });
        let mut view = view.clone();
        view["durability"] = json!("uploading");
        let body = json!({
            "version": view, "origin_id": "o1", "document": document, "objects": objects,
            "commit_not_after": now_ms() + 300_000, "sent": sent,
        });
        let token = &self.cell.nodes[0].identity_token;
        let path = "/internal/v1/disk-versions:commit";
        let reply = (self.cell)
            .call(Method::POST, path, Some(token), Some(body))
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body
    }

    /// A version that the node holds as durable and the control store has recorded.
    async fn durable(&self, n: u128, until: Option<i64>) -> DiskVersionId {
        let version = self.version(n);
        let view = self.node.hold(version, "durable", until);
        assert_eq!(self.commit(&view, true).await["outcome"], "committed");
        version
    }

    /// What the control store has of `version`: none where it has nothing.
    async fn record(&self, version: DiskVersionId) -> Option<Value> {
        let path = format!(
            "/internal/v1/disk-versions/{version}?tenant_id={}",
            self.sandbox.tenant()
        );
        let (status, record) = self.cell.store_call(Method::GET, &path, Value::Null).await;
        match status {
            StatusCode::OK => Some(record["version"].clone()),
            StatusCode::NOT_FOUND => None,
            other => panic!("{other}: {record}"),
        }
    }

    async fn call(&self, method: Method, version: DiskVersionId, body: Value, key: &str) -> Reply {
        let path = format!("/v1/sandboxes/{}/disk-versions/{version}", self.sandbox);
        let body = (!body.is_null()).then_some(body);
        let headers = [("idempotency-key", key)];
        (self.cell)
            .call_with(method, &path, Some(TENANT_TOKEN), body, &headers)
            .await
    }

    async fn amend(&self, version: DiskVersionId, body: Value, key: &str) -> Reply {
        self.call(Method::PATCH, version, body, key).await
    }

    async fn delete(&self, version: DiskVersionId, key: &str) -> Reply {
        self.call(Method::DELETE, version, Value::Null, key).await
    }
}

fn answered(reply: &Reply, status: StatusCode, code: &str) {
    assert_eq!(reply.status, status, "{}", reply.body);
    assert_eq!(reply.body["code"], code, "{}", reply.body);
}

fn until(version: &Value) -> i64 {
    version["expires_at_ms"].as_i64().unwrap()
}

#[tokio::test]
async fn a_change_is_the_node_s_and_the_record_s_or_is_not_answered() {
    let bed = Bed::new().await;
    let hour = json!({"expires_after_secs": 3_600});

    // A local version is its node's own.
    let local = bed.version(1);
    bed.node.hold(local, "local", None);
    let reply = bed.amend(local, hour.clone(), "k1").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(bed.record(local).await, None);

    // A durable one ends at one time, wherever it is read, and no tenant sees the node's count.
    let durable = bed.durable(2, Some(ends_in(60))).await;
    let change = json!({"expires_after_secs": 3_600, "labels": {"名": "值"}, "keep": true});
    let reply = bed.amend(durable, change, "k2").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let held = bed.node.held.lock()[&durable.to_string()].clone();
    let record = bed.record(durable).await.unwrap();
    for version in [&reply.body, &record] {
        assert_eq!(until(version), until(&held), "{version}");
        assert_eq!(version["labels"], json!({"step": "1", "名": "值"}));
        assert_eq!(version["keep"], true);
        assert_eq!(version["durability"], "durable");
    }
    assert_eq!(reply.body["amendments"], Value::Null);

    // One on its way has no record yet, and its commit carries the change.
    let waiting = bed.version(3);
    bed.node.hold(waiting, "uploading", None);
    let reply = bed.amend(waiting, hour.clone(), "k3").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["durability"], "uploading");
    assert_eq!(bed.record(waiting).await, None);

    // Its commit was applied and the answer lost: the record has the new time too.
    let lost = bed.version(4);
    let view = bed.node.hold(lost, "uploading", Some(ends_in(60)));
    assert_eq!(bed.commit(&view, true).await["outcome"], "committed");
    let reply = bed.amend(lost, hour.clone(), "k4").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(until(&bed.record(lost).await.unwrap()), until(&reply.body));
    assert!(until(&reply.body) > now_ms() + HOUR / 2);

    // A node that holds as durable what the store has not is told that it ended.
    let ended = bed.version(5);
    bed.node.hold(ended, "durable", None);
    bed.node.asked();
    answered(
        &bed.amend(ended, hour, "k5").await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    assert_eq!(bed.node.asked(), [Method::PATCH, Method::DELETE]);
    assert!(!bed.node.holds(ended));
}

#[tokio::test]
async fn a_version_that_no_node_has_any_more_is_changed_at_its_record() {
    let bed = Bed::new().await;
    let change = json!({"expires_after_secs": 3_600, "labels": {"b": "2"}, "keep": true});
    let version = bed.durable(1, Some(ends_in(60))).await;
    // A rule dropped the node's copy, or its sandbox ended with all of them.
    bed.node.held.lock().clear();
    let first = bed.amend(version, change.clone(), "k1").await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["labels"], json!({"step": "1", "b": "2"}));
    assert_eq!(first.body["keep"], true);
    assert_eq!(first.body["durability"], "durable");
    // No node keeps the operation: the record does, and a repeat counts from no other moment.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let again = bed.amend(version, change.clone(), "k1").await;
    assert_eq!(again.body, first.body);
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
    let other = bed.amend(version, json!({"keep": false}), "k1").await;
    assert_eq!(other.status, StatusCode::CONFLICT, "{}", other.body);
    // Neither has it.
    let nothing = bed.amend(bed.version(2), change.clone(), "k2").await;
    answered(&nothing, StatusCode::NOT_FOUND, "not_found");

    // The same where the node itself is gone for good.
    let host = bed.durable(3, None).await;
    bed.retired().await;
    let reply = bed.amend(host, change.clone(), "k3").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(until(&bed.record(host).await.unwrap()), until(&reply.body));
    let nothing = bed.amend(bed.version(4), change, "k4").await;
    answered(&nothing, StatusCode::NOT_FOUND, "not_found");
}

/// A silent node may hold the version and report it later: only what no report takes back is
/// answered.
#[tokio::test]
async fn a_silent_node_leaves_only_a_later_end_to_be_promised() {
    let bed = Bed::new().await;
    let version = bed.durable(1, Some(ends_in(3_600))).await;
    bed.sleeps();
    for (n, change) in [
        json!({"expires_after_secs": 60}),
        json!({"labels": {"b": "2"}}),
        json!({"keep": true}),
        json!({"expires_after_secs": 7_200, "keep": true}),
        json!({"durable": true}),
    ]
    .into_iter()
    .enumerate()
    {
        let reply = bed.amend(version, change.clone(), &format!("n{n}")).await;
        assert_eq!(
            reply.status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{change}: {}",
            reply.body
        );
        assert_eq!(reply.body["retryable"], true, "{change}");
    }
    let record = bed.record(version).await.unwrap();
    assert!(until(&record) <= ends_in(3_600));
    assert_eq!(record["keep"], false);

    let later = json!({"expires_after_secs": 7_200});
    let reply = bed.amend(version, later.clone(), "k1").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert!(until(&reply.body) > ends_in(3_600));
    // No end at all is the latest one.
    let reply = bed
        .amend(version, json!({"expires_after_secs": 0}), "k2")
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["expires_at_ms"], Value::Null);
    // Without a record it may be on its way there.
    let unknown = bed.amend(bed.version(2), later, "k3").await;
    assert_eq!(
        unknown.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        unknown.body
    );
}

#[tokio::test]
async fn a_delete_goes_to_the_node_and_then_to_the_record() {
    let bed = Bed::new().await;
    // A local version has nothing at the store.
    let local = bed.version(1);
    bed.node.hold(local, "local", None);
    let reply = bed.delete(local, "k1").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["durability"], "local");

    // A durable one goes from both, and a repeat answers as the first.
    let durable = bed.durable(2, None).await;
    let first = bed.delete(durable, "k2").await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert!(!bed.node.holds(durable));
    assert_eq!(bed.record(durable).await, None);
    let again = bed.delete(durable, "k2").await;
    assert_eq!((again.status, &again.body), (StatusCode::OK, &first.body));
    answered(
        &bed.delete(durable, "k3").await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    // One on its way: the commit that comes after the delete records nothing.
    let waiting = bed.version(3);
    let view = bed.node.hold(waiting, "uploading", None);
    assert_eq!(bed.commit(&view, false).await["outcome"], "fits");
    let reply = bed.delete(waiting, "k4").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    for sent in [true, false] {
        assert_eq!(bed.commit(&view, sent).await["outcome"], "deleted");
    }
    assert_eq!(bed.record(waiting).await, None);

    // The node has dropped its copy: the record alone goes. Without one there is nothing.
    let alone = bed.durable(4, None).await;
    bed.node.held.lock().clear();
    let reply = bed.delete(alone, "k5").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(bed.record(alone).await, None);
    let nothing = bed.delete(bed.version(5), "k6").await;
    answered(&nothing, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn a_record_is_never_released_while_its_node_may_have_the_version() {
    let bed = Bed::new().await;
    let version = bed.durable(1, None).await;
    let view = bed.node.held.lock()[&version.to_string()].clone();
    bed.sleeps();
    let reply = bed.delete(version, "k1").await;
    assert_eq!(
        reply.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        reply.body
    );
    assert!(bed.record(version).await.is_some());
    // The node is there again, and the same key ends the version.
    bed.wakes();
    let reply = bed.delete(version, "k1").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(bed.record(version).await, None);
    assert_eq!(bed.commit(&view, true).await["outcome"], "deleted");

    // An operator retired the node: nothing can bring its copy back.
    let gone = bed.durable(2, None).await;
    bed.retired().await;
    let reply = bed.delete(gone, "k2").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(bed.record(gone).await, None);
    let nothing = bed.delete(bed.version(3), "k3").await;
    answered(&nothing, StatusCode::NOT_FOUND, "not_found");
}

/// A tag that this replica has not read yet names a node that may well be there.
#[tokio::test]
async fn a_node_that_a_replica_may_not_know_yet_is_not_taken_for_gone() {
    let bed = Bed::new().await;
    let tenant = bed.sandbox.tenant();
    let tag = agentrun_identity::NodeTag::parse("zzzzzzzz").unwrap();
    // Born after every read of the registry, and long before them.
    let young = SandboxId::from_uuid(tenant, uuid7_at(now_ms() + 600_000), tag);
    let old = SandboxId::from_uuid(tenant, uuid7_at(now_ms() - 86_400_000), tag);
    for (sandbox, status) in [
        (young, StatusCode::SERVICE_UNAVAILABLE),
        (old, StatusCode::NOT_FOUND),
    ] {
        let version = DiskVersionId::new(sandbox, Uuid::from_bytes([7; 16]));
        for (method, body) in [
            (Method::DELETE, None),
            (Method::PATCH, Some(json!({"keep": true}))),
        ] {
            let path = format!("/v1/sandboxes/{sandbox}/disk-versions/{version}");
            let key = [("idempotency-key", "k")];
            let reply = (bed.cell)
                .call_with(method.clone(), &path, Some(TENANT_TOKEN), body, &key)
                .await;
            assert_eq!(reply.status, status, "{method} {sandbox}: {}", reply.body);
        }
    }
    assert!(bed.node.asked().is_empty());
}

/// A version-7 UUID of the moment `at_ms`.
fn uuid7_at(at_ms: i64) -> Uuid {
    let mut bytes = [0u8; 16];
    bytes[..6].copy_from_slice(&at_ms.to_be_bytes()[2..]);
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    Uuid::from_bytes(bytes)
}

/// A placement that ends since a node has not the version.
fn not_here(on: usize) -> Script {
    Script::Fail {
        attempts: vec![on],
        why: Reason::Rejected {
            code: RejectionCode::DiskVersionNotFound,
            detail: "disk version x is not on this node".to_owned(),
            by_node: true,
        },
    }
}

/// What a create from a version came to.
struct Started {
    reply: Reply,
    /// What the placement step was asked, with each start.
    asked: Vec<(PlaceRequest, Value)>,
}

impl Started {
    /// The node each placement was pinned to.
    fn pins(&self) -> Vec<Option<String>> {
        let pin = |request: &PlaceRequest| request.constraints.pinned_node.clone();
        (self.asked.iter())
            .map(|(request, _)| pin(request).map(|node| node.to_string()))
            .collect()
    }

    fn records(&self) -> Vec<Value> {
        (self.asked.iter())
            .map(|(_, start)| start["disk_versions"]["durable"].clone())
            .collect()
    }
}

impl Bed {
    /// A create whose data disk begins as `version` and whose root as `root`.
    async fn start(&self, version: DiskVersionId, root: Option<DiskVersionId>) -> Started {
        self.start_of(version, root, 1).await
    }

    async fn start_of(
        &self,
        version: DiskVersionId,
        root: Option<DiskVersionId>,
        gib: u64,
    ) -> Started {
        let mut body = json!({
            "source": {"kind": "boot", "template": "base"},
            "data_disk": {"path": "/work", "size_gib": gib, "from_version": version},
        });
        if let Some(root) = root {
            body["disk_versions"] = json!({"root_from_version": root});
        }
        self.cell.placer.requests.lock().clear();
        let token = Some(TENANT_TOKEN);
        let reply = (self.cell)
            .call(Method::POST, "/v1/sandboxes", token, Some(body))
            .await;
        let requests = std::mem::take(&mut *self.cell.placer.requests.lock());
        let start = |request: PlaceRequest| {
            let workload: Value = serde_json::from_slice(&request.workload).unwrap();
            (request, workload["start"].clone())
        };
        Started {
            reply,
            asked: requests.into_iter().map(start).collect(),
        }
    }

    /// The version's node takes creates and has no room for one.
    fn fills(&self) {
        let node = &self.cell.nodes[0];
        (self.cell.placer).restate(node, |fact| fact.free = ResourceVector::of(&[]).unwrap());
    }

    /// The store answers all but the reads of a version.
    fn records_are_away(&self) {
        let away = || async { refusal(StatusCode::SERVICE_UNAVAILABLE, "store_unavailable") };
        let router = Router::new()
            .route(
                "/internal/v1/disk-versions/{version}",
                axum::routing::get(away),
            )
            .fallback_service(self.cell.store.clone());
        self.cell.transport.serve(STORE, router);
    }

    fn home(&self) -> Option<String> {
        Some(self.cell.nodes[0].node_id.clone())
    }
}

#[tokio::test]
async fn a_version_whose_node_has_room_starts_there_and_nobody_asks_the_store() {
    let bed = Bed::new().await;
    let version = bed.durable(1, None).await;
    bed.records_are_away();
    let started = bed.start(version, None).await;
    assert_eq!(started.reply.status, StatusCode::CREATED);
    assert_eq!(started.pins(), [bed.home()]);
    assert_eq!(started.records(), [Value::Null]);
}

#[tokio::test]
async fn a_durable_version_of_a_full_or_a_silent_node_starts_elsewhere_and_another_one_waits() {
    let bed = Bed::new().await;
    let version = bed.durable(1, None).await;
    let local = bed.version(2);
    bed.node.hold(local, "local", None);
    for silent in [false, true] {
        match silent {
            false => bed.fills(),
            true => drop(bed.cell.placer.facts.lock().remove(0)),
        }
        let started = bed.start(version, None).await;
        assert_eq!(started.reply.status, StatusCode::CREATED);
        assert_eq!(started.pins(), [None]);
        // The start has what a node needs that has nothing of the version, and goes to one that
        // reads its origin.
        let (request, _) = &started.asked[0];
        assert_eq!(request.constraints.origin.as_deref(), Some("o1"));
        let record = &started.records()[0];
        assert_eq!(record["version_id"], version.to_string());
        assert_eq!(record["size_bytes"], GIB);
        assert_eq!(record["origin_id"], "o1");
        assert_eq!(record["objects"].as_array().unwrap().len(), 2);

        // One that is on its node alone waits for it.
        let started = bed.start(local, None).await;
        assert_eq!(started.pins(), [bed.home()]);
        assert_eq!(started.records(), [Value::Null]);
    }
    // The size is the version's, and the refusal names it.
    let started = bed.start_of(version, None, 2).await;
    answered(&started.reply, StatusCode::BAD_REQUEST, "invalid_request");
    let message = started.reply.body["message"].as_str().unwrap();
    assert!(message.contains("a disk of 1 GiB"), "{message}");
    assert!(started.asked.is_empty());
    // A store that cannot be read is no reason to fail: the version's node may take it yet.
    bed.records_are_away();
    let started = bed.start(version, None).await;
    assert_eq!(started.pins(), [bed.home()]);
}

#[tokio::test]
async fn a_version_that_its_node_has_not_is_placed_once_more_with_its_record() {
    let bed = Bed::new().await;
    let version = bed.durable(1, None).await;
    bed.cell.placer.push(not_here(0));
    bed.cell.placer.push(Script::Ready { on: 1 });
    let started = bed.start(version, None).await;
    assert_eq!(
        started.reply.status,
        StatusCode::CREATED,
        "{}",
        started.reply.body
    );
    assert_eq!(started.pins(), [bed.home(), None]);
    let records = started.records();
    assert_eq!(records[0], Value::Null);
    assert_eq!(records[1]["version_id"], version.to_string());
    // An attempt of its own, within the time of the first.
    let (first, second) = (&started.asked[0].0, &started.asked[1].0);
    assert_ne!(first.operation, second.operation);
    assert_eq!(first.arrival, second.arrival);
    assert!(second.not_after <= first.not_after);

    // Never a third time, and a failed answer names the sandboxes of both.
    bed.cell.placer.push(not_here(0));
    bed.cell.placer.push(not_here(1));
    let started = bed.start(version, None).await;
    answered(&started.reply, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(started.asked.len(), 2);
    let tenant = bed.sandbox.tenant();
    let ids = [0, 1].map(|n: usize| {
        let operation = started.asked[n].0.operation;
        json!(bed.cell.nodes[n].attempt(tenant, operation))
    });
    assert_eq!(started.reply.body["sandbox_ids"], json!(ids));

    // No record: it is gone.
    bed.cell.placer.push(not_here(0));
    let started = bed.start(bed.version(2), None).await;
    answered(&started.reply, StatusCode::NOT_FOUND, "not_found");
    let message = started.reply.body["message"].as_str().unwrap();
    assert!(message.contains("its rules dropped it"), "{message}");
    assert_eq!(started.asked.len(), 1);

    // Nobody can say: the create is to be sent again.
    bed.records_are_away();
    bed.cell.placer.push(not_here(0));
    let started = bed.start(version, None).await;
    assert_eq!(started.reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(started.reply.body["retryable"], true);
    assert_eq!(started.asked.len(), 1);
}

#[tokio::test]
async fn a_root_s_version_keeps_the_create_on_its_node() {
    let bed = Bed::new().await;
    let version = bed.durable(1, None).await;
    let root = bed.version(2);
    // Two versions: the second placement has the record and the pin.
    bed.cell.placer.push(not_here(0));
    let started = bed.start(version, Some(root)).await;
    assert_eq!(started.reply.status, StatusCode::CREATED);
    assert_eq!(started.pins(), [bed.home(), bed.home()]);
    assert_eq!(started.records()[1]["version_id"], version.to_string());
    // A full node of the root is waited for.
    bed.fills();
    let started = bed.start(version, Some(root)).await;
    assert_eq!(started.pins(), [bed.home()]);
    assert_eq!(started.records(), [Value::Null]);
    // One version for both disks was never uploaded: no second try.
    bed.cell.placer.push(not_here(0));
    let started = bed.start(root, Some(root)).await;
    answered(&started.reply, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(started.asked.len(), 1);
}

#[tokio::test]
async fn a_durable_version_outlives_its_node() {
    let bed = Bed::new().await;
    let version = bed.durable(1, None).await;
    bed.retired().await;
    bed.cell.placer.push(Script::Ready { on: 1 });
    let started = bed.start(version, None).await;
    assert_eq!(
        started.reply.status,
        StatusCode::CREATED,
        "{}",
        started.reply.body
    );
    assert_eq!(started.pins(), [None]);
    assert_eq!(started.records()[0]["version_id"], version.to_string());
    // A version of that node which nobody uploaded went with it, and so did every root.
    let gone = bed.start(bed.version(2), None).await;
    answered(&gone.reply, StatusCode::NOT_FOUND, "not_found");
    let gone = bed.start(version, Some(bed.version(2))).await;
    answered(&gone.reply, StatusCode::NOT_FOUND, "not_found");
    assert!(gone.asked.is_empty());
    bed.records_are_away();
    let unread = bed.start(version, None).await;
    assert_eq!(unread.reply.status, StatusCode::SERVICE_UNAVAILABLE);
}
