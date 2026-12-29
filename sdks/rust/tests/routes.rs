//! Every public route against a local mock: the method, the path and query, the headers the
//! contract names (bearer, request ID, idempotency key where the route takes one), the body, and
//! the decoded answer.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::HashMap;
use std::time::Duration;

use agentrun_sdk::models::{
    self, ApplicationStatus, ConnectTicket, CreateSandboxRequest, CreateSource, EnvironmentStatus,
    ExportRequest, ForkRequest, ForkResult, IngressTicket, IngressTicketRequest,
    NetworkBindingStatus, NetworkPolicyDocument, NetworkPolicyVersion, NetworkPolicyVersionList,
    Operation, OperationKind, OperationState, PatchSandboxRequest, PauseRequest, PortTicket,
    PortTicketRequest, PublishTemplateRequest, ResizeRequest, RestartApplicationRequest,
    ResumeRequest, RollbackRequest, Sandbox, SandboxDiagnostics, SandboxExports, SandboxList,
    SandboxSentryDumps, SandboxSentryDumpsRequest, SandboxState, SandboxUsage, Snapshot,
    SnapshotList, SnapshotRequest, Template, TemplateDistribution, TemplateDistributionRequest,
    TemplateList, TemplateRegistration, TemplateStartupRequest, TemplateVersion,
    TemplateVersionList, Toolkit, ToolkitAccepted, ToolkitDistributionRequest, ToolkitList,
    ToolkitRequest, UpdateEnvironmentRequest, UpdateNetworkPolicyRequest, WarmProfile,
    WarmProfileList, WarmProfileRequest,
};
use agentrun_sdk::{
    Client, DiagnosticsQuery, DiskVersionQuery, ForkOutcome, IdempotencyKey, PageQuery,
    PauseOutcome, PolicyQuery, RetryPolicy, SandboxId, SandboxQuery, SnapshotOutcome, TemplateName,
};
use serde::Serialize;
use serde_json::{Value, json};
use support::{Mock, OPERATION, Recorded, Reply, SANDBOX, ok, status};

fn client(mock: &Mock) -> Client {
    Client::builder(mock.endpoint())
        .token("tenant-token")
        .retry_policy(RetryPolicy {
            max_attempts: 3,
            initial_backoff: Duration::from_millis(5),
            max_backoff: Duration::from_millis(20),
            max_retry_after: Duration::from_secs(5),
        })
        .build()
        .unwrap()
}

fn value<T: Serialize>(model: &T) -> Value {
    serde_json::to_value(model).unwrap()
}

fn id() -> SandboxId {
    SandboxId::parse(SANDBOX).unwrap()
}

fn template_name() -> TemplateName {
    TemplateName::parse("t0a1b2c3/base").unwrap()
}

fn operation_id() -> String {
    OPERATION.to_owned()
}

fn sandbox() -> Sandbox {
    Sandbox {
        sandbox_id: SANDBOX.to_string(),
        tenant_id: "t0a1b2c3".to_string(),
        template: "t0a1b2c3/base@1".to_string(),
        state: SandboxState::Running,
        vcpus: 2,
        mem_mib: 1024,
        labels: HashMap::from([("team".to_string(), "a".to_string())]),
        created_at_ms: 1,
        updated_at_ms: 2,
        ..Sandbox::default()
    }
}

fn operation(kind: OperationKind) -> Operation {
    Operation {
        operation_id: operation_id(),
        kind,
        state: OperationState::Running,
        revision: 1,
        ..Operation::default()
    }
}

/// Checks the request the route sent.
#[track_caller]
fn expect(recorded: &Recorded, method: &str, target: &str, keyed: bool, body: Option<Value>) {
    assert_eq!(recorded.method.as_str(), method, "{recorded:?}");
    assert_eq!(recorded.target, target, "{recorded:?}");
    assert_eq!(
        recorded.header("authorization"),
        Some("Bearer tenant-token")
    );
    let request_id = recorded.header("x-agentrun-request-id").unwrap();
    assert_eq!(request_id.len(), 32, "{request_id}");
    assert!(request_id.bytes().all(|b| b.is_ascii_hexdigit()));
    assert!(
        recorded
            .header("user-agent")
            .unwrap()
            .starts_with("agentrun-sdk/")
    );
    match (keyed, recorded.header("idempotency-key")) {
        (true, Some(key)) => assert!(key.starts_with("sdk-") && key.len() == 36, "{key}"),
        (false, None) => {}
        (keyed, key) => panic!("keyed {keyed}, key {key:?} on {method} {target}"),
    }
    match body {
        Some(body) => {
            assert_eq!(recorded.header("content-type"), Some("application/json"));
            assert_eq!(recorded.json(), body);
        }
        None => assert!(recorded.body.is_empty(), "{recorded:?}"),
    }
}

async fn mock(reply: Reply) -> Mock {
    Mock::start(move |_| reply.clone()).await
}

#[tokio::test]
async fn create_sends_no_key_and_answers_the_record() {
    let record = Sandbox {
        connect_ticket: Some("atk1.a.b".to_string()),
        ticket_expires_at: Some(9),
        served_from: Some(models::ServedFrom::Warm),
        ..sandbox()
    };
    let mock = mock(status(201, value(&record))).await;
    let mut request = CreateSandboxRequest::new(CreateSource::BootSource(models::BootSource::new(
        models::boot_source::Kind::Boot,
        "t0a1b2c3/base".to_string(),
    )));
    request.labels = Some(HashMap::from([("team".to_string(), "a".to_string())]));
    request.timeout_secs = Some(30);
    let created = client(&mock).create_sandbox(&request).await.unwrap();
    assert_eq!(created, record);
    expect(
        &mock.only(),
        "POST",
        "/v1/sandboxes",
        false,
        Some(
            json!({"source": {"kind": "boot", "template": "t0a1b2c3/base"},
            "labels": {"team": "a"}, "timeout_secs": 30}),
        ),
    );
}

#[tokio::test]
async fn list_encodes_every_filter() {
    let list = SandboxList::new(vec![sandbox()], Some("next".to_string()), 0, false);
    let mock = mock(ok(value(&list))).await;
    let query = SandboxQuery {
        page: PageQuery {
            cursor: Some("c 1".to_string()),
            limit: Some(10),
        },
        states: vec![SandboxState::Running, SandboxState::Paused],
        labels: vec![("team".to_string(), "a".to_string())],
        consistent: true,
    };
    let page = client(&mock).list_sandboxes(&query).await.unwrap();
    assert_eq!(page, list);
    expect(
        &mock.only(),
        "GET",
        "/v1/sandboxes?cursor=c%201&limit=10&state=running&state=paused&label=team%3Da&consistent=true",
        false,
        None,
    );
}

#[tokio::test]
async fn list_refuses_filters_the_server_would_refuse() {
    let mock = mock(ok(json!({}))).await;
    let client = client(&mock);
    let too_many = SandboxQuery {
        labels: (0..17)
            .map(|i| (format!("k{i}"), "v".to_string()))
            .collect(),
        ..SandboxQuery::default()
    };
    assert!(client.list_sandboxes(&too_many).await.is_err());
    let bad_key = SandboxQuery {
        labels: vec![("a=b".to_string(), "v".to_string())],
        ..SandboxQuery::default()
    };
    assert!(client.list_sandboxes(&bad_key).await.is_err());
    let bad_limit = SandboxQuery {
        page: PageQuery::limit(0),
        ..SandboxQuery::default()
    };
    assert!(client.list_sandboxes(&bad_limit).await.is_err());
    assert!(mock.requests().is_empty());
}

#[tokio::test]
async fn iteration_follows_next_cursor_and_keeps_partial_marks() {
    let mock = Mock::start(|request| {
        let other = Sandbox {
            sandbox_id: support::OTHER_SANDBOX.to_string(),
            ..sandbox()
        };
        if request.query.as_deref() == Some("limit=1") {
            ok(value(&SandboxList::new(
                vec![sandbox()],
                Some("p2".to_string()),
                1,
                false,
            )))
        } else {
            ok(value(&SandboxList::new(vec![other], None, 0, true)))
        }
    })
    .await;
    let mut pager = client(&mock).iter_sandboxes(SandboxQuery {
        page: PageQuery::limit(1),
        ..SandboxQuery::default()
    });
    let mut ids = Vec::new();
    while let Some(sandbox) = pager.next().await {
        ids.push(sandbox.unwrap().sandbox_id);
    }
    assert_eq!(ids, vec![SANDBOX, support::OTHER_SANDBOX]);
    assert_eq!(pager.unreached_nodes(), 1);
    assert!(pager.anchors_unread());
    let targets: Vec<_> = mock.requests().iter().map(|r| r.target.clone()).collect();
    assert_eq!(
        targets,
        vec!["/v1/sandboxes?limit=1", "/v1/sandboxes?cursor=p2&limit=1"]
    );
}

#[tokio::test]
async fn get_patch_and_delete() {
    let mock = mock(ok(value(&sandbox()))).await;
    let client = client(&mock);
    assert_eq!(client.get_sandbox(&id()).await.unwrap(), sandbox());
    let patch = PatchSandboxRequest {
        labels: Some(HashMap::from([("x".to_string(), "y".to_string())])),
        ..PatchSandboxRequest::default()
    };
    assert_eq!(
        client.patch_sandbox(&id(), &patch).await.unwrap(),
        sandbox()
    );
    assert_eq!(client.delete_sandbox(&id()).await.unwrap(), sandbox());
    let requests = mock.requests();
    let path = format!("/v1/sandboxes/{SANDBOX}");
    expect(&requests[0], "GET", &path, false, None);
    expect(
        &requests[1],
        "PATCH",
        &path,
        true,
        Some(json!({"labels": {"x": "y"}})),
    );
    expect(&requests[2], "DELETE", &path, true, None);
    assert_ne!(
        requests[1].header("idempotency-key"),
        requests[2].header("idempotency-key")
    );
}

#[tokio::test]
async fn a_local_pause_answers_the_record_and_an_archived_one_an_operation() {
    let mock = mock(ok(value(&sandbox()))).await;
    let request = PauseRequest {
        kind: Some(models::PauseKind::Memory),
        ..PauseRequest::default()
    };
    let outcome = client(&mock).pause_sandbox(&id(), &request).await.unwrap();
    assert_eq!(outcome, PauseOutcome::Paused(Box::new(sandbox())));
    expect(
        &mock.only(),
        "POST",
        &format!("/v1/sandboxes/{SANDBOX}:pause"),
        true,
        Some(json!({"kind": "memory"})),
    );
    let archive = operation(OperationKind::Pause);
    let mock = self::mock(status(202, value(&archive))).await;
    let outcome = client(&mock)
        .pause_sandbox(&id(), &PauseRequest::default())
        .await
        .unwrap();
    assert_eq!(outcome, PauseOutcome::Archiving(Box::new(archive)));
}

#[tokio::test]
async fn resume_rollback_resize_and_touch() {
    let mock = mock(ok(value(&sandbox()))).await;
    let client = client(&mock);
    client
        .resume_sandbox(&id(), &ResumeRequest::default())
        .await
        .unwrap();
    let rollback = RollbackRequest::new("ar1a-snapshot".to_string());
    client.rollback_sandbox(&id(), &rollback).await.unwrap();
    let resize = ResizeRequest {
        vcpus: Some(4),
        ..ResizeRequest::default()
    };
    client.resize_sandbox(&id(), &resize).await.unwrap();
    client.touch_sandbox(&id()).await.unwrap();
    let requests = mock.requests();
    let base = format!("/v1/sandboxes/{SANDBOX}");
    expect(
        &requests[0],
        "POST",
        &format!("{base}:resume"),
        true,
        Some(json!({})),
    );
    expect(
        &requests[1],
        "POST",
        &format!("{base}:rollback"),
        true,
        Some(json!({"snapshot_id": "ar1a-snapshot"})),
    );
    expect(
        &requests[2],
        "POST",
        &format!("{base}:resize"),
        true,
        Some(json!({"vcpus": 4})),
    );
    expect(&requests[3], "POST", &format!("{base}:touch"), true, None);
}

#[tokio::test]
async fn snapshot_answers_by_the_target_s_shape() {
    let snapshot = Snapshot {
        artifact_id: "artifact-1".to_string(),
        state: models::ArtifactState::Ready,
        ..Snapshot::default()
    };
    let mock = mock(ok(value(&snapshot))).await;
    let outcome = client(&mock)
        .snapshot_sandbox(&id(), &SnapshotRequest::default())
        .await
        .unwrap();
    assert_eq!(outcome, SnapshotOutcome::Sealed(Box::new(snapshot)));
    expect(
        &mock.only(),
        "POST",
        &format!("/v1/sandboxes/{SANDBOX}:snapshot"),
        true,
        Some(json!({})),
    );
    let fork = operation(OperationKind::Fork);
    let mock = self::mock(status(202, value(&fork))).await;
    let outcome = client(&mock)
        .snapshot_sandbox(&id(), &SnapshotRequest::default())
        .await
        .unwrap();
    assert_eq!(outcome, SnapshotOutcome::Accepted(Box::new(fork)));
}

#[tokio::test]
async fn fork_answers_its_children_or_an_operation() {
    let result = ForkResult::new(operation_id(), vec![sandbox()]);
    let mock = mock(status(201, value(&result))).await;
    let outcome = client(&mock)
        .fork_sandbox(&id(), &ForkRequest::new(1))
        .await
        .unwrap();
    assert_eq!(outcome, ForkOutcome::Forked(Box::new(result)));
    expect(
        &mock.only(),
        "POST",
        &format!("/v1/sandboxes/{SANDBOX}:fork"),
        true,
        Some(json!({"count": 1})),
    );
    let fork = operation(OperationKind::Fork);
    let mock = self::mock(status(202, value(&fork))).await;
    let outcome = client(&mock)
        .fork_sandbox(&id(), &ForkRequest::new(2))
        .await
        .unwrap();
    assert_eq!(outcome, ForkOutcome::Accepted(Box::new(fork)));
}

#[tokio::test]
async fn template_publication_from_a_sandbox() {
    let publish = operation(OperationKind::TemplatePublish);
    let mock = mock(status(202, value(&publish))).await;
    let request = PublishTemplateRequest::new("next".to_string(), "local".to_string());
    let answer = client(&mock)
        .publish_sandbox_template(&id(), &request)
        .await
        .unwrap();
    assert_eq!(answer, publish);
    expect(
        &mock.only(),
        "POST",
        &format!("/v1/sandboxes/{SANDBOX}:template"),
        true,
        Some(value(&request)),
    );
}

#[tokio::test]
async fn environment_application_and_network_binding() {
    let environment = EnvironmentStatus {
        epoch: "e1".to_string(),
        revision: 3,
        names: vec!["A".to_string()],
        ..EnvironmentStatus::default()
    };
    let mock = mock(ok(value(&environment))).await;
    let client = client(&mock);
    assert_eq!(client.get_environment(&id()).await.unwrap(), environment);
    let update: UpdateEnvironmentRequest = serde_json::from_value(json!({
        "expected_epoch": "e1", "expected_revision": 3, "mode": "replace",
        "env": {"A": "1"}, "remove": []
    }))
    .unwrap();
    assert_eq!(
        client.update_environment(&id(), &update).await.unwrap(),
        environment
    );
    let requests = mock.requests();
    let base = format!("/v1/sandboxes/{SANDBOX}/environment");
    expect(&requests[0], "GET", &base, false, None);
    expect(&requests[1], "PUT", &base, true, Some(value(&update)));

    let application = ApplicationStatus {
        generation: 2,
        ..ApplicationStatus::default()
    };
    let mock = self::mock(ok(value(&application))).await;
    let client = self::client(&mock);
    assert_eq!(client.get_application(&id()).await.unwrap(), application);
    let restart = RestartApplicationRequest::new("e1".to_string(), 3, 2);
    assert_eq!(
        client.restart_application(&id(), &restart).await.unwrap(),
        application
    );
    let requests = mock.requests();
    let base = format!("/v1/sandboxes/{SANDBOX}/application");
    expect(&requests[0], "GET", &base, false, None);
    expect(
        &requests[1],
        "POST",
        &format!("{base}/restart"),
        true,
        Some(value(&restart)),
    );

    let binding = NetworkBindingStatus {
        desired_revision: 4,
        ..NetworkBindingStatus::default()
    };
    let mock = self::mock(ok(value(&binding))).await;
    let client = self::client(&mock);
    assert_eq!(client.get_network_binding(&id()).await.unwrap(), binding);
    let update = UpdateNetworkPolicyRequest::new(
        3,
        models::NetworkPolicySelection::new(vec![models::NetworkPolicyReference::new(
            "egress".to_string(),
            "v1".to_string(),
        )]),
    );
    assert_eq!(
        client.update_network_binding(&id(), &update).await.unwrap(),
        binding
    );
    let requests = mock.requests();
    let base = format!("/v1/sandboxes/{SANDBOX}/network-policy");
    expect(&requests[0], "GET", &base, false, None);
    expect(&requests[1], "PUT", &base, true, Some(value(&update)));
}

#[tokio::test]
async fn usage_diagnostics_and_sentry_dumps() {
    let usage = SandboxUsage {
        sandbox_id: SANDBOX.to_string(),
        sampled_at_ms: 5,
        ..SandboxUsage::default()
    };
    let mock = mock(ok(value(&usage))).await;
    assert_eq!(client(&mock).get_usage(&id()).await.unwrap(), usage);
    expect(
        &mock.only(),
        "GET",
        &format!("/v1/sandboxes/{SANDBOX}/usage"),
        false,
        None,
    );

    let diagnostics = SandboxDiagnostics {
        sandbox_id: SANDBOX.to_string(),
        truncated: true,
        ..SandboxDiagnostics::default()
    };
    let mock = self::mock(ok(value(&diagnostics))).await;
    let query = DiagnosticsQuery {
        from_ms: Some(10),
        to_ms: Some(20),
        limit: Some(50),
    };
    assert_eq!(
        client(&mock).get_diagnostics(&id(), &query).await.unwrap(),
        diagnostics
    );
    expect(
        &mock.only(),
        "GET",
        &format!("/v1/sandboxes/{SANDBOX}/diagnostics?from_ms=10&to_ms=20&limit=50"),
        false,
        None,
    );
    let too_many = DiagnosticsQuery {
        limit: Some(2001),
        ..DiagnosticsQuery::default()
    };
    assert!(
        client(&mock)
            .get_diagnostics(&id(), &too_many)
            .await
            .is_err()
    );

    let dumps = SandboxSentryDumps {
        sandbox_id: SANDBOX.to_string(),
        sentries: vec![],
    };
    let mock = self::mock(ok(value(&dumps))).await;
    let request = SandboxSentryDumpsRequest {
        containers: Some(vec!["app".to_string()]),
    };
    assert_eq!(
        client(&mock).dump_sentries(&id(), &request).await.unwrap(),
        dumps
    );
    expect(
        &mock.only(),
        "POST",
        &format!("/v1/sandboxes/{SANDBOX}/diagnostics/sentry-dumps"),
        false,
        Some(json!({"containers": ["app"]})),
    );
}

#[tokio::test]
async fn exports() {
    let exports = SandboxExports {
        export_path: Some("/export".to_string()),
        exports: vec![],
    };
    let mock = mock(ok(value(&exports))).await;
    let client = client(&mock);
    let request = ExportRequest::new("tk".to_string(), "/mnt/tk".to_string());
    assert_eq!(
        client.create_export(&id(), &request).await.unwrap(),
        exports
    );
    assert_eq!(client.list_exports(&id()).await.unwrap(), exports);
    let requests = mock.requests();
    let path = format!("/v1/sandboxes/{SANDBOX}/exports");
    expect(
        &requests[0],
        "POST",
        &path,
        true,
        Some(json!({"toolkit": "tk", "as": "/mnt/tk"})),
    );
    expect(&requests[1], "GET", &path, false, None);
}

#[tokio::test]
async fn tickets_are_issued_without_a_key() {
    let connect = ConnectTicket::new(SANDBOX.to_string(), "atk1.x.y".to_string(), 99);
    let mock = mock(ok(value(&connect))).await;
    assert_eq!(
        client(&mock).issue_connect_ticket(&id()).await.unwrap(),
        connect
    );
    expect(
        &mock.only(),
        "POST",
        &format!("/v1/sandboxes/{SANDBOX}/connect"),
        false,
        None,
    );
    let ingress = IngressTicket::new("atk1.i.j".to_string(), 99, "https://in/x".to_string());
    let mock = self::mock(ok(value(&ingress))).await;
    let request = IngressTicketRequest {
        port: 8080,
        ttl_secs: Some(600),
    };
    assert_eq!(
        client(&mock)
            .issue_ingress_ticket(&id(), &request)
            .await
            .unwrap(),
        ingress
    );
    expect(
        &mock.only(),
        "POST",
        &format!("/v1/sandboxes/{SANDBOX}/ingress"),
        false,
        Some(json!({"port": 8080, "ttl_secs": 600})),
    );
    let port = PortTicket::new(SANDBOX.to_string(), 3389, "atk1.p.t".to_string(), 99);
    let mock = self::mock(ok(value(&port))).await;
    let request = PortTicketRequest {
        ttl_secs: Some(3_600),
    };
    assert_eq!(
        client(&mock)
            .issue_port_ticket(&id(), 3389, &request)
            .await
            .unwrap(),
        port
    );
    expect(
        &mock.only(),
        "POST",
        &format!("/v1/sandboxes/{SANDBOX}/ports/3389/ticket"),
        false,
        Some(json!({"ttl_secs": 3_600})),
    );
}

#[tokio::test]
async fn operations_are_read_and_waited_for() {
    let mock = mock(ok(value(&operation(OperationKind::Pause)))).await;
    let answer = client(&mock).get_operation(&operation_id()).await.unwrap();
    assert_eq!(answer, operation(OperationKind::Pause));
    expect(
        &mock.only(),
        "GET",
        &format!("/v1/operations/{OPERATION}"),
        false,
        None,
    );

    let polls = support::Counter::default();
    let counting = polls.clone();
    let mock = Mock::start(move |_| {
        let mut snapshot = operation(OperationKind::TemplatePrepare);
        if counting.next() >= 3 {
            snapshot.state = OperationState::Succeeded;
        }
        ok(value(&snapshot))
    })
    .await;
    let done = client(&mock)
        .wait_operation(
            &operation_id(),
            Duration::from_millis(5),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
    assert_eq!(done.state, OperationState::Succeeded);
    assert_eq!(polls.get(), 3);

    let mock = self::mock(ok(value(&operation(OperationKind::Fork)))).await;
    let error = client(&mock)
        .wait_operation(
            &operation_id(),
            Duration::from_millis(5),
            Duration::from_millis(30),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(error, agentrun_sdk::Error::Timeout { .. }),
        "{error:?}"
    );
}

#[tokio::test]
async fn snapshots() {
    let snapshot = Snapshot {
        artifact_id: "artifact-1".to_string(),
        ..Snapshot::default()
    };
    let list = SnapshotList::new(vec![snapshot.clone()], None);
    let mock = Mock::start(move |request| {
        if request.path == "/v1/snapshots" {
            ok(value(&list))
        } else {
            ok(value(&Snapshot {
                artifact_id: "artifact-1".to_string(),
                ..Snapshot::default()
            }))
        }
    })
    .await;
    let client = client(&mock);
    let page = client.list_snapshots(&PageQuery::limit(5)).await.unwrap();
    assert_eq!(page.snapshots, vec![snapshot.clone()]);
    let all = client
        .iter_snapshots(PageQuery::default())
        .collect()
        .await
        .unwrap();
    assert_eq!(all, vec![snapshot.clone()]);
    assert_eq!(client.get_snapshot("artifact-1").await.unwrap(), snapshot);
    assert_eq!(
        client.delete_snapshot("artifact-1").await.unwrap(),
        snapshot
    );
    let requests = mock.requests();
    expect(&requests[0], "GET", "/v1/snapshots?limit=5", false, None);
    expect(&requests[1], "GET", "/v1/snapshots", false, None);
    expect(&requests[2], "GET", "/v1/snapshots/artifact-1", false, None);
    expect(
        &requests[3],
        "DELETE",
        "/v1/snapshots/artifact-1",
        true,
        None,
    );
}

fn template_version(version: u64) -> TemplateVersion {
    TemplateVersion {
        owner: "t0a1b2c3".to_string(),
        name: "base".to_string(),
        version,
        manifest_digest: format!("sha256:{}", "0".repeat(64)),
        ..TemplateVersion::default()
    }
}

#[tokio::test]
async fn templates() {
    let list = TemplateList::new(
        vec![Template::new(
            "t0a1b2c3".to_string(),
            "base".to_string(),
            template_version(2),
        )],
        None,
    );
    let versions = TemplateVersionList::new(vec![template_version(1), template_version(2)], None);
    let distribution = TemplateDistribution::default();
    let mock = Mock::start(
        move |request| match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/v1/templates") => ok(value(&list)),
            ("GET", "/v1/templates/t0a1b2c3/base/versions") => ok(value(&versions)),
            ("POST", "/v1/templates/t0a1b2c3/base/startup") => {
                status(202, value(&operation(OperationKind::TemplatePrepare)))
            }
            (_, "/v1/templates/t0a1b2c3/base/distribution") => ok(value(&distribution)),
            ("PUT", _) => status(201, value(&template_version(3))),
            _ => ok(value(&template_version(2))),
        },
    )
    .await;
    let client = client(&mock);
    let name = template_name();

    let page = client.list_templates(&PageQuery::default()).await.unwrap();
    assert_eq!(page.templates[0].latest.version, 2);
    assert_eq!(
        client
            .iter_templates(PageQuery::default())
            .collect()
            .await
            .unwrap()
            .len(),
        1
    );
    let registration = TemplateRegistration {
        manifest_digest: format!("sha256:{}", "1".repeat(64)),
        origin: "local".to_string(),
        ..TemplateRegistration::default()
    };
    let registered = client
        .register_template(&name, &registration)
        .await
        .unwrap();
    assert!(registered.created);
    assert_eq!(registered.version.version, 3);
    assert_eq!(client.get_template(&name, None).await.unwrap().version, 2);
    assert_eq!(
        client.get_template(&name, Some(1)).await.unwrap().version,
        2
    );
    client.delete_template_version(&name, 1).await.unwrap();
    let all = client
        .iter_template_versions(name.clone(), PageQuery::limit(2))
        .collect()
        .await
        .unwrap();
    assert_eq!(all.len(), 2);
    let startup = TemplateStartupRequest {
        vcpus: Some(2),
        ..TemplateStartupRequest::default()
    };
    let prepare = client
        .prepare_template_startup(&name, &startup)
        .await
        .unwrap();
    assert_eq!(prepare.kind, OperationKind::TemplatePrepare);
    let request = TemplateDistributionRequest::new(models::DistributionLevel::Hot);
    client
        .set_template_distribution(&name, &request)
        .await
        .unwrap();
    client.get_template_distribution(&name).await.unwrap();
    client.withdraw_template_distribution(&name).await.unwrap();

    let requests = mock.requests();
    let base = "/v1/templates/t0a1b2c3/base";
    expect(&requests[0], "GET", "/v1/templates", false, None);
    expect(&requests[1], "GET", "/v1/templates", false, None);
    expect(&requests[2], "PUT", base, false, Some(value(&registration)));
    expect(&requests[3], "GET", base, false, None);
    expect(
        &requests[4],
        "GET",
        &format!("{base}?version=1"),
        false,
        None,
    );
    expect(
        &requests[5],
        "DELETE",
        &format!("{base}?version=1"),
        true,
        None,
    );
    expect(
        &requests[6],
        "GET",
        &format!("{base}/versions?limit=2"),
        false,
        None,
    );
    expect(
        &requests[7],
        "POST",
        &format!("{base}/startup"),
        true,
        Some(json!({"vcpus": 2})),
    );
    expect(
        &requests[8],
        "PUT",
        &format!("{base}/distribution"),
        true,
        Some(json!({"level": "hot"})),
    );
    expect(
        &requests[9],
        "GET",
        &format!("{base}/distribution"),
        false,
        None,
    );
    expect(
        &requests[10],
        "DELETE",
        &format!("{base}/distribution"),
        true,
        None,
    );
}

#[tokio::test]
async fn a_registration_of_held_content_answers_the_version_that_holds_it() {
    let mock = mock(ok(value(&template_version(2)))).await;
    let registered = client(&mock)
        .register_template(&template_name(), &TemplateRegistration::default())
        .await
        .unwrap();
    assert!(!registered.created);
    assert_eq!(registered.version.version, 2);
}

#[tokio::test]
async fn warm_profiles() {
    let profile = WarmProfile {
        profile_id: "p1".to_string(),
        count: 2,
        ..WarmProfile::default()
    };
    let list = WarmProfileList::new(vec![profile.clone()], None);
    let single = profile.clone();
    let mock = Mock::start(move |request| {
        if request.path == "/v1/warm-profiles" {
            ok(value(&list))
        } else {
            ok(value(&single))
        }
    })
    .await;
    let client = client(&mock);
    assert_eq!(
        client
            .list_warm_profiles(&PageQuery::default())
            .await
            .unwrap()
            .profiles,
        vec![profile.clone()]
    );
    assert_eq!(
        client
            .iter_warm_profiles(PageQuery::default())
            .collect()
            .await
            .unwrap(),
        vec![profile.clone()]
    );
    let request = WarmProfileRequest {
        count: 2,
        ..WarmProfileRequest::default()
    };
    assert_eq!(
        client.set_warm_profile("p1", &request).await.unwrap(),
        profile
    );
    assert_eq!(client.get_warm_profile("p1").await.unwrap(), profile);
    assert_eq!(client.delete_warm_profile("p1").await.unwrap(), profile);
    assert!(client.get_warm_profile("").await.is_err());
    let requests = mock.requests();
    assert_eq!(requests.len(), 5);
    expect(&requests[0], "GET", "/v1/warm-profiles", false, None);
    expect(
        &requests[2],
        "PUT",
        "/v1/warm-profiles/p1",
        true,
        Some(value(&request)),
    );
    expect(&requests[3], "GET", "/v1/warm-profiles/p1", false, None);
    expect(&requests[4], "DELETE", "/v1/warm-profiles/p1", true, None);
}

fn policy_version() -> NetworkPolicyVersion {
    NetworkPolicyVersion {
        policy_id: "egress".to_string(),
        version: "v1".to_string(),
        digest: format!("sha256:{}", "2".repeat(64)),
        ..NetworkPolicyVersion::default()
    }
}

#[tokio::test]
async fn network_policy_versions() {
    let list = NetworkPolicyVersionList::new(vec![policy_version()], None);
    let mock = Mock::start(move |request| match request.method.as_str() {
        "GET" if request.path == "/v1/network-policies" => ok(value(&list)),
        "PUT" => status(201, value(&policy_version())),
        _ => ok(value(&policy_version())),
    })
    .await;
    let client = client(&mock);
    let query = PolicyQuery {
        page: PageQuery::limit(10),
        policy_id: Some("egress".to_string()),
    };
    let page = client.list_network_policy_versions(&query).await.unwrap();
    assert_eq!(page.versions, vec![policy_version()]);
    assert_eq!(
        client
            .iter_network_policy_versions(PolicyQuery::default())
            .collect()
            .await
            .unwrap(),
        vec![policy_version()]
    );
    let document: NetworkPolicyDocument = serde_json::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "domains": ["allowed.test"]}]},
        "deny": [{"transport": "any", "cidrs": ["203.0.113.0/24"]}]
    }))
    .unwrap();
    let published = client
        .publish_network_policy_version("egress", "v1", &document)
        .await
        .unwrap();
    assert!(published.created);
    assert_eq!(published.version, policy_version());
    client
        .get_network_policy_version("egress", "v1")
        .await
        .unwrap();
    client
        .retire_network_policy_version("egress", "v1")
        .await
        .unwrap();
    client
        .revoke_network_policy_version("egress", "v1")
        .await
        .unwrap();
    let requests = mock.requests();
    let base = "/v1/network-policies/egress/versions/v1";
    expect(
        &requests[0],
        "GET",
        "/v1/network-policies?limit=10&policy_id=egress",
        false,
        None,
    );
    expect(&requests[1], "GET", "/v1/network-policies", false, None);
    expect(&requests[2], "PUT", base, false, Some(value(&document)));
    expect(&requests[3], "GET", base, false, None);
    expect(&requests[4], "DELETE", base, true, None);
    expect(&requests[5], "POST", &format!("{base}/revoke"), true, None);
}

#[tokio::test]
async fn path_segments_are_encoded() {
    let mock = mock(ok(value(&policy_version()))).await;
    client(&mock)
        .get_network_policy_version("a/b", "v 1")
        .await
        .unwrap();
    assert_eq!(
        mock.only().target,
        "/v1/network-policies/a%2Fb/versions/v%201"
    );
}

#[tokio::test]
async fn toolkits() {
    let toolkit = Toolkit {
        toolkit_id: "tk".to_string(),
        pushed: true,
        ..Toolkit::default()
    };
    let accepted = ToolkitAccepted::new(toolkit.clone(), operation(OperationKind::ToolkitBuild));
    let list = ToolkitList::new(vec![toolkit.clone()], None);
    let single = toolkit.clone();
    let mock = Mock::start(
        move |request| match (request.method.as_str(), request.path.as_str()) {
            ("POST", _) => status(202, value(&accepted)),
            ("GET", "/v1/toolkits") => ok(value(&list)),
            _ => ok(value(&single)),
        },
    )
    .await;
    let client = client(&mock);
    let request: ToolkitRequest = serde_json::from_value(json!({
        "source": {"url": "https://example.com/tk.tar.gz"}, "format": "tar.gz"
    }))
    .unwrap();
    let answer = client.create_toolkit(&request).await.unwrap();
    assert_eq!(answer.toolkit, toolkit);
    assert_eq!(
        client
            .list_toolkits(&PageQuery::default())
            .await
            .unwrap()
            .toolkits,
        vec![toolkit.clone()]
    );
    assert_eq!(
        client
            .iter_toolkits(PageQuery::default())
            .collect()
            .await
            .unwrap(),
        vec![toolkit.clone()]
    );
    assert_eq!(client.get_toolkit("tk").await.unwrap(), toolkit);
    assert_eq!(client.delete_toolkit("tk").await.unwrap(), toolkit);
    let distribution = ToolkitDistributionRequest::new(false);
    assert_eq!(
        client
            .set_toolkit_distribution("tk", &distribution)
            .await
            .unwrap(),
        toolkit
    );
    let requests = mock.requests();
    expect(
        &requests[0],
        "POST",
        "/v1/toolkits",
        true,
        Some(value(&request)),
    );
    expect(&requests[1], "GET", "/v1/toolkits", false, None);
    expect(&requests[2], "GET", "/v1/toolkits", false, None);
    expect(&requests[3], "GET", "/v1/toolkits/tk", false, None);
    expect(&requests[4], "DELETE", "/v1/toolkits/tk", true, None);
    expect(
        &requests[5],
        "PUT",
        "/v1/toolkits/tk/distribution",
        true,
        Some(json!({"pushed": false})),
    );
}

#[tokio::test]
async fn a_named_key_is_sent_as_given() {
    let mock = mock(ok(value(&sandbox()))).await;
    let key = IdempotencyKey::parse("cli-delete-1").unwrap();
    client(&mock)
        .with_idempotency_key(key)
        .delete_sandbox(&id())
        .await
        .unwrap();
    assert_eq!(mock.only().header("idempotency-key"), Some("cli-delete-1"));
}

#[tokio::test]
async fn an_endpoint_prefix_is_kept() {
    let mock = mock(ok(value(&sandbox()))).await;
    let client = Client::builder(format!("{}/gateway/", mock.endpoint()))
        .build()
        .unwrap();
    client.get_sandbox(&id()).await.unwrap();
    let recorded = mock.only();
    assert_eq!(recorded.target, format!("/gateway/v1/sandboxes/{SANDBOX}"));
    assert_eq!(recorded.header("authorization"), None);
}

#[tokio::test]
async fn metrics_come_as_the_process_served_them() {
    let text = "agentrun_events_total 3\nagentrun_events_total{kind=\"left\"} 1\n";
    let mock = mock(Reply::Typed {
        status: 200,
        content_type: "text/plain; version=0.0.4",
        body: text.to_string(),
    })
    .await;
    let read = client(&mock).metrics("/internal/v1/metrics").await.unwrap();
    assert_eq!(read, text);
    let request = mock.only();
    expect(&request, "GET", "/internal/v1/metrics", false, None);
    assert_eq!(request.header("accept"), Some("text/plain"));
    for path in ["metrics", "", "/metrics?all=1", "/metrics#top"] {
        let error = client(&mock).metrics(path).await.unwrap_err();
        assert!(error.to_string().contains("path"), "{path}: {error}");
    }
    let refused = self::mock(support::error(403, "forbidden", false)).await;
    let error = client(&refused).metrics("/internal/v1/metrics").await;
    assert_eq!(error.unwrap_err().status(), Some(403));
}

#[tokio::test]
async fn disk_versions_take_the_caller_s_key_and_page_past_an_empty_page() {
    let version_id = format!("dv1-{SANDBOX}-0123456789abcdef0123456789abcdef");
    let version: models::DiskVersion = serde_json::from_value(json!({
        "id": version_id, "sequence": 4, "taken_at_ms": 7, "data_disk_bytes": 1_073_741_824,
        "labels": {"名": "值"}, "keep": true, "durability": "local",
    }))
    .unwrap();
    let page = |versions: Vec<models::DiskVersion>, next: Option<&str>| models::DiskVersionPage {
        versions,
        next_cursor: next.map(str::to_owned),
        rules: models::DiskVersionRules::default(),
        versions_bytes: 4096,
        layers: 2,
    };
    let (taken, listed) = (value(&version), value(&page(vec![version.clone()], None)));
    let (empty, last) = (
        value(&page(Vec::new(), Some("4"))),
        value(&page(vec![version.clone()], None)),
    );
    let mock = Mock::start(move |recorded| {
        let paged = recorded.query.as_deref().unwrap_or_default();
        match (
            recorded.method.as_str(),
            recorded.path.ends_with("/disk-versions"),
        ) {
            ("POST", _) => status(201, taken.clone()),
            ("GET", _) if paged.contains("limit=1") && !paged.contains("cursor") => {
                ok(empty.clone())
            }
            ("GET", _) if paged.contains("cursor=4") => ok(last.clone()),
            ("GET", true) | ("PUT", _) => ok(listed.clone()),
            _ => ok(taken.clone()),
        }
    })
    .await;
    let client = client(&mock);
    let key = IdempotencyKey::parse("take-0001").unwrap();
    let take: models::TakeDiskVersionRequest =
        serde_json::from_value(json!({"labels": {"名": "值"}, "keep": true})).unwrap();
    assert_eq!(
        client.take_disk_version(&id(), key, &take).await.unwrap(),
        version
    );
    let all = client
        .list_disk_versions(&id(), &PageQuery::default())
        .await
        .unwrap();
    assert_eq!((all.versions.len(), all.layers), (1, 2));
    // A page with nothing on it and a cursor is not the end.
    let walked = client
        .iter_disk_versions(&id(), PageQuery::limit(1))
        .collect()
        .await
        .unwrap();
    assert_eq!(walked, vec![version.clone()]);
    let rules: models::DiskVersionRules =
        serde_json::from_value(json!({"keep_last_count": 3})).unwrap();
    client.set_disk_version_rules(&id(), &rules).await.unwrap();
    let amend: models::AmendDiskVersionRequest =
        serde_json::from_value(json!({"keep": false})).unwrap();
    assert_eq!(
        client
            .amend_disk_version(&id(), &version_id, &amend)
            .await
            .unwrap(),
        version
    );
    assert_eq!(
        client
            .delete_disk_version(&id(), &version_id)
            .await
            .unwrap(),
        version
    );
    // An ID is one segment of the path, whatever is in it.
    client.delete_disk_version(&id(), "a/b?c").await.unwrap();
    assert!(client.delete_disk_version(&id(), "").await.is_err());

    let requests = mock.requests();
    let base = format!("/v1/sandboxes/{SANDBOX}/disk-versions");
    assert_eq!(requests[0].header("idempotency-key"), Some("take-0001"));
    assert_eq!(
        (requests[0].method.as_str(), requests[0].target.as_str()),
        ("POST", base.as_str())
    );
    assert_eq!(requests[0].json(), value(&take));
    expect(&requests[1], "GET", &base, false, None);
    expect(&requests[2], "GET", &format!("{base}?limit=1"), false, None);
    expect(
        &requests[3],
        "GET",
        &format!("{base}?cursor=4&limit=1"),
        false,
        None,
    );
    expect(
        &requests[4],
        "PUT",
        &format!("{base}/rules"),
        true,
        Some(json!({"keep_last_count": 3})),
    );
    expect(
        &requests[5],
        "PATCH",
        &format!("{base}/{version_id}"),
        true,
        Some(json!({"keep": false})),
    );
    expect(
        &requests[6],
        "DELETE",
        &format!("{base}/{version_id}"),
        true,
        None,
    );
    expect(
        &requests[7],
        "DELETE",
        &format!("{base}/a%2Fb%3Fc"),
        true,
        None,
    );
    assert_eq!(requests.len(), 8);
}

#[tokio::test]
async fn the_disk_versions_of_all_sandboxes_are_listed_past_an_empty_page() {
    let version_id = format!("dv1-{SANDBOX}-0123456789abcdef0123456789abcdef");
    let version = json!({
        "id": version_id, "sequence": 4, "taken_at_ms": 7, "labels": {}, "keep": true,
        "durability": "durable",
    });
    let found = json!({"version": version, "sandbox_id": SANDBOX, "state": "durable"});
    let last = json!({"versions": [found], "next_cursor": null});
    let next = format!("7.{version_id}");
    let empty = json!({"versions": [], "next_cursor": next});
    let usage = json!({
        "disks": [{"sandbox_id": SANDBOX, "size_bytes": 10, "held_bytes": 3,
                   "held_mib_seconds": 60, "dropped_versions": 2, "ended_at_ms": 9}],
        "durable": {"versions": 1, "stored_bytes": 5, "versions_max": 100, "bytes_max": 1000},
        "next_cursor": null,
    });
    let answers = (version.clone(), found.clone());
    let mock = Mock::start(move |recorded| {
        let paged = recorded.query.as_deref().unwrap_or_default();
        match (recorded.method.as_str(), recorded.path.as_str()) {
            ("GET", "/v1/disk-versions") if paged.contains("cursor") => ok(last.clone()),
            ("GET", "/v1/disk-versions") => ok(empty.clone()),
            ("GET", "/v1/disk-version-usage") => ok(usage.clone()),
            ("GET", _) => ok(answers.1.clone()),
            _ => ok(answers.0.clone()),
        }
    })
    .await;
    let client = client(&mock);
    let query = DiskVersionQuery {
        page: PageQuery::limit(2),
        sandbox_id: Some(id()),
        labels: vec![("名".to_owned(), "a=b".to_owned())],
        state: Some(models::DiskVersionState::Durable),
        taken_from_ms: Some(5),
        taken_before_ms: Some(9),
    };
    let walked = client.iter_tenant_disk_versions(query).collect().await;
    assert_eq!(value(&walked.unwrap()), json!([found]));
    let one = client.get_disk_version(&version_id).await.unwrap();
    assert_eq!(value(&one), found);
    let amend: models::AmendDiskVersionRequest =
        serde_json::from_value(json!({"expires_after_secs": 60})).unwrap();
    let amended = client.amend_tenant_disk_version(&version_id, &amend).await;
    assert_eq!(value(&amended.unwrap()), version);
    let deleted = client.delete_tenant_disk_version(&version_id).await;
    assert_eq!(value(&deleted.unwrap()), version);
    let disks = client
        .iter_disk_version_usage(PageQuery::default())
        .collect()
        .await;
    assert_eq!(disks.unwrap()[0].held_mib_seconds, 60);
    let unnamed = DiskVersionQuery {
        labels: vec![(String::new(), "b".to_owned())],
        ..DiskVersionQuery::default()
    };
    assert!(client.list_tenant_disk_versions(&unnamed).await.is_err());

    let requests = mock.requests();
    let filters = format!(
        "limit=2&sandbox_id={SANDBOX}&label=%E5%90%8D%3Da%3Db&state=durable&taken_from_ms=5\
         &taken_before_ms=9"
    );
    let base = "/v1/disk-versions";
    expect(
        &requests[0],
        "GET",
        &format!("{base}?{filters}"),
        false,
        None,
    );
    let second = format!("{base}?cursor={next}&{filters}");
    expect(&requests[1], "GET", &second, false, None);
    let one = format!("{base}/{version_id}");
    expect(&requests[2], "GET", &one, false, None);
    let amend = json!({"expires_after_secs": 60});
    expect(&requests[3], "PATCH", &one, true, Some(amend));
    expect(&requests[4], "DELETE", &one, true, None);
    expect(&requests[5], "GET", "/v1/disk-version-usage", false, None);
}
