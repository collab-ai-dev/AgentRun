//! The approximate quota at the edge: what is charged, what comes back when a sandbox ends, and
//! what two replicas make of one counter. The admin worker, whose reconcile corrects the counters,
//! does not run here.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_placement::engine::Reason;
use agentrun_identity::SandboxId;
use agentrun_scheduling::Unplaced;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use support::*;

/// Terms of globex with an approximate quota of `limit` sandboxes; acme has none.
fn limited(limit: u64, more: &str) -> String {
    format!(
        "quota_mode = \"approx\"\nquota_limit = {limit}\nfork_max = 50\n{more}\n\n\
         [redis]\nurl = \"redis://127.0.0.1:1\"\nkey_prefix = \"cp\""
    )
}

async fn globex(cell: &Cell, method: Method, path: &str, body: Option<Value>, k: &str) -> Reply {
    cell.call_with(
        method,
        path,
        Some(OTHER_TOKEN),
        body,
        &[("idempotency-key", k)],
    )
    .await
}

async fn create(cell: &Cell, k: &str) -> Reply {
    let body = json!({"source": {"kind": "boot", "template": "base"}});
    globex(cell, Method::POST, "/v1/sandboxes", Some(body), k).await
}

async fn created(cell: &Cell, k: &str) -> String {
    let reply = create(cell, k).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    reply.body["sandbox_id"].as_str().unwrap().to_owned()
}

async fn kill(cell: &Cell, id: &str, k: &str) -> Reply {
    globex(
        cell,
        Method::DELETE,
        &format!("/v1/sandboxes/{id}"),
        None,
        k,
    )
    .await
}

async fn fork(cell: &Cell, id: &str, count: u32, k: &str) -> Reply {
    let body = json!({"count": count, "publish": true});
    globex(
        cell,
        Method::POST,
        &format!("/v1/sandboxes/{id}:fork"),
        Some(body),
        k,
    )
    .await
}

/// What globex's counter holds once everything owed has reached it: a replica with its tasks
/// running sends it at once.
async fn used(cell: &Cell) -> u64 {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
    let tenant = cell.server.tenants()["globex"];
    cell.derived
        .quota(&format!("cp:quota:{tenant}"))
        .map_or(0, |record| record.used)
}

#[tokio::test]
async fn a_kill_makes_room_for_the_next_create_at_once() {
    let cell = Cell::with(store_router(), &limited(1, "")).await;
    // No task of the replica runs: what is owed travels with the next create.
    for n in 0..20 {
        let id = created(&cell, &format!("c-{n}")).await;
        let full = create(&cell, &format!("full-{n}")).await;
        assert_eq!(full.body["code"], "quota_exceeded", "{}", full.body);
        let killed = kill(&cell, &id, "k").await;
        assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    }
}

#[tokio::test]
async fn a_repeated_kill_gives_back_once() {
    let cell = Cell::with(store_router(), &limited(3, "")).await;
    let _tasks = cell.server.spawn_tasks();
    let first = created(&cell, "c-1").await;
    created(&cell, "c-2").await;
    created(&cell, "c-3").await;
    for _ in 0..3 {
        let killed = kill(&cell, &first, "k-1").await;
        assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    }
    // Another key finds the sandbox gone, and gives nothing back either.
    let other = kill(&cell, &first, "k-2").await;
    assert_eq!(other.status, StatusCode::GONE, "{}", other.body);
    assert_eq!(used(&cell).await, 2);
}

#[tokio::test]
async fn a_fork_is_charged_for_the_children_it_starts_or_refused_whole() {
    let cell = Cell::with(store_router(), &limited(10, "quota_margin = 0")).await;
    let _tasks = cell.server.spawn_tasks();
    let parent = created(&cell, "c-0").await;
    for n in 1..8 {
        created(&cell, &format!("c-{n}")).await;
    }
    let over = fork(&cell, &parent, 3, "f-1").await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS, "{}", over.body);
    assert_eq!(over.body["code"], "quota_exceeded");
    assert_eq!(used(&cell).await, 8);
    let fits = fork(&cell, &parent, 2, "f-2").await;
    assert_eq!(fits.status, StatusCode::ACCEPTED, "{}", fits.body);
    assert_eq!(used(&cell).await, 10);
    // The tenant is full now, and the fork it sent is still answered, and charged once.
    let again = fork(&cell, &parent, 2, "f-2").await;
    assert_eq!(again.status, StatusCode::ACCEPTED, "{}", again.body);
    assert_eq!(again.body["operation_id"], fits.body["operation_id"]);
    assert_eq!(used(&cell).await, 10);
    // So it is where there is room for the charge.
    let killed = kill(&cell, &parent, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    assert_eq!(used(&cell).await, 9);
    // A snapshot starts nothing.
    let other = created(&cell, "c-9").await;
    let snapshot = globex(
        &cell,
        Method::POST,
        &format!("/v1/sandboxes/{other}:snapshot"),
        Some(json!({})),
        "s-1",
    )
    .await;
    assert_eq!(snapshot.status, StatusCode::ACCEPTED, "{}", snapshot.body);
    assert_eq!(used(&cell).await, 10);
}

#[tokio::test]
async fn a_fork_the_store_refuses_gives_its_charges_back() {
    let refuse = |request: Request, next: Next| async move {
        let created =
            request.method() == Method::POST && request.uri().path() == "/internal/v1/operations";
        if created {
            refusal(StatusCode::BAD_REQUEST, "invalid_request")
        } else {
            next.run(request).await
        }
    };
    let store = store_router().layer(axum::middleware::from_fn(refuse));
    let cell = Cell::with(store, &limited(10, "")).await;
    let _tasks = cell.server.spawn_tasks();
    let parent = created(&cell, "c-1").await;
    let refused = fork(&cell, &parent, 5, "f-1").await;
    assert!(!refused.status.is_success(), "{}", refused.body);
    assert_eq!(used(&cell).await, 1);
}

/// Two replicas, one counter: of two forks that fit alone and not together one is accepted.
#[tokio::test]
async fn two_replicas_share_one_counter() {
    let extra = limited(7, "");
    let cell = Cell::with(store_router(), &extra).await;
    let parent = created(&cell, "c-1").await;
    let config = ServerConfig::parse(&config_text(cell.dir.path(), &extra)).unwrap();
    let other = Cell::boot_over(
        config,
        &cell.transport,
        &cell.secrets,
        &cell.placer,
        &cell.derived,
    )
    .await
    .unwrap();
    other.refresh_nodes().await.unwrap();
    let second = Cell {
        router: other.router(),
        server: other,
        transport: cell.transport.clone(),
        store: cell.store.clone(),
        nodes: cell.nodes.clone(),
        placer: Arc::clone(&cell.placer),
        derived: cell.derived.clone(),
        secrets: cell.secrets.clone(),
        dir: tempfile::tempdir().unwrap(),
    };
    let (a, b) = tokio::join!(
        fork(&cell, &parent, 6, "f-1"),
        fork(&second, &parent, 6, "f-2")
    );
    let mut statuses = [a.status.as_u16(), b.status.as_u16()];
    statuses.sort_unstable();
    assert_eq!(statuses, [202, 429], "{} {}", a.body, b.body);
    assert_eq!(used(&cell).await, 7);
}

/// What the store answers about the one sandbox a test archives.
type Archived = Arc<parking_lot::Mutex<Option<Value>>>;

async fn anchors(State(archived): State<Archived>, request: Request, next: Next) -> Response {
    let anchor = archived.lock().clone();
    let asked = anchor.filter(|anchor| {
        let id = anchor["sandbox_id"].as_str().unwrap();
        request.uri().path() == format!("/internal/v1/anchors/{id}")
    });
    let Some(anchor) = asked else {
        return next.run(request).await;
    };
    if request.method() == Method::GET {
        return axum::Json(anchor).into_response();
    }
    let deleted = json!({
        "state": "deleted", "sandbox_id": anchor["sandbox_id"], "tenant_id": anchor["tenant_id"],
        "tenancy": anchor["tenancy"], "reason": "killed", "operation_id": null,
        "source": anchor["source"], "restore_spec": anchor["restore_spec"], "expires_at": 0,
        "updated_at": 6,
    });
    // A repeat of the command finds its own tombstone: it replaced nothing.
    static SENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let replayed = SENT.swap(true, std::sync::atomic::Ordering::SeqCst);
    let replaced = if replayed { Value::Null } else { anchor };
    axum::Json(json!({"anchor": deleted, "replaced": replaced})).into_response()
}

#[tokio::test]
async fn an_archived_sandbox_gives_its_charge_back_once_too() {
    let archived = Archived::default();
    let store = store_router().layer(axum::middleware::from_fn_with_state(
        Arc::clone(&archived),
        anchors,
    ));
    let cell = Cell::with(store, &limited(5, "")).await;
    let _tasks = cell.server.spawn_tasks();
    let id = created(&cell, "c-1").await;
    created(&cell, "c-2").await;
    // The node archived it and let it go.
    let sandbox = SandboxId::parse(&id).unwrap();
    let record = cell.nodes[0].record(&sandbox);
    cell.nodes[0].records.lock().remove(&id);
    let record = serde_json::to_value(&record).unwrap();
    *archived.lock() = Some(json!({
        "state": "archived", "sandbox_id": id, "tenant_id": sandbox.tenant().to_string(),
        "tenancy": "1", "artifact_id": format!("art1-{}-0190f0e87c1a70008000000000000001", sandbox.tenant()),
        "manifest_digest": format!("sha256:{}", "a".repeat(64)),
        "source": {"node_id": "nodea", "instance_uid": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1))},
        "reverted_owner": null, "resume_mode": "memory_restore",
        "restore_spec": {
            "template_ref": record["template_ref"], "backend": record["backend"],
            "cpu_template": record["cpu_template"], "resources": record["resources"],
            "class": record["class"], "limits": record["limits"], "labels": record["labels"],
            "effective_lifecycle": record["effective_lifecycle"],
            "effective_network": record["effective_network"], "created_at": 1,
        },
        "expires_at": 0, "updated_at": 5,
    }));
    assert_eq!(used(&cell).await, 2);
    for _ in 0..2 {
        let killed = kill(&cell, &id, "k-1").await;
        assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
        assert_eq!(used(&cell).await, 1);
    }
}

/// A create that ended in doubt gives its charge back by itself: the caller's delete of what the
/// create named gives no second one.
#[tokio::test]
async fn a_delete_of_what_a_failed_create_named_gives_nothing_back() {
    let cell = Cell::with(store_router(), &limited(5, "")).await;
    let _tasks = cell.server.spawn_tasks();
    created(&cell, "c-1").await;
    cell.placer.push(Script::Fail {
        attempts: vec![0],
        why: Reason::Unplaced(Unplaced::OutcomeAmbiguous),
    });
    let doubt = create(&cell, "c-2").await;
    let named = doubt.body["sandbox_ids"][0]
        .as_str()
        .unwrap_or_else(|| panic!("{}", doubt.body))
        .to_owned();
    // The attempt did leave a sandbox.
    let sandbox = SandboxId::parse(&named).unwrap();
    let record = cell.nodes[0].record(&sandbox);
    cell.nodes[0].hold(record);
    let killed = kill(&cell, &named, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    assert_eq!(used(&cell).await, 1);
}

#[tokio::test]
async fn a_kill_answers_though_the_counters_do_not() {
    let cell = Cell::with(store_router(), &limited(5, "")).await;
    let _tasks = cell.server.spawn_tasks();
    let id = created(&cell, "c-1").await;
    cell.derived.fail_next(1_000);
    let killed = kill(&cell, &id, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    // Left to the reconcile: the count is too high until then, never too low.
    assert_eq!(used(&cell).await, 1);
    cell.derived.fail_next(0);
    assert_eq!(used(&cell).await, 1);
}
