//! Disk versions in a cell: a create carries its data disk to a node that keeps versions, a disk
//! that begins as a version starts on the node that holds it, and the calls of one sandbox go to
//! the node that runs it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_cp_placement::engine::{PlaceRequest, Reason};
use agentrun_identity::{DiskVersionId, NodeTag, SandboxId, Uuid};
use agentrun_scheduling::{DISK, RejectionCode};
use axum::Router;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use serde_json::{Value, json};
use support::*;

const GIB: u64 = 1 << 30;

fn boot(more: Value) -> Value {
    let mut body = json!({"source": {"kind": "boot", "template": "base"}});
    for (name, value) in more.as_object().unwrap() {
        body[name] = value.clone();
    }
    body
}

/// Creates `body`; what the placement step was asked, and the workload.
async fn started(cell: &Cell, body: Value) -> (PlaceRequest, Value) {
    cell.placer.push(Script::Ready { on: 0 });
    let reply = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(body),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let request = cell.placer.requests.lock().last().unwrap().clone();
    let workload = serde_json::from_slice(&request.workload).unwrap();
    (request, workload)
}

/// `body` is refused with `status` before any node is asked; the refusal.
async fn refused(cell: &Cell, body: Value, status: StatusCode) -> Value {
    let before = cell.placer.requests.lock().len();
    let reply = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(body.clone()),
        )
        .await;
    assert_eq!(reply.status, status, "{body}: {}", reply.body);
    assert_eq!(cell.placer.requests.lock().len(), before, "{body}");
    reply.body
}

fn version_of(sandbox: SandboxId, n: u128) -> String {
    DiskVersionId::new(sandbox, Uuid::from_bytes(n.to_be_bytes())).to_string()
}

#[tokio::test]
async fn a_create_carries_its_data_disk_to_a_node_that_keeps_versions() {
    let cell = Cell::new().await;
    let (plain, _) = started(&cell, boot(json!({}))).await;
    let asked = boot(json!({
        "data_disk": {"path": "/work", "size_gib": 2},
        "disk_versions": {"rules": {"keep_last_count": 5}},
    }));
    let (request, workload) = started(&cell, asked).await;

    let start = &workload["start"];
    assert_eq!(
        start["mounts"],
        json!([{
            "name": "data-disk", "guest_path": "/work", "snapshot_policy": "excluded",
            "source": {"kind": "ephemeral", "size_bytes": 2 * GIB, "fs": "ext4", "keeps_versions": true},
        }])
    );
    // The space of the versions is written down for the node: the size of the disk.
    assert_eq!(
        start["disk_versions"],
        json!({"rules": {"keep_last_count": 5, "max_bytes": 2 * GIB}})
    );
    // The disk stays on its node: nothing of the sandbox is archived, now or later.
    assert_eq!(workload["archive_target"], "none");
    assert_eq!(workload.get("archive_after_secs"), None);

    let needs = &request.constraints;
    assert!(
        needs
            .required_capabilities
            .contains(&"disk.versions".to_owned()),
        "{:?}",
        needs.required_capabilities
    );
    assert_eq!(needs.pinned_node, None);
    assert!(
        !plain
            .constraints
            .required_capabilities
            .contains(&"disk.versions".to_owned())
    );
    // The node is asked for room for the disk and for its versions beside the root.
    assert_eq!(request.request.get(DISK) - plain.request.get(DISK), 4 * GIB);
}

#[tokio::test]
async fn what_the_request_alone_decides_is_refused_before_a_node_is_asked() {
    let cell = Cell::new().await;
    for (more, status, says) in [
        (
            json!({"disk_versions": {}}),
            StatusCode::BAD_REQUEST,
            "neither data_disk nor the root",
        ),
        (
            json!({"data_disk": {"path": "/proc/work", "size_gib": 1}}),
            StatusCode::BAD_REQUEST,
            "reserved directory",
        ),
        (
            json!({"data_disk": {"path": "/work", "size_gib": 1}, "exports": "/work/out"}),
            StatusCode::BAD_REQUEST,
            "equal or nested",
        ),
        (
            // The disk and as much for its versions are above the 64 GiB of a tenant.
            json!({"data_disk": {"path": "/work", "size_gib": 33}}),
            StatusCode::BAD_REQUEST,
            "above the tenant's 64 GiB",
        ),
        (
            json!({"data_disk": {"path": "/work", "size_gib": 1, "from_version": "dv1-x"}}),
            StatusCode::BAD_REQUEST,
            "does not match",
        ),
    ] {
        let refusal = refused(&cell, boot(more.clone()), status).await;
        let message = refusal["message"].as_str().unwrap();
        assert!(message.contains(says), "{more}: {message}");
    }
}

#[tokio::test]
async fn a_disk_that_begins_as_a_version_starts_on_the_node_that_holds_it() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 1 });
    let source = cell.create().await;
    let version = version_of(source, 9);
    let asked =
        boot(json!({"data_disk": {"path": "/work", "size_gib": 1, "from_version": version}}));
    let (request, workload) = started(&cell, asked).await;
    assert_eq!(
        request
            .constraints
            .pinned_node
            .as_ref()
            .map(ToString::to_string),
        Some(cell.nodes[1].node_id.clone())
    );
    assert_eq!(
        workload["start"]["mounts"][0]["source"]["from_version"],
        version
    );

    // A version of another tenant is not there, whatever its node.
    let other = SandboxId::from_uuid(
        agentrun_identity::TenantId::parse("zzzzzzzz").unwrap(),
        Uuid::now_v7(),
        source.tag(),
    );
    let asked = boot(json!({
        "data_disk": {"path": "/work", "size_gib": 1, "from_version": version_of(other, 9)},
    }));
    refused(&cell, asked, StatusCode::NOT_FOUND).await;

    // A node that no registration names took its versions with it: the table was read long
    // after the sandbox of the version was made, so the node is not one that it has yet to see.
    let hour_ms = 3_600_000u128;
    let made = u128::from_be_bytes(source.id_bytes()) - (hour_ms << 80);
    let gone = |bytes: u128| {
        let sandbox = SandboxId::from_uuid(
            source.tenant(),
            Uuid::from_bytes(bytes.to_be_bytes()),
            NodeTag::parse("gonegone").unwrap(),
        );
        boot(json!({
            "data_disk": {"path": "/work", "size_gib": 1, "from_version": version_of(sandbox, 9)},
        }))
    };
    let refusal = refused(&cell, gone(made), StatusCode::NOT_FOUND).await;
    let message = refusal["message"].as_str().unwrap();
    assert!(message.contains("is not there"), "{message}");
    // A sandbox as young as the table may be of a node that the table has yet to see: the
    // create is to be sent again, and no version is said to be gone.
    let young = u128::from_be_bytes(source.id_bytes());
    let refusal = refused(&cell, gone(young), StatusCode::SERVICE_UNAVAILABLE).await;
    assert_eq!(refusal["retryable"], true);
}

/// The node that should hold the version says that it does not: the tenant reads that the
/// version is not there, in the same words as when no node was asked, and none of the node's.
#[tokio::test]
async fn a_node_that_has_not_the_version_ends_the_create_as_not_found() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 1 });
    let source = cell.create().await;
    cell.placer.push(Script::Fail {
        attempts: vec![1],
        why: Reason::Rejected {
            code: RejectionCode::DiskVersionNotFound,
            detail: "disk version x is not on this node: /var/lib/agentrun/versions".to_owned(),
            by_node: true,
        },
    });
    let asked = boot(json!({
        "data_disk": {"path": "/work", "size_gib": 1, "from_version": version_of(source, 9)},
    }));
    let reply = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(asked),
        )
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
    assert_eq!(reply.body["code"], "not_found");
    let message = reply.body["message"].as_str().unwrap();
    assert!(message.contains("its rules dropped it"), "{message}");
    assert!(!message.contains("/var/lib"), "{message}");
}

/// What a node was asked: the method, the path with its query, and the body.
type Asked = Arc<Mutex<Vec<(Method, String, Value)>>>;

async fn versions_of_a_node(State(asked): State<Asked>, request: Request) -> Response {
    let (method, uri) = (request.method().clone(), request.uri().to_string());
    let bytes = axum::body::to_bytes(request.into_body(), 1 << 20)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let sandbox = uri.split('/').nth(4).unwrap().to_owned();
    asked.lock().push((method.clone(), uri.clone(), body));
    let version = json!({
        "id": format!("dv1-{sandbox}-{}", "0".repeat(31) + "9"), "sequence": 3, "taken_at_ms": 1_000,
        "data_disk_bytes": GIB, "labels": {"名": "值"}, "keep": true, "durability": "local",
    });
    let page = json!({
        "versions": [version], "rules": {"keep_last_count": 5}, "versions_bytes": 4096, "layers": 2,
    });
    let on_version = uri.contains("/disk-versions/dv1-");
    match (method, on_version) {
        (Method::POST, _) => (StatusCode::CREATED, axum::Json(version)).into_response(),
        (Method::GET, _) | (Method::PUT, _) => axum::Json(page).into_response(),
        _ => axum::Json(version).into_response(),
    }
}

/// A cell with a sandbox on its first node, whose node answers the calls of disk versions.
async fn cell_with_versions() -> (Cell, Asked, SandboxId) {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 0 });
    let id = cell.create().await;
    let asked = Asked::default();
    let node = &cell.nodes[0];
    let versions = axum::routing::any(versions_of_a_node);
    let router = Router::new()
        .route(
            "/internal/v1/sandboxes/{id}/disk-versions",
            versions.clone(),
        )
        .route("/internal/v1/sandboxes/{id}/disk-versions/{rest}", versions)
        .with_state(Arc::clone(&asked))
        .merge(node.router());
    cell.transport.serve(node.origin.clone(), router);
    (cell, asked, id)
}

async fn call(cell: &Cell, method: Method, path: &str, body: Value, key: &str) -> Reply {
    let headers = [("idempotency-key", key)];
    let body = (!body.is_null()).then_some(body);
    let headers: &[(&str, &str)] = if key.is_empty() { &[] } else { &headers };
    cell.call_with(method, path, Some(TENANT_TOKEN), body, headers)
        .await
}

#[tokio::test]
async fn the_calls_of_one_sandbox_go_to_the_node_that_runs_it() {
    let (cell, asked, id) = cell_with_versions().await;
    let base = format!("/v1/sandboxes/{id}/disk-versions");
    let internal = format!("/internal/v1/sandboxes/{id}/disk-versions");
    let version = version_of(id, 9);
    let tenant = id.tenant();

    let take = json!({"labels": {"名": "值"}, "keep": true});
    let reply = call(&cell, Method::POST, &base, take.clone(), "k1").await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    assert_eq!(reply.body["sequence"], 3);
    assert_eq!(reply.body["durability"], "local");
    let (method, path, body) = asked.lock().pop().unwrap();
    assert_eq!((method, path.as_str()), (Method::POST, internal.as_str()));
    assert_eq!(body["take"], take);
    assert_eq!(body["mutation"]["tenant_id"], tenant.to_string());
    let first = body["mutation"]["operation_id"].clone();
    // The same key is the same operation, another key another one.
    call(&cell, Method::POST, &base, take.clone(), "k1").await;
    assert_eq!(
        asked.lock().pop().unwrap().2["mutation"]["operation_id"],
        first
    );
    call(&cell, Method::POST, &base, take, "k2").await;
    assert_ne!(
        asked.lock().pop().unwrap().2["mutation"]["operation_id"],
        first
    );

    let reply = call(
        &cell,
        Method::GET,
        &format!("{base}?limit=2&cursor=7"),
        Value::Null,
        "",
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["versions"][0]["labels"]["名"], "值");
    assert_eq!(reply.body["next_cursor"], Value::Null);
    assert_eq!(
        (&reply.body["versions_bytes"], &reply.body["layers"]),
        (&json!(4096), &json!(2))
    );
    let (method, path, _) = asked.lock().pop().unwrap();
    assert_eq!(method, Method::GET);
    assert_eq!(
        path,
        format!("{internal}?tenant_id={tenant}&limit=2&cursor=7")
    );
    // No limit named: the page of a hundred.
    call(&cell, Method::GET, &base, Value::Null, "").await;
    assert_eq!(
        asked.lock().pop().unwrap().1,
        format!("{internal}?tenant_id={tenant}&limit=100")
    );

    // New rules: the policy's count where they name neither a count nor a time, and the most
    // that the tenant's disk and versions take together.
    let reply = call(
        &cell,
        Method::PUT,
        &format!("{base}/rules"),
        json!({"max_bytes": 4096}),
        "k3",
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let (method, path, body) = asked.lock().pop().unwrap();
    assert_eq!((method, path), (Method::PUT, format!("{internal}/rules")));
    assert_eq!(
        body["rules"],
        json!({"keep_last_count": 100, "max_bytes": 4096})
    );
    assert_eq!(body["bound_bytes"], 64 * GIB);

    let amend = json!({"keep": false, "expires_after_secs": 0});
    let reply = call(
        &cell,
        Method::PATCH,
        &format!("{base}/{version}"),
        amend.clone(),
        "k4",
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let (method, path, body) = asked.lock().pop().unwrap();
    assert_eq!(
        (method, path),
        (Method::PATCH, format!("{internal}/{version}"))
    );
    assert_eq!(body["amend"], amend);

    let reply = call(
        &cell,
        Method::DELETE,
        &format!("{base}/{version}"),
        Value::Null,
        "k5",
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let (method, path, body) = asked.lock().pop().unwrap();
    assert_eq!(
        (method, path),
        (Method::DELETE, format!("{internal}/{version}"))
    );
    assert_eq!(body["mutation"]["tenant_id"], tenant.to_string());
}

#[tokio::test]
async fn a_call_out_of_range_or_of_another_s_version_asks_no_node() {
    let (cell, asked, id) = cell_with_versions().await;
    let base = format!("/v1/sandboxes/{id}/disk-versions");
    let other = SandboxId::from_uuid(id.tenant(), Uuid::now_v7(), id.tag());
    let foreign = version_of(other, 9);
    let long = "a".repeat(129);
    for (method, path, body, status) in [
        (
            Method::GET,
            format!("{base}?limit=0"),
            Value::Null,
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::GET,
            format!("{base}?limit=1001"),
            Value::Null,
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::GET,
            format!("{base}?cursor=07"),
            Value::Null,
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::GET,
            format!("{base}?cursor=x"),
            Value::Null,
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::GET,
            format!("{base}?page=2"),
            Value::Null,
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::POST,
            base.clone(),
            json!({"labels": {long: "v"}}),
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::POST,
            base.clone(),
            json!({"expires_after_secs": 0}),
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::PUT,
            format!("{base}/rules"),
            json!({"keep_last_secs": 0}),
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::PATCH,
            format!("{base}/{foreign}"),
            json!({"keep": true}),
            StatusCode::NOT_FOUND,
        ),
        (
            Method::DELETE,
            format!("{base}/{foreign}"),
            Value::Null,
            StatusCode::NOT_FOUND,
        ),
        (
            Method::DELETE,
            format!("{base}/dv1-nothing"),
            Value::Null,
            StatusCode::NOT_FOUND,
        ),
    ] {
        let reply = call(&cell, method.clone(), &path, body, "k").await;
        assert_eq!(reply.status, status, "{method} {path}: {}", reply.body);
        assert!(asked.lock().is_empty(), "{method} {path}");
    }
    // A mutation without a key is refused as any other.
    let reply = call(&cell, Method::POST, &base, json!({}), "").await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
    assert!(asked.lock().is_empty());
}

/// A node's record says what its sandbox keeps versions of. A fork that would leave the data disk
/// behind is refused before anything is written down, and one of a sandbox with versions of its
/// root alone goes on.
#[tokio::test]
async fn a_fork_never_leaves_a_data_disk_behind() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let fork = async |kept: Option<(bool, bool)>, key: &str| {
        cell.nodes[0]
            .records
            .lock()
            .get_mut(&id.to_string())
            .unwrap()
            .kept_versions =
            kept.map(
                |(data_disk, root)| agentrun_internal_api::models::NodeKeptVersions {
                    data_disk,
                    root,
                },
            );
        cell.call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:fork"),
            Some(TENANT_TOKEN),
            Some(json!({"count": 1})),
            &[("idempotency-key", key)],
        )
        .await
    };
    for (kept, key) in [((true, false), "a"), ((true, true), "b")] {
        let refused = fork(Some(kept), key).await;
        assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
        assert_eq!(refused.body["code"], "lifecycle_conflict");
        let message = refused.body["message"].as_str().unwrap();
        assert!(message.contains("node_local"), "{message}");
    }
    for (kept, key) in [(Some((false, true)), "c"), (None, "d")] {
        let made = fork(kept, key).await;
        assert_eq!(made.status, StatusCode::ACCEPTED, "{}", made.body);
    }
}
