//! Supervision of named executions over in-memory connections: restarts by policy, a client's
//! kill, a liveness end, the holds of a hook, and the report in the metrics.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::time::Duration;

use agentrun_agent_core::SupervisionTimings;
use agentrun_agent_state::AgentBounds;
use agentrun_guest_wire::operations::{
    HostFrame, KillExecutionFrame, MetricsResponse, SupervisedCommand,
};
use serde_json::{Value, json};
use support::{Client, agent};

fn quick() -> SupervisionTimings {
    SupervisionTimings {
        restart_first: Duration::from_millis(20),
        restart_most: Duration::from_millis(80),
        restart_reset: Duration::from_secs(600),
        kill_grace: Duration::from_millis(200),
    }
}

async fn supervised(client: &mut Client) -> Vec<SupervisedCommand> {
    let id = client.request("metrics", "get_metrics", None).await;
    let mut others = Vec::new();
    let answer = client.outcome(id, &mut others).await.unwrap();
    let metrics: MetricsResponse = serde_json::from_value(answer.payload.unwrap()).unwrap();
    metrics.supervised
}

/// Waits until the report of `name` satisfies `done`.
async fn until(
    client: &mut Client,
    name: &str,
    done: impl Fn(&SupervisedCommand) -> bool,
) -> SupervisedCommand {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let report = supervised(client).await;
        if let Some(command) = report.iter().find(|command| command.name == name)
            && done(command)
        {
            return command.clone();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the supervision of {name} never came to it: {report:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn execute(client: &mut Client, key: &str, payload: Value) -> u64 {
    let id = client.request(key, "execute", Some(payload)).await;
    let mut others = Vec::new();
    let answer = client.outcome(id, &mut others).await.unwrap();
    assert_eq!(answer.operation, "exec_accepted");
    answer.payload.unwrap()["execution_id"].as_u64().unwrap()
}

#[tokio::test]
async fn a_failing_execution_is_started_again_on_failure() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    agent.set_supervision_timings(quick());
    let mut client = Client::connect(&agent);
    client.hello().await;
    execute(
        &mut client,
        "e1",
        json!({"argv": ["exit", "3"], "name": "app", "supervision": {"restart": "on_failure"}}),
    )
    .await;
    let command = until(&mut client, "app", |command| command.restarts >= 2).await;
    assert_eq!(command.last_end.unwrap().exit_code, 3);
    assert!(!command.last_end.unwrap().liveness);
    assert!(record.spawns.lock().len() >= 3);
}

#[tokio::test]
async fn a_clean_exit_ends_an_on_failure_supervision() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    agent.set_supervision_timings(quick());
    let mut client = Client::connect(&agent);
    client.hello().await;
    execute(
        &mut client,
        "e1",
        json!({"argv": ["exit", "0"], "name": "app", "supervision": {"restart": "on_failure"}}),
    )
    .await;
    let command = until(&mut client, "app", |command| command.last_end.is_some()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(command.restarts, 0);
    assert!(!command.running);
    assert_eq!(record.spawns.lock().len(), 1);
}

#[tokio::test]
async fn a_client_s_kill_ends_the_supervision_for_good() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    agent.set_supervision_timings(quick());
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = execute(
        &mut client,
        "e1",
        json!({"argv": ["sleep"], "name": "app", "supervision": {"restart": "always"}}),
    )
    .await;
    client
        .send(&HostFrame::KillExecution(KillExecutionFrame {
            execution_id: id,
            grace_ms: None,
        }))
        .await;
    let command = until(&mut client, "app", |command| command.last_end.is_some()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(command.restarts, 0);
    assert_eq!(record.spawns.lock().len(), 1);
}

async fn closed_port() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

fn liveness(port: u16) -> Value {
    json!({
        "probe": {"kind": "tcp", "port": port},
        "period_ms": 1000,
        "timeout_ms": 200,
        "failure_threshold": 1,
        "initial_delay_ms": 0,
    })
}

#[tokio::test]
async fn a_failed_liveness_ends_the_execution_and_starts_it_again() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    agent.set_supervision_timings(quick());
    let mut client = Client::connect(&agent);
    client.hello().await;
    let port = closed_port().await;
    execute(
        &mut client,
        "e1",
        json!({"argv": ["sleep"], "name": "web", "supervision": {"liveness": liveness(port), "restart": "on_failure"}}),
    )
    .await;
    let command = until(&mut client, "web", |command| command.restarts >= 1).await;
    assert!(command.liveness_kills >= 1);
    let end = command.last_end.unwrap();
    assert!(end.liveness);
    assert_eq!(end.exit_code, 143);
}

#[tokio::test]
async fn a_before_checkpoint_hook_holds_the_checks() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    agent.set_supervision_timings(quick());
    let mut client = Client::connect(&agent);
    client.hello().await;
    let id = client
        .request(
            "hooks",
            "set_hooks",
            Some(json!({"env": {}, "before_checkpoint": {
                "action": {"kind": "exec", "argv": ["exit", "0"]},
                "mode": "sync", "on_failure": "ignore", "timeout_ms": 1000,
            }})),
        )
        .await;
    client.answer(id).await;
    let id = client
        .request(
            "run",
            "run_hook",
            Some(json!({"point": "before_checkpoint", "reason": "checkpoint", "wait_ms": 1000})),
        )
        .await;
    client.answer(id).await;
    let port = closed_port().await;
    execute(
        &mut client,
        "e1",
        json!({"argv": ["sleep"], "name": "web", "supervision": {"liveness": liveness(port), "restart": "on_failure"}}),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let report = supervised(&mut client).await;
    assert_eq!(report[0].liveness_kills, 0, "{report:?}");
    assert!(report[0].running);
    // An after_restore request ends the hold.
    let id = client
        .request(
            "after",
            "run_hook",
            Some(json!({"point": "after_restore", "reason": "source_resumed", "wait_ms": 1000})),
        )
        .await;
    client.answer(id).await;
    until(&mut client, "web", |command| command.liveness_kills >= 1).await;
}

#[tokio::test]
async fn a_plain_execution_under_the_name_ends_its_supervision() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    agent.set_supervision_timings(SupervisionTimings {
        restart_first: Duration::from_secs(60),
        ..quick()
    });
    let mut client = Client::connect(&agent);
    client.hello().await;
    execute(
        &mut client,
        "e1",
        json!({"argv": ["exit", "1"], "name": "app", "supervision": {"restart": "always"}}),
    )
    .await;
    until(&mut client, "app", |command| command.last_end.is_some()).await;
    execute(&mut client, "e2", json!({"argv": ["sleep"], "name": "app"})).await;
    assert!(supervised(&mut client).await.is_empty());
}
