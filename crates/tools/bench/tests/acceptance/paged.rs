//! further.07-paged-checkpoints: a restore on a node that holds none of a published checkpoint
//! pages its memory through a device of the remote process; a pause writes only a layer over
//! that device; a large guest's pause merges its runs to the run cap of its size.

use std::time::{Duration, Instant};

use agentrun_sdk::models::ForkRequest;
use agentrun_sdk::{Client, SandboxId};
use agentrun_vmm_ir::MemoryState;
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::{pause_resume, sh, vmm_of};
use crate::node::{Node, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

/// The bound of each step.
const STEP: Duration = Duration::from_secs(120);

/// 64 MiB of random bytes in a tmpfs, 32 MiB written with direct I/O to the disk.
pub(crate) const WRITE_PATTERNS: &str = "mkdir -p /mnt/mem && (mountpoint -q /mnt/mem || mount -t tmpfs -o size=96m tmpfs /mnt/mem) \
     && dd if=/dev/urandom of=/mnt/mem/pattern bs=1M count=64 2>/dev/null \
     && dd if=/dev/urandom of=/var/tmp/pattern bs=1M count=32 oflag=direct 2>/dev/null && sync";

/// The memory pattern's sum and the disk pattern's, the latter read past the page cache.
const SUMS: &str = "echo $(md5sum /mnt/mem/pattern | cut -d' ' -f1) \
     $(dd if=/var/tmp/pattern bs=1M iflag=direct 2>/dev/null | md5sum | cut -d' ' -f1)";

/// Rewrites 1 MiB of each pattern at an offset of `step`.
pub(crate) fn rewrite(step: u64) -> String {
    format!(
        "dd if=/dev/urandom of=/mnt/mem/pattern bs=1M count=1 seek={} conv=notrunc 2>/dev/null \
         && dd if=/dev/urandom of=/var/tmp/pattern bs=1M count=1 seek={} conv=notrunc oflag=direct 2>/dev/null && sync",
        4 + 3 * step,
        (4 + 3 * step) % 32
    )
}

pub(crate) async fn sums(client: &Client, id: &SandboxId) -> Result<String, String> {
    let (code, out) = sh(client, id, SUMS).await?;
    ensure!(
        code == 0 && out.split_whitespace().count() == 2,
        "the sums answered {code}: {out:?}"
    );
    Ok(out.trim().to_owned())
}

pub(crate) async fn run(client: &Client, id: &SandboxId, script: &str) -> Outcome {
    let (code, out) = sh(client, id, script).await?;
    ensure!(code == 0, "`{script}` answered {code}: {out}");
    Ok(())
}

/// A fork of 2 of `id`: each child reads the parent's sums. The children end.
async fn fork_reads_parent(client: &Client, id: &SandboxId, what: &str) -> Outcome {
    let parent = sums(client, id).await?;
    let forked = client
        .fork_sandbox(id, &model::<ForkRequest>(json!({"count": 2}))?)
        .await
        .ctx("a fork of 2")?;
    // A standalone node answers the children; the scenario's cell answers the fork's operation.
    let children = crate::steps::fork_children(client, forked, STEP)
        .await
        .map_err(|error| format!("{what}: the fork: {error}"))?;
    ensure!(
        children.len() == 2,
        "{what}: a fork of 2 made {} children",
        children.len()
    );
    for child in children {
        let read = sums(client, &child).await?;
        ensure!(
            read == parent,
            "{what}: child {child} reads {read}, the parent {parent}"
        );
        let _ = client.delete_sandbox(&child).await;
    }
    let again = sums(client, id).await?;
    ensure!(
        again == parent,
        "{what}: the parent reads {again} after the fork, not {parent}"
    );
    Ok(())
}

/// Posts or deletes the operator's drain of `node`.
pub(crate) fn drain(node: &Node, method: &str) -> Outcome {
    let answer = crate::raw::call(
        node.api,
        method,
        "/v1/drain",
        crate::node::ADMIN_TOKEN,
        &[],
        None,
    )?;
    ensure!(
        answer.status < 300,
        "{method} /v1/drain of {} answered {} {}",
        node.setup.name,
        answer.status,
        answer.body
    );
    Ok(())
}

/// A restore of `artifact` while the node `closed` is drained: it must land on the other node.
pub(crate) async fn restore_on_other(
    cell: &Cell,
    client: &Client,
    artifact: &str,
    closed: usize,
) -> Result<SandboxId, String> {
    drain(&cell.nodes[closed], "POST")?;
    let restored = client
        .create_sandbox(&model(json!({
            "source": {
                "kind": "restore",
                "from": {"kind": "snapshot", "snapshot": artifact},
                "template": TEMPLATE
            }
        }))?)
        .await
        .ctx("a restore of the published snapshot");
    drain(&cell.nodes[closed], "DELETE")?;
    let restored = restored?;
    ensure!(
        state(&restored) == "running",
        "the restore answers `{}`",
        state(&restored)
    );
    let id = id_of(&restored)?;
    ensure!(
        cell.nodes[closed].live_vmms() == 0,
        "the restore ran on the drained node {}",
        cell.nodes[closed].setup.name
    );
    Ok(id)
}

fn is_device(path: &std::path::Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|meta| std::os::unix::fs::FileTypeExt::is_block_device(&meta.file_type()))
}

/// The restored guest's memory stands on a device of the remote process.
fn paged(node: &Node, id: &SandboxId) -> Outcome {
    let vmm = vmm_of(node, id)?;
    ensure!(
        stands_on_device(&vmm.manifest.memory),
        "the restore's memory stands on no device: {:?}",
        vmm.manifest.memory
    );
    Ok(())
}

/// Whether a guest's memory stands on a device of the remote process: the whole of it, or the
/// parts over the template's image, where the node holds that image as a file. The newest part is
/// the restore's top layer until the guest's first pause seals another.
pub(crate) fn stands_on_device(memory: &MemoryState) -> bool {
    match memory {
        MemoryState::Layered { base, top, devices } => std::iter::once(base)
            .chain(top)
            .chain(devices)
            .any(|layer| is_device(layer.as_path())),
        MemoryState::Booted {
            base: Some(base), ..
        } => is_device(base.as_path()),
        _ => false,
    }
}

/// After a pause of a paged guest: it still stands on a device, and its top is a layer smaller
/// than half the guest.
fn layer_over_device(node: &Node, id: &SandboxId) -> Outcome {
    let vmm = vmm_of(node, id)?;
    let MemoryState::Layered { top, .. } = &vmm.manifest.memory else {
        return Err(format!(
            "the resumed guest's memory is no layer: {:?}",
            vmm.manifest.memory
        ));
    };
    ensure!(
        stands_on_device(&vmm.manifest.memory),
        "the layer stands on no device: {:?}",
        vmm.manifest.memory
    );
    let top = top.as_ref().ok_or("the layer has no top")?;
    let meta = std::fs::metadata(top.as_path())
        .map_err(|e| format!("{}: {e}", top.as_path().display()))?;
    let guest_mib = crate::real::kit().map_or(512, |kit| u64::from(kit.mem_mib));
    use std::os::unix::fs::MetadataExt as _;
    ensure!(
        meta.blocks() * 512 < guest_mib * (1 << 20) / 2,
        "the layer's top allocates {} bytes of a {guest_mib} MiB guest",
        meta.blocks() * 512
    );
    Ok(())
}

pub fn paged_checkpoints() -> Outcome {
    crate::real::needs_real(
        "a paged restore maps memory a real remote process serves from a published chain",
    )?;
    let cell = Cell::new(&CellSetup {
        nodes: 2,
        replicas: 1,
        node: crate::node::disk_room(),
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    // Step 1: forks read their parent's patterns.
    let (source, written) = cell.block_on(async {
        let id = id_of(&crate::steps::create_running(&client).await?)?;
        tokio::time::timeout(STEP, async {
            run(&client, &id, WRITE_PATTERNS).await?;
            fork_reads_parent(&client, &id, "after the write").await?;
            run(&client, &id, &rewrite(0)).await?;
            fork_reads_parent(&client, &id, "after a rewrite").await?;
            fork_reads_parent(&client, &id, "with nothing written between").await?;
            pause_resume(&client, &id, json!({})).await?;
            fork_reads_parent(&client, &id, "after a pause and resume").await?;
            Ok::<_, String>(())
        })
        .await
        .map_err(|_| "step 1 outlasted its bound".to_owned())??;
        let written = sums(&client, &id).await?;
        Ok::<_, String>((id, written))
    })?;
    let first = crate::rest::busy_node(&cell).ok_or("no node runs the source")?;
    // Step 2: published, then restored on the other node, paged.
    let (artifact, paged_id) = cell.block_on(async {
        let artifact = crate::rest::published_snapshot(&client, &source).await?;
        client.delete_sandbox(&source).await.ctx("end the source")?;
        crate::node::until("the source ends", STEP, || cell.live_vmms() == 0)?;
        let id = restore_on_other(&cell, &client, &artifact, first).await?;
        let read = sums(&client, &id).await?;
        ensure!(read == written, "the restore reads {read}, not {written}");
        Ok::<_, String>((artifact, id))
    })?;
    drop(artifact);
    let second = 1 - first;
    paged(&cell.nodes[second], &paged_id)?;
    // Step 3: a pause writes only a layer over the device; twice.
    let mut last = String::new();
    for step in 1..=2 {
        last = cell.block_on(async {
            run(&client, &paged_id, &rewrite(step)).await?;
            let before = sums(&client, &paged_id).await?;
            pause_resume(&client, &paged_id, json!({})).await?;
            let after = sums(&client, &paged_id).await?;
            ensure!(
                after == before,
                "pause {step}: the guest reads {after}, not {before}"
            );
            Ok::<_, String>(after)
        })?;
        layer_over_device(&cell.nodes[second], &paged_id)?;
    }
    // Step 4: the paged guest, published, restored on the first node.
    cell.block_on(async {
        let artifact = crate::rest::published_snapshot(&client, &paged_id).await?;
        client
            .delete_sandbox(&paged_id)
            .await
            .ctx("end the paged guest")?;
        crate::node::until("the paged guest ends", STEP, || cell.live_vmms() == 0)?;
        let id = restore_on_other(&cell, &client, &artifact, second).await?;
        let read = sums(&client, &id).await?;
        ensure!(
            read == last,
            "the restore on the first node reads {read}, not {last}"
        );
        let _ = client.delete_sandbox(&id).await;
        Ok::<_, String>(())
    })?;
    ensure!(
        crate::rest::busy_node(&cell).is_none_or(|at| at == first),
        "the last restore ran on {}",
        cell.nodes[second].setup.name
    );
    drop(cell);
    run_cap()
}

/// The available memory of the host, in bytes.
fn mem_available() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .unwrap_or_default()
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix("MemAvailable:")?;
            rest.split_whitespace().next()?.parse::<u64>().ok()
        })
        .map_or(0, |kib| kib * 1024)
}

/// A large guest's pause merges its runs to the run cap of its size.
fn run_cap() -> Outcome {
    const GUEST: u64 = 8 << 30;
    if mem_available() < 4 * GUEST {
        return Err(format!(
            "{}the run cap's 8 GiB guest wants 32 GiB available; the host has {} MiB",
            crate::real::NEEDS_HOST,
            mem_available() >> 20
        ));
    }
    let node = Node::standalone("node-a")?;
    let client = node.client()?;
    let from = node.control_log().len();
    node.block_on(async {
        let created = client
            .create_sandbox(&model(json!({
                "source": {"kind": "boot", "template": TEMPLATE, "vcpus": 2, "mem_mib": GUEST >> 20}
            }))?)
            .await
            .ctx("an 8 GiB boot")?;
        let id = id_of(&created)?;
        run(
            &client,
            &id,
            "mkdir -p /mnt/big && mount -t tmpfs -o size=300m tmpfs /mnt/big \
             && dd if=/dev/urandom of=/mnt/big/file bs=1M count=256 2>/dev/null",
        )
        .await?;
        pause_resume(&client, &id, json!({})).await?;
        // One 4 KiB page in every 16: 4,096 runs.
        run(
            &client,
            &id,
            "i=0; while [ $i -lt 4096 ]; do dd if=/dev/urandom of=/mnt/big/file bs=4096 count=1 seek=$((i*16)) conv=notrunc 2>/dev/null; i=$((i+1)); done",
        )
        .await?;
        let (_, before) = sh(&client, &id, "md5sum /mnt/big/file | cut -d' ' -f1").await?;
        let started = Instant::now();
        pause_resume(&client, &id, json!({})).await?;
        let (_, after) = sh(&client, &id, "md5sum /mnt/big/file | cut -d' ' -f1").await?;
        ensure!(
            before.trim() == after.trim() && before.trim().len() == 32,
            "the large guest reads {} after its pause, not {}",
            after.trim(),
            before.trim()
        );
        eprintln!("the large pause and resume took {:?}", started.elapsed());
        Ok::<_, String>(())
    })?;
    let log = node.control_log();
    let runs = log
        .get(from..)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("a memory layer's runs planned"))
        .filter_map(|line| {
            let line = crate::rest::strip_colour(line);
            let at = line.find("runs=")? + "runs=".len();
            line[at..]
                .split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<u64>()
                .ok()
        })
        .next_back()
        .ok_or("the control log holds no planned runs of a memory layer; the line is agentrun_node's at debug: set AGENTRUN_ACCEPTANCE_DAEMON_LOG to hold it")?;
    let cap = GUEST / (4 << 20);
    ensure!(
        1024 < runs && runs <= cap,
        "the large pause planned {runs} runs, not in (1024, {cap}]"
    );
    Ok(())
}
