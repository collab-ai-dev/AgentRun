#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What a scrape of the control listener states of the engine. The families are the process's,
//! so this binary holds one test and no other moves them.

mod support;

use http::StatusCode;
use serde_json::json;
use support::{ADMIN, CONTROL, TEMPLATE, TestNode, call, tenant};

/// The value of `series` in the exposition `text`.
fn value(text: &str, series: &str) -> i64 {
    text.lines()
        .find_map(|line| line.strip_prefix(series)?.strip_prefix(' '))
        .unwrap_or_else(|| panic!("{series} is missing of:\n{text}"))
        .parse()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scrape_states_the_rows_the_condemnations_and_the_refused_creates() {
    static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();
    REGISTRY.register_collection(&agentrun_node::METRICS);
    let node = TestNode::new();
    let router = node.router_with_metrics(&REGISTRY);
    let scrape = async || {
        let answer = call(&router, "GET", "/metrics", Some(CONTROL), &[], None).await;
        assert_eq!(answer.status, StatusCode::OK);
        answer.body.as_str().unwrap().to_owned()
    };

    // Every series is there from the start, at zero.
    let text = scrape().await;
    for series in [
        "agentrun_sandboxes{state=\"running\"}",
        "agentrun_sandboxes{state=\"rolling_back\"}",
        "agentrun_create_refusals_total{code=\"capacity_unavailable\"}",
        "agentrun_create_refusals_total{code=\"other\"}",
        "agentrun_restores_waiting",
        "agentrun_warm_takes_in_flight",
        "agentrun_warm_ready",
        "agentrun_condemnations_held",
        "agentrun_condemned_reads_refused_total",
        "agentrun_condemned_object_touches_total",
        "agentrun_network_policy_content_reads_total{source=\"closure\"}",
        "agentrun_network_policy_content_reads_total{source=\"control_plane\"}",
        // The test node runs no network process: it is not up, and degrades nothing.
        "agentrun_net_up",
        "agentrun_net_traffic_degraded",
    ] {
        assert_eq!(value(&text, series), 0, "{series}");
    }
    assert!(!text.contains("state=\"ended\""), "{text}");

    let running = node.create();
    node.create();
    let text = scrape().await;
    assert_eq!(value(&text, "agentrun_sandboxes{state=\"running\"}"), 2);
    // Each guest's VMM is read as the scrape is answered.
    let of = |family: &str| {
        let tenant = tenant();
        format!("agentrun_sandbox_{family}{{sandbox_id=\"{running}\",tenant_id=\"{tenant}\"}}")
    };
    assert!(
        text.contains(&format!("{} 2.5\n", of("cpu_seconds_total"))),
        "{text}"
    );
    let row = node.engine().get(running).unwrap();
    let mem_mib = i64::try_from(row.entry().record.size.mem_mib()).unwrap();
    assert_eq!(value(&text, &of("memory_bytes")), mem_mib << 20);
    assert_eq!(value(&text, &of("memory_peak_bytes")), 3 << 30);
    assert_eq!(value(&text, &of("shadow_page_table_bytes")), 12 << 20);
    assert_eq!(value(&text, &of("memory_limit_bytes")), 5 << 30);
    assert_eq!(value(&text, &of("io_read_bytes_total")), 4_096);
    assert_eq!(value(&text, &of("io_write_bytes_total")), 512);
    let series = |text: &str| text.matches("agentrun_sandbox_memory_bytes{").count();
    assert_eq!(series(&text), 2);
    let killed = call(
        &router,
        "POST",
        &format!("/internal/v1/sandboxes/{running}:kill"),
        Some(CONTROL),
        &[],
        Some(json!({"mutation": support::mutation(tenant()), "run": null})),
    )
    .await;
    assert_eq!(killed.status, StatusCode::OK, "{:?}", killed.body);
    let text = scrape().await;
    assert_eq!(value(&text, "agentrun_sandboxes{state=\"running\"}"), 1);
    // The killed one has no series, not one at zero.
    assert_eq!(series(&text), 1);
    assert!(!text.contains(&running.to_string()), "{text}");

    let condemnation = "/internal/v1/condemnations/drill/7";
    let candidates = json!({
        "mode": "observe",
        "candidates": [{
            "key": format!("blobs/sha256:{}", "ab".repeat(32)),
            "copies": ["0190f000aaaa7bbb8ccc000000000001"],
        }],
    });
    for _ in 0..2 {
        // Delivered twice, held once.
        let body = Some(candidates.clone());
        let held = call(&router, "PUT", condemnation, Some(CONTROL), &[], body).await;
        assert_eq!(held.status, StatusCode::OK, "{:?}", held.body);
        assert_eq!(value(&scrape().await, "agentrun_condemnations_held"), 1);
    }
    call(&router, "DELETE", condemnation, Some(CONTROL), &[], None).await;
    assert_eq!(value(&scrape().await, "agentrun_condemnations_held"), 0);

    // A create its route refuses is counted by its code, and one that is no request too.
    call(&router, "POST", "/v1/drain", Some(ADMIN), &[], None).await;
    let create = json!({
        "request_id": agentrun_identity::Uuid::now_v7(),
        "expected_instance": {
            "node_id": node.engine().identity().node_id().to_string(),
            "instance_uid": node.instance().uuid(),
        },
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1_024},
        "workload": {
            "tenant_id": tenant().to_string(),
            "start": {"kind": "boot_configured", "template_ref": TEMPLATE},
            "budget_ms": 5_000,
            "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
            "network": {
                "egress_mode": "native",
                "required_capabilities": [],
                "adapter_profile_version": 1,
                "inspection": "packet",
                "policy": {"mandatory_epoch": 0, "restrictions": []}
            },
            "labels": {},
            "class": "latency_sensitive",
            "limits": {"disk": null, "egress": null},
            "remote_memory": ["device"],
            "rootfs": ["assembled"],
            "archive_target": "none",
        },
    });
    for (body, code) in [
        (create, "node_draining"),
        (json!({"request_id": "no request"}), "invalid_request"),
    ] {
        let refused = call(
            &router,
            "POST",
            "/internal/v1/sandboxes",
            Some(CONTROL),
            &[],
            Some(body),
        )
        .await;
        assert!(!refused.status.is_success(), "{:?}", refused.body);
        let series = format!("agentrun_create_refusals_total{{code=\"{code}\"}}");
        assert_eq!(value(&scrape().await, &series), 1, "{:?}", refused.body);
    }
}
