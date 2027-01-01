//! What the warm controller and the tenant are told of stock: why none is built, what the
//! profile says of it, and which requests about it reach no node.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_cp_placement::engine::{Placed, Reason};
use agentrun_identity::{OperationId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_scheduling::{
    AdmissionGeneration, FailureClass, NodeErrorCode, RejectionCode, Unplaced,
};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use support::life::Calls;
use support::*;

const WARM_TOKEN: &str = "warm-token-0123456789";

/// What an API server is configured with beside the rest: `quota` sandboxes for tenant globex, and
/// the warm controller's token.
fn settings(quota: u64) -> String {
    format!(
        "quota_mode = \"approx\"\nquota_limit = {quota}\n
[redis]\nurl = \"redis://127.0.0.1:1\"\nkey_prefix = \"cp\"\n
[warm_controller]\ntoken_file = \"/s/warm\"\n"
    )
}

/// A cell where tenant globex may run `quota` sandboxes and has a template `server`.
async fn cell(quota: u64) -> Cell {
    let cell = Cell::with_secrets(store_router(), &settings(quota), |secrets| {
        secrets.put("/s/warm", WARM_TOKEN);
    })
    .await;
    let globex = cell.server.tenants()["globex"];
    register_template(&cell.store, globex, "server", 1).await;
    cell
}

fn source(cell: &Cell, kind: &str) -> Value {
    let globex = cell.server.tenants()["globex"];
    json!({"kind": kind, "template": format!("{globex}/server")})
}

/// Sets the profile `id` of tenant globex.
async fn set(cell: &Cell, id: &str, body: Value) -> Reply {
    let path = format!("/v1/warm-profiles/{id}");
    let named = Uuid::now_v7().to_string();
    let headers = [("idempotency-key", named.as_str())];
    cell.call_with(Method::PUT, &path, Some(OTHER_TOKEN), Some(body), &headers)
        .await
}

async fn get(cell: &Cell, path: &str) -> Reply {
    cell.call(Method::GET, path, Some(OTHER_TOKEN), None).await
}

/// A call of the warm controller for tenant globex.
async fn stock(cell: &Cell, verb: &str, mut body: Value) -> Reply {
    if body.get("tenant_id").is_none() {
        body["tenant_id"] = json!(cell.server.tenants()["globex"]);
    }
    let path = format!("/internal/v1/warm-stock:{verb}");
    cell.call(Method::POST, &path, Some(WARM_TOKEN), Some(body))
        .await
}

/// A cell with a boot profile of two, and the key its stock is built under.
async fn stocked(quota: u64) -> (Cell, Value, String) {
    let cell = cell(quota).await;
    let source = source(&cell, "boot");
    let set = set(&cell, "web", json!({"source": source, "count": quota})).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let resolved = stock(&cell, "resolve", json!({"source": source})).await;
    let key = resolved.body["key"].as_str().unwrap().to_owned();
    (cell, source, key)
}

async fn build(cell: &Cell, source: &Value, key: &str) -> Reply {
    let body = json!({"operation_id": Uuid::now_v7(), "source": source, "key": key});
    stock(cell, "create", body).await
}

#[tokio::test]
async fn a_build_no_node_took_gives_its_charge_back_and_a_full_tenant_s_places_nothing() {
    let (cell, source, key) = stocked(1).await;
    cell.placer.push(Script::Fail {
        attempts: vec![],
        why: Reason::Unplaced(Unplaced::NoCapacity),
    });
    let full = build(&cell, &source, &key).await;
    assert_eq!(full.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(full.body["code"], "capacity_unavailable", "{}", full.body);
    let built = build(&cell, &source, &key).await;
    assert_eq!(built.status, StatusCode::CREATED, "{}", built.body);
    let placed = cell.placer.requests.lock().len();
    let over = build(&cell, &source, &key).await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS, "{}", over.body);
    assert_eq!(over.body["code"], "quota_exceeded");
    assert_eq!(cell.placer.requests.lock().len(), placed);
}

/// The controller repeats a create that nobody answered, and any API server may take the repeat: it
/// asks for the same operation, so the node finds the sandbox of the first one.
#[tokio::test]
async fn a_build_repeated_at_another_api_server_is_the_same_sandbox() {
    let (cell, source, key) = stocked(9).await;
    let transport = support::life::Faulty::new(&cell);
    let other = cell.replica(&transport, &settings(9)).await;
    let tenant = cell.server.tenants()["globex"];
    let mut built = Vec::new();
    for operation in [Uuid::now_v7(), Uuid::now_v7()] {
        let body = json!({
            "tenant_id": tenant, "operation_id": operation, "source": source, "key": key
        });
        for router in [cell.router.clone(), other.router()] {
            let path = "/internal/v1/warm-stock:create";
            let body = Some(body.clone());
            let reply = call_at(&router, Method::POST, path, Some(WARM_TOKEN), body, &[]).await;
            assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
            built.push(reply.body["sandbox_id"].clone());
        }
    }
    assert_eq!((&built[0], &built[2]), (&built[1], &built[3]));
    assert_ne!(built[0], built[2]);
    let placed = cell.placer.requests.lock();
    let operations: Vec<_> = placed.iter().map(|r| r.operation).collect();
    assert_eq!(operations[0], operations[1]);
}

/// The controller writes what it reads here on the profile, and backs off by it: a guest that
/// does not start is the template's, and no fault of the control plane.
#[tokio::test]
async fn each_way_a_build_fails_has_its_own_code() {
    let (cell, source, key) = stocked(9).await;
    let failed = |class, code| Reason::Failed {
        class,
        code,
        told: String::new(),
    };
    let mut told = Vec::new();
    for (why, code, retryable) in [
        (
            failed(FailureClass::GuestFault, NodeErrorCode::GuestNotReady),
            "warm_not_ready",
            false,
        ),
        (
            Reason::Unplaced(Unplaced::SnapshotNotReady),
            "snapshot_not_ready",
            false,
        ),
        (
            Reason::Unplaced(Unplaced::NoCapacity),
            "capacity_unavailable",
            true,
        ),
        (
            Reason::Unplaced(Unplaced::HostFaults),
            "capacity_unavailable",
            true,
        ),
        (Reason::QuotaExceeded, "quota_exceeded", true),
        (
            Reason::Rejected {
                code: RejectionCode::InvalidRequest,
                detail: "/data/images/base".to_owned(),
                by_node: true,
            },
            "invalid_request",
            false,
        ),
    ] {
        let attempts = vec![];
        cell.placer.push(Script::Fail {
            attempts,
            why: why.clone(),
        });
        let reply = build(&cell, &source, &key).await;
        assert_eq!(reply.body["code"], code, "{why:?}: {}", reply.body);
        assert_eq!(reply.body["retryable"], retryable, "{why:?}");
        let message = reply.body["message"].as_str().unwrap().to_owned();
        assert!(!message.contains("/data/images"), "{message}");
        told.push(message);
    }
    assert_ne!(told[2], told[3], "no room, and nodes that failed");
}

/// A profile may come before its checkpoint: it is stored, and until one is ready its source
/// resolves to that reason, which the controller writes on it for its owner.
#[tokio::test]
async fn a_restore_profile_is_stored_before_its_checkpoint_and_says_what_it_waits_for() {
    let cell = cell(9).await;
    let globex = cell.server.tenants()["globex"];
    let restore = source(&cell, "restore");
    let profile = json!({"source": restore, "count": 2});
    let stored = set(&cell, "web", profile.clone()).await;
    assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
    let resolve = async || {
        stock(&cell, "resolve", json!({"source": restore}))
            .await
            .body
    };
    let waits = resolve().await;
    assert_eq!(waits["state"], "snapshot_not_ready", "{waits}");
    assert!(waits["key"].is_null());
    let message = waits["message"].as_str().unwrap().to_owned();
    assert!(message.contains("server@1"), "{message}");

    let path = format!("/internal/v1/tenants/{globex}/warm-profiles/web/failure");
    let failure = json!({"reason": "snapshot_not_ready", "message": message, "at": 7});
    let record = json!({ "failure": failure });
    store_admin(&cell.store, Method::PUT, &path, record).await;
    cell.server.refresh_policies().await.unwrap();
    let read = get(&cell, "/v1/warm-profiles/web").await;
    let said = &read.body["last_failure"];
    assert_eq!(said["reason"], "snapshot_not_ready", "{}", read.body);
    assert_eq!(said["message"], message.as_str());
    let counts = ["ready", "creating", "frozen_ready", "frozen_creating"];
    assert_eq!(counts.map(|name| read.body[name].as_u64()), [Some(0); 4]);

    let version = format!("art1-{globex}-0190f000aaaa7bbb8ccc111111111101");
    let small = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    prepare(&cell.store, globex, &version, small).await;
    let ready = resolve().await;
    assert_eq!(ready["state"], "ready", "{ready}");
    let restored = ready["key"].as_str().unwrap().to_owned();
    // A boot of the same template is other stock.
    let boot = source(&cell, "boot");
    let other = set(&cell, "boot", json!({"source": boot, "count": 1})).await;
    assert_eq!(other.status, StatusCode::OK, "{}", other.body);
    let booted = stock(&cell, "resolve", json!({"source": boot})).await.body;
    assert_eq!(booted["state"], "ready", "{booted}");
    assert_ne!(booted["key"], restored.as_str());
}

#[tokio::test]
async fn a_malformed_profile_is_refused_as_it_is_set_and_a_good_one_reads_back_as_it_was_set() {
    let cell = cell(50).await;
    let boot = |more: Value| {
        let mut source = source(&cell, "boot");
        for (name, value) in more.as_object().unwrap() {
            source[name] = value.clone();
        }
        json!({"source": source, "count": 1})
    };
    let network = |address: &str| {
        json!({"egress_mode": "native", "adapter_profile_version": 1,
            "inspection": "http_tls_sni", "policy": {"restrictions": []},
            "dns": {"servers": [{"address": address}]}})
    };
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    let long = "a".repeat(64);
    for id in ["Web", "-web", "a%2Fb", long.as_str()] {
        let refused = set(&cell, id, boot(json!({}))).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{id}: {}",
            refused.body
        );
    }
    let mut none = boot(json!({}));
    none["count"] = json!(0);
    let mut unreachable = boot(json!({}));
    unreachable["network"] = network("127.0.0.53");
    for body in [
        none,
        unreachable,
        boot(json!({"vcpus": 64})),
        boot(json!({"vcpus_resize": {"max_vcpus": 4}})),
        boot(json!({"mem_resize": {"mode": "grow", "max_mib": 4_096}})),
    ] {
        let refused = set(&cell, "web", body.clone()).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{body}");
    }
    let written = calls.take().into_iter().filter(|call| call.contains("PUT"));
    assert_eq!(written.collect::<Vec<_>>(), [""; 0]);
    let list = get(&cell, "/v1/warm-profiles").await;
    assert_eq!(list.body["profiles"], json!([]));

    let mut good = boot(json!({"vcpus": 4, "mem_mib": 4_096}));
    good["network"] = network("192.0.2.53");
    let id = "a".repeat(63);
    let stored = set(&cell, &id, good.clone()).await;
    assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
    let read = get(&cell, &format!("/v1/warm-profiles/{id}")).await;
    for field in ["source", "count", "network"] {
        assert_eq!(read.body[field], good[field], "{field}");
    }
}

/// The profile's own number and the tenant's bound are the caller's to change, so a repeat of the
/// same request changes nothing.
#[tokio::test]
async fn the_ninth_profile_is_refused_and_one_of_the_eight_is_still_set() {
    let cell = cell(50).await;
    let globex = cell.server.tenants()["globex"];
    let of = |n: u8, count: u64| {
        let source = json!({"kind": "boot", "template": format!("{globex}/t{n}")});
        json!({"source": source, "count": count})
    };
    for n in 2..11 {
        register_template(&cell.store, globex, &format!("t{n}"), n).await;
    }
    for n in 2..10 {
        let stored = set(&cell, &format!("p{n}"), of(n, 1)).await;
        assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
    }
    let ninth = set(&cell, "p10", of(10, 1)).await;
    assert_eq!(
        ninth.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        ninth.body
    );
    let again = set(&cell, "p2", of(2, 5)).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["count"], 5);
}

#[tokio::test]
async fn a_malformed_kill_of_stock_is_refused_whole_and_asks_no_node() {
    let cell = cell(1).await;
    let globex = cell.server.tenants()["globex"];
    let id = |n: u128| {
        let operation = OperationId::from_uuid(Uuid::from_bytes(u128::to_be_bytes(n)));
        cell.nodes[0].attempt(globex, operation).to_string()
    };
    let calls = Calls::default();
    for node in &cell.nodes {
        calls.watch(&cell, &node.origin, node.router(), |_| None);
    }
    let many: Vec<String> = (0..65).map(id).collect();
    for ids in [
        json!([]),
        json!([id(1), "sandbox-1"]),
        json!([id(1), id(1)]),
        json!(many),
    ] {
        let refused = stock(&cell, "kill", json!({"sandbox_ids": ids})).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    }
    assert_eq!(calls.take(), [""; 0]);
    // A tenant this replica holds no policy of may be one it has not heard of yet.
    let unknown = json!({"tenant_id": "t0b1c2d3", "key": "k"});
    let refused = stock(&cell, "list", unknown).await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(refused.body["retryable"], true, "{}", refused.body);
}

/// A tenant may learn the ID of its stock. No verb of it ends or reads the sandbox, and its node
/// is sent none that would.
#[tokio::test]
async fn an_idle_sandbox_of_stock_is_nobody_s_to_its_tenant() {
    let (cell, source, key) = stocked(2).await;
    let node = Arc::clone(&cell.nodes[0]);
    cell.placer.push(Script::Answer(Box::new(move |request| {
        let sandbox = node.attempt(request.tenant, request.operation);
        let mut record = node.record(&sandbox);
        record.state = internal::NodeSandboxLifecycle::Warm;
        record.warm_key = Some("k".to_owned());
        node.hold(record.clone());
        Ok(Placed {
            operation: request.operation,
            node: node.key(),
            sandbox,
            record: serde_json::to_vec(&record).unwrap(),
            generation: AdmissionGeneration::FIRST,
            born: agentrun_cp_placement::engine::Born::Attempt,
        })
    })));
    let built = build(&cell, &source, &key).await;
    let id = built.body["sandbox_id"].as_str().unwrap().to_owned();
    let path = format!("/v1/sandboxes/{id}");
    let verbs = [
        (Method::GET, String::new(), None),
        (Method::DELETE, String::new(), Some(json!({}))),
        (Method::POST, ":pause".to_owned(), Some(json!({}))),
        (Method::POST, ":resume".to_owned(), Some(json!({}))),
        (
            Method::PATCH,
            String::new(),
            Some(json!({"labels": {"a": "b"}})),
        ),
        (Method::GET, "/diagnostics".to_owned(), None),
    ];
    for (method, verb, body) in verbs {
        let named = Uuid::now_v7().to_string();
        let headers = [("idempotency-key", named.as_str())];
        let path = format!("{path}{verb}");
        let reply = cell
            .call_with(method.clone(), &path, Some(OTHER_TOKEN), body, &headers)
            .await;
        assert_eq!(
            reply.status,
            StatusCode::NOT_FOUND,
            "{method} {verb}: {}",
            reply.body
        );
    }
    // The delete asks whether a create of the ID is on its way, and learns that it is stock.
    let verbs = cell.nodes[0].verbs.lock().clone();
    let verbs: Vec<&str> = verbs.iter().map(|(verb, _)| verb.as_str()).collect();
    assert_eq!(verbs, ["cancel-create"]);
    assert!(cell.nodes[0].records.lock().contains_key(&id));
}
