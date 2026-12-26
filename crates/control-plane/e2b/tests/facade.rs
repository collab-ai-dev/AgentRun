#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The facade over an in-memory backend: every served route, the translation of each E2B request into
//! native operations, authentication, the rate check, the `501` fallback, and the error matrix as the SDK
//! sees it over HTTP.

mod support;

use std::time::Duration;

use agentrun_api::models::{
    CreateSource, EgressMode, ExpiryAction, LiveFsCapture, MountAccess, NetworkInput,
    NetworkInspectionProfile, NetworkPolicyAllowMode, NetworkPolicySelection, OperationState,
    PauseKind, RestoreFrom, SandboxState,
};
use agentrun_cp_e2b::{
    NEXT_TOKEN_HEADER, NativeError, RateDecision, RateGroup, RateHeaders, RateVerdict,
    SHOULD_RETRY_HEADER, Startup,
};
use agentrun_domain::PageLimit;
use agentrun_error::{Condition, PublicCode};
use agentrun_identity::SandboxId;
use axum::body::Body;
use axum::http::Request;
use serde_json::json;
use support::{
    BASE_ARTIFACT, ENVD_RELEASE, Harness, PLAIN_IMAGE, SDK_DOMAIN, SNAP_ARTIFACT, START_MS,
    TOOLS_IMAGE, alice, alice_next, bob, key, operation, revoked, stale,
};

/// A sandbox ID of `tenant01` that no backend holds.
const UNKNOWN: &str = "ar1-tenant01-00000000000000000000000zz-node0001";

/// The create the SDK sends when the caller names only the template.
fn sdk_create(template: &str) -> serde_json::Value {
    json!({
        "templateID": template,
        "timeout": 15,
        "autoPause": false,
        "autoResume": {"enabled": false},
        "metadata": {},
        "envVars": {},
        "secure": true,
        "allow_internet_access": true
    })
}

// ---------------------------------------------------------------- authentication

#[tokio::test]
async fn a_call_without_a_configured_key_answers_401() {
    let h = Harness::new();
    for key in [
        None,
        Some("e2b_short"),
        Some("Bearer x"),
        Some(key('e').as_str()),
    ] {
        let reply = h.call_as(key, "GET", "/v2/sandboxes", None).await;
        assert_eq!(reply.status, 401, "{key:?}");
        reply.error_message();
    }
    // Nothing reached the backend's operations or its limiter.
    assert!(h.backend.calls().is_empty());
    assert!(h.backend.rate_checks().is_empty());
}

#[tokio::test]
async fn a_tenant_s_second_key_is_the_same_caller() {
    let h = Harness::new();
    let made = h
        .call_as(
            Some(&alice()),
            "POST",
            "/sandboxes",
            Some(sdk_create("base")),
        )
        .await;
    assert_eq!(made.status, 201);
    for key in [alice(), alice_next()] {
        let reply = h.call_as(Some(&key), "GET", "/v2/sandboxes", None).await;
        assert_eq!(reply.status, 200);
        assert_eq!(reply.body.as_array().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn a_revoked_tenant_or_a_stale_epoch_answers_403() {
    let h = Harness::new();
    let one = format!("/sandboxes/{UNKNOWN}");
    for key in [revoked(), stale()] {
        for (method, path, body) in [
            ("GET", "/v2/sandboxes", None),
            ("GET", one.as_str(), None),
            ("POST", "/sandboxes", Some(sdk_create("base"))),
        ] {
            let reply = h.call_as(Some(&key), method, path, body).await;
            assert_eq!(reply.status, 403, "{method} {path}");
            reply.error_message();
        }
    }
    assert_eq!(
        h.backend.ops(),
        [""; 0],
        "nothing is read, no template either"
    );
}

#[tokio::test]
async fn two_key_headers_answer_401() {
    let h = Harness::new();
    let request = Request::builder()
        .uri("/v2/sandboxes")
        .header("x-api-key", alice())
        .header("X-Api-Key", bob())
        .body(Body::empty())
        .unwrap();
    assert_eq!(h.send(request).await.status, 401);
}

// ---------------------------------------------------------------- routes not served

#[tokio::test]
async fn every_other_route_of_the_client_answers_501_and_spends_no_budget() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    let routes = [
        ("GET", "/sandboxes".to_owned()),
        ("GET", "/sandboxes/metrics".to_owned()),
        ("GET", format!("/sandboxes/{id}/logs")),
        ("GET", format!("/v2/sandboxes/{id}/logs")),
        ("POST", format!("/sandboxes/{id}/refreshes")),
        ("POST", format!("/sandboxes/{id}/resume")),
        ("POST", format!("/sandboxes/{id}/snapshots")),
        ("PUT", format!("/sandboxes/{id}/network")),
        ("PATCH", format!("/sandboxes/{id}")),
        ("PUT", format!("/sandboxes/{id}/timeout")),
        ("GET", "/snapshots".to_owned()),
        ("DELETE", "/snapshots/abc".to_owned()),
        ("GET", "/templates".to_owned()),
        ("POST", "/v3/templates".to_owned()),
        ("POST", "/templates/tags".to_owned()),
        ("GET", "/volumes".to_owned()),
        ("POST", "/volumes".to_owned()),
        ("GET", "/teams".to_owned()),
    ];
    for (method, path) in routes {
        let reply = h.call(method, &path, None).await;
        assert_eq!(reply.status, 501, "{method} {path}");
        assert_eq!(
            reply.error_message(),
            format!("{method} {path} is not served by this deployment")
        );
    }
    assert!(h.backend.rate_checks().is_empty());
    assert!(h.backend.calls().is_empty());
}

#[tokio::test]
async fn an_unauthenticated_unserved_route_answers_401() {
    let h = Harness::new();
    let reply = h.call_as(None, "GET", "/templates", None).await;
    assert_eq!(reply.status, 401);
}

// ---------------------------------------------------------------- body limit

#[tokio::test]
async fn a_body_above_64_kib_answers_413_before_authentication() {
    let h = Harness::new();
    let big = "x".repeat(70_000);
    let request = Request::builder()
        .method("POST")
        .uri("/sandboxes")
        .header("content-length", big.len())
        .body(Body::from(big.clone()))
        .unwrap();
    let reply = h.send(request).await;
    assert_eq!(reply.status, 413);
    reply.error_message();

    // A body that declares no length is cut at the limit by the extractor.
    let request = Request::builder()
        .method("POST")
        .uri("/sandboxes")
        .header("x-api-key", alice())
        .body(Body::from(big))
        .unwrap();
    let reply = h.send(request).await;
    assert_eq!(reply.status, 413);
    assert!(h.backend.calls().is_empty());
}

// ---------------------------------------------------------------- the rate check

#[tokio::test]
async fn each_served_route_is_checked_in_its_native_group_with_ratelimit_headers() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    let sandbox = SandboxId::parse(&id).unwrap();
    let calls = [
        (
            "POST",
            "/sandboxes".to_owned(),
            Some(sdk_create("base")),
            RateGroup::Create,
        ),
        ("GET", "/v2/sandboxes".to_owned(), None, RateGroup::List),
        ("GET", format!("/sandboxes/{id}"), None, RateGroup::Read),
        (
            "GET",
            format!("/sandboxes/{id}/metrics"),
            None,
            RateGroup::Read,
        ),
        (
            "POST",
            format!("/sandboxes/{id}/timeout"),
            Some(json!({"timeout": 60})),
            RateGroup::Mutate,
        ),
        (
            "POST",
            format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 60})),
            RateGroup::Ticket,
        ),
        (
            "POST",
            format!("/sandboxes/{id}/pause"),
            None,
            RateGroup::Pause(sandbox),
        ),
        (
            "DELETE",
            format!("/sandboxes/{id}"),
            None,
            RateGroup::Delete,
        ),
    ];
    for (i, (method, path, body, group)) in calls.into_iter().enumerate() {
        let reply = h.call(method, &path, body).await;
        assert!(reply.status < 300, "{method} {path}: {reply:?}");
        assert_eq!(reply.header("ratelimit-limit"), Some("10"));
        assert_eq!(reply.header("ratelimit-remaining"), Some("9"));
        assert_eq!(reply.header("ratelimit-reset"), Some("1"));
        assert_eq!(reply.header("retry-after"), None);
        assert_eq!(h.backend.rate_checks()[i], group, "{method} {path}");
    }
}

#[tokio::test]
async fn a_spent_budget_answers_429_and_runs_nothing() {
    let h = Harness::new();
    let headers = RateHeaders {
        limit: 5,
        remaining: 0,
        reset_secs: 4,
    };
    h.backend.set_rate(RateDecision {
        verdict: RateVerdict::Limited {
            retry_after_secs: 3,
        },
        headers: Some(headers),
    });
    let reply = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(reply.status, 429);
    assert_eq!(reply.error_message(), "rate limited: retry after 3 s");
    assert_eq!(reply.header("retry-after"), Some("3"));
    assert_eq!(reply.header("ratelimit-limit"), Some("5"));
    assert_eq!(reply.header("ratelimit-remaining"), Some("0"));
    assert_eq!(reply.header("ratelimit-reset"), Some("4"));
    assert!(h.backend.calls().is_empty());
}

#[tokio::test]
async fn a_tenant_with_too_many_calls_open_is_refused_and_runs_nothing() {
    let h = Harness::new();
    h.backend.crowd();
    let reply = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(reply.status, 429);
    assert_eq!(reply.error_message(), "too many requests open");
    assert_eq!(reply.header("retry-after"), Some("1"));
    assert!(h.backend.calls().is_empty());
}

#[tokio::test]
async fn a_shadow_limiter_sends_no_ratelimit_header() {
    let h = Harness::new();
    h.backend.set_rate(RateDecision::UNLIMITED);
    let reply = h.call("GET", "/v2/sandboxes", None).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("ratelimit-limit"), None);
}

#[tokio::test]
async fn a_pause_of_a_sandbox_that_is_not_the_caller_answers_404_unbudgeted() {
    let h = Harness::new();
    let theirs = h.backend.insert_for("tenant02", SandboxState::Running);
    for path in [
        "/sandboxes/not-an-id/pause".to_owned(),
        format!("/sandboxes/{theirs}/pause"),
    ] {
        let reply = h.call("POST", &path, None).await;
        assert_eq!(reply.status, 404, "{path}");
    }
    assert!(h.backend.rate_checks().is_empty());
}

// ---------------------------------------------------------------- create

#[tokio::test]
async fn create_answers_201_with_a_ticket_for_the_daemon() {
    let h = Harness::new();
    let reply = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(reply.status, 201, "{reply:?}");
    let body = &reply.body;
    assert_eq!(body["templateID"], BASE_ARTIFACT);
    assert_eq!(body["alias"], "base");
    assert_eq!(body["clientID"], "");
    assert_eq!(body["envdVersion"], ENVD_RELEASE);
    assert_eq!(body["envdAccessToken"], "ticket-1");
    assert_eq!(body["domain"], SDK_DOMAIN);
    assert!(body.get("trafficAccessToken").is_none());
    let id = body["sandboxID"].as_str().unwrap();
    assert_eq!(SandboxId::parse(id).unwrap().tenant().as_str(), "tenant01");

    // One native create of the exact version, a boot: no live node restores its startup checkpoint.
    assert_eq!(h.backend.starts(), [Startup::NoNode]);
    let creates = h.backend.creates();
    assert_eq!(creates.len(), 1);
    let create = &creates[0];
    match &create.source {
        CreateSource::BootSource(boot) => assert_eq!(boot.template, "tenant01/base@2"),
        other => panic!("{other:?}"),
    }
    let lifecycle = create.lifecycle.as_ref().unwrap();
    assert_eq!(lifecycle.ttl_secs, Some(15));
    assert_eq!(lifecycle.on_expiry, Some(ExpiryAction::Kill));
    assert_eq!(lifecycle.auto_resume, Some(false));
    assert!(create.labels.is_none() && create.env.is_none());
    // The network is that of a create of the name the SDK sent, not of the version it resolved to.
    assert!(create.network.is_some());
    match &h.backend.network_sources()[..] {
        [CreateSource::BootSource(boot)] => assert_eq!(boot.template, "tenant01/base"),
        other => panic!("{other:?}"),
    }
    assert!(create.mounts.is_none() && create.live_fs.is_none());

    // The ticket is for the daemon's port and lives a day.
    let tickets = h.backend.tickets();
    assert_eq!(tickets.len(), 1);
    assert_eq!(tickets[0].port, 49_983);
    assert_eq!(tickets[0].ttl_secs, Some(86_400));
    assert_eq!(
        h.backend.ops(),
        [
            "resolve_template",
            "default_network",
            "create",
            "issue_ticket"
        ]
    );
}

#[tokio::test]
async fn volumes_do_not_keep_a_create_from_its_startup_checkpoint() {
    let h = Harness::new();
    let mut create = sdk_create("snap:2");
    create["volumeMounts"] = json!([
        {"name": "s3://data?access=read_only", "path": "/mnt/data"},
        {"name": "s3://work?access=exclusive", "path": "/mnt/work"}
    ]);
    let reply = h.call("POST", "/sandboxes", Some(create)).await;
    assert_eq!(reply.status, 201, "{reply:?}");
    let create = &h.backend.creates()[0];
    assert!(matches!(create.source, CreateSource::RestoreSource(_)));
    let paths = create.mounts.iter().flatten();
    let paths: Vec<_> = paths.map(|mount| mount.guest_path.as_deref()).collect();
    assert_eq!(paths, [Some("/mnt/data"), Some("/mnt/work")]);
    let capture = create.live_fs.as_ref().unwrap().capture;
    assert_eq!(capture, LiveFsCapture::RemountOnResume);
}

#[tokio::test]
async fn a_restorable_startup_checkpoint_starts_a_restore() {
    let h = Harness::new();
    let reply = h
        .call("POST", "/sandboxes", Some(sdk_create("snap:2")))
        .await;
    assert_eq!(reply.status, 201);
    assert_eq!(reply.body["templateID"], SNAP_ARTIFACT);
    assert_eq!(reply.body["alias"], "snap:2");
    assert_eq!(h.backend.starts(), [Startup::Restorable]);
    match &h.backend.creates()[0].source {
        CreateSource::RestoreSource(restore) => {
            assert_eq!(restore.template, "tenant01/snap@2");
            assert!(matches!(restore.from, RestoreFrom::StartupRestore(_)));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn every_create_field_reaches_the_native_create() {
    let h = Harness::new();
    let reply = h
        .call(
            "POST",
            "/sandboxes",
            Some(json!({
                "templateID": "tenant01/base",
                "timeout": 3600,
                "autoPause": true,
                "autoPauseMemory": false,
                "autoResume": {"enabled": true},
                "metadata": {"app": "web", "team": "a"},
                "envVars": {"MODE": "prod"},
                "secure": true,
                "allow_internet_access": false,
                "network": {"allowOut": ["10.0.0.0/8", "pypi.org"], "allowPublicTraffic": true},
                "volumeMounts": [{"name": "s3://data/set?access=read_only", "path": "/mnt/data"}]
            })),
        )
        .await;
    assert_eq!(reply.status, 201, "{reply:?}");
    let create = &h.backend.creates()[0];
    let lifecycle = create.lifecycle.as_ref().unwrap();
    assert_eq!(lifecycle.ttl_secs, Some(3600));
    assert_eq!(lifecycle.on_expiry, Some(ExpiryAction::Pause));
    assert_eq!(lifecycle.expiry_pause_kind, Some(PauseKind::FilesystemOnly));
    assert_eq!(lifecycle.auto_resume, Some(true));
    assert_eq!(create.labels.as_ref().unwrap().len(), 2);
    assert_eq!(create.env.as_ref().unwrap()["MODE"], "prod");
    let network = create.network.as_ref().unwrap();
    assert_eq!(network.inspection, NetworkInspectionProfile::HttpTlsSni);
    let inline = network.policy.inline.as_ref().unwrap();
    assert_eq!(inline.allow.mode, NetworkPolicyAllowMode::Rules);
    assert_eq!(inline.allow.rules.as_ref().unwrap().len(), 2);
    let mounts = create.mounts.as_ref().unwrap();
    assert_eq!(mounts[0].name, "vol0");
    assert_eq!(mounts[0].source.subpath.as_deref(), Some("set"));
    assert!(create.live_fs.is_some());
    assert!(h.backend.ops().contains(&"default_network"));
}

#[tokio::test]
async fn a_volume_at_a_slot_s_path_binds_the_slot() {
    let h = Harness::new();
    let reply = h
        .call(
            "POST",
            "/sandboxes",
            Some(json!({
                "templateID": "slotted",
                "volumeMounts": [{"name": "s3://acme/users/alice", "path": "/mnt/work"}]
            })),
        )
        .await;
    assert_eq!(reply.status, 201, "{reply:?}");
    let create = &h.backend.creates()[0];
    let mount = &create.mounts.as_ref().unwrap()[0];
    assert_eq!(mount.name, "work");
    assert_eq!(mount.source.access, Some(MountAccess::Exclusive));
}

#[tokio::test]
async fn create_refusals_answer_before_any_native_create() {
    let h = Harness::new();
    let cases = [
        (json!({"templateID": "base:latest"}), 400, "templateID"),
        (
            json!({"templateID": "base", "timeout": 0}),
            400,
            "$.timeout",
        ),
        (
            json!({"templateID": "base", "cpuCount": 2}),
            400,
            "cpuCount",
        ),
        (json!({"templateID": "base", "mcp": {"x": {}}}), 400, "mcp"),
        (
            json!({"templateID": "base", "network": {"rules": {"a.example": []}}}),
            400,
            "network.rules",
        ),
        (
            json!({"templateID": "base", "network": {"maskRequestHost": "h"}}),
            400,
            "network.maskRequestHost",
        ),
        (
            json!({"templateID": "base", "network": {"allowOut": ["pypi.org"]}}),
            400,
            "When specifying allowed domains",
        ),
        (
            json!({"templateID": "base", "network": {"denyOut": ["pypi.org"]}}),
            400,
            "network.denyOut",
        ),
        (
            json!({"templateID": "base", "network": {"denyOut": ["0.0.0.0"]}}),
            400,
            "unspecified",
        ),
        (
            json!({"templateID": "base", "envVars": {"1X": "y"}}),
            400,
            "envVars",
        ),
        (
            json!({"templateID": "base", "volumeMounts": [{"name": "data", "path": "/mnt"}]}),
            400,
            "volumeMounts",
        ),
        (
            json!({"templateID": "slotted"}),
            400,
            "needs a volume at /mnt/work",
        ),
        (
            json!({"templateID": "slotted", "volumeMounts": [{"name": "s3://a", "path": "/mnt/b"}]}),
            400,
            "/mnt/b is no mount slot",
        ),
        (json!({"templateID": "nope"}), 404, "no template"),
        (json!({"templateID": "plain"}), 400, "envd"),
    ];
    for (body, status, needle) in cases {
        let reply = h.call("POST", "/sandboxes", Some(body.clone())).await;
        assert_eq!(reply.status, status, "{body}");
        let message = reply.error_message();
        assert!(message.contains(needle), "{body}: {message}");
    }
    assert!(h.backend.creates().is_empty());
    // A field of a later SDK release is counted by its name; one the contract names is not.
    assert_eq!(h.backend.refused_fields(), ["cpuCount"]);

    for raw in ["", "{", "[]", "null"] {
        let reply = h.call_raw("POST", "/sandboxes", raw).await;
        assert_eq!(reply.status, 400, "{raw:?}");
    }
}

#[tokio::test]
async fn an_inline_policy_needs_a_default_network_without_one() {
    let h = Harness::new();
    let mut default = NetworkInput::new(
        EgressMode::Native,
        1,
        NetworkInspectionProfile::Packet,
        NetworkPolicySelection::new(Vec::new()),
    );
    h.backend.set_default_network(default.clone());
    let body = json!({"templateID": "base", "allow_internet_access": false, "network": {"allowOut": ["pypi.org"]}});
    let reply = h.call("POST", "/sandboxes", Some(body)).await;
    assert_eq!(reply.status, 400);
    assert!(reply.error_message().contains("packets only"));

    default.inspection = NetworkInspectionProfile::HttpTlsSni;
    default.policy.inline = Some(Default::default());
    h.backend.set_default_network(default);
    let reply = h
        .call(
            "POST",
            "/sandboxes",
            Some(json!({"templateID": "base", "allow_internet_access": false})),
        )
        .await;
    assert_eq!(reply.status, 400);
    assert!(reply.error_message().contains("inline policy of its own"));
    assert!(h.backend.creates().is_empty());
}

#[tokio::test]
async fn a_failed_create_names_every_attempt_it_may_have_left() {
    let h = Harness::new();
    let attempt = SandboxId::parse("ar1-tenant01-0000000000000000000000009-node0002").unwrap();
    h.backend.fail(
        "create",
        NativeError::code(
            PublicCode::CreateOutcomeAmbiguous,
            "an attempt is still unknown",
        )
        .with_sandbox_ids(vec![attempt]),
    );
    let reply = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(reply.status, 500);
    let message = reply.error_message();
    assert!(
        message.starts_with("an attempt is still unknown"),
        "{message}"
    );
    assert!(message.contains(&attempt.to_string()), "{message}");
}

#[tokio::test]
async fn create_capacity_answers_by_the_tenant_queue() {
    let h = Harness::new();
    h.backend.fail(
        "create",
        NativeError::code_when(
            PublicCode::CapacityUnavailable,
            Condition::TenantQueueFull,
            "queue full",
        )
        .with_retry_after(Duration::from_secs(2)),
    );
    let reply = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(
        (reply.status, reply.header("retry-after")),
        (429, Some("2"))
    );
    h.backend.fail(
        "create",
        NativeError::code(PublicCode::CapacityUnavailable, "no node"),
    );
    let reply = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(
        (reply.status, reply.header("retry-after")),
        (503, Some("1"))
    );
}

/// The SDK reads the release from the answer of a create, when the sandbox runs already.
#[tokio::test]
async fn a_create_from_a_version_that_pins_no_release_makes_nothing() {
    let h = Harness::new();
    for path in ["/sandboxes", "/v2/sandboxes"] {
        let reply = h.call("POST", path, Some(sdk_create("unnamed"))).await;
        assert_eq!(reply.status, 400, "{reply:?}");
        assert!(reply.error_message().contains("tenant01/unnamed@2"));
        assert_eq!(reply.header(SHOULD_RETRY_HEADER), Some("false"));
    }
    assert!(h.backend.creates().is_empty());
    assert_eq!(h.backend.ops(), ["resolve_template", "resolve_template"]);
}

/// A create sent again by the SDK would leave a second sandbox beside the first.
#[tokio::test]
async fn a_sandbox_that_can_be_neither_reached_nor_ended_is_named_and_not_made_twice() {
    let h = Harness::new();
    let away = || NativeError::code(PublicCode::OwnerUnavailable, "the signer is away");
    h.backend.fail("issue_ticket", away());
    let ended = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(ended.header(SHOULD_RETRY_HEADER), Some("true"));
    // It ended by itself before the kill.
    h.backend.fail("issue_ticket", away());
    h.backend.overtake("kill", None);
    let ended = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(ended.header(SHOULD_RETRY_HEADER), Some("true"));
    assert_eq!(ended.error_message(), "the signer is away");
    h.backend.fail("issue_ticket", away());
    h.backend.fail("kill", away());
    let left = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(left.status, 500, "{left:?}");
    assert_eq!(left.header(SHOULD_RETRY_HEADER), Some("false"));
    assert_eq!(left.header("retry-after"), None);
    let id = h.backend.calls().last().unwrap().sandbox.clone().unwrap();
    assert!(!h.backend.is_ended(&id));
    let message = left.error_message();
    assert!(message.contains("the signer is away") && message.contains(&id));
}

#[tokio::test]
async fn an_unserved_field_that_asks_for_nothing_is_no_refusal() {
    let h = Harness::new();
    let with = |member: serde_json::Value| {
        let mut create = sdk_create("base");
        let fields = create.as_object_mut().unwrap();
        fields.extend(member.as_object().unwrap().clone());
        create
    };
    for member in [json!({"network": {"rules": {}}}), json!({"mcp": {}})] {
        let reply = h.call("POST", "/sandboxes", Some(with(member))).await;
        assert_eq!(reply.status, 201, "{reply:?}");
    }
    for (member, field) in [
        (
            json!({"network": {"rules": {"a.example": []}}}),
            "network.rules",
        ),
        (json!({"mcp": {"server": {}}}), "mcp"),
    ] {
        let reply = h.call("POST", "/sandboxes", Some(with(member))).await;
        assert_eq!(reply.status, 400, "{reply:?}");
        assert!(reply.error_message().contains(field));
    }
}

#[tokio::test]
async fn a_ticket_that_cannot_be_issued_kills_the_new_sandbox() {
    let h = Harness::new();
    h.backend.fail(
        "issue_ticket",
        NativeError::code(PublicCode::OwnerUnavailable, "the signer is away"),
    );
    let reply = h.call("POST", "/sandboxes", Some(sdk_create("base"))).await;
    assert_eq!(reply.status, 503);
    assert_eq!(reply.error_message(), "the signer is away");
    let kill = h
        .backend
        .calls()
        .into_iter()
        .find(|c| c.op == "kill")
        .unwrap();
    let id = kill.sandbox.unwrap();
    assert!(h.backend.is_ended(&id));
    assert!(kill.key.unwrap().starts_with("e2b-"));
}

// ---------------------------------------------------------------- list

#[tokio::test]
async fn list_answers_running_and_paused_sandboxes_with_their_fields() {
    let h = Harness::new();
    let running = h.backend.insert(SandboxState::Running);
    let paused = h.backend.insert(SandboxState::Paused);
    let archived = h.backend.insert(SandboxState::Paused);
    h.backend.update(&archived, |r| r.archived = true);
    let forking = h.backend.insert(SandboxState::Forking);
    let _creating = h.backend.insert(SandboxState::Creating);
    let _killing = h.backend.insert(SandboxState::Killing);
    let _theirs = h.backend.insert_for("tenant02", SandboxState::Running);
    h.backend.advance_ms(5_000);
    h.backend
        .update(&paused, |r| r.updated_at_ms = START_MS + 1_500);
    h.backend.update(&forking, |r| r.expires_at_ms = None);

    let reply = h.call("GET", "/v2/sandboxes", None).await;
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.header(NEXT_TOKEN_HEADER), None);
    let listed = reply.body.as_array().unwrap();
    let ids: Vec<&str> = listed
        .iter()
        .map(|s| s["sandboxID"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            running.as_str(),
            paused.as_str(),
            archived.as_str(),
            forking.as_str()
        ]
    );

    let first = &listed[0];
    assert_eq!(first["templateID"], "tenant01/base:2");
    assert_eq!(first["clientID"], "");
    assert_eq!(first["state"], "running");
    assert_eq!(first["startedAt"], "2026-05-28T20:26:40Z");
    assert_eq!(first["endAt"], "2026-05-28T20:31:40Z");
    assert_eq!(first["cpuCount"], 2);
    assert_eq!(first["memoryMB"], 2048);
    assert_eq!(first["diskSizeMB"], 4096);
    assert_eq!(first["metadata"], json!({"app": "web"}));
    assert_eq!(first["envdVersion"], ENVD_RELEASE);
    assert_eq!(listed[1]["state"], "paused");
    assert_eq!(listed[1]["endAt"], "2026-05-28T20:26:41.500Z");
    assert_eq!(listed[2]["state"], "paused");
    assert_eq!(listed[3]["state"], "running");
    assert_eq!(listed[3]["endAt"], "9999-12-31T23:59:59Z");

    let query = &h.backend.lists()[0];
    assert!(!query.consistent);
    assert_eq!(query.limit, PageLimit::new(100).unwrap());
    assert_eq!(query.states.len(), 8);
    assert!(!query.states.contains(&SandboxState::Creating));
    assert_eq!(
        h.backend.ops(),
        ["list"],
        "one call, whatever the page holds"
    );
}

#[tokio::test]
async fn list_pages_by_next_token_and_filters_by_state_and_metadata() {
    let h = Harness::new();
    let ids: Vec<String> = (0..3)
        .map(|_| h.backend.insert(SandboxState::Running))
        .collect();
    let paused = h.backend.insert(SandboxState::Paused);
    h.backend.update(&ids[2], |r| {
        r.labels.insert("team".to_owned(), "a b&c".to_owned());
    });

    let reply = h
        .call("GET", "/v2/sandboxes?limit=2&state=running", None)
        .await;
    assert_eq!(reply.body.as_array().unwrap().len(), 2);
    let token = reply.header(NEXT_TOKEN_HEADER).unwrap().to_owned();
    let reply = h
        .call(
            "GET",
            &format!("/v2/sandboxes?limit=2&state=running&nextToken={token}"),
            None,
        )
        .await;
    let page: Vec<&str> = reply
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["sandboxID"].as_str().unwrap())
        .collect();
    assert_eq!(page, [ids[2].as_str()]);
    assert_eq!(reply.header(NEXT_TOKEN_HEADER), None);
    assert_eq!(h.backend.lists()[1].cursor.as_deref(), Some("after:2"));

    let reply = h.call("GET", "/v2/sandboxes?state=paused", None).await;
    let page: Vec<&str> = reply
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["sandboxID"].as_str().unwrap())
        .collect();
    assert_eq!(page, [paused.as_str()]);
    assert_eq!(
        h.backend.lists()[2].states,
        [
            SandboxState::Pausing,
            SandboxState::Paused,
            SandboxState::Archiving
        ]
    );

    // The SDK quotes each key and value, joins them as a form, and the client encodes the parameter.
    let reply = h
        .call(
            "GET",
            "/v2/sandboxes?metadata=team%3Da%252520b%252526c%26app%3Dweb",
            None,
        )
        .await;
    assert_eq!(reply.status, 200, "{reply:?}");
    let page: Vec<&str> = reply
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["sandboxID"].as_str().unwrap())
        .collect();
    assert_eq!(page, [ids[2].as_str()]);
    assert_eq!(
        h.backend.lists()[3].labels,
        [
            ("app".to_owned(), "web".to_owned()),
            ("team".to_owned(), "a b&c".to_owned())
        ]
    );
}

#[tokio::test]
async fn list_refusals() {
    let h = Harness::new();
    for query in [
        "page=2",
        "limit=101",
        "state=dead",
        "nextToken=%21",
        "metadata=%3Dv",
    ] {
        let reply = h.call("GET", &format!("/v2/sandboxes?{query}"), None).await;
        assert_eq!(reply.status, 400, "{query}");
        reply.error_message();
    }
    assert!(h.backend.lists().is_empty());
}

/// The SDK parses the release in the answer of a connect alone, so only that one needs it: a sandbox is read
/// whatever it runs.
#[tokio::test]
async fn a_daemon_that_cannot_be_named_is_shown_and_not_connected_to() {
    let h = Harness::new();
    h.backend.forget_release();
    for (image, status, retry) in [
        (Some(TOOLS_IMAGE), 503, ("true", Some("1"))),
        (None, 503, ("true", Some("1"))),
        (Some(PLAIN_IMAGE), 400, ("false", None)),
    ] {
        for state in [
            SandboxState::Paused,
            SandboxState::Running,
            SandboxState::Pausing,
        ] {
            let id = h.backend.insert(state);
            h.backend
                .update(&id, |r| r.tools_image = image.map(str::to_owned));
            let read = h.call("GET", &format!("/sandboxes/{id}"), None).await;
            assert_eq!(read.status, 200, "{read:?}");
            assert_eq!(read.body["envdVersion"], "0.0.0");

            let before = (h.backend.ops().len(), h.backend.sandbox(&id));
            for path in ["/sandboxes", "/v2/sandboxes"] {
                let path = format!("{path}/{id}/connect");
                let reply = h.call("POST", &path, Some(json!({"timeout": 900}))).await;
                assert_eq!(reply.status, status, "{reply:?}");
                assert!(reply.error_message().contains(&id), "{reply:?}");
                let headers = (
                    reply.header(SHOULD_RETRY_HEADER).unwrap(),
                    reply.header("retry-after"),
                );
                assert_eq!(headers, retry);
            }
            // It is neither resumed nor extended.
            assert_eq!(h.backend.ops()[before.0..], ["get", "get"]);
            assert_eq!(h.backend.sandbox(&id), before.1);
        }
    }
}

#[tokio::test]
async fn one_sandbox_of_an_unknown_release_hides_no_other() {
    let h = Harness::new();
    let ids: Vec<String> = (0..3)
        .map(|_| h.backend.insert(SandboxState::Running))
        .collect();
    h.backend.update(&ids[0], |r| {
        r.tools_image = Some(format!("sha256:{}", "f".repeat(64)));
    });
    // A native create of a template without the SDK daemon.
    h.backend.update(&ids[1], |r| r.tools_image = None);
    let reply = h.call("GET", "/v2/sandboxes", None).await;
    assert_eq!(reply.status, 200, "{reply:?}");
    let releases: Vec<&str> = reply
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["envdVersion"].as_str().unwrap())
        .collect();
    assert_eq!(releases, ["0.0.0", "0.0.0", ENVD_RELEASE]);
}

#[tokio::test]
async fn a_sandbox_that_runs_is_read_while_no_template_is() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    for call in [
        h.call("GET", &format!("/sandboxes/{id}"), None).await,
        h.call("GET", "/v2/sandboxes", None).await,
        h.call(
            "POST",
            &format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 0})),
        )
        .await,
    ] {
        assert_eq!(call.status, 200, "{call:?}");
        let body = call.body.get(0).unwrap_or(&call.body);
        assert_eq!(body["templateID"], "tenant01/base:2");
    }
    assert!(!h.backend.ops().contains(&"resolve_template"));
}

// ---------------------------------------------------------------- get

#[tokio::test]
async fn get_answers_the_detail_with_a_fresh_ticket_on_every_call() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    h.backend.update(&id, |r| {
        r.effective_lifecycle.on_expiry = Some(ExpiryAction::Pause);
    });
    let first = h.call("GET", &format!("/sandboxes/{id}"), None).await;
    assert_eq!(first.status, 200, "{first:?}");
    let body = &first.body;
    assert_eq!(body["sandboxID"], id);
    assert_eq!(body["templateID"], "tenant01/base:2");
    assert_eq!(body["clientID"], "");
    assert_eq!(body["state"], "running");
    assert_eq!(body["domain"], SDK_DOMAIN);
    assert_eq!(body["envdVersion"], ENVD_RELEASE);
    assert_eq!(body["envdAccessToken"], "ticket-1");
    // An absent auto-resume reads true.
    assert_eq!(
        body["lifecycle"],
        json!({"autoResume": true, "onTimeout": "pause"})
    );
    let second = h.call("GET", &format!("/sandboxes/{id}"), None).await;
    assert_eq!(second.body["envdAccessToken"], "ticket-2");
    assert_eq!(h.backend.tickets().len(), 2);
}

#[tokio::test]
async fn get_maps_each_state() {
    let h = Harness::new();
    let creating = h.backend.insert(SandboxState::Creating);
    let archiving = h.backend.insert(SandboxState::Archiving);
    let quarantined = h.backend.insert(SandboxState::Quarantined);
    let reply = h.call("GET", &format!("/sandboxes/{creating}"), None).await;
    assert_eq!(reply.body["state"], "running");
    let reply = h
        .call("GET", &format!("/sandboxes/{archiving}"), None)
        .await;
    assert_eq!(reply.body["state"], "paused");
    assert_eq!(reply.body["lifecycle"]["onTimeout"], "kill");
    let reply = h
        .call("GET", &format!("/sandboxes/{quarantined}"), None)
        .await;
    assert_eq!(reply.status, 404);
}

#[tokio::test]
async fn another_tenant_sandbox_or_an_id_that_does_not_parse_answers_404() {
    let h = Harness::new();
    let theirs = h.backend.insert_for("tenant02", SandboxState::Running);
    for path in [
        format!("/sandboxes/{theirs}"),
        "/sandboxes/sbx-123".to_owned(),
        "/sandboxes/AR1-TENANT01-0000000000000000000000001-NODE0001".to_owned(),
        format!("/sandboxes/{}", "x".repeat(300)),
    ] {
        let reply = h.call("GET", &path, None).await;
        assert_eq!(reply.status, 404, "{path}");
        assert!(reply.error_message().len() < 100);
    }
    // No ID that is not the caller's reached the backend.
    assert!(h.backend.calls().is_empty());
    let reply = h.call("GET", &format!("/sandboxes/{UNKNOWN}"), None).await;
    assert_eq!(reply.status, 404);
}

// ---------------------------------------------------------------- kill

#[tokio::test]
async fn kill_answers_204_and_a_second_kill_404() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    let reply = h.call("DELETE", &format!("/sandboxes/{id}"), None).await;
    assert_eq!(reply.status, 204);
    assert_eq!(reply.body, serde_json::Value::Null);
    assert!(h.backend.is_ended(&id));
    let reply = h.call("DELETE", &format!("/sandboxes/{id}"), None).await;
    assert_eq!(reply.status, 404);
    // Each native mutation carries a key of its own.
    let keys: Vec<String> = h
        .backend
        .calls()
        .into_iter()
        .filter_map(|c| c.key)
        .collect();
    assert_eq!(keys.len(), 2);
    assert_ne!(keys[0], keys[1]);
    assert!(keys.iter().all(|k| k.starts_with("e2b-") && k.len() == 36));
    let path = format!("/sandboxes/{id}/pause");
    assert_eq!(h.call("POST", &path, None).await.status, 404);
}

// ---------------------------------------------------------------- pause

#[tokio::test]
async fn pause_answers_204_and_memory_false_takes_a_filesystem_only_pause() {
    let h = Harness::new();
    let a = h.backend.insert(SandboxState::Running);
    let b = h.backend.insert(SandboxState::Running);
    assert_eq!(
        h.call("POST", &format!("/sandboxes/{a}/pause"), None)
            .await
            .status,
        204
    );
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{b}/pause"),
            Some(json!({"memory": false})),
        )
        .await;
    assert_eq!(reply.status, 204);
    let pauses = h.backend.pauses();
    assert_eq!(pauses[0].kind, None);
    assert_eq!(pauses[1].kind, Some(PauseKind::FilesystemOnly));
    assert_eq!(
        h.backend.sandbox(&b).unwrap().pause_kind,
        Some(PauseKind::FilesystemOnly)
    );
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{a}/pause"),
            Some(json!({"memory": true})),
        )
        .await;
    // A second pause of a sandbox its node holds paused answers the record: 204.
    assert_eq!(reply.status, 204);
}

#[tokio::test]
async fn a_second_pause_of_an_archived_sandbox_answers_409() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Paused);
    h.backend.update(&id, |r| r.archived = true);
    let reply = h
        .call("POST", &format!("/sandboxes/{id}/pause"), None)
        .await;
    assert_eq!(reply.status, 409);
}

/// The SDK reads a 409 on a pause as "it is paused": its caller would count on a sandbox that runs on, costs
/// money and ends at its deadline.
#[tokio::test]
async fn a_refused_pause_answers_409_only_for_a_sandbox_that_is_paused() {
    let hook = || {
        NativeError::code(
            PublicCode::LifecycleConflict,
            "the guest's before_checkpoint hook aborted: busy",
        )
    };
    let handoff = || {
        NativeError::code_when(
            PublicCode::LifecycleConflict,
            Condition::TransientState,
            "the sandbox moves to another node",
        )
    };
    let superseded = || NativeError::code(PublicCode::OperationSuperseded, "a newer verb runs");
    let resume_first = || NativeError::code(PublicCode::ExplicitResumeRequired, "it is archived");
    for (refused, state, status, should_retry) in [
        (hook(), SandboxState::Running, 503, "false"),
        (handoff(), SandboxState::Running, 503, "true"),
        (superseded(), SandboxState::Snapshotting, 503, "false"),
        (hook(), SandboxState::Forking, 503, "false"),
        (hook(), SandboxState::RollingBack, 503, "false"),
        (hook(), SandboxState::Resuming, 503, "false"),
        (hook(), SandboxState::Creating, 503, "false"),
        (hook(), SandboxState::Restoring, 503, "false"),
        (superseded(), SandboxState::Paused, 409, "false"),
        (resume_first(), SandboxState::Paused, 409, "false"),
        (hook(), SandboxState::Killing, 404, "false"),
        (hook(), SandboxState::Quarantined, 404, "false"),
    ] {
        let h = Harness::new();
        let id = h.backend.insert(state);
        let message = refused.message();
        h.backend.fail("pause", refused);
        let path = format!("/sandboxes/{id}/pause");
        let reply = h.call("POST", &path, None).await;
        assert_eq!(reply.status, status, "{state:?} {reply:?}");
        assert_eq!(reply.header(SHOULD_RETRY_HEADER), Some(should_retry));
        assert_eq!(reply.header("retry-after").is_some(), status == 503);
        if status == 503 {
            let text = reply.error_message();
            assert!(text.contains(&message) && text.contains(&id), "{text}");
        }
        assert_eq!(h.backend.ops(), ["pause", "get"]);
    }

    // The archive holds it and brings it back for somebody else.
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Restoring);
    h.backend.update(&id, |r| r.archived = true);
    h.backend.fail("pause", resume_first());
    let path = format!("/sandboxes/{id}/pause");
    assert_eq!(h.call("POST", &path, None).await.status, 409);

    // It ended meanwhile.
    let id = h.backend.insert(SandboxState::Running);
    h.backend.fail("pause", hook());
    h.backend.overtake("get", None);
    let path = format!("/sandboxes/{id}/pause");
    assert_eq!(h.call("POST", &path, None).await.status, 404);

    // Every other refusal answers as it is, and reads nothing.
    let id = h.backend.insert(SandboxState::Running);
    h.backend.fail(
        "pause",
        NativeError::code(PublicCode::OwnerUnavailable, "the owner is away"),
    );
    let count = h.backend.ops().len();
    let path = format!("/sandboxes/{id}/pause");
    let reply = h.call("POST", &path, None).await;
    assert_eq!(
        (reply.status, reply.error_message()),
        (503, "the owner is away")
    );
    assert_eq!(h.backend.ops()[count..], ["pause"]);
}

/// Another caller's pause is on its way: what it comes to is the answer.
#[tokio::test(start_paused = true)]
async fn a_pause_that_meets_another_waits_for_it() {
    use SandboxState::{Archiving, Paused, Pausing, Running};
    for (states, status) in [
        (vec![Pausing, Pausing, Paused], 409),
        (vec![Archiving, Pausing, Running], 503),
    ] {
        let h = Harness::new();
        let id = h.backend.insert(Pausing);
        h.backend.transitions(&id, states);
        let path = format!("/sandboxes/{id}/pause");
        let reply = h.call("POST", &path, None).await;
        assert_eq!(reply.status, status, "{reply:?}");
        assert_eq!(h.backend.ops(), ["pause", "get", "get", "get"]);
    }

    // One that never ends: the answer comes before the SDK gives the call up.
    let h = Harness::new();
    let id = h.backend.insert(Pausing);
    let began = tokio::time::Instant::now();
    let path = format!("/sandboxes/{id}/pause");
    let reply = h.call("POST", &path, None).await;
    assert_eq!(began.elapsed(), Duration::from_secs(50));
    assert_eq!(reply.status, 503, "{reply:?}");
    assert!(reply.error_message().contains("pausing"));
    assert_eq!(reply.header("retry-after"), Some("15"));
    assert_eq!(reply.header(SHOULD_RETRY_HEADER), Some("true"));
}

/// The look at an archived pause's operation meets a conflict: that is no word on the sandbox either.
#[tokio::test(start_paused = true)]
async fn a_conflict_on_the_way_of_an_archived_pause_is_read_from_the_sandbox() {
    for (state, status) in [(SandboxState::Running, 503), (SandboxState::Paused, 409)] {
        let h = Harness::new();
        let id = h.backend.insert(SandboxState::Running);
        h.backend
            .archive_with(vec![operation(OperationState::Running, None)]);
        h.backend.fail(
            "operation",
            NativeError::code(PublicCode::RevisionGap, "the revision is gone"),
        );
        h.backend.overtake("get", Some(state));
        let path = format!("/sandboxes/{id}/pause");
        let reply = h.call("POST", &path, None).await;
        assert_eq!(reply.status, status, "{reply:?}");
    }
}

#[tokio::test]
async fn a_pause_the_mounts_do_not_allow_raises_in_the_sdk() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    h.backend.fail(
        "pause",
        NativeError::code(PublicCode::NotCapturable, "a live mount is busy"),
    );
    let reply = h
        .call("POST", &format!("/sandboxes/{id}/pause"), None)
        .await;
    assert_eq!(reply.status, 400);
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/pause"),
            Some(json!({"kind": "memory"})),
        )
        .await;
    assert_eq!(reply.status, 400);
    let raw = h
        .call_raw("POST", &format!("/sandboxes/{id}/pause"), "[]")
        .await;
    assert_eq!(raw.status, 400);
}

#[tokio::test(start_paused = true)]
async fn an_archived_pause_is_polled_until_it_succeeds() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    h.backend.archive_with(vec![
        operation(OperationState::Accepted, None),
        operation(OperationState::Running, None),
        operation(OperationState::Succeeded, None),
    ]);
    let reply = h
        .call("POST", &format!("/sandboxes/{id}/pause"), None)
        .await;
    assert_eq!(reply.status, 204);
    let polls = h
        .backend
        .ops()
        .iter()
        .filter(|op| **op == "operation")
        .count();
    assert_eq!(polls, 2);
}

#[tokio::test(start_paused = true)]
async fn a_failed_archive_answers_503_when_retryable_and_500_otherwise() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    h.backend.archive_with(vec![
        operation(OperationState::Running, None),
        operation(
            OperationState::Failed,
            Some(("the archive store is away", true)),
        ),
    ]);
    let reply = h
        .call("POST", &format!("/sandboxes/{id}/pause"), None)
        .await;
    assert_eq!(reply.status, 503);
    assert_eq!(reply.header("retry-after"), Some("3"));
    assert!(reply.error_message().contains("the archive store is away"));

    let id = h.backend.insert(SandboxState::Running);
    h.backend.archive_with(vec![operation(
        OperationState::Failed,
        Some(("the checkpoint is corrupt", false)),
    )]);
    let reply = h
        .call("POST", &format!("/sandboxes/{id}/pause"), None)
        .await;
    assert_eq!(reply.status, 500);
    assert_eq!(reply.header("retry-after"), None);

    // A 409 would tell the SDK that the sandbox is paused already.
    let id = h.backend.insert(SandboxState::Running);
    let mut conflict = operation(OperationState::Failed, Some(("another verb runs", false)));
    conflict.error.as_mut().unwrap().code = agentrun_api::models::ErrorCode::LifecycleConflict;
    h.backend.archive_with(vec![conflict]);
    let path = format!("/sandboxes/{id}/pause");
    let reply = h.call("POST", &path, None).await;
    assert_eq!(reply.status, 500);
    assert!(reply.error_message().contains("another verb runs"));

    let id = h.backend.insert(SandboxState::Running);
    h.backend
        .archive_with(vec![operation(OperationState::Cancelled, None)]);
    let reply = h
        .call("POST", &format!("/sandboxes/{id}/pause"), None)
        .await;
    assert_eq!(reply.status, 500);
}

#[tokio::test(start_paused = true)]
async fn an_archive_still_running_after_50_s_answers_503() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    h.backend
        .archive_with(vec![operation(OperationState::Running, None)]);
    let started = tokio::time::Instant::now();
    let reply = h
        .call("POST", &format!("/sandboxes/{id}/pause"), None)
        .await;
    assert_eq!(reply.status, 503);
    assert_eq!(reply.header("retry-after"), Some("15"));
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_secs(50) && waited < Duration::from_secs(52),
        "{waited:?}"
    );
    // The backoff grows from 50 ms to 1 s: far fewer polls than one each 50 ms.
    let polls = h
        .backend
        .ops()
        .iter()
        .filter(|op| **op == "operation")
        .count();
    assert!((50..=60).contains(&polls), "{polls}");
}

// ---------------------------------------------------------------- connect

#[tokio::test]
async fn connect_to_a_running_sandbox_extends_where_the_timeout_reaches_past_the_deadline() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    h.backend.update(&id, |r| {
        r.effective_lifecycle.on_expiry = Some(ExpiryAction::Pause);
        r.effective_lifecycle.auto_resume = Some(true);
    });
    // The deadline is 300 s away: 60 s changes nothing.
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 60})),
        )
        .await;
    assert_eq!(reply.status, 200, "{reply:?}");
    assert!(h.backend.patches().is_empty());
    assert!(!h.backend.ops().contains(&"touch"));
    assert_eq!(reply.body["sandboxID"], id);
    assert_eq!(reply.body["templateID"], "tenant01/base:2");
    assert_eq!(reply.body["envdAccessToken"], "ticket-1");
    assert_eq!(reply.body["domain"], SDK_DOMAIN);
    assert!(reply.body.get("alias").is_none());

    // 900 s reaches past it: the TTL becomes 900, the rest of the lifecycle unchanged, and a touch.
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 900})),
        )
        .await;
    assert_eq!(reply.status, 200);
    let patch = h.backend.patches()[0].lifecycle.clone().unwrap();
    assert_eq!(patch.ttl_secs, Some(900));
    assert_eq!(patch.on_expiry, Some(ExpiryAction::Pause));
    assert_eq!(patch.auto_resume, Some(true));
    let record = h.backend.sandbox(&id).unwrap();
    assert_eq!(record.expires_at_ms, Some(h.backend.now() + 900_000));

    // 0 changes nothing.
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 0})),
        )
        .await;
    assert_eq!(reply.status, 200);
    assert_eq!(h.backend.patches().len(), 1);
}

#[tokio::test]
async fn connect_resumes_a_paused_sandbox_whatever_its_auto_resume() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Paused);
    h.backend.update(&id, |r| {
        r.archived = true;
        r.effective_lifecycle.auto_resume = Some(false);
    });
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 30})),
        )
        .await;
    assert_eq!(reply.status, 201, "{reply:?}");
    assert_eq!(h.backend.sandbox(&id).unwrap().state, SandboxState::Running);
    // The resume restarted the TTL of 300 s, which reaches past 30 s: no patch.
    assert!(h.backend.patches().is_empty());
    let ops = h.backend.ops();
    assert_eq!(ops, ["get", "resume", "issue_ticket"]);
}

/// A later release of the SDK has a path of its own for a create and for a connect, sends a key with
/// the create, and means 300 s by a timeout that it leaves out.
#[tokio::test]
async fn the_paths_of_a_later_sdk_serve_the_same_create_and_connect() {
    let h = Harness::new();
    let mut create = sdk_create("base");
    let fields = create.as_object_mut().unwrap();
    fields.remove("timeout");
    fields.remove("secure");
    let reply = h.call("POST", "/v2/sandboxes", Some(create)).await;
    assert_eq!(reply.status, 201, "{reply:?}");
    let id = reply.body["sandboxID"].as_str().unwrap().to_owned();
    assert_eq!(reply.body["envdAccessToken"], "ticket-1");
    let lifecycle = h.backend.sandbox(&id).unwrap().effective_lifecycle;
    assert_eq!(lifecycle.ttl_secs, Some(300));

    let detail = h.call("GET", &format!("/sandboxes/{id}"), None).await;
    for member in ["pausedRetentionSeconds", "expiresAt"] {
        assert!(detail.body[member].is_null(), "{detail:?}");
        assert!(detail.body.as_object().unwrap().contains_key(member));
    }

    let connect = format!("/v2/sandboxes/{id}/connect");
    h.backend
        .update(&id, |r| r.effective_lifecycle.ttl_secs = Some(60));
    h.backend.update(&id, |r| r.state = SandboxState::Paused);
    let reply = h.call("POST", &connect, Some(json!({}))).await;
    assert_eq!(reply.status, 201, "{reply:?}");
    let patch = h.backend.patches()[0].lifecycle.clone().unwrap();
    assert_eq!(patch.ttl_secs, Some(300));
    let reply = h.call("POST", &connect, Some(json!({"timeout": 60}))).await;
    assert_eq!(reply.status, 200, "{reply:?}");
    // What only a later release has is refused by its name.
    for (path, body) in [
        (
            "/v2/sandboxes",
            json!({"templateID": "base", "cpuCount": 2}),
        ),
        (connect.as_str(), json!({"memory": false})),
    ] {
        let reply = h.call("POST", path, Some(body)).await;
        assert_eq!(reply.status, 400, "{reply:?}");
    }
}

/// The lifetime the sandbox was created with ends sooner than the one asked for now.
#[tokio::test]
async fn connect_gives_a_resumed_sandbox_the_timeout_it_names() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Paused);
    h.backend
        .update(&id, |r| r.effective_lifecycle.ttl_secs = Some(60));
    let path = format!("/sandboxes/{id}/connect");
    let reply = h.call("POST", &path, Some(json!({"timeout": 600}))).await;
    assert_eq!(reply.status, 201, "{reply:?}");
    let record = h.backend.sandbox(&id).unwrap();
    assert_eq!(record.state, SandboxState::Running);
    assert_eq!(record.expires_at_ms, Some(h.backend.now() + 600_000));
}

#[tokio::test(start_paused = true)]
async fn connect_waits_out_a_pause_then_resumes() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Pausing);
    h.backend.transitions(
        &id,
        vec![
            SandboxState::Pausing,
            SandboxState::Pausing,
            SandboxState::Paused,
        ],
    );
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 60})),
        )
        .await;
    assert_eq!(reply.status, 201, "{reply:?}");
    let gets = h.backend.ops().iter().filter(|op| **op == "get").count();
    assert_eq!(gets, 3);
}

#[tokio::test(start_paused = true)]
async fn connect_to_a_sandbox_still_pausing_after_50_s_answers_503() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Archiving);
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 60})),
        )
        .await;
    assert_eq!(reply.status, 503);
    assert_eq!(reply.header("retry-after"), Some("15"));
    assert!(reply.error_message().contains("archiving"));
    assert!(!h.backend.ops().contains(&"resume"));
}

/// The archive of a sandbox comes back on a node, asked for by somebody else.
#[tokio::test(start_paused = true)]
async fn connect_joins_a_restore_and_gives_up_before_the_sdk_does() {
    let h = Harness::new();
    let restoring = || {
        let id = h.backend.insert(SandboxState::Restoring);
        h.backend.update(&id, |r| r.archived = true);
        id
    };
    let id = restoring();
    let read = h.call("GET", &format!("/sandboxes/{id}"), None).await;
    assert_eq!(read.body["state"], "paused", "{read:?}");
    let connect = async |id: &str| {
        let path = format!("/sandboxes/{id}/connect");
        h.call("POST", &path, Some(json!({"timeout": 30}))).await
    };
    h.backend.resume_takes(Duration::from_secs(20));
    let reply = connect(&id).await;
    assert_eq!(reply.status, 201, "{reply:?}");
    assert!(reply.body["envdAccessToken"].is_string());

    h.backend.resume_takes(Duration::from_secs(90));
    let began = tokio::time::Instant::now();
    let reply = connect(&restoring()).await;
    assert_eq!(reply.status, 503, "{reply:?}");
    assert_eq!(began.elapsed(), Duration::from_secs(50));
    assert!(reply.error_message().contains("restoring"));
}

/// A sandbox at its deadline pauses or ends between the read of a call and its change.
#[tokio::test(start_paused = true)]
async fn a_connect_that_the_deadline_overtakes_resumes_the_sandbox() {
    for op in ["patch", "touch"] {
        let h = Harness::new();
        let id = h.backend.insert(SandboxState::Running);
        h.backend.overtake(op, Some(SandboxState::Paused));
        if op == "patch" {
            // The native change of a paused sandbox may be refused as well.
            h.backend.fail(
                op,
                NativeError::code(PublicCode::ExplicitResumeRequired, "it is paused"),
            );
        }
        let path = format!("/sandboxes/{id}/connect");
        let reply = h.call("POST", &path, Some(json!({"timeout": 900}))).await;
        assert_eq!(reply.status, 201, "{op} {reply:?}");
        let record = h.backend.sandbox(&id).unwrap();
        assert_eq!(record.state, SandboxState::Running);
        assert_eq!(record.expires_at_ms, Some(h.backend.now() + 900_000));

        let id = h.backend.insert(SandboxState::Running);
        h.backend.overtake(op, None);
        let path = format!("/sandboxes/{id}/connect");
        let reply = h.call("POST", &path, Some(json!({"timeout": 900}))).await;
        assert_eq!(reply.status, 404, "{op} {reply:?}");
    }
}

/// A conflict that stays is answered soon; one that passes by itself is waited out.
#[tokio::test(start_paused = true)]
async fn a_connect_does_not_try_a_conflict_for_ever() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Paused);
    let path = format!("/sandboxes/{id}/connect");
    for _ in 0..4 {
        h.backend.fail(
            "resume",
            NativeError::code(PublicCode::LifecycleConflict, "it cannot be resumed"),
        );
    }
    let began = tokio::time::Instant::now();
    let reply = h.call("POST", &path, Some(json!({"timeout": 60}))).await;
    assert_eq!(reply.status, 409, "{reply:?}");
    assert_eq!(reply.header(SHOULD_RETRY_HEADER), Some("false"));
    assert!(began.elapsed() < Duration::from_secs(1));

    let moving = || {
        NativeError::code_when(
            PublicCode::LifecycleConflict,
            Condition::TransientState,
            "it moves to another node",
        )
    };
    for _ in 0..8 {
        h.backend.fail("resume", moving());
    }
    let reply = h.call("POST", &path, Some(json!({"timeout": 60}))).await;
    assert_eq!(reply.status, 201, "{reply:?}");
}

#[tokio::test]
async fn connect_refusals() {
    let h = Harness::new();
    let killing = h.backend.insert(SandboxState::Killing);
    let running = h.backend.insert(SandboxState::Running);
    let cases = [
        (
            format!("/sandboxes/{killing}/connect"),
            Some(json!({"timeout": 60})),
            404,
        ),
        (
            format!("/sandboxes/{UNKNOWN}/connect"),
            Some(json!({"timeout": 60})),
            404,
        ),
        (format!("/sandboxes/{running}/connect"), None, 400),
        (
            format!("/sandboxes/{running}/connect"),
            Some(json!({})),
            400,
        ),
        (
            format!("/sandboxes/{running}/connect"),
            Some(json!({"timeout": 604_801})),
            400,
        ),
    ];
    for (path, body, status) in cases {
        let reply = h.call("POST", &path, body.clone()).await;
        assert_eq!(reply.status, status, "{path} {body:?}");
    }
}

// ---------------------------------------------------------------- timeout

#[tokio::test]
async fn timeout_sets_the_ttl_and_moves_the_deadline_sooner_or_later() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    h.backend.advance_ms(10_000);
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/timeout"),
            Some(json!({"timeout": 30})),
        )
        .await;
    assert_eq!(reply.status, 204);
    let record = h.backend.sandbox(&id).unwrap();
    assert_eq!(record.effective_lifecycle.ttl_secs, Some(30));
    // Sooner than the 300 s it held.
    assert_eq!(record.expires_at_ms, Some(h.backend.now() + 30_000));
    // The same timeout again patches nothing but still touches.
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/timeout"),
            Some(json!({"timeout": 30})),
        )
        .await;
    assert_eq!(reply.status, 204);
    assert_eq!(h.backend.patches().len(), 1);
    assert_eq!(
        h.backend.ops().iter().filter(|op| **op == "touch").count(),
        2
    );
}

#[tokio::test]
async fn timeout_of_a_paused_sandbox_answers_404() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Paused);
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/timeout"),
            Some(json!({"timeout": 30})),
        )
        .await;
    assert_eq!(reply.status, 404);
    assert!(reply.error_message().ends_with("is paused"));
    h.backend.update(&id, |r| r.archived = true);
    let path = format!("/sandboxes/{id}/timeout");
    let archived = h.call("POST", &path, Some(json!({"timeout": 30}))).await;
    assert_eq!(archived.status, 404, "an archived one is a paused one");
    assert!(h.backend.patches().is_empty());
}

#[tokio::test]
async fn a_timeout_that_the_deadline_overtakes_says_what_became_of_the_sandbox() {
    for op in ["patch", "touch"] {
        for (state, status, message) in [
            (Some(SandboxState::Paused), 404, "is paused"),
            (None, 404, "ended"),
        ] {
            let h = Harness::new();
            let id = h.backend.insert(SandboxState::Running);
            h.backend.overtake(op, state);
            let path = format!("/sandboxes/{id}/timeout");
            let reply = h.call("POST", &path, Some(json!({"timeout": 30}))).await;
            assert_eq!(reply.status, status, "{op} {reply:?}");
            assert!(reply.error_message().contains(message), "{op} {reply:?}");
        }
        // It runs: the change is made once more, and no further.
        let refused = || NativeError::code(PublicCode::OperationSuperseded, "a newer change");
        let h = Harness::new();
        let id = h.backend.insert(SandboxState::Running);
        let path = format!("/sandboxes/{id}/timeout");
        h.backend.fail(op, refused());
        let reply = h.call("POST", &path, Some(json!({"timeout": 30}))).await;
        assert_eq!(reply.status, 204, "{op} {reply:?}");
        h.backend.fail("touch", refused());
        h.backend.fail("touch", refused());
        let reply = h.call("POST", &path, Some(json!({"timeout": 40}))).await;
        assert_eq!(reply.status, 409, "{op} {reply:?}");
    }
}

#[tokio::test]
async fn timeout_refusals() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    for body in [
        json!({"timeout": 0}),
        json!({"timeout": 604_801}),
        json!({}),
        json!({"timeout": 5, "x": 1}),
    ] {
        let reply = h
            .call(
                "POST",
                &format!("/sandboxes/{id}/timeout"),
                Some(body.clone()),
            )
            .await;
        assert_eq!(reply.status, 400, "{body}");
    }
    assert!(h.backend.patches().is_empty());
}

// ---------------------------------------------------------------- metrics

#[tokio::test]
async fn metrics_answer_one_sample_of_the_daemon() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    let reply = h
        .call(
            "GET",
            &format!("/sandboxes/{id}/metrics?start=1700000000&end=1700000600"),
            None,
        )
        .await;
    assert_eq!(reply.status, 200, "{reply:?}");
    let samples = reply.body.as_array().unwrap();
    assert_eq!(samples.len(), 1);
    let sample = &samples[0];
    // Sampled 750 ms after the start: whole seconds.
    assert_eq!(sample["timestamp"], "2026-05-28T20:26:40Z");
    assert_eq!(sample["timestampUnix"], START_MS / 1_000);
    assert_eq!(sample["cpuCount"], 2);
    assert_eq!(sample["cpuUsedPct"], 12.5);
    assert_eq!(sample["memUsed"], 536_870_912u64);
    assert_eq!(sample["memTotal"], 2_147_483_648u64);
    assert_eq!(sample["memCache"], 1_048_576);
    // Not reported: 0.
    assert_eq!(sample["diskUsed"], 0);
    assert_eq!(sample["diskTotal"], 4_294_967_296u64);
}

#[tokio::test]
async fn metrics_refusals() {
    let h = Harness::new();
    let running = h.backend.insert(SandboxState::Running);
    let paused = h.backend.insert(SandboxState::Paused);
    let reply = h
        .call("GET", &format!("/sandboxes/{paused}/metrics"), None)
        .await;
    assert_eq!(reply.status, 409);
    for query in ["start=soon", "end=1.5", "step=60"] {
        let reply = h
            .call(
                "GET",
                &format!("/sandboxes/{running}/metrics?{query}"),
                None,
            )
            .await;
        assert_eq!(reply.status, 400, "{query}");
    }
    h.backend.set_envd(None);
    let reply = h
        .call("GET", &format!("/sandboxes/{running}/metrics"), None)
        .await;
    assert_eq!(reply.status, 503);
    assert_eq!(reply.header("retry-after"), Some("1"));
}

// ---------------------------------------------------------------- the error matrix over HTTP

#[tokio::test]
async fn every_native_code_answers_its_e2b_status_on_a_read() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    for code in PublicCode::ALL {
        let expected = agentrun_cp_e2b::matrix::e2b_status(code.answer());
        h.backend
            .fail("get", NativeError::code(*code, format!("native {code}")));
        let reply = h.call("GET", &format!("/sandboxes/{id}"), None).await;
        assert_eq!(reply.status, expected, "{code}");
        assert_eq!(reply.error_message(), format!("native {code}"));
        let retry = reply.header("retry-after");
        assert_eq!(
            retry.is_some(),
            matches!(expected, 429 | 503),
            "{code}: {retry:?}"
        );
        let should_retry = if code.answer().retryable {
            "true"
        } else {
            "false"
        };
        assert_eq!(
            reply.header(SHOULD_RETRY_HEADER),
            Some(should_retry),
            "{code}"
        );
    }
    // An answer that is no error says nothing of it.
    let reply = h.call("GET", &format!("/sandboxes/{id}"), None).await;
    assert_eq!(
        (reply.status, reply.header(SHOULD_RETRY_HEADER)),
        (200, None)
    );
}

#[tokio::test]
async fn the_sdk_reads_the_statuses_it_branches_on() {
    let h = Harness::new();
    let id = h.backend.insert(SandboxState::Running);
    // kill 404 → the SDK returns False.
    h.backend
        .fail("kill", NativeError::code(PublicCode::Gone, "ended"));
    assert_eq!(
        h.call("DELETE", &format!("/sandboxes/{id}"), None)
            .await
            .status,
        404
    );
    // pause 409 → the SDK treats it as success, so it is one: the archive holds the sandbox.
    let archived = h.backend.insert(SandboxState::Paused);
    h.backend.fail(
        "pause",
        NativeError::code(PublicCode::ExplicitResumeRequired, "archived"),
    );
    assert_eq!(
        h.call("POST", &format!("/sandboxes/{archived}/pause"), None)
            .await
            .status,
        409
    );
    // connect 404 → SandboxNotFoundException.
    h.backend
        .fail("get", NativeError::code(PublicCode::NotFound, "gone"));
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/connect"),
            Some(json!({"timeout": 1})),
        )
        .await;
    assert_eq!(reply.status, 404);
    // Any 429 → RateLimitException.
    h.backend.fail(
        "touch",
        NativeError::code(PublicCode::QuotaExceeded, "quota"),
    );
    let reply = h
        .call(
            "POST",
            &format!("/sandboxes/{id}/timeout"),
            Some(json!({"timeout": 10})),
        )
        .await;
    assert_eq!(reply.status, 429);
}

// ---------------------------------------------------------------- mounted under a prefix

#[tokio::test]
async fn the_facade_serves_under_the_prefix_an_api_server_nests_it_at() {
    let h = Harness::mounted(Some("/e2b"));
    let id = h.backend.insert(SandboxState::Running);
    let reply = h.call("GET", &format!("/e2b/sandboxes/{id}"), None).await;
    assert_eq!(reply.status, 200, "{reply:?}");
    assert_eq!(reply.body["sandboxID"], id);
    let reply = h
        .call("POST", "/e2b/sandboxes", Some(sdk_create("base")))
        .await;
    assert_eq!(reply.status, 201);
    assert_eq!(reply.header("ratelimit-limit"), Some("10"));
    // An unserved route names its path below the prefix, as the client's own route.
    let reply = h
        .call("POST", &format!("/e2b/sandboxes/{id}/resume"), None)
        .await;
    assert_eq!(reply.status, 501);
    assert_eq!(
        reply.error_message(),
        format!("POST /sandboxes/{id}/resume is not served by this deployment")
    );
    let reply = h.call_as(None, "GET", "/e2b/v2/sandboxes", None).await;
    assert_eq!(reply.status, 401);
}
