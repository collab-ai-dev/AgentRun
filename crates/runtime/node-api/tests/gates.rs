#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Who reaches a node's routes, walked over every operation that the contracts give the node: a new
//! operation is in the walk on the day its contract names it.

mod support;

use axum::Router;
use http::StatusCode;
use support::{ADMIN, CONTROL, TENANT_TOKEN, TestNode, call};

/// The operations of a contract whose credential is `credential`, as a method and a path with a value
/// for each parameter. The documents are written in one fixed form, so their lines are enough.
fn operations(contract: &str, credential: &str) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(format!(
        "{}/../../../specs/openapi/{contract}.yaml",
        env!("CARGO_MANIFEST_DIR"),
    ))
    .unwrap();
    let (mut path, mut method) = (String::new(), String::new());
    let mut found = Vec::new();
    for line in text.lines().take_while(|line| *line != "components:") {
        if let Some(at) = line.strip_prefix("  /").and_then(|l| l.strip_suffix(':')) {
            path = filled(&format!("/{at}"));
        } else if let Some(at) = line.strip_prefix("    ").and_then(|l| l.strip_suffix(':'))
            && ["get", "put", "post", "patch", "delete"].contains(&at)
        {
            method = at.to_uppercase();
        } else if line == format!("        - {{{credential}: []}}") {
            found.push((method.clone(), path.clone()));
        }
    }
    found
}

/// `path` with a value for each of its parameters: a port, or an ID of the shape most of them have.
fn filled(path: &str) -> String {
    path.split(['{', '}'])
        .enumerate()
        .map(|(i, part)| match (i % 2, part) {
            (0, literal) => literal,
            (_, "port") => "8080",
            _ => "01900000000070008000000000000001",
        })
        .collect()
}

async fn status(router: &Router, method: &str, path: &str, token: Option<&str>) -> StatusCode {
    let headers = [("idempotency-key", "k-1")];
    let answer = call(router, method, path, token, &headers, None).await;
    if answer.status == StatusCode::UNAUTHORIZED {
        assert_eq!(answer.code(), "unauthenticated", "{method} {path}");
    }
    answer.status
}

/// Every operation of `list` refuses each of `foreign` and lets `own` in.
async fn admits(list: &[(String, String)], own: &str, foreign: &[Option<&str>]) {
    static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();
    let node = TestNode::new();
    let router = node.router_with_metrics(&REGISTRY);
    for (method, path) in list {
        for token in foreign {
            let refused = status(&router, method, path, *token).await;
            assert_eq!(
                refused,
                StatusCode::UNAUTHORIZED,
                "{method} {path} as {token:?}"
            );
        }
        // Let in: it answers about its body, its ID or what the node does not run.
        let answer = status(&router, method, path, Some(own)).await;
        assert!(
            ![
                StatusCode::UNAUTHORIZED,
                StatusCode::FORBIDDEN,
                StatusCode::METHOD_NOT_ALLOWED
            ]
            .contains(&answer),
            "{method} {path} as its own caller: {answer}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_control_route_lets_in_the_cell_and_nobody_else() {
    let list = operations("internal", "nodeControl");
    assert!(list.len() > 40, "{} operations", list.len());
    let foreign = [None, Some("no-such-token"), Some(ADMIN), Some(TENANT_TOKEN)];
    admits(&list, CONTROL, &foreign).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_public_route_lets_in_a_tenant_and_nobody_else() {
    let list = operations("public", "tenantBearer");
    assert!(list.len() > 40, "{} operations", list.len());
    let foreign = [None, Some("no-such-token"), Some(ADMIN), Some(CONTROL)];
    admits(&list, TENANT_TOKEN, &foreign).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_operator_s_route_lets_in_the_admin_and_nobody_else() {
    let list: Vec<(String, String)> = [
        ("GET", "/v1/info"),
        ("GET", "/v1/network"),
        ("POST", "/v1/drain"),
        ("DELETE", "/v1/drain"),
        ("PUT", "/v1/templates/base"),
        ("POST", "/v1/templates/base/startup"),
    ]
    .map(|(method, path)| (method.to_owned(), path.to_owned()))
    .to_vec();
    let foreign = [
        None,
        Some("no-such-token"),
        Some(CONTROL),
        Some(TENANT_TOKEN),
    ];
    admits(&list, ADMIN, &foreign).await;
}
