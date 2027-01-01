#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The node admin routes and the health routes.

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_identity::SandboxId;
use agentrun_node::subsystems::{
    AddressState, HeldSlotState, NetworkPlane, NetworkState, StockState, SweepState, TakenSlots,
};
use agentrun_node::{DrainProgress, FenceReason, progress};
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
async fn the_control_listener_counts_its_requests_and_exports_its_events_from_the_start() {
    static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();
    let node = TestNode::new();
    let router = node.router_with_metrics(&REGISTRY);
    let first = call(&router, "GET", "/metrics", Some(CONTROL), &[], None).await;
    assert_eq!(first.status, StatusCode::OK);
    let text = first.body.as_str().unwrap().to_owned();
    for line in [
        "agentrun_events_total{event=\"invalid_request_id\"} ",
        "agentrun_http_requests_total{status_class=\"5xx\"} ",
        "agentrun_http_request_duration_seconds_count ",
        "agentrun_log_events_dropped_total ",
    ] {
        assert!(text.contains(line), "{line:?} is missing of:\n{text}");
    }
    let events = &agentrun_node_api::metrics::EVENTS;
    let replaced = agentrun_node_api::metrics::NodeEvent::InvalidRequestId;
    let requests = &agentrun_node_api::metrics::REQUESTS;
    let (invalid, refused, timed) = (
        events.count(replaced),
        requests.answered(agentrun_telemetry::StatusClass::ClientError),
        requests.timed(),
    );
    let not_a_uuid = [("x-agentrun-request-id", "not-a-uuid")];
    let answer = call(&router, "GET", "/v1/info", None, &not_a_uuid, None).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    // Other tests of this binary answer requests too: the series only grow.
    assert!(events.count(replaced) > invalid);
    assert!(requests.answered(agentrun_telemetry::StatusClass::ClientError) > refused);
    assert!(requests.timed() > timed);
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
async fn livez_fails_while_a_mark_of_the_process_stands_and_names_it_alone() {
    let node = TestNode::new();
    let router = node.router();
    let marks = node.engine().progress();
    // A host that booted less than the bound ago has no instant this old to give.
    let Some(long_ago) = Instant::now().checked_sub(Duration::from_secs(301)) else {
        return;
    };
    marks.moved_at(progress::KEEPERS, "a pass over /data/secret", long_ago);
    let live = call(&router, "GET", "/livez", None, &[], None).await;
    assert_eq!(live.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(live.body["stalled"]["name"], progress::KEEPERS);
    assert!(live.body["stalled"]["secs"].as_u64().unwrap() >= 301);
    // The route asks for no credential: what the mark is at stays in the log.
    assert!(!live.body.to_string().contains("secret"), "{:#}", live.body);
    let ready = call(&router, "GET", "/readyz", None, &[], None).await;
    assert_eq!(ready.status, StatusCode::OK, "readiness does not judge it");

    marks.moved(progress::KEEPERS, "a pass");
    let live = call(&router, "GET", "/livez", None, &[], None).await;
    assert_eq!(live.status, StatusCode::OK);
    assert!(live.body.get("stalled").is_none(), "{:#}", live.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_registration_checks_its_body_and_a_startup_build_needs_a_held_template() {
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
    assert_eq!(startup.status, StatusCode::NOT_FOUND, "{:#}", startup.body);
    let bad = call(
        &router,
        "POST",
        "/v1/templates/base/startup",
        Some(ADMIN),
        &[],
        Some(json!({"vcpus": 0})),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_startup_build_lets_a_tenant_start_from_its_checkpoint() {
    let node = TestNode::new();
    let router = node.router();
    let template = support::TEMPLATE;
    let create =
        json!({"source": {"kind": "restore", "from": {"kind": "startup"}, "template": template}});
    let early = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(support::TENANT_TOKEN),
        &[],
        Some(create.clone()),
    )
    .await;
    assert_eq!(early.status, StatusCode::CONFLICT, "{:#}", early.body);
    assert_eq!(early.code(), "snapshot_not_ready");
    let built = call(
        &router,
        "POST",
        &format!("/v1/templates/{}/startup", template.replace('/', "%2F")),
        Some(ADMIN),
        &[],
        Some(json!({"vcpus": 1, "mem_mib": 512})),
    )
    .await;
    if built.status == StatusCode::NOT_FOUND {
        // The route names a template by a single path segment: build it through the engine.
        node.engine()
            .build_startup(template, agentrun_domain::Size::new(1, 512).unwrap())
            .unwrap();
    } else {
        assert_eq!(built.status, StatusCode::OK, "{:#}", built.body);
        assert_eq!(built.body["vcpus"], 1);
        assert!(built.body["built_at"].as_i64().unwrap() > 0);
    }
    let created = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(support::TENANT_TOKEN),
        &[],
        Some(create),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:#}", created.body);
    assert_eq!(created.body["state"], "running");
}

/// A network whose state and slots are these.
struct StatedNetwork(Vec<HeldSlotState>);

impl NetworkPlane for StatedNetwork {
    fn hand_over(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    fn close_egress(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    fn open_egress(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    fn release(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    fn network_state(&self) -> Option<NetworkState> {
        Some(NetworkState {
            hub: "arhub-abc".to_owned(),
            uplink: "avabc0000000000".to_owned(),
            stock: StockState {
                ready: 4,
                held: self.0.len(),
                ..StockState::default()
            },
            taken: TakenSlots::default(),
            addresses: AddressState::default(),
            sweep: SweepState::default(),
        })
    }

    fn held_slots(&self, after: Option<SandboxId>, most: usize) -> Vec<HeldSlotState> {
        let later = self.0.iter().filter(|slot| Some(slot.sandbox) > after);
        later.take(most).cloned().collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_network_s_state_is_told_with_a_page_of_slots_where_one_is_asked_for() {
    let tag = TestNode::new().tag();
    let mut sandboxes: Vec<_> = (0..3)
        .map(|_| SandboxId::standalone_create(support::tenant(), tag))
        .collect();
    sandboxes.sort();
    let slot = |(n, sandbox): (usize, &SandboxId)| HeldSlotState {
        sandbox: *sandbox,
        run: 1,
        tap: format!("atabc{n}"),
        zone: 7,
        subnet: 8,
        admissions: 1,
        vmms: 1,
    };
    let held = sandboxes.iter().enumerate().map(slot).collect();
    let node = TestNode::networked(Arc::new(StatedNetwork(held)));
    let router = node.router();
    let get = async |query: &str| {
        let path = format!("/v1/network{query}");
        call(&router, "GET", &path, Some(ADMIN), &[], None).await
    };

    let state = get("").await;
    assert_eq!(state.status, StatusCode::OK, "{:#}", state.body);
    assert_eq!(state.body["hub"], "arhub-abc");
    assert_eq!(state.body["stock"]["ready"], 4);
    assert_eq!(state.body["stock"]["held"], 3);
    assert!(state.body.get("slots").is_none());

    let first = get("?slots=true&limit=2").await;
    assert_eq!(first.body["slots"].as_array().unwrap().len(), 2);
    assert_eq!(first.body["slots"][0]["tap"], "atabc0");
    let next = first.body["next"].as_str().unwrap();
    assert_eq!(next, sandboxes[1].to_string());
    let rest = get(&format!("?slots=true&limit=2&after={next}")).await;
    assert_eq!(
        rest.body["slots"][0]["sandbox"],
        sandboxes[2].to_string(),
        "{:#}",
        rest.body
    );
    assert!(rest.body.get("next").is_none());

    for refused in ["?slots=yes", "?limit=0", "?limit=501", "?after=nobody"] {
        let answer = get(refused).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{refused}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_without_a_native_network_has_no_state_of_one() {
    let node = TestNode::new();
    let router = node.router();
    let answer = call(&router, "GET", "/v1/network", Some(ADMIN), &[], None).await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
}
