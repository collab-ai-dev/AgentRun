use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{SandboxConfinement, Supervision, TcpLivenessProbe};

use super::*;

fn request(name: Option<&str>, liveness: bool, network: Option<SandboxNetwork>) -> ExecRequest {
    ExecRequest {
        argv: vec!["x".to_string()],
        cwd: None,
        env: None,
        run_as: None,
        confinement: network.map(|network| {
            Confinement::Sandbox(SandboxConfinement {
                network,
                timeout_ms: 1000,
                workspace_id: None,
            })
        }),
        name: name.map(str::to_string),
        supervision: Some(Supervision {
            liveness: liveness.then_some(Liveness {
                probe: LivenessProbe::Tcp(TcpLivenessProbe { port: 80 }),
                period_ms: 1000,
                timeout_ms: 100,
                failure_threshold: 1,
                initial_delay_ms: None,
            }),
            restart: Some(RestartPolicy::Always),
        }),
        whole_tree: None,
        oom_score_adj: None,
        output_window: None,
    }
}

#[test]
fn a_supervision_needs_a_name_and_a_liveness_the_guests_network() {
    check(&request(Some("app"), true, None)).unwrap();
    check(&request(Some("app"), true, Some(SandboxNetwork::Shared))).unwrap();
    check(&request(Some("app"), false, Some(SandboxNetwork::Private))).unwrap();
    let error = check(&request(None, false, None)).unwrap_err();
    assert_eq!(error.code, AgentErrorCode::InvalidRequest);
    let error = check(&request(Some("app"), true, Some(SandboxNetwork::Private))).unwrap_err();
    assert_eq!(error.code, AgentErrorCode::InvalidRequest);
}

fn entry(over: bool) -> Arc<Entry> {
    Arc::new(Entry {
        request: request(Some("n"), false, None),
        state: Mutex::new(State {
            over,
            ..State::default()
        }),
    })
}

#[test]
fn a_command_is_held_together_where_it_asks_and_a_supervised_one_where_the_guest_can() {
    use crate::connection::tree_of;
    use crate::platform::WholeTree;

    let mut supervised = request(Some("app"), false, None);
    assert_eq!(tree_of(&supervised), WholeTree::Preferred);
    supervised.whole_tree = Some(true);
    assert_eq!(tree_of(&supervised), WholeTree::Required);
    let mut plain = request(None, false, None);
    plain.supervision = None;
    for (asked, tree) in [
        (None, WholeTree::Unasked),
        (Some(false), WholeTree::Unasked),
        (Some(true), WholeTree::Required),
    ] {
        plain.whole_tree = asked;
        assert_eq!(tree_of(&plain), tree);
    }
}

#[test]
fn at_most_32_names_are_supervised_and_an_ended_one_gives_its_place() {
    let supervisor = Supervisor::default();
    for index in 0..SUPERVISED_MOST {
        supervisor
            .names
            .lock()
            .insert(format!("n{index:02}"), entry(index == 7));
    }
    // A name already held has its place.
    supervisor.room("n00").unwrap();
    // A new one takes the place of the ended one.
    supervisor.room("new").unwrap();
    assert!(!supervisor.names.lock().contains_key("n07"));
    supervisor
        .names
        .lock()
        .insert("new".to_string(), entry(false));
    let error = supervisor.room("another").unwrap_err();
    assert_eq!(error.code, AgentErrorCode::ResourceExhausted);
}

#[test]
fn the_report_names_each_supervised_name() {
    let supervisor = Supervisor::default();
    let held = entry(false);
    {
        let mut state = held.state.lock();
        state.running = true;
        state.execution_id = Some(4);
        state.restarts = 2;
        state.liveness_kills = 1;
    }
    supervisor.names.lock().insert("app".to_string(), held);
    let report = supervisor.report();
    assert_eq!(report.len(), 1);
    assert_eq!(report[0].name, "app");
    assert!(report[0].running);
    assert_eq!(report[0].execution_id, Some(4));
    assert_eq!(report[0].restarts, 2);
    assert_eq!(report[0].liveness_kills, 1);
    supervisor.release("app");
    assert!(supervisor.report().is_empty());
}

#[tokio::test]
async fn a_liveness_probe_passes_on_a_listener_and_fails_without_one() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = u32::from(listener.local_addr().unwrap().port());
    let tcp = LivenessProbe::Tcp(TcpLivenessProbe { port });
    assert!(probe(&tcp, Duration::from_secs(2)).await);
    let http = LivenessProbe::Http(agentrun_guest_wire::operations::HttpLivenessProbe {
        port,
        path: "/health".to_string(),
    });
    let server = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = [0u8; 256];
        let _ = stream.read(&mut buffer).await;
        stream
            .write_all(b"HTTP/1.0 503 Busy\r\n\r\n")
            .await
            .unwrap();
    });
    assert!(!probe(&http, Duration::from_secs(2)).await);
    server.await.unwrap();
    // Nothing listens there any more.
    assert!(!probe(&tcp, Duration::from_secs(2)).await);
}
