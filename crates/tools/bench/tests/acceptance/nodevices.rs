//! further.38-paged-without-devices: nodes whose remote process finds no device driver and whose
//! configuration asks for a pager. A snapshot published by one is restored by the other, whose
//! guest's memory comes page by page from the remote process: it reads what the source wrote, goes
//! on when that process is killed and replaced under it, and finds after a pause, a resume here
//! and a restore on the first node what it wrote itself. What it gives back of its chain is
//! nothing in the next checkpoint.

use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_cow::PositionalIo;
use agentrun_cow::delta::Ownership;
use agentrun_cow::file::{load_sealed_map, read_header};
use agentrun_sdk::models::ResumeRequest;
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::{pause, pause_resume, sh, vmm_of};
use crate::node::{Node, until};
use crate::paged::{WRITE_PATTERNS, restore_on_other, rewrite, run, sums};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model};

/// The bound of each step.
const STEP: Duration = Duration::from_secs(120);

/// The bytes of a file that the source writes into its memory, and the restored guest removes.
const GIVEN: u64 = 24 << 20;

/// Has the kernel put together what the file left, and waits for its next two reports of free
/// pages, which come 2 s apart.
const GIVE_THE_CHAINS: &str =
    "rm /mnt/mem/given && echo 1 > /proc/sys/vm/compact_memory && sleep 5";

/// Fills a file of memory, removes it, and has the kernel put what it freed together: the guest
/// gives the pages back to the host.
const GIVE_BACK: &str = "dd if=/dev/urandom of=/mnt/mem/given bs=1M count=24 2>/dev/null \
     && rm /mnt/mem/given && echo 1 > /proc/sys/vm/compact_memory";

/// The restores of `node` whose memory a pager served.
fn paged_restores(node: &Node) -> usize {
    (node
        .log_lines("control", "a restore's memory is mapped")
        .iter())
    .filter(|line| line.contains("memory=\"paged\"") || line.contains("memory=paged"))
    .count()
}

fn of_pager(node: &Node, what: &str) -> Result<f64, String> {
    Ok(node
        .remote_metrics()?
        .sum(&format!("agentrun_pager_{what}")))
}

/// Kills the remote process of `node` and starts another.
fn replace_remote(node: &mut Node) -> Outcome {
    let pid = (node.remote_pid())
        .and_then(|pid| i32::try_from(pid).ok())
        .and_then(rustix::process::Pid::from_raw)
        .ok_or("the node runs no remote process of its own")?;
    rustix::process::kill_process(pid, rustix::process::Signal::KILL).ctx("kill it")?;
    until("the remote process ends", STEP, || {
        node.forget_remote();
        node.remote_pid().is_none()
    })?;
    node.start_remote()
}

/// The files under `dir` whose name ends in `suffix`, past no symlink.
fn files_named(dir: &Path, suffix: &str, found: &mut BTreeSet<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files_named(&entry.path(), suffix, found),
            Ok(kind) if kind.is_file() && entry.file_name().to_string_lossy().ends_with(suffix) => {
                found.insert(entry.path());
            }
            _ => {}
        }
    }
}

/// The sealed memory layers of the node's checkpoints, and the checkpoints' manifests.
fn kept(node: &Node) -> [BTreeSet<PathBuf>; 2] {
    [".m.cow", "manifest.json"].map(|suffix| {
        let mut found = BTreeSet::new();
        files_named(&node.root, suffix, &mut found);
        found
    })
}

/// The one path of `now` that is not in `before`.
fn one_more(before: &BTreeSet<PathBuf>, now: &BTreeSet<PathBuf>) -> Result<PathBuf, String> {
    let more: Vec<_> = now.difference(before).collect();
    match more[..] {
        [path] => Ok(path.clone()),
        _ => Err(format!("one file more was expected: {more:?}")),
    }
}

/// How many pages the checkpoint that `node` sealed since it held `before` says that its guest gave
/// back. Each of them is zero in the checkpoint's memory layer: a page that the layer does not name
/// would be the chain's, and one whose data it holds the guest's own of before.
fn given_back(node: &Node, before: &[BTreeSet<PathBuf>; 2]) -> Result<u64, String> {
    let now = kept(node);
    let layer = one_more(&before[0], &now[0])?;
    let manifest = one_more(&before[1], &now[1])?;
    let text = std::fs::read(&manifest).ctx("read the checkpoint's manifest")?;
    let manifest: Value = serde_json::from_slice(&text).ctx("the checkpoint's manifest")?;
    let given: Vec<[u64; 2]> =
        serde_json::from_value(manifest["discarded"].clone()).ctx("the pages given back")?;

    let io = PositionalIo::new(File::open(&layer).ctx("open the memory layer")?);
    let header = read_header(&io).ctx("the memory layer's header")?;
    let map = load_sealed_map(io.file(), &io, &header).ctx("the memory layer's map")?;
    let zero: BTreeSet<u64> = (map.owned())
        .filter_map(|(page, owned)| (owned == Ownership::Zero).then_some(page))
        .collect();
    let pages = |[start, end]: &[u64; 2]| start / 4096..end / 4096;
    let others = (given.iter().flat_map(pages))
        .filter(|page| !zero.contains(page))
        .count();
    ensure!(
        others == 0,
        "{others} pages that the guest gave back are not zero in {}",
        layer.display()
    );
    Ok(given.iter().map(|range| pages(range).count() as u64).sum())
}

async fn holds(client: &Client, id: &SandboxId, wanted: &str, when: &str) -> Outcome {
    let read = sums(client, id).await?;
    ensure!(
        read == wanted,
        "{when} the guest reads {read}, not {wanted}"
    );
    Ok(())
}

pub fn paged_without_devices() -> Outcome {
    crate::real::needs_real("a pager serves the faults of a real guest's memory")?;
    crate::real::refused_on(
        &[crate::real::Backend::CloudHypervisor],
        "it loads no guest over a pager",
    )?;
    let mut cell = Cell::new(&CellSetup {
        nodes: 2,
        // Nothing is installed ahead of the guest: what it has not read when the process is replaced
        // is the next one's to serve.
        node: "\n[remote_memory]\nuserfaultfd = \"on\"\nplayback = \"off\"\n".to_owned(),
        no_devices: true,
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let (source, written) = cell.block_on(async {
        let id = id_of(&crate::steps::create_running(&client).await?)?;
        run(&client, &id, WRITE_PATTERNS).await?;
        let fill = format!("head -c {GIVEN} /dev/urandom > /mnt/mem/given");
        run(&client, &id, &fill).await?;
        let written = sums(&client, &id).await?;
        Ok::<_, String>((id, written))
    })?;
    let first = crate::rest::busy_node(&cell).ok_or("no node runs the source")?;
    let second = 1 - first;

    // Restored where nothing of it is: every page that it reads is its pager's.
    let asked = Instant::now();
    let id = cell.block_on(async {
        let artifact = crate::rest::published_snapshot(&client, &source).await?;
        client.delete_sandbox(&source).await.ctx("end the source")?;
        until("the source ends", STEP, || cell.live_vmms() == 0)?;
        restore_on_other(&cell, &client, &artifact, first).await
    })?;
    ensure!(
        paged_restores(&cell.nodes[second]) == 1,
        "no pager serves the restore: {:?}",
        cell.nodes[second].log_lines("control", "a restore's memory is mapped")
    );
    let vmm = vmm_of(&cell.nodes[second], &id)?.pid;
    let before = of_pager(&cell.nodes[second], "pages_served_total")?;
    replace_remote(&mut cell.nodes[second])?;
    cell.block_on(holds(
        &client,
        &id,
        &written,
        "under the next remote process",
    ))?;
    ensure!(
        vmm_of(&cell.nodes[second], &id)?.pid == vmm,
        "another VMM runs the guest"
    );
    let after = of_pager(&cell.nodes[second], "pages_served_total")?;
    ensure!(
        before > 0.0 && after > 0.0,
        "the first process served {before} pages and the next {after}"
    );
    println!(
        "  the restored guest's memory is read {:.1} s after its snapshot was asked for: {before} \
         pages from the first remote process, {after} from the next",
        asked.elapsed().as_secs_f64()
    );

    // What it gives back of the chain's is nothing in its next checkpoint.
    let before = kept(&cell.nodes[second]);
    cell.block_on(async {
        run(&client, &id, GIVE_THE_CHAINS).await?;
        let paused = pause(&client, &id, json!({"retention": "node_local"})).await?;
        ensure!(paused == "paused", "the pause answers `{paused}`");
        Ok::<_, String>(())
    })?;
    let given = given_back(&cell.nodes[second], &before)?;
    println!("  its first checkpoint marks {given} pages that it gave back as zero");
    ensure!(
        given >= GIVEN / 4096 / 2,
        "the guest gave {given} pages back, after it removed a file of {GIVEN} bytes"
    );
    cell.block_on(async {
        let resume = model::<ResumeRequest>(json!({}))?;
        client.resume_sandbox(&id, &resume).await.ctx("resume")?;
        holds(&client, &id, &written, "after the first pause").await
    })?;

    // What it writes lies over the chain, and what it gives back comes back as nothing.
    let mut last = written;
    for step in 1..=2 {
        last = cell.block_on(async {
            run(&client, &id, &rewrite(step)).await?;
            run(&client, &id, GIVE_BACK).await?;
            let wrote = sums(&client, &id).await?;
            pause_resume(&client, &id, json!({})).await?;
            holds(&client, &id, &wrote, "after a pause").await?;
            Ok::<_, String>(wrote)
        })?;
    }
    println!(
        "  {} of its restores were paged; its guest gave {} ranges back",
        paged_restores(&cell.nodes[second]),
        of_pager(&cell.nodes[second], "removed_ranges_total")?
    );
    ensure!(
        paged_restores(&cell.nodes[second]) == 4,
        "a resume stood on no pager: {:?}",
        cell.nodes[second].log_lines("control", "a restore's memory is mapped")
    );

    // The checkpoint of a paged guest is a checkpoint like any other.
    cell.block_on(async {
        let artifact = crate::rest::published_snapshot(&client, &id).await?;
        client
            .delete_sandbox(&id)
            .await
            .ctx("end the paged guest")?;
        until("the paged guest ends", STEP, || cell.live_vmms() == 0)?;
        let id = restore_on_other(&cell, &client, &artifact, second).await?;
        holds(&client, &id, &last, "on the first node").await?;
        let (code, _) = sh(&client, &id, "true").await?;
        ensure!(code == 0, "the last guest answered {code}");
        client.delete_sandbox(&id).await.ctx("the delete").map(drop)
    })
}
