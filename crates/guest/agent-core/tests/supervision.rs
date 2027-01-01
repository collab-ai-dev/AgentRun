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
    // Each run leaves something running.
    record.left.lock().extend(100..200);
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
    let left = record.left.lock();
    assert!(
        !left.contains(&100) && !left.contains(&101),
        "the next run needs the ports of what the run before left"
    );
}

#[tokio::test]
async fn a_clean_exit_ends_an_on_failure_supervision() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    record.left.lock().insert(100);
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
    assert!(
        record.left.lock().contains(&100),
        "nothing ends because its parent ended"
    );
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

async fn hook(client: &mut Client, key: &str, point: &str) {
    let body = json!({"point": point, "reason": "checkpoint", "wait_ms": 5000});
    let id = client.request(key, "run_hook", Some(body)).await;
    client.answer(id).await;
}

fn quick_hook(argv: &[&str], mode: &str) -> Value {
    json!({
        "action": {"kind": "exec", "argv": argv},
        "mode": mode, "on_failure": "ignore", "timeout_ms": 5000,
    })
}

#[tokio::test]
async fn what_a_hook_closed_starts_again_only_after_its_counterpart() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    agent.set_supervision_timings(quick());
    let mut client = Client::connect(&agent);
    client.hello().await;
    let hooks = json!({
        "env": {},
        "before_checkpoint": quick_hook(&["exit", "0"], "sync"),
        "after_restore": quick_hook(&["last", "500"], "async"),
    });
    let id = client.request("hooks", "set_hooks", Some(hooks)).await;
    client.answer(id).await;
    hook(&mut client, "closes", "before_checkpoint").await;
    execute(
        &mut client,
        "e1",
        json!({"argv": ["exit", "3"], "name": "app", "supervision": {"restart": "always"}}),
    )
    .await;
    until(&mut client, "app", |command| command.last_end.is_some()).await;
    // The restored guest: its mounts and its environment come before the counterpart.
    let mut restored = Client::connect(&agent);
    restored
        .seeded_hello("0123456789abcdef0123456789abcdef", 1)
        .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(supervised(&mut restored).await[0].restarts, 0);
    // Nor while the counterpart runs.
    hook(&mut restored, "opens", "after_restore").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(supervised(&mut restored).await[0].restarts, 0);
    until(&mut restored, "app", |command| command.restarts >= 1).await;
}

#[tokio::test]
async fn the_name_of_the_template_s_application_is_not_a_client_s() {
    let (agent, record) = agent(AgentBounds::DEFAULT);
    let mut client = Client::connect(&agent);
    client.hello().await;
    let named = json!({"argv": ["sleep"], "name": agentrun_agent_core::APPLICATION_NAME});
    let id = client.request("e1", "execute", Some(named)).await;
    assert_eq!(
        client.refusal(id).await.code,
        agentrun_guest_wire::AgentErrorCode::InvalidRequest
    );
    assert!(record.spawns.lock().is_empty());
}

#[tokio::test]
async fn an_execution_that_takes_over_a_name_goes_on_with_its_counts() {
    let (agent, _) = agent(AgentBounds::DEFAULT);
    agent.set_supervision_timings(quick());
    let mut client = Client::connect(&agent);
    client.hello().await;
    let failing =
        json!({"argv": ["exit", "3"], "name": "app", "supervision": {"restart": "always"}});
    let id = execute(&mut client, "e1", failing).await;
    let before = until(&mut client, "app", |command| command.restarts >= 2).await;
    assert!(before.execution_id >= Some(id));
    let next = json!({"argv": ["sleep"], "name": "app", "supervision": {"restart": "on_failure"}});
    // Its restarts come and go: the name is free between two of them.
    let deadline = tokio::time::Instant::now() + support::WAIT;
    let mut key = 0;
    let taken = loop {
        key += 1;
        let id = client
            .request(&format!("n{key}"), "execute", Some(next.clone()))
            .await;
        if let Ok(answer) = client.outcome(id, &mut Vec::new()).await
            && let payload = answer.payload.unwrap()
            && payload["started"] != json!(false)
        {
            break payload["execution_id"].as_u64().unwrap();
        }
        assert!(tokio::time::Instant::now() < deadline);
    };
    let after = supervised(&mut client).await.remove(0);
    assert_eq!(after.execution_id, Some(taken));
    assert!(after.running && after.restarts >= before.restarts);
    assert_eq!(after.last_end.unwrap().exit_code, 3);
}
