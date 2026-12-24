//! A tenant's warm profiles, from the request that sets one to the stock that is built, taken for
//! no sandbox of the tenant's, and ended.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_cp_api::placement::Placer as _;
use agentrun_cp_placement::engine::{Born, CreateKind, Placed};
use agentrun_identity::{OperationId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_scheduling::AdmissionGeneration;
use http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

const WARM_TOKEN: &str = "warm-token-0123456789";

/// A cell whose tenant globex is of these terms, with the warm controller's credential.
async fn cell_of(terms: &str) -> Cell {
    let more = format!("{terms}\n[warm_controller]\ntoken_file = \"/s/warm\"\n");
    Cell::with_secrets(store_router(), &more, |secrets| {
        secrets.put("/s/warm", WARM_TOKEN);
    })
    .await
}

/// One where globex may run `quota` sandboxes, and a template of each tenant.
async fn cell(quota: u64) -> Cell {
    let cell = cell_of(&format!(
        "quota_mode = \"approx\"\nquota_limit = {quota}\n
[redis]\nurl = \"redis://127.0.0.1:1\"\nkey_prefix = \"cp\"\n"
    ))
    .await;
    let globex = cell.server.tenants()["globex"];
    register_template(&cell.store, globex, "server", 1).await;
    register_template(&cell.store, cell.tenant(), "private", 2).await;
    cell
}

fn boot(template: &str) -> Value {
    json!({"kind": "boot", "template": template})
}

/// Sets the profile `id` of tenant globex.
async fn set(cell: &Cell, id: &str, source: Value, count: u64) -> Reply {
    let path = format!("/v1/warm-profiles/{id}");
    let body = json!({"source": source, "count": count});
    let named = format!("set-{id}-{count}-{}", body["source"]["template"]);
    let named: &'static str = named.leak();
    cell.call_with(
        Method::PUT,
        &path,
        Some(OTHER_TOKEN),
        Some(body),
        &key(named),
    )
    .await
}

async fn get(cell: &Cell, path: &str) -> Reply {
    cell.call(Method::GET, path, Some(OTHER_TOKEN), None).await
}

async fn delete(cell: &Cell, id: &str, named: &'static str) -> Reply {
    let path = format!("/v1/warm-profiles/{id}");
    cell.call_with(Method::DELETE, &path, Some(OTHER_TOKEN), None, &key(named))
        .await
}

/// A call of the warm controller for tenant globex.
async fn stock(cell: &Cell, verb: &str, mut body: Value) -> Reply {
    body["tenant_id"] = json!(cell.server.tenants()["globex"]);
    let path = format!("/internal/v1/warm-stock:{verb}");
    cell.call(Method::POST, &path, Some(WARM_TOKEN), Some(body))
        .await
}

/// The node at `at` builds the next stock: idle, under the key the build names.
fn builds(cell: &Cell, at: usize) {
    let node = Arc::clone(&cell.nodes[at]);
    cell.placer.push(Script::Answer(Box::new(move |request| {
        let workload: Value = serde_json::from_slice(&request.workload).unwrap();
        let sandbox = node.attempt(request.tenant, request.operation);
        let mut record = node.record(&sandbox);
        record.state = internal::NodeSandboxLifecycle::Warm;
        record.warm_key = Some(
            workload["start"]["warm"]["key"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
        node.hold(record.clone());
        Ok(Placed {
            operation: request.operation,
            node: node.key(),
            sandbox,
            record: serde_json::to_vec(&record).unwrap(),
            generation: AdmissionGeneration::FIRST,
            born: Born::Attempt,
        })
    })));
}

fn operation(n: u128) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes(u128::to_be_bytes(n)))
}

#[tokio::test]
async fn a_profile_is_read_where_it_was_written_and_gone_where_it_was_deleted() {
    let cell = cell(10).await;
    let globex = cell.server.tenants()["globex"];
    let server = format!("{globex}/server");
    let stored = set(&cell, "web", boot(&server), 2).await;
    assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
    let read = get(&cell, "/v1/warm-profiles/web").await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(
        (&read.body["count"], &read.body["ready"]),
        (&json!(2), &json!(0))
    );

    // A template the tenant may not read is none to it, and a node's own is not known to the cell.
    for (template, status) in [
        (format!("{}/private", cell.tenant()), StatusCode::NOT_FOUND),
        (format!("{globex}/nowhere"), StatusCode::NOT_FOUND),
        ("base".to_owned(), StatusCode::BAD_REQUEST),
    ] {
        let refused = set(&cell, "other", boot(&template), 1).await;
        assert_eq!(refused.status, status, "{template}: {}", refused.body);
        let named = !template.contains('/');
        let message = refused.body["message"].as_str().unwrap();
        assert_eq!(message.contains("registered"), named, "{message}");
    }
    // Two profiles of one source would each take the other's stock for its own.
    let twice = set(&cell, "other", boot(&server), 1).await;
    assert_eq!(twice.status, StatusCode::CONFLICT, "{}", twice.body);
    assert!(
        twice.body["message"].as_str().unwrap().contains("web"),
        "{}",
        twice.body
    );
    // The same version under its number is another source: the name moves on, the number does not.
    let pinned = set(&cell, "pinned", boot(&format!("{server}@1")), 1).await;
    assert_eq!(pinned.status, StatusCode::OK, "{}", pinned.body);
    let list = get(&cell, "/v1/warm-profiles").await;
    assert_eq!(list.body["profiles"].as_array().unwrap().len(), 2);

    let deleted = delete(&cell, "web", "del-1").await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    assert_eq!(
        get(&cell, "/v1/warm-profiles/web").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        delete(&cell, "web", "del-2").await.status,
        StatusCode::NOT_FOUND
    );
    let list = get(&cell, "/v1/warm-profiles").await;
    assert_eq!(list.body["profiles"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_profiles_of_a_tenant_keep_no_more_than_it_may_run() {
    let cell = cell(5).await;
    let globex = cell.server.tenants()["globex"];
    let (server, pinned) = (format!("{globex}/server"), format!("{globex}/server@1"));
    assert_eq!(
        set(&cell, "web", boot(&server), 3).await.status,
        StatusCode::OK
    );
    let over = set(&cell, "api", boot(&pinned), 3).await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS, "{}", over.body);
    assert_eq!(over.body["code"], "quota_exceeded");
    let message = over.body["message"].as_str().unwrap();
    assert!(message.contains('6') && message.contains('5'), "{message}");
    assert_eq!(
        set(&cell, "api", boot(&pinned), 2).await.status,
        StatusCode::OK
    );
    // A profile set again counts once.
    assert_eq!(
        set(&cell, "web", boot(&server), 3).await.status,
        StatusCode::OK
    );

    // A tenant with no quota is held to what it may run at once.
    let acme = cell.tenant();
    let most = u64::from(cell.placer.terms(acme).max_running_sandboxes);
    let ask = async |count: u64, named: &'static str| {
        let body = json!({"source": boot(&format!("{acme}/private")), "count": count});
        cell.call_with(
            Method::PUT,
            "/v1/warm-profiles/all",
            Some(TENANT_TOKEN),
            Some(body),
            &key(named),
        )
        .await
        .status
    };
    assert_eq!(ask(most + 1, "a-1").await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(ask(most, "a-2").await, StatusCode::OK);
}

#[tokio::test]
async fn stock_is_charged_and_built_once_and_is_no_sandbox_of_its_tenant() {
    let cell = cell(2).await;
    let globex = cell.server.tenants()["globex"];
    let source = boot(&format!("{globex}/server"));
    let build = |key: &str, n: u128| json!({"operation_id": operation(n).to_string(), "source": source, "key": key});

    // No profile names the source: nothing is resolved, and nothing is built.
    let none = stock(&cell, "resolve", json!({"source": source})).await;
    assert_eq!(none.status, StatusCode::CONFLICT, "{}", none.body);
    let none = stock(&cell, "create", build("a-key", 1)).await;
    assert_eq!(none.status, StatusCode::CONFLICT, "{}", none.body);
    assert_eq!(
        set(&cell, "web", source.clone(), 2).await.status,
        StatusCode::OK
    );
    let resolved = stock(&cell, "resolve", json!({"source": source})).await;
    assert_eq!(resolved.status, StatusCode::OK, "{}", resolved.body);
    assert_eq!(resolved.body["state"], "ready");
    let named = resolved.body["key"].as_str().unwrap().to_owned();
    // The key of a source that moved on is no longer the profile's.
    let moved = stock(&cell, "create", build("another-key", 2)).await;
    assert_eq!(moved.status, StatusCode::CONFLICT, "{}", moved.body);
    assert!(cell.placer.requests.lock().is_empty());

    builds(&cell, 0);
    let built = stock(&cell, "create", build(&named, 3)).await;
    assert_eq!(built.status, StatusCode::CREATED, "{}", built.body);
    let sandbox = built.body["sandbox_id"].as_str().unwrap().to_owned();
    {
        let requests = cell.placer.requests.lock();
        let workload: Value = serde_json::from_slice(&requests[0].workload).unwrap();
        assert_eq!(workload["start"]["warm"]["key"], named);
        // Its profile names no network, so the node keeps the network shut until the take.
        assert_ne!(workload["start"]["warm"]["network_open"], true);
    }
    // The same build asked again, its answer lost, is the same sandbox.
    let again = stock(&cell, "create", build(&named, 3)).await;
    assert_eq!(again.body["sandbox_id"], sandbox.as_str(), "{}", again.body);
    assert_eq!(cell.placer.requests.lock().len(), 1);

    // The tenant finds nothing under the ID, and no verb of it ends the stock.
    let path = format!("/v1/sandboxes/{sandbox}");
    assert_eq!(get(&cell, &path).await.status, StatusCode::NOT_FOUND);
    let list = get(&cell, "/v1/sandboxes").await;
    assert_eq!(list.body["sandboxes"], json!([]), "{}", list.body);
    for (verb, method) in [("", Method::DELETE), (":pause", Method::POST)] {
        let named: &'static str = format!("verb{verb}").leak();
        let reply = cell
            .call_with(
                method,
                &format!("{path}{verb}"),
                Some(OTHER_TOKEN),
                Some(json!({})),
                &key(named),
            )
            .await;
        assert_eq!(
            reply.status,
            StatusCode::NOT_FOUND,
            "{verb}: {}",
            reply.body
        );
    }
    let owner = format!("/internal/v1/data-plane/sandboxes/{sandbox}/owner");
    let routed = cell.call(Method::GET, &owner, Some(DP_TOKEN), None).await;
    assert!(!routed.status.is_success(), "{}", routed.body);
    assert!(cell.nodes[0].records.lock().contains_key(&sandbox));

    // One sandbox of the two is taken, so one more is built and a third is not.
    builds(&cell, 1);
    let second = stock(&cell, "create", build(&named, 4)).await;
    assert_eq!(second.status, StatusCode::CREATED, "{}", second.body);
    let third = stock(&cell, "create", build(&named, 5)).await;
    assert_eq!(
        third.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        third.body
    );
    assert_eq!(third.body["code"], "quota_exceeded");
    assert_eq!(cell.placer.requests.lock().len(), 2);
}

/// Idle stock has no deadline: what a tenant had when it was revoked is still the controller's to
/// end, and nothing more is built.
#[tokio::test]
async fn the_stock_of_a_revoked_tenant_is_listed_and_ended_and_none_is_built() {
    let cell = cell_of("revoked = true").await;
    let globex = cell.server.tenants()["globex"];
    let source = boot(&format!("{globex}/server"));
    let build =
        json!({"operation_id": operation(1).to_string(), "source": source.clone(), "key": "k"});
    for (verb, body) in [("resolve", json!({"source": source})), ("create", build)] {
        let refused = stock(&cell, verb, body).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    }
    let list = stock(&cell, "list", json!({"key": "k"})).await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    let idle = cell.nodes[0].attempt(globex, operation(9)).to_string();
    let killed = stock(&cell, "kill", json!({"sandbox_ids": [idle]})).await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
}

/// What a create asks of the placement step says which stock may serve it while it waits, with the
/// take that gets it; what builds stock is never served by any.
#[tokio::test]
async fn a_create_names_the_stock_that_may_serve_it_and_a_build_names_what_it_adds_to() {
    let cell = cell(10).await;
    let globex = cell.server.tenants()["globex"];
    let source = boot(&format!("{globex}/server"));
    let create = async || {
        let body = json!({"source": source});
        let reply = cell
            .call(Method::POST, "/v1/sandboxes", Some(OTHER_TOKEN), Some(body))
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        cell.placer.requests.lock().last().unwrap().clone()
    };
    // No profile keeps stock of the source yet.
    let kind = create().await.kind;
    assert!(
        matches!(kind, CreateKind::Create { stock: None }),
        "{kind:?}"
    );

    let set = set(&cell, "web", source.clone(), 1).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.body);
    let resolved = stock(&cell, "resolve", json!({"source": source})).await;
    let named = resolved.body["key"].as_str().unwrap().to_owned();
    let asked = create().await;
    let CreateKind::Create { stock: Some(may) } = &asked.kind else {
        panic!("no stock may serve it: {:?}", asked.kind);
    };
    assert_eq!(may.key.as_str(), named);
    let take: internal::NodeTakeRequest = serde_json::from_slice(&may.take).unwrap();
    // One operation, whether the sandbox is started or taken: the tenant has one of it.
    assert_eq!(
        (take.key.as_str(), take.operation_id, take.tenant_id),
        (
            named.as_str(),
            asked.operation.uuid(),
            asked.tenant.to_string()
        )
    );

    builds(&cell, 0);
    let build = json!({"operation_id": operation(1).to_string(), "source": source, "key": named});
    let built = stock(&cell, "create", build).await;
    assert_eq!(built.status, StatusCode::CREATED, "{}", built.body);
    let kind = cell.placer.requests.lock().last().unwrap().kind.clone();
    assert!(
        matches!(&kind, CreateKind::Build { key } if key.as_str() == named),
        "{kind:?}"
    );
}
