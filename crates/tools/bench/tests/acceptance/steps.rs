//! Steps every scenario shares: errors as the first broken expectation, generated models built
//! from JSON, the sandbox calls through the SDK, and waits.

use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{ExecRequest, UploadOptions};
use agentrun_sdk::models::{CreateSandboxRequest, Sandbox};
use agentrun_sdk::{Client, ForkOutcome, SandboxId};
use serde::de::DeserializeOwned;

use crate::node::TEMPLATE;
use crate::runner::Outcome;

/// Names a failure by the step that met it.
pub trait Ctx<T> {
    fn ctx(self, what: &str) -> Result<T, String>;
}

impl<T, E: std::fmt::Display> Ctx<T> for Result<T, E> {
    fn ctx(self, what: &str) -> Result<T, String> {
        self.map_err(|error| format!("{what}: {error}"))
    }
}

/// Fails with the message unless `holds`.
#[macro_export]
macro_rules! ensure {
    ($holds:expr, $($message:tt)+) => {{
        let holds: bool = $holds;
        if !holds {
            return Err(format!($($message)+));
        }
    }};
}

/// A generated model from its JSON.
pub fn model<T: DeserializeOwned>(value: serde_json::Value) -> Result<T, String> {
    serde_json::from_value(value.clone()).map_err(|error| format!("the model {value}: {error}"))
}

/// The wire name of a record's state.
pub fn state(sandbox: &Sandbox) -> String {
    serde_json::to_value(sandbox.state)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// A sandbox's ID.
pub fn id_of(sandbox: &Sandbox) -> Result<SandboxId, String> {
    SandboxId::parse(&sandbox.sandbox_id).ctx("the record's sandbox ID")
}

/// The code of an SDK error: its public code, else its text.
pub fn code_of(error: &agentrun_sdk::Error) -> String {
    match error.body() {
        Some(body) => serde_json::to_value(body.code)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| error.to_string()),
        None => error.to_string(),
    }
}

/// A boot of the test template.
pub fn boot_request() -> Result<CreateSandboxRequest, String> {
    model(serde_json::json!({"source": {"kind": "boot", "template": TEMPLATE}}))
}

/// A resizable boot: 1 to 4 vCPUs, starting at 1.
pub fn resizable_request() -> Result<CreateSandboxRequest, String> {
    model(serde_json::json!({
        "source": {
            "kind": "boot",
            "template": TEMPLATE,
            "vcpus": 1,
            "mem_mib": 2048,
            "vcpus_resize": {"max_vcpus": 4}
        }
    }))
}

/// Creates a sandbox by boot and checks it runs.
pub async fn create_running(client: &Client) -> Result<Sandbox, String> {
    let created = client
        .create_sandbox(&boot_request()?)
        .await
        .ctx("create by boot")?;
    ensure!(
        state(&created) == "running",
        "a created sandbox answers `running`, not `{}`",
        state(&created)
    );
    Ok(created)
}

/// Runs `argv` in the sandbox through the data plane: its exit code and standard output.
pub async fn exec(client: &Client, id: &SandboxId, argv: &[&str]) -> Result<(i64, String), String> {
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    let output = agent
        .run(&ExecRequest::new(argv.iter().copied()))
        .await
        .ctx("exec")?;
    Ok((
        output.exit_code,
        String::from_utf8_lossy(&output.stdout).into_owned(),
    ))
}

/// Opens `count` connections in `client`'s pool before a burst starts its clock: `count` calls
/// released at once from behind a barrier, so each takes a connection of its own, which then
/// stays idle in the pool for the burst's requests. Answers how many of the calls answered.
pub async fn open_connections(client: &Client, count: usize) -> usize {
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(count));
    let mut calls = tokio::task::JoinSet::new();
    for _ in 0..count {
        let (client, barrier) = (client.clone(), std::sync::Arc::clone(&barrier));
        calls.spawn(async move {
            barrier.wait().await;
            client
                .list_templates(&agentrun_sdk::PageQuery::default())
                .await
                .is_ok()
        });
    }
    let mut answered = 0;
    while let Some(call) = calls.join_next().await {
        if matches!(call, Ok(true)) {
            answered += 1;
        }
    }
    answered
}

/// The children of a fork: a standalone node answers them; a cell answers the fork's operation,
/// whose result names them once it succeeds, waited for up to `bound`.
pub async fn fork_children(
    client: &Client,
    outcome: ForkOutcome,
    bound: Duration,
) -> Result<Vec<SandboxId>, String> {
    match outcome {
        ForkOutcome::Forked(result) => result.sandboxes.iter().map(id_of).collect(),
        ForkOutcome::Accepted(operation) => {
            let waited = client
                .wait_operation(&operation.operation_id, Duration::from_millis(200), bound)
                .await;
            let done = match waited {
                Ok(done) => done,
                Err(error) => {
                    let last = client.get_operation(&operation.operation_id).await;
                    return Err(format!("wait for the fork: {error}; it reads {last:?}"));
                }
            };
            let value = serde_json::to_value(&done).ctx("the fork's operation")?;
            ensure!(
                value["state"] == serde_json::json!("succeeded"),
                "the fork's operation ends {value}"
            );
            // A fork succeeds with the children that found room: say why the others did not.
            if value["fork"]["failed"].as_u64().unwrap_or(0) > 0 {
                eprintln!("the fork's progress: {}", value["fork"]);
            }
            value["result"]["sandbox_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|child| {
                    SandboxId::parse(child.as_str().unwrap_or_default()).ctx("a child's ID")
                })
                .collect()
        }
    }
}

/// Uploads `bytes` to the guest's `path` and reads them back.
pub async fn round_trip(client: &Client, id: &SandboxId, path: &str, bytes: &[u8]) -> Outcome {
    let agent = client.agent(id).await.ctx("connect to the guest agent")?;
    agent
        .upload_bytes(path, bytes, &UploadOptions::default())
        .await
        .ctx("upload")?;
    let back = agent.download_bytes(path).await.ctx("download")?;
    ensure!(back == bytes, "the download is not what was uploaded");
    Ok(())
}

/// Waits until the record of `id` is in `wanted`; an ended sandbox's read answers `410 gone`,
/// which `wanted` names as `gone`.
pub async fn until_state(
    client: &Client,
    id: &SandboxId,
    wanted: &[&str],
    bound: Duration,
) -> Result<Option<Sandbox>, String> {
    let deadline = Instant::now() + bound;
    loop {
        let last = match client.get_sandbox(id).await {
            Ok(sandbox) if wanted.contains(&state(&sandbox).as_str()) => return Ok(Some(sandbox)),
            Ok(sandbox) => state(&sandbox),
            Err(error) if code_of(&error) == "gone" && wanted.contains(&"gone") => return Ok(None),
            Err(error) => code_of(&error),
        };
        if Instant::now() > deadline {
            return Err(format!(
                "{id} is not {wanted:?} within {} s: last `{last}`",
                bound.as_secs()
            ));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Waits until `id` is paused and archived (its archive committed), and answers its record.
pub async fn until_archived(
    client: &Client,
    id: &SandboxId,
    bound: Duration,
) -> Result<Sandbox, String> {
    let deadline = Instant::now() + bound;
    loop {
        let last = match client.get_sandbox(id).await {
            Ok(sandbox) if sandbox.archived => return Ok(sandbox),
            Ok(sandbox) => state(&sandbox),
            Err(error) => code_of(&error),
        };
        if Instant::now() > deadline {
            return Err(format!(
                "the archive never commits: {id} is not archived within {} s (last `{last}`)",
                bound.as_secs()
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Waits until `id` runs, and answers its record.
pub async fn until_running(
    client: &Client,
    id: &SandboxId,
    bound: Duration,
) -> Result<Sandbox, String> {
    until_state(client, id, &["running"], bound)
        .await?
        .ok_or_else(|| format!("{id} is gone"))
}
