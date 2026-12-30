#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The public API on a standalone node: the cell's shape over the engine, tickets from the
//! standalone signer, idempotent replays, and `unsupported_combination` for the rest.

mod support;

use agentrun_api::models as public;
use agentrun_api::validate::Validated;
use http::StatusCode;
use serde_json::{Value, json};
use support::{OTHER_TOKEN, TEMPLATE, TENANT_TOKEN, TestNode, call, tenant};

fn valid<T: Validated>(body: &Value) {
    if let Err(violation) = T::validate(body) {
        panic!("{} breaks its schema: {violation}\n{body:#}", T::NAME);
    }
}

fn key() -> String {
    format!("key-{}", agentrun_identity::Uuid::now_v7())
}

async fn create(router: &axum::Router) -> String {
    let answer = call(
        router,
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({"source": {"kind": "boot", "template": TEMPLATE}, "labels": {"app": "x"}})),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    answer.body["sandbox_id"].as_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_answers_the_record_with_its_first_connect_ticket() {
    let node = TestNode::new();
    let router = node.router();
    let answer = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({
            "source": {"kind": "boot", "template": TEMPLATE, "vcpus": 1, "mem_mib": 512},
            "lifecycle": {"ttl_secs": 600},
            "timeout_secs": 30,
        })),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    valid::<public::Sandbox>(&answer.body);
    let id = answer.body["sandbox_id"].as_str().unwrap();
    assert_eq!(
        answer.headers["location"],
        format!("/v1/sandboxes/{id}").as_str()
    );
    assert_eq!(answer.body["state"], "running");
    assert_eq!(answer.body["tenant_id"], tenant().as_str());
    assert_eq!(answer.body["vcpus"], 1);
    assert_eq!(answer.body["mem_mib"], 512);
    assert_eq!(answer.body["served_from"], "template");
    assert!(
        answer.body["connect_ticket"]
            .as_str()
            .unwrap()
            .starts_with("atk1.")
    );
    assert!(answer.body["ticket_expires_at"].as_u64().unwrap() > 0);
    assert!(answer.body["expires_at_ms"].as_u64().is_some());
    assert_eq!(
        answer.body["data_plane"]["endpoint"],
        "https://node1.example:7443"
    );
    assert_eq!(answer.body["class"], "latency_sensitive");
    assert_eq!(answer.body["limits"], json!({}));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_record_answers_the_class_and_limits_its_create_asked_for() {
    let node = TestNode::new();
    let router = node.router();
    let rate = json!({"bytes_per_sec": 1_048_576});
    let answer = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({
            "source": {"kind": "boot", "template": TEMPLATE, "vcpus": 1, "mem_mib": 512},
            "class": "best_effort",
            "limits": {"disk": rate, "flows": {"new_per_sec": 5}},
        })),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    assert_eq!(answer.body["class"], "best_effort");
    let disk = &answer.body["limits"]["disk"];
    assert_eq!(disk["bytes_per_sec"], 1_048_576, "{:#}", answer.body);
    assert!(disk["burst_secs"].as_u64().is_some(), "{:#}", answer.body);
    assert!(
        answer.body["limits"].get("egress").is_none(),
        "{:#}",
        answer.body
    );
    let id = answer.body["sandbox_id"].as_str().unwrap();
    let read = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{:#}", read.body);
    valid::<public::Sandbox>(&read.body);
    assert_eq!(read.body["class"], "best_effort");
    assert_eq!(read.body["limits"], answer.body["limits"]);
    assert_eq!(read.body["limits"]["flows"], json!({"new_per_sec": 5}));
    // A child is what its parent is.
    let forked = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:fork"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"count": 1})),
    )
    .await;
    assert_eq!(forked.status, StatusCode::CREATED, "{:#}", forked.body);
    let child = &forked.body["sandboxes"][0];
    assert_eq!(child["class"], "best_effort");
    assert_eq!(child["limits"], answer.body["limits"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_of_what_the_node_cannot_run_is_refused() {
    let node = TestNode::new();
    let router = node.router();
    let answer = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({"source": {"kind": "boot", "template": TEMPLATE}, "toolkits": [{"toolkit": "t", "mount_path": "/t"}]})),
    )
    .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{:#}", answer.body);
    assert!(
        ["unsupported_combination", "invalid_request"].contains(&answer.code()),
        "{:#}",
        answer.body
    );
    let answer = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({"source": {"kind": "boot", "template": TEMPLATE}, "diagnostics": {"enabled": true, "top_n": 4}})),
    )
    .await;
    assert!(answer.status.is_success(), "{:#}", answer.body);
    // A recorded sandbox's read answers what its node stored: nothing yet.
    let id = answer.body["sandbox_id"].as_str().unwrap().to_owned();
    let read = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{id}/diagnostics?from_ms=0&limit=10"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{:#}", read.body);
    assert_eq!(read.body["sandbox_id"], id.as_str());
    assert_eq!(read.body["samples"], json!([]));
    assert_eq!(read.body["truncated"], false);
    let bad = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{id}/diagnostics?limit=0"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(bad.code(), "invalid_request", "{:#}", bad.body);
    let answer = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({"source": 1})),
    )
    .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.code(), "invalid_request");
    assert!(answer.body["request_id"].is_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn list_and_get_answer_the_tenant_s_sandboxes_only() {
    let node = TestNode::new();
    let router = node.router();
    let first = create(&router).await;
    let second = create(&router).await;
    node.create_for(support::other_tenant());
    let list = call(
        &router,
        "GET",
        "/v1/sandboxes?limit=1",
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "{:#}", list.body);
    valid::<public::SandboxList>(&list.body);
    let mut ids = [first.clone(), second.clone()];
    ids.sort();
    assert_eq!(list.body["sandboxes"][0]["sandbox_id"], ids[0].as_str());
    assert_eq!(list.body["sandboxes"][0]["data_plane"], Value::Null);
    let cursor = list.body["next_cursor"].as_str().unwrap().to_owned();
    let rest = call(
        &router,
        "GET",
        &format!("/v1/sandboxes?cursor={cursor}&state=running&label=app:x"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(rest.body["sandboxes"].as_array().unwrap().len(), 1);
    assert_eq!(rest.body["next_cursor"], Value::Null);

    let got = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{first}"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(got.status, StatusCode::OK);
    valid::<public::Sandbox>(&got.body);
    assert_eq!(got.body["data_plane"]["mode"], "redirect");
    let foreign = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{first}"),
        Some(OTHER_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(foreign.code(), "not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_kills_and_its_repeat_replays_the_final_record() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    let missing = call(
        &router,
        "DELETE",
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(
        missing.status,
        StatusCode::BAD_REQUEST,
        "a mutation carries its key"
    );
    let key = key();
    let deleted = call(
        &router,
        "DELETE",
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key)],
        None,
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK, "{:#}", deleted.body);
    valid::<public::Sandbox>(&deleted.body);
    assert_eq!(deleted.body["state"], "killing");
    assert!(!deleted.replayed());
    let again = call(
        &router,
        "DELETE",
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key)],
        None,
    )
    .await;
    assert_eq!(again.status, StatusCode::OK);
    assert!(again.replayed());
    // A repeat under another key answers the final record again.
    let other = self::key();
    let repeat = call(
        &router,
        "DELETE",
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &other)],
        None,
    )
    .await;
    assert_eq!(repeat.status, StatusCode::OK, "{:#}", repeat.body);
    valid::<public::Sandbox>(&repeat.body);
    assert_eq!(repeat.body["state"], "killing");
    // A read of the ended sandbox answers `gone` while its row exists.
    let gone = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(gone.status, StatusCode::GONE, "{:#}", gone.body);
    assert_eq!(gone.code(), "gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_resume_touch_and_snapshot_rollback_run_on_the_engine() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    let pause_key = key();
    let paused = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:pause"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &pause_key)],
        None,
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK, "{:#}", paused.body);
    valid::<public::Sandbox>(&paused.body);
    assert_eq!(paused.body["state"], "paused");
    let replay = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:pause"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &pause_key)],
        None,
    )
    .await;
    assert!(replay.replayed());
    let conflict = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:pause"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &pause_key)],
        Some(json!({"drop_page_cache": true})),
    )
    .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.code(), "idempotency_conflict");

    let resumed = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:resume"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        None,
    )
    .await;
    assert_eq!(resumed.status, StatusCode::OK, "{:#}", resumed.body);
    assert_eq!(resumed.body["state"], "running");

    let touched = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:touch"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        None,
    )
    .await;
    assert_eq!(touched.status, StatusCode::OK, "{:#}", touched.body);

    let snapshot = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:snapshot"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({})),
    )
    .await;
    assert_eq!(snapshot.status, StatusCode::OK, "{:#}", snapshot.body);
    valid::<public::Snapshot>(&snapshot.body);
    assert_eq!(snapshot.body["state"], "ready");
    assert_eq!(snapshot.body["sandbox_id"], id.as_str());
    let artifact = snapshot.body["artifact_id"].as_str().unwrap();
    let rolled = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:rollback"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"snapshot_id": artifact})),
    )
    .await;
    assert_eq!(rolled.status, StatusCode::OK, "{:#}", rolled.body);
    assert_eq!(rolled.body["state"], "running");
    assert_ne!(rolled.body["execution_id"], resumed.body["execution_id"]);

    let archived = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:pause"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"retention": "archived"})),
    )
    .await;
    assert_eq!(archived.status, StatusCode::BAD_REQUEST);
    assert_eq!(archived.code(), "unsupported_combination");
}

#[tokio::test(flavor = "multi_thread")]
async fn resize_reaches_the_size_asked() {
    let node = TestNode::new();
    let sandbox = node.create_resizable();
    let answer = call(
        &node.router(),
        "POST",
        &format!("/v1/sandboxes/{sandbox}:resize"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"vcpus": 3})),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
    assert_eq!(answer.body["vcpus"], 3);
    assert_eq!(answer.body["vcpus_resize"]["max_vcpus"], 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn tickets_are_signed_by_the_standalone_signer() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    let connect = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}/connect"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(connect.status, StatusCode::OK, "{:#}", connect.body);
    valid::<public::ConnectTicket>(&connect.body);
    assert_eq!(connect.body["sandbox_id"], id.as_str());
    let token = connect.body["ticket"].as_str().unwrap();
    let key = agentrun_ticket::TicketIssuer::new(
        agentrun_ticket::KeyId::parse("k1").unwrap(),
        &[7u8; 32],
    )
    .issuer_key();
    let keys = agentrun_ticket::KeySet::new([key]).unwrap();
    let verifier =
        agentrun_ticket::OfflineVerifier::new(keys, agentrun_ticket::DEFAULT_CLOCK_SKEW_SECS);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let ticket = verifier.verify(token, now).unwrap();
    assert_eq!(ticket.sandbox_id().to_string(), id);

    let ingress = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}/ingress"),
        Some(TENANT_TOKEN),
        &[],
        Some(json!({"port": 8080, "ttl_secs": 60})),
    )
    .await;
    assert_eq!(ingress.status, StatusCode::OK, "{:#}", ingress.body);
    valid::<public::IngressTicket>(&ingress.body);
    let port = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}/ports/3389/ticket"),
        Some(TENANT_TOKEN),
        &[],
        Some(json!({})),
    )
    .await;
    assert_eq!(port.status, StatusCode::OK, "{:#}", port.body);
    valid::<public::PortTicket>(&port.body);
    assert_eq!(port.body["port"], 3389);
    let token = port.body["ticket"].as_str().unwrap();
    let ticket = verifier.verify(token, now).unwrap();
    assert_eq!(ticket.kind().profile(), "port");
    assert!((28_795..=28_805).contains(&(ticket.expires_at() - now)));
    for (path, body) in [
        ("ports/49983/ticket", json!({})),
        ("ports/0/ticket", json!({})),
        ("ports/70000/ticket", json!({})),
        ("ports/3389/ticket", json!({"ttl_secs": 59})),
    ] {
        let path = format!("/v1/sandboxes/{id}/{path}");
        let refused = call(&router, "POST", &path, Some(TENANT_TOKEN), &[], Some(body)).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{path}");
    }

    let url = ingress.body["url"].as_str().unwrap();
    assert!(
        url.starts_with(&format!(
            "https://node1.example:7443/sandbox/{id}/8080/?cap=atk1."
        )),
        "{url}"
    );

    let foreign = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}/connect"),
        Some(OTHER_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_standalone_node_cannot_do_answers_unsupported_and_an_unknown_action_501() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    for (method, path, body) in [
        (
            "POST",
            format!("/v1/sandboxes/{id}:fork"),
            Some(json!({"count": 1, "publish": true})),
        ),
        (
            "GET",
            format!("/v1/operations/{}", agentrun_identity::Uuid::now_v7()),
            None,
        ),
        (
            "PUT",
            "/v1/templates/acme/base".to_owned(),
            Some(json!({"backend": "firecracker"})),
        ),
        (
            "POST",
            "/v1/toolkits".to_owned(),
            Some(json!({"name": "t"})),
        ),
    ] {
        let answer = call(
            &router,
            method,
            &path,
            Some(TENANT_TOKEN),
            &[("idempotency-key", &key())],
            body,
        )
        .await;
        assert_eq!(
            answer.status,
            StatusCode::BAD_REQUEST,
            "{method} {path}: {:#}",
            answer.body
        );
        assert!(
            ["unsupported_combination", "invalid_request"].contains(&answer.code()),
            "{method} {path}: {:#}",
            answer.body
        );
    }
    let unknown = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:levitate"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_IMPLEMENTED);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bearer_that_names_no_tenant_is_refused() {
    let node = TestNode::new();
    let router = node.router();
    for token in [None, Some("wrong"), Some(support::CONTROL)] {
        let answer = call(&router, "GET", "/v1/sandboxes", token, &[], None).await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{token:?}");
        assert_eq!(answer.code(), "unauthenticated");
        assert!(answer.body["request_id"].is_string());
    }
}

/// The two fields of an answer that tell how its start went: what served it, and the outcome of
/// its application's start.
fn start_of(sandbox: &Value) -> (Option<&str>, Option<&str>) {
    (
        sandbox["served_from"].as_str(),
        sandbox["application_start"].as_str(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn each_answer_of_a_start_says_how_the_application_started_and_no_other_answer_does() {
    let node = TestNode::new();
    let router = node.router();
    let boot = json!({"source": {"kind": "boot", "template": TEMPLATE}});
    let created = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(boot),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:#}", created.body);
    assert_eq!(start_of(&created.body), (Some("template"), Some("none")));
    let id = created.body["sandbox_id"].as_str().unwrap().to_owned();
    let read = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{:#}", read.body);
    assert_eq!(start_of(&read.body), (None, None));

    let act = |action: &'static str, key: String, body: Value| {
        let (router, path) = (router.clone(), format!("/v1/sandboxes/{id}:{action}"));
        async move {
            let headers = [("idempotency-key", key.as_str())];
            let answer = call(
                &router,
                "POST",
                &path,
                Some(TENANT_TOKEN),
                &headers,
                Some(body),
            )
            .await;
            assert!(answer.status.is_success(), "{action}: {:#}", answer.body);
            answer
        }
    };
    let paused = act("pause", key(), json!({})).await;
    assert_eq!(start_of(&paused.body), (None, None));
    let resumed = act("resume", key(), json!({})).await;
    valid::<public::Sandbox>(&resumed.body);
    assert_eq!(start_of(&resumed.body), (None, Some("restored")));

    act("pause", key(), json!({})).await;
    let (again, restart) = (key(), json!({"restart_application": true}));
    let restarted = act("resume", again.clone(), restart.clone()).await;
    assert_eq!(start_of(&restarted.body), (None, Some("started")));
    let replayed = act("resume", again, restart).await;
    assert!(replayed.replayed());
    assert_eq!(start_of(&replayed.body), (None, Some("started")));

    let snapshot = act("snapshot", key(), json!({})).await;
    let target = json!({"snapshot_id": snapshot.body["artifact_id"]});
    let rolled = act("rollback", key(), target).await;
    assert_eq!(start_of(&rolled.body), (None, Some("restored")));
    let forked = act("fork", key(), json!({"count": 1})).await;
    let child = &forked.body["sandboxes"][0];
    valid::<public::Sandbox>(child);
    assert_eq!(start_of(child), (Some("snapshot"), Some("restored")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_managed_node_serves_no_public_route() {
    let node = TestNode::build(|settings, _| settings.managed = true, true);
    let answer = call(
        &node.router(),
        "GET",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fork_restores_its_children_on_the_node_and_its_repeat_replays() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    let key = key();
    let path = format!("/v1/sandboxes/{id}:fork");
    let headers = [("idempotency-key", key.as_str())];
    let body = json!({"count": 2, "labels": {"child": "yes"}});
    let fork = || {
        call(
            &router,
            "POST",
            &path,
            Some(TENANT_TOKEN),
            &headers,
            Some(body.clone()),
        )
    };
    let answer = fork().await;
    assert_eq!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    let children = answer.body["sandboxes"].as_array().unwrap().clone();
    assert_eq!(children.len(), 2);
    for child in &children {
        assert_eq!(child["state"], "running", "{child:#}");
        assert_ne!(child["sandbox_id"], json!(id));
    }
    let again = fork().await;
    assert_eq!(again.status, StatusCode::CREATED, "{:#}", again.body);
    assert_eq!(
        again.body["sandboxes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|child| child["sandbox_id"].clone())
            .collect::<Vec<_>>(),
        children
            .iter()
            .map(|child| child["sandbox_id"].clone())
            .collect::<Vec<_>>(),
        "a retry answers the children already restored"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_patch_relabels_and_a_sized_resume_is_resized_after_its_restore() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    let patched = call(
        &router,
        "PATCH",
        &format!("/v1/sandboxes/{id}"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"labels": {"team": "b"}, "lifecycle": {"ttl_secs": 600}})),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK, "{:#}", patched.body);
    valid::<public::Sandbox>(&patched.body);
    assert_eq!(patched.body["labels"]["team"], "b");

    let sandbox = node.create_resizable();
    let pause = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{sandbox}:pause"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        None,
    )
    .await;
    assert_eq!(pause.status, StatusCode::OK, "{:#}", pause.body);
    // A size past the boot's maximum is refused before anything is written.
    let refused = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{sandbox}:resume"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"vcpus": 9})),
    )
    .await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{:#}", refused.body);
    let resume_key = key();
    let resumed = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{sandbox}:resume"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &resume_key)],
        Some(json!({"vcpus": 3, "placement": "local"})),
    )
    .await;
    assert_eq!(resumed.status, StatusCode::OK, "{:#}", resumed.body);
    assert_eq!(resumed.body["state"], "running");
    assert_eq!(resumed.body["vcpus"], 3, "resized after the restore");
    // The retry resizes once: it answers the same size.
    let again = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{sandbox}:resume"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &resume_key)],
        Some(json!({"vcpus": 3, "placement": "local"})),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK, "{:#}", again.body);
    assert_eq!(again.body["vcpus"], 3);
}

/// A record says of each change that it happened, and nothing else of the sandbox moves with it.
#[tokio::test(flavor = "multi_thread")]
async fn no_verb_moves_what_a_sandbox_was_created_with() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    let path = format!("/v1/sandboxes/{id}");
    let read = async || {
        let read = call(&router, "GET", &path, Some(TENANT_TOKEN), &[], None).await;
        assert_eq!(read.status, StatusCode::OK, "{:#}", read.body);
        read.body
    };
    let first = read().await;
    let mut last = first["updated_at_ms"].as_u64().unwrap();
    assert!(first["created_at_ms"].as_u64().unwrap() <= last);
    for verb in ["pause", "resume", "snapshot", "pause", "resume"] {
        tokio::time::sleep(std::time::Duration::from_millis(3)).await;
        let path = format!("{path}:{verb}");
        let headers = [("idempotency-key", key())];
        let headers = headers
            .each_ref()
            .map(|(name, value)| (*name, value.as_str()));
        let done = call(&router, "POST", &path, Some(TENANT_TOKEN), &headers, None).await;
        assert_eq!(done.status, StatusCode::OK, "{verb}: {:#}", done.body);
        let now = read().await;
        for field in [
            "tenant_id",
            "template",
            "tools_image",
            "backend",
            "cpu_template",
            "vcpus",
            "mem_mib",
            "disk_mib",
            "vcpus_resize",
            "mem_resize",
            "class",
            "limits",
            "labels",
            "effective_lifecycle",
            "effective_network",
            "created_at_ms",
        ] {
            assert_eq!(now.get(field), first.get(field), "{verb} moved {field}");
        }
        let updated = now["updated_at_ms"].as_u64().unwrap();
        assert!(updated > last || verb == "snapshot", "{verb}");
        last = updated;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_environment_is_read_updated_and_the_application_restarted() {
    let node = TestNode::new();
    let router = node.router();
    let created = call(
        &router,
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({"source": {"kind": "boot", "template": TEMPLATE}, "env": {"A": "1"}})),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:#}", created.body);
    let id = created.body["sandbox_id"].as_str().unwrap().to_owned();
    let read = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{id}/environment"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{:#}", read.body);
    valid::<public::EnvironmentStatus>(&read.body);
    assert_eq!(read.body["names"], json!(["A"]));
    assert_eq!(read.body["revision"], 1);
    let epoch = read.body["epoch"].as_str().unwrap().to_owned();
    let stale = call(
        &router,
        "PUT",
        &format!("/v1/sandboxes/{id}/environment"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"expected_epoch": epoch, "expected_revision": 9, "mode": "replace", "env": {}, "remove": []})),
    )
    .await;
    assert_eq!(stale.status, StatusCode::CONFLICT, "{:#}", stale.body);
    let updated = call(
        &router,
        "PUT",
        &format!("/v1/sandboxes/{id}/environment"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"expected_epoch": epoch, "expected_revision": 1, "mode": "patch", "env": {"B": "2"}, "remove": ["A"]})),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{:#}", updated.body);
    assert_eq!(updated.body["names"], json!(["B"]));
    assert_eq!(updated.body["revision"], 2);
    let application = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{id}/application"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(application.status, StatusCode::OK, "{:#}", application.body);
    valid::<public::ApplicationStatus>(&application.body);
    let restarted = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}/application/restart"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(json!({"expected_epoch": epoch, "expected_revision": 2, "expected_generation": application.body["generation"]})),
    )
    .await;
    assert_eq!(restarted.status, StatusCode::OK, "{:#}", restarted.body);
    assert_eq!(restarted.body["phase"], "ready");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_catalogs_and_a_sandbox_s_reads_answer_as_described() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    let read = |path: String| {
        let router = router.clone();
        async move {
            let answer = call(&router, "GET", &path, Some(TENANT_TOKEN), &[], None).await;
            assert_eq!(answer.status, StatusCode::OK, "{path}: {:#}", answer.body);
            answer.body
        }
    };
    // The catalogs a standalone node keeps nothing in are empty pages.
    let templates = read("/v1/templates".to_owned()).await;
    valid::<public::TemplateList>(&templates);
    assert_eq!(templates["templates"], json!([]));
    let toolkits = read("/v1/toolkits".to_owned()).await;
    valid::<public::ToolkitList>(&toolkits);
    let policies = read("/v1/network-policies".to_owned()).await;
    valid::<public::NetworkPolicyVersionList>(&policies);
    let missing = call(
        &router,
        "GET",
        "/v1/templates/acme/base",
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    // A running sandbox's binding, usage and exports.
    let binding = read(format!("/v1/sandboxes/{id}/network-policy")).await;
    valid::<public::NetworkBindingStatus>(&binding);
    assert_eq!(binding["phase"], "applied");
    // A live update needs the native network this node does not run; a key is required.
    let update = json!({"expected_revision": 1, "policy": {"restrictions": []}});
    let unkeyed = call(
        &router,
        "PUT",
        &format!("/v1/sandboxes/{id}/network-policy"),
        Some(TENANT_TOKEN),
        &[],
        Some(update.clone()),
    )
    .await;
    assert_eq!(
        unkeyed.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        unkeyed.body
    );
    let refused = call(
        &router,
        "PUT",
        &format!("/v1/sandboxes/{id}/network-policy"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(update),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        refused.body
    );
    assert_eq!(refused.code(), "unsupported_combination");
    let usage = read(format!("/v1/sandboxes/{id}/usage")).await;
    valid::<public::SandboxUsage>(&usage);
    assert_eq!(usage["sandbox_id"], json!(id));
    let dumps = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}/diagnostics/sentry-dumps"),
        Some(TENANT_TOKEN),
        &[],
        Some(json!({})),
    )
    .await;
    // The test node's guest reads no sentry: it answers as an owner whose guest did not.
    assert_ne!(dumps.status, StatusCode::OK, "{:#}", dumps.body);
    assert_ne!(dumps.code(), "unsupported_combination", "{:#}", dumps.body);
    let exports = read(format!("/v1/sandboxes/{id}/exports")).await;
    valid::<public::SandboxExports>(&exports);
    assert_eq!(exports["exports"], json!([]));
    // A snapshot is listed, read and deleted by its tenant only.
    let snapshot = call(
        &router,
        "POST",
        &format!("/v1/sandboxes/{id}:snapshot"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        None,
    )
    .await;
    assert_eq!(snapshot.status, StatusCode::OK, "{:#}", snapshot.body);
    let artifact = snapshot.body["artifact_id"].as_str().unwrap().to_owned();
    let listed = read("/v1/snapshots".to_owned()).await;
    valid::<public::SnapshotList>(&listed);
    assert_eq!(listed["snapshots"][0]["artifact_id"], json!(artifact));
    let one = read(format!("/v1/snapshots/{artifact}")).await;
    valid::<public::Snapshot>(&one);
    let foreign = call(
        &router,
        "GET",
        &format!("/v1/snapshots/{artifact}"),
        Some(OTHER_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    let deleted = call(
        &router,
        "DELETE",
        &format!("/v1/snapshots/{artifact}"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        None,
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK, "{:#}", deleted.body);
    valid::<public::Snapshot>(&deleted.body);
    assert_eq!(deleted.body["state"], "purged");
    let listed = read("/v1/snapshots".to_owned()).await;
    assert_eq!(listed["snapshots"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_disk_version_routes_check_the_caller_the_ids_and_the_page_before_any_disk() {
    let node = TestNode::new();
    let router = node.router();
    let id = create(&router).await;
    let versions = format!("/v1/sandboxes/{id}/disk-versions");
    let ask = async |method: &str, path: &str, token: &str, keyed: bool, body: Option<Value>| {
        let key = key();
        let headers: &[(&str, &str)] = if keyed {
            &[("idempotency-key", key.as_str())]
        } else {
            &[]
        };
        call(&router, method, path, Some(token), headers, body).await
    };

    // A sandbox with no data disk: its list is an empty page with the rules in force, and a
    // take is a conflict that names what is missing.
    let page = ask("GET", &versions, TENANT_TOKEN, false, None).await;
    assert_eq!(page.status, StatusCode::OK, "{:#}", page.body);
    valid::<public::DiskVersionPage>(&page.body);
    assert_eq!(page.body["versions"], json!([]));
    assert_eq!(page.body["next_cursor"], Value::Null);
    let take = ask("POST", &versions, TENANT_TOKEN, true, Some(json!({}))).await;
    assert_eq!(take.status, StatusCode::CONFLICT, "{:#}", take.body);
    assert!(
        take.body["message"]
            .as_str()
            .unwrap()
            .contains("keeps no disk versions"),
        "{:#}",
        take.body
    );
    // A take without a key is refused: a repeat under a new key would cut a second version.
    let unkeyed = ask("POST", &versions, TENANT_TOKEN, false, Some(json!({}))).await;
    assert_eq!(
        unkeyed.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        unkeyed.body
    );

    // The page: a limit of 0 and of 1,001 and a cursor in another spelling are refused.
    for query in [
        "limit=0",
        "limit=1001",
        "limit=x",
        "cursor=07",
        "cursor=%2B7",
        "cursor=",
    ] {
        let refused = ask(
            "GET",
            &format!("{versions}?{query}"),
            TENANT_TOKEN,
            false,
            None,
        )
        .await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{query}: {:#}",
            refused.body
        );
    }
    let within = format!("{versions}?limit=1000&cursor=7");
    let bounds = ask("GET", &within, TENANT_TOKEN, false, None).await;
    assert_eq!(bounds.status, StatusCode::OK);

    // Bodies: a label over the bound, an unknown field, a rule of 0.
    let long = "x".repeat(129);
    for body in [json!({"labels": {"a": long}}), json!({"keeps": true})] {
        let refused = ask("POST", &versions, TENANT_TOKEN, true, Some(body)).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{:#}",
            refused.body
        );
    }
    // 128 characters that are not 128 bytes are within the bound: the take goes on to the disk.
    let wide = "\u{78c1}".repeat(128);
    let within = ask(
        "POST",
        &versions,
        TENANT_TOKEN,
        true,
        Some(json!({"labels": {"a": wide}})),
    );
    assert_eq!(within.await.status, StatusCode::CONFLICT);
    let rules = format!("{versions}/rules");
    for body in [
        json!({"keep_last_count": 0}),
        json!({"max_bytes": 0}),
        json!({"keep": 3}),
    ] {
        let refused = ask("PUT", &rules, TENANT_TOKEN, true, Some(body)).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{:#}",
            refused.body
        );
    }
    let none = ask(
        "PUT",
        &rules,
        TENANT_TOKEN,
        true,
        Some(json!({"keep_last_count": 3})),
    )
    .await;
    assert_eq!(none.status, StatusCode::CONFLICT, "{:#}", none.body);

    // A version: text that is no ID, the ID of another sandbox, and one that was never taken
    // are all not there.
    let mine = format!("dv1-{id}-0190f1e2d3c47a5b8c6d7e8f90a1b2c3");
    let other = create(&router).await;
    let theirs = format!("dv1-{other}-0190f1e2d3c47a5b8c6d7e8f90a1b2c3");
    for version in [
        mine.clone(),
        theirs,
        format!("{mine}x"),
        mine.to_uppercase(),
        "nothing".to_owned(),
    ] {
        let path = format!("{versions}/{version}");
        let amended = ask(
            "PATCH",
            &path,
            TENANT_TOKEN,
            true,
            Some(json!({"keep": true})),
        )
        .await;
        assert_eq!(
            amended.status,
            StatusCode::NOT_FOUND,
            "{version}: {:#}",
            amended.body
        );
        assert_eq!(amended.code(), "not_found");
        let deleted = ask("DELETE", &path, TENANT_TOKEN, true, None).await;
        assert_eq!(
            deleted.status,
            StatusCode::NOT_FOUND,
            "{version}: {:#}",
            deleted.body
        );
    }

    // Another tenant: the sandbox is not there, on every route.
    for (method, path, keyed, body) in [
        ("POST", versions.clone(), true, Some(json!({}))),
        ("GET", versions.clone(), false, None),
        ("PUT", rules.clone(), true, Some(json!({}))),
        ("PATCH", format!("{versions}/{mine}"), true, Some(json!({}))),
        ("DELETE", format!("{versions}/{mine}"), true, None),
    ] {
        let foreign = ask(method, &path, OTHER_TOKEN, keyed, body).await;
        assert_eq!(
            foreign.status,
            StatusCode::NOT_FOUND,
            "{method} {path}: {:#}",
            foreign.body
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_takes_a_data_disk_only_as_the_contract_says() {
    let node = TestNode::new();
    let router = node.router();
    let create = async |body: Value| {
        call(
            &router,
            "POST",
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            &[],
            Some(body),
        )
        .await
    };
    let boot = json!({"kind": "boot", "template": TEMPLATE});
    let refused = [
        // Versions with no disk that keeps them.
        json!({"source": boot, "disk_versions": {"rules": {"keep_last_count": 3}}}),
        // Sizes outside 1 to 256 GiB, a relative path, a rule of 0, a field nobody knows.
        json!({"source": boot, "data_disk": {"path": "/work", "size_gib": 0}}),
        json!({"source": boot, "data_disk": {"path": "/work", "size_gib": 257}}),
        json!({"source": boot, "data_disk": {"path": "work", "size_gib": 1}}),
        json!({"source": boot, "data_disk": {"path": "/work", "size_gib": 1},
               "disk_versions": {"rules": {"keep_last_secs": 0}}}),
        json!({"source": boot, "data_disk": {"path": "/work", "size_gib": 1, "fs": "xfs"}}),
        // A mount of the name that the data disk has on the node, and one at its path.
        json!({"source": boot, "data_disk": {"path": "/work", "size_gib": 1},
               "mounts": [{"name": "data-disk", "guest_path": "/other", "snapshot_policy": "excluded",
                           "source": {"kind": "ephemeral", "size_bytes": 1_073_741_824, "fs": "ext4"}}]}),
        json!({"source": boot, "data_disk": {"path": "/work", "size_gib": 1},
               "mounts": [{"name": "cache", "guest_path": "/work", "snapshot_policy": "excluded",
                           "source": {"kind": "ephemeral", "size_bytes": 1_073_741_824, "fs": "ext4"}}]}),
        // Only a boot takes one.
        json!({"source": {"kind": "restore", "template": TEMPLATE, "from": {"kind": "startup"}},
               "data_disk": {"path": "/work", "size_gib": 1}}),
    ];
    for body in refused {
        let answer = create(body.clone()).await;
        assert_eq!(
            answer.status,
            StatusCode::BAD_REQUEST,
            "{body:#}: {:#}",
            answer.body
        );
        assert_eq!(answer.code(), "invalid_request", "{body:#}");
    }
    // A version of another tenant is not there, before any store is asked.
    let other =
        agentrun_identity::SandboxId::standalone_create(support::other_tenant(), node.tag());
    let foreign = create(
        json!({"source": boot, "data_disk": {"path": "/work", "size_gib": 1,
        "from_version": format!("dv1-{other}-0190f1e2d3c47a5b8c6d7e8f90a1b2c3")}}),
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{:#}", foreign.body);
    // A whole request reaches the engine: this node runs no mount plane, so it is refused there
    // and not as a request that is wrong.
    let whole = json!({"source": boot,
        "data_disk": {"path": "/work", "size_gib": 2, "owner": "agent", "mode": 0o750},
        "disk_versions": {"rules": {"keep_last_count": 10, "max_bytes": 1_073_741_824}}});
    valid::<public::CreateSandboxRequest>(&whole);
    let answer = create(whole).await;
    assert_ne!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    assert_ne!(answer.code(), "invalid_request", "{:#}", answer.body);
}
