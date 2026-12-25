//! The hook double of real backends: a node-file template whose start holds its readiness a few
//! seconds and whose hooks a guest file drives. It stands in for the simulated guest's in-process
//! workload hooks in v10b, v03 (b) and v03.take-disconnect.
//!
//! - its start touches `/var/tmp/hook.hold`, sleeps [`READY_HOLD_SECS`], then is ready;
//! - `before_checkpoint` appends its point to `/var/tmp/hook.runs`;
//! - `after_restore` appends its reason; it exits 7 while `/var/tmp/hook.fail` exists, else, while
//!   `/var/tmp/hook.hold` exists, removes it and holds [`HOOK_HOLD_SECS`].

use std::time::{Duration, Instant};

use agentrun_sdk::models::SnapshotRequest;
use agentrun_sdk::{Client, SandboxId, SnapshotOutcome};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::sh;
use crate::node::{Node, NodeSetup};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

/// The hooked template.
pub const HOOKED: &str = "hooked";
/// How long the template's start holds its readiness.
const READY_HOLD_SECS: u64 = 6;
/// How long `after_restore` holds once.
const HOOK_HOLD_SECS: u64 = 10;
const SETTLE: Duration = Duration::from_secs(60);

/// The hooked template's program, its readiness and its hooks.
fn start_script() -> String {
    format!(
        "touch /var/tmp/hook.hold; sleep {READY_HOLD_SECS}; touch /var/tmp/hooked.ready; exec sleep 2147483647"
    )
}

const BEFORE_CHECKPOINT: &str = "echo before_checkpoint >> /var/tmp/hook.runs";

fn after_restore_script() -> String {
    format!(
        "echo ${{AGENTRUN_HOOK_REASON}} >> /var/tmp/hook.runs; \
         if [ -e /var/tmp/hook.fail ]; then exit 7; fi; \
         if [ -e /var/tmp/hook.hold ]; then rm -f /var/tmp/hook.hold; sleep {HOOK_HOLD_SECS}; fi"
    )
}

/// Registers the hooked template for the tenant `acme` with the start and the hooks of
/// [`node_lines`], and answers its whole name: warm stock is of registered templates only.
fn register(cell: &Cell) -> Result<String, String> {
    let hook = |script: &str, timeout_ms: u64| {
        json!({
            "action": {"kind": "exec", "argv": ["/bin/sh", "-c", script]},
            "mode": "sync", "on_failure": "ignore", "timeout_ms": timeout_ms
        })
    };
    let start = json!({
        "argv": ["/bin/sh", "-c", start_script()],
        "env": {},
        "readiness": {
            "probe": {"kind": "exec", "argv": ["test", "-e", "/var/tmp/hooked.ready"]},
            "period_ms": 200, "timeout_secs": 120
        },
        "envd": false,
        "hooks": {
            "before_checkpoint": hook(BEFORE_CHECKPOINT, 10_000),
            "after_restore": hook(&after_restore_script(), 30_000)
        }
    });
    cell.register_root_template(HOOKED, &crate::real::kit()?.root_manifest, Some(start))?;
    let tenant = cell.tenant.ok_or("the cell names no tenant `acme`")?;
    Ok(format!("{}/{HOOKED}", tenant.as_str()))
}

/// The node-file lines of the hooked template: none on the simulated backend, whose guest holds
/// its hooks in process.
pub fn node_lines() -> Result<String, String> {
    if !crate::real::is_real() {
        return Ok(String::new());
    }
    let kit = crate::real::kit()?;
    let (start, after) = (start_script(), after_restore_script());
    Ok(format!(
        r#"
[template.artifacts.{HOOKED}]
backend = "{backend}"
remote_rootfs = {{ manifest_path = "{manifest}" }}

[template.artifacts.{HOOKED}.start]
argv = ["/bin/sh", "-c", {start:?}]
env = {{}}
readiness = {{ probe = {{ kind = "exec", argv = ["test", "-e", "/var/tmp/hooked.ready"] }}, period_ms = 200, timeout_secs = 120 }}

[template.artifacts.{HOOKED}.start.hooks.before_checkpoint]
action = {{ kind = "exec", argv = ["/bin/sh", "-c", {BEFORE_CHECKPOINT:?}] }}
mode = "sync"
on_failure = "ignore"
timeout_ms = 10000

[template.artifacts.{HOOKED}.start.hooks.after_restore]
action = {{ kind = "exec", argv = ["/bin/sh", "-c", {after:?}] }}
mode = "sync"
on_failure = "ignore"
timeout_ms = 30000
"#,
        backend = crate::real::backend().node_file_name(),
        manifest = kit.root_manifest.display(),
    ))
}

/// The node's rows of `tenant` in `states`.
fn rows(node: &Node, tenant: &str, states: &[&str]) -> Result<Vec<Value>, String> {
    let query = json!({"tenant_id": tenant, "cursor": null, "limit": 100, "states": states});
    crate::raw::conforms::<agentrun_internal_api::models::NodeSandboxQueryRequest>(
        &query,
        "roster query",
    )?;
    let answer = node.internal("POST", "/internal/v1/sandboxes/query", Some(&query))?;
    ensure!(
        answer.status == 200,
        "the roster query answered {} {}",
        answer.status,
        answer.body
    );
    Ok(answer.body["sandboxes"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

fn row_id(row: &Value) -> Option<String> {
    row["sandbox_id"].as_str().map(str::to_owned)
}

/// Whether a VMM of sandbox `id` runs on `node`.
fn runs(node: &Node, id: &str) -> bool {
    SandboxId::parse(id)
        .ok()
        .is_some_and(|id| crate::further::vmm_of(node, &id).is_ok())
}

/// The node record's state of `id`, `gone` where the node holds none.
/// How long an admitted create may take to write its row and start its VMM.
const ROW_WRITTEN: Duration = Duration::from_secs(5);

fn record_state(node: &Node, id: &str, tenant: &str) -> String {
    match node.sandbox_record(id, tenant) {
        Ok(Some(record)) => record["state"].as_str().unwrap_or("unnamed").to_owned(),
        Ok(None) => "gone".to_owned(),
        Err(error) => format!("unreadable: {error}"),
    }
}

// ----------------------------------------------------------------------------------------------
// v10b

/// v10b on a real backend: a snapshot whose source's `after_restore` hook fails is sealed, and the
/// source runs on with the failure in its usage.
pub fn v10b() -> Outcome {
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = node_lines()?;
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    node.block_on(async {
        let created = client
            .create_sandbox(&model(
                json!({"source": {"kind": "boot", "template": HOOKED}}),
            )?)
            .await
            .ctx("a create of the hooked template")?;
        let id = id_of(&created)?;
        let (code, _) = sh(&client, &id, "touch /var/tmp/hook.fail").await?;
        ensure!(code == 0, "the fail flag answered {code}");
        let answer = client
            .snapshot_sandbox(&id, &model::<SnapshotRequest>(json!({}))?)
            .await
            .ctx("a snapshot whose after_restore hook fails")?;
        ensure!(
            matches!(answer, SnapshotOutcome::Sealed(_)),
            "the snapshot is not sealed: {answer:?}"
        );
        let read = client.get_sandbox(&id).await.ctx("get")?;
        ensure!(
            state(&read) == "running",
            "the source answers `{}`",
            state(&read)
        );
        let (code, runs) = sh(&client, &id, "cat /var/tmp/hook.runs").await?;
        ensure!(code == 0, "the source no longer runs commands: {code}");
        ensure!(
            runs.lines().any(|line| line.trim() == "source_resumed"),
            "the source never ran its after_restore hook: {runs:?}"
        );
        let deadline = Instant::now() + SETTLE;
        loop {
            let usage = client.get_usage(&id).await.ctx("usage")?;
            let usage = serde_json::to_value(&usage).ctx("usage")?;
            let failed = usage["guest"]["hooks"].as_array().is_some_and(|hooks| {
                hooks.iter().any(|hook| {
                    hook["point"] == json!("after_restore")
                        && hook["reason"] == json!("source_resumed")
                        && hook["outcome"] == json!("failed")
                })
            });
            if failed {
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "the usage shows no failed after_restore hook of the resumed source: {}",
                usage["guest"]
            );
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    })
}

// ----------------------------------------------------------------------------------------------
// v03 (b)

/// A direct create of the hooked template, as an API server builds it.
fn try_create_hooked(
    cell: &Cell,
    operation: agentrun_identity::OperationId,
) -> Result<agentrun_placement_wire::placement::v1::TryCreateRequest, String> {
    let mut request = crate::rest::try_create(cell, 0, operation)?;
    let mut workload: Value = serde_json::from_slice(&request.workload).ctx("the workload")?;
    workload["start"] = json!({"kind": "boot_configured", "template_ref": HOOKED});
    workload["budget_ms"] = json!(60_000);
    crate::raw::conforms::<agentrun_internal_api::models::NodeWorkload>(&workload, "workload")?;
    request.workload = serde_json::to_vec(&workload).ctx("the workload")?;
    request.budget_ms = 60_000;
    Ok(request)
}

/// v03 (b) on a real backend: a cancel while the create stands at `creating` (its readiness
/// held) ends it and kills its VMM.
pub fn v03_at_creating(
    cell: &Cell,
    client: &agentrun_cp_placement::client::NodeClient<
        agentrun_tls::GrpcChannel<tonic::body::Body>,
    >,
    tenant: &str,
) -> Outcome {
    use agentrun_cp_placement::client::{CallOutcome, CancelAnswer};
    use agentrun_placement_wire::placement::v1::create_reply::Outcome as Reply;
    let tenant_id = agentrun_identity::TenantId::parse(tenant).ctx("the tenant")?;
    let node = &cell.nodes[0];
    let before = node.live_vmms();
    let operation = agentrun_identity::OperationId::new_create();
    let answer = cell.block_on(client.try_create(try_create_hooked(cell, operation)?));
    let id = match &answer {
        CallOutcome::Answered(reply) => match &reply.outcome {
            Some(Reply::Creating(accepted)) => accepted.sandbox_id.clone(),
            other => return Err(format!("(b) the hooked create answers {other:?}")),
        },
        other => return Err(format!("(b) the hooked create answers {other:?}")),
    };
    // The node answers `creating` once it admits the create and writes the row as the create
    // runs: the row is waited for, as is the VMM the create starts.
    let mut at = record_state(node, &id, tenant);
    let deadline = Instant::now() + ROW_WRITTEN;
    while at == "gone" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
        at = record_state(node, &id, tenant);
    }
    ensure!(
        at == "creating",
        "(b) the hooked create's record stands at `{at}`"
    );
    crate::node::until(
        "(b) the creating sandbox runs a VMM of its own",
        ROW_WRITTEN,
        || node.live_vmms() == before + 1,
    )?;
    let cancelled = cell
        .block_on(client.cancel_create(operation, tenant_id))
        .ctx("(b) the cancel")?;
    ensure!(
        matches!(cancelled, CancelAnswer::Ended),
        "(b) the cancel answers {cancelled:?}"
    );
    crate::node::until("(b) the cancelled create's VM is killed", SETTLE, || {
        node.live_vmms() == before
    })?;
    let ended = record_state(node, &id, tenant);
    ensure!(
        ["ended", "terminal_local", "gone"].contains(&ended.as_str()),
        "(b) the cancelled create's record stands at `{ended}`"
    );
    Ok(())
}

// ----------------------------------------------------------------------------------------------
// v03.take-disconnect

/// Waits until profile `name` counts frozen stock ready and the node holds a frozen row with no
/// VMM; answers those rows.
fn frozen_stock(
    cell: &Cell,
    client: &Client,
    name: &str,
    tenant: &str,
) -> Result<Vec<String>, String> {
    cell.block_on(async {
        let deadline = Instant::now() + SETTLE;
        loop {
            let profile = client
                .get_warm_profile(name)
                .await
                .ctx("read the profile")?;
            let value = serde_json::to_value(&profile).ctx("profile")?;
            if value["frozen_ready"].as_u64().unwrap_or(0) >= 1 {
                return Ok::<_, String>(());
            }
            ensure!(
                Instant::now() < deadline,
                "the profile holds no ready frozen stock: {value}"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })?;
    let node = &cell.nodes[0];
    let mut frozen = Vec::new();
    crate::node::until("the node holds a frozen row with no VMM", SETTLE, || {
        frozen = rows(node, tenant, &["warm", "paused_local_ready"])
            .unwrap_or_default()
            .iter()
            .filter_map(row_id)
            .filter(|id| !runs(node, id))
            .collect();
        !frozen.is_empty()
    })?;
    Ok(frozen)
}

/// v03.take-disconnect on a real backend. (d) The take stands at its `after_restore` hook, which
/// the stock's start file holds; its caller leaves; the API server must kill the sandbox it took.
/// (e) A take whose answer came: its caller leaving ends nothing.
pub fn v03_take() -> Outcome {
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        admin_flags: [
            "--warm-interval-secs",
            "2",
            "--warm-resolve-spread-secs",
            "1",
        ]
        .map(str::to_owned)
        .to_vec(),
        ..CellSetup::default()
    })?;
    let template = register(&cell)?;
    let tenant = cell.tenant.ok_or("no tenant")?.as_str().to_owned();
    let client = cell.client(0)?;
    cell.block_on(async {
        let profile = model(
            json!({"source": {"kind": "boot", "template": template}, "count": 1, "frozen_count": 1}),
        )?;
        client
            .set_warm_profile("take-pool", &profile)
            .await
            .ctx("set a frozen warm profile")
    })?;
    let take: agentrun_sdk::models::CreateSandboxRequest = model(json!({
        "source": {"kind": "boot", "template": template},
        "delivery": {"warm": "prefer"}
    }))?;
    let node = &cell.nodes[0];

    // (d)
    let stock = frozen_stock(&cell, &client, "take-pool", &tenant)?;
    let leaving = {
        let client = client.clone();
        let take = take.clone();
        cell.runtime
            .spawn(async move { client.create_sandbox(&take).await.map(|_| ()) })
    };
    let mut taken = None;
    crate::node::until("(d) a frozen row's VMM starts for the take", SETTLE, || {
        taken = stock.iter().find(|id| runs(node, id)).cloned();
        taken.is_some()
    })?;
    let taken = taken.ok_or("(d) no stock was taken")?;
    std::thread::sleep(Duration::from_secs(1));
    ensure!(
        !leaving.is_finished(),
        "(d) the take answered before its hook's hold ended"
    );
    leaving.abort();
    crate::node::until(
        "(d) the API server kills the sandbox its gone caller's take took",
        Duration::from_secs(HOOK_HOLD_SECS) + SETTLE,
        || {
            let at = record_state(node, &taken, &tenant);
            ["ended", "terminal_local", "gone"].contains(&at.as_str()) && !runs(node, &taken)
        },
    )
    .map_err(|e| {
        format!(
            "{e}; the taken sandbox's record stands at `{}`, its VMM runs: {}",
            record_state(node, &taken, &tenant),
            runs(node, &taken)
        )
    })?;

    // (e)
    let mut kept = None;
    for _ in 0..5 {
        frozen_stock(&cell, &client, "take-pool", &tenant)?;
        let answered = cell
            .block_on(client.create_sandbox(&take))
            .ctx("(e) a take")?;
        let served = serde_json::to_value(answered.served_from).ctx("served_from")?;
        let id = id_of(&answered)?;
        if served == json!("warm") {
            kept = Some(id);
            break;
        }
        cell.block_on(client.delete_sandbox(&id))
            .ctx("(e) end a create")?;
        std::thread::sleep(Duration::from_secs(1));
    }
    let id = kept.ok_or("(e) no create was served from warm stock")?;
    drop(client);
    std::thread::sleep(Duration::from_secs(3));
    let owner = cell.client(0)?;
    cell.block_on(async {
        let read = owner.get_sandbox(&id).await.ctx("(e) get")?;
        ensure!(
            state(&read) == "running",
            "(e) the taken sandbox answers `{}`",
            state(&read)
        );
        Ok(())
    })
}
