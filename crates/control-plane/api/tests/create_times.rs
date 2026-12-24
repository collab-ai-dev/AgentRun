//! What a replica counts of its creates. The families are the process's, so this binary holds one
//! test and no other moves them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_cp_api::times::{CREATE_METRICS, CreateEnd, CreateStep, Served, WarmTake};
use axum::http::{Method, StatusCode};
use serde_json::json;
use support::*;

fn ended(end: CreateEnd) -> u64 {
    CREATE_METRICS.creates_total.get(end)
}

#[tokio::test]
async fn each_create_is_counted_once_by_how_it_ended() {
    let cell = Cell::new().await;
    let boot = json!({"source": {"kind": "boot", "template": "base"}});
    let create = async |body| {
        cell.call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(body),
        )
        .await
        .status
    };

    assert_eq!(create(boot.clone()).await, StatusCode::CREATED);
    assert_eq!(ended(CreateEnd::Created), 1);
    let served = |from: Served| CREATE_METRICS.create_seconds.count_of(from);
    assert_eq!((served(Served::Template), served(Served::None)), (1, 0));
    let step = |step: CreateStep| CREATE_METRICS.create_step_seconds.count_of(step);
    assert_eq!((step(CreateStep::Place), step(CreateStep::Take)), (1, 0));
    // The tenant keeps no stock.
    assert_eq!(CREATE_METRICS.warm_takes_total.get(WarmTake::NoProfile), 1);

    let unknown = json!({"source": {"kind": "restore", "from": {"kind": "startup"},
        "template": "tenant01/nothing"}});
    assert_eq!(create(unknown).await, StatusCode::NOT_FOUND);
    assert_eq!(ended(CreateEnd::Denied), 1);
    // It came no further than its template.
    assert_eq!(step(CreateStep::Place), 1);

    // A caller that leaves while its create waits.
    cell.placer.push(Script::Wait);
    let left = tokio::time::timeout(Duration::from_millis(50), create(boot)).await;
    assert!(left.is_err());
    assert_eq!(ended(CreateEnd::Cancelled), 1);
    assert_eq!((served(Served::Template), served(Served::None)), (1, 2));
    assert_eq!(ended(CreateEnd::Created), 1);
}
