//! R2: the managed cell. Each scenario composes a cell of its own (the store, API server
//! replicas, the admin worker and managed nodes) and drives it through the SDK.

use std::collections::BTreeSet;
use std::time::Duration;

use agentrun_sdk::data_plane::{SessionEvent, SessionRequest};
use agentrun_sdk::models::{
    CreateSandboxRequest, ForkRequest, PauseRequest, ResizeRequest, ResumeRequest, RollbackRequest,
    SnapshotRequest,
};
use agentrun_sdk::{Client, PauseOutcome, SandboxId, SnapshotOutcome};
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::runner::{Outcome, Scenario};
use crate::steps::{
    Ctx, code_of, create_running, exec, id_of, model, resizable_request, round_trip, state,
    until_running, until_state,
};

const SETTLE: Duration = Duration::from_secs(40);

/// The R2 scenarios.
pub fn catalog() -> Vec<Scenario> {
    vec![
        Scenario::run("r2.e2b.sdk", "R2", "The pinned E2B SDK creates, lists, runs and kills through the facade of a cell", e2b_sdk),
        Scenario::run("r2.startup.recorded", "R2", "A startup checkpoint prepared through the cell publishes the order its recorder read its memory in, and a startup restore runs", startup_recorded).within(Duration::from_secs(420)),
        Scenario::run("r2.startup.read-ahead", "R2", "A startup checkpoint's image, linked once its publication encodes its chain, is mapped by its node's restores, which read its recorded first reads ahead", startup_read_ahead).within(Duration::from_secs(420)),
        Scenario::run("r2.startup.distributed", "R2", "A template distributed full with a flat memory image and, by default, a flat disk: the node that did not build its startup checkpoint lays it out, fills its memory chain whole, decodes it, fills its disk chain and lays the disk out, reports it ready, and its restore maps the image over the laid-out disk", startup_distributed).within(Duration::from_secs(600)),
        Scenario::run("r2.startup.hot", "R2", "A template distributed hot: the node that did not build its startup checkpoint warms its memory playback plan into the sparse cache, holds it in its ledger of hot entries, and a startup restore runs there", startup_hot).within(Duration::from_secs(600)),
        Scenario::run("r2.discovery.peer", "R2", "Peer discovery with no seed: the node that built a startup checkpoint states it in its provider inventory, the other node's first reads of it post an interest the cell answers with that node, and its later fills read that node", discovery_peer).within(Duration::from_secs(600)),
        Scenario::run("r2.fork.peer", "R2", "A running guest with 256 MiB of seeded memory forked 16 times over two nodes, the second joined after the source ran: every child reads every block right, more than half of them from the source's node, and a second fork follows", crate::forkpeer::peers_on).within(Duration::from_secs(900)),
        Scenario::run("r2.fork.peers-off", "R2", "The same fork in a cell whose nodes serve no peer: every child is as correct, all of it read from the origin", crate::forkpeer::peers_off).within(Duration::from_secs(900)),
        Scenario::run("r2.fork.peer-refused", "R2", "The same fork with a peer listener that admits another key: every child is as correct, and the check of the peers' bytes fails", crate::forkpeer::peer_refused).within(Duration::from_secs(900)),
        Scenario::run("r2.hydration.running", "R2", "A startup restore on the node that did not build the checkpoint runs over the remote process's devices, and that node fills the running memory and disk chains whole into its hydration store; the guest runs on over the devices when the remote process restarts", hydration_running).within(Duration::from_secs(600)),
        Scenario::run("r2.warm-stock.frozen-takes", "R2", "Takes of frozen stock under a burst", warm_frozen),
        Scenario::run("r2.archive.disks-live-mounts", "R2", "An application booted over archived disks starts with its live mounts", crate::livemounts::archived_disks)
            .within(Duration::from_secs(600)),
        Scenario::run("r2.warm-stock.live-mounts", "R2", "A take with live mounts", crate::livemounts::warm_take)
            .within(Duration::from_secs(300)),
        Scenario::run("r2.live-mounts.mapped-pages", "R2", "What a program stored through a mapping of a live mount's file is in the store when its pause answers", crate::mountruns::mapped_pages)
            .within(Duration::from_secs(600)),
        Scenario::run("r2.live-mounts.server-killed", "R2", "Two guests that write one volume go on, and lose nothing, when the mount server is killed under them", crate::mountruns::server_killed)
            .within(Duration::from_secs(300)),
        Scenario::run("r2.live-mounts.startup-and-idle", "R2", "Two restores of a startup checkpoint share one volume's server, and an idle pause leaves its volume and comes back to it", crate::mountruns::startup_and_idle)
            .within(Duration::from_secs(600)),
        Scenario::run("r2.live-mounts.first-mount", "R2", "What a live mount adds to a restore of a startup checkpoint, one guest at a time", crate::mountruns::first_mount)
            .within(Duration::from_secs(300)),
        Scenario::run("r2.live-mounts.move", "R2", "A sandbox with two live mounts moves, is archived and resumes, and each volume holds every change", crate::mountruns::moved)
            .within(Duration::from_secs(600)),
        Scenario::run("r2.toolkits", "R2", "Toolkits published from an HTTPS server, mounted by a boot and by a take, exported while the guest runs, and kept over a pause", crate::toolkits::toolkits)
            .within(Duration::from_secs(900)),
        Scenario::run("r2.cell-lifecycle.boot", "R2", "A create placed on one of three nodes through either of two replicas", cell_boot),
        Scenario::run("r2.cell-lifecycle.exec", "R2", "Exec through the cell's data plane", cell_exec),
        Scenario::run("r2.cell-lifecycle.file-transfer", "R2", "Upload and download through the cell's data plane", cell_files),
        Scenario::run("r2.cell-lifecycle.pty", "R2", "A PTY session through the cell's data plane", cell_pty),
        Scenario::run("r2.cell-lifecycle.pause-resume-memory", "R2", "A memory pause and a resume through the cell", cell_pause_memory),
        Scenario::run("r2.cell-lifecycle.pause-resume-filesystem", "R2", "A filesystem-only pause and resume through the cell", cell_pause_filesystem),
        Scenario::run("r2.cell-lifecycle.snapshot", "R2", "A snapshot through the cell", cell_snapshot),
        Scenario::run("r2.cell-lifecycle.fork-8", "R2", "A fork of 8 through the cell", cell_fork),
        Scenario::run("r2.cell-lifecycle.rollback", "R2", "A rollback through the cell", cell_rollback),
        Scenario::run("r2.cell-lifecycle.resize", "R2", "A resize through the cell", cell_resize),
        Scenario::run("r2.cell-lifecycle.kill", "R2", "A kill through the cell, read from the other replica", cell_kill),
        Scenario::run("r2.store-outage", "R2", "With the store down creates go on and store writes fail retryably; the cell converges after", store_outage),
        Scenario::run("r2.redis-loss", "R2", "With Redis lost, ownership, termination and authorization are unchanged", redis_loss),
        Scenario::run("r2.replica-loss", "R2", "A replica killed mid-burst: every answered create usable, every dead replica's attempt listed and deletable", replica_loss).within(Duration::from_secs(300)),
        Scenario::run("r2.cold-restores", "R2", "Restores of published checkpoints on nodes that hold nothing, from the origin and a peer, in five bursts", crate::cold::cold_restores).within(Duration::from_secs(5400)),
        Scenario::run("r2.churn", "R2", "A cell holds a population that turns over, with pauses, archives, forks, callers that leave and a replica that restarts: nothing it keeps grows, and it ends as it began", crate::churn::churn).within(crate::churn::bound()).apart(),
        Scenario::run("r2.encode-crash", "R2", "A crash at each step of the selected-result protocol installs exactly one chain", encode_crash),
        Scenario::run("r2.published-trees", "R2", "A changed sandbox published as the next version, four times over: a boot of each version shows every path as its publisher's kernel showed it", crate::published::published_trees).within(Duration::from_secs(1200)),
        Scenario::run("r2.archived-resume-replay", "R2", "An exact replay of a completed archived resume answers its result", archived_resume_replay),
    ]
}

fn cell(nodes: usize, replicas: usize) -> Result<Cell, String> {
    Cell::new(&CellSetup {
        nodes,
        replicas,
        ..CellSetup::default()
    })
}

/// The cell of every lifecycle scenario: three nodes, two replicas.
fn lifecycle_cell() -> Result<Cell, String> {
    cell(3, 2)
}

/// The E2B SDK release that the verification script builds an environment for, and what it needs.
pub(crate) const E2B_SDK_PINS: &str =
    include_str!("../../../../control-plane/e2b/conformance/requirements.txt");

fn e2b_sdk_version() -> Option<&'static str> {
    let line = E2B_SDK_PINS
        .lines()
        .find_map(|line| line.strip_prefix("e2b=="))?;
    line.split_whitespace().next()
}

/// What a scenario that needs the SDK says without one.
pub(crate) const NO_E2B_SDK: &str = "no pinned E2B SDK: set AGENTRUN_E2B_SDK_PYTHON to its environment's interpreter, or build it with the verification script's e2b-conformance gate (it looks under AGENTRUN_E2B_SDK_CACHE, XDG_CACHE_HOME or ~/.cache)";

/// What a scenario that needs the JavaScript SDK says without one.
pub(crate) const NO_E2B_JAVASCRIPT_SDK: &str = "no pinned E2B JavaScript SDK: set AGENTRUN_E2B_SDK_JS to the directory whose node_modules holds it (npm ci --ignore-scripts in a copy of the suite's js directory)";

/// The directory whose `node_modules` holds the pinned JavaScript SDK.
pub(crate) fn e2b_sdk_javascript() -> Option<std::path::PathBuf> {
    let named = std::env::var_os("AGENTRUN_E2B_SDK_JS").filter(|value| !value.is_empty())?;
    Some(named.into())
}

/// The pinned SDK's interpreter: the one named by `AGENTRUN_E2B_SDK_PYTHON`, else the environment
/// the verification script builds, found where it builds it (`AGENTRUN_E2B_SDK_CACHE`, else
/// `XDG_CACHE_HOME/agentrun/e2b-sdk`, else `~/.cache/agentrun/e2b-sdk`), so a host whose cache
/// was moved still finds it.
pub(crate) fn e2b_sdk_python() -> Option<std::path::PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(python) = set("AGENTRUN_E2B_SDK_PYTHON") {
        return Some(python.into());
    }
    let base = match set("AGENTRUN_E2B_SDK_CACHE") {
        Some(base) => std::path::PathBuf::from(base),
        None => set("XDG_CACHE_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| set("HOME").map(|home| std::path::Path::new(&home).join(".cache")))?
            .join("agentrun")
            .join("e2b-sdk"),
    };
    let python = base
        .join(e2b_sdk_version()?)
        .join("venv")
        .join("bin")
        .join("python");
    python.exists().then_some(python)
}

fn e2b_sdk() -> Outcome {
    let Some(python) = e2b_sdk_python() else {
        return Err(NO_E2B_SDK.to_owned());
    };
    let cell = cell(1, 1)?;
    // The facade starts only a registered template whose start runs the SDK daemon, on the
    // tools release's image that names its version.
    cell.register_envd_template("base")?;
    let script = cell.root.join("e2b_flow.py");
    std::fs::write(&script, E2B_FLOW).ctx("write the E2B flow")?;
    let output = std::process::Command::new(python)
        .arg("-I")
        .arg(&script)
        .env("E2B_API_KEY", crate::cell::E2B_KEY)
        .env(
            "E2B_API_URL",
            format!("http://{}/e2b", cell.replicas[0].address),
        )
        .env("E2B_DOMAIN", "sdk.acceptance.test")
        .output()
        .ctx("run the E2B SDK")?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    ensure!(
        output.status.success(),
        "the E2B flow failed: {}",
        text.lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ")
    );
    Ok(())
}

/// A startup checkpoint of a registered template prepared through the cell: built, sealed,
/// published and readied; a create restores the checkpoint and runs a command. Over a real
/// backend the build's recorder restores it over a memory device and its publication's memory
/// chain names the pages that restore read first, in order; the build's node is then drained, so
/// the create restores the published checkpoint on the other node, which does not hold the
/// template: it pulls the template's images and tools first, and restores over a memory device
/// that plays that order back.
fn startup_recorded() -> Outcome {
    let cell = cell(2, 1)?;
    let (client, template) = prepare_startup(&cell, "base")?;
    startup_recorded_over(&cell, &client, &template)
}

/// A startup checkpoint prepared through a cell of one node, then restored there. Over a real
/// backend the build's publication made a chain of the checkpoint's own image, its recorded first
/// reads as its order, and linked that image as a flat memory image: the restore maps it, and the
/// driver asks the recorded first reads of the page cache ahead.
fn startup_read_ahead() -> Outcome {
    let cell = cell(1, 1)?;
    let (client, template) = prepare_startup(&cell, "base")?;
    let node = &cell.nodes[0];
    if crate::real::is_real() {
        crate::node::until(
            "the build's node links the checkpoint's image as a flat memory image",
            Duration::from_secs(30),
            || node.control_log_holds("a checkpoint's image is linked as a flat memory image"),
        )?;
    }
    cell.block_on(async {
        let request: CreateSandboxRequest = model(json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
        }}))?;
        let created = client
            .create_sandbox(&request)
            .await
            .ctx("a startup restore over the linked image")?;
        let id = id_of(&created)?;
        let (code, out) = exec(&client, &id, &["/bin/echo", "mapped"]).await?;
        ensure!(
            code == 0 && out == "mapped\n",
            "echo answered {code} {out:?}"
        );
        Ok::<_, String>(())
    })?;
    if !crate::real::is_real() {
        return Ok(());
    }
    let asked = || node.log_lines("control", "an image's first reads are asked ahead");
    crate::node::until(
        "the restore reads the image's recorded first reads ahead",
        Duration::from_secs(30),
        || {
            asked()
                .iter()
                .any(|line| !line.contains("steps=0") && !line.contains("bytes=0"))
        },
    )
    .map_err(|error| format!("{error}; the node's read-aheads: {:?}", asked()))
}

/// Every closure under `root` a restore or a settle fetched: its directory and its served
/// record's text, where it serves anything.
fn fetched_closures(root: &std::path::Path) -> Vec<(std::path::PathBuf, Option<String>)> {
    let mut found = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with("remote-") {
                let served = std::fs::read_to_string(path.join("served.json")).ok();
                found.push((path, served));
            } else {
                dirs.push(path);
            }
        }
    }
    found
}

/// A template distributed `full` with `flat_memory` on a cell of two nodes, which asks a flat
/// disk by default: on real hardware the node that did not build its startup checkpoint lays it
/// out, fills its memory chain whole into its hydration store and decodes it, fills its disk
/// chain whole, fetches the closure and lays the disk out of it, then reports the checkpoint
/// ready, and pulls the template whole ahead (its first registration pushed it `hot`, held at
/// its head; raised to `full`, it is wanted again);
/// with the builder drained, a startup restore lands there over the laid-out disk, no root
/// served, and reads the decoded image's first reads ahead.
fn startup_distributed() -> Outcome {
    let cell = cell(2, 1)?;
    let (client, template) = prepare_startup(&cell, "base")?;
    cell.block_on(async {
        let request: agentrun_sdk::models::TemplateDistributionRequest =
            model(json!({"level": "full", "flat_memory": true}))?;
        client
            .set_template_distribution(&template, &request)
            .await
            .ctx("distribute the template full")?;
        Ok::<_, String>(())
    })?;
    let restorer = if crate::real::is_real() {
        let built = cell
            .nodes
            .iter()
            .position(|node| {
                node.control_log_holds("a startup checkpoint's first reads are recorded")
            })
            .ok_or("no node logged the build's recorded reads")?;
        let other = &cell.nodes[1 - built];
        let lines = |what: &str| other.log_lines("control", what);
        for (what, wanted, within) in [
            (
                "lays the pushed startup checkpoint out",
                "a pushed startup checkpoint is laid out",
                120,
            ),
            ("fills its memory chain", "a hydration fill ended", 180),
            (
                "decodes its memory chain into a flat image",
                "a flat memory image is built",
                180,
            ),
        ] {
            crate::node::until(
                &format!("the node that did not build the checkpoint {what}"),
                Duration::from_secs(within),
                || !lines(wanted).is_empty(),
            )
            .map_err(|error| {
                format!(
                    "{error}; its lay-outs: {:?}; its declines: {:?}; its fills: {:?}",
                    lines("a pushed startup checkpoint"),
                    lines("is declined"),
                    lines("a hydration fill"),
                )
            })?;
        }
        // Its disk job follows. The chain is small enough that its document carries every
        // bootstrap extent inline, so it has no head job to warm.
        crate::node::until(
            "the node that did not build the checkpoint fills its disk chain whole",
            Duration::from_secs(180),
            || {
                lines("a hydration fill ended").iter().any(|line| {
                    line.contains("key=rootfs-sha256:") && line.contains("unfinished=0")
                })
            },
        )
        .map_err(|error| format!("{error}; its fills: {:?}", lines("a hydration fill")))?;
        eprintln!("the fills: {:?}", lines("a hydration fill ended"));
        // With its layers held whole, a settle fetches the closure the node does not hold yet
        // and lays the disk out of them; both asked flat forms are then settled: it is ready.
        let laid = || lines("a served disk is laid out");
        crate::node::until(
            "the node that did not build the checkpoint lays its disk out",
            Duration::from_secs(90),
            || laid().iter().any(|line| line.contains("fetched=true")),
        )
        .map_err(|error| {
            format!(
                "{error}; its settles: {:?} {:?}",
                laid(),
                lines("a served disk was not laid out")
            )
        })?;
        crate::node::until(
            "the node that did not build the checkpoint reports it ready",
            Duration::from_secs(60),
            || !lines("a pushed startup checkpoint is ready").is_empty(),
        )?;
        eprintln!("its lay-outs of a served disk: {:?}", laid());
        // Its metrics count the fills and the held checkpoint.
        let metrics = other.metrics()?;
        let value = |series: &str| metrics.value(series);
        let (filled, ready) = (
            value("agentrun_hydration_filled_bytes_total"),
            value("agentrun_startup_fill_checkpoints{state=\"ready\"}"),
        );
        ensure!(
            filled.is_some_and(|bytes| bytes > 0.0) && ready.is_some_and(|count| count >= 1.0),
            "the node's metrics count no fill or no ready checkpoint: filled {filled:?} ready {ready:?}"
        );
        eprintln!("its metrics: filled bytes {filled:?}, ready checkpoints {ready:?}");
        // The distribution owner pulled the pushed template whole ahead of any create of it: its
        // first registration pushed it `hot`, which holds it at its head, and the `full` push
        // made it wanted again.
        let pulled = || lines("a pushed template's pull ended");
        crate::node::until(
            "the node that did not build the checkpoint pulls the pushed template whole",
            Duration::from_secs(120),
            || {
                pulled()
                    .iter()
                    .any(|line| line.contains("level=Full") && line.contains("end=Held"))
            },
        )
        .map_err(|error| {
            format!(
                "{error}; its pulls: {:?} {:?}",
                pulled(),
                lines("a pushed template's pull failed")
            )
        })?;
        eprintln!("its template pulls: {:?}", pulled());
        let name = &cell.nodes[built].setup.name;
        let answer = crate::rest::evacuate(&cell, name, 30)?;
        ensure!(
            answer.status < 300,
            "the evacuation of {name} is refused: {} {}",
            answer.status,
            answer.body
        );
        Some(1 - built)
    } else {
        None
    };
    cell.block_on(async {
        let request: CreateSandboxRequest = model(json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
        }}))?;
        let created = client
            .create_sandbox(&request)
            .await
            .ctx("a startup restore on the node that did not build the checkpoint")?;
        let id = id_of(&created)?;
        let (code, out) = exec(&client, &id, &["/bin/echo", "decoded"]).await?;
        ensure!(
            code == 0 && out == "decoded\n",
            "echo answered {code} {out:?}"
        );
        Ok::<_, String>(())
    })?;
    let Some(restorer) = restorer else {
        return Ok(());
    };
    let node = &cell.nodes[restorer];
    // The restore took the closure the settle laid out: it serves no disk.
    let closures = fetched_closures(&node.root);
    ensure!(
        !closures.is_empty(),
        "the restorer holds no fetched closure"
    );
    ensure!(
        closures.iter().all(|(_, served)| served
            .as_ref()
            .is_none_or(|text| !text.contains("\"disks\""))),
        "a fetched closure still serves its disk: {closures:?}"
    );
    let asked = || node.log_lines("control", "an image's first reads are asked ahead");
    crate::node::until(
        "the restore maps the decoded image and reads its first reads ahead",
        Duration::from_secs(30),
        || {
            asked()
                .iter()
                .any(|line| !line.contains("steps=0") && !line.contains("bytes=0"))
        },
    )
    .map_err(|error| format!("{error}; the node's read-aheads: {:?}", asked()))
}

/// A template distributed `hot` on a cell of two nodes: on real hardware the node that did not
/// build its startup checkpoint holds the template at its head, decoding nothing, lays the
/// checkpoint out and warms its memory chain's playback plan into the sparse cache, cut at
/// `hydration.hot_memory_cap_bytes`; its metrics count the hot entries; with the builder drained, a
/// startup restore lands there, maps the template's images from served devices and pulls the
/// template in the background.
fn startup_hot() -> Outcome {
    let cell = cell(2, 1)?;
    let (client, template) = prepare_startup(&cell, "base")?;
    cell.block_on(async {
        let request: agentrun_sdk::models::TemplateDistributionRequest =
            model(json!({"level": "hot"}))?;
        client
            .set_template_distribution(&template, &request)
            .await
            .ctx("distribute the template hot")?;
        Ok::<_, String>(())
    })?;
    let restorer = if crate::real::is_real() {
        let built = cell
            .nodes
            .iter()
            .position(|node| {
                node.control_log_holds("a startup checkpoint's first reads are recorded")
            })
            .ok_or("no node logged the build's recorded reads")?;
        let other = &cell.nodes[1 - built];
        let lines = |what: &str| other.log_lines("control", what);
        // The distribution owner holds the pushed template at its head: nothing is decoded.
        crate::node::until(
            "the node that did not build the checkpoint holds the pushed template at its head",
            Duration::from_secs(120),
            || !lines("a pushed template is held at its head").is_empty(),
        )
        .map_err(|error| {
            format!(
                "{error}; its pulls: {:?} {:?}",
                lines("a pushed template's pull ended"),
                lines("a pushed template's pull failed")
            )
        })?;
        eprintln!(
            "its template pulls: {:?}",
            lines("a pushed template's pull ended")
        );
        let warmed = |prefix: &str| {
            lines("a hot fill ended").into_iter().any(|line| {
                line.contains(&format!("key=\"{prefix}-sha256:"))
                    && !line.contains("ranges=0")
                    && !line.contains("fetched_bytes=0 ")
            })
        };
        // The memory chain's prefetch list is the pages the build's recorder read first: its hot
        // fill warms them. A startup checkpoint's writable disk carries no recorded order, so
        // nothing is asked of its disk chain's hot fill.
        crate::node::until(
            "the node that did not build the checkpoint warms its memory chain's recorded order hot",
            Duration::from_secs(240),
            || warmed("hot-memory"),
        )
        .map_err(|error| {
            format!(
                "{error}; its lay-outs: {:?}; its hot fills: {:?}; its fills: {:?}",
                lines("a pushed startup checkpoint"),
                lines("a hot fill"),
                lines("a hydration fill"),
            )
        })?;
        eprintln!("its hot fills: {:?}", lines("a hot fill ended"));
        let metrics = other.metrics()?;
        let value = |series: &str| metrics.value(series);
        let (entries, held, budget) = (
            value("agentrun_hot_entries"),
            value("agentrun_hot_held_bytes"),
            value("agentrun_hot_budget_bytes"),
        );
        ensure!(
            entries.is_some_and(|count| count >= 1.0)
                && held.is_some_and(|bytes| bytes > 0.0)
                && budget.is_some_and(|bytes| bytes > 0.0),
            "the node's metrics count no hot entry: entries {entries:?} held {held:?} budget {budget:?}"
        );
        eprintln!("its hot metrics: entries {entries:?}, held bytes {held:?}, budget {budget:?}");
        // No flat form is heeded at `hot`: the held checkpoint is ready at once.
        ensure!(
            !lines("a pushed startup checkpoint is ready").is_empty(),
            "the held checkpoint is not reported ready"
        );
        // The cell counts both nodes among the template's hot holders, from the holdings they
        // report: the one that built the checkpoint holds it whole. A tenant reads how many
        // nodes hold it, never which.
        let last = std::cell::RefCell::new(serde_json::Value::Null);
        crate::node::until(
            "the cell counts both nodes as holding the template hot",
            Duration::from_secs(60),
            || {
                let answer = cell.block_on(async {
                    let answer = client
                        .get_template_distribution(&template)
                        .await
                        .ctx("read the template's distribution")?;
                    serde_json::to_value(&answer).map_err(|error| error.to_string())
                });
                let Ok(answer) = answer else {
                    return false;
                };
                let holds = answer["holders"].as_array().is_some_and(|holders| {
                    holders
                        .iter()
                        .any(|holders| holders["level"] == "hot" && holders["nodes"] == 2)
                });
                *last.borrow_mut() = answer;
                holds
            },
        )
        .map_err(|error| format!("{error}; the last distribution: {}", last.borrow()))?;
        eprintln!("the distribution: {}", last.borrow());
        let name = &cell.nodes[built].setup.name;
        let answer = crate::rest::evacuate(&cell, name, 30)?;
        ensure!(
            answer.status < 300,
            "the evacuation of {name} is refused: {} {}",
            answer.status,
            answer.body
        );
        Some(1 - built)
    } else {
        None
    };
    cell.block_on(async {
        let request: CreateSandboxRequest = model(json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
        }}))?;
        let created = client
            .create_sandbox(&request)
            .await
            .ctx("a startup restore on the node that did not build the checkpoint")?;
        let id = id_of(&created)?;
        let (code, out) = exec(&client, &id, &["/bin/echo", "hot"]).await?;
        ensure!(code == 0 && out == "hot\n", "echo answered {code} {out:?}");
        Ok::<_, String>(())
    })?;
    if let Some(restorer) = restorer {
        let node = &cell.nodes[restorer];
        let prefaults = node.log_lines("remote", "a memory device's prefault");
        eprintln!("the restore's prefaults: {prefaults:?}");
        // The template held at its head: the restore mapped its images from served devices and
        // pulls it whole in the background.
        let background = || {
            node.log_lines(
                "control",
                "a template a restore maps from served devices is pulled in the background",
            )
        };
        crate::node::until(
            "the restore's template is pulled in the background",
            Duration::from_secs(120),
            || !background().is_empty(),
        )
        .map_err(|error| {
            format!(
                "{error}; its background pulls: {:?}",
                node.log_lines(
                    "control",
                    "a template a restore maps from served devices was not pulled"
                )
            )
        })?;
        eprintln!("its background pulls: {:?}", background());
    }
    Ok(())
}

fn hydration_running() -> Outcome {
    // A store budget of one byte: a running guest's chains fill beyond it, and once the guest
    // ends the sweep gives them up.
    let mut cell = Cell::new(&CellSetup {
        nodes: 2,
        node: "\n[hydration]\nmax_bytes = 1\n".to_owned(),
        ..CellSetup::default()
    })?;
    let (client, template) = prepare_startup(&cell, "base")?;
    // On real hardware the node that built the checkpoint is drained, so the restore runs on
    // the other node, over the memory device of the published chain.
    let restorer = if crate::real::is_real() {
        let built = cell
            .nodes
            .iter()
            .position(|node| {
                node.control_log_holds("a startup checkpoint's first reads are recorded")
            })
            .ok_or("no node logged the build's recorded reads")?;
        let name = &cell.nodes[built].setup.name;
        let answer = crate::rest::evacuate(&cell, name, 30)?;
        ensure!(
            answer.status < 300,
            "the evacuation of {name} is refused: {} {}",
            answer.status,
            answer.body
        );
        Some(1 - built)
    } else {
        None
    };
    let id = cell.block_on(async {
        let request: CreateSandboxRequest = model(json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
        }}))?;
        let created = client
            .create_sandbox(&request)
            .await
            .ctx("a startup restore on the node that did not build the checkpoint")?;
        let id = id_of(&created)?;
        let (code, out) = exec(&client, &id, &["/bin/echo", "served"]).await?;
        ensure!(
            code == 0 && out == "served\n",
            "echo answered {code} {out:?}"
        );
        Ok::<_, String>(id)
    })?;
    let Some(restorer) = restorer else {
        return Ok(());
    };
    let node = &cell.nodes[restorer];
    let fills = || node.log_lines("control", "a hydration fill ended");
    let of = |prefix: &str| {
        fills()
            .into_iter()
            .filter(|line| line.contains(prefix) && !line.contains("-head-"))
            .collect::<Vec<_>>()
    };
    for (what, prefix) in [
        ("memory chain", "key=memory-"),
        ("disk chain", "key=rootfs-"),
    ] {
        crate::node::until(
            &format!("the node fills the running guest's {what} whole"),
            Duration::from_secs(180),
            || of(prefix).iter().any(|line| line.contains("unfinished=0")),
        )
        .map_err(|error| format!("{error}; its fills: {:?}", fills()))?;
        eprintln!("the running {what}'s fills: {:?}", of(prefix));
    }
    // The guest's memory and disk stay on the devices: the next process of the same data takes
    // them over under the running guest and serves its reads.
    cell.block_on(crate::r1::root_is_read_over_the_ring(node, &client, &id, 0))?;
    crate::r1::restart_remote(&mut cell.nodes[restorer])?;
    let node = &cell.nodes[restorer];
    cell.block_on(crate::r1::root_is_read_over_the_ring(
        node, &client, &id, 64,
    ))
    .map_err(|error| format!("after the remote process restarted: {error}"))?;
    // The guest ends: nothing keeps its objects, and a sweep gives them up to the budget.
    cell.block_on(async { client.delete_sandbox(&id).await.ctx("kill") })?;
    let swept = || node.log_lines("control", "the hydration store is swept to its budget");
    crate::node::until(
        "the node sweeps the ended guest's chains out of its hydration store",
        Duration::from_secs(150),
        || !swept().is_empty(),
    )?;
    eprintln!("the sweep: {:?}", swept());
    Ok(())
}

fn discovery_peer() -> Outcome {
    // A fill is a background read: it leads with a known holder only where the node says so.
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        node: "\n[remote_read]\nbackground_peer_first = true\n".to_owned(),
        ..CellSetup::default()
    })?;
    let (client, template) = prepare_startup(&cell, "base")?;
    let distribute = |level: &str| {
        cell.block_on(async {
            let request: agentrun_sdk::models::TemplateDistributionRequest =
                model(json!({ "level": level }))?;
            client
                .set_template_distribution(&template, &request)
                .await
                .ctx("distribute the template")?;
            Ok::<_, String>(())
        })
    };
    // The simulated backend's nodes run no remote process: nothing reads a peer.
    if !crate::real::is_real() {
        return distribute("hot");
    }
    let built = cell
        .nodes
        .iter()
        .position(|node| node.control_log_holds("a startup checkpoint's first reads are recorded"))
        .ok_or("no node logged the build's recorded reads")?;
    let (builder, reader) = (&cell.nodes[built], &cell.nodes[1 - built]);
    // Hot first: the reader's hot fill warms the memory chain's recorded order from the origin.
    // Its first read of the checkpoint finds no holder and posts an interest, which the cell
    // answers with the builder.
    distribute("hot")?;
    let hot = || reader.log_lines("control", "a hot fill ended");
    crate::node::until(
        "the reader warms the checkpoint's memory chain's recorded order hot",
        Duration::from_secs(240),
        || {
            hot().iter().any(|line| {
                line.contains("key=\"hot-memory-sha256:")
                    && !line.contains("ranges=0")
                    && !line.contains("fetched_bytes=0 ")
            })
        },
    )
    .map_err(|error| format!("{error}; its hot fills: {:?}", hot()))?;
    // The holder the reader is hinted is the builder's endpoint.
    let endpoint = std::fs::read_to_string(builder.root.join("run/remote.peer-endpoint.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|record| record["endpoint"].as_str().map(str::to_owned))
        .ok_or("the builder states no peer endpoint")?;
    let hints = || std::fs::read_to_string(reader.root.join("run/remote.range-hints.json")).ok();
    let interests =
        || std::fs::read_to_string(reader.root.join("run/remote.range-interests.json")).ok();
    // Each discovery round answers only the interests posted in it: a root's or a document's
    // hint may land a round before the memory manifest's. A hinted digest leaves the interests,
    // so the manifest was hinted once no interest is left that is neither a publication root
    // nor a blob document.
    let manifest_pending = || {
        let Some(record) =
            interests().and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        else {
            return true;
        };
        record["interests"].as_array().is_none_or(|held| {
            held.iter().any(|interest| {
                interest["publication_root"] != json!(true)
                    && interest["blob_document"] != json!(true)
            })
        })
    };
    crate::node::until(
        "the reader is hinted the builder for the checkpoint's memory manifest",
        Duration::from_secs(240),
        || hints().is_some_and(|hints| hints.contains(&endpoint)) && !manifest_pending(),
    )
    .map_err(|error| {
        format!(
            "{error}; the builder {endpoint}; its applied hints: {:?}; its hints: {:?}; its interests: {:?}; the builder's inventory: {:?}",
            reader.log_lines("remote", "the range hints are applied"),
            hints(),
            interests(),
            std::fs::read_to_string(builder.root.join("run/remote.provider-inventory.json")).ok(),
        )
    })?;
    eprintln!(
        "the reader's hints: {:?}",
        reader.log_lines("remote", "the range hints are applied")
    );
    // Full: the reader fills the memory chain whole, reading the builder before the origin.
    distribute("full")?;
    let fills = || reader.log_lines("control", "a hydration fill ended");
    crate::node::until(
        "the reader fills the checkpoint's memory chain whole",
        Duration::from_secs(240),
        || {
            fills().iter().any(|line| {
                line.contains("key=memory-sha256:")
                    && line.contains("unfinished=0")
                    && !line.contains("filled_bytes=0 ")
            })
        },
    )
    .map_err(|error| format!("{error}; its fills: {:?}", fills()))?;
    let served = || builder.log_lines("remote", "a peer is served its first range");
    crate::node::until(
        "the builder serves the reader a range",
        Duration::from_secs(10),
        || !served().is_empty(),
    )
    .map_err(|error| format!("{error}; the reader's fills: {:?}", fills()))?;
    eprintln!("the builder served: {:?}", served());
    Ok(())
}

/// Registers the template `name` and prepares its startup checkpoint through the cell; answers a
/// client of the cell and the template's name.
pub(crate) fn prepare_startup(
    cell: &Cell,
    name: &str,
) -> Result<(agentrun_sdk::Client, agentrun_sdk::TemplateName), String> {
    cell.register_envd_template(name)?;
    prepare_registered(cell, name)
}

/// Prepares the startup checkpoint of the registered template `name`, as [`prepare_startup`].
pub(crate) fn prepare_registered(
    cell: &Cell,
    name: &str,
) -> Result<(agentrun_sdk::Client, agentrun_sdk::TemplateName), String> {
    let tenant = cell.tenant.ok_or("the cell names no tenant `acme`")?;
    let template = agentrun_sdk::TemplateName::new(tenant, name).ctx("template name")?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let request: agentrun_sdk::models::TemplateStartupRequest =
            model(json!({"vcpus": 1, "mem_mib": 512}))?;
        let prepared = client
            .prepare_template_startup(&template, &request)
            .await
            .ctx("prepare the startup checkpoint")?;
        let ended = match client
            .wait_operation(
                &prepared.operation_id,
                Duration::from_secs(1),
                Duration::from_secs(300),
            )
            .await
        {
            Ok(ended) => ended,
            Err(error) => {
                let last = client.get_operation(&prepared.operation_id).await;
                return Err(format!(
                    "the prepare did not end: {error}; it reads {last:?}"
                ));
            }
        };
        ensure!(
            serde_json::to_value(ended.state).ctx("state")? == json!("succeeded"),
            "the prepare ended {:?}: {:?}",
            ended.state,
            ended.error
        );
        Ok(())
    })?;
    Ok((client, template))
}

/// The rest of [`startup_recorded`] over the prepared checkpoint of `template`.
fn startup_recorded_over(
    cell: &Cell,
    client: &agentrun_sdk::Client,
    template: &agentrun_sdk::TemplateName,
) -> Outcome {
    let memories = memory_chains(&cell.root.join("origin").join("objects"))?;
    for (identity, document) in &memories {
        let pages: u64 = document.prefetch.iter().map(|run| run.pages).sum();
        eprintln!(
            "a published memory chain {identity} of {} pages names {} prefetch runs of {pages} pages",
            document.total_pages(),
            document.prefetch.len()
        );
    }
    ensure!(
        !memories.is_empty(),
        "the publication holds no memory chain"
    );
    // The simulated backend serves no memory device: no recorder runs there.
    ensure!(
        !crate::real::is_real()
            || memories
                .iter()
                .any(|(_, document)| !document.prefetch.is_empty()),
        "no published memory chain names a recorded order"
    );
    // A startup checkpoint's writable disk carries no recorded order: its disk chain names none.
    for (identity, document) in disk_chains(&cell.root.join("origin").join("objects"))? {
        let bytes: u64 = document.prefetch.iter().map(|extent| extent.length).sum();
        eprintln!(
            "a published disk chain {identity} of {} bytes over {} layers names {} prefetch ranges of {bytes} bytes",
            document.virtual_size,
            document.lowers.len(),
            document.prefetch.len()
        );
    }
    let restorer = if crate::real::is_real() {
        let built = cell
            .nodes
            .iter()
            .position(|node| {
                node.control_log_holds("a startup checkpoint's first reads are recorded")
            })
            .ok_or("no node logged the build's recorded reads")?;
        // The recorder's memory device recorded the pages its restore read first: the chain it
        // named is published, its prefetch list those pages.
        let lines = cell.nodes[built]
            .log_lines("control", "a startup checkpoint's first reads are recorded");
        let named = lines
            .iter()
            .find_map(|line| {
                let (_, rest) = line.split_once(" chain=")?;
                rest.split_whitespace().next().map(str::to_owned)
            })
            .ok_or_else(|| format!("the recorder named no memory chain: {lines:?}"))?;
        let (_, published) = memories
            .iter()
            .find(|(identity, _)| *identity == named)
            .ok_or_else(|| format!("the recorder's memory chain {named} is not published"))?;
        let pages: u64 = published.prefetch.iter().map(|run| run.pages).sum();
        ensure!(
            !published.prefetch.is_empty() && pages > 0,
            "the recorder's memory chain {named} names {} prefetch runs of {pages} pages",
            published.prefetch.len()
        );
        let name = &cell.nodes[built].setup.name;
        let answer = crate::rest::evacuate(cell, name, 30)?;
        ensure!(
            answer.status < 300,
            "the evacuation of {name} is refused: {} {}",
            answer.status,
            answer.body
        );
        Some(1 - built)
    } else {
        None
    };
    cell.block_on(async {
        let request: CreateSandboxRequest = model(json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
        }}))?;
        let created = client
            .create_sandbox(&request)
            .await
            .ctx("a startup restore")?;
        let id = id_of(&created)?;
        let (code, out) = exec(client, &id, &["/bin/echo", "restored"]).await?;
        ensure!(
            code == 0 && out == "restored\n",
            "echo answered {code} {out:?}"
        );
        Ok::<_, String>(())
    })?;
    let Some(restorer) = restorer else {
        return Ok(());
    };
    let played = |node: &crate::node::Node| {
        node.log_lines("remote", "a memory device's prefault ended")
            .into_iter()
            .chain(node.log_lines("remote", "a memory device's prefault stopped"))
            .collect::<Vec<_>>()
    };
    crate::node::until(
        "the restore's memory device plays the recorded order back",
        Duration::from_secs(60),
        || {
            played(&cell.nodes[restorer])
                .iter()
                .any(|line| line.contains("order=\"recorded\""))
        },
    )
    .map_err(|error| {
        format!(
            "{error}; the restoring node's prefaults: {:?}",
            played(&cell.nodes[restorer])
        )
    })
}

/// The memory chain documents among the objects under `dir`, each with its identity.
fn memory_chains(
    dir: &std::path::Path,
) -> Result<Vec<(String, agentrun_artifact_format::MemoryChainDocument)>, String> {
    chain_documents(dir, |bytes| {
        agentrun_artifact_format::MemoryChainDocument::decode(bytes)
            .ok()
            .map(|document| (document.identity().to_string(), document.document().clone()))
    })
}

/// The disk chain documents among the objects under `dir`, each with its identity.
fn disk_chains(
    dir: &std::path::Path,
) -> Result<Vec<(String, agentrun_artifact_format::DiskChainDocument)>, String> {
    chain_documents(dir, |bytes| {
        agentrun_artifact_format::DiskChainDocument::decode(bytes)
            .ok()
            .map(|document| (document.identity().to_string(), document.document().clone()))
    })
}

/// The objects under `dir` of at most 1 MiB that `decode` reads as a document.
fn chain_documents<T>(
    dir: &std::path::Path,
    decode: impl Fn(&[u8]) -> Option<T>,
) -> Result<Vec<T>, String> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).ctx("list the origin's objects")? {
            let path = entry.ctx("an origin entry")?.path();
            let meta = std::fs::metadata(&path).ctx("an origin object")?;
            if meta.is_dir() {
                pending.push(path);
            } else if meta.len() <= 1 << 20
                && let Ok(bytes) = std::fs::read(&path)
                && let Some(document) = decode(&bytes)
            {
                found.push(document);
            }
        }
    }
    Ok(found)
}

/// The E2B SDK's own client against the facade: create with metadata, list by it, pause, kill
/// twice (the second answers false).
const E2B_FLOW: &str = r#"
from e2b import Sandbox, SandboxQuery

sandbox = Sandbox.create("base", timeout=120, metadata={"suite": "acceptance"})
listed = Sandbox.list(query=SandboxQuery(metadata={"suite": "acceptance"})).next_items()
ids = [s.sandbox_id for s in listed]
assert sandbox.sandbox_id in ids, f"the list does not name {sandbox.sandbox_id}: {ids}"
assert Sandbox.kill(sandbox.sandbox_id) is True, "the first kill"
assert Sandbox.kill(sandbox.sandbox_id) is False, "the second kill"
print("e2b flow: ok")
"#;

fn warm_frozen() -> Outcome {
    // The warm controller's round every 2 s rather than 10: a shortfall is built after two
    // rounds see it, well within the wait below.
    let cell = Cell::new(&CellSetup {
        nodes: 2,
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
    let client = cell.client(0)?;
    let base = cell.registered_base()?;
    cell.block_on(async {
        let request = model(
            json!({"source": {"kind": "boot", "template": base}, "count": 2, "frozen_count": 2}),
        )?;
        client
            .set_warm_profile("frozen-pool", &request)
            .await
            .ctx("set a frozen warm profile")?;
        let deadline = tokio::time::Instant::now() + SETTLE;
        loop {
            let profile = client
                .get_warm_profile("frozen-pool")
                .await
                .ctx("read the profile")?;
            let value = serde_json::to_value(&profile).ctx("profile")?;
            let ready = value["ready"].as_u64().unwrap_or(0);
            if ready >= 2 {
                break;
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "the frozen profile holds {ready} ready stock, not 2: {value}"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let request: CreateSandboxRequest = model(json!({
            "source": {"kind": "boot", "template": base},
            "delivery": {"warm": "prefer"}
        }))?;
        for _ in 0..2 {
            let taken = client.create_sandbox(&request).await.ctx("a take")?;
            let served = serde_json::to_value(taken.served_from).ctx("served_from")?;
            ensure!(served == json!("warm"), "a take was served from {served}");
        }
        Ok(())
    })
}

fn cell_boot() -> Outcome {
    let cell = lifecycle_cell()?;
    let first = cell.client(0)?;
    let second = cell.client(1)?;
    cell.block_on(async {
        let mut placed = BTreeSet::new();
        for client in [&first, &second, &first] {
            let created = create_running(client).await?;
            let id = id_of(&created)?;
            let other = if std::ptr::eq(client, &first) {
                &second
            } else {
                &first
            };
            let read = other
                .get_sandbox(&id)
                .await
                .ctx("get from the other replica")?;
            ensure!(
                state(&read) == "running",
                "the other replica reads `{}`",
                state(&read)
            );
            placed.insert(id.to_string());
        }
        let listed = first
            .list_sandboxes(&agentrun_sdk::SandboxQuery::default())
            .await
            .ctx("list")?;
        for id in &placed {
            ensure!(
                listed.sandboxes.iter().any(|s| &s.sandbox_id == id),
                "the list misses {id}"
            );
        }
        ensure!(
            cell.live_vmms() == 3,
            "{} VMMs run for 3 sandboxes",
            cell.live_vmms()
        );
        let other = cell.client_with(0, crate::cell::GLOBEX_TOKEN)?;
        let id = SandboxId::parse(placed.iter().next().ok_or("no sandbox")?).ctx("id")?;
        match other.get_sandbox(&id).await {
            Err(error) if code_of(&error) == "not_found" => Ok(()),
            other => Err(format!("another tenant reads the sandbox: {other:?}")),
        }
    })
}

fn cell_exec() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(1)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let (code, out) = exec(&client, &id, &["/bin/echo", "cell"]).await?;
        ensure!(code == 0 && out == "cell\n", "echo answered {code} {out:?}");
        Ok(())
    })
}

fn cell_files() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        if crate::real::is_real() {
            // The test root has no home directory of its user.
            exec(&client, &id, &["/bin/mkdir", "-p", "/home/user"]).await?;
        }
        round_trip(&client, &id, "/home/user/cell.bin", &[7u8; 70_000]).await
    })
}

fn cell_pty() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let agent = client.agent(&id).await.ctx("connect")?;
        let mut session = agent
            .open_session(&SessionRequest::pty(["/bin/sh", "-c", "stty size"], 30, 90))
            .await
            .ctx("open a PTY session")?;
        let mut seen = String::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Ok(Some(event))) = tokio::time::timeout_at(deadline, session.next()).await {
            match event {
                SessionEvent::Output { data, .. } => seen.push_str(&String::from_utf8_lossy(&data)),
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
            seen.contains("30 90"),
            "the terminal is not 30 by 90: {seen:?}"
        );
        Ok(())
    })
}

pub(crate) async fn pause(
    client: &Client,
    id: &SandboxId,
    body: serde_json::Value,
) -> Result<String, String> {
    let request: PauseRequest = model(body)?;
    match client.pause_sandbox(id, &request).await.ctx("pause")? {
        PauseOutcome::Paused(sandbox) => Ok(state(&sandbox)),
        PauseOutcome::Archiving(_) => Ok("archiving".to_owned()),
    }
}

fn cell_pause_memory() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(0)?;
    let other = cell.client(1)?;
    cell.block_on(async {
        let created = create_running(&client).await?;
        let id = id_of(&created)?;
        let paused = pause(&client, &id, json!({"retention": "node_local"})).await?;
        ensure!(paused == "paused", "the pause answers `{paused}`");
        let resumed = other
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({}))?)
            .await
            .ctx("resume through the other replica")?;
        ensure!(
            state(&resumed) == "running",
            "the resume answers `{}`",
            state(&resumed)
        );
        ensure!(
            resumed.execution_id != created.execution_id,
            "a resume runs a new execution"
        );
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "the resumed guest's exec answered {code}");
        Ok(())
    })
}

fn cell_pause_filesystem() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let local = json!({"kind": "filesystem_only", "retention": "node_local"});
        let paused = pause(&client, &id, local).await?;
        ensure!(
            paused == "paused",
            "the filesystem pause answers `{paused}`"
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

async fn snapshot(client: &Client, id: &SandboxId) -> Result<String, String> {
    match client
        .snapshot_sandbox(id, &model::<SnapshotRequest>(json!({}))?)
        .await
        .ctx("snapshot")?
    {
        SnapshotOutcome::Sealed(snapshot) => Ok(snapshot.artifact_id),
        SnapshotOutcome::Accepted(operation) => {
            let operation_id = operation.operation_id.clone();
            let done = client
                .wait_operation(
                    &operation_id,
                    Duration::from_millis(200),
                    Duration::from_secs(30),
                )
                .await
                .ctx("wait for the snapshot's operation")?;
            let value = serde_json::to_value(&done).ctx("operation")?;
            ensure!(
                value["state"] == json!("succeeded"),
                "the snapshot's operation ends {}: {}",
                value["state"],
                value["error"]
            );
            value["result"]["artifact_id"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("the snapshot's operation names no artifact: {value}"))
        }
    }
}

fn cell_snapshot() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        snapshot(&client, &id).await?;
        let read = client.get_sandbox(&id).await.ctx("get")?;
        ensure!(
            state(&read) == "running",
            "the source answers `{}`",
            state(&read)
        );
        Ok(())
    })
}

fn cell_fork() -> Outcome {
    // Without publication every child restores on its parent's node: nine sandboxes on one node,
    // which its ledger admits whatever the host's CPUs and the volume of the nodes' directories.
    let cell = Cell::new(&CellSetup {
        nodes: 3,
        replicas: 2,
        node: crate::node::disk_room(),
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let outcome = client
            .fork_sandbox(&id, &model::<ForkRequest>(json!({"count": 8}))?)
            .await
            .ctx("fork of 8")?;
        let children =
            crate::steps::fork_children(&client, outcome, Duration::from_secs(60)).await?;
        ensure!(children.len() == 8, "{} children", children.len());
        for child in &children {
            until_state(&client, child, &["running"], SETTLE).await?;
        }
        Ok(())
    })
}

fn cell_rollback() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(0)?;
    cell.block_on(async {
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

fn cell_resize() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let created = client
            .create_sandbox(&resizable_request()?)
            .await
            .ctx("create resizable")?;
        let id = id_of(&created)?;
        let resized = client
            .resize_sandbox(&id, &model::<ResizeRequest>(json!({"vcpus": 2}))?)
            .await
            .ctx("resize to 2 vCPUs")?;
        ensure!(
            resized.vcpus == 2,
            "the resize answers {} vCPUs",
            resized.vcpus
        );
        Ok(())
    })
}

fn cell_kill() -> Outcome {
    let cell = lifecycle_cell()?;
    let client = cell.client(0)?;
    let other = cell.client(1)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let ended = client.delete_sandbox(&id).await.ctx("kill")?;
        ensure!(
            state(&ended) == "killing",
            "the kill answers `{}`",
            state(&ended)
        );
        match other.get_sandbox(&id).await {
            Err(error) if code_of(&error) == "gone" => {}
            other => {
                return Err(format!(
                    "the other replica's read answers {other:?}, not 410 gone"
                ));
            }
        }
        crate::node::until("the VMM ends", SETTLE, || cell.live_vmms() == 0)
    })
}

fn store_outage() -> Outcome {
    let mut cell = cell(2, 1)?;
    let client = cell.client(0)?;
    let base = cell.registered_base()?;
    let before = cell.block_on(async { id_of(&create_running(&client).await?) })?;
    cell.store.stop();
    let during = cell.block_on(async {
        let created = create_running(&client)
            .await
            .map_err(|e| format!("a create with the store down: {e}"))?;
        // A store write fails retryably.
        let request = model(json!({"source": {"kind": "boot", "template": base}, "count": 1}))?;
        match client.set_warm_profile("outage", &request).await {
            Ok(_) => return Err("a store write succeeded with the store down".to_owned()),
            Err(error) => ensure!(
                error.body().is_none_or(|body| body.retryable),
                "a store write with the store down is not retryable: {error}"
            ),
        }
        id_of(&created)
    })?;
    let runtime_store = &mut cell.store;
    runtime_store.start(&cell.runtime)?;
    cell.block_on(async {
        for id in [&before, &during] {
            until_state(&client, id, &["running"], SETTLE).await?;
        }
        let listed = client
            .list_sandboxes(&agentrun_sdk::SandboxQuery::default())
            .await
            .ctx("list after the store returned")?;
        for id in [&before, &during] {
            ensure!(
                listed
                    .sandboxes
                    .iter()
                    .any(|s| s.sandbox_id == id.to_string()),
                "the list misses {id} after the store returned"
            );
        }
        Ok(())
    })
}

fn redis_loss() -> Outcome {
    let dead = crate::node::free_port()?;
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        redis: Some(format!("redis://127.0.0.1:{dead}")),
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let other = cell.client_with(0, crate::cell::GLOBEX_TOKEN)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let read = client.get_sandbox(&id).await.ctx("get with Redis lost")?;
        ensure!(
            state(&read) == "running",
            "the owner reads `{}`",
            state(&read)
        );
        match other.get_sandbox(&id).await {
            Err(error) if code_of(&error) == "not_found" => {}
            other => {
                return Err(format!(
                    "another tenant reads the sandbox with Redis lost: {other:?}"
                ));
            }
        }
        let (code, _) = exec(&client, &id, &["/bin/sh", "-c", "true"]).await?;
        ensure!(code == 0, "exec answered {code}");
        let ended = client
            .delete_sandbox(&id)
            .await
            .ctx("kill with Redis lost")?;
        ensure!(
            state(&ended) == "killing",
            "the kill answers `{}`",
            state(&ended)
        );
        Ok(())
    })
}

fn replica_loss() -> Outcome {
    // Two bursts of eight creates, one on each replica.
    const BURST: usize = 8;
    crate::real::needs_cpus(2 * BURST)?;
    // The bursts' sixteen sandboxes fit the nodes' ledgers whatever the host's CPUs and `/tmp`.
    let mut cell = Cell::new(&CellSetup {
        nodes: 3,
        replicas: 2,
        node: crate::node::sim_room(),
        ..CellSetup::default()
    })?;
    let surviving = cell.client(0)?;
    // The dead replica's callers keep what an ambiguous answer lists, so the check can find it.
    let doomed = agentrun_sdk::Client::builder(format!("http://{}", cell.replicas[1].address))
        .token(crate::cell::ACME_TOKEN)
        .ambiguous_create(agentrun_sdk::AmbiguousCreate::Keep)
        .request_timeout(Duration::from_secs(40))
        .build()
        .ctx("the dead replica's client")?;
    let request = crate::steps::boot_request()?;
    let burst = |client: Client, request: CreateSandboxRequest| {
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .ok()?;
            Some(runtime.block_on(async move {
                let mut handles = Vec::new();
                for _ in 0..BURST {
                    let client = client.clone();
                    let request = request.clone();
                    handles.push(tokio::spawn(async move {
                        client.create_sandbox(&request).await
                    }));
                }
                let mut answers = Vec::new();
                for handle in handles {
                    if let Ok(answer) = handle.await {
                        answers.push(answer);
                    }
                }
                answers
            }))
        })
    };
    let on_survivor = burst(surviving.clone(), request.clone());
    let on_doomed = burst(doomed, request);
    std::thread::sleep(Duration::from_millis(300));
    cell.kill_replica(1);
    let survivor_answers = on_survivor
        .join()
        .map_err(|_| "a burst panicked".to_owned())?
        .ok_or("a burst's runtime")?;
    let doomed_answers = on_doomed
        .join()
        .map_err(|_| "a burst panicked".to_owned())?
        .ok_or("a burst's runtime")?;
    cell.block_on(async {
        let mut usable = Vec::new();
        for answer in survivor_answers {
            usable.push(id_of(
                &answer.ctx("a create the surviving replica answered")?,
            )?);
        }
        for answer in doomed_answers {
            match answer {
                Ok(sandbox) => usable.push(id_of(&sandbox)?),
                Err(error @ agentrun_sdk::Error::CreateAmbiguous { .. }) => {
                    let listed = error
                        .body()
                        .and_then(|body| body.sandbox_ids.clone())
                        .unwrap_or_default();
                    ensure!(!listed.is_empty(), "an ambiguous create lists no attempt");
                }
                Err(error) if error.body().is_none() => {}
                Err(error) => return Err(format!("a dead replica's caller got {error}")),
            }
        }
        for id in &usable {
            until_running(&surviving, id, SETTLE).await?;
            let (code, _) = exec(&surviving, id, &["/bin/sh", "-c", "true"]).await?;
            ensure!(code == 0, "{id} is not usable");
        }
        // Every sandbox an attempt left is listed by the surviving replica, and its delete is safe.
        let listed = surviving
            .list_sandboxes(&agentrun_sdk::SandboxQuery::default())
            .await
            .ctx("list on the surviving replica")?;
        let running_on_nodes = cell.live_vmms();
        ensure!(
            listed.sandboxes.len() >= running_on_nodes,
            "{} sandboxes listed, {running_on_nodes} VMMs run",
            listed.sandboxes.len()
        );
        for sandbox in &listed.sandboxes {
            let id = id_of(sandbox)?;
            surviving
                .delete_sandbox(&id)
                .await
                .ctx("delete an attempt of the dead replica")?;
        }
        crate::node::until("nothing is left after the deletes", SETTLE, || {
            cell.live_vmms() == 0
        })?;
        Ok(())
    })
}

/// A chain seeded from a small image of `fill`: two fills, two chains.
pub(crate) fn seeded_chain(
    artifact: agentrun_identity::ArtifactId,
    fill: u8,
) -> Result<agentrun_publication::selected::SelectedResult, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let image = dir.path().join("memory.bin");
    let state = dir.path().join("vmstate.bin");
    std::fs::write(&image, vec![fill; 4 * 4096]).map_err(|e| e.to_string())?;
    std::fs::write(&state, b"state").map_err(|e| e.to_string())?;
    let store = agentrun_publication::store::PublicationStore::open(&dir.path().join("store"))
        .map_err(|e| e.to_string())?;
    let encoded = agentrun_publication::memory::encode_seed(
        &store,
        &agentrun_publication::memory::SeedInput {
            image: &image,
            state: &state,
            regions: &[agentrun_artifact_format::Region {
                guest_base: 0,
                len: 4 * 4096,
            }],
            vmm: agentrun_artifact_format::VmmIdentity {
                backend: "simulated".to_owned(),
                snapshot_format: "simulated-1".to_owned(),
                cpu_template: "T2".to_owned(),
            },
            compression: agentrun_publication::Compression::None,
            subject: artifact,
            producer: "agentrun-acceptance 1",
        },
        &agentrun_publication::Stop::new(),
    )
    .map_err(|e| e.to_string())?;
    Ok(agentrun_publication::selected::SelectedResult {
        document: encoded.document,
        objects: encoded.objects,
    })
}

/// Writes the encode row of `artifact` as a crash at a kill point leaves it: `selected` with
/// `result`, and where `artifact_installed`, the artifact projection of `result` too.
pub(crate) fn crashed_state(
    engine: &agentrun_node::Engine<agentrun_vmm_simulated::SimBackend>,
    artifact: agentrun_identity::ArtifactId,
    result: &agentrun_publication::selected::SelectedResult,
    artifact_installed: bool,
) -> Result<(), String> {
    use agentrun_node_store::{BodyCodec, WriterUse};
    let record = agentrun_node::EncodeRecord {
        state: "selected".to_owned(),
        selected: Some(agentrun_node::SelectedRecord::of(result)),
        ..agentrun_node::EncodeRecord::owed(None, 0)
    };
    engine
        .store()
        .node()
        .write(WriterUse::StepRecords, |txn| {
            if let Some(mut row) = txn.memory_encode(&artifact)? {
                row.body = BodyCodec::json("memory_encodes", &record)?;
                txn.put_memory_encode(&row)?;
            }
            if artifact_installed && let Some(mut stored) = txn.artifact(&artifact)? {
                let mut checkpoint: agentrun_node::CheckpointRecord =
                    stored.body.decode("artifacts")?;
                checkpoint.memory_chain =
                    Some(json!({ "document": result.identity().to_string() }));
                stored.body = BodyCodec::json("artifacts", &checkpoint)?;
                txn.put_artifact(&stored)?;
            }
            Ok(())
        })
        .map_err(|e| e.to_string())
}

/// The selected-result protocol across a crash of the control process at each kill point: a
/// crash before the select (E1) leaves the row pending and the next caller encodes its own
/// chain; a crash after the select (E2), after the artifact's install (E3) or after the
/// sandbox's (E4) leaves a selected row the next caller installs from, never encoding again.
/// Each kill point's durable state is the one the crash leaves; the crash is a `SIGKILL` of the
/// control process and its restart over the same files.
fn encode_crash() -> Outcome {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    crate::real::needs_sim(
        "the scenario crashes the selected-result protocol at each step through the engine in process; a real node's engine is in its control process",
    )?;
    let mut node = crate::node::Node::standalone("node-a")?;
    for point in ["E1", "E2", "E3", "E4"] {
        let client = node.client()?;
        let id = node.block_on(async {
            let created = create_running(&client).await?;
            let id = id_of(&created)?;
            let paused = pause(&client, &id, json!({})).await?;
            ensure!(paused == "paused", "the pause answers `{paused}`");
            Ok(id)
        })?;
        let sandbox =
            agentrun_identity::SandboxId::parse(&id.to_string()).map_err(|e| e.to_string())?;
        let engine = node.control()?.engine().clone();
        let artifact = engine
            .get(sandbox)
            .map_err(|e| e.to_string())?
            .checkpoint()
            .ok_or("a paused sandbox names its checkpoint")?;
        engine
            .owe_memory_encode(artifact, sandbox, agentrun_node_store::EncodeOwner::Pause)
            .map_err(|e| e.to_string())?;
        let a = seeded_chain(artifact, 0xa)?;
        let b = seeded_chain(artifact, 0xb)?;
        match point {
            "E1" => {
                // The encode wrote its objects; the process died before its select.
                let failed = engine.settle_memory_encode(artifact, || {
                    Err(agentrun_error::BoxError::new(
                        agentrun_node::EngineError::Unsupported {
                            what: "the process died before its select".to_owned(),
                            location: snafu::location!(),
                        },
                    ))
                });
                ensure!(
                    failed.is_err(),
                    "{point}: an encode that never selects fails"
                );
            }
            "E2" => crashed_state(&engine, artifact, &a, false)?,
            "E3" => crashed_state(&engine, artifact, &a, true)?,
            _ => {
                // Every projection installed; the row not finished yet.
                engine
                    .settle_memory_encode(artifact, {
                        let a = a.clone();
                        move || Ok(a)
                    })
                    .map_err(|e| e.to_string())?;
                engine
                    .owe_memory_encode(artifact, sandbox, agentrun_node_store::EncodeOwner::Pause)
                    .map_err(|e| e.to_string())?;
                crashed_state(&engine, artifact, &a, true)?;
            }
        }
        drop(engine);
        node.crash();
        node.restart()?;
        let engine = node.control()?.engine().clone();
        let runs = Arc::new(AtomicUsize::new(0));
        let encoder = {
            let (runs, b) = (Arc::clone(&runs), b.clone());
            move || {
                runs.fetch_add(1, Ordering::SeqCst);
                Ok(b)
            }
        };
        engine
            .settle_memory_encode(artifact, encoder)
            .map_err(|e| format!("{point}: {e}"))?;
        let installed = engine
            .installed_memory_chain(artifact)
            .map_err(|e| e.to_string())?;
        let expected = if point == "E1" {
            b.identity()
        } else {
            a.identity()
        };
        ensure!(
            installed == Some(expected),
            "{point}: the artifact names {installed:?}, not {expected}"
        );
        ensure!(
            engine.sandbox_memory_chain(sandbox) == Some(expected),
            "{point}: the sandbox names another chain"
        );
        ensure!(
            runs.load(Ordering::SeqCst) == usize::from(point == "E1"),
            "{point}: the retry encoded {} times",
            runs.load(Ordering::SeqCst)
        );
        let pending = engine.pending_memory_encodes().map_err(|e| e.to_string())?;
        ensure!(
            pending.iter().all(|row| row.artifact_id != artifact),
            "{point}: the row is not finished"
        );
    }
    Ok(())
}

fn archived_resume_replay() -> Outcome {
    let cell = cell(2, 1)?;
    let client = cell.client(0)?;
    cell.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        let key = agentrun_sdk::IdempotencyKey::parse("p-1").ctx("key")?;
        let archived = pause(
            &client.with_idempotency_key(key),
            &id,
            json!({"retention": "archived"}),
        )
        .await?;
        ensure!(
            matches!(archived.as_str(), "archiving" | "paused"),
            "the archived pause answers `{archived}`"
        );
        crate::steps::until_archived(&client, &id, SETTLE).await?;
        let resume_key = agentrun_sdk::IdempotencyKey::parse("r-1").ctx("key")?;
        let keyed = client.with_idempotency_key(resume_key);
        let first = keyed
            .resume_sandbox(&id, &ResumeRequest::default())
            .await
            .ctx("archived resume")?;
        let replay = keyed
            .resume_sandbox(&id, &ResumeRequest::default())
            .await
            .ctx("replay")?;
        ensure!(
            first.execution_id == replay.execution_id,
            "the replay names another execution"
        );
        match keyed
            .resume_sandbox(&id, &model::<ResumeRequest>(json!({"placement": "local"}))?)
            .await
        {
            Err(error) if code_of(&error) == "idempotency_conflict" => Ok(()),
            other => Err(format!("another body under the key answered {other:?}")),
        }
    })
}

/// Kills the remote process of `node` and starts another: the new one takes the devices back.
fn kill_remote(node: &mut crate::node::Node) -> Outcome {
    end_remote(node)?;
    node.start_remote()
}

/// Kills the remote process of `node`, which then has none.
pub(crate) fn end_remote(node: &mut crate::node::Node) -> Outcome {
    let pid = node
        .remote_pid()
        .ok_or("the node runs no remote process of its own")?;
    let target = rustix::process::Pid::from_raw(pid as i32).ok_or("a remote process of PID 0")?;
    rustix::process::kill_process(target, rustix::process::Signal::KILL)
        .map_err(|e| format!("kill the remote process: {e}"))?;
    crate::node::until(
        "the killed remote process is gone",
        Duration::from_secs(30),
        || {
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .map_or(true, |stat| stat.contains(") Z "))
        },
    )?;
    node.forget_remote();
    node.stop_remote();
    Ok(())
}

/// Runs `command` every 500 ms until it answers `want`, up to `bound`.
async fn answers(
    client: &agentrun_sdk::Client,
    id: &agentrun_sdk::SandboxId,
    command: &str,
    want: &str,
    bound: Duration,
) -> Outcome {
    let deadline = std::time::Instant::now() + bound;
    loop {
        let last = exec(client, id, &["/bin/sh", "-c", command]).await;
        if matches!(&last, Ok((0, out)) if out.trim() == want) {
            return Ok(());
        }
        ensure!(
            std::time::Instant::now() < deadline,
            "`{command}` answered {last:?}, not {want}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// further.05-hydration: the fills of a node that restores a checkpoint it did not build survive
/// a remote process kill, and once filled the chains serve the guest without the origin, across
/// adoptions and a pause.
pub(crate) fn hydration_survives() -> Outcome {
    crate::real::needs_real("fills are served through the remote process's ublk devices")?;
    const BOUND: Duration = Duration::from_secs(120);
    let mut cell = Cell::new(&CellSetup {
        nodes: 2,
        ..CellSetup::default()
    })?;
    let (client, template) = prepare_startup(&cell, "base")?;
    let built = cell
        .nodes
        .iter()
        .position(|node| node.control_log_holds("a startup checkpoint's first reads are recorded"))
        .ok_or("no node logged the build's recorded reads")?;
    let name = cell.nodes[built].setup.name.clone();
    let answer = crate::rest::evacuate(&cell, &name, 30)?;
    ensure!(
        answer.status < 300,
        "the evacuation of {name} is refused: {} {}",
        answer.status,
        answer.body
    );
    let reader = 1 - built;
    let id = cell.block_on(async {
        let request: CreateSandboxRequest = model(json!({"source": {
            "kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()
        }}))?;
        id_of(
            &client
                .create_sandbox(&request)
                .await
                .ctx("a startup restore")?,
        )
    })?;
    // A kill while the node fills.
    kill_remote(&mut cell.nodes[reader])?;
    cell.block_on(answers(&client, &id, "echo served", "served", BOUND))?;
    let node = &cell.nodes[reader];
    let fills = || node.log_lines("control", "a hydration fill ended");
    for prefix in ["key=memory-", "key=rootfs-"] {
        crate::node::until(
            &format!("the fills of {prefix} end whole"),
            Duration::from_secs(240),
            || {
                fills().iter().any(|line| {
                    line.contains(prefix)
                        && !line.contains("-head-")
                        && line.contains("unfinished=0")
                })
            },
        )
        .map_err(|error| format!("{error}; its fills: {:?}", fills()))?;
    }
    // Over a filesystem origin a fill takes milliseconds: the kill lands inside one by chance.
    eprintln!(
        "the failed fills: {:?}",
        node.log_lines("control", "a hydration fill failed")
    );
    // The origin goes away: the filled chains serve the guest.
    let origin = cell.root.join("origin");
    let away = cell.root.join("origin.away");
    std::fs::rename(&origin, &away).map_err(|e| format!("move the origin away: {e}"))?;
    let outcome = (|| {
        cell.block_on(answers(
            &client,
            &id,
            "find /usr /etc -type f 2>/dev/null | head -2000 | xargs cat >/dev/null 2>&1; \
             mkdir -p /mnt/mem && (mountpoint -q /mnt/mem || mount -t tmpfs -o size=96m tmpfs /mnt/mem) \
             && dd if=/dev/zero of=/mnt/mem/touch bs=1M count=64 2>/dev/null && echo read",
            "read",
            BOUND,
        ))?;
        kill_remote(&mut cell.nodes[reader])?;
        cell.block_on(answers(&client, &id, "echo adopted", "adopted", BOUND))?;
        let node = &mut cell.nodes[reader];
        node.crash();
        kill_remote(node)?;
        node.start_control()?;
        cell.block_on(async {
            crate::steps::until_running(&client, &id, BOUND).await?;
            answers(&client, &id, "echo adopted-again", "adopted-again", BOUND).await
        })?;
        let lost = cell.nodes[reader].log_lines("control", "a backing was lost");
        ensure!(
            lost.is_empty(),
            "a guest ended for a lost backing: {lost:?}"
        );
        cell.block_on(async {
            let paused = client
                .pause_sandbox(&id, &model(json!({}))?)
                .await
                .ctx("pause")?;
            drop(paused);
            let resumed = client
                .resume_sandbox(&id, &model(json!({}))?)
                .await
                .ctx("resume")?;
            ensure!(
                state(&resumed) == "running",
                "the resume answers `{}`",
                state(&resumed)
            );
            answers(&client, &id, "echo resumed", "resumed", BOUND).await?;
            client.delete_sandbox(&id).await.ctx("the delete")
        })
    })();
    // A writer may have made the origin again meanwhile.
    let back = (|| {
        if origin.exists() {
            let during = cell.root.join("origin.during");
            std::fs::rename(&origin, &during)
                .map_err(|e| format!("move the new origin aside: {e}"))?;
            let made: Vec<_> = std::fs::read_dir(&during)
                .map(|dir| dir.flatten().map(|entry| entry.path()).collect())
                .unwrap_or_default();
            eprintln!("the origin was made again while away: {made:?}");
        }
        std::fs::rename(&away, &origin).map_err(|e| format!("bring the origin back: {e}"))
    })();
    outcome.and(back)
}
