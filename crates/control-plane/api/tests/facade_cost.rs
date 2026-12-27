//! What a call costs an API server through the E2B facade, beside the native call that does the
//! same: both from the request's bytes to the answer's, over one store and two nodes in this
//! process. A measurement; the ordinary run only sees that each call is served.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Instant;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

/// The sandboxes that a list answers.
const LISTED: usize = 100;

/// One of the two ways to ask for the same.
struct Way {
    method: Method,
    path: String,
    native: bool,
    body: Option<Value>,
}

impl Way {
    fn native(method: Method, path: String, body: Option<Value>) -> Self {
        Self {
            method,
            path,
            native: true,
            body,
        }
    }

    fn facade(method: Method, path: &str, body: Option<Value>) -> Self {
        Self {
            method,
            path: format!("/e2b{path}"),
            native: false,
            body,
        }
    }

    /// The microseconds of the call, which is the `n`th of the run.
    async fn took(&self, cell: &Cell, n: usize) -> f64 {
        let key = format!("call-{n}");
        let (token, header) = if self.native {
            (Some(TENANT_TOKEN), ("idempotency-key", key.as_str()))
        } else {
            (None, ("x-api-key", E2B_KEY))
        };
        // Of the native calls only the change of a sandbox takes a key.
        let headers = [header];
        let headers = if self.native && self.method != Method::PATCH {
            &[][..]
        } else {
            &headers[..]
        };
        let began = Instant::now();
        let reply = cell
            .call_with(
                self.method.clone(),
                &self.path,
                token,
                self.body.clone(),
                headers,
            )
            .await;
        let took = began.elapsed().as_secs_f64() * 1e6;
        assert!(
            reply.status.is_success(),
            "{} {}: {}",
            self.method,
            self.path,
            reply.body
        );
        took
    }
}

/// The median and the 99th percentile of each way over `rounds` pairs. The two go first in turn, so
/// that what drifts favours neither.
async fn pairs(
    cell: &Cell,
    rounds: usize,
    of: impl Fn(usize, bool) -> Way,
    seen: &mut usize,
) -> [(f64, f64); 2] {
    let mut took = [Vec::new(), Vec::new()];
    let warm = rounds / 10;
    for round in 0..rounds + warm {
        for native in [round % 2 == 0, round % 2 != 0] {
            *seen += 1;
            let one = of(*seen, native).took(cell, *seen).await;
            if round >= warm {
                took[usize::from(!native)].push(one);
            }
        }
    }
    took.map(|mut took| {
        took.sort_by(f64::total_cmp);
        (took[took.len() / 2], took[took.len() * 99 / 100])
    })
}

/// Each call by its name, with the figures of the native way and of the facade.
async fn figures(rounds: usize) -> Vec<(&'static str, [(f64, f64); 2])> {
    let cell = Cell::new().await;
    let envd = json!({"start": {
        "argv": ["/bin/serve"], "env": {}, "envd": true,
        "readiness": {
            "probe": {"kind": "exec", "argv": ["true"]}, "period_ms": 100, "timeout_secs": 30
        }
    }});
    register_template_of(&cell.store, cell.tenant(), "python", 1, envd).await;
    let variables: Value = (0..20)
        .map(|n| (format!("NAME_{n}"), json!(format!("value {n}"))))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let create = |n: usize, native: bool| {
        // Each differs from every other, so none is a repeat.
        let ttl = 300 + n % 1_000;
        if native {
            let body = json!({
                "source": {"kind": "boot", "template": format!("{}/python", cell.tenant())},
                "lifecycle": {"ttl_secs": ttl},
                "env": variables,
            });
            Way::native(Method::POST, "/v1/sandboxes".to_owned(), Some(body))
        } else {
            let body = json!({"templateID": "python", "timeout": ttl, "envVars": variables});
            Way::facade(Method::POST, "/v2/sandboxes", Some(body))
        }
    };
    let mut seen = 0;
    let mut id = String::new();
    for _ in 0..LISTED {
        seen += 1;
        let Way { path, body, .. } = create(seen, false);
        let key = [("x-api-key", E2B_KEY)];
        let made = cell.call_with(Method::POST, &path, None, body, &key).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        id = made.body["sandboxID"].as_str().unwrap().to_owned();
    }
    let get = |_: usize, native: bool| {
        if native {
            Way::native(Method::GET, format!("/v1/sandboxes/{id}"), None)
        } else {
            Way::facade(Method::GET, &format!("/sandboxes/{id}"), None)
        }
    };
    let list = |_: usize, native: bool| {
        if native {
            Way::native(Method::GET, format!("/v1/sandboxes?limit={LISTED}"), None)
        } else {
            let path = format!("/v2/sandboxes?limit={LISTED}");
            Way::facade(Method::GET, &path, None)
        }
    };
    let timeout = |n: usize, native: bool| {
        let ttl = 300 + n % 1_000;
        if native {
            let body = json!({"lifecycle": {"ttl_secs": ttl}});
            Way::native(Method::PATCH, format!("/v1/sandboxes/{id}"), Some(body))
        } else {
            let path = format!("/sandboxes/{id}/timeout");
            Way::facade(Method::POST, &path, Some(json!({"timeout": ttl})))
        }
    };
    let mut all = vec![
        ("get", pairs(&cell, rounds, get, &mut seen).await),
        ("list of 100", pairs(&cell, rounds, list, &mut seen).await),
        ("timeout", pairs(&cell, rounds, timeout, &mut seen).await),
    ];
    all.push(("create", pairs(&cell, rounds, create, &mut seen).await));
    all
}

#[tokio::test]
async fn each_call_of_the_facade_has_a_native_one_beside_it() {
    assert_eq!(figures(2).await.len(), 4);
}

#[tokio::test]
#[ignore = "a measurement: run it alone, with --release --ignored --nocapture"]
async fn the_cost_of_a_call_through_the_facade() {
    println!("the median and the 99th percentile of 1,000 calls, in us");
    println!("| Call | Native | Through the facade |");
    println!("|---|---|---|");
    for (call, [native, facade]) in figures(1_000).await {
        let text = |(median, high): (f64, f64)| format!("{median:.0} (p99 {high:.0})");
        println!("| {call} | {} | {} |", text(native), text(facade));
    }
}
