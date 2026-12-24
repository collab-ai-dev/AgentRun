//! The node table over the real store: what the feed leaves is what the whole registry says, and
//! a node this replica may not call is unreached, never absent.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::server::ApiServer;
use agentrun_identity::Uuid;
use agentrun_internal_api::models as internal;
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::json;
use support::*;
use tower::ServiceExt;

/// A call of the store as an API server; answers the status and the body.
async fn store_call(
    store: &Router,
    method: Method,
    path: &str,
    body: Option<&internal::NodeRecord>,
) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {STORE_TOKEN}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |body| {
            Body::from(serde_json::to_vec(body).unwrap())
        }))
        .unwrap();
    let answer = store.clone().oneshot(request).await.unwrap();
    let status = answer.status();
    (
        status,
        to_bytes(answer.into_body(), 1 << 24)
            .await
            .unwrap()
            .to_vec(),
    )
}

async fn registry(store: &Router) -> internal::NodeRegistrySnapshot {
    let (status, body) = store_call(store, Method::GET, "/internal/v1/nodes/snapshot", None).await;
    assert_eq!(status, StatusCode::OK);
    serde_json::from_slice(&body).unwrap()
}

/// The admitted rows by node ID. The time of a contact is left out: it is no news of the feed.
fn admitted(nodes: Vec<internal::NodeRecord>) -> BTreeMap<String, internal::NodeRecord> {
    nodes
        .into_iter()
        .filter(|node| node.admitted)
        .map(|mut node| {
            node.last_contact_at = 0;
            (node.instance.node_id.clone(), node)
        })
        .collect()
}

fn held(server: &ApiServer) -> BTreeMap<String, internal::NodeRecord> {
    admitted(server.state().nodes.registry().unwrap().0.nodes)
}

/// A second replica over the cell's store and nodes, with `config`.
async fn replica(cell: &Cell, config: ServerConfig) -> Arc<ApiServer> {
    Cell::boot_over(
        config,
        &cell.transport,
        &cell.secrets,
        &cell.placer,
        &cell.derived,
    )
    .await
    .unwrap()
}

/// The cell's configuration without its section of node B.
fn without_b(cell: &Cell) -> ServerConfig {
    let mut config = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    config.nodes.retain(|node| node.node_id != "nodeb");
    config
}

#[tokio::test]
async fn the_feed_leaves_what_the_whole_registry_says() {
    let cell = Cell::new().await;
    let sample = registry(&cell.store).await.nodes.remove(0);
    // A fixed generator: a failure repeats.
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let mut incarnation = 100_u128;
    for step in 0..240 {
        let n = below(40);
        if below(4) == 0 {
            let id = format!("node{n}");
            let running = registry(&cell.store).await.nodes;
            if let Some(node) = running
                .iter()
                .find(|row| row.instance.node_id == id && row.admitted)
            {
                let path = format!(
                    "/internal/v1/registry/nodes/{id}/incarnations/{}",
                    node.instance.instance_uid
                );
                store_admin(&cell.store, Method::DELETE, &path, json!({})).await;
            }
        } else {
            incarnation += 1;
            let mut row = sample.clone();
            row.instance = internal::NodeInstanceKey::new(
                format!("node{n}"),
                Uuid::from_bytes(incarnation.to_be_bytes()),
            );
            row.node_tag = format!("tag{n:05}");
            row.control_address = format!("http://node{n}-{incarnation}");
            let (status, body) = store_call(
                &cell.store,
                Method::POST,
                "/internal/v1/registry/nodes",
                Some(&row),
            )
            .await;
            assert!(status.is_success(), "{}", String::from_utf8_lossy(&body));
        }
        // The replica reads at some steps only, so a page holds several changes of one node.
        if below(7) == 0 || step == 239 {
            cell.server.refresh_nodes().await.unwrap();
            assert_eq!(
                held(&cell.server),
                admitted(registry(&cell.store).await.nodes),
                "after step {step}"
            );
        }
    }
    assert!(held(&cell.server).len() > 20);
}

#[tokio::test]
async fn a_node_this_replica_does_not_admit_is_unreached_and_never_absent() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 0 });
    cell.placer.push(Script::Ready { on: 1 });
    let on_a = cell.create().await;
    let on_b = cell.create().await;
    // A replica whose configuration names node A alone, and which nobody told of the sandboxes.
    let config = without_b(&cell);
    let server = Cell::boot(config, &cell.transport, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    let mut other = cell;
    other.router = server.router();
    let get = |id: String| {
        let cell = &other;
        async move {
            cell.call(
                Method::GET,
                &format!("/v1/sandboxes/{id}"),
                Some(TENANT_TOKEN),
                None,
            )
            .await
        }
    };
    assert_eq!(get(on_a.to_string()).await.status, StatusCode::OK);
    let refused = get(on_b.to_string()).await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(refused.body["code"], "owner_unavailable");

    let list = other
        .call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(list.status, StatusCode::OK, "{}", list.body);
    assert_eq!(list.body["sandboxes"].as_array().unwrap().len(), 1);
    assert_eq!(list.body["unreached_nodes"], json!(["nodeb"]));
    let consistent = other
        .call(
            Method::GET,
            "/v1/sandboxes?consistent=true",
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(
        consistent.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        consistent.body
    );

    // The reload that admits it is enough: the table is derived from both sources again.
    let whole = ServerConfig::parse(&config_text(other.dir.path(), "")).unwrap();
    server.reload(whole).await.unwrap();
    other.router = server.router();
    assert_eq!(get_status(&other, &on_b.to_string()).await, StatusCode::OK);
}

async fn get_status(cell: &Cell, id: &str) -> StatusCode {
    cell.call(
        Method::GET,
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        None,
    )
    .await
    .status
}

#[tokio::test]
async fn a_replica_that_starts_reads_the_registry_whole() {
    let cell = Cell::new().await;
    let config = ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap();
    let server = replica(&cell, config).await;
    assert_eq!(held(&server), admitted(registry(&cell.store).await.nodes));
    assert_eq!(server.state().nodes.view().len(), 2);
}
