//! further.04-capture-trims: the guest trims its disks before every capture, so a pause after a
//! workload wrote and deleted its files holds about none of their bytes.
//!
//! further.33-served-disk-growth: the same of a guest whose root stands on a device that the
//! remote process serves, over two captures of one guest.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_sdk::models::{ForkRequest, ResumeRequest};
use agentrun_sdk::{Client, ForkOutcome, SandboxId};
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::{pause, sh, vmm_of};
use crate::node::Node;
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model};

/// The workloads: one 256 MiB file, 4,000 files of 32 KiB, 64 files of 2 MiB.
const SHAPES: [(&str, &str); 3] = [
    (
        "one 256 MiB file",
        "mkdir -p /var/tmp/work && dd if=/dev/urandom of=/var/tmp/work/big bs=1M count=256 2>/dev/null",
    ),
    (
        "4,000 files of 32 KiB",
        "mkdir -p /var/tmp/work && for d in $(seq 1 40); do mkdir -p /var/tmp/work/$d; \
         for f in $(seq 1 100); do head -c 32768 /dev/urandom > /var/tmp/work/$d/$f; done; done",
    ),
    (
        "64 files of 2 MiB",
        "mkdir -p /var/tmp/work && for f in $(seq 1 64); do dd if=/dev/urandom of=/var/tmp/work/$f bs=1M count=2 2>/dev/null; done",
    ),
];
const SHAPE_BYTES: [u64; 3] = [256 << 20, 4000 * 32768, 64 << 21];

/// What the guest on a served disk writes and deletes between two captures, each below the disk
/// that a small host gives a cell's node.
const SERVED_SHAPES: [(&str, &str, u64); 2] = [
    (
        "one 64 MiB file",
        "mkdir -p /var/tmp/work && dd if=/dev/urandom of=/var/tmp/work/big bs=1M count=64 2>/dev/null",
        64 << 20,
    ),
    (
        "1,000 files of 32 KiB",
        "mkdir -p /var/tmp/work && for d in $(seq 1 10); do mkdir -p /var/tmp/work/$d; \
         for f in $(seq 1 100); do head -c 32768 /dev/urandom > /var/tmp/work/$d/$f; done; done",
        1000 * 32768,
    ),
];

/// The node's disk files under its first data directory.
pub(crate) struct Disks {
    data: PathBuf,
    holds: BTreeSet<PathBuf>,
    snapshots: BTreeSet<PathBuf>,
}

fn entries(dir: &Path) -> BTreeSet<PathBuf> {
    std::fs::read_dir(dir)
        .map(|dir| dir.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

/// Whether the file `name` is of a guest's memory: a run's writer, an image, or the layer that a
/// capture keeps of a guest whose memory is layered (`<hold>.m.cow` and its run table). That holds
/// the pages of files that the guest wrote and deleted, whatever its disk gave back.
fn is_memory(name: &str) -> bool {
    name.contains("memory") || name.ends_with(".mem") || name.contains(".m.cow")
}

/// The bytes the files under `path` allocate, each inode once, memory files left out.
fn allocated(path: &Path, seen: &mut BTreeSet<(u64, u64)>) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() {
        return entries(path)
            .iter()
            .map(|entry| allocated(entry, seen))
            .sum();
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !meta.is_file() || is_memory(&name) {
        return 0;
    }
    if !seen.insert((meta.dev(), meta.ino())) {
        return 0;
    }
    meta.blocks() * 512
}

impl Disks {
    pub(crate) fn of(node: &Node) -> Result<Disks, String> {
        let data = node
            .configuration
            .node
            .data_dirs()
            .first()
            .cloned()
            .ok_or("the node names no data directory")?;
        Ok(Disks {
            holds: BTreeSet::new(),
            snapshots: BTreeSet::new(),
            data,
        })
    }

    /// The run's own directory: the VMM's name there is a link where the run was laid out first.
    pub(crate) fn chain(&self, vmm: agentrun_identity::BackendId) -> PathBuf {
        let named = self.data.join("deltas/vms").join(vmm.to_string());
        std::fs::canonicalize(&named).unwrap_or(named)
    }

    /// Notes the holds and snapshots before a capture.
    fn before(&mut self) {
        self.holds = entries(&self.data.join("deltas/holds"));
        self.snapshots = entries(&self.data.join("snapshots"));
    }

    /// The bytes the capture holds: the chain, and the holds and snapshots it added.
    fn captured(&self, vmm: agentrun_identity::BackendId) -> Result<u64, String> {
        let snapshots: Vec<PathBuf> = entries(&self.data.join("snapshots"))
            .difference(&self.snapshots)
            .cloned()
            .collect();
        ensure!(
            !snapshots.is_empty(),
            "the capture added no snapshot directory"
        );
        let holds: Vec<PathBuf> = entries(&self.data.join("deltas/holds"))
            .difference(&self.holds)
            .cloned()
            .collect();
        let mut seen = BTreeSet::new();
        let mut bytes = allocated(&self.chain(vmm), &mut seen);
        for path in holds.iter().chain(&snapshots) {
            bytes += allocated(path, &mut seen);
        }
        Ok(bytes)
    }

    fn chain_bytes(&self, vmm: agentrun_identity::BackendId) -> u64 {
        allocated(&self.chain(vmm), &mut BTreeSet::new())
    }

    /// Waits up to 30 s for a deleted sandbox's chain to go, so the next capture's holds and
    /// snapshots are its own.
    async fn wait_gone(&self, vmm: agentrun_identity::BackendId) {
        let until = std::time::Instant::now() + Duration::from_secs(30);
        while self.chain(vmm).exists() && std::time::Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}

/// What the trims before a node's captures did, by its counters.
struct Trims([f64; 4]);

impl Trims {
    fn of(node: &Node) -> Result<Trims, String> {
        let metrics = node.metrics()?;
        Ok(Trims(
            [
                "trim_bytes",
                "trims_unfinished",
                "trims_failed",
                "trims_joined",
            ]
            .map(|name| metrics.sum(&format!("agentrun_capture_{name}_total"))),
        ))
    }

    /// What they did since the last look, in words.
    fn since(&mut self, node: &Node) -> Result<String, String> {
        let now = Trims::of(node)?;
        let [bytes, unfinished, failed, joined] = std::array::from_fn(|at| now.0[at] - self.0[at]);
        *self = now;
        Ok(format!(
            "gave back {bytes} bytes in trims of which {unfinished} did not end, {failed} failed \
             and {joined} were another's"
        ))
    }
}

async fn run(client: &Client, id: &SandboxId, script: &str) -> Outcome {
    let (code, out) = sh(client, id, script).await?;
    ensure!(code == 0, "`{script}` answered {code}: {out}");
    Ok(())
}

/// Writes a shape, deletes it and pauses; answers the bytes the pause holds.
async fn wrote_deleted_paused(
    node: &Node,
    disks: &mut Disks,
    client: &Client,
    id: &SandboxId,
    script: &str,
    bytes: u64,
) -> Result<u64, String> {
    let vmm = vmm_of(node, id)?;
    let start = disks.chain_bytes(vmm.backend_id);
    run(client, id, &format!("{script} && sync")).await?;
    let written = disks.chain_bytes(vmm.backend_id).saturating_sub(start);
    ensure!(
        written * 2 >= bytes,
        "the chain grew {written} bytes for a workload of {bytes}: the writes never reached the disk"
    );
    run(client, id, "rm -rf /var/tmp/work && sync").await?;
    held_by_a_pause(node, disks, client, id).await
}

/// Pauses the sandbox on its node; answers the bytes that the pause holds.
async fn held_by_a_pause(
    node: &Node,
    disks: &mut Disks,
    client: &Client,
    id: &SandboxId,
) -> Result<u64, String> {
    let vmm = vmm_of(node, id)?;
    disks.before();
    // A cell archives a pause that names no retention.
    let paused = pause(client, id, json!({"retention": "node_local"})).await?;
    ensure!(paused == "paused", "the pause answers `{paused}`");
    disks.captured(vmm.backend_id)
}

async fn boot(client: &Client) -> Result<SandboxId, String> {
    id_of(&crate::steps::create_running(client).await?)
}

pub fn capture_trims() -> Outcome {
    crate::real::needs_real("a trim is a real guest's discard of its disk's blocks")?;
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let mut disks = Disks::of(&node)?;
    let mut faults = Vec::new();
    node.block_on(async {
        let quiet = boot(&client).await?;
        let (_, kind) = sh(&client, &quiet, "stat -f -c %T /var/tmp").await?;
        ensure!(
            kind.trim() != "tmpfs",
            "/var/tmp is a tmpfs: the workload would not reach the disk"
        );
        let vmm = vmm_of(&node, &quiet)?;
        let base = held_by_a_pause(&node, &mut disks, &client, &quiet).await?;
        let _ = client.delete_sandbox(&quiet).await;
        disks.wait_gone(vmm.backend_id).await;
        for ((name, script), bytes) in SHAPES.iter().zip(SHAPE_BYTES) {
            let id = boot(&client).await?;
            let shape_vmm = vmm_of(&node, &id)?;
            let held = wrote_deleted_paused(&node, &mut disks, &client, &id, script, bytes).await?;
            let grown = held.saturating_sub(base);
            eprintln!("{name}: the pause holds {grown} bytes more than a quiet one");
            if grown * 10 > bytes {
                faults.push(format!(
                    "{name}: a pause after the delete holds {grown} bytes of {bytes} (issue 0086)"
                ));
            }
            let _ = client.delete_sandbox(&id).await;
            disks.wait_gone(shape_vmm.backend_id).await;
        }
        // A fork's source, after the 256 MiB delete.
        let id = boot(&client).await?;
        let vmm = vmm_of(&node, &id)?;
        let start = disks.chain_bytes(vmm.backend_id);
        run(&client, &id, &format!("{} && sync", SHAPES[0].1)).await?;
        ensure!(
            disks.chain_bytes(vmm.backend_id).saturating_sub(start) * 2 >= SHAPE_BYTES[0],
            "the fork source's writes never reached the disk"
        );
        run(&client, &id, "rm -rf /var/tmp/work && sync").await?;
        disks.before();
        let forked = client
            .fork_sandbox(&id, &model::<ForkRequest>(json!({"count": 1}))?)
            .await
            .ctx("a fork")?;
        let ForkOutcome::Forked(_) = &forked else {
            return Err(format!("a standalone fork answered {forked:?}"));
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        let grown = disks.captured(vmm.backend_id)?.saturating_sub(base);
        eprintln!("the fork source: the capture holds {grown} bytes more than a quiet pause");
        if grown * 10 > SHAPE_BYTES[0] {
            faults.push(format!(
                "a fork after the delete holds {grown} bytes of {} (issue 0086)",
                SHAPE_BYTES[0]
            ));
        }
        Ok::<_, String>(())
    })?;
    let metrics = node.metrics()?;
    if !metrics.0.contains("capture_trim") {
        faults.push("the node's metrics name no capture_trim".to_owned());
    } else {
        eprintln!(
            "the node trimmed {} bytes before its captures; {} trims failed",
            metrics.sum("agentrun_capture_trim_bytes_total"),
            metrics.sum("agentrun_capture_trims_failed_total")
        );
    }
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

/// Restores a guest on a node that holds nothing of its checkpoint, so its root stands on a device
/// of the remote process, and has it write and delete a workload before each of two captures.
pub fn served_disk_growth() -> Outcome {
    crate::real::needs_real("a trim is a real guest's discard of its disk's blocks")?;
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        ..CellSetup::default()
    })?;
    let (client, template) = crate::r2::prepare_startup(&cell, "base")?;
    let builder = (0..2)
        .find(|&at| {
            cell.nodes[at].control_log_holds("a startup checkpoint's first reads are recorded")
        })
        .ok_or("neither node recorded the startup checkpoint's first reads")?;
    let name = cell.nodes[builder].setup.name.clone();
    let answer = crate::rest::evacuate(&cell, &name, 30)?;
    ensure!(
        answer.status < 300,
        "the evacuation of {name} is refused: {} {}",
        answer.status,
        answer.body
    );
    let node = &cell.nodes[1 - builder];
    let mut disks = Disks::of(node)?;
    let mut faults = Vec::new();
    cell.block_on(async {
        let created = client
            .create_sandbox(&model(json!({
                "source": {"kind": "restore", "from": {"kind": "startup"}, "template": template.to_string()},
                "delivery": {"warm": "never"}
            }))?)
            .await
            .ctx("a startup restore")?;
        let id = id_of(&created)?;
        let vmm = vmm_of(node, &id)?;
        let served = std::fs::read_to_string(disks.chain(vmm.backend_id).join("served.json"))
            .ctx("the record of what serves the run")?;
        let served: serde_json::Value = serde_json::from_str(&served).ctx("that record")?;
        ensure!(
            served["disks"].as_array().is_some_and(|disks| !disks.is_empty()),
            "no device serves the run's disk: {served}"
        );
        let (_, kind) = sh(&client, &id, "stat -f -c %T /var/tmp").await?;
        ensure!(
            kind.trim() != "tmpfs",
            "/var/tmp is a tmpfs: the workload would not reach the disk"
        );
        let (_, takes) = sh(
            &client,
            &id,
            "grep -H . /sys/block/vd*/queue/discard_max_bytes; df -k /var/tmp | tail -1",
        )
        .await?;
        eprintln!("the guest's disks and what each discards at once: {takes}");
        // Each capture is measured against the one before it, which nothing was written for.
        for (name, script, bytes) in SERVED_SHAPES {
            let mut trims = Trims::of(node)?;
            let quiet = held_by_a_pause(node, &mut disks, &client, &id).await?;
            let quietly = trims.since(node)?;
            resume(&client, &id).await?;
            let held = wrote_deleted_paused(node, &mut disks, &client, &id, script, bytes).await?;
            let after = trims.since(node)?;
            resume(&client, &id).await?;
            let grown = held.saturating_sub(quiet);
            eprintln!("{name}: the pause holds {grown} bytes more than the quiet one before it");
            eprintln!("  the quiet pause {quietly}; the one after the delete {after}");
            if grown * 10 > bytes {
                faults.push(format!(
                    "{name}: a served disk's delta grew {grown} bytes of {bytes} deleted ones"
                ));
            }
        }
        client.delete_sandbox(&id).await.ctx("the delete").map(drop)
    })?;
    let remote = node.remote_metrics()?;
    eprintln!(
        "the node opened {} disks over an image it holds and read {} bytes of them",
        remote.sum("agentrun_remote_held_bases_total"),
        remote.sum("agentrun_remote_held_base_read_bytes_total")
    );
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}

async fn resume(client: &Client, id: &SandboxId) -> Outcome {
    let resumed = client
        .resume_sandbox(id, &model::<ResumeRequest>(json!({}))?)
        .await
        .ctx("the resume")?;
    let state = crate::steps::state(&resumed);
    ensure!(state == "running", "the resume answers `{state}`");
    Ok(())
}
