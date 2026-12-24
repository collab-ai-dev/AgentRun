#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What the store API does before a handler runs, walked over every route of its table: who is
//! admitted, what a body and a query may be, and what a broken name in a path meets.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use agentrun_cp_store::CallBounds;
use agentrun_cp_store::http::{AccessRole, ROUTES, Route, Size};
use axum::body::Body;
use axum::http::{Method, Request, Version};
use support::*;
use tower::ServiceExt;

const ROLES: [(AccessRole, &str); 4] = [
    (AccessRole::ApiServer, API),
    (AccessRole::AdminWorker, ADMIN),
    (AccessRole::Collector, COLLECTOR),
    (AccessRole::Scraper, SCRAPER),
];

/// The path of a route with `value` for each of its parameters.
fn filled(route: &Route, value: &str) -> String {
    let mut path = String::new();
    for (i, part) in route.path.split(['{', '}']).enumerate() {
        path.push_str(if i % 2 == 0 { part } else { value });
    }
    match route.verb {
        Some(verb) => format!("{path}:{verb}"),
        None => path,
    }
}

fn method(route: &Route) -> Method {
    route.method.parse().unwrap()
}

/// The token of a role the route admits.
fn admitted(route: &Route) -> &'static str {
    let role = ROLES.iter().find(|(role, _)| route.roles.contains(role));
    role.unwrap().1
}

/// The operations of the internal contract, a method and a path with its verb, and their callers.
fn contract() -> BTreeMap<(String, String), BTreeSet<String>> {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../specs/openapi/internal.yaml"
    );
    let text = std::fs::read_to_string(file).unwrap();
    let mut found = BTreeMap::new();
    let (mut path, mut last) = ("", None);
    for line in text.lines().take_while(|line| *line != "components:") {
        if let Some(at) = line.strip_prefix("  /") {
            path = at.trim_end_matches(':');
        }
        for method in ["get", "put", "post", "patch", "delete"] {
            if line == format!("    {method}:") {
                last = Some((method.to_uppercase(), format!("/{path}")));
            }
        }
        if let Some(callers) = line.strip_prefix("      x-agentrun-callers: [") {
            let callers = callers.trim_end_matches(']').split(", ");
            let callers = callers.map(str::to_owned).collect();
            found.insert(last.take().unwrap(), callers);
        }
    }
    found
}

/// The contract's name of a role.
fn named(role: AccessRole) -> &'static str {
    match role {
        AccessRole::ApiServer => "api_server",
        AccessRole::AdminWorker => "admin_worker",
        AccessRole::Collector => "collector",
        AccessRole::Scraper => "scraper",
    }
}

#[test]
fn every_route_is_an_operation_of_the_contract_and_admits_the_callers_it_names() {
    let contract = contract();
    assert!(contract.len() > 100, "{}", contract.len());
    for route in ROUTES {
        let path = match route.verb {
            Some(verb) => format!("{}:{verb}", route.path),
            None => route.path.to_owned(),
        };
        let operation = (route.method.to_owned(), path);
        let stated = contract.get(&operation);
        let stated = stated.unwrap_or_else(|| panic!("{operation:?} is no operation"));
        let admitted: BTreeSet<String> = route.roles.iter().map(|r| named(*r).into()).collect();
        assert_eq!(&admitted, stated, "{operation:?}");
    }
    let names: BTreeSet<&str> = ROUTES.iter().map(|route| route.name).collect();
    assert_eq!(names.len(), ROUTES.len(), "two routes share a name");
}

#[tokio::test]
async fn each_role_reaches_its_routes_and_no_other() {
    let h = Harness::new();
    for route in ROUTES {
        let path = filled(route, "x");
        for token in [None, Some("a-token-of-no-role-at-all")] {
            let reply = h.call(method(route), &path, token, None).await;
            reply.refused(401, "unauthenticated");
        }
        for (role, token) in ROLES {
            // The name of a tenure says whose it is.
            let own = match role {
                AccessRole::Collector => "collector:x",
                _ => "x",
            };
            let path = filled(route, own);
            let reply = h.call(method(route), &path, Some(token), None).await;
            let refused = reply.status.as_u16() == 403;
            let may = route.roles.contains(&role);
            assert_eq!(
                refused, !may,
                "{role:?} {} {path}: {}",
                route.method, reply.body
            );
        }
    }
}

/// Sends a request whose body never ends, on HTTP/1.
async fn endless(h: &Harness, route: &Route, token: Option<&str>) -> axum::response::Response {
    let body = futures_util::stream::pending::<Result<Vec<u8>, std::io::Error>>();
    let mut request = Request::builder()
        .version(Version::HTTP_11)
        .method(method(route))
        .uri(filled(route, "x"));
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request.body(Body::from_stream(body)).unwrap();
    h.app.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn a_caller_that_is_not_admitted_sends_no_body() {
    let h = Harness::new();
    for route in ROUTES.iter().filter(|route| route.body != Size::Nothing) {
        for (token, status) in [(None, 401), (Some(SCRAPER), 403)] {
            let answer = endless(&h, route, token).await;
            assert_eq!(answer.status().as_u16(), status, "{}", route.name);
            assert_eq!(answer.headers()["connection"], "close", "{}", route.name);
        }
    }
}

#[tokio::test]
async fn a_body_longer_than_its_route_takes_is_refused_before_it_is_read() {
    let h = Harness::new();
    for route in ROUTES.iter().filter(|route| route.body != Size::Nothing) {
        let request = Request::builder()
            .method(method(route))
            .uri(filled(route, "x"))
            .header("authorization", format!("Bearer {}", admitted(route)))
            .header("content-length", (route.body.bytes() + 1).to_string())
            .body(Body::empty())
            .unwrap();
        let answer = h.app.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status().as_u16(), 413, "{}", route.name);
    }
    // One that does not state its length is read as far as its route takes.
    let chunks = (0..5).map(|_| Ok::<_, std::io::Error>(vec![b' '; 1 << 14]));
    let chunks = futures_util::stream::iter(chunks);
    let request = Request::builder()
        .method(Method::POST)
        .uri("/internal/v1/tenants")
        .header("authorization", format!("Bearer {API}"))
        .body(Body::from_stream(chunks))
        .unwrap();
    let answer = h.app.clone().oneshot(request).await.unwrap();
    assert_eq!(answer.status().as_u16(), 413);
}

#[tokio::test]
async fn a_parameter_the_route_does_not_know_and_a_limit_out_of_bounds_are_refused() {
    let h = Harness::new();
    let paged = [
        ("/internal/v1/nodes/watch?", ADMIN),
        ("/internal/v1/operations/pending?", ADMIN),
        ("/internal/v1/operations/expired?before=1&", ADMIN),
        ("/internal/v1/anchors/pending?", ADMIN),
        ("/internal/v1/anchors/archived?tenant_id=tenant01&", API),
        ("/internal/v1/handoffs?", ADMIN),
        ("/internal/v1/node-evacuations?", ADMIN),
        ("/internal/v1/node-notices?", ADMIN),
        ("/internal/v1/templates?owner=tenant01&", API),
        ("/internal/v1/template-catalog?", API),
    ];
    for (path, token) in paged {
        for (limit, status) in [(0, 400), (1, 200), (1_024, 200), (1_025, 400), (-1, 400)] {
            let reply = h.get(&format!("{path}limit={limit}"), token).await;
            assert_eq!(
                reply.status.as_u16(),
                status,
                "{path} {limit}: {}",
                reply.body
            );
        }
    }
    for route in ROUTES.iter().filter(|route| route.method == "GET") {
        if route.name == "metrics" {
            continue;
        }
        let path = format!("{}?limitt=1", filled(route, "x"));
        let reply = h.get(&path, admitted(route)).await;
        reply.refused(400, "invalid_request");
    }
    // A database that takes no NUL character refuses it as the caller's, not as a fault of its own.
    let nul = h
        .get("/internal/v1/templates/tenant01/base?reader=a%00", API)
        .await;
    assert!(nul.status.as_u16() < 500, "{}", nul.body);
    // A read for a tenant names it: one that forgot it would read as the service.
    for path in [
        "/internal/v1/templates/tenant01/base",
        "/internal/v1/templates/tenant01/base/versions",
        "/internal/v1/artifacts/art1-tenant01-0190f0e87c1a80008000000000000001",
    ] {
        h.get(path, API).await.refused(400, "invalid_request");
    }
    let snapshot = "/internal/v1/artifacts/art1-tenant01-0190f0e87c1a80008000000000000001";
    let deleted = h.delete(snapshot, API).await;
    deleted.refused(400, "invalid_request");
}

#[tokio::test]
async fn a_broken_name_in_a_path_is_the_callers_fault() {
    let h = Harness::new();
    let long = "a".repeat(10 * 1_024);
    let broken = ["%2F", "%3F", "%23", "%00", "..", "%FF", "X%20Y", &long];
    for route in ROUTES.iter().filter(|route| route.path.contains('{')) {
        for value in broken {
            let path = filled(route, value);
            let body = (route.body != Size::Nothing).then(|| serde_json::json!({}));
            let reply = h
                .call(method(route), &path, Some(admitted(route)), body)
                .await;
            let status = reply.status.as_u16();
            let few: String = value.chars().take(8).collect();
            assert!(
                status < 500,
                "{} {few}: {status} {}",
                route.name,
                reply.body
            );
        }
    }
}

#[tokio::test]
async fn a_method_or_a_verb_nobody_serves_answers_the_internal_error_body() {
    let h = Harness::new();
    let put = h.call(Method::PUT, "/internal/v1/tenants", Some(API), None);
    put.await.refused(405, "invalid_request");
    let verb = "/internal/v1/artifacts/art1-tenant01-0190f0e87c1a80008000000000000001:melt";
    let melt = h.call(Method::POST, verb, Some(ADMIN), None);
    melt.await.refused(404, "not_found");
    let unknown = h.call(Method::POST, verb, None, None);
    unknown.await.refused(401, "unauthenticated");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_full_store_still_answers_its_probes_and_shows_its_load() {
    let h = Harness::with_bounds(CallBounds {
        call_threads: 1,
        call_queue: 1,
    });
    let (release, held) = std::sync::mpsc::channel::<()>();
    let held = parking_lot::Mutex::new(held);
    let store = h.store.clone();
    let running = tokio::spawn(async move {
        store
            .read(move |_| {
                let _ = held.lock().recv();
                Ok(())
            })
            .await
    });
    let gauge = |name: &str, text: &str| -> i64 {
        let line = text.lines().find(|line| line.starts_with(name)).unwrap();
        line.rsplit(' ').next().unwrap().parse().unwrap()
    };
    let scrape = async || {
        let reply = h.get("/internal/v1/metrics", SCRAPER).await;
        reply.expect(200).as_str().unwrap().to_owned()
    };
    while gauge("agentrun_control_store_calls_running ", &scrape().await) < 1 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let store = h.store.clone();
    let waiting = tokio::spawn(async move { store.read(|_| Ok(())).await });
    while gauge("agentrun_control_store_calls_waiting ", &scrape().await) < 1 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    let counted = "agentrun_control_store_calls_total{outcome=\"overloaded\"} ";
    let before = gauge(counted, &scrape().await);
    let refused = h.get("/internal/v1/tenants/policies/snapshot", API).await;
    refused.refused(503, "internal");
    assert_eq!(refused.headers["retry-after"], "1");
    assert_eq!(gauge(counted, &scrape().await), before + 1);
    let health = h.call(Method::GET, "/healthz", None, None).await;
    assert_eq!(health.status.as_u16(), 200);
    release.send(()).unwrap();
    running.await.unwrap().unwrap();
    waiting.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_store_is_ready_once_its_database_answered() {
    let h = Harness::new();
    let ready = async || {
        let reply = h.call(Method::GET, "/readyz", None, None).await;
        reply.status.as_u16()
    };
    assert_eq!(ready().await, 503);
    let watch = tokio::spawn(h.store.clone().watch_database());
    while ready().await != 200 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    watch.abort();
}
