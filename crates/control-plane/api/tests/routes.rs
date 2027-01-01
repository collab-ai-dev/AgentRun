//! Every route of the API server against a real control store (SQLite, in memory), two fake
//! nodes and a scripted placement step.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::metrics::API_METRICS;
use agentrun_cp_placement::engine::{Born, Placed, Reason, Unplaceable};
use agentrun_identity::{InstanceId, NodeId, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models::{NodeSandboxLifecycle, NodeSandboxRecord};
use agentrun_scheduling::{AdmissionGeneration, NodeKey, Unplaced};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

const NO_KEY: &[(&str, &str)] = &[];

#[tokio::test]
async fn health_and_readiness() {
    let cell = Cell::new().await;
    assert_eq!(
        cell.call(Method::GET, "/healthz", None, None).await.status,
        StatusCode::OK
    );
    assert_eq!(
        cell.call(Method::GET, "/readyz", None, None).await.status,
        StatusCode::OK
    );
    cell.placer
        .ready
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        cell.call(Method::GET, "/readyz", None, None).await.status,
        StatusCode::SERVICE_UNAVAILABLE
    );
    // What the nodes register through asks for less: the first node of a cell would wait for a
    // ready replica, and the replica for a live node.
    let without = |path| cell.call(Method::GET, path, None, None);
    let excluded = "/readyz?exclude=nodes";
    assert_eq!(without(excluded).await.status, StatusCode::OK);
    assert_eq!(
        without("/readyz?exclude=store").await.status,
        StatusCode::BAD_REQUEST
    );
    cell.placer
        .turns
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        without(excluded).await.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "an engine that hangs"
    );
    // A replica that stops says so whatever its placement step does, and serves on.
    let cell = Cell::new().await;
    cell.server.stops();
    let probe = |path| cell.call(Method::GET, path, None, None);
    assert_eq!(
        probe("/readyz").await.status,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        probe(excluded).await.status,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(probe("/healthz").await.status, StatusCode::OK);
    let unknown = cell
        .call(Method::GET, "/v1/nothing", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.body["code"], "not_found");
}

#[tokio::test]
async fn authentication_and_authorization() {
    let cell = Cell::new().await;
    let none = cell.call(Method::GET, "/v1/sandboxes", None, None).await;
    assert_eq!(none.status, StatusCode::UNAUTHORIZED);
    assert_eq!(none.body["code"], "unauthenticated");
    assert!(none.header("x-agentrun-request-id").is_some());
    assert_eq!(
        none.body["request_id"],
        none.header("x-agentrun-request-id").unwrap()
    );
    let wrong = cell
        .call(
            Method::GET,
            "/v1/sandboxes",
            Some("not-a-token-0123456789"),
            None,
        )
        .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    let service = cell
        .call(Method::GET, "/v1/sandboxes", Some(DP_TOKEN), None)
        .await;
    assert_eq!(service.status, StatusCode::UNAUTHORIZED);
    let ok = cell
        .call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
}

/// Support finds a request by the ID that its caller has, whatever the caller sent.
#[tokio::test]
async fn an_answer_and_its_error_name_the_request_id_the_caller_sent() {
    let cell = Cell::new().await;
    let sent = "0190f0e8-7c1a-7000-8000-00000000002a";
    let name = "x-agentrun-request-id";
    for (path, fails) in [("/v1/sandboxes", false), ("/v1/sandboxes/nope", true)] {
        let ask = async |id: &str| {
            let headers = [(name, id)];
            cell.call_with(Method::GET, path, Some(TENANT_TOKEN), None, &headers)
                .await
        };
        let kept = ask(sent).await;
        assert_eq!(kept.status.is_success(), !fails, "{}", kept.body);
        let id = kept.header(name).unwrap();
        assert_eq!(id, sent.replace('-', ""));
        let replaced = ask("invalid request id").await;
        let new = replaced.header(name).unwrap();
        assert!(agentrun_identity::Uuid::parse(new).is_ok(), "{new}");
        assert_ne!(new, id);
        if fails {
            assert_eq!(kept.body["request_id"], id);
            assert_eq!(replaced.body["request_id"], new);
        }
    }
}

#[tokio::test]
async fn a_revoked_tenant_is_forbidden() {
    let cell = Cell::with(store_router(), "revoked = true").await;
    let reply = cell
        .call(Method::GET, "/v1/sandboxes", Some(OTHER_TOKEN), None)
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    assert_eq!(reply.body["code"], "forbidden");
    let boot = json!({"source": {"kind": "boot", "template": "base"}});
    let create = cell
        .call(Method::POST, "/v1/sandboxes", Some(OTHER_TOKEN), Some(boot))
        .await;
    assert_eq!(create.status, StatusCode::FORBIDDEN, "{}", create.body);
    assert!(cell.placer.requests.lock().is_empty(), "no node is asked");
}

#[tokio::test]
async fn create_answers_the_ready_sandbox_with_its_first_ticket() {
    let cell = Cell::new().await;
    let reply = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(json!({"source": {"kind": "boot", "template": "base", "vcpus": 2}, "labels": {"team": "a"}})),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let id = reply.body["sandbox_id"].as_str().unwrap();
    assert_eq!(
        reply.header("location"),
        Some(format!("/v1/sandboxes/{id}").as_str())
    );
    assert_eq!(reply.body["served_from"], "template");
    assert!(
        reply.body["connect_ticket"]
            .as_str()
            .unwrap()
            .starts_with("atk1.")
    );
    assert_eq!(
        reply.body["data_plane"]["endpoint"],
        "https://nodea.data.test:443"
    );
    let request = cell.placer.requests.lock()[0].clone();
    assert_eq!(request.tenant, cell.tenant());
    let workload: serde_json::Value = serde_json::from_slice(&request.workload).unwrap();
    assert_eq!(workload["start"]["kind"], "boot_configured");
    assert_eq!(workload["labels"]["team"], "a");
    assert_eq!(workload["effective_lifecycle"]["ttl_secs"], 3600);
    assert!(
        workload["budget_ms"].as_u64().unwrap() <= 29_000,
        "the return margin is kept back"
    );
    assert_eq!(request.request.get("vcpu"), 2_000);
    // The published hint routes the next read.
    let get = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(get.status, StatusCode::OK);
    assert_eq!(get.body["state"], "running");
}

#[tokio::test]
async fn a_create_that_fails_over_to_a_second_node() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 1 });
    let reply = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(json!({"source": {"kind": "boot", "template": "base"}})),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let id = reply.body["sandbox_id"].as_str().unwrap();
    assert!(
        id.ends_with("node0002"),
        "minted for the node that took it: {id}"
    );
    assert_eq!(
        reply.body["data_plane"]["endpoint"],
        "https://nodeb.data.test:443"
    );
    let get = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(get.status, StatusCode::OK);
    assert_eq!(get.body["labels"]["node"], "nodeb");
}

#[tokio::test]
async fn an_ambiguous_create_names_every_attempt() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Fail {
        attempts: vec![0, 1],
        why: Reason::Unplaced(Unplaced::OutcomeAmbiguous),
    });
    let reply = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(json!({"source": {"kind": "boot", "template": "base"}})),
        )
        .await;
    assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(reply.body["code"], "create_outcome_ambiguous");
    assert_eq!(reply.body["retryable"], false);
    let operation = cell.placer.requests.lock()[0].operation;
    let ids: Vec<String> = cell
        .nodes
        .iter()
        .map(|n| n.attempt(cell.tenant(), operation).to_string())
        .collect();
    assert_eq!(reply.body["sandbox_ids"], json!(ids));
}

/// A ready answer of node `on` to `request`, for `sandbox`, or for the one the node derives.
fn ready(
    cell: &Cell,
    on: usize,
    sandbox: impl FnOnce(SandboxId) -> SandboxId + Send + 'static,
    record: impl FnOnce(&mut NodeSandboxRecord) + Send + 'static,
) -> Script {
    let node = Arc::clone(&cell.nodes[on]);
    Script::Answer(Box::new(move |request| {
        let sandbox = sandbox(node.attempt(request.tenant, request.operation));
        let mut answer = node.record(&sandbox);
        record(&mut answer);
        Ok(Placed {
            operation: request.operation,
            node: node.key(),
            sandbox,
            record: serde_json::to_vec(&answer).unwrap(),
            generation: AdmissionGeneration::FIRST,
            born: Born::Attempt,
        })
    }))
}

async fn boot(cell: &Cell) -> Reply {
    cell.call(
        Method::POST,
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        Some(json!({"source": {"kind": "boot", "template": "base"}})),
    )
    .await
}

/// The sandbox the last create derives at node `on`.
fn derived(cell: &Cell, on: usize) -> SandboxId {
    let operation = cell.placer.requests.lock().last().unwrap().operation;
    cell.nodes[on].attempt(cell.tenant(), operation)
}

/// What a node names that the create did not ask it for is not the create's: it gets no ticket,
/// no directory entry and no kill, and the answer names what the create did ask for.
#[tokio::test]
async fn a_node_s_answer_with_another_sandbox_is_not_given_to_the_caller() {
    let cell = Cell::new().await;
    let node = Arc::clone(&cell.nodes[0]);
    // A live sandbox of another tenant, one of the caller's own, and one of another node's tag.
    let other = SandboxId::new(TenantId::parse("tenant99").unwrap(), 1, node.key_tag());
    let older = SandboxId::new(cell.tenant(), 1, node.key_tag());
    let elsewhere = SandboxId::new(cell.tenant(), 1, cell.nodes[1].key_tag());
    for foreign in [other, older, elsewhere] {
        cell.placer.push(ready(&cell, 0, move |_| foreign, |_| {}));
        let reply = boot(&cell).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(reply.body["code"], "create_outcome_ambiguous");
        assert_eq!(reply.body["retryable"], false);
        let asked = derived(&cell, 0).to_string();
        assert_eq!(reply.body["sandbox_ids"], json!([asked]));
        assert!(
            !reply.body.to_string().contains(&foreign.to_string()),
            "{}",
            reply.body
        );
        assert!(cell.placer.killed.0.lock().is_empty(), "nothing is killed");
    }
}

/// A sandbox that is the create's and of no use to its caller is named and killed, once.
#[tokio::test]
async fn a_created_sandbox_whose_record_is_of_no_use_is_named_and_killed() {
    let cell = Cell::new().await;
    type Change = fn(&mut NodeSandboxRecord);
    let changes: [Change; 3] = [
        |r| r.state = NodeSandboxLifecycle::PausedLocalReady,
        |r| r.owner.node_id = "nodeb".to_owned(),
        |r| r.tenancy = "4".to_owned(),
    ];
    for change in changes {
        cell.placer.push(ready(&cell, 0, |own| own, change));
        let reply = boot(&cell).await;
        assert_eq!(reply.body["code"], "create_outcome_ambiguous");
        let sandbox = derived(&cell, 0);
        assert_eq!(reply.body["sandbox_ids"], json!([sandbox.to_string()]));
        let killed = std::mem::take(&mut *cell.placer.killed.0.lock());
        assert_eq!(killed, [(cell.nodes[0].key(), sandbox)]);
    }
    // One whose record is not a record.
    let node = Arc::clone(&cell.nodes[0]);
    cell.placer.push(Script::Answer(Box::new(move |request| {
        Ok(Placed {
            operation: request.operation,
            node: node.key(),
            sandbox: node.attempt(request.tenant, request.operation),
            record: b"{".to_vec(),
            generation: AdmissionGeneration::FIRST,
            born: Born::Attempt,
        })
    })));
    let reply = boot(&cell).await;
    assert_eq!(reply.body["code"], "create_outcome_ambiguous");
    let sandbox = derived(&cell, 0);
    assert_eq!(reply.body["sandbox_ids"], json!([sandbox.to_string()]));
    let killed = std::mem::take(&mut *cell.placer.killed.0.lock());
    assert_eq!(killed, [(cell.nodes[0].key(), sandbox)]);
    // Accepted, a sandbox is the caller's.
    assert_eq!(boot(&cell).await.status, StatusCode::CREATED);
    assert!(cell.placer.killed.0.lock().is_empty());
}

/// An attempt is named though the incarnation it was sent to left the cell since: the node's tag
/// is its own for good, and one the replica knows no tag of is not made up.
#[tokio::test]
async fn an_attempt_at_a_node_that_left_is_named() {
    let cell = Cell::new().await;
    let earlier = InstanceId::from_uuid(Uuid::from_bytes([7; 16]));
    let gone = NodeKey::new(NodeId::parse("nodea").unwrap(), earlier);
    let unknown = NodeKey::new(NodeId::parse("nodez").unwrap(), earlier);
    let unnamed = vec![gone, unknown];
    cell.placer.push(Script::Answer(Box::new(move |_| {
        Err(Unplaceable {
            reason: Reason::Unplaced(Unplaced::OutcomeAmbiguous),
            attempts: unnamed.clone(),
            sandboxes: Vec::new(),
            unnamed,
        })
    })));
    let reply = boot(&cell).await;
    assert_eq!(reply.body["code"], "create_outcome_ambiguous");
    let operation = cell.placer.requests.lock()[0].operation;
    let named =
        SandboxId::create_attempt(cell.tenant(), operation, earlier, cell.nodes[0].key_tag());
    assert_eq!(reply.body["sandbox_ids"], json!([named.to_string()]));
}

#[tokio::test]
async fn an_approximate_quota_refuses_past_its_limit_and_a_failed_create_gives_its_charge_back() {
    // globex holds an approximate quota of one sandbox; acme has none.
    let cell = Cell::with(
        store_router(),
        "quota_mode = \"approx\"\nquota_limit = 1\n\n[redis]\nurl = \"redis://127.0.0.1:1\"\nkey_prefix = \"cp\"",
    )
    .await;
    let create = || {
        cell.call(
            Method::POST,
            "/v1/sandboxes",
            Some(OTHER_TOKEN),
            Some(json!({"source": {"kind": "boot", "template": "base"}})),
        )
    };
    // A create that dispatched nothing leaves nothing: its charge comes back.
    cell.placer.push(Script::Fail {
        attempts: vec![],
        why: Reason::Unplaced(Unplaced::NoCapacity),
    });
    let unplaced = create().await;
    assert_eq!(
        unplaced.body["code"], "capacity_unavailable",
        "{}",
        unplaced.body
    );
    // The build of a sandbox of idle stock holds its quota: the create it serves holds none.
    cell.placer.push(Script::Stock { on: 0 });
    let served = create().await;
    assert_eq!(served.status, StatusCode::CREATED, "{}", served.body);
    assert_eq!(served.body["served_from"], "warm");
    let first = create().await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let second = create().await;
    assert_eq!(
        second.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        second.body
    );
    assert_eq!(second.body["code"], "quota_exceeded");
    // Three creates reached the placement step; the refused one did not.
    assert_eq!(cell.placer.requests.lock().len(), 3);
    // A tenant with no approximate quota is not counted.
    for _ in 0..2 {
        let reply = cell
            .call(
                Method::POST,
                "/v1/sandboxes",
                Some(TENANT_TOKEN),
                Some(json!({"source": {"kind": "boot", "template": "base"}})),
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    }
}

/// A create past its tenant's rate costs nothing: it is refused before anything is placed.
#[tokio::test]
async fn a_create_past_its_tenant_s_rate_is_refused_before_it_is_placed() {
    let limits = "[tenants.rate_limits]\ncreate = { rate = 1, period_secs = 10 }";
    let cell = Cell::with(store_router(), limits).await;
    let create = |token| {
        cell.call(
            Method::POST,
            "/v1/sandboxes",
            Some(token),
            Some(json!({"source": {"kind": "boot", "template": "base"}})),
        )
    };
    let first = create(OTHER_TOKEN).await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let second = create(OTHER_TOKEN).await;
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(second.body["code"], "rate_limited");
    assert_eq!(second.header("retry-after"), Some("10"));
    assert_eq!(second.header("ratelimit-limit"), Some("1"));
    assert_eq!(cell.placer.requests.lock().len(), 1);
    // The budget is this tenant's own.
    let other = create(TENANT_TOKEN).await;
    assert_eq!(other.status, StatusCode::CREATED, "{}", other.body);
}

/// Creates that all wait for room take none from the tenant's other requests, nor from another
/// tenant, nor from a node.
#[tokio::test]
async fn the_requests_a_tenant_has_open_are_bounded() {
    let limits = "[tenants.rate_limits]\nmax_in_flight = { create = 1, other = 1 }";
    let cell = Arc::new(Cell::with(store_router(), limits).await);
    let create = |token, path| {
        let cell = Arc::clone(&cell);
        async move {
            let body = json!({"source": {"kind": "boot", "template": "base"}});
            cell.call(Method::POST, path, Some(token), Some(body)).await
        }
    };
    cell.placer.push(Script::Wait);
    let waiting = tokio::spawn(create(OTHER_TOKEN, "/v1/sandboxes"));
    while cell.placer.requests.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    let refused = create(OTHER_TOKEN, "/v1/sandboxes").await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.body["code"], "rate_limited");
    assert_eq!(refused.header("retry-after"), Some("1"));
    let read = cell
        .call(Method::GET, "/v1/sandboxes", Some(OTHER_TOKEN), None)
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    let other = create(TENANT_TOKEN, "/v1/sandboxes").await;
    assert_eq!(other.status, StatusCode::CREATED, "{}", other.body);
    // Its client leaves: the place is free.
    waiting.abort();
    assert!(waiting.await.is_err_and(|end| end.is_cancelled()));
    let next = create(OTHER_TOKEN, "/v1/sandboxes").await;
    assert_eq!(next.status, StatusCode::CREATED, "{}", next.body);
}

#[tokio::test]
async fn create_refusals() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Fail {
        attempts: vec![],
        why: Reason::QueueFull,
    });
    let full = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(json!({"source": {"kind": "boot", "template": "base"}})),
        )
        .await;
    assert_eq!(full.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(full.body["code"], "capacity_unavailable");
    assert!(full.header("retry-after").is_some());
    cell.placer.push(Script::Fail {
        attempts: vec![0],
        why: Reason::Unplaced(Unplaced::NoCapacity),
    });
    let none = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(json!({"source": {"kind": "boot", "template": "base"}})),
        )
        .await;
    assert_eq!(none.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        none.body["sandbox_ids"].as_array().unwrap().len(),
        1,
        "a failed create names its attempt"
    );
    for body in [
        json!({"source": {"kind": "boot", "template": "base"}, "timeout_secs": 0}),
        json!({"source": {"kind": "boot", "template": "base", "vcpus": 64}}),
        // Nothing keeps a start off a class of source, so nobody is told that it does.
        json!({"source": {"kind": "boot", "template": "base"},
            "source_policy": {"kind": "local_only"}}),
        json!({"source": {"kind": "restore", "from": {"kind": "startup"}, "template": "base",
            "root": ["served"]}}),
        json!({"source": {"kind": "boot", "template": "base"},
            "network": {"egress_mode": "native", "adapter_profile_version": 1,
                "inspection": "packet", "policy": {"restrictions": []},
                "dns": {"servers": [{"address": "127.0.0.53"}]}}}),
        json!({"source": {"kind": "boot", "template": "base"}, "live_fs": {"delivery": "nfs",
            "capture": "detach_on_pause"}, "mounts": [{"name": "data", "guest_path": "/data",
            "source": {"kind": "provider", "provider": "fs", "volume": "v1"},
            "snapshot_policy": "excluded"}]}),
        json!({"source": {"kind": "boot", "template": "base"}, "surprise": true}),
        json!({"source": {"kind": "boot", "template": "base"}, "class": "best_effort", "lifecycle": {"ttl_secs": 0}}),
    ] {
        let reply = cell
            .call(
                Method::POST,
                "/v1/sandboxes",
                Some(TENANT_TOKEN),
                Some(body.clone()),
            )
            .await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{body}: {}",
            reply.body
        );
    }
    let unread = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(json!({"source": {"kind": "boot", "template": "tenant09/base"}})),
        )
        .await;
    assert_eq!(unread.status, StatusCode::NOT_FOUND, "{}", unread.body);
    let snapshot = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(json!({"source": {"kind": "restore", "from": {"kind": "snapshot", "snapshot": "art1-tenant01-0190f0e87c1a70008000000000000001"}, "template": "base"}})),
        )
        .await;
    assert_eq!(
        snapshot.status,
        StatusCode::NOT_FOUND,
        "a snapshot the caller may not read: {}",
        snapshot.body
    );
}

#[tokio::test]
async fn an_environment_no_guest_takes_is_refused_by_the_variable_s_name() {
    let cell = Cell::new().await;
    let created = boot(&cell).await;
    let id = created.body["sandbox_id"].as_str().unwrap();
    let path = format!("/v1/sandboxes/{id}/environment");
    let placed = cell.placer.requests.lock().len();
    for (name, value) in [
        ("1A", "x"),
        ("A=B", "x"),
        ("AGENTRUN_INTERNAL_A", "x"),
        ("HOLDS_A_NUL", "a\0b"),
    ] {
        let create = json!({
            "source": {"kind": "boot", "template": "base"}, "env": {name: value},
        });
        let update = json!({
            "expected_epoch": "0".repeat(32), "expected_revision": 0, "mode": "patch",
            "env": {name: value}, "remove": [],
        });
        for (method, path, body) in [
            (Method::POST, "/v1/sandboxes", create),
            (Method::PUT, path.as_str(), update),
        ] {
            let reply = cell
                .call_with(method, path, Some(TENANT_TOKEN), Some(body), &key("env"))
                .await;
            assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
            let message = reply.body["message"].as_str().unwrap();
            assert!(message.contains(name), "{path}: {message}");
        }
    }
    assert_eq!(cell.placer.requests.lock().len(), placed);
}

#[tokio::test]
async fn reads_of_absent_or_foreign_sandboxes() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let foreign = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{id}"),
            Some(OTHER_TOKEN),
            None,
        )
        .await;
    assert_eq!(
        foreign.status,
        StatusCode::NOT_FOUND,
        "another tenant's sandbox is absent"
    );
    let malformed = cell
        .call(Method::GET, "/v1/sandboxes/nope", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(malformed.status, StatusCode::NOT_FOUND);
    let tenant = cell.tenant();
    let absent = format!("ar1-{tenant}-0000000000000000000000009-node0001");
    let reply = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{absent}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
}

#[tokio::test]
async fn list_reaches_every_node_and_counts_the_unreached() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 0 });
    cell.placer.push(Script::Ready { on: 1 });
    cell.create().await;
    cell.create().await;
    let all = cell
        .call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(all.status, StatusCode::OK, "{}", all.body);
    assert_eq!(all.body["sandboxes"].as_array().unwrap().len(), 2);
    assert_eq!(all.body["unreached_nodes"], 0);
    assert!(
        all.body["sandboxes"][0].get("data_plane").is_none(),
        "a list omits the data plane"
    );
    // Either of two states, and all of two labels.
    for (query, found) in [
        ("state=paused&state=running&label=node%3Dnodea", 1),
        ("label=node%3Dnodea&label=node%3Dnodea", 1),
        ("label=node%3Dnodea&label=team%3Da", 0),
        ("state=paused", 0),
    ] {
        let path = format!("/v1/sandboxes?{query}");
        let listed = cell
            .call(Method::GET, &path, Some(TENANT_TOKEN), None)
            .await;
        assert_eq!(
            listed.body["sandboxes"].as_array().unwrap().len(),
            found,
            "{query}"
        );
    }
    let filtered = cell
        .call(
            Method::GET,
            "/v1/sandboxes?label=node%3Dnodeb&state=running",
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(filtered.body["sandboxes"].as_array().unwrap().len(), 1);
    let first = cell
        .call(
            Method::GET,
            "/v1/sandboxes?limit=1",
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(first.body["sandboxes"].as_array().unwrap().len(), 1);
    let cursor = first.body["next_cursor"].as_str().unwrap().to_owned();
    let second = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes?limit=1&cursor={cursor}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);
    assert_eq!(second.body["sandboxes"].as_array().unwrap().len(), 1);
    assert_ne!(
        second.body["sandboxes"][0]["sandbox_id"],
        first.body["sandboxes"][0]["sandbox_id"]
    );
    assert_eq!(second.body["next_cursor"], json!(null));
    let others = cell
        .call(Method::GET, "/v1/sandboxes", Some(OTHER_TOKEN), None)
        .await;
    assert_eq!(others.body["sandboxes"], json!([]));
    cell.transport.remove("http://nodeb");
    let partial = cell
        .call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(partial.status, StatusCode::OK);
    assert_eq!(partial.body["unreached_nodes"], 1);
    let consistent = cell
        .call(
            Method::GET,
            "/v1/sandboxes?consistent=true",
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(consistent.status, StatusCode::SERVICE_UNAVAILABLE);
    let bad = cell
        .call(
            Method::GET,
            "/v1/sandboxes?limit=0",
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn mutations_are_idempotent_by_key() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let touch = format!("/v1/sandboxes/{id}:touch");
    let missing = cell
        .call_with(Method::POST, &touch, Some(TENANT_TOKEN), None, NO_KEY)
        .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    let first = cell
        .call_with(Method::POST, &touch, Some(TENANT_TOKEN), None, &key("t-1"))
        .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert!(first.header("idempotency-replayed").is_none());
    let again = cell
        .call_with(Method::POST, &touch, Some(TENANT_TOKEN), None, &key("t-1"))
        .await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
    assert_eq!(again.body["expires_at_ms"], first.body["expires_at_ms"]);
    let resize = format!("/v1/sandboxes/{id}:resize");
    let grown = cell
        .call_with(
            Method::POST,
            &resize,
            Some(TENANT_TOKEN),
            Some(json!({"vcpus": 4})),
            &key("r-1"),
        )
        .await;
    assert_eq!(grown.status, StatusCode::OK, "{}", grown.body);
    assert_eq!(grown.body["vcpus"], 4);
    let conflict = cell
        .call_with(
            Method::POST,
            &resize,
            Some(TENANT_TOKEN),
            Some(json!({"vcpus": 8})),
            &key("r-1"),
        )
        .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.body["code"], "idempotency_conflict");
}

#[tokio::test]
async fn lifecycle_verbs_reach_the_owner() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let patch = cell
        .call_with(
            Method::PATCH,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            Some(json!({"labels": {"x": "y"}, "lifecycle": {"ttl_secs": 60}})),
            &key("p-1"),
        )
        .await;
    assert_eq!(patch.status, StatusCode::OK, "{}", patch.body);
    assert_eq!(patch.body["labels"]["x"], "y");
    assert_eq!(patch.body["effective_lifecycle"]["ttl_secs"], 60);
    let paused = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:pause"),
            Some(TENANT_TOKEN),
            Some(json!({"kind": "filesystem_only", "retention": "node_local"})),
            &key("pa-1"),
        )
        .await;
    assert_eq!(paused.status, StatusCode::OK, "{}", paused.body);
    assert_eq!(paused.body["state"], "paused");
    assert_eq!(paused.body["expires_at_ms"], json!(null));
    let resumed = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:resume"),
            Some(TENANT_TOKEN),
            None,
            &key("re-1"),
        )
        .await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    assert_eq!(resumed.body["state"], "running");
    // The node answers its ready answer; the record carries the run it names.
    assert_eq!(
        resumed.body["execution_id"],
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(78)).to_string()
    );
    assert_eq!(resumed.body["application_start"], "restored");
    assert_eq!(resumed.body["pause_kind"], json!(null));
    assert_eq!(
        resumed.body["labels"]["x"], "y",
        "the rest of the record stays"
    );
    assert!(resumed.body["data_plane"]["endpoint"].is_string());
    assert!(resumed.body["expires_at_ms"].is_number());
    let replayed = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:resume"),
            Some(TENANT_TOKEN),
            None,
            &key("re-1"),
        )
        .await;
    assert_eq!(replayed.status, StatusCode::OK, "{}", replayed.body);
    assert_eq!(replayed.body["execution_id"], resumed.body["execution_id"]);
    let killed = cell
        .call_with(
            Method::DELETE,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
            &key("k-1"),
        )
        .await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    assert_eq!(killed.body["state"], "killing");
    let repeat = cell
        .call_with(
            Method::DELETE,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
            &key("k-1"),
        )
        .await;
    assert_eq!(
        repeat.status,
        StatusCode::OK,
        "a repeat answers the final record: {}",
        repeat.body
    );
    assert_eq!(repeat.header("idempotency-replayed"), Some("true"));
    let gone = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(gone.status, StatusCode::GONE);
    let late = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:touch"),
            Some(TENANT_TOKEN),
            None,
            &key("t-9"),
        )
        .await;
    assert_eq!(late.status, StatusCode::GONE);
}

#[tokio::test]
async fn the_samples_of_a_sandbox_read_while_it_runs_and_after_it_ended() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let path = format!("/v1/sandboxes/{id}/diagnostics");
    let running = cell
        .call(Method::GET, &path, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(running.status, StatusCode::OK, "{}", running.body);
    let killed = cell
        .call_with(
            Method::DELETE,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
            &key("k-1"),
        )
        .await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    let gone = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(gone.status, StatusCode::GONE);
    // The node that ran it kept what its guest recorded: the read outlives the run.
    let ended = cell
        .call(Method::GET, &path, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.body);
    assert_eq!(ended.body["sandbox_id"], id.to_string());
    assert_eq!(ended.body["truncated"], false);
    // An ID no node ever held names nothing, ended or not.
    let text = id.to_string();
    let mut parts: Vec<String> = text.split('-').map(str::to_owned).collect();
    let last = parts[2].pop().unwrap();
    parts[2].push(if last == 'a' { 'b' } else { 'a' });
    let other = parts.join("-");
    let nothing = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{other}/diagnostics"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(nothing.status, StatusCode::NOT_FOUND, "{}", nothing.body);
}

/// A node forgets the row of an ended sandbox a day after its end, and its samples two days later.
#[tokio::test]
async fn the_samples_of_a_sandbox_outlive_its_row() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let read = async |token: &str| {
        let path = format!("/v1/sandboxes/{id}/diagnostics");
        cell.call(Method::GET, &path, Some(token), None).await
    };
    let gone = cell.nodes[0].records.lock().remove(&id.to_string());
    let tenant = gone.expect("it ran on the first node").tenant_id;
    assert_eq!(read(TENANT_TOKEN).await.status, StatusCode::NOT_FOUND);
    let samples = &cell.nodes[0].restores.samples;
    samples.lock().insert(id.to_string(), tenant);
    let kept = read(TENANT_TOKEN).await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    assert_eq!(kept.body["sandbox_id"], id.to_string());
    let foreign = read(OTHER_TOKEN).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
}

/// They lie on the node that ran it last, which its anchor names after its end as well.
#[tokio::test]
async fn the_samples_of_a_sandbox_that_moved_are_read_where_it_ran_last() {
    for is_archived in [true, false] {
        let cell = Cell::new().await;
        let id = cell.create().await;
        let [home, away] = [&cell.nodes[0], &cell.nodes[1]];
        cell.archive(home, &id, None).await;
        let anchor = cell.assign(&id, away, OperationId::new_create()).await;
        away.restored(&id, &anchor);
        cell.confirm(&id).await;
        if is_archived {
            cell.archive(away, &id, None).await;
        } else {
            let path = format!("/v1/sandboxes/{id}");
            let killed = cell
                .call_with(Method::DELETE, &path, Some(TENANT_TOKEN), None, &key("k"))
                .await;
            assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
        }
        away.records.lock().remove(&id.to_string());
        let samples = &away.restores.samples;
        let tenant = id.tenant().to_string();
        samples.lock().insert(id.to_string(), tenant);
        let read = async || {
            let path = format!("/v1/sandboxes/{id}/diagnostics");
            cell.call(Method::GET, &path, Some(TENANT_TOKEN), None)
                .await
        };
        let peers = support::acts::Acts::over(&cell);
        let kept = read().await;
        assert_eq!(kept.status, StatusCode::OK, "{is_archived}: {}", kept.body);
        assert_eq!(kept.body["sandbox_id"], id.to_string());
        let calls = peers.take();
        let last = calls.last().map(String::as_str);
        assert_eq!(
            last,
            Some("nodeb GET diagnostics"),
            "{is_archived}: {calls:?}"
        );
        // Nobody says that there are none while the node cannot be asked.
        cell.transport.remove(&away.origin);
        let unknown = read().await;
        assert_eq!(unknown.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(unknown.body["code"], "owner_unavailable");
    }
}

#[tokio::test]
async fn a_list_refuses_what_it_would_not_filter_by() {
    let cell = Cell::new().await;
    let list = |query: &'static str| cell.call(Method::GET, query, Some(TENANT_TOKEN), None);
    let known = list("/v1/sandboxes?state=running&state=paused&label=a%3Db").await;
    assert_eq!(known.status, StatusCode::OK, "{}", known.body);
    let nodes = support::acts::Acts::over(&cell);
    let labels: String = (0..17).map(|n| format!("&label=k{n}%3Dv")).collect();
    let many = format!("/v1/sandboxes?limit=1{labels}");
    let refused = cell
        .call(Method::GET, &many, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    for query in [
        "/v1/sandboxes?state=asleep",
        "/v1/sandboxes?label=a",
        "/v1/sandboxes?limit=many",
        "/v1/sandboxes?consistent=yes",
        "/v1/sandboxes?stat=running",
        "/v1/sandboxes?limit=1&limit=2",
        "/v1/sandboxes?label=a%3Db&label=a%3Dc",
        "/v1/sandboxes?label=a",
        "/v1/sandboxes?label=%3Da",
    ] {
        let refused = list(query).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{query}: {}",
            refused.body
        );
        assert_eq!(refused.body["code"], "invalid_request", "{query}");
    }
    assert_eq!(nodes.take(), [""; 0], "nobody is asked");
}

/// The node carries out what the caller asked, and what it was not asked it is not told.
#[tokio::test]
async fn a_pause_and_a_capture_pass_their_fields_on() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let sent = |verb: &str| -> Vec<Value> {
        let verbs = cell.nodes[0].verbs.lock();
        let of_it = verbs.iter().filter(|(name, _)| name == verb);
        of_it.map(|(_, body)| body.clone()).collect()
    };
    let asked = json!({
        "drop_page_cache": true, "hook_timeout_ms": 1_500, "memory_compression": "zstd:3",
    });
    for (n, (verb, to, of)) in [
        ("pause", "pause", json!({"retention": "node_local"})),
        ("fork", "fork-source", json!({"count": 1, "publish": true})),
        ("snapshot", "fork-source", json!({})),
    ]
    .into_iter()
    .enumerate()
    {
        for (told, fields) in [(false, json!({})), (true, asked.clone())] {
            let mut body = of.clone();
            let members = fields.as_object().unwrap().clone();
            body.as_object_mut().unwrap().extend(members);
            let before = sent(to).len();
            let path = format!("/v1/sandboxes/{id}:{verb}");
            let name = format!("p-{n}-{told}");
            let done = cell
                .call_with(
                    Method::POST,
                    &path,
                    Some(TENANT_TOKEN),
                    Some(body),
                    &key(&name),
                )
                .await;
            assert!(done.status.is_success(), "{verb}: {}", done.body);
            let asked_for = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                while sent(to).len() == before {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
            });
            asked_for.await.expect("the node is asked");
            let got = sent(to).pop().unwrap();
            for (field, value) in asked.as_object().unwrap() {
                let absent = json!(null);
                let got = got
                    .get(field)
                    .filter(|got| **got != json!(false))
                    .unwrap_or(&absent);
                assert_eq!(got, if told { value } else { &absent }, "{verb}: {field}");
            }
            if verb == "pause" {
                // A node that is told nothing would archive for a tenant that keeps no archive.
                assert!(got["archive_target"].is_string(), "{got}");
            }
            let mut records = cell.nodes[0].records.lock();
            let record = records.get_mut(&id.to_string()).unwrap();
            record.state = agentrun_internal_api::models::NodeSandboxLifecycle::Running;
            record.execution_id = Some(agentrun_identity::Uuid::from_bytes([7; 16]));
        }
    }
}

/// A hook has from a tenth of a second to ten minutes; what lies outside is refused, never cut.
#[tokio::test]
async fn the_time_of_a_hook_has_two_ends_that_no_capture_passes() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let ask = async |verb: &str, mut body: Value, ms: u64| {
        body["hook_timeout_ms"] = json!(ms);
        let path = format!("/v1/sandboxes/{id}:{verb}");
        let name = format!("h-{verb}-{ms}");
        let name = key(&name);
        cell.call_with(Method::POST, &path, Some(TENANT_TOKEN), Some(body), &name)
            .await
    };
    let asked = |cell: &Cell| {
        let verbs = cell.nodes[0].verbs.lock();
        let captures = verbs
            .iter()
            .filter(|(name, _)| name == "pause" || name == "fork-source");
        captures
            .map(|(_, body)| body["hook_timeout_ms"].clone())
            .collect::<Vec<_>>()
    };
    for ms in [0, 99, 600_001, u64::from(u32::MAX) + 100] {
        for (verb, body) in [
            ("pause", json!({})),
            ("snapshot", json!({})),
            ("fork", json!({"count": 1})),
        ] {
            let refused = ask(verb, body, ms).await;
            let status = refused.status;
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "{verb} {ms}: {}",
                refused.body
            );
            assert_eq!(refused.body["code"], "invalid_request", "{verb} {ms}");
        }
    }
    assert!(asked(&cell).is_empty(), "no node is asked");
    for ms in [100, 600_000] {
        let paused = ask("pause", json!({"retention": "node_local"}), ms).await;
        assert!(paused.status.is_success(), "{ms}: {}", paused.body);
        assert_eq!(asked(&cell).pop(), Some(json!(ms)));
        let mut records = cell.nodes[0].records.lock();
        let record = records.get_mut(&id.to_string()).unwrap();
        record.state = agentrun_internal_api::models::NodeSandboxLifecycle::Running;
        record.execution_id = Some(agentrun_identity::Uuid::from_bytes([7; 16]));
    }
}

#[tokio::test]
async fn a_fork_is_an_operation_after_its_checks() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let fork = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:fork"),
            Some(TENANT_TOKEN),
            Some(json!({"count": 2})),
            &key("f-1"),
        )
        .await;
    assert_eq!(fork.status, StatusCode::ACCEPTED, "{}", fork.body);
    assert_eq!(fork.body["kind"], "fork");
    let again = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:fork"),
            Some(TENANT_TOKEN),
            Some(json!({"count": 2})),
            &key("f-1"),
        )
        .await;
    assert_eq!(again.body["operation_id"], fork.body["operation_id"]);
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
    let published = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:snapshot"),
            Some(TENANT_TOKEN),
            Some(json!({"publish": false})),
            &key("s-1"),
        )
        .await;
    assert_eq!(published.body["code"], "unsupported_combination");
    let too_many = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:fork"),
            Some(TENANT_TOKEN),
            Some(json!({"count": 101})),
            &key("f-2"),
        )
        .await;
    assert_eq!(too_many.body["code"], "invalid_request");
    let unknown = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:explode"),
            Some(TENANT_TOKEN),
            None,
            &key("x"),
        )
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

/// Unpublished, no child leaves the parent's node: one a node is not possible, and a caller that
/// would rather have it than not is told so and is not surprised.
#[tokio::test]
async fn a_spread_over_nodes_needs_a_published_checkpoint() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let path = format!("/v1/sandboxes/{id}:fork");
    for spread in ["reject", "relax"] {
        for (count, status) in [(2, StatusCode::BAD_REQUEST), (1, StatusCode::ACCEPTED)] {
            let body = json!({"count": count,
                "spread": {"max_per_node": 1, "when_unsatisfiable": spread}});
            let name = format!("{spread}-{count}");
            let reply = cell
                .call_with(
                    Method::POST,
                    &path,
                    Some(TENANT_TOKEN),
                    Some(body),
                    &key(&name),
                )
                .await;
            assert_eq!(reply.status, status, "{name}: {}", reply.body);
            if status == StatusCode::BAD_REQUEST {
                assert_eq!(reply.body["code"], "unsupported_combination");
            }
        }
    }
}

/// The captures that the cell's first node was asked for: the operation of each.
fn captures(cell: &Cell) -> Vec<String> {
    let verbs = cell.nodes[0].verbs.lock();
    let captures = verbs.iter().filter(|(verb, _)| verb == "fork-source");
    let operation = |body: &Value| {
        body["mutation"]["operation_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    captures
        .map(|(_, body)| operation(body).replace('-', ""))
        .collect()
}

/// The parent's node captures while the worker has not seen the operation yet.
#[tokio::test]
async fn an_accepted_fork_has_its_parent_captured_at_once_and_once() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let fork = async |name: &str| {
        cell.call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:fork"),
            Some(TENANT_TOKEN),
            Some(json!({"count": 2})),
            &key(name),
        )
        .await
    };
    // The node refuses it: the fork stands, and the worker asks again.
    let accepted = fork("f-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let asked = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while captures(&cell).is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    });
    asked.await.expect("the capture is asked for");
    let operation = accepted.body["operation_id"].as_str().unwrap();
    assert_eq!(captures(&cell), [operation]);
    // The same request again is the same fork: nothing is asked twice.
    assert_eq!(fork("f-1").await.status, StatusCode::ACCEPTED);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(captures(&cell).len(), 1);
}

/// A child reads its memory and its root as the fork says, and as the tenant's policy does where
/// the fork says nothing.
#[tokio::test]
async fn the_children_of_a_fork_read_as_it_or_its_tenant_says() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let read = async |name: &str, body: Value| {
        let path = format!("/v1/sandboxes/{id}:fork");
        let accepted = cell
            .call_with(
                Method::POST,
                &path,
                Some(TENANT_TOKEN),
                Some(body),
                &key(name),
            )
            .await;
        assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
        let operation = accepted.body["operation_id"].as_str().unwrap();
        let path = format!("/internal/v1/operations/{operation}");
        let view = store_admin(&cell.store, Method::GET, &path, Value::Null).await;
        let children = view["children"].as_array().unwrap().clone();
        assert_eq!(children.len(), 2);
        assert_eq!(children[0]["remote_memory"], children[1]["remote_memory"]);
        (
            children[0]["remote_memory"].clone(),
            children[0]["rootfs"].clone(),
        )
    };
    let own = read("own", json!({"count": 2})).await;
    let narrow = json!({"count": 2, "remote_memory": ["device"], "root": ["assembled"]});
    let asked = read("asked", narrow).await;
    assert_eq!(asked, (json!(["device"]), json!(["assembled"])));
    assert_ne!(own, asked, "the tenant may use more than one of each");
    // A create that says nothing gets the tenant's.
    let request = cell.placer.requests.lock().last().unwrap().clone();
    let workload: Value = serde_json::from_slice(&request.workload).unwrap();
    let tenant_s = (
        workload["remote_memory"].clone(),
        workload["rootfs"].clone(),
    );
    assert_eq!(own, tenant_s);
    let none = json!({"count": 2, "spread": {"max_per_node": 0, "when_unsatisfiable": "relax"}});
    let path = format!("/v1/sandboxes/{id}:fork");
    let refused = cell
        .call_with(
            Method::POST,
            &path,
            Some(TENANT_TOKEN),
            Some(none),
            &key("n"),
        )
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
}

/// The children of the operation `id` in the store: each one's nodes and its state.
async fn planned(cell: &Cell, id: &Value) -> Vec<(Vec<String>, String)> {
    let path = format!("/internal/v1/operations/{}", id.as_str().unwrap());
    let view = store_admin(&cell.store, Method::GET, &path, Value::Null).await;
    let children = view["children"].as_array().unwrap();
    let nodes = |child: &Value| {
        let nodes = child["nodes"].as_array().unwrap().iter();
        nodes
            .map(|node| node["node_id"].as_str().unwrap().to_owned())
            .collect()
    };
    children
        .iter()
        .map(|child| (nodes(child), child["state"].as_str().unwrap().to_owned()))
        .collect()
}

#[tokio::test]
async fn a_fork_s_children_go_where_there_is_room_for_them() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let fork = async |body: Value, name: &str| {
        cell.call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:fork"),
            Some(TENANT_TOKEN),
            Some(body),
            &key(name),
        )
        .await
    };
    let names = |names: &[&str]| {
        names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    let pending = |nodes: &[&str]| (names(nodes), "pending".to_owned());

    // Room for one more on the parent's node: a child each takes its own.
    cell.placer
        .restate(&cell.nodes[0], |node| node.free = room_of(2, 2_048));
    let published = fork(json!({"count": 2, "publish": true}), "f-1").await;
    assert_eq!(published.status, StatusCode::ACCEPTED, "{}", published.body);
    assert_eq!(
        planned(&cell, &published.body["operation_id"]).await,
        [pending(&["nodea", "nodeb"]), pending(&["nodeb", "nodea"])],
        "each can go to the parent's node, where the checkpoint lies"
    );
    let strict = json!({"count": 1, "publish": true,
        "spread": {"max_per_node": 1, "when_unsatisfiable": "reject"}});
    let strict = fork(strict, "f-0").await;
    assert_eq!(strict.status, StatusCode::ACCEPTED, "{}", strict.body);
    assert_eq!(
        planned(&cell, &strict.body["operation_id"]).await.len(),
        1,
        "a strict spread names what the plan names"
    );
    // Unpublished only the parent's node reads it: the second is told at once.
    let local = fork(json!({"count": 2}), "f-2").await;
    assert_eq!(local.status, StatusCode::ACCEPTED, "{}", local.body);
    assert_eq!(
        planned(&cell, &local.body["operation_id"]).await,
        [pending(&["nodea"]), (Vec::new(), "rejected".to_owned())]
    );
    // Room for none: nothing is captured, and a fork that was accepted is still answered.
    cell.placer
        .restate(&cell.nodes[0], |node| node.free = room_of(1, 2_048));
    let full = fork(json!({"count": 2}), "f-3").await;
    assert_eq!(
        full.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        full.body
    );
    assert_eq!(full.body["code"], "capacity_unavailable");
    let again = fork(json!({"count": 2}), "f-2").await;
    assert_eq!(again.status, StatusCode::ACCEPTED, "{}", again.body);
    assert_eq!(again.body["operation_id"], local.body["operation_id"]);
}

#[tokio::test]
async fn tickets_are_issued_and_rate_limited() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let connect = cell
        .call(
            Method::POST,
            &format!("/v1/sandboxes/{id}/connect"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(connect.status, StatusCode::OK, "{}", connect.body);
    assert_eq!(connect.body["sandbox_id"], id.to_string());
    assert_eq!(connect.header("ratelimit-limit"), Some("2"));
    assert_eq!(connect.header("ratelimit-remaining"), Some("1"));
    let ingress = cell
        .call(
            Method::POST,
            &format!("/v1/sandboxes/{id}/ingress"),
            Some(TENANT_TOKEN),
            Some(json!({"port": 8080})),
        )
        .await;
    assert_eq!(ingress.status, StatusCode::OK, "{}", ingress.body);
    assert!(ingress.body["url"].as_str().unwrap().starts_with(&format!(
        "https://ingress.example.test/sandbox/{id}/8080/?cap=atk1."
    )));
    let limited = cell
        .call(
            Method::POST,
            &format!("/v1/sandboxes/{id}/connect"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.body["code"], "rate_limited");
    assert!(
        limited
            .header("retry-after")
            .unwrap()
            .parse::<u64>()
            .unwrap()
            >= 1
    );
    assert_eq!(limited.header("ratelimit-remaining"), Some("0"));
    let other_group = cell
        .call(
            Method::GET,
            &format!("/v1/sandboxes/{id}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(
        other_group.status,
        StatusCode::OK,
        "another group is not limited"
    );
}

#[tokio::test]
async fn a_port_ticket_names_its_port_and_lives_a_working_day() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let ask = async |port: &str, body| {
        let path = format!("/v1/sandboxes/{id}/ports/{port}/ticket");
        cell.call(Method::POST, &path, Some(TENANT_TOKEN), Some(body))
            .await
    };
    let first = ask("3389", json!({})).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["sandbox_id"], id.to_string());
    assert_eq!(first.body["port"], 3389);
    let token = first.body["ticket"].as_str().unwrap();
    assert!(token.starts_with("atk1."), "{token}");
    // The daemon's port has a ticket of its own.
    let refused = ask("49983", json!({})).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    let limited = ask("3389", json!({"ttl_secs": 60})).await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
}

/// A node whose control process says that it holds a sandbox, and whose network process has just told
/// a proxy that it does not.
#[tokio::test]
async fn a_node_that_a_proxy_asked_in_vain_is_not_named_again() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&reads);
    cell.transport.serve(
        STORE,
        cell.store.clone().layer(axum::middleware::map_request(
            move |request: axum::extract::Request| {
                counted.fetch_add(1, Ordering::SeqCst);
                async move { request }
            },
        )),
    );
    let ask = async |query: &str| {
        let path = format!("/internal/v1/data-plane/sandboxes/{id}/owner{query}");
        cell.call(Method::GET, &path, Some(DP_TOKEN), None).await
    };
    let counted = || API_METRICS.not_here_disagreements_total.value();
    let before = counted();

    let refused = ask("?not_here=node0002&not_here=node0001").await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        refused.body["code"], "owner_unavailable",
        "{}",
        refused.body
    );
    assert_eq!(refused.body["retryable"], true);
    assert_eq!(refused.header("retry-after"), Some("1"));
    assert_eq!(counted(), before + 1);

    // What was known of the sandbox stands, and another node's name says nothing about this one.
    for query in ["", "?not_here=node0002"] {
        let owner = ask(query).await;
        assert_eq!(owner.status, StatusCode::OK, "{}", owner.body);
        assert_eq!(
            owner.body["data_plane_address"],
            "https://nodea.data.test:443"
        );
    }
    assert_eq!(counted(), before + 1);
    assert_eq!(reads.load(Ordering::SeqCst), 0, "the store was asked");

    let nine = "&not_here=node0002".repeat(9).replacen('&', "?", 1);
    for query in [
        nine.as_str(),
        "?not_here=NODE",
        "?not_here=node0001,node0002",
        "?nothere=node0001",
    ] {
        let refused = ask(query).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{query}: {}",
            refused.body
        );
        assert_eq!(refused.body["code"], "invalid_request");
    }
}

#[tokio::test]
async fn data_plane_metrics_and_roles() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let table = cell
        .call(
            Method::GET,
            "/internal/v1/data-plane/nodes",
            Some(DP_TOKEN),
            None,
        )
        .await;
    assert_eq!(table.status, StatusCode::OK, "{}", table.body);
    assert_eq!(table.body["nodes"][0]["node_tag"], "node0001");
    assert_eq!(table.body["nodes"].as_array().unwrap().len(), 2);
    let owner = cell
        .call(
            Method::GET,
            &format!("/internal/v1/data-plane/sandboxes/{id}/owner"),
            Some(DP_TOKEN),
            None,
        )
        .await;
    assert_eq!(owner.status, StatusCode::OK, "{}", owner.body);
    assert_eq!(
        owner.body["data_plane_address"],
        "https://nodea.data.test:443"
    );
    let tenant = cell
        .call(
            Method::GET,
            "/internal/v1/data-plane/nodes",
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(tenant.status, StatusCode::FORBIDDEN);
    let metrics = cell
        .call(
            Method::GET,
            "/internal/v1/metrics",
            Some(SCRAPER_TOKEN),
            None,
        )
        .await;
    assert_eq!(metrics.status, StatusCode::OK);
    let none = cell
        .call(Method::GET, "/internal/v1/metrics", None, None)
        .await;
    assert_eq!(none.status, StatusCode::UNAUTHORIZED);
    let migration = cell
        .call(
            Method::POST,
            "/internal/v1/migrations",
            Some(OPERATOR_TOKEN),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        migration.status,
        StatusCode::FORBIDDEN,
        "the operator is not the migrator"
    );
}

/// The migration settings of a cell that offers it.
const MIGRATION: &str = r#"
[migration]
token_file = "/s/migrator"
deadline_secs = 600
stop_timeout_secs = 120
restore_lease_secs = 120
retry_attempts = 3
retry_window_secs = 600
rounds = 8
round_residual_mib = 32
round_residual_ms = 200
rounds_secs = 30
hold_margin_secs = 180
"#;

#[tokio::test]
async fn an_evacuation_names_a_node_of_the_cell_and_an_end_within_a_week() {
    let cell = Cell::with(store_router(), MIGRATION).await;
    cell.placer.drains.lock().insert(cell.nodes[0].key(), true);
    let start = async |node: &str, secs: u64| {
        let body = json!({"node_id": node, "deadline_secs": secs});
        let path = "/internal/v1/evacuations";
        cell.call(Method::POST, path, Some(MIGRATOR_TOKEN), Some(body))
            .await
    };
    for (node, secs, status) in [
        ("nodea", 0, StatusCode::BAD_REQUEST),
        ("nodea", 604_801, StatusCode::BAD_REQUEST),
        ("nodez", 600, StatusCode::NOT_FOUND),
        ("nodea", 1, StatusCode::ACCEPTED),
        ("nodea", 604_800, StatusCode::ACCEPTED),
    ] {
        let reply = start(node, secs).await;
        assert_eq!(reply.status, status, "{node} for {secs} s: {}", reply.body);
    }
}

#[tokio::test]
async fn an_evacuation_is_accepted_only_at_a_node_its_operator_drained() {
    let cell = Cell::with(store_router(), MIGRATION).await;
    let node = cell.nodes[0].key();
    let start = || {
        cell.call(
            Method::POST,
            "/internal/v1/evacuations",
            Some(MIGRATOR_TOKEN),
            Some(json!({"node_id": "nodea", "deadline_secs": 600})),
        )
    };
    let read = || {
        cell.call(
            Method::GET,
            "/internal/v1/evacuations/nodea",
            Some(MIGRATOR_TOKEN),
            None,
        )
    };
    // No live stream states the node's drain here: asked again.
    let unknown = start().await;
    assert_eq!(
        unknown.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        unknown.body
    );
    assert_eq!(unknown.body["retryable"], json!(true));
    // It still admits creates: refused, and no row is written.
    cell.placer.drains.lock().insert(node.clone(), false);
    let open = start().await;
    assert_eq!(open.status, StatusCode::CONFLICT, "{}", open.body);
    assert_eq!(open.body["code"], "lifecycle_conflict");
    assert_eq!(read().await.status, StatusCode::NOT_FOUND);
    // Drained: accepted, and the sweep carries it out.
    cell.placer.drains.lock().insert(node, true);
    let accepted = start().await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    assert_eq!(accepted.body["state"], "running");
    assert_eq!(accepted.body["node_id"], "nodea");
    let held = read().await;
    assert_eq!(held.status, StatusCode::OK, "{}", held.body);
    assert_eq!(held.body["state"], "running");
    // Called off, and again; a node without one has none to call off.
    let cancel = async |node: &str| {
        let path = format!("/internal/v1/evacuations/{node}:cancel");
        cell.call(Method::POST, &path, Some(MIGRATOR_TOKEN), None)
            .await
    };
    for _ in 0..2 {
        let cancelled = cancel("nodea").await;
        assert_eq!(cancelled.status, StatusCode::OK, "{}", cancelled.body);
        assert_eq!(cancelled.body["state"], "cancelled");
    }
    assert_eq!(cancel("nodeb").await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_cell_that_states_no_migration_settings_evacuates_no_node() {
    let cell = Cell::new().await;
    cell.placer.drains.lock().insert(cell.nodes[0].key(), true);
    let reply = cell
        .call(
            Method::POST,
            "/internal/v1/evacuations",
            Some(OPERATOR_TOKEN),
            Some(json!({"node_id": "nodea", "deadline_secs": 600})),
        )
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
    assert_eq!(reply.body["code"], "unsupported_combination");
}

/// Numbers of a node are read by the names of its catalog: one that is missing or doubled gives a
/// number to the wrong resource.
#[tokio::test]
async fn a_node_sells_only_what_its_catalog_lists_once() {
    let cell = Cell::new().await;
    let node = &cell.nodes[0];
    let register = async |descriptors: Value, allocatable: Value| {
        let mut body = node.registration();
        body["catalog"]["descriptors"] = descriptors;
        body["allocatable"] = allocatable;
        cell.call(
            Method::POST,
            "/internal/v1/nodes/register",
            Some(&node.identity_token),
            Some(body),
        )
        .await
    };
    let sold = json!({"vcpu": 4_000, "memory": 1_024});
    let whole = register(json!(["vcpu", "memory", "disk"]), sold.clone()).await;
    assert_eq!(whole.status, StatusCode::OK, "{}", whole.body);
    for (listed, sold) in [
        (json!(["vcpu", "memory"]), json!({"vcpu": 4_000, "gpu": 1})),
        (json!(["vcpu", "memory", "vcpu"]), sold),
    ] {
        let refused = register(listed.clone(), sold).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{listed}: {}",
            refused.body
        );
        assert_eq!(refused.body["code"], "invalid_request", "{listed}");
    }
}

#[tokio::test]
async fn node_registration_checks_the_identity() {
    let cell = Cell::new().await;
    let a = &cell.nodes[0];
    let b = &cell.nodes[1];
    let mismatch = cell
        .call(
            Method::POST,
            "/internal/v1/nodes/register",
            Some(&b.identity_token),
            Some(a.registration()),
        )
        .await;
    assert_eq!(mismatch.status, StatusCode::FORBIDDEN);
    // The IDs of a node's sandboxes carry its tag.
    for tag in ["", "NODE0001", "node001", "node-001"] {
        let mut body = a.registration();
        body["node_tag"] = json!(tag);
        let path = "/internal/v1/nodes/register";
        let refused = cell
            .call(Method::POST, path, Some(&a.identity_token), Some(body))
            .await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{tag}");
    }
    let mut slow = a.registration();
    slow["beat_interval_secs"] = json!(10);
    let refused = cell
        .call(
            Method::POST,
            "/internal/v1/nodes/register",
            Some(&a.identity_token),
            Some(slow),
        )
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    let again = cell
        .call(
            Method::POST,
            "/internal/v1/nodes/register",
            Some(&a.identity_token),
            Some(a.registration()),
        )
        .await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["condemnations"], json!([]));
    // The store holds what each tag names: its refusal is final, and the node reads why.
    let mut taken = b.registration();
    taken["node_tag"] = a.registration()["node_tag"].clone();
    let mut another = b.registration();
    another["node_tag"] = json!("node0009");
    for (body, code) in [(taken, "node_tag_taken"), (another, "node_tag_conflict")] {
        let path = "/internal/v1/nodes/register";
        let refused = cell
            .call(Method::POST, path, Some(&b.identity_token), Some(body))
            .await;
        assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
        assert_eq!(refused.body["code"], code);
        assert_eq!(refused.body["retryable"], false);
    }
}

#[tokio::test]
async fn a_node_cannot_point_the_cell_at_an_address_no_node_has() {
    let cell = Cell::new().await;
    let a = &cell.nodes[0];
    let state = async |control: &str| {
        let mut body = a.registration();
        body["control_address"] = json!(control);
        let path = "/internal/v1/nodes/register";
        let reply = cell
            .call(Method::POST, path, Some(&a.identity_token), Some(body))
            .await;
        reply.status
    };
    let before = cell.server.state().nodes.view().revision();
    // The metadata service of a cloud host, and a URL whose rest would stand before each path.
    assert_eq!(state("http://169.254.169.254").await, StatusCode::FORBIDDEN);
    assert_eq!(
        state("https://user:pw@h:1/x?y").await,
        StatusCode::BAD_REQUEST
    );
    let view = cell.server.state().nodes.view();
    assert_eq!(view.revision(), before);
    let held = view.nodes().find(|node| node.node_id.as_str() == a.node_id);
    assert_eq!(held.unwrap().control_origin, a.origin);
}

#[tokio::test]
async fn a_node_that_holds_the_cell_s_members_is_not_told_them_again() {
    let cell = Cell::new().await;
    let a = &cell.nodes[0];
    let ask = async |endpoint: &str, held: Option<&str>| {
        let body = json!({
            "consumer_endpoint": endpoint, "member_cursor": null,
            "members_generation": held, "interests": [],
        });
        let path = "/internal/v1/artifacts/ranges:discover";
        cell.call(Method::POST, path, Some(&a.identity_token), Some(body))
            .await
    };
    let own = "ab".repeat(32);
    let whole = ask(&own, None).await;
    assert_eq!(whole.status, StatusCode::OK, "{}", whole.body);
    let members = whole.body["members"].as_array().unwrap();
    assert_eq!(members.len(), cell.nodes.len());
    let generation = whole.body["members_generation"].as_str().unwrap();

    let same = ask(&own, Some(generation)).await;
    assert_eq!(same.body["members"], json!([]));
    assert_eq!(same.body["members_generation"], generation);
    assert!(
        same.body["members_expire_at_unix_seconds"].as_u64()
            >= whole.body["members_expire_at_unix_seconds"].as_u64()
    );
    let other = ask(&own, Some("0123")).await;
    assert_eq!(other.body["members"], whole.body["members"]);
    // Only a member asks, by the endpoint it registered.
    let stranger = ask(&"cd".repeat(32), None).await;
    assert_eq!(stranger.status, StatusCode::FORBIDDEN);
}

/// A node that misses a member trusts one peer too few, and no page says so.
#[tokio::test]
async fn the_members_of_a_large_cell_come_in_pages_each_once() {
    // Beside the two of every cell, which its configuration names too.
    let more = |n: usize| (format!("more-{n:04}"), format!("{:032x}", n + 100));
    let listed = |n| {
        let (node, instance) = more(n);
        format!(
            "[[nodes]]\nnode_id = \"{node}\"\ninstance_uid = \"{instance}\"\n\
             identity_token_file = \"/s/{node}-id\"\ncontrol_token_file = \"/s/{node}-control\"\n"
        )
    };
    let nodes: String = (0..258).map(listed).collect();
    let cell = Cell::with_secrets(store_router(), &nodes, |secrets| {
        for n in 0..258 {
            for of in ["id", "control"] {
                let node = more(n).0;
                secrets.put(format!("/s/{node}-{of}"), format!("{node}-{of}-0123456789"));
            }
        }
    })
    .await;
    let a = &cell.nodes[0];
    let record = store_nodes(&cell).await["nodes"][0].clone();
    for n in 0..258 {
        let mut record = record.clone();
        let (node, instance) = more(n);
        record["instance"] = json!({"node_id": node, "instance_uid": instance});
        record["node_tag"] = json!(format!("m{n:07}"));
        record["peer"]["endpoint_id"] = json!(format!("{n:064x}"));
        let path = "/internal/v1/registry/nodes";
        let (status, body) = cell.store_call(Method::POST, path, record).await;
        assert!(status.is_success(), "{body}");
    }
    cell.server.refresh_nodes().await.unwrap();
    let mut cursor = Value::Null;
    let (mut sizes, mut named) = (Vec::new(), std::collections::BTreeSet::new());
    loop {
        let body = json!({
            "consumer_endpoint": "ab".repeat(32), "member_cursor": cursor,
            "members_generation": null, "interests": [],
        });
        let path = "/internal/v1/artifacts/ranges:discover";
        let page = cell
            .call(Method::POST, path, Some(&a.identity_token), Some(body))
            .await;
        assert_eq!(page.status, StatusCode::OK, "{}", page.body);
        let members = page.body["members"].as_array().unwrap();
        sizes.push(members.len());
        for member in members {
            let node = member["identity"]["node_instance_key"].as_str().unwrap();
            assert!(named.insert(node.to_owned()), "{node} twice");
        }
        cursor = page.body["next_member_cursor"].clone();
        if cursor.is_null() {
            break;
        }
    }
    assert_eq!(sizes, [128, 128, 4]);
    assert_eq!(named.len(), 260);
}

/// The store's own list of nodes.
async fn store_nodes(cell: &Cell) -> Value {
    let path = "/internal/v1/nodes/snapshot";
    let (status, body) = cell.store_call(Method::GET, path, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn a_node_the_store_forgot_is_told_to_register_again() {
    use agentrun_cp_store::backend::{Access, Cond, Value as Column};
    use agentrun_cp_store::schema::Table;

    let (router, store) = store_router_and_store();
    let cell = Cell::with(router, "").await;
    let a = &cell.nodes[0];
    let call = async |path: &str, body: Value| {
        cell.call(Method::POST, path, Some(&a.identity_token), Some(body))
            .await
    };
    let discover = json!({
        "consumer_endpoint": "ab".repeat(32), "member_cursor": null, "members_generation": null,
        "interests": [],
    });
    let discover = async || call("/internal/v1/artifacts/ranges:discover", discover.clone()).await;
    assert_eq!(discover().await.status, StatusCode::OK);
    // The database is restored to a time before the node registered.
    let node = Cond::Eq("node_id", Column::text("nodea"));
    store
        .call_blocking(Access::Write, &|tx| {
            tx.delete_where(Table::Nodes, std::slice::from_ref(&node))?;
            tx.new_epoch().map(drop)
        })
        .unwrap();
    cell.server.refresh_nodes().await.unwrap();
    let forgotten = discover().await;
    assert_eq!(forgotten.status, StatusCode::CONFLICT, "{}", forgotten.body);
    assert_eq!(forgotten.body["code"], "node_registration_required");
    assert_eq!(forgotten.body["retryable"], false);
    let again = call("/internal/v1/nodes/register", a.registration()).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(discover().await.status, StatusCode::OK);
}

/// A body names no sender. The store is told whose token came with it, and knows by that alone
/// whether the sandbox is the sender's.
#[tokio::test]
async fn an_archive_goes_to_the_store_under_the_name_that_its_token_proves() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let [home, other] = [&cell.nodes[0], &cell.nodes[1]];
    let callers: Arc<parking_lot::Mutex<Vec<Value>>> = Arc::default();
    let seen = Arc::clone(&callers);
    let listen = move |request: axum::extract::Request, next: axum::middleware::Next| {
        let seen = Arc::clone(&seen);
        async move {
            let (head, body) = request.into_parts();
            let body = axum::body::to_bytes(body, 1 << 20).await.unwrap();
            if head.uri.path().starts_with("/internal/v1/archives/") {
                let sent: Value = serde_json::from_slice(&body).unwrap();
                seen.lock().push(sent["caller"].clone());
            }
            let request = axum::extract::Request::from_parts(head, body.into());
            next.run(request).await
        }
    };
    let store = cell.store.clone().layer(axum::middleware::from_fn(listen));
    cell.transport.serve(STORE, store);

    let record = home.records.lock()[&id.to_string()].clone();
    let commit = support::life::archive_commit(home, &record, &id, None)["commit"].clone();
    let abandon = json!({
        "sandbox_id": id, "artifact_id": commit["artifact"]["artifact_id"], "tenancy": "0",
        "archive_attempt_id": commit["archive_attempt_id"],
        "commit_not_after": commit["commit_not_after"],
    });
    let send = async |node: &FakeNode, verb: &str, body: &Value| {
        let path = format!("/internal/v1/archives:{verb}");
        let token = Some(&*node.identity_token);
        let reply = cell
            .call(Method::POST, &path, token, Some(body.clone()))
            .await;
        let caller = json!({"node_id": node.node_id, "instance_uid": node.instance});
        assert_eq!(std::mem::take(&mut *callers.lock()), [caller], "{verb}");
        reply
    };
    let foreign = send(other, "commit", &commit).await;
    assert_eq!(foreign.status, StatusCode::OK, "{}", foreign.body);
    assert_eq!(foreign.body["outcome"], "superseded");
    let taken = send(home, "commit", &commit).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    assert_eq!(taken.body["outcome"], "committed");
    let settled = send(home, "abandon", &abandon).await;
    assert_eq!(settled.status, StatusCode::OK, "{}", settled.body);
    assert_eq!(settled.body["outcome"], "committed");
}

#[tokio::test]
async fn node_commits_are_relayed_to_the_store_with_their_caller() {
    let cell = Cell::new().await;
    let a = &cell.nodes[0];
    let body = json!({"sandbox_id": format!("ar1-{}-0000000000000000000000009-node0001", cell.tenant()), "tenancy": "0"});
    let reply = cell
        .call(
            Method::POST,
            "/internal/v1/replicas:release",
            Some(&a.identity_token),
            Some(body),
        )
        .await;
    assert!(
        reply.status.is_success() || reply.body["code"].is_string(),
        "{}",
        reply.body
    );
    let tenant = cell
        .call(
            Method::POST,
            "/internal/v1/replicas:release",
            Some(TENANT_TOKEN),
            Some(json!({})),
        )
        .await;
    assert_eq!(tenant.status, StatusCode::FORBIDDEN);
    let invalid = cell
        .call(
            Method::POST,
            "/internal/v1/archives:commit",
            Some(&a.identity_token),
            Some(json!({"nope": 1})),
        )
        .await;
    assert_eq!(invalid.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid.body["code"], "invalid_request");
}

#[tokio::test]
async fn operations_snapshots_and_toolkits_read_the_store() {
    let cell = Cell::new().await;
    for path in [
        "/v1/operations/0190f0e87c1a70008000000000000001",
        // UUID text has one spelling: another names no operation.
        "/v1/operations/0190f0e8-7c1a-7000-8000-000000000001",
    ] {
        let op = cell.call(Method::GET, path, Some(TENANT_TOKEN), None).await;
        assert_eq!(op.status, StatusCode::NOT_FOUND, "{}", op.body);
    }
    let snapshots = cell
        .call(Method::GET, "/v1/snapshots", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(snapshots.status, StatusCode::OK, "{}", snapshots.body);
    assert_eq!(snapshots.body["snapshots"], json!([]));
    let toolkits = cell
        .call(Method::GET, "/v1/toolkits", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(toolkits.status, StatusCode::OK, "{}", toolkits.body);
    let profiles = cell
        .call(Method::GET, "/v1/warm-profiles", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(profiles.status, StatusCode::OK, "{}", profiles.body);
    let templates = cell
        .call(Method::GET, "/v1/templates", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(templates.status, StatusCode::OK, "{}", templates.body);
}

#[tokio::test]
async fn network_policy_versions_are_content_idempotent() {
    let cell = Cell::new().await;
    let path = "/v1/network-policies/web/versions/v1";
    let document = json!({"allow": {"mode": "none"}, "deny": []});
    let first = cell
        .call(
            Method::PUT,
            path,
            Some(TENANT_TOKEN),
            Some(document.clone()),
        )
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    assert_eq!(first.body["state"], "active");
    let same = cell
        .call(Method::PUT, path, Some(TENANT_TOKEN), Some(document))
        .await;
    assert_eq!(same.status, StatusCode::OK, "{}", same.body);
    let other = cell
        .call(
            Method::PUT,
            path,
            Some(TENANT_TOKEN),
            Some(json!({"allow": {"mode": "unrestricted"}, "deny": []})),
        )
        .await;
    assert_eq!(other.status, StatusCode::CONFLICT, "{}", other.body);
    let read = cell.call(Method::GET, path, Some(TENANT_TOKEN), None).await;
    assert_eq!(read.status, StatusCode::OK);
    let foreign = cell.call(Method::GET, path, Some(OTHER_TOKEN), None).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
    let listed = cell
        .call(
            Method::GET,
            "/v1/network-policies",
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    let retired = cell
        .call_with(
            Method::DELETE,
            path,
            Some(TENANT_TOKEN),
            None,
            &key("ret-1"),
        )
        .await;
    assert_eq!(retired.status, StatusCode::OK, "{}", retired.body);
    assert_eq!(retired.body["state"], "retired");
}

#[tokio::test]
async fn the_e2b_facade_is_mounted_under_its_prefix() {
    let cell = Cell::new().await;
    cell.create().await;
    let listed = cell
        .call_with(
            Method::GET,
            "/e2b/v2/sandboxes",
            None,
            None,
            &[("x-api-key", E2B_KEY)],
        )
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
    assert_eq!(listed.body.as_array().unwrap().len(), 1);
    let refused = cell
        .call(Method::GET, "/e2b/v2/sandboxes", None, None)
        .await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    let wrong = cell
        .call_with(
            Method::GET,
            "/e2b/v2/sandboxes",
            None,
            None,
            &[(
                "x-api-key",
                "e2b_ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            )],
        )
        .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
}

/// Where nobody serves the SDK's paths, its key opens nothing and they are no routes.
#[tokio::test]
async fn without_its_section_the_e2b_facade_has_no_path() {
    let cell = Cell::new().await;
    let dir = tempfile::tempdir().unwrap();
    let text = config_text(dir.path(), "")
        .replace(
            "[e2b]\npath_prefix = \"/e2b\"\nsdk_domain = \"sdk.example.test\"\n",
            "",
        )
        .replace("e2b_key_file = \"/s/acme-e2b\"\n", "");
    let config = ServerConfig::parse(&text).unwrap();
    let router = Cell::boot(config, &cell.transport, &cell.secrets, &cell.placer)
        .await
        .unwrap()
        .router();
    let key = [("x-api-key", E2B_KEY)];
    for path in ["/e2b/v2/sandboxes", "/e2b/sandboxes/nope"] {
        let reply = call_at(&router, Method::GET, path, None, None, &key).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
    }
    let native = call_at(&router, Method::GET, "/v1/sandboxes", None, None, &key).await;
    assert_eq!(native.status, StatusCode::UNAUTHORIZED, "{}", native.body);
}

#[tokio::test]
async fn a_node_asks_which_names_have_a_present_copy_on_its_origin() {
    use agentrun_cp_store::backend::{Access, Row, Value};
    use agentrun_cp_store::logic::copies;
    use agentrun_cp_store::schema::Table;
    use agentrun_identity::{CopyId, ObjectDigest, Uuid};

    let (router, store) = store_router_and_store();
    let cell = Cell::with(router, "").await;
    let a = &cell.nodes[0];
    let name = |seed: u8| ObjectDigest::from_bytes([seed; 32]).to_string();
    let copy = |seed: u8| {
        let mut bytes = [seed; 16];
        bytes[6] = 0x70;
        bytes[8] = 0x80;
        CopyId::from_uuid(Uuid::from_bytes(bytes))
    };
    let (absent, condemned, present) = (name(1), name(2), name(3));
    let held = copy(4);
    let rows = [
        (&present, held, "present"),
        (&condemned, copy(5), "condemned"),
    ]
    .map(|(name, copy, state)| {
        let row = vec![
            Value::text("o1"),
            Value::text(copies::copy_key(name, &copy)),
            Value::text(name),
            Value::Null,
            Value::text(state),
            Value::Null,
            Value::Int(1),
        ];
        Row::new(Table::ArtifactCopies, row).unwrap()
    });
    store
        .call_blocking(Access::Write, &|tx| {
            tx.insert_all(Table::ArtifactCopies, &rows)
        })
        .unwrap();
    let path = "/internal/v1/origins/o1/copies:present";
    let body = json!({"names": [absent, condemned, present]});
    let answer = cell
        .call(
            Method::POST,
            path,
            Some(&a.identity_token),
            Some(body.clone()),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(
        answer.body,
        json!({"copies": [
            {"name": absent, "copy": null},
            {"name": condemned, "copy": null},
            {"name": present, "copy": held.to_string()},
        ]}),
        "absent and condemned answer none; a present copy answers its key suffix"
    );

    let anonymous = cell
        .call(Method::POST, path, None, Some(body.clone()))
        .await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    let tenant = cell
        .call(Method::POST, path, Some(TENANT_TOKEN), Some(body.clone()))
        .await;
    assert_eq!(tenant.status, StatusCode::FORBIDDEN);

    let too_many: Vec<String> = (0..4_097u32)
        .map(|i| {
            let mut bytes = [0u8; 32];
            bytes[..4].copy_from_slice(&i.to_be_bytes());
            ObjectDigest::from_bytes(bytes).to_string()
        })
        .collect();
    for (path, body) in [
        (path, json!({"names": []})),
        (path, json!({"names": too_many})),
        (path, json!({"names": ["sha256:not-hex"]})),
        (path, json!({"names": ["blobs/x"]})),
        (path, json!({"names": [absent, absent]})),
        (
            "/internal/v1/origins/Not_An_Origin/copies:present",
            body.clone(),
        ),
    ] {
        let refused = cell
            .call(Method::POST, path, Some(&a.identity_token), Some(body))
            .await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
        assert_eq!(refused.body["code"], "invalid_request");
    }
}

#[tokio::test]
async fn a_template_publication_is_refused_before_anything_is_staged() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let publish = |body: serde_json::Value, k: &'static str| {
        let cell = &cell;
        async move {
            cell.call_with(
                Method::POST,
                &format!("/v1/sandboxes/{id}:template"),
                Some(TENANT_TOKEN),
                Some(body),
                &key(k),
            )
            .await
        }
    };
    // A sandbox of a node's own template booted no registered version.
    let bare = publish(json!({"name": "python", "origin": "o"}), "p-1").await;
    assert_eq!(
        bare.body["code"], "unsupported_combination",
        "{}",
        bare.body
    );
    let memory = publish(
        json!({"name": "python", "origin": "o", "memory": "source"}),
        "p-2",
    )
    .await;
    assert_eq!(
        memory.body["code"], "unsupported_combination",
        "{}",
        memory.body
    );
    let audience = publish(
        json!({"name": "python", "origin": "o", "published": true, "grants": ["t0b1c2d3"]}),
        "p-3",
    )
    .await;
    assert_eq!(
        audience.body["code"], "invalid_request",
        "{}",
        audience.body
    );
    let name = publish(json!({"name": "-bad", "origin": "o"}), "p-4").await;
    assert_eq!(name.body["code"], "invalid_request", "{}", name.body);
}

#[tokio::test]
async fn a_live_policy_update_reaches_the_owner_under_the_run_s_own_network() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let path = format!("/v1/sandboxes/{id}/network-policy");
    let update = json!({
        "expected_revision": 1,
        "policy": {
            "restrictions": [],
            "inline": {"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["198.51.100.0/24"], "ports": [{"first": 443, "last": 443}]}]}, "deny": []},
        },
    });
    let missing = cell
        .call_with(
            Method::PUT,
            &path,
            Some(TENANT_TOKEN),
            Some(update.clone()),
            NO_KEY,
        )
        .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    let applied = cell
        .call_with(
            Method::PUT,
            &path,
            Some(TENANT_TOKEN),
            Some(update.clone()),
            &key("np-1"),
        )
        .await;
    assert_eq!(applied.status, StatusCode::OK, "{}", applied.body);
    assert_eq!(applied.body["phase"], "applied");
    assert_eq!(applied.body["recorded_revision"], 2);
    let sent: Vec<_> = cell
        .nodes
        .iter()
        .flat_map(|node| node.policy_updates.lock().clone())
        .collect();
    assert_eq!(sent.len(), 1);
    let sent = &sent[0];
    assert_eq!(sent.expected_revision, 1);
    // The selection is resolved as a create's: the inline content and its digest.
    assert!(sent.network.inline.is_some());
    assert!(sent.network.policy.inline_digest.is_some());
    let again = cell
        .call_with(
            Method::PUT,
            &path,
            Some(TENANT_TOKEN),
            Some(update),
            &key("np-1"),
        )
        .await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
}

#[tokio::test]
async fn a_startup_build_is_the_owner_s_and_names_a_version_it_may_read() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    let build = |path: String, body: serde_json::Value, k: &'static str| {
        let cell = &cell;
        async move {
            cell.call_with(Method::POST, &path, Some(TENANT_TOKEN), Some(body), &key(k))
                .await
        }
    };
    let missing = cell
        .call_with(
            Method::POST,
            &format!("/v1/templates/{owner}/python/startup"),
            Some(TENANT_TOKEN),
            Some(json!({})),
            NO_KEY,
        )
        .await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST, "{}", missing.body);
    // Another tenant's template is not the caller's to build; an unknown one is not found.
    let foreign = build(
        "/v1/templates/t0b1c2d3/python/startup".to_owned(),
        json!({}),
        "s-1",
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
    let unknown = build(
        format!("/v1/templates/{owner}/python/startup"),
        json!({"version": 2, "vcpus": 1}),
        "s-2",
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{}", unknown.body);
    let wrong = build(
        format!("/v1/templates/{owner}/python/startup"),
        json!({"vcpus": 0}),
        "s-3",
    )
    .await;
    assert_eq!(wrong.status, StatusCode::BAD_REQUEST, "{}", wrong.body);
}

#[tokio::test]
async fn a_toolkit_build_keeps_no_key_and_its_toolkit_mounts_and_exports() {
    let cell = Cell::new().await;
    let source = |secret: &str| {
        json!({
            "source": {
                "url": "s3://kits/kit.tar",
                "endpoint": "https://Tools.Example.com",
                "access_key_id": "AKID",
                "secret_access_key": secret
            },
            "format": "tar",
            "description": "linters"
        })
    };
    let build = |body: serde_json::Value, k: &'static str| {
        let cell = &cell;
        async move {
            cell.call_with(
                Method::POST,
                "/v1/toolkits",
                Some(TENANT_TOKEN),
                Some(body),
                &key(k),
            )
            .await
        }
    };
    // No host is allowed yet.
    let refused = build(source("s3cr3t"), "tk-0").await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    store_admin(
        &cell.store,
        Method::PUT,
        "/internal/v1/toolkits/hosts",
        json!({"hosts": ["tools.example.com"]}),
    )
    .await;
    // The allow list names the servers a build reads from; a bucket is none, and nothing is read
    // without TLS.
    for (n, (url, endpoint, format)) in [
        ("http://tools.example.com/kit.tar", None, "tar"),
        ("https://tools.example.com/kits/", None, "directory"),
        ("s3://tools.example.com/kit.tar", None, "tar"),
        (
            "s3://tools.example.com/kit.tar",
            Some("https://s3.example.com"),
            "tar",
        ),
        (
            "https://tools.example.com/kit.tar",
            Some("https://tools.example.com"),
            "tar",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut body = source("s3cr3t");
        body["source"]["url"] = json!(url);
        body["source"]["endpoint"] = json!(endpoint);
        body["format"] = json!(format);
        if endpoint.is_none() {
            body["source"].as_object_mut().unwrap().remove("endpoint");
        }
        let refused = build(body, ["tk-r0", "tk-r1", "tk-r2", "tk-r3", "tk-r4"][n]).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    }
    // Half a key is no key, and is refused before any node hears of it.
    let mut half = source("s3cr3t");
    half["source"]
        .as_object_mut()
        .unwrap()
        .remove("secret_access_key");
    let refused = build(half, "tk-half").await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    let said = refused.body.to_string();
    assert!(!said.contains("AKID"), "{said}");
    let accepted = build(source("s3cr3t"), "tk-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    assert_eq!(accepted.body["toolkit"]["state"], "building");
    let toolkit = accepted.body["toolkit"]["toolkit_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let operation = accepted.body["operation"]["operation_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        accepted.header("location"),
        Some(format!("/v1/operations/{operation}").as_str())
    );
    let sent: Vec<_> = cell
        .nodes
        .iter()
        .flat_map(|node| node.toolkit_builds.lock().clone())
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].toolkit, toolkit);
    assert_eq!(sent[0].source.secret_access_key.as_deref(), Some("s3cr3t"));
    assert_eq!(sent[0].source.url, "s3://kits/kit.tar");
    assert_eq!(sent[0].allowed_hosts, ["tools.example.com"]);
    // The operation keeps the build with no key, and, with no seal key, no source.
    let stored = store_admin(
        &cell.store,
        Method::GET,
        &format!("/internal/v1/operations/{operation}"),
        serde_json::Value::Null,
    )
    .await;
    let text = stored.to_string();
    for secret in ["AKID", "s3cr3t"] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    let kept = &stored["coordinator_plan"]["toolkit_build"];
    assert_eq!(kept["request"]["source"]["url"], "s3://kits/kit.tar");
    assert!(kept.get("sealed_source").is_none(), "{kept}");
    // The key is not part of the request's identity: another key replays the build, sent again
    // as the operation records it.
    let again = build(source("another"), "tk-1").await;
    assert_eq!(again.status, StatusCode::ACCEPTED, "{}", again.body);
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
    assert_eq!(again.body["toolkit"]["toolkit_id"], toolkit.as_str());
    let resent: Vec<_> = cell
        .nodes
        .iter()
        .flat_map(|node| node.toolkit_builds.lock().clone())
        .collect();
    assert_eq!(resent.len(), 2);
    assert_eq!(
        resent[1].source.secret_access_key.as_deref(),
        Some("another")
    );
    assert_eq!(resent[1].deadline_ms, resent[0].deadline_ms);

    // The query of a download may be what signs it: the node is given it, no record keeps it.
    let presigned = json!({"source": {"url": "https://Tools.Example.com/kit.tar?sig=abc"},
        "format": "tar"});
    let presigned = build(presigned, "tk-2").await;
    assert_eq!(presigned.status, StatusCode::ACCEPTED, "{}", presigned.body);
    let given = cell
        .nodes
        .iter()
        .flat_map(|node| node.toolkit_builds.lock().clone())
        .filter(|build| build.source.url == "https://Tools.Example.com/kit.tar?sig=abc")
        .count();
    assert_eq!(given, 1);
    let path = format!(
        "/internal/v1/operations/{}",
        presigned.body["operation"]["operation_id"]
            .as_str()
            .unwrap()
    );
    let stored = store_admin(&cell.store, Method::GET, &path, serde_json::Value::Null).await;
    assert!(!stored.to_string().contains("sig=abc"), "{stored}");

    // A create mounting a toolkit still building is a retryable conflict.
    let create = |body: serde_json::Value| {
        let cell = &cell;
        async move {
            cell.call(
                Method::POST,
                "/v1/sandboxes",
                Some(TENANT_TOKEN),
                Some(body),
            )
            .await
        }
    };
    let mounted = json!({
        "source": {"kind": "boot", "template": "base"},
        "toolkits": [{"toolkit": toolkit, "path": "/opt/linters"}],
        "exports": "/opt/exports"
    });
    let building = create(mounted.clone()).await;
    assert_eq!(building.status, StatusCode::CONFLICT, "{}", building.body);
    assert_eq!(building.body["retryable"], true);
    store_admin(
        &cell.store,
        Method::POST,
        &format!("/internal/v1/operations/{operation}/lease"),
        json!({"holder": "w1", "ttl_secs": 60}),
    )
    .await;
    store_admin(
        &cell.store,
        Method::POST,
        &format!("/internal/v1/toolkits/{toolkit}:ready"),
        json!({
            "operation_id": operation,
            "holder": "w1",
            "lease_fence": 1,
            "digest": format!("sha256:{}", "b".repeat(64)),
            "size_bytes": 4096,
            "origin_id": "o1",
            "origin": format!("objects/sha256:{}.0190f000aaaa7bbb8ccc000000000007", "b".repeat(64))
        }),
    )
    .await;
    let nested = json!({
        "source": {"kind": "boot", "template": "base"},
        "toolkits": [{"toolkit": toolkit, "path": "/opt/exports/linters"}],
        "exports": "/opt/exports"
    });
    let refused = create(nested).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    let twice = json!({
        "source": {"kind": "boot", "template": "base"},
        "toolkits": [{"toolkit": toolkit, "path": "/opt/a"}, {"toolkit": toolkit, "path": "/opt/b"}]
    });
    assert_eq!(create(twice).await.status, StatusCode::BAD_REQUEST);
    let created = create(mounted).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let request = cell.placer.requests.lock().last().unwrap().clone();
    let workload: serde_json::Value = serde_json::from_slice(&request.workload).unwrap();
    let start = &workload["start"];
    assert_eq!(start["export_path"], "/opt/exports");
    assert_eq!(start["toolkit_mounts"][0]["toolkit"], toolkit.as_str());
    assert_eq!(start["toolkit_mounts"][0]["index"], 0);
    assert_eq!(start["toolkit_mounts"][0]["mode"], "ro");
    assert_eq!(start["toolkit_mounts"][0]["size_bytes"], 4096);

    // An export reaches the owner with the toolkit's image.
    let id = created.body["sandbox_id"].as_str().unwrap().to_owned();
    let exported = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}/exports"),
            Some(TENANT_TOKEN),
            Some(json!({"toolkit": toolkit, "as": "linters"})),
            &key("ex-1"),
        )
        .await;
    assert_eq!(exported.status, StatusCode::OK, "{}", exported.body);
    assert_eq!(exported.body["exports"][0]["name"], "linters");
    let sent: Vec<_> = cell
        .nodes
        .iter()
        .flat_map(|node| node.exports.lock().clone())
        .collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].size_bytes, 4096);
    let foreign = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}/exports"),
            Some(TENANT_TOKEN),
            Some(json!({"toolkit": "art1-t0b1c2d3-0190000000008000800000000000000a", "as": "x"})),
            &key("ex-2"),
        )
        .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
}

fn sealed_source_request(secret: &str) -> serde_json::Value {
    json!({
        "source": {
            "url": "s3://kits/kit.tar",
            "endpoint": "https://tools.example.com",
            "access_key_id": "AKIDSEALED",
            "secret_access_key": secret,
            "session_token": "session-sealed"
        },
        "format": "tar"
    })
}

async fn allow_toolkit_hosts(cell: &Cell, hosts: serde_json::Value) {
    let path = "/internal/v1/toolkits/hosts";
    store_admin(&cell.store, Method::PUT, path, json!({ "hosts": hosts })).await;
}

async fn refuse_toolkit_builds(cell: &Cell, refusal: Option<(StatusCode, &'static str, bool)>) {
    allow_toolkit_hosts(cell, json!(["tools.example.com"])).await;
    for node in &cell.nodes {
        *node.toolkit_build_refusal.lock() = refusal;
    }
}

#[tokio::test]
async fn a_toolkit_build_whose_send_fails_is_the_worker_s_with_its_source_sealed() {
    let cell = Cell::with(store_router(), TOOLKIT_SEAL).await;
    refuse_toolkit_builds(
        &cell,
        Some((
            StatusCode::SERVICE_UNAVAILABLE,
            "capacity_unavailable",
            true,
        )),
    )
    .await;
    let accepted = cell
        .call_with(
            Method::POST,
            "/v1/toolkits",
            Some(TENANT_TOKEN),
            Some(sealed_source_request("s3cr3t-sealed")),
            &key("tk-sealed"),
        )
        .await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    assert_eq!(accepted.body["toolkit"]["state"], "building");
    let operation = accepted.body["operation"]["operation_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let stored = store_admin(
        &cell.store,
        Method::GET,
        &format!("/internal/v1/operations/{operation}"),
        serde_json::Value::Null,
    )
    .await;
    // The record holds no key in the clear.
    let text = stored.to_string();
    for secret in ["AKIDSEALED", "s3cr3t-sealed", "session-sealed"] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    let plan: agentrun_internal_api::models::ToolkitBuildPlan =
        serde_json::from_value(stored["coordinator_plan"]["toolkit_build"].clone()).unwrap();
    assert_eq!(plan.request.source.url, "s3://kits/kit.tar");
    assert_eq!(plan.request.source.secret_access_key, None);
    let accepted_at = stored["coordinator_plan"]["accepted_at"].as_u64().unwrap();
    assert_eq!(plan.request.deadline_ms, accepted_at + 300_000);
    // The holder of the cell's seal key opens the whole source.
    let sealed = plan.sealed_source.clone().unwrap();
    let keys = agentrun_internal_api::seal::SealKeys::parse(SEAL_KEY).unwrap();
    let source = keys.open(&plan.request, &sealed).unwrap();
    assert_eq!(source.url, "s3://kits/kit.tar");
    assert_eq!(source.access_key_id.as_deref(), Some("AKIDSEALED"));
    assert_eq!(source.secret_access_key.as_deref(), Some("s3cr3t-sealed"));
    assert_eq!(source.session_token.as_deref(), Some("session-sealed"));

    // A refusal no resend gets past is answered to the caller.
    refuse_toolkit_builds(
        &cell,
        Some((StatusCode::BAD_REQUEST, "invalid_request", false)),
    )
    .await;
    let refused = cell
        .call_with(
            Method::POST,
            "/v1/toolkits",
            Some(TENANT_TOKEN),
            Some(sealed_source_request("s3cr3t-other")),
            &key("tk-refused"),
        )
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
}

#[tokio::test]
async fn without_a_seal_key_a_failed_toolkit_send_is_answered_to_the_caller() {
    let cell = Cell::new().await;
    refuse_toolkit_builds(
        &cell,
        Some((
            StatusCode::SERVICE_UNAVAILABLE,
            "capacity_unavailable",
            true,
        )),
    )
    .await;
    let failed = cell
        .call_with(
            Method::POST,
            "/v1/toolkits",
            Some(TENANT_TOKEN),
            Some(sealed_source_request("s3cr3t-unsealed")),
            &key("tk-unsealed"),
        )
        .await;
    assert_eq!(
        failed.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        failed.body
    );
    // The caller's retry under the same key sends it again.
    refuse_toolkit_builds(&cell, None).await;
    let retried = cell
        .call_with(
            Method::POST,
            "/v1/toolkits",
            Some(TENANT_TOKEN),
            Some(sealed_source_request("s3cr3t-unsealed")),
            &key("tk-unsealed"),
        )
        .await;
    assert_eq!(retried.status, StatusCode::ACCEPTED, "{}", retried.body);
    let sent: Vec<_> = cell
        .nodes
        .iter()
        .flat_map(|node| node.toolkit_builds.lock().clone())
        .collect();
    assert_eq!(sent.len(), 1);
}
