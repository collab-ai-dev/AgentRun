//! Each request of a tenant is counted by its route and the code of its answer.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_api::requests::{End, REQUESTS, Route};
use agentrun_cp_api::routes::gate::PUBLIC;
use agentrun_cp_e2b::E2bRoute;
use agentrun_error::PublicCode;
use axum::http::{Method, StatusCode};
use serde_json::json;
use support::*;

fn route(name: &str) -> Route {
    Route::Public(PUBLIC.iter().position(|row| row.name == name).unwrap())
}

/// The series are the process's, so this file has one test.
#[tokio::test]
async fn a_request_is_counted_by_its_route_and_its_code() {
    let cell = Cell::new().await;
    let sandbox = cell.create().await;
    let refused = |code| End::Refused(code);
    let of = |id: &str| format!("/v1/sandboxes/{id}");
    let none = "sbx-none";
    let calls = [
        (
            Method::GET,
            of(&sandbox.to_string()),
            "getSandbox",
            End::Served,
        ),
        (
            Method::HEAD,
            of(&sandbox.to_string()),
            "getSandbox",
            End::Served,
        ),
        (
            Method::GET,
            of(none),
            "getSandbox",
            refused(PublicCode::NotFound),
        ),
        (
            Method::POST,
            of(&format!("{sandbox}:resize")),
            "resizeSandbox",
            refused(PublicCode::InvalidRequest),
        ),
    ];
    for (method, path, name, end) in calls {
        let before = REQUESTS.get(route(name), end);
        cell.call(method, &path, Some(TENANT_TOKEN), None).await;
        assert_eq!(REQUESTS.get(route(name), end), before + 1, "{path} {end:?}");
    }
    // A caller nobody knows still names its route.
    let unknown = refused(PublicCode::Unauthenticated);
    let answer = cell.call(Method::GET, "/v1/toolkits", None, None).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    assert_eq!(REQUESTS.get(route("listToolkits"), unknown), 1);
    // A verb nobody serves names none.
    let missing = refused(PublicCode::NotFound);
    let path = of(&format!("{sandbox}:explode"));
    cell.call(Method::POST, &path, Some(TENANT_TOKEN), Some(json!({})))
        .await;
    assert_eq!(REQUESTS.get(Route::Unknown, missing), 1);
    // The facade's calls have names of their own.
    let answer = cell
        .call(Method::GET, "/e2b/v2/sandboxes", None, None)
        .await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    let listed = Route::Facade(E2bRoute::List);
    assert_eq!(REQUESTS.get(listed, unknown), 1);
}
