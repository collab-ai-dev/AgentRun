//! The hook double of real backends: a node-file template whose start holds its readiness a few
//! seconds and whose hooks a guest file drives. It stands in for the simulated guest's in-process
//! workload hooks in v10b, v03 (b) and v03.take-disconnect.
//!
//! - its start touches `/var/tmp/hook.hold`, sleeps [`READY_HOLD_SECS`], then is ready;
//! - `before_checkpoint` appends its point to `/var/tmp/hook.runs`;
//! - `after_restore` appends its reason; it exits 7 while `/var/tmp/hook.fail` exists, else, while
//!   `/var/tmp/hook.hold` exists, removes it and holds [`HOOK_HOLD_SECS`].
//!
//! further.23-hooks-that-abort: a second template whose hooks abort what asked them. Its
//! `before_checkpoint` exits 9 while `/var/tmp/before.refuse` exists and outlives its limit, deaf
//! to `SIGTERM`, while `/var/tmp/before.hang` does; its `after_restore` exits 9 while
//! `/var/tmp/after.refuse` exists. Its `before_checkpoint` counts its runs, and takes
//! [`SLOW_HOOK_SECS`] while `/var/tmp/before.slow` exists, in which the node's process dies.
//!
//! further.26-hooks-over-http: a template whose `before_checkpoint` is a request to a service of
//! the guest, and whose `after_restore` nobody waits for.

use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::ExecRequest;
use agentrun_sdk::models::{PauseRequest, ResumeRequest, SnapshotRequest};
use agentrun_sdk::{Client, SandboxId, SnapshotOutcome};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::sh;
use crate::node::{Node, NodeSetup};
use crate::runner::Outcome;
use crate::steps::{Ctx, code_of, id_of, model, state, until_state};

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

/// The template whose hooks abort, and the same one that pauses its disks alone where an expiry's
/// hook aborts.
const STRICT: &str = "strict";
const STRICT_DISKS: &str = "strictdisks";
/// How long its `before_checkpoint` may run.
const STRICT_LIMIT: Duration = Duration::from_secs(3);

/// How long a slow run of it takes, within its limit.
const SLOW_HOOK_SECS: u64 = 2;

const STRICT_BEFORE: &str = "echo run >> /var/tmp/before.runs; \
     if [ -e /var/tmp/before.hang ]; then trap '' TERM; while :; do sleep 1; done; fi; \
     if [ -e /var/tmp/before.slow ]; then sleep 2; fi; \
     test ! -e /var/tmp/before.refuse || exit 9";
const STRICT_AFTER: &str = "test ! -e /var/tmp/after.refuse || exit 9";

fn strict_lines(name: &str, at_expiry: &str) -> Result<String, String> {
    let kit = crate::real::kit()?;
    Ok(format!(
        r#"
[template.artifacts.{name}]
backend = "{backend}"
remote_rootfs = {{ manifest_path = "{manifest}" }}

[template.artifacts.{name}.start]
argv = ["/bin/sleep", "2147483647"]
env = {{}}
readiness = {{ probe = {{ kind = "exec", argv = ["true"] }}, period_ms = 200, timeout_secs = 120 }}

[template.artifacts.{name}.start.hooks.before_checkpoint]
action = {{ kind = "exec", argv = ["/bin/sh", "-c", {STRICT_BEFORE:?}] }}
mode = "sync"
on_failure = "abort"
timeout_ms = {limit}
on_expiry_abort = "{at_expiry}"

[template.artifacts.{name}.start.hooks.after_restore]
action = {{ kind = "exec", argv = ["/bin/sh", "-c", {STRICT_AFTER:?}] }}
mode = "sync"
on_failure = "abort"
timeout_ms = 10000
"#,
        backend = crate::real::backend().node_file_name(),
        manifest = kit.root_manifest.display(),
        limit = STRICT_LIMIT.as_millis(),
    ))
}

/// A guest whose hooks abort: a pause that its application refuses, or answers too late, leaves it
/// running, and a resume that it refuses leaves it paused.
pub fn hooks_that_abort() -> Outcome {
    crate::real::needs_real("the hooks are commands of a guest")?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = strict_lines(STRICT, "kill")? + &strict_lines(STRICT_DISKS, "filesystem_only")?;
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    node.block_on(async {
        let created = client
            .create_sandbox(&model(
                json!({"source": {"kind": "boot", "template": STRICT}}),
            )?)
            .await
            .ctx("a create of the strict template")?;
        let id = id_of(&created)?;
        // One command from the first pause on: it runs until its sandbox ends.
        let (code, before) = sh(
            &client,
            &id,
            "(while :; do sleep 1; done) > /dev/null 2>&1 & echo $!",
        )
        .await?;
        ensure!(code == 0, "the background command answered {code}");
        let local = || model::<PauseRequest>(json!({"retention": "node_local"}));
        for (flag, least) in [
            ("before.refuse", Duration::ZERO),
            ("before.hang", STRICT_LIMIT),
        ] {
            let (code, _) = sh(&client, &id, &format!("touch /var/tmp/{flag}")).await?;
            ensure!(code == 0, "the flag {flag} answered {code}");
            let began = Instant::now();
            let refused = client.pause_sandbox(&id, &local()?).await;
            let took = began.elapsed();
            let code = match &refused {
                Ok(outcome) => format!("{outcome:?}"),
                Err(error) => code_of(error),
            };
            ensure!(
                code == "invalid_request",
                "{flag}: the pause answered {code}"
            );
            ensure!(took >= least, "{flag}: it answered after {took:?}");
            ensure!(
                took < least + Duration::from_secs(20),
                "{flag}: it took {took:?}"
            );
            let read = client.get_sandbox(&id).await.ctx("get")?;
            ensure!(
                state(&read) == "running",
                "{flag}: it reads `{}`",
                state(&read)
            );
            let alive = format!("kill -0 {} && rm /var/tmp/{flag}", before.trim());
            let (code, _) = sh(&client, &id, &alive).await?;
            ensure!(code == 0, "{flag}: what ran before the pause is gone");
            // A hook that outlived its limit is ended with all that it started.
            let (_, left) = sh(
                &client,
                &id,
                "grep -l 'before[.]hang' /proc/[0-9]*/cmdline 2>/dev/null | wc -l",
            )
            .await?;
            ensure!(
                left.trim() == "0",
                "{flag}: {} of the hook's processes are left",
                left.trim()
            );
        }

        let (code, _) = sh(&client, &id, "touch /var/tmp/after.refuse").await?;
        ensure!(code == 0, "the flag after.refuse answered {code}");
        client
            .pause_sandbox(&id, &local()?)
            .await
            .ctx("a pause that the guest takes")?;
        for again in [false, true] {
            let refused = client
                .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
                .await;
            ensure!(
                refused.is_err(),
                "a resume (again: {again}) answered {refused:?}"
            );
            let read = client.get_sandbox(&id).await.ctx("get")?;
            ensure!(
                state(&read) == "paused",
                "after the resume (again: {again}) it reads `{}`",
                state(&read)
            );
            ensure!(
                !runs(&node, &id.to_string()),
                "a refused resume left its VMM (again: {again})"
            );
        }
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok::<_, String>(())
    })?;
    node.block_on(an_expiry_whose_hook_aborts(&client))?;
    a_node_that_dies_in_a_hook(&mut node, &client)
}

/// An expiry that pauses asks the hook once: where it aborts, the sandbox ends, or its disks alone
/// are paused, as its template says.
async fn an_expiry_whose_hook_aborts(client: &Client) -> Outcome {
    let over: &[&str] = &["ended", "terminal_local", "gone"];
    for (template, wanted) in [(STRICT, over), (STRICT_DISKS, &["paused"])] {
        let request = model(json!({
            "source": {"kind": "boot", "template": template},
            "lifecycle": {"ttl_secs": 12, "on_expiry": "pause", "expiry_pause_kind": "memory"}
        }))?;
        let id = id_of(&client.create_sandbox(&request).await.ctx(template)?)?;
        let (code, _) = sh(client, &id, "touch /var/tmp/before.refuse").await?;
        ensure!(code == 0, "the flag before.refuse answered {code}");
        let read = until_state(client, &id, wanted, SETTLE).await?;
        if template == STRICT_DISKS {
            let paused = read.ok_or("a paused sandbox has a record")?;
            let kind = serde_json::to_value(paused.pause_kind).ctx("the pause's kind")?;
            ensure!(
                kind == json!("filesystem_only"),
                "{template}: the pause's kind is {kind}"
            );
            client.delete_sandbox(&id).await.ctx("delete")?;
        }
    }
    Ok(())
}

/// The node's process dies while the hook of a snapshot runs: the guest runs on, and the next
/// process finishes the snapshot without a second run of the hook.
fn a_node_that_dies_in_a_hook(node: &mut Node, client: &Client) -> Outcome {
    let runs = "wc -l < /var/tmp/before.runs";
    let id = node.block_on(async {
        let request = model(json!({"source": {"kind": "boot", "template": STRICT}}))?;
        let created = client.create_sandbox(&request).await;
        let id = id_of(&created.ctx("a second create")?)?;
        let (code, _) = sh(
            client,
            &id,
            ": > /var/tmp/before.runs; touch /var/tmp/before.slow",
        )
        .await?;
        ensure!(code == 0, "the flag before.slow answered {code}");
        Ok::<_, String>(id)
    })?;
    let snapshot = || model::<SnapshotRequest>(json!({}));
    let asked = {
        let (client, request) = (client.clone(), snapshot()?);
        node.runtime
            .spawn(async move { client.snapshot_sandbox(&id, &request).await.map(|_| ()) })
    };
    std::thread::sleep(Duration::from_secs(SLOW_HOOK_SECS) / 2);
    node.crash();
    asked.abort();
    node.start_control()?;
    node.block_on(async {
        until_state(client, &id, &["running"], SETTLE).await?;
        // The next snapshot waits for what the one before left, and runs its own hook.
        let deadline = Instant::now() + SETTLE;
        while let Err(error) = client.snapshot_sandbox(&id, &snapshot()?).await {
            ensure!(
                Instant::now() < deadline,
                "no snapshot after the restart: {error}"
            );
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let (_, ran) = sh(client, &id, runs).await?;
        ensure!(
            ran.trim() == "2",
            "the hook ran {} times for two snapshots",
            ran.trim()
        );
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok::<_, String>(())
    })
}

/// The template whose hooks are a request, and a command that nobody waits for.
const ASKED: &str = "asked";
/// The port of the guest's service that hears the request.
const ASKED_PORT: u16 = 18_090;
/// How long its `after_restore` takes.
const UNAWAITED_SECS: u64 = 8;

fn asked_lines() -> Result<String, String> {
    let kit = crate::real::kit()?;
    let after = format!("sleep {UNAWAITED_SECS}; echo ran >> /var/tmp/after.runs");
    Ok(format!(
        r#"
[template.artifacts.{ASKED}]
backend = "{backend}"
remote_rootfs = {{ manifest_path = "{manifest}" }}

[template.artifacts.{ASKED}.start]
argv = ["/bin/sleep", "2147483647"]
env = {{}}
readiness = {{ probe = {{ kind = "exec", argv = ["true"] }}, period_ms = 200, timeout_secs = 120 }}

[template.artifacts.{ASKED}.start.hooks.before_checkpoint]
action = {{ kind = "http", port = {ASKED_PORT}, path = "/before" }}
mode = "sync"
on_failure = "abort"
timeout_ms = 3000

[template.artifacts.{ASKED}.start.hooks.after_restore]
action = {{ kind = "exec", argv = ["/bin/sh", "-c", {after:?}] }}
mode = "async"
on_failure = "ignore"
timeout_ms = 30000
"#,
        backend = crate::real::backend().node_file_name(),
        manifest = kit.root_manifest.display(),
    ))
}

/// Waits until the hook of `id` that nobody waits for has run.
async fn unawaited_ran(client: &Client, id: &SandboxId) -> Outcome {
    let deadline = Instant::now() + Duration::from_secs(UNAWAITED_SECS) + SETTLE;
    while sh(client, id, "test -e /var/tmp/after.runs").await?.0 != 0 {
        ensure!(
            Instant::now() < deadline,
            "the asynchronous hook never ended"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(())
}

/// A hook over HTTP stops a pause while nothing hears it, and lets it pass once a service of the
/// guest answers. A resume does not wait for a hook that runs beside it.
pub fn hooks_over_http() -> Outcome {
    crate::real::needs_real("the hooks reach a service and a shell of a guest")?;
    crate::isolation::program()?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = asked_lines()?;
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    node.block_on(async {
        let request = model(json!({"source": {"kind": "boot", "template": ASKED}}))?;
        let created = client.create_sandbox(&request).await;
        let id = id_of(&created.ctx("a create of the template")?)?;
        let local = || model::<PauseRequest>(json!({"retention": "node_local"}));
        let refused = client.pause_sandbox(&id, &local()?).await;
        let code = match &refused {
            Ok(outcome) => format!("{outcome:?}"),
            Err(error) => code_of(error),
        };
        ensure!(
            code == "invalid_request",
            "nothing hears the hook: the pause answered {code}"
        );
        // A guest whose pause was given up runs on, and is told so by its `after_restore`.
        unawaited_ran(&client, &id).await?;
        let (code, _) = sh(&client, &id, "rm /var/tmp/after.runs").await?;
        ensure!(code == 0, "the first run's file is not removed: {code}");

        crate::isolation::install(&client, &id).await?;
        let agent = client.agent(&id).await.ctx("connect to the guest agent")?;
        let listen = format!("127.0.0.1:{ASKED_PORT}");
        let program = crate::isolation::GUEST_PROGRAM;
        let service = agent
            .exec(&ExecRequest::new([program, "answer", "--listen", &listen]))
            .await;
        let _service = service.ctx("start the guest's service")?;
        let listens = format!("grep -qi ':{ASKED_PORT:04X} ' /proc/net/tcp");
        let deadline = Instant::now() + SETTLE;
        while sh(&client, &id, &listens).await?.0 != 0 {
            ensure!(
                Instant::now() < deadline,
                "the guest's service never listened"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let paused = client.pause_sandbox(&id, &local()?).await;
        paused.ctx("a pause whose hook is answered")?;

        let resumed = client
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
            .await;
        resumed.ctx("a resume")?;
        let (code, _) = sh(&client, &id, "test ! -e /var/tmp/after.runs").await?;
        ensure!(
            code == 0,
            "the resume waited for a hook that is asynchronous"
        );
        unawaited_ran(&client, &id).await?;
        let (_, ran) = sh(&client, &id, "wc -l < /var/tmp/after.runs").await?;
        ensure!(ran.trim() == "1", "the hook ran {} times", ran.trim());
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok::<_, String>(())
    })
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
        // The snapshot's answer waits for no hook of the source that runs on.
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
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "the usage shows no failed after_restore hook of the resumed source: {}",
                usage["guest"]
            );
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let (code, runs) = sh(&client, &id, "cat /var/tmp/hook.runs").await?;
        ensure!(code == 0, "the source no longer runs commands: {code}");
        ensure!(
            runs.lines().any(|line| line.trim() == "source_resumed"),
            "the source never ran its after_restore hook: {runs:?}"
        );
        Ok(())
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
