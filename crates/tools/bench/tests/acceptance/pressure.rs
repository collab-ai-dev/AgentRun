//! further.01-disk-pressure-bands and v08.relief-across-filesystems: data filesystems of their
//! own, filled to a watermark, and what the node admits and keeps at each pressure level.

use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use serde_json::json;

use crate::ensure;
use crate::fixtures::{FsKind, LoopFs};
use crate::further::{pause, sh};
use crate::node::{Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model, state};

const NORMAL: f64 = 0.0;
const ELEVATED: f64 = 1.0;
const HIGH: f64 = 2.0;
const CRITICAL: f64 = 3.0;
const EVICT_ABOVE: f64 = 0.85;
const HIGH_ABOVE: f64 = 0.90;
const REFUSE_ABOVE: f64 = 0.95;
const MARGIN: f64 = 0.02;

/// A fill between the watermark `enter` and a margin below the next one.
fn middle(enter: f64, next: f64) -> f64 {
    (enter + next - MARGIN) / 2.0
}

/// The node-file lines of data directories `dirs` and, where given, a system directory.
fn node_lines(dirs: &[&Path], system: Option<&Path>) -> String {
    let dirs: Vec<String> = dirs
        .iter()
        .map(|dir| format!("{:?}", dir.display().to_string()))
        .collect();
    let system = system
        .map(|dir| format!("system_dir = {:?}\n", dir.display().to_string()))
        .unwrap_or_default();
    // The overcommit keeps the ledger from refusing before the guard does.
    format!(
        "\n[node]\n{system}data_dirs = [{}]\n[lifecycle]\nsweep_interval_secs = 2\n[capacity.disk]\nusage_refresh_secs = 2\novercommit = 16\n",
        dirs.join(", ")
    )
}

/// Waits up to 5 s for the node's pressure level `wanted`.
fn until_pressure(node: &Node, wanted: f64) -> Outcome {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let level = node.metrics()?.value("agentrun_disk_pressure");
        let Some(level) = level else {
            return Err("the node serves no agentrun_disk_pressure (issue 0085)".to_owned());
        };
        if level == wanted {
            return Ok(());
        }
        ensure!(
            Instant::now() < deadline,
            "the node's pressure is {level}, not {wanted}"
        );
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// A refusal for the disk: 503, naming the disk, not the ledger.
fn refused_for_disk(answer: Result<String, String>, what: &str) -> Outcome {
    match answer {
        Ok(state) => Err(format!("{what} was taken: `{state}`")),
        Err(error) => {
            ensure!(
                error.starts_with("503")
                    && error.to_lowercase().contains("disk")
                    && !error.contains("LEDGER_SHORT"),
                "{what} was refused otherwise than for the disk: {error}"
            );
            Ok(())
        }
    }
}

/// An error's status, code and message, as [`refused_for_disk`] reads it.
fn status_text(error: &agentrun_sdk::Error) -> String {
    format!(
        "{} {} {error}",
        error.status().unwrap_or(0),
        crate::steps::code_of(error)
    )
}

async fn create(client: &Client, class: &str) -> Result<String, String> {
    match client
        .create_sandbox(&model(json!({
            "source": {"kind": "boot", "template": TEMPLATE},
            "class": class
        }))?)
        .await
    {
        Ok(created) => {
            let id = id_of(&created)?;
            let _ = client.delete_sandbox(&id).await;
            Ok(state(&created))
        }
        Err(error) => Err(status_text(&error)),
    }
}

async fn pause_of(client: &Client, id: &SandboxId) -> Result<String, String> {
    match client.pause_sandbox(id, &model(json!({}))?).await {
        Ok(_) => Ok("paused".to_owned()),
        Err(error) => Err(status_text(&error)),
    }
}

async fn resume_of(client: &Client, id: &SandboxId) -> Result<String, String> {
    match client.resume_sandbox(id, &model(json!({}))?).await {
        Ok(resumed) => Ok(state(&resumed)),
        Err(error) => Err(status_text(&error)),
    }
}

const PROBE: &str = "dd if=/dev/urandom of=/root/probe bs=1M count=16 2>/dev/null && sync && md5sum /root/probe | cut -d' ' -f1";

pub fn disk_pressure_bands() -> Outcome {
    crate::real::needs_real("the pressure levels are a real filesystem's fill")?;
    let dir = crate::node::short_dir("dp")?;
    let data = LoopFs::new(dir.path(), "data", 3072, FsKind::Ext4)?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = node_lines(&[&data.mount], None);
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    until_pressure(&node, NORMAL)?;
    let (running, paused, sum) = node.block_on(async {
        let running = id_of(&crate::steps::create_running(&client).await?)?;
        let paused = id_of(&crate::steps::create_running(&client).await?)?;
        let (code, sum) = sh(&client, &paused, PROBE).await?;
        ensure!(code == 0, "the probe answered {code}");
        let state = pause(&client, &paused, json!({})).await?;
        ensure!(state == "paused", "the pause answers `{state}`");
        Ok::<_, String>((running, paused, sum.trim().to_owned()))
    })?;
    // Critical: nothing that adds is admitted; the sandboxes stay.
    data.fill_to(0.97)?;
    until_pressure(&node, CRITICAL)?;
    node.block_on(async {
        refused_for_disk(
            create(&client, "latency_sensitive").await,
            "a create at critical",
        )?;
        refused_for_disk(pause_of(&client, &running).await, "a pause at critical")?;
        refused_for_disk(resume_of(&client, &paused).await, "a resume at critical")?;
        let (code, _) = sh(&client, &running, "true").await?;
        ensure!(
            code == 0,
            "the running sandbox no longer runs commands at critical"
        );
        let read = client.get_sandbox(&paused).await.ctx("get")?;
        ensure!(
            state(&read) == "paused",
            "the paused sandbox is `{}` at critical",
            state(&read)
        );
        Ok::<_, String>(())
    })?;
    // High: best effort is refused, latency sensitive admitted.
    data.fill_to(middle(HIGH_ABOVE, REFUSE_ABOVE))?;
    until_pressure(&node, HIGH)?;
    node.block_on(async {
        match create(&client, "best_effort").await {
            Err(error) if error.starts_with("503") => {}
            other => return Err(format!("a best-effort create at high answered {other:?}")),
        }
        create(&client, "latency_sensitive")
            .await
            .map_err(|e| format!("a latency-sensitive create at high: {e}"))?;
        Ok::<_, String>(())
    })?;
    // Elevated: latency sensitive admitted.
    data.fill_to(middle(EVICT_ABOVE, HIGH_ABOVE))?;
    until_pressure(&node, ELEVATED)?;
    node.block_on(async {
        create(&client, "latency_sensitive")
            .await
            .map_err(|e| format!("a latency-sensitive create at elevated: {e}"))
    })?;
    // Normal: the paused sandbox resumes whole.
    data.fill_to(0.0)?;
    until_pressure(&node, NORMAL)?;
    node.block_on(async {
        let resumed = resume_of(&client, &paused).await?;
        ensure!(
            resumed == "running",
            "the resume at normal answers `{resumed}`"
        );
        let (_, again) = sh(&client, &paused, "md5sum /root/probe | cut -d' ' -f1").await?;
        ensure!(
            again.trim() == sum,
            "the probe reads {} after the resume, not {sum}",
            again.trim()
        );
        Ok(())
    })
}

/// The runs laid out under `<root>/deltas/vms`: each start's `<sandbox>.g<generation>`. A
/// pooled VMM's own directory is made in every root and names no run.
fn runs_in(root: &Path) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(root.join("deltas/vms")) else {
        return Vec::new();
    };
    let mut runs: Vec<String> = dir
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| {
            name.rsplit_once(".g").is_some_and(|(_, generation)| {
                !generation.is_empty() && generation.bytes().all(|byte| byte.is_ascii_digit())
            })
        })
        .collect();
    runs.sort();
    runs
}

/// The shards of `shards` (by their place) that a run of sandbox `id` is laid out in.
fn shards_of(shards: &[&LoopFs], id: &SandboxId) -> Vec<usize> {
    let run = format!("{id}.g");
    (0..shards.len())
        .filter(|&at| {
            runs_in(&shards[at].mount)
                .iter()
                .any(|name| name.starts_with(&run))
        })
        .collect()
}

/// The decoded images in the data directory `data`, each name with its size. A store also keeps
/// marks of its own beside them.
fn images_in(data: &Path) -> Vec<(String, u64)> {
    let entries = std::fs::read_dir(data.join("decoded"));
    entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            let size = entry.metadata().map_or(0, |meta| meta.len());
            (entry.file_name().to_string_lossy().into_owned(), size)
        })
        .filter(|(name, _)| name.ends_with(".img"))
        .collect()
}

/// A template that stands on a copy of [`TEMPLATE`]'s disk in another data directory.
const ELSEWHERE: &str = "base-elsewhere";

/// Holds [`ELSEWHERE`] as a template homed in the data directory `data`: [`TEMPLATE`]'s disk
/// copied (its holes kept) into `data`'s decoded store, and a record beside [`TEMPLATE`]'s that
/// names the copy as its disk base. The node reads a template's record on its first use.
fn home_elsewhere(node: &Node, data: &Path) -> Outcome {
    let templates = node.configuration.node.system_dir.join("templates");
    let held = templates.join(format!("{TEMPLATE}.json"));
    let bytes = std::fs::read(&held).map_err(|e| format!("{}: {e}", held.display()))?;
    let mut record: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", held.display()))?;
    let base = record
        .get("disk_base")
        .and_then(serde_json::Value::as_str)
        .ok_or("the template's record names no disk base")?
        .to_owned();
    let decoded = data.join("decoded");
    std::fs::create_dir_all(&decoded).map_err(|e| format!("{}: {e}", decoded.display()))?;
    let copy = decoded.join(format!("{ELSEWHERE}.img"));
    let copied = std::process::Command::new("cp")
        .arg("--sparse=always")
        .arg(&base)
        .arg(&copy)
        .status()
        .map_err(|e| format!("cp: {e}"))?;
    ensure!(copied.success(), "the copy of {base} answered {copied}");
    record["reference"] = json!(ELSEWHERE);
    record["disk_base"] = json!(copy.display().to_string());
    let bytes = serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?;
    let path = templates.join(format!("{ELSEWHERE}.json"));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Creates a sandbox of `template` by boot; answers it, running.
async fn boot_of(client: &Client, template: &str) -> Result<SandboxId, String> {
    let created = client
        .create_sandbox(&model(json!({
            "source": {"kind": "boot", "template": template},
            "class": "latency_sensitive"
        }))?)
        .await
        .map_err(|error| status_text(&error))?;
    ensure!(
        state(&created) == "running",
        "a boot of {template} answers `{}`",
        state(&created)
    );
    id_of(&created)
}

pub fn relief_across_filesystems() -> Outcome {
    crate::real::needs_real("the summed reading is real filesystems' fill")?;
    let dir = crate::node::short_dir("rf")?;
    let d0 = LoopFs::new(dir.path(), "d0", 3072, FsKind::Ext4)?;
    let d1 = LoopFs::new(dir.path(), "d1", 3072, FsKind::Ext4)?;
    let sys = LoopFs::new(dir.path(), "sys", 2048, FsKind::Ext4)?;
    let system = sys.mount.join("system");
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = node_lines(&[&d0.mount, &d1.mount], Some(&system));
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    let mut faults = Vec::new();
    let shards = [&d0, &d1];
    // The template is decoded in one shard, its home, and a boot of it runs there.
    let homes: Vec<usize> = (0..2)
        .filter(|&at| !images_in(&shards[at].mount).is_empty())
        .collect();
    ensure!(
        homes.len() == 1,
        "{} data shards hold the template's decoded image, not one: {:?}",
        homes.len(),
        shards.map(|shard| images_in(&shard.mount))
    );
    ensure!(
        images_in(&system).is_empty(),
        "the system directory holds a decoded image"
    );
    let (at, other) = (homes[0], 1 - homes[0]);
    let paused = node.block_on(async {
        let id = id_of(&crate::steps::create_running(&client).await?)?;
        let ran = shards_of(&shards, &id);
        ensure!(
            ran == homes,
            "a boot of the template homed in shard {at} runs in shards {ran:?}"
        );
        let state = pause(&client, &id, json!({})).await?;
        ensure!(state == "paused", "the pause answers `{state}`");
        Ok::<_, String>(id)
    })?;
    home_elsewhere(&node, &shards[other].mount)?;
    let home = shards[at];
    home.fill_to(0.96)?;
    std::thread::sleep(Duration::from_secs(5));
    let (used, size) = shards
        .iter()
        .try_fold((0u64, 0u64), |(used, size), shard| {
            shard.guard_bytes().map(|(u, s)| (used + u, size + s))
        })?;
    let summed = used as f64 / size as f64;
    match node.metrics()?.value("agentrun_disk_used_ppm") {
        Some(ppm) => ensure!(
            (ppm / 1e6 - summed).abs().total_cmp(&0.02).is_lt(),
            "the node reads {:.3} of its data filesystems used, their sum {summed:.3}",
            ppm / 1e6
        ),
        None => faults.push("the node serves no agentrun_disk_used_ppm (issue 0085)".to_owned()),
    }
    // A start tied to the full home, by the template's images or by the pause's hold, is
    // refused root_full and lays nothing out.
    let root_full = |answer: &Result<String, String>| {
        matches!(answer, Err(error)
            if error.starts_with("503")
                && error.contains("data directory")
                && !error.contains("LEDGER_SHORT"))
    };
    let before = shards.map(|shard| runs_in(&shard.mount));
    let refused = node.block_on(create(&client, "latency_sensitive"));
    if !root_full(&refused) {
        faults.push(format!(
            "a boot tied to the full home answered {refused:?}, not root_full"
        ));
    }
    let resumed = node.block_on(resume_of(&client, &paused));
    if !root_full(&resumed) {
        faults.push(format!(
            "a resume tied to its hold in the full home answered {resumed:?}, not root_full"
        ));
    }
    let after = shards.map(|shard| runs_in(&shard.mount));
    ensure!(
        before == after,
        "the refused starts laid out runs: {before:?} then {after:?}"
    );
    // A start tied to the other shard runs there while the home is full.
    node.block_on(async {
        let id = boot_of(&client, ELSEWHERE)
            .await
            .map_err(|e| format!("a boot of a template homed in shard {other}: {e}"))?;
        let ran = shards_of(&shards, &id);
        let _ = client.delete_sandbox(&id).await;
        ensure!(
            ran == [other],
            "a boot of a template homed in shard {other} runs in shards {ran:?}"
        );
        Ok::<_, String>(())
    })?;
    home.fill_to(0.0)?;
    std::thread::sleep(Duration::from_secs(5));
    node.block_on(async {
        let id = boot_of(&client, TEMPLATE)
            .await
            .map_err(|e| format!("a boot after the home emptied: {e}"))?;
        let ran = shards_of(&shards, &id);
        let _ = client.delete_sandbox(&id).await;
        ensure!(
            ran == homes,
            "a boot after the home emptied runs in shards {ran:?}, not its home {at}"
        );
        let read = client.get_sandbox(&paused).await.ctx("get")?;
        ensure!(
            state(&read) == "paused",
            "the paused sandbox is `{}`",
            state(&read)
        );
        Ok::<_, String>(())
    })?;
    // Every boot and resume of a standalone node is tied; where a start tied to nothing goes is
    // proved by the node's unit tests.
    println!(
        "a start tied to nothing is not exercised here: its ranking is covered by the unit tests"
    );
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
