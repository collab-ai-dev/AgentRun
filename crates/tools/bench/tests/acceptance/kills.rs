//! An API server's process killed at the points of an operation where a sandbox could be lost, or
//! run twice: the replica is a process of its own, ended by `SIGKILL` while its link to the store
//! or its node holds the step after the point. Whatever it left, the cell's other replica and its
//! admin worker finish it: at most one run of each sandbox, none that nobody can name, and no
//! anchor without a run or an archive.

use std::time::{Duration, Instant};

use agentrun_sdk::models::{PauseRequest, ResumeRequest};
use agentrun_sdk::{Client, IdempotencyKey, SandboxId};
use agentrun_vmm_simulated::Edge;
use serde_json::json;

use crate::cell::{Cell, CellSetup, ReplicaProcess};
use crate::ensure;
use crate::node::until;
use crate::runner::{Outcome, Scenario};
use crate::steps::{
    Ctx, boot_request, code_of, create_running, exec, id_of, model, state, until_archived,
    until_running,
};

const SETTLE: Duration = Duration::from_secs(40);

/// The replica that is killed, and the one that stays.
const KILLED: usize = 1;
const STAYS: usize = 0;

/// The scenarios of the killed API server.
pub fn catalog() -> Vec<Scenario> {
    vec![
        Scenario::run(
            "r2.killed-replica.create",
            "R2",
            "An API server's process killed while a node makes the sandbox it asked for: the caller's repeat has a sandbox, and whatever the first attempt left is listed and can be ended",
            killed_in_a_create,
        ),
        Scenario::run(
            "r2.killed-replica.archive",
            "R2",
            "An API server's process killed after the store committed an archive and before the node heard: the node sends it again, and nothing is written twice",
            killed_after_a_commit,
        ),
        Scenario::run(
            "r2.killed-replica.resume",
            "R2",
            "An API server's process killed after the anchor says that a sandbox is restored and before any node was asked: a repeat has one run of it",
            killed_before_a_restore,
        ),
        Scenario::run(
            "r2.killed-replica.resume-settled",
            "R2",
            "As r2.killed-replica.resume with a caller that never asks again: the admin worker settles the sandbox",
            killed_before_a_restore_and_forgotten,
        )
        .within(Duration::from_secs(240)),
        Scenario::run(
            "r2.killed-replica.kill",
            "R2",
            "An API server's process killed after the node ended a sandbox that had moved and before its tombstone: a repeat writes it, and no resume brings the sandbox back",
            killed_before_a_tombstone,
        ),
    ]
}

/// A cell of `nodes` with a replica that stays and one in a process of its own.
fn cell(nodes: usize) -> Result<(Cell, ReplicaProcess), String> {
    let mut cell = Cell::new(&CellSetup {
        nodes,
        replicas: 2,
        links: true,
        ..CellSetup::default()
    })?;
    let doomed = cell.start_replica_process(KILLED)?;
    Ok((cell, doomed))
}

/// Has `verb` run in the background with a client of the doomed replica, which gets no answer.
fn unanswered<F, V>(cell: &Cell, key: &str, verb: V) -> Outcome
where
    F: Future<Output = ()> + Send,
    V: FnOnce(Client) -> F + Send + 'static,
{
    let client = cell.client_once(KILLED)?;
    let client = client.with_idempotency_key(IdempotencyKey::parse(key).ctx("key")?);
    cell.runtime.spawn(async move { verb(client).await });
    Ok(())
}

fn keyed(cell: &Cell, key: &str) -> Result<Client, String> {
    let key = IdempotencyKey::parse(key).ctx("key")?;
    Ok(cell.client(STAYS)?.with_idempotency_key(key))
}

fn anchor_path(id: &SandboxId) -> String {
    format!("/internal/v1/anchors/{id}")
}

/// The tenancy that the anchor of `id` gives its run.
fn tenancy(cell: &Cell, id: &SandboxId) -> Result<u64, String> {
    let anchor = cell.anchor(&id.to_string())?;
    let tenancy = anchor["tenancy"]
        .as_str()
        .and_then(|text| text.parse().ok());
    tenancy.ok_or_else(|| format!("an anchor without a tenancy: {anchor}"))
}

/// A sandbox whose archive is committed, with a file that a resume must bring back.
fn archived(cell: &Cell) -> Result<SandboxId, String> {
    let client = cell.client(STAYS)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the new sandbox is not usable");
        let pause = model::<PauseRequest>(json!({"retention": "archived"}))?;
        client.pause_sandbox(&id, &pause).await.ctx("a pause")?;
        until_archived(&client, &id, SETTLE).await?;
        Ok(id)
    })
}

/// What holds of a cell after the kill, whatever the point: `runs` sandboxes run, each of them is
/// listed as running, has a guest that answers, and can be ended, after which nothing is left.
fn whole(cell: &Cell, runs: &[SandboxId]) -> Outcome {
    let client = cell.client(STAYS)?;
    cell.block_on(async {
        for id in runs {
            until_running(&client, id, SETTLE).await?;
            let (code, _) = exec(&client, id, &["/bin/sh", "-c", "true"]).await?;
            ensure!(code == 0, "{id} is not usable");
        }
        let listed = client
            .list_sandboxes(&agentrun_sdk::SandboxQuery::default())
            .await
            .ctx("a list")?;
        let running = listed.sandboxes.iter().filter(|s| state(s) == "running");
        let running = running.map(id_of).collect::<Result<Vec<_>, _>>()?;
        ensure!(
            running.len() == cell.live_vmms(),
            "{} sandboxes are listed as running, and {} machines run",
            running.len(),
            cell.live_vmms()
        );
        for id in runs {
            ensure!(running.contains(id), "{id} is not listed");
        }
        for id in &running {
            client.delete_sandbox(id).await.ctx("a delete")?;
        }
        until("nothing is left after the deletes", SETTLE, || {
            cell.live_vmms() == 0
        })
    })
}

fn killed_in_a_create() -> Outcome {
    let (cell, doomed) = cell(2)?;
    // Over a real backend a boot takes long enough to be met on its way.
    let held: Vec<_> = if crate::real::is_real() {
        Vec::new()
    } else {
        let nodes = cell.nodes.iter();
        nodes
            .map(|node| node.host.hold_at("create", Edge::Entry, None))
            .collect::<Result<_, _>>()?
    };
    let request = boot_request()?;
    unanswered(&cell, "create-1", move |client| async move {
        let _ = client.create_sandbox(&request).await;
    })?;
    until("a node makes the sandbox", SETTLE, || {
        cell.live_vmms() > 0 || held.iter().any(|held| held.wait_held(Duration::ZERO))
    })?;
    doomed.kill()?;
    for held in &held {
        held.disarm()?;
        held.release();
    }
    let client = keyed(&cell, "create-1")?;
    let created = cell.block_on(client.create_sandbox(&boot_request()?));
    let id = id_of(&created.ctx("the repeat of the create")?)?;
    // The first attempt may have become a sandbox too, which its tenant sees.
    until("both attempts are over", SETTLE, || cell.live_vmms() >= 1)?;
    ensure!(
        cell.live_vmms() <= 2,
        "{} machines run after one create and its repeat",
        cell.live_vmms()
    );
    whole(&cell, &[id])
}

fn killed_after_a_commit() -> Outcome {
    let (cell, doomed) = cell(1)?;
    let client = cell.client(STAYS)?;
    // The node's calls go through the replica that is killed.
    cell.links[0].to_cell.retarget(doomed.address);
    cell.links[0].to_cell.delay(Duration::ZERO);
    doomed
        .store
        .hold_answer("POST", "/internal/v1/archives/commits");
    let id = cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let pause = model::<PauseRequest>(json!({"retention": "archived"}))?;
        client.pause_sandbox(&id, &pause).await.ctx("a pause")?;
        Ok::<_, String>(id)
    })?;
    let anchor = || cell.anchor(&id.to_string());
    until("the store commits the archive", SETTLE, || {
        anchor().is_ok_and(|anchor| anchor["state"] == "archived")
    })?;
    let committed = anchor()?;
    let tenant = cell.tenant.ok_or("the cell has no tenant")?;
    let held = || {
        let record = cell.nodes[0].sandbox_record(&id.to_string(), tenant.as_str());
        record.map(|record| record.map_or("none".into(), |r| r["state"].to_string()))
    };
    let state = held()?;
    ensure!(
        state == "\"archiving\"",
        "the node holds the sandbox {state} before it heard"
    );
    doomed.kill()?;
    cell.links[0].to_cell.retarget(cell.replicas[STAYS].address);
    until("the node hears of its commit", SETTLE, || {
        held().is_ok_and(|state| state == "\"terminal_local\"")
    })?;
    ensure!(
        anchor()? == committed,
        "the commit sent again wrote the anchor again: {committed}, then {:?}",
        anchor()
    );
    let resumed = cell.block_on(client.resume_sandbox(&id, &ResumeRequest::default()));
    resumed.ctx("the resume of the archive")?;
    whole(&cell, &[id])
}

/// Archives a sandbox and kills the replica that resumes it, once the anchor names the attempt
/// and no node was asked. Answers the sandbox and the tenancy that the attempt had.
fn killed_with_a_pending_restore(
    cell: &Cell,
    doomed: ReplicaProcess,
) -> Result<(SandboxId, u64), String> {
    let id = archived(cell)?;
    let before = tenancy(cell, &id)?;
    doomed.store.hold_answer("PUT", &anchor_path(&id));
    unanswered(cell, "resume-1", move |client| async move {
        let _ = client.resume_sandbox(&id, &ResumeRequest::default()).await;
    })?;
    until("the anchor names the attempt", SETTLE, || {
        cell.anchor(&id.to_string())
            .is_ok_and(|anchor| anchor["state"] == "active" && !anchor["pending"].is_null())
    })?;
    doomed.kill()?;
    ensure!(cell.live_vmms() == 0, "a node was asked before the kill");
    let pending = tenancy(cell, &id)?;
    ensure!(
        pending == before + 1,
        "the attempt has tenancy {pending} after {before}"
    );
    Ok((id, pending))
}

fn killed_before_a_restore() -> Outcome {
    let (cell, doomed) = cell(2)?;
    let (id, pending) = killed_with_a_pending_restore(&cell, doomed)?;
    let client = keyed(&cell, "resume-1")?;
    let deadline = Instant::now() + SETTLE;
    let resumed = loop {
        match cell.block_on(client.resume_sandbox(&id, &ResumeRequest::default())) {
            Ok(resumed) => break resumed,
            Err(error) if Instant::now() > deadline => {
                return Err(format!("no repeat of the resume succeeds: {error}"));
            }
            // It may be told that another attempt is under way.
            Err(error) => {
                let code = code_of(&error);
                ensure!(
                    [
                        "operation_in_progress",
                        "owner_unavailable",
                        "capacity_exhausted"
                    ]
                    .contains(&code.as_str()),
                    "the repeat of the resume is answered {code}"
                );
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    };
    ensure!(
        state(&resumed) == "running",
        "the resume answers `{}`",
        state(&resumed)
    );
    let run = tenancy(&cell, &id)?;
    ensure!(
        (pending..=pending + 1).contains(&run),
        "the run has tenancy {run} after an attempt of {pending}"
    );
    ensure!(
        cell.live_vmms() == 1,
        "{} machines run after the resume",
        cell.live_vmms()
    );
    whole(&cell, &[id])
}

fn killed_before_a_restore_and_forgotten() -> Outcome {
    let (cell, doomed) = cell(2)?;
    let (id, _) = killed_with_a_pending_restore(&cell, doomed)?;
    // An attempt may take its time: it is settled once its lease is over.
    until(
        "the anchor names no attempt any more",
        Duration::from_secs(150),
        || {
            cell.anchor(&id.to_string())
                .is_ok_and(|anchor| anchor["pending"].is_null())
        },
    )?;
    let anchor = cell.anchor(&id.to_string())?;
    let runs = usize::from(anchor["state"] == "active");
    ensure!(
        cell.live_vmms() == runs,
        "{} machines run beside the anchor {anchor}",
        cell.live_vmms()
    );
    let client = cell.client(STAYS)?;
    if runs == 0 {
        let resumed = cell.block_on(client.resume_sandbox(&id, &ResumeRequest::default()));
        resumed.ctx("a resume of the settled sandbox")?;
    }
    whole(&cell, &[id])
}

fn killed_before_a_tombstone() -> Outcome {
    let (cell, doomed) = cell(2)?;
    let client = cell.client(STAYS)?;
    // Only a sandbox that moved has an anchor that outlives its run.
    let id = archived(&cell)?;
    let resumed = cell.block_on(client.resume_sandbox(&id, &ResumeRequest::default()));
    resumed.ctx("the resume")?;
    until("the resume is confirmed", SETTLE, || {
        cell.anchor(&id.to_string())
            .is_ok_and(|anchor| anchor["pending"].is_null())
    })?;
    doomed.store.hold_write("PUT", &anchor_path(&id));
    unanswered(&cell, "kill-1", move |client| async move {
        let _ = client.delete_sandbox(&id).await;
    })?;
    until("the tombstone is on its way", SETTLE, || {
        doomed.store.holds() > 0
    })?;
    doomed.kill()?;
    let anchor = cell.anchor(&id.to_string())?;
    ensure!(
        anchor["state"] == "active",
        "a tombstone that never arrived is there: {anchor}"
    );
    cell.block_on(keyed(&cell, "kill-1")?.delete_sandbox(&id))
        .ctx("the repeat of the kill")?;
    until("the tombstone is written", SETTLE, || {
        cell.anchor(&id.to_string())
            .is_ok_and(|anchor| anchor["state"] == "deleted")
    })?;
    match cell.block_on(client.resume_sandbox(&id, &ResumeRequest::default())) {
        Err(error) if code_of(&error) == "gone" => {}
        other => return Err(format!("a resume after the kill answers {other:?}")),
    }
    until("no machine is left", SETTLE, || cell.live_vmms() == 0)?;
    whole(&cell, &[])
}
