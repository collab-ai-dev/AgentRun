#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The node admin routes and the health routes.

mod support;

use agentrun_node::{DrainProgress, FenceReason};
use http::StatusCode;
use serde_json::json;
use support::{ADMIN, CONTROL, TestNode, call};

#[tokio::test(flavor = "multi_thread")]
async fn the_drain_is_held_and_ended_and_running_sandboxes_stay() {
    let node = TestNode::new();
    let sandbox = node.create();
    let router = node.router();
    let held = call(&router, "POST", "/v1/drain", Some(ADMIN), &[], None).await;
    assert_eq!(held.status, StatusCode::OK, "{:#}", held.body);
    assert_eq!(held.body["draining"], true);
    assert_eq!(held.body["drain_progress"], "draining");
    assert!(node.engine().fence().has(FenceReason::Drain));
    assert_eq!(node.engine().drain_progress(), DrainProgress::Draining);
    assert!(node.engine().get(sandbox).unwrap().execution_id().is_some());

    let info = call(&router, "GET", "/v1/info", Some(ADMIN), &[], None).await;
    assert_eq!(info.status, StatusCode::OK);
    assert_eq!(info.body["draining"], true);
    assert_eq!(info.body["version"], "0.1.0-test");
    assert!(info.body["backends"]["simulated"].is_array());
    assert!(info.body["host"]["page_size"].is_u64());

    let ended = call(&router, "DELETE", "/v1/drain", Some(ADMIN), &[], None).await;
    assert_eq!(ended.status, StatusCode::OK);
    assert_eq!(ended.body["draining"], false);
    assert_eq!(ended.body["drain_progress"], "open");
    assert!(!node.engine().fence().has(FenceReason::Drain));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drained_node_refuses_new_admissions() {
    let node = TestNode::new();
    let router = node.router();
    call(&router, "POST", "/v1/drain", Some(ADMIN), &[], None).await;
    let refused = node.engine().create(node.boot_request(
        agentrun_identity::SandboxId::standalone_create(support::tenant(), node.tag()),
    ));
    assert!(refused.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_admin_token_guards_the_admin_routes_only() {
    let node = TestNode::new();
    let router = node.router();
    for token in [None, Some(CONTROL), Some("wrong")] {
        let answer = call(&router, "GET", "/v1/info", token, &[], None).await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{token:?}");
        assert_eq!(answer.code(), "unauthenticated");
    }
    let live = call(&router, "GET", "/livez", None, &[], None).await;
    assert_eq!(live.status, StatusCode::OK);
    assert_eq!(live.body["phase"], "serving");
    let ready = call(&router, "GET", "/readyz", None, &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.body["traffic_degraded"], false);
    assert_eq!(ready.body["fence_reasons"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn readyz_carries_the_fence_reasons_without_changing_its_status() {
    let node = TestNode::new();
    let router = node.router();
    call(&router, "POST", "/v1/drain", Some(ADMIN), &[], None).await;
    let ready = call(&router, "GET", "/readyz", None, &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.body["fence_reasons"], json!(["drain"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn livez_fails_once_the_engine_stopped() {
    let node = TestNode::new();
    node.engine().halt();
    let router = node.router();
    let live = call(&router, "GET", "/livez", None, &[], None).await;
    assert_eq!(live.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(live.body["phase"], "stopping");
    let info = call(&router, "GET", "/v1/info", Some(ADMIN), &[], None).await;
    assert_eq!(info.status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_registration_checks_its_body_and_the_startup_route_answers_unsupported() {
    let node = TestNode::new();
    let router = node.router();
    for body in [
        json!({"backend": "simulated", "rootfs": {"path": "/x"}, "unknown": 1}),
        json!({"backend": "simulated", "rootfs": {"path": "relative"}}),
        json!({"backend": "elsewhere", "rootfs": {"path": "/x"}}),
    ] {
        let register = call(
            &router,
            "PUT",
            "/v1/templates/base",
            Some(ADMIN),
            &[],
            Some(body),
        )
        .await;
        assert_eq!(
            register.status,
            StatusCode::BAD_REQUEST,
            "{:#}",
            register.body
        );
        assert_eq!(register.code(), "invalid_request");
    }
    let startup = call(
        &router,
        "POST",
        "/v1/templates/base/startup",
        Some(ADMIN),
        &[],
        None,
    )
    .await;
    assert_eq!(startup.status, StatusCode::BAD_REQUEST);
    assert_eq!(startup.code(), "unsupported_combination");
}
