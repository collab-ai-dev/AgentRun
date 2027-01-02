//! R1: the standalone node. Each scenario starts a node of its own (the daemon's control and
//! network processes over the simulated backend) and drives it through the SDK.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use agentrun_sdk::data_plane::{Session, SessionEvent, SessionRequest};
use agentrun_sdk::models::{
    ForkRequest, PauseRequest, ResizeRequest, ResumeRequest, RollbackRequest, SnapshotRequest,
};
use agentrun_sdk::{Client, ForkOutcome, PauseOutcome, SnapshotOutcome};
use agentrun_vmm_ir::DriveRole;
use agentrun_vmm_simulated::Edge;
use serde_json::json;

use crate::ensure;
use crate::node::Node;
use crate::runner::{Outcome, Scenario};
use crate::steps::{
    Ctx, code_of, create_running, exec, id_of, model, resizable_request, round_trip, state,
    until_running, until_state,
};

const SETTLE: Duration = Duration::from_secs(30);

/// The R1 scenarios.
pub fn catalog() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "r1.lifecycle.boot",
            "R1",
            "A create by boot answers a running record; get and list name it",
            lifecycle_boot,
        ),
        Scenario::run(
            "r1.lifecycle.exec",
            "R1",
            "Exec through owner ingress: output, exit code and standard input",
            lifecycle_exec,
        ),
        Scenario::run(
            "r1.lifecycle.file-transfer",
            "R1",
            "Upload, stat and download of a guest file",
            lifecycle_files,
        ),
        Scenario::run(
            "r1.lifecycle.pty",
            "R1",
            "A PTY session: its size, input, output and resize",
            lifecycle_pty,
        ),
        Scenario::run(
            "r1.lifecycle.pause-resume-memory",
            "R1",
            "A memory pause and a local resume under a new execution",
            lifecycle_pause_memory,
        ),
        Scenario::run(
            "r1.lifecycle.pause-resume-filesystem",
            "R1",
            "A filesystem-only pause and its resume",
            lifecycle_pause_filesystem,
        ),
        Scenario::run(
            "r1.lifecycle.snapshot",
            "R1",
            "A snapshot seals and the sandbox runs on",
            lifecycle_snapshot,
        ),
        Scenario::run(
            "r1.lifecycle.fork-8",
            "R1",
            "A fork of 8: eight running children, each a guest of its own",
            lifecycle_fork,
        ),
        Scenario::run(
            "r1.lifecycle.capture-again",
            "R1",
            "Later captures of one guest: two snapshots, a pause and resume, a snapshot and a fork after the resume, a rollback to the first",
            lifecycle_capture_again,
        ),
        Scenario::run(
            "r1.lifecycle.many-snapshots",
            "R1",
            "Past the chain's depth: 35 snapshots of one running guest, each cutting its disk",
            lifecycle_many_snapshots,
        ),
        Scenario::run(
            "r1.lifecycle.rollback",
            "R1",
            "A rollback to a snapshot runs a new execution",
            lifecycle_rollback,
        ),
        Scenario::run(
            "r1.lifecycle.resize",
            "R1",
            "A resize to 2 vCPUs within the boot's maximum",
            lifecycle_resize,
        ),
        Scenario::run(
            "r1.lifecycle.kill",
            "R1",
            "A kill ends the record and the VMM",
            lifecycle_kill,
        ),
        Scenario::run(
            "r1.guest.damon-reclaim",
            "R1",
            "A cold-booted guest's kernel runs DAMON reclaim with its class's age; a growing one, its agent's context, which its pacer stops and starts",
            guest_damon_reclaim,
        )
        .within(Duration::from_secs(360)),
        Scenario::run(
            "r1.startup.shed",
            "R1",
            "A startup build whose plan names reclaim steps sheds the guest's free pages: its checkpoint holds less memory than one built without",
            startup_shed,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            "r1.restart.cr2-create-at-driver-entry",
            "R1",
            "KP CR2: crash after the `creating` commit; the row ends, no VMM runs",
            restart_cr2,
        ),
        Scenario::run(
            "r1.restart.cr3-create-after-driver",
            "R1",
            "KP CR3: crash after the driver's create; the row ends and the VM is killed",
            restart_cr3,
        ),
        Scenario::run(
            "r1.restart.cr4-after-running",
            "R1",
            "KP CR4: crash after the `running` commit; the guest is adopted and serves",
            restart_cr4,
        ),
        Scenario::run(
            "r1.restart.p1-pause-at-hook",
            "R1",
            "KP P1: crash while the pause's hook runs; recovery pauses again",
            restart_p1,
        ),
        Scenario::run(
            "r1.restart.p2-pause-at-checkpoint-entry",
            "R1",
            "KP P2: crash at the checkpoint's entry; the pause is captured again",
            restart_p2,
        ),
        Scenario::run(
            "r1.restart.p3-pause-at-checkpoint-return",
            "R1",
            "KP P3: crash at the checkpoint's return; the seal is finished",
            restart_p3,
        ),
        Scenario::run(
            "r1.restart.p5-after-pause",
            "R1",
            "KP P5: crash after the pause; paused, and a replay answers the record",
            restart_p5,
        ),
        Scenario::run(
            "r1.restart.s1-snapshot-at-entry",
            "R1",
            "KP S1: crash at the snapshot's entry; the guest runs on",
            restart_s1,
        ),
        Scenario::run(
            "r1.restart.s2-snapshot-at-return",
            "R1",
            "KP S2: crash at the snapshot's return; recovery settles the capture",
            restart_s2,
        ),
        Scenario::run(
            "r1.measure.levels",
            "R1",
            "The node's latency levels as populations: template, snapshot, exec, warm, burst and density",
            crate::levels::measure_levels,
        )
        .within(Duration::from_secs(3600)),
        Scenario::run(
            "r1.measure.pause",
            "R1",
            "The levels bench times a guest's pause, its resume after a wait and the first command after it, each apart",
            crate::levels::measure_pause,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            "r1.measure.disk-versions",
            "R1",
            "What disk versions cost a real guest: how long a take holds it still, a start from a version, an upload",
            crate::versioncost::measure_disk_versions,
        )
        .within(Duration::from_secs(3600)),
        Scenario::run(
            "r1.churn",
            "R1",
            "A node holds a population that turns over: nothing it counts grows, and it ends as it began",
            crate::churn::one_node,
        )
        .within(Duration::from_secs(300))
        .apart(),
        Scenario::run(
            "r1.restart.unreached-kill-point",
            "R1",
            "A kill point taken out or dropped unreached leaves no trap: a snapshot passes both points and the guest serves",
            restart_unreached_kill_point,
        ),
        Scenario::run(
            "r1.restart.k1-kill",
            "R1",
            "KP K1: crash after the `killing` commit; the kill is finished",
            restart_k1,
        ),
        Scenario::run(
            "r1.restart.rs2-resume-at-restore",
            "R1",
            "KP RS2: crash after the `resuming` commit; the resume settles",
            restart_rs2,
        ),
        Scenario::run(
            "r1.restart.ad1-killed-at-adoption",
            "R1",
            "KP AD1: a restart dies at its adoption of a running guest's VMM; the next adopts it",
            restart_ad1,
        ),
        Scenario::run(
            "r1.restart.adoption",
            "R1",
            "A restart adopts every running guest; each still execs",
            restart_adoption,
        ),
        Scenario::run(
            "r1.restart.network-process",
            "R1",
            "A restart of the network process: guests run on and the data plane serves again",
            restart_network_process,
        ),
        Scenario::run(
            "r1.restart.remote-process",
            "R1",
            "A restart of the remote process: guests run on and the node serves",
            restart_remote_process,
        ),
        Scenario::run(
            "r1.warm-stock.take-burst",
            "R1",
            "Takes of running stock under a burst are served from stock",
            warm_take_burst,
        ),
        Scenario::run(
            "r1.warm-stock.stock-held",
            "R1",
            "A take while a probe holds every idle stock answers `stock_held`",
            warm_stock_held,
        ),
        Scenario::run(
            "r1.burst.1000",
            "R1",
            "1,000 creates of startup checkpoints on one node of the release's host class",
            crate::burst::burst_1000,
        )
        // 20 settled startup builds one after another (a few minutes each), a probe of each
        // template, then six bursts (two arms, each cold, first reads and whole), each with its
        // idle window, marks, deletes and residue.
        .within(Duration::from_secs(4 * 3600)),
        Scenario::run(
            "r1.measure.timings",
            "R1",
            "Rough timings of a boot, an exec, a pause, a resume, a snapshot and a fork of 4, printed",
            measure_timings,
        ),
        Scenario::run(
            "r1.burst.simulated-50",
            "R1",
            "50 creates at once: each usable, its own guest, none left after the deletes",
            burst_simulated,
        )
        .within(Duration::from_secs(300)),
        Scenario::run(
            "r1.harness.self-check",
            "R1",
            "The harness's own readings: a stocked or building VMM is not counted as hosting a VM, and a scenario whose slot was taken back starts no process past a start under way",
            harness_self_check,
        ),
    ]
}

/// The harness's own check of what the scenarios over a real backend lean on: the take-back of a
/// slot from a scenario that never answered.
fn harness_self_check() -> Outcome {
    crate::slot::self_check()
}

fn node() -> Result<Node, String> {
    Node::standalone("node-a")
}

fn lifecycle_boot() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let created = create_running(&client).await?;
        let id = id_of(&created)?;
        let read = client.get_sandbox(&id).await.ctx("get")?;
        ensure!(state(&read) == "running", "get answers `{}`", state(&read));
        ensure!(
            read.execution_id.is_some(),
            "a running record names its execution"
        );
        let listed = client
            .list_sandboxes(&agentrun_sdk::SandboxQuery::default())
            .await
            .ctx("list")?;
        ensure!(
            listed
                .sandboxes
                .iter()
                .any(|s| s.sandbox_id == created.sandbox_id),
            "the list names the sandbox"
        );
        let other = node.client_with(crate::node::OTHER_TOKEN)?;
        match other.get_sandbox(&id).await {
            Err(error) if code_of(&error) == "not_found" => {}
            other => return Err(format!("another tenant reads the sandbox: {other:?}")),
        }
        Ok(())
    })
}

fn lifecycle_exec() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let (code, out) = exec(&client, &id, &["/bin/echo", "hello"]).await?;
        ensure!(
            code == 0 && out == "hello\n",
            "echo answered {code} {out:?}"
        );
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "exit 7"]).await?;
        ensure!(code == 7, "an exit of 7 answered {code}");
        let agent = client.agent(&id).await.ctx("connect")?;
        let mut execution = agent
            .exec(&agentrun_sdk::data_plane::ExecRequest::new(["/bin/cat"]))
            .await
            .ctx("exec cat")?;
        execution.write_stdin(b"piped").await.ctx("stdin")?;
        execution.close_stdin().await.ctx("close stdin")?;
        let output = execution.wait().await.ctx("wait")?;
        ensure!(output.stdout == b"piped", "cat echoed {:?}", output.stdout);
        Ok(())
    })
}

fn lifecycle_files() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        if crate::real::is_real() {
            // The test root has no home directory of its user.
            exec(&client, &id, &["/bin/mkdir", "-p", "/home/user"]).await?;
        }
        let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        round_trip(&client, &id, "/home/user/data.bin", &bytes).await?;
        let agent = client.agent(&id).await.ctx("connect")?;
        let stat = agent.stat("/home/user/data.bin", false).await.ctx("stat")?;
        ensure!(
            stat.size == bytes.len() as u64,
            "stat answers {} bytes",
            stat.size
        );
        Ok(())
    })
}

fn lifecycle_pty() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let agent = client.agent(&id).await.ctx("connect")?;
        let mut session = agent
            .open_session(&SessionRequest::pty(
                [
                    "/bin/sh",
                    "-c",
                    "stty size; read line; stty size; echo got:$line",
                ],
                24,
                80,
            ))
            .await
            .ctx("open a PTY session")?;
        let mut seen = String::new();
        let mut answered = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Ok(Some(event))) = tokio::time::timeout_at(deadline, session.next()).await {
            match event {
                SessionEvent::Output { data, .. } => {
                    seen.push_str(&String::from_utf8_lossy(&data));
                    if !answered && seen.contains("24 80") {
                        answered = true;
                        session.resize(40, 100).await.ctx("resize")?;
                        session.write(b"hi\n").await.ctx("input")?;
                    }
                }
                SessionEvent::Exit(_) => break,
                SessionEvent::Lost { from, to, .. } => {
                    return Err(format!("the output from {from} to {to} is gone"));
                }
                SessionEvent::InputRefused { reason } => {
                    return Err(format!("input refused: {reason}"));
                }
            }
        }
        ensure!(
            seen.contains("24 80"),
            "the terminal is not 24 by 80: {seen:?}"
        );
        ensure!(
            seen.contains("40 100"),
            "the terminal did not become 40 by 100: {seen:?}"
        );
        ensure!(
            seen.contains("got:hi"),
            "the input did not reach the program: {seen:?}"
        );
        Ok(())
    })
}

/// Pauses a sandbox of a standalone node; answers its state.
pub async fn pause(
    client: &Client,
    id: &agentrun_sdk::SandboxId,
    body: serde_json::Value,
) -> Result<String, String> {
    let request: PauseRequest = model(body)?;
    match client.pause_sandbox(id, &request).await.ctx("pause")? {
        PauseOutcome::Paused(sandbox) => Ok(state(&sandbox)),
        PauseOutcome::Archiving(_) => Err("a local pause answered an archive".to_owned()),
    }
}

fn lifecycle_pause_memory() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let created = create_running(&client).await?;
        let id = id_of(&created)?;
        let paused = pause(&client, &id, json!({})).await?;
        ensure!(paused == "paused", "the pause answers `{paused}`");
        // The pause answers once its VMM has the signal that ends it.
        crate::node::until("the pause's VMM is gone", SETTLE, || node.live_vmms() == 0)?;
        let resumed = client
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
            .await
            .ctx("resume")?;
        ensure!(
            state(&resumed) == "running",
            "the resume answers `{}`",
            state(&resumed)
        );
        ensure!(
            resumed.execution_id != created.execution_id,
            "a resume runs a new execution"
        );
        let (code, out) = exec(&client, &id, &["/bin/echo", "back"]).await?;
        ensure!(
            code == 0 && out == "back\n",
            "the resumed guest answered {code} {out:?}"
        );
        Ok(())
    })
}

fn lifecycle_pause_filesystem() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let paused = pause(&client, &id, json!({"kind": "filesystem_only"})).await?;
        ensure!(
            paused == "paused",
            "the filesystem pause answers `{paused}`"
        );
        let read = client.get_sandbox(&id).await.ctx("get")?;
        let kind = serde_json::to_value(read.pause_kind).ctx("pause kind")?;
        ensure!(
            kind == json!("filesystem_only"),
            "the record's pause kind is {kind}"
        );
        let resumed = client
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
            .await
            .ctx("resume")?;
        ensure!(
            state(&resumed) == "running",
            "the resume answers `{}`",
            state(&resumed)
        );
        Ok(())
    })
}

async fn snapshot(client: &Client, id: &agentrun_sdk::SandboxId) -> Result<String, String> {
    match client
        .snapshot_sandbox(id, &model::<SnapshotRequest>(json!({}))?)
        .await
        .ctx("snapshot")?
    {
        SnapshotOutcome::Sealed(snapshot) => Ok(snapshot.artifact_id),
        SnapshotOutcome::Accepted(_) => {
            Err("a standalone snapshot answered an operation".to_owned())
        }
    }
}

fn lifecycle_snapshot() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let artifact = snapshot(&client, &id).await?;
        ensure!(
            !artifact.is_empty(),
            "the sealed snapshot names no artifact"
        );
        let read = client.get_sandbox(&id).await.ctx("get")?;
        ensure!(
            state(&read) == "running",
            "the source answers `{}` after its snapshot",
            state(&read)
        );
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(
            code == 0,
            "the source's exec after its snapshot answered {code}"
        );
        Ok(())
    })
}

fn lifecycle_fork() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let outcome = client
            .fork_sandbox(&id, &model::<ForkRequest>(json!({"count": 8}))?)
            .await
            .ctx("fork of 8")?;
        let ForkOutcome::Forked(result) = outcome else {
            return Err("a standalone fork answered an operation".to_owned());
        };
        ensure!(
            result.sandboxes.len() == 8,
            "{} children",
            result.sandboxes.len()
        );
        let ids: BTreeSet<&str> = result
            .sandboxes
            .iter()
            .map(|s| s.sandbox_id.as_str())
            .collect();
        ensure!(ids.len() == 8, "the children's IDs repeat");
        for child in &result.sandboxes {
            ensure!(
                state(child) == "running",
                "a child answers `{}`",
                state(child)
            );
        }
        ensure!(
            node.live_vmms() == 9,
            "{} VMMs run for a source and 8 children",
            node.live_vmms()
        );
        let child = id_of(&result.sandboxes[0])?;
        let (code, _) = exec(&client, &child, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "a child's exec answered {code}");
        Ok(())
    })
}

/// Writes `text` into the guest's `/tmp/mark` (a real guest's: the simulated guest keeps no
/// files).
async fn mark(client: &Client, id: &agentrun_sdk::SandboxId, text: &str) -> Outcome {
    if !crate::real::is_real() {
        return Ok(());
    }
    let script = format!("echo {text} > /tmp/mark");
    let (code, _) = exec(client, id, &["/bin/sh", "-c", &script]).await?;
    ensure!(code == 0, "the mark {text} answered {code}");
    Ok(())
}

/// Whether the guest's `/tmp/mark` reads `text`.
async fn marked(client: &Client, id: &agentrun_sdk::SandboxId, text: &str, when: &str) -> Outcome {
    if !crate::real::is_real() {
        return Ok(());
    }
    let (code, out) = exec(client, id, &["/bin/cat", "/tmp/mark"]).await?;
    ensure!(
        code == 0 && out.trim() == text,
        "{when}: the mark reads {out:?} ({code}), not {text}"
    );
    Ok(())
}

fn lifecycle_capture_again() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        mark(&client, &id, "one").await?;
        let first = snapshot(&client, &id).await?;
        mark(&client, &id, "two").await?;
        snapshot(&client, &id)
            .await
            .map_err(|e| format!("the second snapshot: {e}"))?;
        marked(&client, &id, "two", "after the second snapshot").await?;
        let paused = pause(&client, &id, json!({})).await?;
        ensure!(
            paused == "paused",
            "the pause after two snapshots answers `{paused}`"
        );
        client
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
            .await
            .ctx("resume")?;
        marked(&client, &id, "two", "after the resume").await?;
        mark(&client, &id, "three").await?;
        snapshot(&client, &id)
            .await
            .map_err(|e| format!("the snapshot after the resume: {e}"))?;
        let paused = pause(&client, &id, json!({})).await?;
        ensure!(paused == "paused", "the second pause answers `{paused}`");
        client
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
            .await
            .ctx("the second resume")?;
        marked(&client, &id, "three", "after the second resume").await?;
        let outcome = client
            .fork_sandbox(&id, &model::<ForkRequest>(json!({"count": 2}))?)
            .await
            .ctx("a fork of the resumed guest")?;
        let ForkOutcome::Forked(result) = outcome else {
            return Err("a standalone fork answered an operation".to_owned());
        };
        for child in &result.sandboxes {
            marked(&client, &id_of(child)?, "three", "in a child").await?;
        }
        marked(&client, &id, "three", "in the fork's source").await?;
        client
            .rollback_sandbox(
                &id,
                &model::<RollbackRequest>(json!({"snapshot_id": first}))?,
            )
            .await
            .ctx("rollback to the first snapshot")?;
        marked(&client, &id, "one", "after the rollback").await?;
        Ok(())
    })
}

/// How many snapshots of one running guest the depth scenario takes: past the 31 sealed deltas
/// that one chain holds, so that a cut which does not fold would be refused.
const MANY_SNAPSHOTS: usize = 35;

fn lifecycle_many_snapshots() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        for n in 0..MANY_SNAPSHOTS {
            mark(&client, &id, &format!("s{n}")).await?;
            snapshot(&client, &id)
                .await
                .map_err(|e| format!("snapshot {n}: {e}"))?;
            marked(
                &client,
                &id,
                &format!("s{n}"),
                &format!("after snapshot {n}"),
            )
            .await?;
        }
        let read = client.get_sandbox(&id).await.ctx("get")?;
        ensure!(
            state(&read) == "running",
            "the source answers `{}` after {MANY_SNAPSHOTS} snapshots",
            state(&read)
        );
        let (code, out) = exec(&client, &id, &["/bin/echo", "on"]).await?;
        ensure!(
            code == 0 && (out == "on\n" || !crate::real::is_real()),
            "the guest answered {code} {out:?} after {MANY_SNAPSHOTS} snapshots"
        );
        Ok(())
    })
}

fn lifecycle_rollback() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let created = create_running(&client).await?;
        let id = id_of(&created)?;
        let artifact = snapshot(&client, &id).await?;
        let rolled = client
            .rollback_sandbox(
                &id,
                &model::<RollbackRequest>(json!({"snapshot_id": artifact}))?,
            )
            .await
            .ctx("rollback")?;
        ensure!(
            state(&rolled) == "running",
            "the rollback answers `{}`",
            state(&rolled)
        );
        ensure!(
            rolled.execution_id != created.execution_id,
            "a rollback runs a new execution"
        );
        Ok(())
    })
}

fn lifecycle_resize() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let created = client
            .create_sandbox(&resizable_request()?)
            .await
            .ctx("create resizable")?;
        let id = id_of(&created)?;
        ensure!(created.vcpus == 1, "the boot runs {} vCPUs", created.vcpus);
        let resized = client
            .resize_sandbox(&id, &model::<ResizeRequest>(json!({"vcpus": 2}))?)
            .await
            .ctx("resize to 2 vCPUs")?;
        ensure!(
            resized.vcpus == 2,
            "the resize answers {} vCPUs",
            resized.vcpus
        );
        match client
            .resize_sandbox(&id, &model::<ResizeRequest>(json!({"vcpus": 8}))?)
            .await
        {
            Err(_) => {}
            Ok(sandbox) => {
                return Err(format!(
                    "a resize past the maximum answered {} vCPUs",
                    sandbox.vcpus
                ));
            }
        }
        Ok(())
    })
}

fn lifecycle_kill() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        // The final record: a sandbox's last state is `killing`.
        let ended = client.delete_sandbox(&id).await.ctx("kill")?;
        ensure!(
            state(&ended) == "killing",
            "the kill answers `{}`",
            state(&ended)
        );
        crate::node::until("the VMM ends", Duration::from_secs(10), || {
            node.live_vmms() == 0
        })?;
        let again = client.delete_sandbox(&id).await.ctx("a second kill")?;
        ensure!(
            state(&again) == "killing",
            "a second kill answers `{}`",
            state(&again)
        );
        match client.get_sandbox(&id).await {
            Err(error) if code_of(&error) == "gone" => Ok(()),
            other => Err(format!(
                "a read of the ended sandbox answers {other:?}, not 410 gone"
            )),
        }
    })
}

/// The output of `command` run by the guest's shell, trimmed, or why it did not run.
async fn guest_read(
    client: &Client,
    id: &agentrun_sdk::SandboxId,
    command: &str,
) -> Result<String, String> {
    let (code, out) = exec(client, id, &["/bin/sh", "-c", command]).await?;
    ensure!(code == 0, "`{command}` exits {code}: {out}");
    Ok(out.trim().to_owned())
}

/// Waits until `command` run by the guest's shell answers `wanted`, until `deadline`.
async fn until_guest(
    client: &Client,
    id: &agentrun_sdk::SandboxId,
    command: &str,
    wanted: &str,
    deadline: std::time::Instant,
    what: &str,
) -> Outcome {
    loop {
        let found = guest_read(client, id, command).await?;
        if found == wanted {
            return Ok(());
        }
        ensure!(
            std::time::Instant::now() < deadline,
            "{what}: `{command}` still answers {found:?}, not {wanted:?}"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// The reclaim age, in milliseconds, of a sandbox's class on a node of the default classes.
fn class_age_ms(sandbox: &agentrun_sdk::models::Sandbox) -> Result<u64, String> {
    match serde_json::to_value(sandbox.class).ctx("the record's class")? {
        serde_json::Value::String(class) if class == "latency_sensitive" => Ok(30_000),
        serde_json::Value::String(class) if class == "best_effort" => Ok(5_000),
        other => Err(format!("the record names the class {other}")),
    }
}

/// The MiB a startup build's guest writes to its disk before its capture, so that its page
/// cache holds them.
const SHED_FILL_MIB: u64 = 64;

/// Builds the startup checkpoint of the template twice, on two nodes that differ only in the
/// startup reclaim steps they name, after the guest wrote [`SHED_FILL_MIB`] of random bytes to
/// its disk. The build that names steps drops the guest's page cache and sheds its free pages,
/// so its checkpoint's memory holds at least half that much less data: the pages it gave back
/// read as zero. Each memory file allocates no more than its data and 1 MiB: a page that reads as
/// zero is a hole, not a block of zeros.
fn startup_shed() -> Outcome {
    crate::real::needs_real("a shed runs a real guest's balloon")?;
    let fill = format!("dd if=/dev/urandom of=/var/tmp/fill bs=1M count={SHED_FILL_MIB} && sync");
    let mut held = Vec::new();
    for (name, steps) in [
        ("node-a", "[]"),
        ("node-b", r#"["drop_caches", "compact_memory"]"#),
    ] {
        let mut setup = crate::node::NodeSetup::standalone(name);
        setup.extra = format!(
            "\n[template.startup_settle]\ncommands = [[\"/bin/sh\", \"-c\", {fill:?}]]\n\n[template.startup_reclaim]\nsteps = {steps}\n"
        );
        let mut node = Node::new(setup)?;
        node.start()?;
        let built = crate::raw::call_within(
            node.api,
            "POST",
            &format!("/v1/templates/{}/startup", crate::node::TEMPLATE),
            crate::node::ADMIN_TOKEN,
            &[],
            Some(&json!({"vcpus": 1, "mem_mib": 512})),
            Duration::from_secs(180),
        )?;
        ensure!(
            built.status == 200,
            "the startup build on {name} answered {} {}",
            built.status,
            built.body
        );
        let mut found = Vec::new();
        checkpoint_memory(&node.root, &mut found);
        let [memory] = found.as_slice() else {
            return Err(format!(
                "the startup build on {name} left {} memory files: {found:?}",
                found.len()
            ));
        };
        let pages = data_pages(memory)?;
        let allocated = std::os::unix::fs::MetadataExt::blocks(
            &std::fs::metadata(memory).map_err(|e| format!("{}: {e}", memory.display()))?,
        ) * 512;
        eprintln!(
            "a startup build with steps {steps} holds {pages} pages of data ({} MiB) in {} MiB \
             allocated",
            (pages * 4096) >> 20,
            allocated >> 20
        );
        ensure!(
            allocated <= pages * 4096 + (1 << 20),
            "the startup build on {name} holds {pages} pages of data in {allocated} bytes \
             allocated: its zero pages take blocks"
        );
        held.push(pages);
    }
    let [kept, shed] = held[..] else {
        return Err("two builds".to_owned());
    };
    let wanted = (SHED_FILL_MIB << 20) / 4096 / 2;
    ensure!(
        shed + wanted <= kept,
        "the build that names steps holds {shed} pages of data, the one that names none {kept}: \
         not {wanted} fewer"
    );
    Ok(())
}

/// Every checkpoint memory file under `dir`: a memory file of either real backend in a
/// `snapshots` directory.
fn checkpoint_memory(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => checkpoint_memory(&path, found),
            Ok(kind)
                if kind.is_file()
                    && path.to_string_lossy().contains("/snapshots/")
                    && is_memory_file(&entry.file_name().to_string_lossy()) =>
            {
                found.push(path);
            }
            _ => {}
        }
    }
}

/// Whether a checkpoint's file is its memory, on either real backend.
fn is_memory_file(name: &str) -> bool {
    name.starts_with("memory.") || name == "memory-ranges"
}

/// The 4 KiB pages of `file` that hold any byte other than zero.
fn data_pages(file: &std::path::Path) -> Result<u64, String> {
    use std::io::Read as _;
    let mut reader = std::fs::File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut page = vec![0u8; 4096];
    let mut pages = 0;
    loop {
        let mut filled = 0;
        while filled < page.len() {
            match reader.read(&mut page[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(e) => return Err(format!("{}: {e}", file.display())),
            }
        }
        if filled == 0 {
            return Ok(pages);
        }
        if page[..filled].iter().any(|byte| *byte != 0) {
            pages += 1;
        }
    }
}

fn guest_damon_reclaim() -> Outcome {
    crate::real::needs_real("a simulated guest runs no kernel")?;
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        // A guest of fixed memory: its kernel's reclaim module runs, at its class's age.
        let fixed = create_running(&client).await?;
        let id = id_of(&fixed)?;
        let line = guest_read(&client, &id, "cat /proc/cmdline").await?;
        for word in ["nowatchdog", "selinux=0", "debugfs=off", "mitigations=off"] {
            ensure!(
                line.split_whitespace().any(|taken| taken == word),
                "the guest's command line has no `{word}`: {line}"
            );
        }
        let module = "/sys/module/damon_reclaim/parameters";
        let enabled = guest_read(&client, &id, &format!("cat {module}/enabled")).await?;
        ensure!(enabled == "Y", "the reclaim module is {enabled:?}, not on");
        let age_us = guest_read(&client, &id, &format!("cat {module}/min_age")).await?;
        let wanted = class_age_ms(&fixed)? * 1_000;
        ensure!(
            age_us == wanted.to_string(),
            "the reclaim module's age is {age_us} µs, not the class's {wanted}"
        );
        let skip_anon = guest_read(&client, &id, &format!("cat {module}/skip_anon")).await?;
        ensure!(
            skip_anon == "Y",
            "the reclaim module pages out anonymous pages"
        );
        let order = guest_read(
            &client,
            &id,
            "cat /sys/module/page_reporting/parameters/page_reporting_order",
        )
        .await?;
        // The finest block that the guest's size and this host's map count allow.
        let count = std::fs::read_to_string("/proc/sys/vm/max_map_count").ctx("the map count")?;
        let count = count.trim().parse().ctx("the map count")?;
        let mib = fixed.mem_mib;
        let wanted = agentrun_vmm_driver::PageReporting::BySize(Some(count)).order(mib << 20);
        ensure!(
            order == wanted.to_string(),
            "free page reporting of a guest of {mib} MiB is at order {order}, not {wanted}"
        );
        client
            .delete_sandbox(&id)
            .await
            .ctx("kill the fixed guest")?;

        // A guest whose memory grows: the module stays off and the agent runs its own context
        // over the guest's memory, at the class's age (a best-effort one, whose short age lets
        // the pacer stop the context within a few looks).
        let growing = client
            .create_sandbox(&model(json!({
                "source": {
                    "kind": "boot",
                    "template": crate::node::TEMPLATE,
                    "vcpus": 1,
                    "mem_mib": 1024,
                    "mem_resize": {"mode": "grow", "max_mib": 1280}
                },
                "class": "best_effort"
            }))?)
            .await
            .ctx("create a growing guest")?;
        let id = id_of(&growing)?;
        ensure!(
            state(&growing) == "running",
            "the growing guest answers `{}`",
            state(&growing)
        );
        let age_ms = class_age_ms(&growing)?;
        let line = guest_read(&client, &id, "cat /proc/cmdline").await?;
        let named = format!("agentrun_reclaim_min_age_ms={age_ms}");
        ensure!(
            line.split_whitespace().any(|word| word == named),
            "the growing guest's line has no `{named}`: {line}"
        );
        let enabled = guest_read(&client, &id, &format!("cat {module}/enabled")).await?;
        ensure!(
            enabled == "N",
            "the reclaim module of a growing guest is {enabled:?}"
        );
        let admin = "/sys/kernel/mm/damon/admin/kdamonds/0";
        let state_of = format!("cat {admin}/state 2>&1 || true");
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            let state = guest_read(&client, &id, &state_of).await?;
            if state == "on" {
                break;
            }
            if std::time::Instant::now() >= deadline {
                let sysfs = guest_read(
                    &client,
                    &id,
                    "ls /sys/kernel/mm/damon/admin/kdamonds 2>&1; \
                     cat /sys/kernel/mm/damon/admin/kdamonds/nr_kdamonds 2>&1; true",
                )
                .await?;
                return Err(format!(
                    "the agent's DAMON context is {state:?}, not on; DAMON's sysfs: {sysfs}"
                ));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let context = format!("{admin}/contexts/0");
        let scheme = format!("{context}/schemes/0");
        for (file, wanted) in [
            (format!("{context}/operations"), "paddr".to_owned()),
            (format!("{scheme}/action"), "pageout".to_owned()),
            (
                format!("{scheme}/access_pattern/nr_accesses/max"),
                "0".to_owned(),
            ),
            // The age counts aggregation intervals of 100 ms.
            (
                format!("{scheme}/access_pattern/age/min"),
                (age_ms / 100).to_string(),
            ),
            // Every size of a region: a scheme that states none matches nothing.
            (
                format!("{scheme}/access_pattern/sz/max"),
                u64::MAX.to_string(),
            ),
            (format!("{scheme}/quotas/ms"), "20".to_owned()),
            (format!("{scheme}/watermarks/low"), "200".to_owned()),
        ] {
            let found = guest_read(&client, &id, &format!("cat {file}")).await?;
            ensure!(found == wanted, "{file} reads {found:?}, not {wanted:?}");
        }
        let regions = guest_read(
            &client,
            &id,
            &format!("cat {context}/targets/0/regions/nr_regions"),
        )
        .await?;
        ensure!(
            regions.parse::<u32>().is_ok_and(|count| count >= 1),
            "the context watches {regions:?} regions"
        );
        // The pacer looks every 30 s: once the context ran two ages and two looks, two quiet
        // looks in a row stop it (the third look, 90 s in), which needs the scheme's stats.
        let stopped_by = std::time::Instant::now() + Duration::from_secs(150);
        until_guest(
            &client,
            &id,
            &state_of,
            "off",
            stopped_by,
            "the pacer's stop",
        )
        .await?;
        // File pages 16 MiB above the floor the stop kept start it again at the next look.
        guest_read(
            &client,
            &id,
            "mkdir -p /var/tmp && head -c 50331648 /dev/zero > /var/tmp/agentrun-fill && sync",
        )
        .await?;
        let started_by = std::time::Instant::now() + Duration::from_secs(60);
        until_guest(
            &client,
            &id,
            &state_of,
            "on",
            started_by,
            "the pacer's start",
        )
        .await?;
        client
            .delete_sandbox(&id)
            .await
            .ctx("kill the growing guest")?;
        Ok(())
    })
}

/// Starts `operation` on a thread of its own; once a thread stops at the breakpoint, the
/// control process crashes there and starts again.
fn crash_during<F, Fut>(
    node: &mut Node,
    breakpoint: &crate::node::Breakpoint,
    operation: F,
) -> Outcome
where
    F: FnOnce(Client) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Option<String>>,
{
    let client = node.client()?;
    let (ended, end) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            let _ = ended.send(runtime.block_on(operation(client)));
        }
    });
    if !breakpoint.wait_held(Duration::from_secs(30)) {
        let how = end
            .try_recv()
            .ok()
            .flatten()
            .unwrap_or_else(|| "no answer".to_owned());
        return Err(format!(
            "the operation never reached the driver's `{}`: it answered {how}",
            breakpoint.call()
        ));
    }
    node.restart()
}

/// What an operation that should stand at a breakpoint answered instead.
fn answered<T, E: std::fmt::Display>(result: Result<T, E>) -> Option<String> {
    result.err().map(|error| error.to_string())
}

/// The sandbox the tenant lists, the one it created.
async fn only_sandbox(client: &Client) -> Result<agentrun_sdk::models::Sandbox, String> {
    let listed = client
        .list_sandboxes(&agentrun_sdk::SandboxQuery::default())
        .await
        .ctx("list")?;
    listed
        .sandboxes
        .into_iter()
        .next()
        .ok_or_else(|| "the list names no sandbox".to_owned())
}

fn restart_create(edge: Edge) -> Outcome {
    let mut node = node()?;
    let breakpoint = node.host.break_at("create", edge, None);
    crash_during(&mut node, &breakpoint, |client| async move {
        answered(
            client
                .create_sandbox(&crate::steps::boot_request().unwrap_or_else(|e| panic!("{e}")))
                .await,
        )
    })?;
    let client = node.client()?;
    node.block_on(async {
        crate::node::until("no VMM of the interrupted create runs", SETTLE, || {
            node.live_vmms() == 0
        })?;
        if let Ok(sandbox) = only_sandbox(&client).await {
            ensure!(
                state(&sandbox) != "running" && state(&sandbox) != "creating",
                "the interrupted create's row is `{}`",
                state(&sandbox)
            );
        }
        // The node serves: a fresh create, exec and kill.
        let fresh = id_of(&create_running(&client).await?)?;
        let (code, _) = exec(&client, &fresh, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "a fresh exec answered {code}");
        client
            .delete_sandbox(&fresh)
            .await
            .ctx("kill the fresh sandbox")?;
        Ok(())
    })
}

fn restart_cr2() -> Outcome {
    restart_create(Edge::Entry)
}

fn restart_cr3() -> Outcome {
    restart_create(Edge::Return)
}

fn restart_cr4() -> Outcome {
    let mut node = node()?;
    let client = node.client()?;
    let (id, execution) = node.block_on(async {
        let created = create_running(&client).await?;
        Ok::<_, String>((id_of(&created)?, created.execution_id))
    })?;
    let vmm = node.host.live();
    node.restart()?;
    let client = node.client()?;
    node.block_on(async {
        let read = until_running(&client, &id, SETTLE).await?;
        ensure!(
            read.execution_id == execution,
            "the adopted run keeps its execution"
        );
        ensure!(
            node.host.live() == vmm,
            "the same VMM runs after the restart"
        );
        let (code, out) = exec(&client, &id, &["/bin/echo", "adopted"]).await?;
        ensure!(
            code == 0 && out == "adopted\n",
            "the adopted guest answered {code} {out:?}"
        );
        Ok(())
    })
}

/// A running sandbox, then `operation` on it interrupted at `breakpoint`, then a restart; the
/// record must reach one of `wanted`.
fn restart_mutation<F, Fut>(
    arm: impl FnOnce(&Node) -> crate::node::Breakpoint,
    operation: F,
    wanted: &[&str],
) -> Result<(Node, agentrun_sdk::SandboxId), String>
where
    F: FnOnce(Client, agentrun_sdk::SandboxId) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Option<String>>,
{
    let mut node = node()?;
    let client = node.client()?;
    let id = node.block_on(async { id_of(&create_running(&client).await?) })?;
    let breakpoint = arm(&node);
    let target = id;
    crash_during(&mut node, &breakpoint, move |client| {
        operation(client, target)
    })?;
    let client = node.client()?;
    node.block_on(until_state(&client, &id, wanted, SETTLE))?;
    Ok((node, id))
}

fn restart_p1() -> Outcome {
    if crate::real::is_real() {
        // A real guest's hook is not held from here: the control process dies at the kill point
        // after the pause's accepted commit instead, where the pause stands before its hook.
        return restart_mutation(
            |node| node.host.kill_point("P1"),
            |client, id| async move { answered(pause(&client, &id, json!({})).await) },
            &["paused", "running"],
        )
        .map(drop);
    }
    let mut node = node()?;
    let client = node.client()?;
    let id = node.block_on(async { id_of(&create_running(&client).await?) })?;
    node.workload
        .controls
        .hold_hook(agentrun_guest_wire::operations::HookPoint::BeforeCheckpoint);
    let target = id;
    std::thread::spawn(move || {
        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            runtime.block_on(async move {
                let _ = pause(&client, &target, json!({})).await;
            });
        }
    });
    ensure!(
        node.workload
            .controls
            .wait_hook_held(Duration::from_secs(30)),
        "the pause never ran its `before_checkpoint` hook"
    );
    // The control process dies while its pause waits for the hook. The hook then ends in the
    // guest (its answer is remembered under the pause's key); the dead process's thread, which
    // a SIGKILL would have ended, is held at its next driver call and never runs again.
    node.crash();
    let dead = node.host.break_at("checkpoint", Edge::Entry, None);
    node.workload.controls.release_hook();
    if !dead.wait_held(Duration::from_secs(5)) {
        // The dead thread stopped on its own: the breakpoint stays for nobody.
        dead.release();
    }
    node.start_control()?;
    let client = node.client()?;
    node.block_on(async {
        until_state(&client, &id, &["paused"], SETTLE).await?;
        Ok(())
    })
}

/// A pause of `kind` interrupted at `edge` of the driver's `call`, then a restart: the sandbox
/// ends paused, and resumes with what its guest wrote before the pause.
fn restart_pause(call: &'static str, edge: Edge, kind: serde_json::Value) -> Outcome {
    // The simulated guest keeps no files; a real one is asked for the digest of what it wrote.
    let (write, read, kept) = if crate::real::is_real() {
        (
            "head -c 8388608 /dev/urandom > /var/tmp/before-the-pause && sha256sum /var/tmp/before-the-pause",
            "sha256sum /var/tmp/before-the-pause",
            true,
        )
    } else {
        ("true", "true", false)
    };
    let mut node = node()?;
    let client = node.client()?;
    let (id, wrote) = node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let (code, wrote) = exec(&client, &id, &["/bin/sh", "-c", write]).await?;
        ensure!(code == 0, "the guest's write answered {code}");
        Ok::<_, String>((id, wrote))
    })?;
    let breakpoint = node.host.break_at(call, edge, None);
    crash_during(&mut node, &breakpoint, move |client| async move {
        answered(pause(&client, &id, kind).await)
    })?;
    let client = node.client()?;
    node.block_on(until_state(&client, &id, &["paused"], SETTLE))?;
    crate::node::until("the pause's VMM is gone", SETTLE, || node.live_vmms() == 0)?;
    node.block_on(async {
        client
            .resume_sandbox(&id, &ResumeRequest::default())
            .await
            .ctx("resume after the restart")?;
        until_running(&client, &id, SETTLE).await?;
        let (code, back) = exec(&client, &id, &["/bin/sh", "-c", read]).await?;
        ensure!(code == 0, "the guest's read answered {code}");
        ensure!(
            !kept || back == wrote,
            "the guest wrote {wrote:?} before the pause and reads {back:?} after it"
        );
        Ok(())
    })
}

/// [`restart_pause`] of both kinds of pause at `edge` of the call each makes.
fn restart_pauses(edge: Edge) -> Outcome {
    restart_pause("checkpoint", edge, json!({}))?;
    restart_pause("checkpoint_disks", edge, json!({"kind": "filesystem_only"}))
}

fn restart_p2() -> Outcome {
    restart_pauses(Edge::Entry)
}

fn restart_p3() -> Outcome {
    restart_pauses(Edge::Return)
}

fn restart_p5() -> Outcome {
    let mut node = node()?;
    let client = node.client()?;
    let key = agentrun_sdk::IdempotencyKey::parse("acceptance-pause-p5").ctx("key")?;
    let id = node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let keyed = client.with_idempotency_key(key.clone());
        pause(&keyed, &id, json!({})).await?;
        Ok::<_, String>(id)
    })?;
    node.restart()?;
    let client = node.client()?;
    node.block_on(async {
        until_state(&client, &id, &["paused"], SETTLE).await?;
        let replayed = pause(&client.with_idempotency_key(key), &id, json!({})).await?;
        ensure!(replayed == "paused", "the replay answers `{replayed}`");
        Ok(())
    })
}

fn restart_s1() -> Outcome {
    let (node, id) = restart_mutation(
        |node| node.host.break_at("snapshot", Edge::Entry, None),
        |client, id| async move { answered(snapshot(&client, &id).await) },
        &["running"],
    )?;
    let client = node.client()?;
    node.block_on(async {
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the source's exec answered {code}");
        Ok(())
    })
}

fn restart_s2() -> Outcome {
    let (node, id) = restart_mutation(
        |node| node.host.break_at("snapshot", Edge::Return, None),
        |client, id| async move { answered(snapshot(&client, &id).await) },
        &["running"],
    )?;
    let client = node.client()?;
    node.block_on(async {
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the source's exec answered {code}");
        Ok(())
    })
}

fn restart_unreached_kill_point() -> Outcome {
    crate::real::needs_real(
        "a kill point is a debugger's breakpoint in a real control process; the simulated host breaks at driver calls",
    )?;
    let node = node()?;
    let client = node.client()?;
    let id = node.block_on(async { id_of(&create_running(&client).await?) })?;
    // S1 is armed and taken out; S2 is armed and its last handle dropped. Either way the
    // debugger detaches and takes its trap out, so the snapshot passes both points.
    let entry = node.host.break_at("snapshot", Edge::Entry, None);
    entry.disarm()?;
    let left = node.host.break_at("snapshot", Edge::Return, None);
    if let crate::node::Breakpoint::Missing(call, why) = &left {
        return Err(format!("the kill point at {call} is not armed: {why}"));
    }
    drop(left);
    node.block_on(async {
        snapshot(&client, &id).await?;
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the source's exec answered {code}");
        Ok(())
    })
}

fn restart_k1() -> Outcome {
    let (node, _) = restart_mutation(
        |node| node.host.break_at("kill", Edge::Entry, None),
        |client, id| async move { answered(client.delete_sandbox(&id).await) },
        &["gone"],
    )?;
    crate::node::until("the killed VMM ends", SETTLE, || node.live_vmms() == 0)
}

fn restart_rs2() -> Outcome {
    let mut node = node()?;
    let client = node.client()?;
    let id = node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        pause(&client, &id, json!({})).await?;
        Ok::<_, String>(id)
    })?;
    let breakpoint = node.host.break_at("restore", Edge::Entry, None);
    let target = id;
    crash_during(&mut node, &breakpoint, move |client| async move {
        answered(
            client
                .resume_sandbox(&target, &ResumeRequest::default())
                .await,
        )
    })?;
    let client = node.client()?;
    node.block_on(async {
        let settled = until_state(&client, &id, &["running", "paused"], SETTLE)
            .await?
            .ok_or("the resumed sandbox is gone")?;
        if state(&settled) == "paused" {
            let resumed = client
                .resume_sandbox(&id, &ResumeRequest::default())
                .await
                .ctx("resume after the restart")?;
            ensure!(
                state(&resumed) == "running",
                "the resume answers `{}`",
                state(&resumed)
            );
        }
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the resumed guest's exec answered {code}");
        Ok(())
    })
}

/// A restart that dies at its adoption of the running guest's VMM (over a real backend the
/// control process starts stopped, so the debugger is in place before it runs), then another
/// restart: it adopts the same VMM, the run keeps its execution and the guest serves.
fn restart_ad1() -> Outcome {
    let mut node = node()?;
    let client = node.client()?;
    let (id, execution) = node.block_on(async {
        let created = create_running(&client).await?;
        Ok::<_, String>((id_of(&created)?, created.execution_id))
    })?;
    let vmm = node.host.live();
    node.crash();
    let adoption = node.host.break_at("adopt", Edge::Entry, None);
    node.start_killed_at(&adoption)?;
    ensure!(
        node.host.live() == vmm,
        "the VMM does not run on after the restart died at its adoption"
    );
    node.start_control()?;
    let client = node.client()?;
    node.block_on(async {
        let read = until_running(&client, &id, SETTLE).await?;
        ensure!(
            read.execution_id == execution,
            "the adopted run keeps its execution"
        );
        ensure!(
            node.host.live() == vmm,
            "the same VMM runs after the restarts"
        );
        let (code, out) = exec(&client, &id, &["/bin/echo", "adopted"]).await?;
        ensure!(
            code == 0 && out == "adopted\n",
            "the adopted guest answered {code} {out:?}"
        );
        Ok(())
    })
}

fn restart_adoption() -> Outcome {
    let mut node = node()?;
    let client = node.client()?;
    let ids = node.block_on(async {
        let mut ids = Vec::new();
        for _ in 0..3 {
            ids.push(id_of(&create_running(&client).await?)?);
        }
        Ok::<_, String>(ids)
    })?;
    node.restart()?;
    node.restart()?;
    let client = node.client()?;
    node.block_on(async {
        for id in &ids {
            until_state(&client, id, &["running"], SETTLE).await?;
            let (code, _) = exec(&client, id, &["/bin/sh", "-c", "true"]).await?;
            ensure!(code == 0, "{id}'s exec answered {code}");
        }
        ensure!(
            node.live_vmms() == 3,
            "{} VMMs after two restarts",
            node.live_vmms()
        );
        Ok(())
    })
}

/// Reads `session` until its output holds `lines` lines or its connection ends, within [`SETTLE`].
/// The bytes go onto `seen`.
async fn read_lines(session: &mut Session, seen: &mut Vec<u8>, lines: usize) -> Outcome {
    let read = async {
        while seen.iter().filter(|byte| **byte == b'\n').count() < lines {
            match session.next().await {
                Ok(Some(SessionEvent::Output { data, .. })) => seen.extend_from_slice(&data),
                Ok(Some(other)) => return Err(format!("the session told {other:?}")),
                Ok(None) | Err(_) => break,
            }
        }
        Ok(())
    };
    tokio::time::timeout(SETTLE, read)
        .await
        .map_err(|_| "the session neither went on nor ended".to_owned())?
}

fn restart_network_process() -> Outcome {
    let service = crate::ports::Echoes::start()?;
    let mut node = node()?;
    let client = node.client()?;
    let mut seen = Vec::new();
    let (id, mut session, mut stream) = node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let agent = client.agent(&id).await.ctx("connect")?;
        let script = "stty -onlcr; i=0; while :; do echo $i; i=$((i + 1)); sleep 0.1; done";
        let request = SessionRequest::pty(["/bin/sh", "-c", script], 24, 80);
        let mut session = agent.open_session(&request).await.ctx("a session")?;
        read_lines(&mut session, &mut seen, 5).await?;
        let stream = service.stream(&client, &id).await?;
        Ok::<_, String>((id, session, stream))
    })?;
    node.stop_net();
    ensure!(
        node.live_vmms() == 1,
        "the guest ended with the network process"
    );
    // Both streams end with the process that carried them: neither caller waits for ever.
    node.block_on(async {
        read_lines(&mut session, &mut seen, usize::MAX).await?;
        stream.ends().await
    })?;
    let (session_id, kind, cursor) = (session.session_id, session.kind, session.cursor());
    let stopped = Instant::now();
    node.start_net()?;
    let started = stopped.elapsed();
    node.block_on(async {
        let deadline = tokio::time::Instant::now() + SETTLE;
        loop {
            match exec(&client, &id, &["/bin/echo", "again"]).await {
                Ok((0, out)) if out == "again\n" => break,
                other if tokio::time::Instant::now() > deadline => {
                    return Err(format!("the data plane does not serve after the network process restarted: {other:?}"));
                }
                _ => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        println!(
            "  the process listened after {:.0} ms, and the first command was answered after {:.0} ms",
            started.as_secs_f64() * 1e3,
            stopped.elapsed().as_secs_f64() * 1e3
        );
        // The session ran on in the guest: the next connection reads on from where the last one
        // ended, and no line is lost or told twice.
        let agent = client.agent(&id).await.ctx("connect again")?;
        let attached = agent.attach_session(session_id, kind, cursor).await;
        let mut session = attached.ctx("attach to the session")?;
        let before = seen.iter().filter(|byte| **byte == b'\n').count();
        read_lines(&mut session, &mut seen, before + 20).await?;
        let told = String::from_utf8_lossy(&seen).into_owned();
        let lines: Vec<&str> = told.split_inclusive('\n').filter(|line| line.ends_with('\n')).collect();
        ensure!(lines.len() >= before + 20, "the session ended: {told:?}");
        ensure!(
            lines.iter().enumerate().all(|(at, line)| line.trim_end() == at.to_string()),
            "the session's lines read {told:?}"
        );
        service.stream(&client, &id).await.ctx("a new stream")?;
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok::<_, String>(())
    })
}

/// The remote process's reads answered on a ring thread.
const RING_READS: &str = "agentrun_remote_ublk_reads_total{path=\"ring\"}";

/// The remote process's ring-thread reads, 0 where it counts none yet; its scrape must answer.
fn ring_reads(node: &Node) -> Result<f64, String> {
    Ok(node.remote_metrics()?.value(RING_READS).unwrap_or(0.0))
}

/// Restarts the remote process of a node with one guest: the guest runs on, and the restarted
/// process serves its metrics.
pub(crate) fn restart_remote(node: &mut Node) -> Outcome {
    node.stop_remote();
    node.start_remote()?;
    ensure!(
        node.live_vmms() == 1,
        "the guest ended with the remote process"
    );
    // The restarted process serves its own families again.
    crate::node::until(
        "the restarted remote process serves its metrics",
        Duration::from_secs(10),
        || {
            node.remote_metrics()
                .is_ok_and(|metrics| metrics.0.contains("agentrun_remote_"))
        },
    )
}

/// The guest `id` of `node` has its root over a device of the remote process, under a writer of its
/// own: a read of it past the guest's dropped page cache moves the count of the process's ring
/// threads. The host keeps what the device served in a page cache of its own, so each call reads
/// the 8 MiB from `mib` on, which no other call read.
pub(crate) async fn root_is_read_over_the_ring(
    node: &Node,
    client: &Client,
    id: &agentrun_sdk::SandboxId,
    mib: u32,
) -> Outcome {
    let vmm = crate::further::vmm_of(node, id)?;
    let layout = vmm.manifest.spec.layout();
    let disk = layout
        .drive(DriveRole::TemplateDisk)
        .ok_or("the guest has no root disk")?
        .guest_path();
    let before = ring_reads(node)?;
    let read = format!(
        "sync; echo 3 > /proc/sys/vm/drop_caches; dd if={disk} of=/dev/null bs=1M skip={mib} count=8"
    );
    let (code, out) = exec(client, id, &["/bin/sh", "-c", &read]).await?;
    ensure!(
        code == 0,
        "the guest's read of its root {disk} answered {code}: {out}"
    );
    let after = ring_reads(node)?;
    ensure!(
        after > before,
        "the remote process counted no read of the guest's root {disk} on its ring threads \
         ({RING_READS} {before} before the read, {after} after)"
    );
    Ok(())
}

/// The template of the node file is decoded on the node, so no device of the remote process
/// holds this guest's root: `r2.hydration.running` restarts the process under one that does.
fn restart_remote_process() -> Outcome {
    let mut node = node()?;
    let client = node.client()?;
    let id = node.block_on(async { id_of(&create_running(&client).await?) })?;
    restart_remote(&mut node)?;
    node.block_on(async {
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(
            code == 0,
            "exec after the remote process restarted answered {code}"
        );
        let fresh = id_of(&create_running(&client).await?)?;
        let paused = pause(&client, &fresh, json!({})).await?;
        ensure!(
            paused == "paused",
            "a pause after the remote process restarted answers `{paused}`"
        );
        Ok(())
    })
}

async fn set_profile(client: &Client, count: u32) -> Outcome {
    let request = model(
        json!({"source": {"kind": "boot", "template": crate::node::TEMPLATE}, "count": count}),
    )?;
    client
        .set_warm_profile("pool", &request)
        .await
        .ctx("set the warm profile")?;
    Ok(())
}

async fn until_ready(client: &Client, count: u64) -> Outcome {
    let deadline = tokio::time::Instant::now() + SETTLE;
    loop {
        let profile = client
            .get_warm_profile("pool")
            .await
            .ctx("read the warm profile")?;
        let ready = serde_json::to_value(&profile).ctx("profile")?["ready"]
            .as_u64()
            .unwrap_or(0);
        if ready >= count {
            return Ok(());
        }
        if tokio::time::Instant::now() > deadline {
            return Err(format!(
                "the profile holds {ready} ready stock, not {count}"
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn warm_take_burst() -> Outcome {
    // Four stock of two vCPUs fit the warm share of what the node sells whatever the host's CPUs.
    let mut setup = crate::node::NodeSetup::standalone("node-a");
    setup.extra = crate::node::sim_room();
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    node.block_on(async {
        set_profile(&client, 4).await?;
        until_ready(&client, 4).await?;
        let request = model::<agentrun_sdk::models::CreateSandboxRequest>(json!({
            "source": {"kind": "boot", "template": crate::node::TEMPLATE},
            "delivery": {"warm": "prefer"}
        }))?;
        let takes = (0..4).map(|_| client.create_sandbox(&request));
        let answers = futures_join(takes).await;
        let mut ids = BTreeSet::new();
        for answer in answers {
            let sandbox = answer.ctx("a take")?;
            let served = serde_json::to_value(sandbox.served_from).ctx("served_from")?;
            ensure!(served == json!("warm"), "a take was served from {served}");
            ensure!(
                state(&sandbox) == "running",
                "a take answers `{}`",
                state(&sandbox)
            );
            ids.insert(sandbox.sandbox_id);
        }
        ensure!(ids.len() == 4, "two takes answered one sandbox");
        Ok(())
    })
}

/// The node's warm rows of the tenant, read through its roster query as a cell reads them.
fn warm_rows(node: &Node) -> Result<Vec<serde_json::Value>, String> {
    let query = json!({
        "tenant_id": crate::node::TENANT,
        "cursor": null,
        "limit": 100,
        "states": ["warm"]
    });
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

/// The idle stock of `key` the node lists: stock a probe claims is left out.
fn idle_stock(node: &Node, key: &str) -> Result<usize, String> {
    let list = json!({"tenant_id": crate::node::TENANT, "key": key});
    crate::raw::conforms::<agentrun_internal_api::models::NodeWarmListRequest>(&list, "warm list")?;
    let answer = node.internal("POST", "/internal/v1/warm:list", Some(&list))?;
    ensure!(
        answer.status == 200,
        "the warm list answered {} {}",
        answer.status,
        answer.body
    );
    Ok(answer.body["sandboxes"].as_array().map_or(0, Vec::len))
}

/// A take of stock while a probe holds every stock answers `stock_held`. The stock is one guest: a
/// round asks one after the other, so two are never both held. It is read, listed and taken
/// through the node's internal routes, as a cell does, so the scenario runs on every backend.
fn warm_stock_held() -> Outcome {
    let mut setup = crate::node::NodeSetup::standalone("node-a");
    setup.extra.push_str("\n[warm]\nprobe_period_secs = 1\n");
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    node.block_on(async {
        set_profile(&client, 1).await?;
        until_ready(&client, 1).await
    })?;
    let rows = warm_rows(&node)?;
    ensure!(
        rows.len() == 1,
        "the node holds {} warm rows, not 1",
        rows.len()
    );
    let row = &rows[0];
    let key = row["warm_key"]
        .as_str()
        .ok_or_else(|| format!("the node's warm row names no warm key: {row}"))?
        .to_owned();
    let listed = idle_stock(&node, &key)?;
    ensure!(
        listed == 1,
        "the node lists {listed} idle stock of its key, not 1"
    );
    // The stock's VMM stops (SIGSTOP): the next probe round claims it and waits for its answer.
    // One that was answered before the stop lets go of it within milliseconds, so the stock is
    // held by the one that waits once it stays so from one reading to the next.
    for vmm in node.host.live() {
        node.host.stop_vmm(vmm);
    }
    let is_held = || idle_stock(&node, &key).is_ok_and(|idle| idle == 0);
    let claimed = crate::node::until(
        "a probe claims every idle stock",
        Duration::from_secs(20),
        || {
            is_held() && {
                std::thread::sleep(Duration::from_millis(300));
                is_held()
            }
        },
    );
    let effective = &row["effective_network"];
    let network = json!({
        "egress_mode": effective["egress_mode"],
        "required_capabilities": effective["required_capabilities"],
        "adapter_profile_version": effective["adapter_profile_version"],
        "inspection": effective["inspection"],
        "policy": effective["policy"],
    });
    let operation = serde_json::to_value(agentrun_identity::OperationId::new_create())
        .ctx("an operation ID")?;
    // A request ID is a UUID's 32 hex digits, as an operation ID is.
    let request_id =
        serde_json::to_value(agentrun_identity::OperationId::new_create()).ctx("a request ID")?;
    let answer = claimed.and_then(|()| {
        let take = json!({
            "request_id": request_id,
            "expected_instance": row["owner"],
            "operation_id": operation,
            "tenant_id": crate::node::TENANT,
            "key": key,
            "resources": row["resources"],
            "effective_lifecycle": {},
            "network": network,
            "labels": {},
            "budget_ms": 10_000
        });
        crate::raw::conforms::<agentrun_internal_api::models::NodeTakeRequest>(&take, "take")?;
        node.internal("POST", "/internal/v1/warm:take", Some(&take))
    });
    for vmm in node.host.live() {
        node.host.continue_vmm(vmm);
    }
    let answer = answer?;
    ensure!(
        answer.status == 200,
        "the take answered {} {}",
        answer.status,
        answer.body
    );
    ensure!(
        answer.body["outcome"] == json!("no_warm")
            && answer.body["error"]["code"] == json!("stock_held")
            && answer.body["error"]["retryable"] == json!(true),
        "a take while a probe holds every stock answered {}",
        answer.body
    );
    Ok(())
}

async fn futures_join<F: std::future::Future>(futures: impl Iterator<Item = F>) -> Vec<F::Output> {
    let mut handles = Vec::new();
    for future in futures {
        handles.push(future);
    }
    let mut out = Vec::new();
    // The SDK's calls are independent HTTP requests: join them by polling all at once.
    let mut pinned: Vec<std::pin::Pin<Box<F>>> = handles.into_iter().map(Box::pin).collect();
    let mut results: Vec<Option<F::Output>> = (0..pinned.len()).map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for (at, future) in pinned.iter_mut().enumerate() {
            if results[at].is_none() {
                match future.as_mut().poll(cx) {
                    std::task::Poll::Ready(value) => results[at] = Some(value),
                    std::task::Poll::Pending => pending = true,
                }
            }
        }
        if pending {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(())
        }
    })
    .await;
    for result in results.into_iter().flatten() {
        out.push(result);
    }
    out
}

fn burst_simulated() -> Outcome {
    // `AGENTRUN_ACCEPTANCE_BURST` sizes the burst below 50 to find where a host stops serving
    // it; the scenario as named is 50.
    let count = std::env::var("AGENTRUN_ACCEPTANCE_BURST")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(50u32);
    // The node starts as many of them at once as its starts lane holds: at least its floor.
    crate::real::needs_cpus(
        usize::try_from(count.min(agentrun_node_config::CPU_SIZED_MIN)).unwrap_or(usize::MAX),
    )?;
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let request = crate::steps::boot_request()?;
        let started = std::time::Instant::now();
        let answers = futures_join((0..count).map(|_| client.create_sandbox(&request))).await;
        eprintln!(
            "a burst of {count} creates answered in {} ms",
            started.elapsed().as_millis()
        );
        let mut ids = Vec::new();
        // The retryable refusals, by their code and message, so an unserved burst says why.
        let mut refused: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for answer in answers {
            match answer {
                Ok(sandbox) => {
                    ensure!(
                        state(&sandbox) == "running",
                        "a create answered `{}`",
                        state(&sandbox)
                    );
                    ids.push(id_of(&sandbox)?);
                }
                Err(error) if error.body().is_some_and(|body| body.retryable) => {
                    *refused.entry(error.to_string()).or_default() += 1;
                }
                Err(error) => return Err(format!("a create failed: {error}")),
            }
        }
        eprintln!(
            "{} of {count} creates served; refused: {refused:?}",
            ids.len()
        );
        ensure!(
            !ids.is_empty(),
            "no create of the burst was served; refused: {refused:?}"
        );
        ensure!(
            node.live_vmms() == ids.len(),
            "{} VMMs for {} sandboxes",
            node.live_vmms(),
            ids.len()
        );
        for id in &ids {
            let (code, _) = exec(&client, id, &["/bin/sh", "-c", "true"]).await?;
            ensure!(code == 0, "{id} is not usable");
        }
        for id in &ids {
            client.delete_sandbox(id).await.ctx("delete")?;
        }
        crate::node::until("nothing is left after the deletes", SETTLE, || {
            node.live_vmms() == 0
        })?;
        Ok(())
    })
}

/// Every public route of the standalone node answers as its description says.
pub fn contract_public_routes() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    node.block_on(async {
        let mut refused = Vec::new();
        let id = id_of(&create_running(&client).await?)?;
        let checks: Vec<(&str, Result<(), agentrun_sdk::Error>)> = vec![
            (
                "GET /v1/templates",
                client
                    .list_templates(&agentrun_sdk::PageQuery::default())
                    .await
                    .map(drop),
            ),
            (
                "GET /v1/snapshots",
                client
                    .list_snapshots(&agentrun_sdk::PageQuery::default())
                    .await
                    .map(drop),
            ),
            (
                "GET /v1/warm-profiles",
                client
                    .list_warm_profiles(&agentrun_sdk::PageQuery::default())
                    .await
                    .map(drop),
            ),
            (
                "GET /v1/network-policies",
                client
                    .list_network_policy_versions(&agentrun_sdk::PolicyQuery::default())
                    .await
                    .map(drop),
            ),
            (
                "GET /v1/toolkits",
                client
                    .list_toolkits(&agentrun_sdk::PageQuery::default())
                    .await
                    .map(drop),
            ),
            (
                "GET /v1/sandboxes/{id}/environment",
                client.get_environment(&id).await.map(drop),
            ),
            (
                "GET /v1/sandboxes/{id}/application",
                client.get_application(&id).await.map(drop),
            ),
            (
                "GET /v1/sandboxes/{id}/network",
                client.get_network_binding(&id).await.map(drop),
            ),
            (
                "GET /v1/sandboxes/{id}/usage",
                client.get_usage(&id).await.map(drop),
            ),
            (
                "GET /v1/sandboxes/{id}/exports",
                client.list_exports(&id).await.map(drop),
            ),
            (
                "POST /v1/sandboxes/{id}/connect",
                client.issue_connect_ticket(&id).await.map(drop),
            ),
            (
                "POST /v1/sandboxes/{id}:touch",
                client.touch_sandbox(&id).await.map(drop),
            ),
        ];
        for (route, answer) in checks {
            if let Err(error) = answer {
                refused.push(format!("{route}: {}", code_of(&error)));
            }
        }
        ensure!(
            refused.is_empty(),
            "routes that do not answer as described: {}",
            refused.join("; ")
        );
        Ok(())
    })
}

/// Times each step five times and prints the median and the range: rough figures of this host
/// (on a nested host, not production ones).
fn measure_timings() -> Outcome {
    let node = node()?;
    let client = node.client()?;
    let mut rows: Vec<(&str, Vec<f64>)> = Vec::new();
    let mut add = |what: &'static str, took: Duration| match rows
        .iter_mut()
        .find(|(name, _)| *name == what)
    {
        Some((_, all)) => all.push(took.as_secs_f64() * 1000.0),
        None => rows.push((what, vec![took.as_secs_f64() * 1000.0])),
    };
    node.block_on(async {
        // Each guest is captured once: a later capture of a guest needs memory layers.
        for _ in 0..5 {
            let at = std::time::Instant::now();
            let id = id_of(&create_running(&client).await?)?;
            add("create by boot (running)", at.elapsed());
            let at = std::time::Instant::now();
            exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
            add("exec /bin/sh -c true", at.elapsed());
            let at = std::time::Instant::now();
            snapshot(&client, &id).await?;
            add("snapshot", at.elapsed());
            client.delete_sandbox(&id).await.ctx("kill")?;
            let id = id_of(&create_running(&client).await?)?;
            let at = std::time::Instant::now();
            pause(&client, &id, json!({})).await?;
            add("pause (memory)", at.elapsed());
            let at = std::time::Instant::now();
            client
                .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
                .await
                .ctx("resume")?;
            add("resume (local restore)", at.elapsed());
            let at = std::time::Instant::now();
            exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
            add("first exec after resume", at.elapsed());
            client.delete_sandbox(&id).await.ctx("kill")?;
        }
        let id = id_of(&create_running(&client).await?)?;
        let at = std::time::Instant::now();
        client
            .fork_sandbox(&id, &model::<ForkRequest>(json!({"count": 4}))?)
            .await
            .ctx("fork of 4")?;
        add("fork of 4 (all running)", at.elapsed());
        Ok::<_, String>(())
    })?;
    let mut text = format!(
        "timings over the {:?} backend, ms (median [min-max]):",
        crate::real::backend()
    );
    for (what, mut all) in rows {
        all.sort_by(f64::total_cmp);
        text.push_str(&format!(
            "\n  {what}: {:.0} [{:.0}-{:.0}] n={}",
            all[all.len() / 2],
            all[0],
            all[all.len() - 1],
            all.len()
        ));
    }
    println!("{text}");
    Ok(())
}
