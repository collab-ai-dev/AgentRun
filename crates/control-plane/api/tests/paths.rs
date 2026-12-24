//! What a path parameter may hold: an ID is parsed before anything is asked, so no text inside
//! it reaches the store or a node as another part of a URL.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_cp_store::logic::artifacts::manifest_digest;
use agentrun_internal_api::path::InternalPath;
use agentrun_internal_api::{boundary, models as internal};
use axum::Router;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use serde_json::{Value, json};
use support::contract::{Operation, filled, operations, sample};
use support::*;

/// The calls a peer received, as `method path?query`.
type Calls = Arc<parking_lot::Mutex<Vec<String>>>;

fn recorded(router: Router, calls: &Calls) -> Router {
    let calls = Arc::clone(calls);
    router.layer(axum::middleware::from_fn(
        move |request: Request, next: Next| {
            let calls = Arc::clone(&calls);
            async move {
                calls
                    .lock()
                    .push(format!("{} {}", request.method(), request.uri()));
                next.run(request).await
            }
        },
    ))
}

/// A cell whose store and nodes record what reaches them.
async fn recorded_cell() -> (Cell, Calls) {
    let calls = Calls::default();
    let cell = Cell::with(recorded(store_router(), &calls), "").await;
    for node in &cell.nodes {
        cell.transport
            .serve(node.origin.clone(), recorded(node.router(), &calls));
    }
    calls.lock().clear();
    (cell, calls)
}

fn key(k: &str) -> [(&str, &str); 1] {
    [("idempotency-key", k)]
}

/// Makes a ready snapshot of `tenant` in the store, as the admin worker does.
async fn ready_snapshot(store: &Router, tenant: &str, n: u128) -> String {
    let id = format!(
        "art1-{tenant}-{:032x}",
        0x0190_0000_0000_8000_8000_0000_0000_0000 + n
    );
    let operation = format!("{:032x}", 0x0190_f0e8_7c1a_7000_8000_0000_0000_0000 + n);
    let digest = format!("sha256:{}", "1".repeat(64));
    let object = format!("sha256:{}", "2".repeat(64));
    let copy = format!("{:032x}", 0x0190_f000_aaaa_7bbb_8ccc_0000_0000_0000 + n);
    let artifact = format!("/internal/v1/artifacts/{id}");
    store_admin(
        store,
        Method::POST,
        "/internal/v1/artifacts",
        json!({
            "artifact_id": id, "tenant_id": tenant, "created_by": "api", "kind": "snapshot",
            "parent_id": null, "operation_id": operation
        }),
    )
    .await;
    store_admin(
        store,
        Method::POST,
        &format!("{artifact}:seal"),
        json!({
            "operation_id": operation, "compatibility_fingerprint": "fp", "cpu_template": "t1",
            "restore_format": {"family": "firecracker", "revision": 1}, "agent_wire": "1.0",
            "memory_base": null, "boot_fingerprint": digest,
            "origin": {"node_id": "nodea", "instance_uid": format!("{:032x}", 1)}
        }),
    )
    .await;
    let manifest = json!({
        "version": 1, "artifact_id": id, "kind": "snapshot", "tenant_id": tenant, "parent": null,
        "blobs": [{
            "name": "state", "digest": "2".repeat(64), "size": 4096,
            "media_type": "application/octet-stream"
        }]
    });
    let model: internal::ArtifactManifest = boundary::from_value(manifest.clone()).unwrap();
    let ready = store_admin(
        store,
        Method::POST,
        &format!("{artifact}:ready"),
        json!({
            "operation_id": operation, "manifest": manifest,
            "manifest_digest": manifest_digest(&model).unwrap(),
            "durable_locations": [format!("origin://o1/roots/{digest}.{copy}")],
            "memory_chain": null, "rootfs_chain": null, "object_digests": [object],
            "copies": [{"name": object, "copy": copy, "new": true}], "object_count": 1,
            "vcpus": 1, "mem_mib": 512, "disk_mib": 1024
        }),
    )
    .await;
    assert_eq!(ready["outcome"], "ready");
    id
}

fn tenant_of(cell: &Cell, name: &str) -> String {
    cell.server.tenants()[name].to_string()
}

/// What a caller may append to an ID to reach past it, percent-encoded as it arrives.
fn suffixes(owner: &str) -> Vec<String> {
    vec![
        "%3F".to_owned(),
        "%23".to_owned(),
        format!("%3Freader%3D{owner}%26"),
        format!("%3Ftenant_id%3D{owner}%26"),
        "%2F..%2F".to_owned(),
        "%2Fobjects".to_owned(),
        "%3Aseal".to_owned(),
        "%00".to_owned(),
        "%0A".to_owned(),
        "%20".to_owned(),
    ]
}

#[tokio::test]
async fn a_snapshot_id_that_holds_a_query_reaches_no_snapshot() {
    let (cell, calls) = recorded_cell().await;
    let owner = tenant_of(&cell, "acme");
    let snapshot = ready_snapshot(&cell.store, &owner, 1).await;
    let path = format!("/v1/snapshots/{snapshot}");
    let mine = cell
        .call(Method::GET, &path, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(mine.status, StatusCode::OK, "{}", mine.body);

    // The plain ID of another tenant is absent, and a delete of it asks nobody.
    let read = cell.call(Method::GET, &path, Some(OTHER_TOKEN), None).await;
    assert_eq!(read.status, StatusCode::NOT_FOUND, "{}", read.body);
    calls.lock().clear();
    let deleted = cell
        .call_with(Method::DELETE, &path, Some(OTHER_TOKEN), None, &key("d-1"))
        .await;
    assert_eq!(deleted.status, StatusCode::NOT_FOUND, "{}", deleted.body);
    assert_eq!(deleted.body["code"], "not_found");
    assert_eq!(*calls.lock(), Vec::<String>::new());

    for suffix in suffixes(&owner) {
        for method in [Method::GET, Method::DELETE] {
            let answer = cell
                .call_with(
                    method.clone(),
                    &format!("{path}{suffix}"),
                    Some(OTHER_TOKEN),
                    None,
                    &key("d-2"),
                )
                .await;
            assert_eq!(
                answer.status,
                StatusCode::BAD_REQUEST,
                "{method} {suffix}: {}",
                answer.body
            );
            assert_eq!(answer.body["code"], "invalid_request", "{method} {suffix}");
            assert_eq!(*calls.lock(), Vec::<String>::new(), "{method} {suffix}");
        }
    }
    let kept = cell
        .call(Method::GET, &path, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    assert_eq!(kept.body["artifact_id"], snapshot.as_str());
}

#[tokio::test]
async fn a_toolkit_id_that_holds_a_query_reaches_no_toolkit() {
    let (cell, calls) = recorded_cell().await;
    let owner = tenant_of(&cell, "acme");
    let id = sample("ArtifactId", &owner);
    let push = json!({"pushed": true});
    for (method, tail, body) in [
        (Method::GET, "", None),
        (Method::DELETE, "", None),
        (Method::PUT, "/distribution", Some(push)),
    ] {
        // Another tenant's toolkit is absent, and nobody is asked for it.
        let foreign = cell
            .call_with(
                method.clone(),
                &format!("/v1/toolkits/{id}{tail}"),
                Some(OTHER_TOKEN),
                body.clone(),
                &key("t-1"),
            )
            .await;
        assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
        for suffix in suffixes(&owner) {
            let answer = cell
                .call_with(
                    method.clone(),
                    &format!("/v1/toolkits/{id}{suffix}{tail}"),
                    Some(OTHER_TOKEN),
                    body.clone(),
                    &key("t-2"),
                )
                .await;
            assert_eq!(
                answer.status,
                StatusCode::BAD_REQUEST,
                "{method} {suffix}: {}",
                answer.body
            );
            assert_eq!(answer.body["code"], "invalid_request", "{method} {suffix}");
        }
        assert_eq!(*calls.lock(), Vec::<String>::new(), "{method}");
    }
}

#[tokio::test]
async fn a_warm_profile_id_is_checked_before_anything_is_written() {
    let (cell, calls) = recorded_cell().await;
    let long = "a".repeat(300);
    for id in [
        "a%2Ffailure",
        "a%3Fx%3D1",
        "a%23b",
        "A",
        ".a",
        long.as_str(),
    ] {
        let path = format!("/v1/warm-profiles/{id}");
        for (method, body) in [
            (Method::PUT, sample_body("setWarmProfile", "aaaaaaaa")),
            (Method::GET, None),
            (Method::DELETE, None),
        ] {
            let answer = cell
                .call_with(method.clone(), &path, Some(TENANT_TOKEN), body, &key("w-1"))
                .await;
            assert_eq!(
                answer.status,
                StatusCode::BAD_REQUEST,
                "{method} {id}: {}",
                answer.body
            );
            assert_eq!(answer.body["code"], "invalid_request");
        }
    }
    assert_eq!(*calls.lock(), Vec::<String>::new());
}

/// A body `operation` takes, so a refusal of the request is a refusal of its path. A new
/// operation with a body is added here.
fn sample_body(operation: &str, tenant: &str) -> Option<Value> {
    let epoch = "0".repeat(32);
    Some(match operation {
        "patchSandbox" => json!({"labels": {"a": "b"}}),
        "pauseSandbox"
        | "resumeSandbox"
        | "snapshotSandbox"
        | "touchSandbox"
        | "dumpSandboxSentries"
        | "prepareTemplateStartup" => json!({}),
        "forkSandbox" => json!({"count": 1}),
        "rollbackSandbox" => json!({"snapshot_id": sample("ArtifactId", tenant)}),
        "resizeSandbox" => json!({"vcpus": 1}),
        "publishSandboxTemplate" => json!({"name": "base", "origin": "o1"}),
        "updateSandboxEnvironment" => json!({
            "expected_epoch": epoch, "expected_revision": 0, "mode": "patch", "env": {},
            "remove": []
        }),
        "restartSandboxApplication" => json!({
            "expected_epoch": epoch, "expected_revision": 0, "expected_generation": 0
        }),
        "updateSandboxNetworkPolicy" => json!({
            "expected_revision": 1, "policy": {"restrictions": []}
        }),
        "createSandboxExport" => json!({"toolkit": sample("ArtifactId", tenant), "as": "kit"}),
        "issueIngressTicket" => json!({"port": 80}),
        "registerTemplate" => json!({
            "backend": "firecracker", "manifest_digest": format!("sha256:{}", "1".repeat(64)),
            "manifest": {}, "origin": "o1", "root": {"name": "a", "copy": "b"}, "copies": []
        }),
        "setTemplateDistribution" => json!({"level": "disk"}),
        "setWarmProfile" => json!({
            "source": {"kind": "boot", "template": format!("{tenant}/base")}, "count": 1
        }),
        "publishNetworkPolicyVersion" => json!({"allow": {"mode": "none"}, "deny": []}),
        "setToolkitDistribution" => json!({"pushed": true}),
        _ => return None,
    })
}

#[tokio::test]
async fn every_path_parameter_of_the_contract_is_parsed_before_a_peer_is_asked() {
    let (cell, calls) = recorded_cell().await;
    // The other tenant has the default rates, which the walk stays under.
    let tenant = tenant_of(&cell, "globex");
    let operations = operations("public");
    let operations: Vec<Operation> = operations
        .into_iter()
        .filter(|o| o.path.contains('{'))
        .collect();
    assert!(operations.len() > 40, "{} operations", operations.len());
    for operation in &operations {
        let body = sample_body(&operation.id, &tenant);
        for (name, schema) in &operation.parameters {
            for suffix in ["%3Freader%3Dx%26", "%23", "%00", "%0A", "%2F..%2Fx"] {
                let path = filled(operation, &tenant, Some((name, suffix)));
                let answer = cell
                    .call_with(
                        operation.method.clone(),
                        &path,
                        Some(OTHER_TOKEN),
                        body.clone(),
                        &key("p-1"),
                    )
                    .await;
                let what = format!("{} {path}: {}", operation.id, answer.body);
                assert!(
                    matches!(answer.status.as_u16(), 400 | 404),
                    "{} {what}",
                    answer.status
                );
                assert!(answer.body["code"].is_string(), "{what}");
                assert!(
                    !answer.body.to_string().contains("schema"),
                    "the body is refused, not the path: {what}"
                );
                assert_eq!(*calls.lock(), Vec::<String>::new(), "{what}");
                if matches!(schema.as_str(), "ArtifactId" | "WarmProfileId") {
                    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{what}");
                    assert_eq!(answer.body["code"], "invalid_request", "{what}");
                }
            }
        }
    }
}

#[tokio::test]
async fn any_text_arrives_as_the_one_segment_and_the_query_stays_whole() {
    use axum::extract::{Path, RawQuery};
    use tower::ServiceExt;

    let router = Router::new().route(
        "/internal/v1/things/{id}/tail",
        axum::routing::get(
            |Path(id): Path<String>, RawQuery(query): RawQuery| async move {
                axum::Json(json!({"id": id, "query": query}))
            },
        ),
    );
    // Every text of one to six pieces that mean something in a URL, chosen by a fixed walk.
    let pieces = [
        "a",
        "?",
        "#",
        "&",
        "=",
        "/",
        "..",
        ".",
        "%",
        "%2F",
        "%00",
        "\n",
        "\0",
        " ",
        "+",
        ":seal",
        "é",
        "\u{10ffff}",
        "\\",
        ";",
        "@",
        "tenant_id=bbbbbbbb",
    ];
    let mut walk = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..2_000 {
        let mut text = String::new();
        for _ in 0..=(walk % 6) {
            walk ^= walk << 13;
            walk ^= walk >> 7;
            walk ^= walk << 17;
            text.push_str(pieces[usize::try_from(walk % 22).unwrap()]);
        }
        let path = InternalPath::new("/internal/v1/things")
            .segment(&text)
            .fixed("tail")
            .query("tenant_id", "aaaaaaaa");
        assert!(path.is_whole(), "{text:?}");
        let request = Request::builder()
            .uri(path.at("").as_str())
            .body(axum::body::Body::empty())
            .unwrap();
        let answer = router.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK, "{text:?} as {path}");
        let bytes = axum::body::to_bytes(answer.into_body(), 1 << 16)
            .await
            .unwrap();
        let seen: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(seen["id"], text.as_str(), "{path}");
        assert_eq!(seen["query"], "tenant_id=aaaaaaaa", "{path}");
    }
}
