//! What a platform caller's connection proves beside its token, and the listener of its routes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::routes::Served;
use agentrun_tls::{HopPeer, Transport};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use support::*;
use tower::ServiceExt;

const NODES: &str = "/internal/v1/data-plane/nodes";
const SANDBOXES: &str = "/v1/sandboxes";
/// The one route here that is no read.
const REGISTER: &str = "/internal/v1/nodes/register";

/// A peer on TLS, with a certificate of the cell or without one.
fn over_tls(certificate: bool) -> HopPeer {
    let address = "192.0.2.7:4000".parse().unwrap();
    HopPeer {
        transport: Transport::Tls,
        certificate: certificate.then(|| {
            let key = rcgen::KeyPair::generate().unwrap();
            let params = rcgen::CertificateParams::new(vec!["peer".to_owned()]).unwrap();
            params.self_signed(&key).unwrap().der().clone()
        }),
        ..HopPeer::cleartext(address)
    }
}

async fn status(router: &Router, path: &str, token: &str, peer: Option<HopPeer>) -> StatusCode {
    let method = match path {
        REGISTER => Method::POST,
        _ => Method::GET,
    };
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    if let Some(peer) = peer {
        request.extensions_mut().insert(peer);
    }
    router.clone().oneshot(request).await.unwrap().status()
}

/// A replica of `cell` whose listener has the transport `transport`.
async fn replica(
    cell: &Cell,
    transport: &str,
) -> std::sync::Arc<agentrun_cp_api::server::ApiServer> {
    let text = config_text(cell.dir.path(), "").replace(
        "transport = \"loopback-cleartext\"\n",
        &format!(
            "transport = \"{transport}\"\n[tls]\ncertificate_file = \"/t/c\"\n\
             key_file = \"/t/k\"\nca_file = \"/t/a\"\n"
        ),
    );
    let config = ServerConfig::parse(&text).unwrap();
    Cell::boot(config, &cell.transport, &cell.secrets, &cell.placer)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_platform_token_is_of_no_use_without_a_certificate() {
    let cell = Cell::new().await;
    let router = replica(&cell, "tls").await.router();
    let call = async |path: &str, token: &str, certificate| {
        status(&router, path, token, Some(over_tls(certificate))).await
    };
    assert_eq!(call(NODES, DP_TOKEN, true).await, StatusCode::OK);
    assert_eq!(call(NODES, DP_TOKEN, false).await, StatusCode::FORBIDDEN);
    assert_eq!(
        call("/internal/v1/metrics", SCRAPER_TOKEN, false).await,
        StatusCode::FORBIDDEN
    );
    // A node is refused before its body is looked at.
    let node = &cell.nodes[0].identity_token;
    assert_eq!(call(REGISTER, node, false).await, StatusCode::FORBIDDEN);
    assert_eq!(call(REGISTER, node, true).await, StatusCode::BAD_REQUEST);
    // A tenant has none, and needs none.
    assert_eq!(call(SANDBOXES, TENANT_TOKEN, false).await, StatusCode::OK);
    // Nobody said how the call came.
    let unsaid = status(&router, NODES, DP_TOKEN, None).await;
    assert_eq!(unsaid, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_cell_that_moves_to_certificates_counts_and_serves() {
    let cell = Cell::new().await;
    let router = replica(&cell, "permissive").await.router();
    let without = status(&router, NODES, DP_TOKEN, Some(over_tls(false))).await;
    assert_eq!(without, StatusCode::OK);
    let address = "127.0.0.1:4000".parse().unwrap();
    let cleartext = status(&router, NODES, DP_TOKEN, Some(HopPeer::cleartext(address))).await;
    assert_eq!(cleartext, StatusCode::OK);
}

#[tokio::test]
async fn a_listener_of_their_own_takes_the_internal_routes_off_the_public_one() {
    let cell = Cell::new().await;
    let public = cell.server.router_of(Served::Public);
    let internal = cell.server.router_of(Served::Internal);
    for (router, path, token, expected) in [
        (&public, SANDBOXES, TENANT_TOKEN, StatusCode::OK),
        (&public, NODES, DP_TOKEN, StatusCode::NOT_FOUND),
        (&internal, NODES, DP_TOKEN, StatusCode::OK),
        (&internal, SANDBOXES, TENANT_TOKEN, StatusCode::NOT_FOUND),
        (
            &internal,
            "/e2b/sandboxes",
            TENANT_TOKEN,
            StatusCode::NOT_FOUND,
        ),
        (&public, "/healthz", TENANT_TOKEN, StatusCode::OK),
        (&internal, "/healthz", TENANT_TOKEN, StatusCode::OK),
    ] {
        assert_eq!(status(router, path, token, None).await, expected, "{path}");
    }
    // The internal listener alone says how much of the cell the replica has heard of.
    let ready = async |router: &axum::Router| {
        let request = axum::http::Request::get("/readyz")
            .body(axum::body::Body::empty())
            .unwrap();
        let answer = tower::ServiceExt::oneshot(router.clone(), request)
            .await
            .unwrap();
        let body = axum::body::to_bytes(answer.into_body(), 4_096)
            .await
            .unwrap();
        String::from_utf8(body.to_vec()).unwrap()
    };
    assert_eq!(ready(&public).await, "ready");
    let said: serde_json::Value = serde_json::from_str(&ready(&internal).await).unwrap();
    assert_eq!(said["state"], "ready");
    assert!(said["nodes_reported"].as_u64() <= said["nodes_admitted"].as_u64());
}
