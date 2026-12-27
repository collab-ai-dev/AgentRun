//! The size of a sandbox: every way to grow one is held to the tenant's ceiling, and its rates
//! follow its vCPUs the same way whichever way it takes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

/// globex may run 4 vCPUs and 4 GiB and fork 8 children; its class gives each vCPU 100 MiB/s and
/// 1,000 operations of disk, and 100 Mbit/s of egress.
const TERMS: &str = "sandbox_vcpus_max = 4\nsandbox_mem_mib_max = 4096\nfork_max = 8\n\n\
    [classes.latency_sensitive.limits]\ndisk_mib_per_sec = 100\ndisk_iops = 1000\negress_mbit_per_sec = 100\n";

const MIB: u64 = 1 << 20;
/// Bytes a second of one Mbit/s.
const MBIT: u64 = 125_000;

async fn cell() -> Cell {
    Cell::with(store_router(), TERMS).await
}

async fn post(cell: &Cell, path: &str, body: Value, key: &str) -> Reply {
    cell.call_with(
        Method::POST,
        path,
        Some(OTHER_TOKEN),
        Some(body),
        &[("idempotency-key", key)],
    )
    .await
}

/// A sandbox of globex on the first node with `vcpus` and the limits `limits`.
async fn running(cell: &Cell, vcpus: u32, limits: Value) -> String {
    let body = json!({"source": {"kind": "boot", "template": "base"}});
    let reply = post(cell, "/v1/sandboxes", body, "c").await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let id = reply.body["sandbox_id"].as_str().unwrap().to_owned();
    let mut records = cell.nodes[0].records.lock();
    let record = records.get_mut(&id).unwrap();
    record.resources.vcpus = vcpus;
    record.limits = serde_json::from_value(limits).unwrap();
    id
}

/// A plan that was lowered holds for the children of a sandbox that is older than it.
#[tokio::test]
async fn a_fork_starts_no_child_above_the_ceiling() {
    for (vcpus, mem_mib, status) in [
        (4, 4_097, StatusCode::BAD_REQUEST),
        (5, 4_096, StatusCode::BAD_REQUEST),
        (4, 4_096, StatusCode::ACCEPTED),
    ] {
        // Its own cell: the snapshot of the row before is still on its way to the node.
        let cell = cell().await;
        let id = running(&cell, vcpus, of_class(u64::from(vcpus))).await;
        {
            let mut records = cell.nodes[0].records.lock();
            records.get_mut(&id).unwrap().resources.mem_mib = mem_mib;
        }
        let sent = || {
            let verbs = cell.nodes[0].verbs.lock();
            verbs
                .iter()
                .filter(|(verb, _)| verb == "fork-source")
                .count()
        };
        let before = sent();
        let fork = format!("/v1/sandboxes/{id}:fork");
        let reply = post(&cell, &fork, json!({"count": 1}), "f").await;
        assert_eq!(reply.status, status, "{}", reply.body);
        if status == StatusCode::BAD_REQUEST {
            assert_eq!(reply.body["code"], "invalid_request");
            // It runs on as it is and may be saved: a snapshot starts nothing.
            assert_eq!(sent(), before);
            let snapshot = format!("/v1/sandboxes/{id}:snapshot");
            let saved = post(&cell, &snapshot, json!({}), "s").await;
            assert_eq!(saved.status, StatusCode::ACCEPTED, "{}", saved.body);
        }
    }
}

#[tokio::test]
async fn a_fork_has_no_more_children_than_its_tenant_may_start() {
    let cell = cell().await;
    let id = running(&cell, 1, of_class(1)).await;
    let fork = format!("/v1/sandboxes/{id}:fork");
    for count in [0, 9, 1_000_000] {
        let refused = post(&cell, &fork, json!({"count": count}), "f").await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
        assert_eq!(refused.body["code"], "invalid_request");
        let message = refused.body["message"].as_str().unwrap();
        assert!(count == 0 || message.contains("1 to 8"), "{message}");
    }
    let accepted = post(&cell, &fork, json!({"count": 8}), "f").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
}

/// The class's limits for `vcpus`.
fn of_class(vcpus: u64) -> Value {
    json!({
        "disk": {"bytes_per_sec": 100 * MIB * vcpus, "operations_per_sec": 1_000 * vcpus, "burst_secs": 30},
        "egress": {"bytes_per_sec": 100 * MBIT * vcpus, "burst_secs": 30},
    })
}

/// The class's limits for `vcpus`, with 50 MiB/s of disk the caller asked for itself.
fn with_own_disk(vcpus: u64) -> Value {
    let mut limits = of_class(vcpus);
    limits["disk"]["bytes_per_sec"] = json!(50 * MIB);
    limits
}

/// The class's limits for `vcpus`, with limits of flows of the sandbox's own.
fn with_own_flows(vcpus: u64) -> Value {
    let mut limits = of_class(vcpus);
    limits["flows"] = json!({"new_per_sec": 5, "open": 64});
    limits
}

/// The limits the last `verb` sent to the first node.
fn sent(cell: &Cell, verb: &str) -> Value {
    let verbs = cell.nodes[0].verbs.lock();
    let (_, body) = verbs.iter().rev().find(|(name, _)| name == verb).unwrap();
    let mut limits = body["limits"].clone();
    // What is not limited is left out or null.
    if limits["flows"].is_null() {
        limits.as_object_mut().unwrap().remove("flows");
    }
    for part in ["disk", "egress"] {
        if let Some(rate) = limits[part].as_object_mut() {
            rate.retain(|_, value| !value.is_null());
        }
    }
    limits
}

#[tokio::test]
async fn a_grow_past_the_ceiling_is_refused_and_a_shrink_never_is() {
    let cell = cell().await;
    let id = running(&cell, 2, of_class(2)).await;
    let resize = format!("/v1/sandboxes/{id}:resize");
    for (body, key) in [
        (json!({"vcpus": 5}), "r-1"),
        (json!({"mem_mib": 4_224}), "r-2"),
        (json!({"vcpus": 1, "mem_mib": 8_192}), "r-3"),
    ] {
        let over = post(&cell, &resize, body, key).await;
        assert_eq!(over.status, StatusCode::BAD_REQUEST, "{}", over.body);
        assert_eq!(over.body["code"], "invalid_request");
    }
    let to_it = post(&cell, &resize, json!({"vcpus": 4, "mem_mib": 4_096}), "r-4").await;
    assert_eq!(to_it.status, StatusCode::OK, "{}", to_it.body);

    // A sandbox from before the ceiling was lowered shrinks to a size still above it.
    cell.nodes[0]
        .records
        .lock()
        .get_mut(&id)
        .unwrap()
        .resources
        .vcpus = 8;
    let shrunk = post(&cell, &resize, json!({"vcpus": 6}), "r-5").await;
    assert_eq!(shrunk.status, StatusCode::OK, "{}", shrunk.body);
    assert_eq!(shrunk.body["vcpus"], 6);
    let grown = post(&cell, &resize, json!({"vcpus": 7}), "r-6").await;
    assert_eq!(grown.status, StatusCode::BAD_REQUEST, "{}", grown.body);
}

#[tokio::test]
async fn a_create_says_at_once_that_its_resize_maximum_is_past_the_ceiling() {
    let cell = cell().await;
    for (resize, ok) in [
        (json!({"vcpus_resize": {"max_vcpus": 5}}), false),
        (json!({"vcpus_resize": {"max_vcpus": 4}}), true),
        (
            json!({"mem_resize": {"mode": "grow", "max_mib": 4_224}}),
            false,
        ),
        (
            json!({"mem_resize": {"mode": "grow", "max_mib": 4_096}}),
            true,
        ),
        // Less than it boots with, and no whole number of steps above it.
        (
            json!({"mem_resize": {"mode": "grow", "max_mib": 1_920}}),
            false,
        ),
        (
            json!({"mem_resize": {"mode": "grow", "max_mib": 2_112}}),
            false,
        ),
    ] {
        let mut source = json!({"kind": "boot", "template": "base", "vcpus": 2, "mem_mib": 2048});
        for (name, value) in resize.as_object().unwrap() {
            source[name] = value.clone();
        }
        let reply = post(&cell, "/v1/sandboxes", json!({"source": source}), "c").await;
        let expected = if ok {
            StatusCode::CREATED
        } else {
            StatusCode::BAD_REQUEST
        };
        assert_eq!(reply.status, expected, "{resize}: {}", reply.body);
    }
}

/// The route, the size before and after, what the sandbox has and what its node is sent.
#[tokio::test]
async fn the_rates_follow_the_vcpus_and_a_sandbox_s_own_rate_stays() {
    let cases = [
        (2, 4, of_class(2), of_class(4)),
        (4, 1, of_class(4), of_class(1)),
        (2, 4, with_own_disk(2), with_own_disk(4)),
        // The limits of flows are of no vCPU.
        (2, 4, with_own_flows(2), with_own_flows(4)),
        // An own rate that the smaller size does not allow is lowered, not refused.
        (
            4,
            1,
            json!({
                "disk": {"bytes_per_sec": 300 * MIB, "operations_per_sec": 4_000, "burst_secs": 7},
                "egress": {"bytes_per_sec": 400 * MBIT, "burst_secs": 30},
            }),
            json!({
                "disk": {"bytes_per_sec": 100 * MIB, "operations_per_sec": 1_000, "burst_secs": 7},
                "egress": {"bytes_per_sec": 100 * MBIT, "burst_secs": 30},
            }),
        ),
    ];
    for (from, to, has, gets) in cases {
        for route in ["resize", "resume"] {
            let cell = cell().await;
            let id = running(&cell, from, has.clone()).await;
            if route == "resume" {
                let pause = format!("/v1/sandboxes/{id}:pause");
                let here = json!({"retention": "node_local"});
                let paused = post(&cell, &pause, here, "p").await;
                assert_eq!(paused.status, StatusCode::OK, "{}", paused.body);
            }
            let path = format!("/v1/sandboxes/{id}:{route}");
            let reply = post(&cell, &path, json!({"vcpus": to}), "r").await;
            assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
            assert_eq!(sent(&cell, route), gets, "{route} {from} to {to}");
        }
    }
}

#[tokio::test]
async fn a_memory_resize_moves_no_rate_and_a_node_answers_before_its_caller_gives_up() {
    let cell = cell().await;
    // More than the class gives now: the operator lowered the class since.
    let own = with_own_flows(9);
    let id = running(&cell, 2, own.clone()).await;
    cell.nodes[0].records.lock().get_mut(&id).unwrap().vcpus_max = Some(4);
    let resize = format!("/v1/sandboxes/{id}:resize");
    let reply = post(&cell, &resize, json!({"mem_mib": 3_072}), "r-1").await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert_eq!(reply.body["mem_mib"], 3_072);
    assert_eq!(reply.body["vcpus_resize"]["max_vcpus"], 4, "{}", reply.body);
    assert_eq!(sent(&cell, "resize"), own);
    let verbs = cell.nodes[0].verbs.lock();
    assert_eq!(verbs.last().unwrap().1["budget_ms"], 30_000);
}

#[tokio::test]
async fn a_limit_that_limits_nothing_is_refused() {
    let cell = cell().await;
    for (limits, named) in [
        (json!({"disk": {}}), "limits.disk"),
        (
            json!({"egress": {"operations_per_sec": u64::MAX / 2}}),
            "limits.egress",
        ),
    ] {
        let body = json!({"source": {"kind": "boot", "template": "base"}, "limits": limits});
        let reply = post(&cell, "/v1/sandboxes", body, "c").await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
        assert!(
            reply.body["message"].as_str().unwrap().contains(named),
            "{}",
            reply.body
        );
    }
}
