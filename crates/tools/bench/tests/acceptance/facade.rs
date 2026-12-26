//! What the E2B facade of a cell answers where the native side refuses, by bare requests: the statuses and
//! headers that an SDK turns into something else.

use std::time::Duration;

use agentrun_sdk::SandboxId;
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup, E2B_KEY};
use crate::ensure;
use crate::raw::{Answer, call_within};
use crate::runner::{Outcome, Scenario};
use crate::steps::{Ctx, state};

pub fn catalog() -> Vec<Scenario> {
    vec![Scenario::run(
        "r2.e2b.refused-pause",
        "R2",
        "A pause that the guest's own hook refuses raises through the facade, and the sandbox runs on: never the status the SDK reads as paused",
        refused_pause,
    )]
}

/// One call of the facade.
fn facade(cell: &Cell, method: &str, path: &str, body: Option<&Value>) -> Result<Answer, String> {
    let address = cell.replicas[0].address;
    let path = format!("/e2b{path}");
    let key = [("x-api-key", E2B_KEY)];
    call_within(
        address,
        method,
        &path,
        "none",
        &key,
        body,
        Duration::from_secs(90),
    )
}

/// A create from `template` through the facade.
fn create(cell: &Cell, template: &str) -> Result<String, String> {
    let body = json!({"templateID": template, "timeout": 600});
    let made = facade(cell, "POST", "/sandboxes", Some(&body))?;
    ensure!(made.status == 201, "a create of {template}: {made:?}");
    made.body["sandboxID"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("a create names no sandbox: {made:?}"))
}

fn refused_pause() -> Outcome {
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        ..CellSetup::default()
    })?;
    cell.register_hooked_template(
        "guarded",
        &json!({
            "before_checkpoint": {
                "action": {"kind": "exec", "argv": ["/bin/sh", "-c", "exit 1"]},
                "mode": "sync", "on_failure": "abort", "timeout_ms": 10_000
            }
        }),
    )?;
    cell.register_envd_template("base", "0.2.0")?;
    let client = cell.client(0)?;
    let native = |id: &str| -> Result<String, String> {
        let id = SandboxId::parse(id).ctx("the sandbox's ID")?;
        let record = cell.block_on(async { client.get_sandbox(&id).await.ctx("read") })?;
        Ok(state(&record))
    };

    let guarded = create(&cell, "guarded")?;
    let path = format!("/sandboxes/{guarded}");
    let refused = facade(&cell, "POST", &format!("{path}/pause"), None)?;
    ensure!(
        refused.status == 503 && refused.header("should-retry") == Some("false"),
        "a pause that the guest refused: {refused:?}"
    );
    let message = refused.body["message"].as_str().unwrap_or_default();
    ensure!(
        message.contains("still runs") && message.contains("hook"),
        "the refusal does not say what it is: {message}"
    );
    ensure!(
        native(&guarded)? == "running",
        "the refused pause left it running"
    );
    let read = facade(&cell, "GET", &path, None)?;
    ensure!(
        read.status == 200 && read.body["state"] == "running",
        "the read after it: {read:?}"
    );

    // One that nothing refuses, pauses, and a connect brings it back.
    let free = create(&cell, "base")?;
    let path = format!("/sandboxes/{free}");
    let paused = facade(&cell, "POST", &format!("{path}/pause"), None)?;
    ensure!(paused.status == 204, "a pause: {paused:?}");
    ensure!(native(&free)? == "paused", "the pause did not pause it");
    let timeout = json!({"timeout": 600});
    let resumed = facade(&cell, "POST", &format!("{path}/connect"), Some(&timeout))?;
    ensure!(resumed.status == 201, "a connect: {resumed:?}");
    ensure!(native(&free)? == "running", "the connect did not resume it");
    for id in [guarded, free] {
        let killed = facade(&cell, "DELETE", &format!("/sandboxes/{id}"), None)?;
        ensure!(killed.status == 204, "a kill: {killed:?}");
    }
    Ok(())
}
