//! A replica's boot from its snapshot, its reload, tenants that wait for the store, and cluster
//! operations with their event stream.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::metrics::{API_EVENTS, ApiEvent};
use agentrun_cp_api::transport::RouterTransport;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use parking_lot::Mutex;
use serde_json::json;
use support::*;
use tower::ServiceExt;

const INITECH: &str =
    "[[tenants]]\nname = \"initech\"\ntoken_file = \"/s/initech\"\nauth_epoch = 1\n";
const INITECH_TOKEN: &str = "initech-token-0123456789";

#[tokio::test]
async fn a_replica_boots_from_its_snapshot_when_the_store_is_away() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    // The keeper brings the snapshot up to date: the nodes registered after the boot.
    cell.server.keep_boot_snapshot().await.unwrap();
    let away = RouterTransport::new();
    for node in &cell.nodes {
        away.serve(node.origin.clone(), node.router());
    }
    cell.secrets.put("/s/initech", INITECH_TOKEN);
    let config = ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap();
    let server = Cell::boot(config, &away, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    assert_eq!(
        server.tenants().len(),
        2,
        "the snapshot names acme and globex"
    );
    let router = server.router();
    let call = |token: &'static str, path: String| {
        let router = router.clone();
        async move {
            let request = Request::builder()
                .uri(path)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            router.oneshot(request).await.unwrap().status()
        }
    };
    assert_eq!(
        call(TENANT_TOKEN, format!("/v1/sandboxes/{id}")).await,
        StatusCode::OK,
        "served from the snapshot"
    );
    assert_eq!(
        call(INITECH_TOKEN, "/v1/sandboxes".into()).await,
        StatusCode::SERVICE_UNAVAILABLE,
        "a tenant the snapshot does not name waits for the store"
    );
    away.serve(STORE, cell.store.clone());
    assert_eq!(server.register_waiting().await, 0);
    assert_eq!(server.push_policies().await.unwrap(), 0);
    assert_eq!(
        call(INITECH_TOKEN, "/v1/sandboxes".into()).await,
        StatusCode::OK,
        "registered once the store answers"
    );
}

#[tokio::test]
async fn without_the_store_or_a_snapshot_a_replica_does_not_start() {
    let cell = Cell::new().await;
    let dir = tempfile::tempdir().unwrap();
    let config = ServerConfig::parse(&config_text(dir.path(), "")).unwrap();
    let error = Cell::boot(config, &RouterTransport::new(), &cell.secrets, &cell.placer)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("boot snapshot"), "{error}");
}

#[tokio::test(start_paused = true)]
async fn a_first_boot_waits_its_deadline_for_a_store_that_refuses_it() {
    let cell = Cell::new().await;
    let boot = |transport: RouterTransport| {
        let dir = tempfile::tempdir().unwrap();
        let config = ServerConfig::parse(&config_text(dir.path(), "")).unwrap();
        let (secrets, placer) = (cell.secrets.clone(), Arc::clone(&cell.placer));
        async move {
            let before = tokio::time::Instant::now();
            let booted = Cell::boot(config, &transport, &secrets, &placer).await;
            drop(dir);
            (booted, before.elapsed())
        }
    };
    let second = std::time::Duration::from_secs(1);
    let (booted, took) = boot(RouterTransport::new()).await;
    assert!(booted.is_err());
    assert!(took > second && took <= second * 2, "{took:?}");
    // The store listens a second after the replica started.
    let late = RouterTransport::new();
    let starts = {
        let (late, store) = (late.clone(), cell.store.clone());
        async move {
            tokio::time::sleep(second).await;
            late.serve(STORE, store);
        }
    };
    let ((booted, took), ()) = tokio::join!(boot(late), starts);
    assert_eq!(booted.unwrap().tenants().len(), 2);
    assert!(took >= second && took < second * 2, "{took:?}");
}

#[tokio::test]
async fn a_reload_installs_all_of_it_or_none_of_it() {
    let cell = Cell::new().await;
    cell.secrets.put("/s/initech", INITECH_TOKEN);
    let added = ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap();
    cell.server.reload(added).await.unwrap();
    assert_eq!(cell.server.push_policies().await.unwrap(), 0);
    let reply = cell
        .call(Method::GET, "/v1/sandboxes", Some(INITECH_TOKEN), None)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert!(cell.server.tenants().contains_key("initech"));
    assert!(
        cell.placer
            .terms
            .lock()
            .iter()
            .any(|(t, _)| *t == cell.server.tenants()["initech"])
    );

    // Rotating a token file: the old token stops, the new one serves.
    cell.secrets.put("/s/acme", "acme-token-rotated-0123456789");
    cell.server
        .reload(ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap())
        .await
        .unwrap();
    assert_eq!(
        cell.call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        cell.call(
            Method::GET,
            "/v1/sandboxes",
            Some("acme-token-rotated-0123456789"),
            None
        )
        .await
        .status,
        StatusCode::OK
    );

    // A reload that changes another setting, removes a tenant or cannot read a secret is refused whole.
    let moved = config_text(cell.dir.path(), INITECH).replace("8443", "9443");
    assert!(
        cell.server
            .reload(ServerConfig::parse(&moved).unwrap())
            .await
            .is_err()
    );
    assert!(
        cell.server
            .reload(ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap())
            .await
            .is_err()
    );
    cell.secrets.put("/s/acme", "x");
    assert!(
        cell.server
            .reload(ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap())
            .await
            .is_err()
    );
    assert_eq!(
        cell.call(
            Method::GET,
            "/v1/sandboxes",
            Some("acme-token-rotated-0123456789"),
            None
        )
        .await
        .status,
        StatusCode::OK,
        "the running tables stay"
    );
}

const ROTATED: &str = "acme-token-epoch2-0123456789";

/// The configuration of the cell with acme at `epoch`, and `more` settings of it.
fn acme_at(cell: &Cell, epoch: u64, more: &str) -> ServerConfig {
    let text = config_text(cell.dir.path(), "").replacen(
        "auth_epoch = 1",
        &format!("auth_epoch = {epoch}\n{more}"),
        1,
    );
    ServerConfig::parse(&text).unwrap()
}

async fn list_as(router: &axum::Router, token: &str) -> StatusCode {
    let request = Request::builder()
        // The running ones: only the archived ones are the store's.
        .uri("/v1/sandboxes?state=running")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    router.clone().oneshot(request).await.unwrap().status()
}

/// A store that takes every call and answers none.
fn black_hole() -> axum::Router {
    axum::Router::new().fallback(std::future::pending::<StatusCode>)
}

/// The store's own record of acme's policy.
async fn stored_policy(cell: &Cell) -> serde_json::Value {
    let request = Request::builder()
        .uri("/internal/v1/tenants/policies/snapshot")
        .header(header::AUTHORIZATION, format!("Bearer {STORE_TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let answer = cell.store.clone().oneshot(request).await.unwrap();
    let bytes = answer.into_body().collect().await.unwrap().to_bytes();
    let snapshot: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let acme = cell.tenant().to_string();
    snapshot["policies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|policy| policy["tenant_id"] == acme.as_str())
        .unwrap()
        .clone()
}

#[tokio::test(start_paused = true)]
async fn a_rotation_during_a_store_outage_serves_the_new_token_and_settles_on_its_own() {
    let cell = Cell::new().await;
    cell.transport.serve(STORE, black_hole());
    cell.secrets.put("/s/acme", ROTATED);
    let before = tokio::time::Instant::now();
    let reload = cell.server.reload(acme_at(&cell, 2, "quota_margin = 3"));
    tokio::pin!(reload);
    // The tables are in before the reload asks anybody anything.
    tokio::select! {
        biased;
        _ = &mut reload => {}
        () = tokio::task::yield_now() => {}
    }
    assert_eq!(list_as(&cell.router, ROTATED).await, StatusCode::OK);
    assert_eq!(
        list_as(&cell.router, TENANT_TOKEN).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(before.elapsed(), std::time::Duration::ZERO);
    reload.await.unwrap();

    let tasks = cell.server.spawn_tasks();
    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    assert_eq!(list_as(&cell.router, ROTATED).await, StatusCode::OK);
    assert_eq!(stored_policy(&cell).await["auth_epoch"], 1);
    // The store is back: no operator acts.
    cell.transport.serve(STORE, cell.store.clone());
    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    let stored = stored_policy(&cell).await;
    assert_eq!(
        (&stored["auth_epoch"], &stored["quota_margin"]),
        (&json!(2), &json!(3))
    );
    assert_eq!(cell.server.push_policies().await.unwrap(), 0);
    drop(tasks);
}

#[tokio::test(start_paused = true)]
async fn a_revocation_waits_for_no_store() {
    let mut many = String::new();
    let store = store_router();
    let cell = {
        for n in 0..100 {
            many.push_str(&format!(
                "[[tenants]]\nname = \"many{n}\"\ntoken_file = \"/s/many{n}\"\nauth_epoch = 1\n"
            ));
        }
        Cell::with_secrets(store, &many, |secrets| {
            for n in 0..100 {
                secrets.put(
                    format!("/s/many{n}"),
                    format!("many-token-{n:04}-0123456789"),
                );
            }
        })
        .await
    };
    assert_eq!(
        list_as(&cell.router, "many-token-0042-0123456789").await,
        StatusCode::OK
    );
    cell.transport.serve(STORE, black_hole());
    let revoked = config_text(cell.dir.path(), &many).replacen(
        "name = \"many42\"\ntoken_file = \"/s/many42\"\nauth_epoch = 1",
        "name = \"many42\"\ntoken_file = \"/s/many42\"\nauth_epoch = 2\nrevoked = true",
        1,
    );
    let config = ServerConfig::parse(&revoked).unwrap();
    let before = tokio::time::Instant::now();
    let reload = cell.server.reload(config);
    tokio::pin!(reload);
    tokio::select! {
        biased;
        _ = &mut reload => {}
        () = tokio::task::yield_now() => {}
    }
    assert_eq!(
        list_as(&cell.router, "many-token-0042-0123456789").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(before.elapsed(), std::time::Duration::ZERO);
    reload.await.unwrap();
}

/// A store of another history draws other IDs. Each sandbox ID says whose it is, so this replica
/// never takes the other tenant of a name for the one it knows: it refuses the tenant, counts what
/// it logs as an error, and one that starts afterwards serves the new one.
#[tokio::test]
async fn a_store_that_knows_a_tenant_by_another_id_does_not_serve_it() {
    let cell = Cell::new().await;
    let known = cell.server.tenants();
    let refused = || API_EVENTS.count(ApiEvent::PolicyRefused);
    let before = refused();
    let other = store_router();
    cell.transport.serve(STORE, other.clone());
    assert!(cell.server.refresh_policies().await.unwrap());
    assert_eq!(cell.server.push_policies().await.unwrap(), 0);
    assert!(refused() >= before + 2, "both tenants");
    for token in [TENANT_TOKEN, OTHER_TOKEN] {
        assert_eq!(list_as(&cell.router, token).await, StatusCode::FORBIDDEN);
    }
    assert_eq!(cell.server.tenants(), known);

    let dir = tempfile::tempdir().unwrap();
    let config = ServerConfig::parse(&config_text(dir.path(), "")).unwrap();
    let next = Cell::boot(config, &cell.transport, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    assert_ne!(next.tenants()["acme"], known["acme"]);
    assert_eq!(next.push_policies().await.unwrap(), 0);
    assert_eq!(list_as(&next.router(), TENANT_TOKEN).await, StatusCode::OK);
}

#[tokio::test]
async fn a_boot_from_the_file_settles_what_the_configuration_changed() {
    let cell = Cell::new().await;
    cell.server.keep_boot_snapshot().await.unwrap();
    let away = RouterTransport::new();
    let server = Cell::boot(
        acme_at(&cell, 1, "quota_margin = 9"),
        &away,
        &cell.secrets,
        &cell.placer,
    )
    .await
    .unwrap();
    assert!(server.push_policies().await.is_err(), "the store is away");
    away.serve(STORE, cell.store.clone());
    assert_eq!(server.push_policies().await.unwrap(), 0);
    assert_eq!(stored_policy(&cell).await["quota_margin"], 9);
}

#[tokio::test]
async fn an_older_file_takes_nothing_back() {
    let cell = Cell::new().await;
    cell.secrets.put("/s/acme", ROTATED);
    cell.server.reload(acme_at(&cell, 2, "")).await.unwrap();
    assert_eq!(cell.server.push_policies().await.unwrap(), 0);

    // A reload with the older file is refused whole, and names the tenant.
    let error = cell.server.reload(acme_at(&cell, 1, "")).await.unwrap_err();
    assert!(error.to_string().contains("tenant acme"), "{error}");
    assert_eq!(list_as(&cell.router, ROTATED).await, StatusCode::OK);
    // So is a revocation that keeps its epoch: another replica could take it back.
    let error = cell
        .server
        .reload(acme_at(&cell, 2, "revoked = true"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("revoked"), "{error}");

    // A replica that starts with the older file serves the others, refuses acme's older token,
    // and leaves the store's policy as it is.
    cell.secrets.put("/s/acme", TENANT_TOKEN);
    let dir = tempfile::tempdir().unwrap();
    let old = ServerConfig::parse(&config_text(dir.path(), "")).unwrap();
    let stale = Cell::boot(old, &cell.transport, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    assert_eq!(
        list_as(&stale.router(), TENANT_TOKEN).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(list_as(&stale.router(), OTHER_TOKEN).await, StatusCode::OK);
    assert_eq!(stored_policy(&cell).await["auth_epoch"], 2);
    cell.server.refresh_policies().await.unwrap();
    assert_eq!(list_as(&cell.router, ROTATED).await, StatusCode::OK);
}

/// The epoch of a token file that is behind the store's is refused on every route, not on the
/// one that a test happens to call.
#[tokio::test]
async fn a_token_of_an_earlier_epoch_opens_no_route() {
    let cell = Cell::new().await;
    cell.secrets.put("/s/acme", ROTATED);
    cell.server.reload(acme_at(&cell, 2, "")).await.unwrap();
    assert_eq!(cell.server.push_policies().await.unwrap(), 0);
    cell.secrets.put("/s/acme", TENANT_TOKEN);
    let dir = tempfile::tempdir().unwrap();
    let old = ServerConfig::parse(&config_text(dir.path(), "")).unwrap();
    let stale = Cell::boot(old, &cell.transport, &cell.secrets, &cell.placer)
        .await
        .unwrap()
        .router();
    let tenant = cell.tenant().to_string();
    let all = contract::operations("public");
    assert!(all.len() > 50, "{} operations", all.len());
    for operation in all {
        let path = contract::filled(&operation, &tenant, None);
        let method = operation.method.clone();
        let reply = call_at(&stale, method, &path, Some(TENANT_TOKEN), None, &[]).await;
        let what = format!("{}: {}", operation.id, reply.body);
        assert_eq!(reply.status, StatusCode::FORBIDDEN, "{what}");
        assert_eq!(reply.body["code"], "forbidden", "{what}");
    }
}

/// The bearer that each peer was last called with.
fn overheard(cell: &Cell, origin: &str, router: axum::Router) -> Arc<Mutex<String>> {
    let last = Arc::new(Mutex::new(String::new()));
    let heard = Arc::clone(&last);
    let listen = axum::middleware::map_request(move |request: axum::extract::Request| {
        let bearer = request.headers()[header::AUTHORIZATION].to_str().unwrap();
        *heard.lock() = bearer.to_owned();
        std::future::ready(request)
    });
    cell.transport.serve(origin, router.layer(listen));
    last
}

#[tokio::test]
async fn a_reload_calls_every_peer_with_its_new_token() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let node = &cell.nodes[0];
    let at_node = overheard(&cell, &node.origin, node.router());
    let at_store = overheard(&cell, STORE, cell.store.clone());
    let ask = async || {
        let sandbox = format!("/v1/sandboxes/{id}");
        cell.call(Method::GET, &sandbox, Some(TENANT_TOKEN), None)
            .await;
        cell.call(Method::GET, "/v1/snapshots", Some(TENANT_TOKEN), None)
            .await;
        [at_node.lock().clone(), at_store.lock().clone()]
    };
    let old = [
        format!("Bearer {}", node.control_token),
        format!("Bearer {STORE_TOKEN}"),
    ];
    assert_eq!(ask().await, old);
    let new = ["nodea-control-next-0123456789", "store-api-next-0123456789"];
    cell.secrets.put("/s/nodea-control", new[0]);
    cell.secrets.put("/s/store", new[1]);
    let same = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    cell.server.reload(same).await.unwrap();
    assert_eq!(ask().await, new.map(|token| format!("Bearer {token}")));
}

#[tokio::test]
async fn a_restart_with_the_same_file_moves_no_revision() {
    let cell = Cell::new().await;
    let mark = cell.server.state().auth.policies().mark();
    assert!(mark.is_some());
    for _ in 0..3 {
        let config = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
        let again = Cell::boot(config, &cell.transport, &cell.secrets, &cell.placer)
            .await
            .unwrap();
        assert_eq!(again.state().auth.policies().mark(), mark);
    }
}

#[tokio::test(start_paused = true)]
async fn a_tenant_the_store_does_not_register_refuses_the_reload_in_time() {
    let cell = Cell::new().await;
    cell.transport.serve(STORE, black_hole());
    cell.secrets.put("/s/initech", INITECH_TOKEN);
    cell.secrets.put("/s/acme", ROTATED);
    let before = tokio::time::Instant::now();
    let added = ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap();
    let error = cell.server.reload(added).await.unwrap_err();
    assert!(error.to_string().contains("initech"), "{error}");
    assert_eq!(before.elapsed(), std::time::Duration::from_secs(2));
    assert_eq!(list_as(&cell.router, TENANT_TOKEN).await, StatusCode::OK);
    assert_eq!(
        list_as(&cell.router, ROTATED).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn refused_terms_change_no_token_and_no_other_tenant_s_terms() {
    let cell = Cell::new().await;
    let terms = cell.placer.terms.lock().len();
    cell.placer
        .refuse_terms
        .store(true, std::sync::atomic::Ordering::SeqCst);
    cell.secrets.put("/s/acme", ROTATED);
    let changed = || acme_at(&cell, 2, "scheduling_weight = 7");
    cell.server.reload(changed()).await.unwrap_err();
    assert_eq!(cell.placer.terms.lock().len(), terms);
    assert_eq!(list_as(&cell.router, TENANT_TOKEN).await, StatusCode::OK);
    assert_eq!(
        list_as(&cell.router, ROTATED).await,
        StatusCode::UNAUTHORIZED
    );
    // Once they are taken, the same reload changes both.
    cell.placer
        .refuse_terms
        .store(false, std::sync::atomic::Ordering::SeqCst);
    cell.server.reload(changed()).await.unwrap();
    assert_eq!(list_as(&cell.router, ROTATED).await, StatusCode::OK);
    let last = cell.placer.terms.lock()[terms..].to_vec();
    let last = last.iter().rfind(|(tenant, _)| *tenant == cell.tenant());
    assert_eq!(last.unwrap().1.weight.get(), 7);
}

#[tokio::test(start_paused = true)]
async fn a_dead_store_costs_a_boot_its_deadline_and_no_more() {
    let cell = Cell::new().await;
    cell.server.keep_boot_snapshot().await.unwrap();
    let dead = RouterTransport::new();
    dead.serve(STORE, black_hole());
    let config = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    let before = tokio::time::Instant::now();
    let server = Cell::boot(config, &dead, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    assert_eq!(before.elapsed(), std::time::Duration::from_secs(2));
    assert_eq!(
        list_as(&server.router(), TENANT_TOKEN).await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn an_old_boot_file_answers_reads_and_kills_and_creates_nothing() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    cell.server.keep_boot_snapshot().await.unwrap();
    let config = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    let file = config.api_server.boot_snapshot_file.clone();
    let kept = agentrun_cp_api::boot::BootSnapshot::read(&file)
        .unwrap()
        .unwrap();
    kept.snapshot
        .write(&file, "api-0", kept.written_at_ms - 2 * 86_400_000)
        .unwrap();
    let away = RouterTransport::new();
    for node in &cell.nodes {
        away.serve(node.origin.clone(), node.router());
    }
    let server = Cell::boot(config, &away, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    let call = |method: Method, path: String, body: serde_json::Value| {
        let router = server.router();
        async move {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header(header::AUTHORIZATION, format!("Bearer {TENANT_TOKEN}"))
                .header("idempotency-key", "k1")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap();
            router.oneshot(request).await.unwrap().status()
        }
    };
    let create = json!({"source": {"kind": "boot", "template": "base"}});
    let connect = format!("/v1/sandboxes/{id}/connect");
    let read = call(Method::GET, format!("/v1/sandboxes/{id}"), json!(null)).await;
    assert_eq!(read, StatusCode::OK);
    for (path, body) in [("/v1/sandboxes", &create), (connect.as_str(), &json!({}))] {
        assert_eq!(
            call(Method::POST, path.to_owned(), body.clone()).await,
            StatusCode::SERVICE_UNAVAILABLE,
            "{path}"
        );
    }
    away.serve(STORE, cell.store.clone());
    server.refresh_policies().await.unwrap();
    assert_eq!(
        call(Method::POST, connect, json!({})).await,
        StatusCode::OK,
        "the store has vouched for the policies"
    );
}

/// A store that answers everything but one route, which hangs.
fn hangs_at(store: axum::Router, path: &'static str) -> axum::Router {
    axum::Router::new().fallback(move |request: Request<Body>| {
        let store = store.clone();
        async move {
            if request.uri().path() == path {
                std::future::pending::<()>().await;
            }
            store.oneshot(request).await.unwrap()
        }
    })
}

#[tokio::test(start_paused = true)]
async fn a_hung_tools_read_delays_no_revocation() {
    let cell = Cell::new().await;
    cell.transport.serve(
        STORE,
        hangs_at(cell.store.clone(), "/internal/v1/tools-releases"),
    );
    let tasks = cell.server.spawn_tasks();
    tokio::time::sleep(std::time::Duration::from_secs(12)).await;
    // Another replica revokes the tenant.
    let mut policy = stored_policy(&cell).await;
    policy["auth_epoch"] = json!(2);
    policy["revoked"] = json!(true);
    let request = Request::builder()
        .method(Method::POST)
        .uri("/internal/v1/tenants/policies")
        .header(header::AUTHORIZATION, format!("Bearer {STORE_TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(policy.to_string()))
        .unwrap();
    assert_eq!(
        cell.store.clone().oneshot(request).await.unwrap().status(),
        StatusCode::OK
    );
    tokio::time::sleep(std::time::Duration::from_millis(5_100)).await;
    assert_eq!(
        list_as(&cell.router, TENANT_TOKEN).await,
        StatusCode::FORBIDDEN
    );
    drop(tasks);
}

#[tokio::test]
async fn an_archived_pause_answers_its_operation_and_its_events() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let paused = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:pause"),
            Some(TENANT_TOKEN),
            Some(json!({"retention": "archived"})),
            &[("idempotency-key", "arch-1")],
        )
        .await;
    let operation =
        agentrun_identity::OperationId::mutation(cell.tenant(), &id.to_string(), "arch-1");
    let operation = operation.uuid();
    assert_eq!(
        paused.status,
        StatusCode::ACCEPTED,
        "a node that answers the record still leaves an archived pause to its operation: {}",
        paused.body
    );
    assert_eq!(paused.body["operation_id"], operation.to_string());
    assert_eq!(paused.body["kind"], "pause");
    let read = cell
        .call(
            Method::GET,
            &format!("/v1/operations/{operation}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["kind"], "pause");
    assert_eq!(read.body["resource"]["id"], id.to_string());
    let foreign = cell
        .call(
            Method::GET,
            &format!("/v1/operations/{operation}"),
            Some(OTHER_TOKEN),
            None,
        )
        .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);

    let revision = read.body["revision"].as_u64().unwrap();
    let request = Request::builder()
        .uri(format!("/v1/operations/{operation}/events"))
        .header(header::AUTHORIZATION, format!("Bearer {TENANT_TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let response = cell.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    let mut body = response.into_body();
    let frame = body.frame().await.unwrap().unwrap().into_data().unwrap();
    let text = String::from_utf8(frame.to_vec()).unwrap();
    assert!(text.starts_with("event: operation\n"), "{text}");
    assert!(text.contains(&format!("id: {revision}\n")));

    // Each frame is the whole operation, so a client goes on from any revision there was.
    let events = async |last: String| {
        let request = Request::builder()
            .uri(format!("/v1/operations/{operation}/events"))
            .header(header::AUTHORIZATION, format!("Bearer {TENANT_TOKEN}"))
            .header("last-event-id", last)
            .body(Body::empty())
            .unwrap();
        let response = cell.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        if status == StatusCode::OK {
            return (status, String::new());
        }
        let body = to_bytes(response.into_body(), 1 << 16).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        (status, body["code"].as_str().unwrap().to_owned())
    };
    for last in [0, revision] {
        assert_eq!(events(last.to_string()).await.0, StatusCode::OK, "{last}");
    }
    for last in [revision + 1, u64::MAX] {
        let refused = (StatusCode::CONFLICT, "revision_gap".to_owned());
        assert_eq!(events(last.to_string()).await, refused, "{last}");
    }
    for last in ["-1", "x", "18446744073709551616"] {
        let refused = (StatusCode::BAD_REQUEST, "invalid_request".to_owned());
        assert_eq!(events(last.to_owned()).await, refused, "{last}");
    }
    let _ = Arc::clone(&cell.placer);
}

/// A tenant's E2B key changes while its clients work: at every step of the rotation, on a replica
/// that has taken the step and on one that has not, some key each client may hold is served.
#[tokio::test]
async fn an_e2b_key_changes_with_no_refusal_on_any_replica() {
    let cell = Cell::new().await;
    let config = |cell: &Cell| ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    let second = Cell::boot(config(&cell), &cell.transport, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    let next = format!("e2b_{}", "7".repeat(64));
    let listed = async |server: &agentrun_cp_api::server::ApiServer, header: &str, key: &str| {
        let request = Request::builder()
            .uri(if header == "x-api-key" {
                "/e2b/v2/sandboxes"
            } else {
                "/v1/sandboxes"
            })
            .header(header, key)
            .body(Body::empty())
            .unwrap();
        server.router().oneshot(request).await.unwrap().status()
    };
    let with = async |key: &str| {
        [
            listed(&cell.server, "x-api-key", key).await,
            listed(&second, "x-api-key", key).await,
        ]
    };
    let (ok, no) = (StatusCode::OK, StatusCode::UNAUTHORIZED);

    // The new key beside the old, on one replica and then on the other: the old one works on both.
    cell.secrets
        .put("/s/acme-e2b", format!("{E2B_KEY}\n{next}\n"));
    cell.server.reload(config(&cell)).await.unwrap();
    assert_eq!(with(E2B_KEY).await, [ok, ok]);
    assert_eq!(with(&next).await, [ok, no]);
    second.reload(config(&cell)).await.unwrap();
    // Every client may move now, each in its time.
    assert_eq!(with(E2B_KEY).await, [ok, ok]);
    assert_eq!(with(&next).await, [ok, ok]);
    // The old one goes: the first request after the reload is refused.
    cell.secrets.put("/s/acme-e2b", next.clone());
    cell.server.reload(config(&cell)).await.unwrap();
    assert_eq!(with(E2B_KEY).await, [no, ok]);
    assert_eq!(with(&next).await, [ok, ok]);

    // A key opens the facade alone, and a bearer the native routes alone.
    let bearer = |token: &str| format!("Bearer {token}");
    assert_eq!(
        listed(&cell.server, "authorization", &bearer(&next)).await,
        no
    );
    assert_eq!(
        listed(&cell.server, "authorization", &bearer(TENANT_TOKEN)).await,
        ok
    );
    assert_eq!(with(TENANT_TOKEN).await, [no, no]);
}
