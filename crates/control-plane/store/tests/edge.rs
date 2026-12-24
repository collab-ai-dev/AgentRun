#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The edge of the store API: the event and request series every service process exports.

mod support;

use axum::http::Method;
use support::*;

#[tokio::test]
async fn the_store_counts_its_requests_and_exports_its_events_from_the_start() {
    let h = Harness::new();
    let scrape = h.get("/internal/v1/metrics", SCRAPER).await;
    scrape.expect(200);
    let text = scrape.body.as_str().unwrap();
    for line in [
        "agentrun_events_total{event=\"invalid_request_id\"} ",
        "agentrun_http_requests_total{status_class=\"5xx\"} ",
        "agentrun_http_request_duration_seconds_count ",
        "agentrun_log_events_dropped_total ",
    ] {
        assert!(text.contains(line), "{line:?} is missing of:\n{text}");
    }
    let requests = &agentrun_cp_store::metrics::REQUESTS;
    let (refused, timed) = (
        requests.answered(agentrun_telemetry::StatusClass::ClientError),
        requests.timed(),
    );
    h.call(Method::GET, "/internal/v1/nodes/snapshot", None, None)
        .await
        .refused(401, "unauthenticated");
    // Other tests of this binary answer requests too: the series only grow.
    assert!(requests.answered(agentrun_telemetry::StatusClass::ClientError) > refused);
    assert!(requests.timed() > timed);
}

#[tokio::test]
async fn an_answer_carries_its_request_s_id_and_a_refusal_names_it() {
    let h = Harness::new();
    let id = "0195a8a0-0000-7000-8000-000000000001";
    let request = axum::http::Request::builder()
        .method(Method::GET)
        .uri("/internal/v1/nodes/snapshot")
        .header("x-agentrun-request-id", id)
        .body(axum::body::Body::empty())
        .unwrap();
    let response = tower::ServiceExt::oneshot(h.app.clone(), request)
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 401);
    let echoed = response
        .headers()
        .get("x-agentrun-request-id")
        .and_then(|value| value.to_str().ok())
        .map(|text| text.replace('-', ""));
    assert_eq!(echoed.as_deref(), Some(id.replace('-', "").as_str()));
    let bytes = http_body_util::BodyExt::collect(response.into_body())
        .await
        .unwrap()
        .to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        body["request_id"]
            .as_str()
            .map(|text| text.replace('-', "")),
        Some(id.replace('-', ""))
    );
}

#[tokio::test]
async fn a_request_that_names_no_id_is_given_one() {
    let h = Harness::new();
    let mut given = Vec::new();
    for _ in 0..2 {
        let refused = h
            .call(Method::GET, "/internal/v1/metrics", None, None)
            .await;
        refused.refused(401, "unauthenticated");
        let header = refused.headers["x-agentrun-request-id"].to_str().unwrap();
        let of = |id: &str| id.replace('-', "");
        assert_eq!(of(header), of(refused.body["request_id"].as_str().unwrap()));
        assert_eq!(of(header).len(), 32);
        given.push(header.to_owned());
    }
    assert_ne!(given[0], given[1]);
}
