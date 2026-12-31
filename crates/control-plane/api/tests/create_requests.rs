//! What a create asks the placement step for, read where it arrives there: the size it is charged,
//! the class and its limits, how long it may wait and what the node is told, and that a request
//! nobody can serve is answered before anything is asked, counted or charged.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_placement::engine::PlaceRequest;
use agentrun_scheduling::{DISK, MEMORY, NATIVE_NETWORK_SLOTS, SANDBOX, VCPU};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

/// Tenant globex, whose plan and quota are small.
const SMALL_PLAN: &str = "quota_mode = \"approx\"\nquota_limit = 1\nsandbox_vcpus_max = 4
sandbox_mem_mib_max = 8192\ndefault_class = \"best_effort\"\n
[classes.latency_sensitive.limits]\ndisk_iops = 500\negress_mbit_per_sec = 100\n
[redis]\nurl = \"redis://127.0.0.1:1\"\nkey_prefix = \"cp\"";

/// Creates `body` for the tenant of `token`.
async fn create(cell: &Cell, token: &str, body: Value) -> Reply {
    cell.call(Method::POST, "/v1/sandboxes", Some(token), Some(body))
        .await
}

/// A boot of the node's own template, with what `more` adds to the request.
fn boot(more: &Value) -> Value {
    let mut body = json!({"source": {"kind": "boot", "template": "base"}});
    for (name, value) in more.as_object().unwrap() {
        body[name] = value.clone();
    }
    body
}

/// The last request the placement step got, and the workload it carries.
fn asked(cell: &Cell) -> (PlaceRequest, Value) {
    let request = cell.placer.requests.lock().last().unwrap().clone();
    let workload = serde_json::from_slice(&request.workload).unwrap();
    (request, workload)
}

/// How many creates came as far as the placement step.
fn placed(cell: &Cell) -> usize {
    cell.placer.requests.lock().len()
}

#[tokio::test]
async fn a_create_is_charged_what_it_takes_of_its_node() {
    let cell = Cell::new().await;
    let sized =
        json!({"source": {"kind": "boot", "template": "base", "vcpus": 3, "mem_mib": 1_536}});
    assert_eq!(
        create(&cell, TENANT_TOKEN, sized).await.status,
        StatusCode::CREATED
    );
    let (request, _) = asked(&cell);
    let of = |name| request.request.get(name);
    assert_eq!((of(SANDBOX), of(VCPU), of(MEMORY)), (1, 3_000, 1_536 << 20));
    assert!(of(DISK) > 0);
    // Its network takes one of the node's slots.
    assert_eq!(of(NATIVE_NETWORK_SLOTS), 1);
}

/// Each refusal of a request the caller has to change comes before the quota is asked: with room
/// for one sandbox, the valid create after them has it.
#[tokio::test]
async fn a_create_nobody_can_serve_takes_no_quota_and_no_place() {
    let cell = Cell::with(store_router(), SMALL_PLAN).await;
    let source = |more: Value| {
        let mut source = json!({"kind": "boot", "template": "base"});
        for (name, value) in more.as_object().unwrap() {
            source[name] = value.clone();
        }
        json!({ "source": source })
    };
    let refused = [
        // Above the plan, in either dimension.
        source(json!({"vcpus": 5})),
        source(json!({"mem_mib": 8_193})),
        // Room to grow past the plan, below the boot size, or by no whole step.
        source(json!({"vcpus": 2, "vcpus_resize": {"max_vcpus": 5}})),
        source(json!({"vcpus": 2, "vcpus_resize": {"max_vcpus": 1}})),
        source(json!({"mem_mib": 1_024, "mem_resize": {"mode": "grow", "max_mib": 8_320}})),
        source(json!({"mem_mib": 1_024, "mem_resize": {"mode": "grow", "max_mib": 1_100}})),
        boot(&json!({"lifecycle": {"ttl_secs": 0}})),
        boot(&json!({"limits": {"disk": {}}})),
        boot(&json!({"diagnostics": {"enabled": true, "period_secs": 0}})),
        boot(&json!({"diagnostics": {"enabled": true, "top_n": 33}})),
        boot(&json!({"diagnostics": {"enabled": true, "watermark_percent": 101}})),
        boot(&json!({"idle_reclaim": {}})),
        boot(&json!({"idle_reclaim": {"after_secs": 86_401}})),
        boot(&json!({"idle_reclaim": {"after_secs": 60, "min_growth_mib": 0}})),
        boot(&json!({"idle_reclaim": {"after_secs": 60, "min_growth_mib": 1_048_577}})),
        boot(&json!({"idle_reclaim": {"after_secs": 60, "max_cpu_millicores": 1_000_001}})),
        boot(&json!({"idle_reclaim": {"after_secs": 60, "swappiness": 0}})),
    ];
    for body in refused {
        let reply = create(&cell, OTHER_TOKEN, body.clone()).await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{body}: {}",
            reply.body
        );
        assert_eq!(placed(&cell), 0, "{body}");
    }
    let over = create(&cell, OTHER_TOKEN, source(json!({"vcpus": 5}))).await;
    let message = over.body["message"].as_str().unwrap();
    assert!(
        message.contains('4') && message.contains("8192"),
        "{message}"
    );
    // Exactly the plan is within it, and the quota's one place is still free.
    let whole = source(json!({"vcpus": 4, "mem_mib": 8_192}));
    let reply = create(&cell, OTHER_TOKEN, whole).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let second = create(&cell, OTHER_TOKEN, boot(&json!({}))).await;
    assert_eq!(
        second.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        second.body
    );
}

/// A plan below the size a create gets by default refuses a create that names none: a sandbox
/// smaller than what was promised is no answer to it.
#[tokio::test]
async fn a_plan_below_the_default_size_refuses_a_create_that_names_no_size() {
    let cell = Cell::with(store_router(), "sandbox_vcpus_max = 1").await;
    let default = create(&cell, OTHER_TOKEN, boot(&json!({}))).await;
    assert_eq!(default.status, StatusCode::BAD_REQUEST, "{}", default.body);
    assert_eq!(placed(&cell), 0);
    let one = json!({"source": {"kind": "boot", "template": "base", "vcpus": 1}});
    let named = create(&cell, OTHER_TOKEN, one).await;
    assert_eq!(named.status, StatusCode::CREATED, "{}", named.body);
}

#[tokio::test]
async fn a_create_carries_the_class_of_its_tenant_and_that_class_s_limits_narrowed_by_the_caller() {
    let classes = "default_class = \"best_effort\"\nmax_class = \"best_effort\"\n
[classes.latency_sensitive.limits]\ndisk_iops = 500\negress_mbit_per_sec = 100";
    let cell = Cell::with(store_router(), classes).await;
    // Globex may not have the class above its own; none named is its default.
    let above = boot(&json!({"class": "latency_sensitive"}));
    let refused = create(&cell, OTHER_TOKEN, above.clone()).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    let said = refused.body["message"].as_str().unwrap();
    assert!(
        said.contains("latency_sensitive") && said.contains("best_effort"),
        "{said}"
    );
    assert_eq!(placed(&cell), 0);
    let default = create(&cell, OTHER_TOKEN, boot(&json!({}))).await;
    assert_eq!(default.status, StatusCode::CREATED, "{}", default.body);
    assert_eq!(asked(&cell).1["class"], "best_effort");

    // The class gives each vCPU its rates.
    let sized = |limits: Value| {
        json!({"class": "latency_sensitive", "limits": limits,
            "source": {"kind": "boot", "template": "base", "vcpus": 2, "mem_mib": 1_024}})
    };
    let plain = create(&cell, TENANT_TOKEN, sized(json!({}))).await;
    assert_eq!(plain.status, StatusCode::CREATED, "{}", plain.body);
    let (_, workload) = asked(&cell);
    assert_eq!(workload["class"], "latency_sensitive");
    let ceilings = workload["limits"].clone();
    let narrowed = create(
        &cell,
        TENANT_TOKEN,
        sized(json!({"disk": {"operations_per_sec": 300}})),
    )
    .await;
    assert_eq!(narrowed.status, StatusCode::CREATED, "{}", narrowed.body);
    let mut expected = ceilings;
    assert_eq!(expected["disk"]["operations_per_sec"], 1_000);
    assert_eq!(expected["egress"]["bytes_per_sec"], 25_000_000);
    expected["disk"]["operations_per_sec"] = json!(300);
    // Only the rate the caller named moves.
    assert_eq!(asked(&cell).1["limits"], expected);
    let wide = create(
        &cell,
        TENANT_TOKEN,
        sized(json!({"disk": {"operations_per_sec": 1_001}})),
    )
    .await;
    assert_eq!(wide.status, StatusCode::BAD_REQUEST, "{}", wide.body);
    let said = wide.body["message"].as_str().unwrap();
    assert!(
        said.contains("limits.disk.operations_per_sec 1001 is above 1000"),
        "{said}"
    );
}

/// The limits of flows are of the whole sandbox, not of a vCPU: carried as asked, or refused.
#[tokio::test]
async fn a_create_carries_the_limits_of_flows_it_asks_for_and_none_it_does_not() {
    let classes = "\n[classes.latency_sensitive.limits]\nnew_flows_per_sec = 100\n";
    let cell = Cell::with(store_router(), classes).await;
    let sized = |limits: Value| {
        json!({"limits": limits, "class": "latency_sensitive",
            "source": {"kind": "boot", "template": "base", "vcpus": 2, "mem_mib": 1_024}})
    };
    for asks in [
        json!({"new_per_sec": 100, "open": 4_096}),
        json!({"open": 1}),
        Value::Null,
    ] {
        let mut limits = json!({});
        if !asks.is_null() {
            limits["flows"] = asks.clone();
        }
        let reply = create(&cell, TENANT_TOKEN, sized(limits)).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        let carried = &asked(&cell).1["limits"]["flows"];
        for name in ["new_per_sec", "open"] {
            assert_eq!(carried[name], asks[name], "{asks}: {carried}");
        }
    }
    let before = placed(&cell);
    for (flows, said) in [
        (
            json!({"new_per_sec": 101}),
            "limits.flows.new_per_sec 101 is above 100",
        ),
        (json!({"open": 4_097}), "limits.flows.open"),
        (json!({"open": 0}), "limits.flows.open"),
        (json!({}), "limits.flows"),
    ] {
        let reply = create(&cell, TENANT_TOKEN, sized(json!({"flows": flows}))).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.body);
        let message = reply.body["message"].as_str().unwrap();
        assert!(message.contains(said), "{message}");
    }
    assert_eq!(placed(&cell), before);
}

/// The caller's own time is the request's bound, and its node is told to answer before it.
#[tokio::test]
async fn a_create_waits_no_longer_than_its_caller() {
    let cell = Cell::new().await;
    for (more, wait_ms) in [
        (json!({}), 30_000),
        (json!({"timeout_secs": 5}), 5_000),
        // Above the ceiling, the ceiling.
        (json!({"timeout_secs": 31}), 30_000),
    ] {
        let reply = create(&cell, TENANT_TOKEN, boot(&more)).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        let (request, workload) = asked(&cell);
        let within = |ms: u64| ms <= wait_ms - 1_000 && ms > wait_ms - 3_000;
        let placed_for = request.not_after.0 - request.arrival.0;
        let budget = workload["budget_ms"].as_u64().unwrap();
        assert!(
            within(placed_for) && within(budget),
            "{more}: {placed_for}, {budget}"
        );
    }
}

/// Room to grow is the start's, and costs nothing until it is used.
#[tokio::test]
async fn a_create_that_may_grow_carries_its_maxima_and_is_charged_its_size() {
    let cell = Cell::new().await;
    let body = json!({"source": {"kind": "boot", "template": "base", "vcpus": 1, "mem_mib": 1_024,
        "vcpus_resize": {"max_vcpus": 2}, "mem_resize": {"mode": "grow", "max_mib": 2_048}}});
    let reply = create(&cell, TENANT_TOKEN, body).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
    let (request, workload) = asked(&cell);
    assert_eq!(workload["start"]["vcpus_max"], 2);
    assert_eq!(workload["start"]["mem_resize"]["max_mib"], 2_048);
    assert_eq!(request.request.get(VCPU), 1_000);
    assert_eq!(request.request.get(MEMORY), 1_024 << 20);
}

#[tokio::test]
async fn a_recording_is_the_one_asked_for() {
    let cell = Cell::new().await;
    let create = async |more: Value| {
        let reply = create(&cell, TENANT_TOKEN, boot(&more)).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        asked(&cell).1["diagnostics"].clone()
    };
    assert!(create(json!({})).await.is_null());
    let asked = json!({"enabled": true, "period_secs": 5, "top_n": 10, "watermark_percent": 80});
    assert_eq!(create(json!({"diagnostics": asked.clone()})).await, asked);
}

#[tokio::test]
async fn a_reclaim_of_idle_caches_is_the_one_asked_for_with_its_figures_filled() {
    let cell = Cell::new().await;
    let create = async |more: Value| {
        let reply = create(&cell, TENANT_TOKEN, boot(&more)).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        asked(&cell).1["idle_reclaim"].clone()
    };
    assert!(create(json!({})).await.is_null());
    let off = json!({"after_secs": 0, "min_growth_mib": 8});
    assert!(create(json!({"idle_reclaim": off})).await.is_null());
    let asked = create(json!({"idle_reclaim": {"after_secs": 120, "max_cpu_millicores": 20}}));
    assert_eq!(
        asked.await,
        json!({"after_secs": 120, "min_growth_mib": 32, "max_cpu_millicores": 20})
    );
}

/// A node's own template is known to the node alone: nothing about it is asked of the store, so a
/// cell whose store is away goes on starting it.
#[tokio::test]
async fn a_start_of_a_node_s_own_template_asks_the_store_nothing() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let store = store_router().layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            counted.fetch_add(1, Ordering::Relaxed);
            next.run(request)
        },
    ));
    let cell = Cell::with(store, "").await;
    let before = calls.load(Ordering::Relaxed);
    let sandbox = cell.create().await;
    let (_, workload) = asked(&cell);
    assert_eq!(calls.load(Ordering::Relaxed), before, "{sandbox}");
    assert_eq!(workload["start"]["template_ref"], "base");
    assert!(workload["start"].get("registered").is_none());
}

/// The cell's default network, with what `more` adds to it.
fn network(more: &Value) -> Value {
    let mut network = json!({"egress_mode": "native", "adapter_profile_version": 1,
        "inspection": "http_tls_sni", "policy": {"restrictions": []}});
    for (name, value) in more.as_object().unwrap() {
        network[name] = value.clone();
    }
    boot(&json!({ "network": network }))
}

/// No node has another profile, and a guest that got the first one all the same would not be what
/// its tenant asked for.
#[tokio::test]
async fn an_adapter_profile_that_does_not_exist_is_refused_before_any_node() {
    let cell = Cell::new().await;
    let of = |version: u32| network(&json!({ "adapter_profile_version": version }));
    let before = placed(&cell);
    for version in [2, 7] {
        let no = create(&cell, TENANT_TOKEN, of(version)).await;
        assert_eq!(no.status, StatusCode::BAD_REQUEST, "{}", no.body);
        assert_eq!(no.body["code"], "invalid_request", "{}", no.body);
        let message = no.body["message"].as_str().unwrap();
        assert!(message.contains("adapter_profile_version"), "{message}");
        assert!(message.contains("1 is the only one"), "{message}");
    }
    assert_eq!(placed(&cell), before);
    let made = create(&cell, TENANT_TOKEN, of(1)).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
}

#[tokio::test]
async fn a_request_at_its_bounds_is_served_and_one_past_them_is_refused_before_any_node() {
    let cell = Cell::new().await;
    let lifecycle = |name: &str, secs: u64| boot(&json!({"lifecycle": {name: secs}}));
    let dns = |servers: &[&str]| {
        let servers: Vec<Value> = (servers.iter())
            .map(|address| json!({ "address": address }))
            .collect();
        network(&json!({"dns": {"servers": servers}}))
    };
    let dns_port = |port: u32| {
        network(&json!({"dns": {"servers": [{"address": "192.0.2.53", "port": port}]}}))
    };
    let env = |env: Value| boot(&json!({ "env": env }));
    let names =
        |count: usize| -> Value { (0..count).map(|n| (format!("V{n}"), json!("x"))).collect() };
    let (longest, too_long) = ("N".repeat(256), "N".repeat(257));
    let week = 7 * 24 * 3_600;
    for body in [
        lifecycle("ttl_secs", week),
        lifecycle("idle_timeout_secs", 0),
        lifecycle("idle_timeout_secs", 1),
        lifecycle("idle_timeout_secs", week),
        dns(&["192.0.2.53"]),
        dns(&["192.0.2.53", "192.0.2.54", "2001:db8::53"]),
        env(names(128)),
        env(json!({ longest: "v".repeat(32_768) })),
    ] {
        let reply = create(&cell, TENANT_TOKEN, body.clone()).await;
        assert_eq!(reply.status, StatusCode::CREATED, "{body}: {}", reply.body);
    }
    let served = placed(&cell);
    for body in [
        lifecycle("ttl_secs", week + 1),
        lifecycle("idle_timeout_secs", week + 1),
        dns(&[]),
        dns(&["192.0.2.53", "192.0.2.54", "192.0.2.55", "192.0.2.56"]),
        dns(&["192.0.2.53", "192.0.2.53"]),
        dns(&["192.0.2.53", "::ffff:192.0.2.53"]),
        dns(&["dns.example.test"]),
        dns(&["fe80::1%eth0"]),
        dns(&["0.0.0.0"]),
        dns(&["127.0.0.53"]),
        dns(&["::1"]),
        dns(&["169.254.169.254"]),
        dns(&["fe80::1"]),
        dns(&["224.0.0.251"]),
        dns(&["ff02::fb"]),
        dns(&["255.255.255.255"]),
        dns_port(0),
        dns_port(65_536),
        env(names(129)),
        env(json!({"A": "v".repeat(32_769)})),
        env(json!({ too_long: "x" })),
        env(json!({"": "x"})),
        env(json!({"2BAD": "x"})),
        env(json!({"BAD-NAME": "x"})),
        // The digest of a policy is the platform's to say.
        network(&json!({"policy_digest": format!("sha256:{}", "0".repeat(64))})),
    ] {
        let reply = create(&cell, TENANT_TOKEN, body.clone()).await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{body}: {}",
            reply.body
        );
        assert_eq!(reply.body["code"], "invalid_request", "{body}");
    }
    assert_eq!(placed(&cell), served);
}

/// A policy version that ended binds no new sandbox, and one of another tenant is none, whether or
/// not the replica knows it.
#[tokio::test]
async fn a_create_binds_its_own_tenant_s_active_policy_versions_alone() {
    let cell = Cell::new().await;
    let path = "/v1/network-policies/web/versions/v1";
    let policy = json!({"allow": {"mode": "none"}, "deny": []});
    let stored = cell
        .call(Method::PUT, path, Some(TENANT_TOKEN), Some(policy))
        .await;
    assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.body);
    let named = network(&json!({
        "policy": {"restrictions": [{"policy_id": "web", "version": "v1"}]}
    }));
    let bound = create(&cell, TENANT_TOKEN, named.clone()).await;
    assert_eq!(bound.status, StatusCode::CREATED, "{}", bound.body);
    let foreign = create(&cell, OTHER_TOKEN, named.clone()).await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);

    let revoke = format!("{path}/revoke");
    for (method, path, state) in [
        (Method::DELETE, path, "retired"),
        (Method::POST, revoke.as_str(), "revoked"),
    ] {
        let over = cell
            .call_with(method, path, Some(TENANT_TOKEN), None, &key(state))
            .await;
        assert_eq!(over.status, StatusCode::OK, "{}", over.body);
        assert_eq!(over.body["state"], state, "{}", over.body);
        let ended = create(&cell, TENANT_TOKEN, named.clone()).await;
        assert_eq!(
            ended.status,
            StatusCode::CONFLICT,
            "{state}: {}",
            ended.body
        );
        assert_eq!(ended.body["retryable"], false, "{}", ended.body);
        assert_eq!(placed(&cell), 1, "{state}");
    }
}

/// What binds a guest's network is the tenant's authority and the exact content of each document,
/// for a resume as for a create, and a replica that has read them once asks nobody again.
#[tokio::test]
async fn a_create_pins_its_policies_and_its_tenant_s_ceiling_without_the_store() {
    let token = "initech-token-0123456789";
    let tenant = |more: &str| {
        format!("[[tenants]]\nname = \"initech\"\ntoken_file = \"/s/initech\"\n{more}\n")
    };
    let cell = Cell::with_secrets(store_router(), &tenant("auth_epoch = 8"), |secrets| {
        secrets.put("/s/initech", token);
    })
    .await;
    let mut pins = Vec::new();
    let inline = json!({"allow": {"mode": "none"}, "deny": [{"transport": "any", "cidrs": ["203.0.113.0/24"]}]});
    for (name, policy) in [
        (
            "roof",
            json!({"allow": {"mode": "unrestricted"}, "deny": []}),
        ),
        ("base", json!({"allow": {"mode": "none"}, "deny": []})),
        // What the create states inline has the digest of the same document under a name.
        ("same", inline.clone()),
    ] {
        let path = format!("/v1/network-policies/{name}/versions/v1");
        let stored = cell
            .call(Method::PUT, &path, Some(token), Some(policy))
            .await;
        assert_eq!(stored.status, StatusCode::CREATED, "{}", stored.body);
        pins.push(json!({
            "reference": {"policy_id": name, "version": "v1"},
            "content_digest": stored.body["digest"],
        }));
    }
    // A ceiling is a version that exists, so its operator names it afterwards.
    let capped =
        tenant("auth_epoch = 9\nnetwork_ceiling = { policy_id = \"roof\", version = \"v1\" }");
    let capped = ServerConfig::parse(&config_text(cell.dir.path(), &capped)).unwrap();
    cell.server.reload(capped).await.unwrap();
    assert_eq!(cell.server.push_policies().await.unwrap(), 0);
    let named = network(&json!({"policy": {
        "restrictions": [{"policy_id": "base", "version": "v1"}], "inline": inline
    }}));
    let first = create(&cell, token, named.clone()).await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);

    cell.transport.remove(STORE);
    let made = create(&cell, token, named).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let (_, workload) = asked(&cell);
    let bound = &workload["network"]["policy"];
    assert_eq!(bound["mandatory_epoch"], 9, "{workload}");
    assert_eq!(bound["ceiling"], pins[0], "{bound}");
    assert_eq!(bound["restrictions"], json!([pins[1]]), "{bound}");
    assert_eq!(bound["inline_digest"], pins[2]["content_digest"], "{bound}");

    let id = made.body["sandbox_id"].as_str().unwrap();
    for (verb, body) in [
        ("pause", json!({"retention": "node_local"})),
        ("resume", json!({})),
    ] {
        let path = format!("/v1/sandboxes/{id}:{verb}");
        let reply = cell
            .call_with(Method::POST, &path, Some(token), Some(body), &key(verb))
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{verb}: {}", reply.body);
    }
    let (_, resumed) = cell.nodes[0].verbs.lock().last().cloned().unwrap();
    assert_eq!(
        resumed["network_authority"],
        json!({"mandatory_epoch": 9, "ceiling": pins[0]}),
        "{resumed}"
    );
}
