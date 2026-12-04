#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The node-control body vectors through the routes that take them: a valid body is served, an
//! invalid one answers `invalid_request` before anything runs.

mod support;

use http::StatusCode;
use serde_json::Value;
use support::{CONTROL, TestNode, call};

fn vectors(name: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../../fixtures/vectors/node-control/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The route of a request type the node serves.
fn route(model: &str) -> Option<&'static str> {
    match model {
        "NodeWarmKillRequest" => Some("/internal/v1/warm:kill"),
        "NodeWarmListRequest" => Some("/internal/v1/warm:list"),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn valid_bodies_are_served_and_invalid_ones_refused() {
    let node = TestNode::new();
    let router = node.router();
    let mut served = 0;
    for vector in vectors("bodies.valid.json") {
        let Some(path) = route(vector["type"].as_str().unwrap()) else {
            continue;
        };
        let answer = call(
            &router,
            "POST",
            path,
            Some(CONTROL),
            &[],
            Some(vector["body"].clone()),
        )
        .await;
        assert_eq!(
            answer.status,
            StatusCode::OK,
            "{}: {:#}",
            vector["name"],
            answer.body
        );
        served += 1;
    }
    let mut refused = 0;
    for vector in vectors("bodies.invalid.json") {
        let Some(path) = route(vector["type"].as_str().unwrap()) else {
            continue;
        };
        let answer = call(
            &router,
            "POST",
            path,
            Some(CONTROL),
            &[],
            Some(vector["body"].clone()),
        )
        .await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", vector["name"]);
        assert_eq!(answer.code(), "invalid_request", "{}", vector["name"]);
        refused += 1;
    }
    assert!(
        served >= 2 && refused >= 3,
        "{served} served, {refused} refused"
    );
}
