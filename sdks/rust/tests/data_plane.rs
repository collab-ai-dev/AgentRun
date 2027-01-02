//! The data plane through a local mock of owner ingress: the upgrade with a connect ticket, the
//! agent stream (exec, PTY, files) and a guest port, and how a refused upgrade is retried.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_sdk::data_plane::{
    ConnectPolicy, DataPlaneTarget, ExecRequest, PortOptions, RunOptions, SessionEvent,
    SessionRequest, UploadOptions,
};
use agentrun_sdk::{BodyCode, Client, DataPlaneCode, Endpoint, Error, RetryPolicy, SandboxId};
use serde_json::json;
use support::agent::{HELLO_FILE, Hello};
use support::{Counter, Mock, Reply, SANDBOX, error, ok, retry_after, ticket};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn client(endpoint: String) -> Client {
    Client::builder(endpoint)
        .token("tenant-token")
        .connect_policy(ConnectPolicy {
            answer: Duration::from_millis(150),
            pause: Duration::from_millis(20),
            total: Duration::from_millis(600),
        })
        .retry_policy(RetryPolicy {
            max_attempts: 3,
            initial_backoff: Duration::from_millis(5),
            max_backoff: Duration::from_millis(20),
            max_retry_after: Duration::from_secs(5),
        })
        .build()
        .unwrap()
}

fn id() -> SandboxId {
    SandboxId::parse(SANDBOX).unwrap()
}

/// A record whose data plane is `endpoint`.
fn record(endpoint: &str) -> serde_json::Value {
    let mut sandbox = serde_json::to_value(agentrun_sdk::models::Sandbox {
        sandbox_id: SANDBOX.to_string(),
        ..agentrun_sdk::models::Sandbox::default()
    })
    .unwrap();
    sandbox["data_plane"] = json!({"mode": "redirect", "endpoint": endpoint,
        "protocol": "sandbox-vsock-http-upgrade-v1"});
    sandbox
}

/// A mock that is both the API and the owner's data plane.
async fn node(upgrade: impl Fn(usize) -> Reply + Send + Sync + 'static) -> Mock {
    let endpoint = std::sync::Arc::new(parking_lot::Mutex::new(String::new()));
    let seen_endpoint = std::sync::Arc::clone(&endpoint);
    let upgrades = Counter::default();
    let mock = Mock::start(move |request| {
        if request.header("upgrade").is_some() {
            return upgrade(upgrades.next());
        }
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", _) => ok(record(&seen_endpoint.lock())),
            ("POST", path) if path.ends_with("/connect") => ok(ticket(SANDBOX)),
            ("POST", path) if path.ends_with("/ports/22/ticket") => ok(json!({
                "sandbox_id": SANDBOX, "port": 22, "ticket": "atk1.port.ticket",
                "expires_at_ms": u64::MAX / 2
            })),
            _ => error(404, "not_found", false),
        }
    })
    .await;
    *endpoint.lock() = mock.endpoint();
    mock
}

#[tokio::test]
async fn the_agent_stream_runs_a_command_a_pty_and_a_file_transfer() {
    let mock = node(|_| Reply::Agent(Hello::Ready)).await;
    let client = client(mock.endpoint());
    let agent = client.agent(&id()).await.unwrap();
    assert_eq!(agent.agent_build(), "mock-agent/1");

    let output = agent
        .run(&ExecRequest::new(["echo", "through", "ingress"]))
        .await
        .unwrap();
    assert_eq!(output.stdout, b"through ingress\n");

    let mut session = agent
        .open_session(&SessionRequest::pty(["/bin/sh"], 24, 80))
        .await
        .unwrap();
    session.next().await.unwrap();
    session.write(b"exit\n").await.unwrap();
    assert!(matches!(
        session.next().await.unwrap(),
        Some(SessionEvent::Exit(_))
    ));

    let uploaded = agent
        .upload_bytes(
            "/tmp/in",
            b"some bytes for the guest",
            &UploadOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(uploaded.bytes, 24);
    assert_eq!(
        mock.seen.lock().uploads["/tmp/in"],
        b"some bytes for the guest"
    );
    assert_eq!(
        agent.download_bytes("/etc/hello").await.unwrap(),
        HELLO_FILE
    );

    let requests = mock.requests();
    let paths: Vec<_> = requests
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert_eq!(
        paths,
        vec![
            format!("GET /v1/sandboxes/{SANDBOX}"),
            format!("POST /v1/sandboxes/{SANDBOX}/connect"),
            format!("GET /v1/sandboxes/{SANDBOX}/agent"),
        ]
    );
    let upgrade = &requests[2];
    assert_eq!(
        upgrade.header("authorization"),
        Some("Bearer atk1.renewed.ticket")
    );
    assert_eq!(upgrade.header("upgrade"), Some("agentrun-vsock"));
    assert_eq!(upgrade.header("connection"), Some("upgrade"));
    assert_eq!(
        upgrade.header("host"),
        Some(mock.address.to_string().as_str())
    );
}

#[tokio::test]
async fn a_workspace_is_made_read_as_a_layer_committed_and_dropped() {
    let mock = node(|_| Reply::Agent(Hello::Ready)).await;
    let client = client(mock.endpoint());
    let agent = client.agent(&id()).await.unwrap();
    assert_eq!(agent.create_workspace("/srv", None).await.unwrap(), "fresh");
    let named = agent.create_workspace("/srv", Some("w1")).await.unwrap();
    assert_eq!(named, "w1");
    // The layer comes in frames before the answer that ends it.
    let layer = agent.diff_workspace("w1").await.unwrap();
    assert_eq!(layer, b"a layer in two"[..]);
    // One that lacks bytes is no layer.
    assert!(agent.diff_workspace("short").await.is_err());
    let done = agent.commit_workspace("w1").await.unwrap();
    assert_eq!((done.files_changed, done.bytes_written), (2, 9));
    assert!(agent.delete_workspace("w1").await.unwrap());
    assert!(!agent.delete_workspace("gone").await.unwrap());
}

#[tokio::test]
async fn a_create_s_ticket_opens_the_stream_without_another_call() {
    let mock = Mock::start(|_| Reply::Agent(Hello::Ready)).await;
    let client = client("http://127.0.0.1:1".to_string());
    let mut target = DataPlaneTarget::new(
        id(),
        Endpoint::parse(&mock.endpoint()).unwrap(),
        "atk1.first.ticket",
        u64::MAX,
    );
    let agent = client.connect_agent(&mut target).await.unwrap();
    agent.probe().await.unwrap();
    let recorded = mock.only();
    assert_eq!(
        recorded.header("authorization"),
        Some("Bearer atk1.first.ticket")
    );
}

#[tokio::test]
async fn a_port_stream_carries_bytes_both_ways() {
    let mock = Mock::start(|_| Reply::Echo).await;
    let client = client("http://127.0.0.1:1".to_string());
    let mut target = DataPlaneTarget::new(
        id(),
        Endpoint::parse(&mock.endpoint()).unwrap(),
        "atk1.t.t",
        u64::MAX,
    );
    let mut stream = client.connect_port(&mut target, 8080).await.unwrap();
    stream.write_all(b"ping over the port").await.unwrap();
    stream.shutdown().await.unwrap();
    let mut back = Vec::new();
    stream.read_to_end(&mut back).await.unwrap();
    assert_eq!(back, b"ping over the port");
    assert_eq!(
        mock.only().path,
        format!("/v1/sandboxes/{SANDBOX}/ports/8080")
    );
    let error = client.connect_port(&mut target, 0).await.unwrap_err();
    assert!(matches!(error, Error::InvalidArgument { .. }));
}

#[tokio::test]
async fn a_port_streams_caller_names_its_bound_and_its_request() {
    let mock = Mock::start(|_| Reply::Echo).await;
    let client = client("http://127.0.0.1:1".to_string());
    let mut target = DataPlaneTarget::new(
        id(),
        Endpoint::parse(&mock.endpoint()).unwrap(),
        "atk1.t.t",
        u64::MAX,
    );
    let request_id = agentrun_identity::RequestId::new_v7();
    let options = PortOptions {
        idle: Some(Duration::from_secs(3_600)),
        request_id: Some(request_id),
    };
    (client.connect_port_with(&mut target, 8080, &options).await).unwrap();
    let request = mock.only();
    assert_eq!(request.header("x-agentrun-stream-idle-secs"), Some("3600"));
    let sent = request.header("x-agentrun-request-id").map(str::to_owned);
    assert_eq!(sent, Some(request_id.to_string()));
}

#[tokio::test]
async fn an_expired_ticket_is_renewed_and_the_upgrade_retried() {
    let mock = node(|attempt| match attempt {
        1 => error(401, "capability_expired", false),
        _ => Reply::Agent(Hello::Ready),
    })
    .await;
    let client = client(mock.endpoint());
    let mut target = DataPlaneTarget::new(
        id(),
        Endpoint::parse(&mock.endpoint()).unwrap(),
        "atk1.old.ticket",
        u64::MAX,
    );
    let agent = client.connect_agent(&mut target).await.unwrap();
    agent.probe().await.unwrap();
    assert_eq!(target.ticket(), "atk1.renewed.ticket");
    let requests = mock.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(
        requests[0].header("authorization"),
        Some("Bearer atk1.old.ticket")
    );
    assert!(requests[1].path.ends_with("/connect"));
    assert_eq!(
        requests[2].header("authorization"),
        Some("Bearer atk1.renewed.ticket")
    );
}

/// A renewal never opens more than the first ticket did.
#[tokio::test]
async fn a_port_s_ticket_is_renewed_by_its_own_route() {
    let mock = node(|attempt| match attempt {
        1 => error(401, "capability_expired", false),
        _ => Reply::Echo,
    })
    .await;
    let client = client(mock.endpoint());
    let mut target = client.data_plane_port(&id(), 22, Some(60)).await.unwrap();
    client.connect_port(&mut target, 22).await.unwrap();
    let requests = mock.requests();
    let asked: Vec<&str> = requests
        .iter()
        .filter(|request| request.method == "POST")
        .map(|request| request.path.as_str())
        .collect();
    let route = format!("/v1/sandboxes/{SANDBOX}/ports/22/ticket");
    assert_eq!(asked, [&route, &route]);
    assert_eq!(
        requests.last().unwrap().header("authorization"),
        Some("Bearer atk1.port.ticket")
    );
}

#[tokio::test]
async fn an_unavailable_owner_is_looked_up_again() {
    let mock = node(|attempt| match attempt {
        1 => retry_after(503, "owner_unavailable", 10),
        _ => Reply::Agent(Hello::Ready),
    })
    .await;
    let client = client(mock.endpoint());
    let mut target = DataPlaneTarget::new(
        id(),
        Endpoint::parse(&mock.endpoint()).unwrap(),
        "atk1.t.t",
        u64::MAX,
    );
    client.connect_agent(&mut target).await.unwrap();
    let paths: Vec<_> = mock
        .requests()
        .iter()
        .map(|r| r.method.to_string())
        .collect();
    assert_eq!(paths, vec!["GET", "GET", "GET"]);
    assert!(mock.requests()[1].header("upgrade").is_none());
}

#[tokio::test]
async fn a_refusal_that_cannot_pass_is_returned_with_its_data_plane_code() {
    let mock = node(|_| error(403, "capability_scope_denied", false)).await;
    let client = client(mock.endpoint());
    let error = client.agent(&id()).await.unwrap_err();
    assert_eq!(
        error.code(),
        Some(BodyCode::DataPlane(DataPlaneCode::CapabilityScopeDenied))
    );
    assert_eq!(error.status(), Some(403));
    let upgrades = mock
        .requests()
        .iter()
        .filter(|r| r.header("upgrade").is_some())
        .count();
    assert_eq!(upgrades, 1);
}

#[tokio::test]
async fn an_upgrade_answered_without_switching_is_an_error() {
    let mock = Mock::start(|_| Reply::Text {
        status: 200,
        body: "not an upgrade",
    })
    .await;
    let client = client("http://127.0.0.1:1".to_string());
    let mut target = DataPlaneTarget::new(
        id(),
        Endpoint::parse(&mock.endpoint()).unwrap(),
        "atk1.t.t",
        u64::MAX,
    );
    let error = client.connect_agent(&mut target).await.unwrap_err();
    assert!(
        matches!(error, Error::UnexpectedAnswer { status: 200, .. }),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_record_without_a_data_plane_cannot_be_reached() {
    let mock = Mock::start(|request| {
        if request.method == "GET" {
            ok(serde_json::to_value(agentrun_sdk::models::Sandbox {
                sandbox_id: SANDBOX.to_string(),
                archived: true,
                ..agentrun_sdk::models::Sandbox::default()
            })
            .unwrap())
        } else {
            ok(ticket(SANDBOX))
        }
    })
    .await;
    let error = client(mock.endpoint()).agent(&id()).await.unwrap_err();
    assert!(error.to_string().contains("names no data plane"), "{error}");
}

fn target(mock: &Mock) -> DataPlaneTarget {
    let endpoint = Endpoint::parse(&mock.endpoint()).unwrap();
    DataPlaneTarget::new(id(), endpoint, "atk1.t.t", u64::MAX)
}

fn upgrades(mock: &Mock) -> usize {
    let requests = mock.requests();
    let upgrades = requests.iter().filter(|r| r.header("upgrade").is_some());
    upgrades.count()
}

/// A connection that a guest took before it was restored is never answered; a new one is.
#[tokio::test]
async fn an_agent_that_does_not_answer_is_asked_over_a_new_connection() {
    let mock = node(|attempt| match attempt {
        1 | 2 => Reply::Agent(Hello::Silent),
        _ => Reply::Agent(Hello::Ready),
    })
    .await;
    let agent = client(mock.endpoint())
        .connect_agent(&mut target(&mock))
        .await
        .unwrap();
    agent.probe().await.unwrap();
    assert_eq!(upgrades(&mock), 3);
}

#[tokio::test]
async fn an_agent_that_never_answers_ends_the_connect_at_its_bound() {
    let mock = node(|_| Reply::Agent(Hello::Silent)).await;
    let started = std::time::Instant::now();
    let error = client(mock.endpoint())
        .connect_agent(&mut target(&mock))
        .await
        .unwrap_err();
    let Error::ConnectTimedOut { attempts, last, .. } = &error else {
        panic!("{error:?}");
    };
    assert!((2..=5).contains(attempts), "{attempts}");
    assert!(matches!(**last, Error::Timeout { .. }), "{last:?}");
    assert!(started.elapsed() >= Duration::from_millis(550));
    assert!(agentrun_error::ErrorExt::is_retryable(&error));
}

#[tokio::test]
async fn an_agent_that_can_never_be_talked_to_is_asked_once() {
    let mock = node(|_| Reply::Agent(Hello::OtherMajor)).await;
    let error = client(mock.endpoint())
        .connect_agent(&mut target(&mock))
        .await
        .unwrap_err();
    assert!(matches!(error, Error::Wire { .. }), "{error:?}");
    assert_eq!(upgrades(&mock), 1);
}

#[tokio::test]
async fn a_lost_connection_does_not_lose_a_command() {
    let mock = node(|_| Reply::Agent(Hello::Ready)).await;
    mock.seen.lock().cuts = 2;
    let output = client(mock.endpoint())
        .run_resumable(
            &mut target(&mock),
            &ExecRequest::new(["cut"]),
            &RunOptions::default(),
        )
        .await
        .unwrap();
    assert_eq!(output.stdout, support::agent::CUT);
    assert_eq!((output.exit_code, output.lost_stdout), (0, 0));
    let from: Vec<_> = (mock.seen.lock().attaches.iter())
        .map(|attach| attach["output"][0]["offset"].as_u64())
        .collect();
    assert_eq!(from, [Some(3), Some(6)]);
}

/// A pause ends every stream of its sandbox: the command waits there, and is not woken for it.
#[tokio::test]
async fn a_paused_sandbox_is_not_resumed_for_the_rest_of_a_command() {
    let paused = Mock::start(|request| {
        if request.header("upgrade").is_some() {
            return Reply::Agent(Hello::Ready);
        }
        let mut sandbox = record("http://127.0.0.1:1");
        sandbox["state"] = json!("paused");
        ok(sandbox)
    })
    .await;
    paused.seen.lock().cuts = 1;
    let error = client(paused.endpoint())
        .run_resumable(
            &mut target(&paused),
            &ExecRequest::new(["cut"]),
            &RunOptions::default(),
        )
        .await
        .unwrap_err();
    let Error::SandboxPaused {
        execution, cursor, ..
    } = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(*execution, Some(1));
    let stdout = agentrun_sdk::data_plane::OutputStream::Stdout;
    assert_eq!(cursor.offset(stdout), 3);
    assert_eq!(upgrades(&paused), 1);
}
