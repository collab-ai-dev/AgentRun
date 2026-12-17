//! r2.cold-restores: restores of a published checkpoint, sent through the cell at once, on nodes
//! that hold nothing of it: the first burst's node reads it from the origin, the second's from a
//! peer that the first burst filled, and three more bursts land on both, held. Five bursts in
//! all, each of `AGENTRUN_ACCEPTANCE_COLD_WIDTH` restores (1,000 by default).
//!
//! The checkpoint is made on the [`PRODUCER`] while the other nodes are closed to placement, so
//! the roles are known by construction. Once its source ended, the producer's remote process is
//! stopped: it serves no peer, so the first burst can read from the origin alone.
//!
//! The nodes run the stocks the reference bench keeps and a placement queue that holds the
//! whole burst, so no placed restore meets the queue's bound. Each burst reads, on every node,
//! the control process's scrape merged with the remote process's: what the origin and the peers
//! served, the single flights, the ublk reads and the device stock's hits.
//!
//! The pass condition is a burst of 1,000 on the release's host class behind a 30 ms link to the
//! origin: a smaller width or host is reported, never passed as the release's shape.

mod parse;

use std::time::{Duration, Instant};

use agentrun_sdk::{Client, PageQuery, SandboxId};
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::{Node, TEMPLATE};
use crate::paged::drain;
use crate::runner::Outcome;
use crate::steps::{Ctx, exec, id_of, model};
use parse::Scrape;

/// The burst's width where the environment names none.
const WIDTH: usize = 1000;
/// Bursts in all: one from the origin, one from a peer, three held.
const BURSTS: usize = 5;
/// The node that makes the checkpoint; the others consume it.
const PRODUCER: usize = 0;
/// The release's host class, for a burst of 1,000.
const HOST_MEMORY_GIB: u64 = 256;
/// How long a burst may take to land.
const BURST_BOUND: Duration = Duration::from_secs(900);
/// How long a step outside the bursts may take.
const STEP: Duration = Duration::from_secs(300);
/// The source guest's fill: memory and disk the restores read.
const FILL: &str = "mkdir -p /mnt/mem && (mountpoint -q /mnt/mem || mount -t tmpfs -o size=160m tmpfs /mnt/mem) \
     && dd if=/dev/urandom of=/mnt/mem/fill bs=1M count=128 2>/dev/null \
     && dd if=/dev/urandom of=/var/tmp/fill bs=1M count=64 2>/dev/null && sync";

fn env_number(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|value| *value > 0)
        .unwrap_or(default)
}

fn mem_available() -> u64 {
    std::fs::read_to_string("/proc/meminfo")
        .unwrap_or_default()
        .lines()
        .find_map(|line| {
            line.strip_prefix("MemAvailable:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .map_or(0, |kib| kib << 10)
}

/// Where a burst's restores read the checkpoint from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// The node holds nothing; nothing else does but the origin.
    Origin,
    /// The node holds nothing; the first burst's node holds it whole.
    Peer,
    /// Both consumers hold it.
    Held,
}

impl Source {
    const fn as_str(self) -> &'static str {
        match self {
            Source::Origin => "origin",
            Source::Peer => "peer",
            Source::Held => "held",
        }
    }
}

/// One restore of a burst.
#[derive(Clone, Debug)]
struct Restore {
    /// From the burst's start to the cell's answer.
    answered: Duration,
    /// From the burst's start to the guest's first command.
    ready: Option<Duration>,
    id: Option<SandboxId>,
    /// The status of a refused restore, 0 where none came.
    status: u16,
    error: Option<String>,
}

/// Nearest-rank p50, p99 and the largest, in milliseconds.
fn spread(mut spans: Vec<Duration>) -> Value {
    spans.sort_unstable();
    let rank = |q: f64| -> f64 {
        if spans.is_empty() {
            return 0.0;
        }
        let at = ((q * spans.len() as f64).ceil() as usize).clamp(1, spans.len());
        spans[at - 1].as_secs_f64() * 1000.0
    };
    json!({
        "count": spans.len(),
        "p50_ms": rank(0.50),
        "p99_ms": rank(0.99),
        "max_ms": spans.last().map_or(0.0, |span| span.as_secs_f64() * 1000.0),
    })
}

/// The status a failed SDK call carries, 0 where it carries none.
fn status_of(error: &agentrun_sdk::Error) -> u16 {
    error.status().unwrap_or(0)
}

/// One restore: its answer, then its first command.
async fn restore(client: Client, artifact: String, start: Instant) -> Restore {
    let request = match model(json!({
        "source": {
            "kind": "restore",
            "from": {"kind": "snapshot", "snapshot": artifact},
            "template": TEMPLATE
        }
    })) {
        Ok(request) => request,
        Err(error) => {
            return Restore {
                answered: start.elapsed(),
                ready: None,
                id: None,
                status: 0,
                error: Some(error),
            };
        }
    };
    let answer = client.create_sandbox(&request).await;
    let answered = start.elapsed();
    let created = match answer {
        Ok(created) => created,
        Err(error) => {
            return Restore {
                answered,
                ready: None,
                id: None,
                status: status_of(&error),
                error: Some(error.to_string()),
            };
        }
    };
    let id = match id_of(&created) {
        Ok(id) => id,
        Err(error) => {
            return Restore {
                answered,
                ready: None,
                id: None,
                status: 0,
                error: Some(error),
            };
        }
    };
    match exec(&client, &id, &["sh", "-c", "true"]).await {
        Ok((0, _)) => Restore {
            answered,
            ready: Some(start.elapsed()),
            id: Some(id),
            status: 0,
            error: None,
        },
        Ok((code, out)) => Restore {
            answered,
            ready: None,
            id: Some(id),
            status: 0,
            error: Some(format!("{id}: its first command answered {code}: {out}")),
        },
        Err(error) => Restore {
            answered,
            ready: None,
            id: Some(id),
            status: 0,
            error: Some(error),
        },
    }
}

/// Every node's merged scrape.
fn scrapes(cell: &Cell) -> Vec<Scrape> {
    cell.nodes
        .iter()
        .map(|node| {
            let control = node
                .metrics()
                .map(|metrics| Scrape::parse(&metrics.0))
                .unwrap_or_default();
            let remote = node
                .remote_metrics()
                .map(|metrics| Scrape::parse(&metrics.0))
                .unwrap_or_default();
            control.merge(remote)
        })
        .collect()
}

/// What moved on one node over a burst.
fn moved(node: &Node, before: &Scrape, after: &Scrape) -> Value {
    json!({
        "node": node.setup.name,
        "remote_families_exposed": after.serves("agentrun_remote_"),
        "fetched_bytes": after.moved_by(before, "agentrun_remote_fetched_bytes_total", "kind"),
        "source_attempts": after.moved_by(before, "agentrun_remote_source_attempts_total", "kind"),
        "single_flight_waits": after.moved_by(before, "agentrun_remote_single_flight_waits_total", "kind"),
        "origin_requests": after.moved_by(before, "agentrun_origin_requests_total", "outcome"),
        "peer_dials": after.moved(before, "agentrun_remote_peer_dials_total"),
        "peer_served_bytes": after.moved(before, "agentrun_remote_peer_serve_bytes"),
        "ublk_reads": after.moved(before, "agentrun_remote_ublk_reads_total"),
        "device_stock_hits": after.moved(before, "agentrun_remote_device_stock_hits_total"),
        "pager_pages_served": after.moved(before, "agentrun_pager_pages_served_total"),
        "restores_refused": after.moved_by(before, "agentrun_restores_refused_total", "reason"),
        "restores_held_peak": after.sum("agentrun_restores_held_peak"),
    })
}

/// One burst: `width` restores of `artifact` sent at once through the cell; `first` is the node
/// the origin burst lands on, which a peer burst reads from. Answers its report and its faults.
fn burst(
    cell: &Cell,
    client: &Client,
    artifact: &str,
    width: usize,
    turn: usize,
    source: Source,
    first: usize,
) -> (Value, Vec<String>) {
    let mut faults = Vec::new();
    let before = scrapes(cell);
    let (restores, wall) = cell.block_on(async {
        // The connections stand before the burst.
        let mut warm = JoinSet::new();
        for _ in 0..width.min(256) {
            let client = client.clone();
            warm.spawn(async move { client.list_templates(&PageQuery::default()).await.map(drop) });
        }
        while warm.join_next().await.is_some() {}
        let start = Instant::now();
        let mut sent = JoinSet::new();
        for _ in 0..width {
            sent.spawn(restore(client.clone(), artifact.to_owned(), start));
        }
        let mut restores = Vec::with_capacity(width);
        let bound = tokio::time::timeout(BURST_BOUND, async {
            while let Some(done) = sent.join_next().await {
                if let Ok(done) = done {
                    restores.push(done);
                }
            }
        })
        .await;
        if bound.is_err() {
            sent.abort_all();
        }
        (restores, start.elapsed())
    });
    let after = scrapes(cell);
    let ok = restores
        .iter()
        .filter(|restore| restore.error.is_none())
        .count();
    let mut by_status = std::collections::BTreeMap::<u16, usize>::new();
    for restore in restores.iter().filter(|restore| restore.error.is_some()) {
        *by_status.entry(restore.status).or_default() += 1;
    }
    let answered = spread(restores.iter().map(|restore| restore.answered).collect());
    let ready = spread(
        restores
            .iter()
            .filter_map(|restore| restore.ready)
            .collect(),
    );
    let nodes: Vec<Value> = cell
        .nodes
        .iter()
        .zip(before.iter().zip(&after))
        .map(|(node, (before, after))| moved(node, before, after))
        .collect();
    let fetched = |kind: &str| -> f64 {
        nodes
            .iter()
            .filter_map(|node| node["fetched_bytes"][kind].as_f64())
            .sum()
    };
    let peer_bytes: f64 = nodes
        .iter()
        .filter_map(|node| node["peer_served_bytes"].as_f64())
        .sum();
    println!(
        "cold burst {turn} {}: {width} restores through the cell in {} ms: {ok} ok, {} failed; restore p50 {:.1} p99 {:.1} max {:.1} ms; ready p50 {:.1} p99 {:.1} max {:.1} ms; fetched memory {} rootfs {} bytes, peers served {} bytes",
        source.as_str(),
        wall.as_millis(),
        width - ok,
        answered["p50_ms"].as_f64().unwrap_or(0.0),
        answered["p99_ms"].as_f64().unwrap_or(0.0),
        answered["max_ms"].as_f64().unwrap_or(0.0),
        ready["p50_ms"].as_f64().unwrap_or(0.0),
        ready["p99_ms"].as_f64().unwrap_or(0.0),
        ready["max_ms"].as_f64().unwrap_or(0.0),
        fetched("memory"),
        fetched("rootfs"),
        peer_bytes,
    );
    if ok < width {
        let first: Vec<&str> = restores
            .iter()
            .filter_map(|restore| restore.error.as_deref())
            .take(3)
            .collect();
        faults.push(format!(
            "burst {turn} ({}): {} of {width} restores failed, by status {by_status:?}; the first: {first:?}",
            source.as_str(),
            width - ok
        ));
    }
    if !after.iter().any(|scrape| scrape.serves("agentrun_remote_")) {
        faults.push(format!(
            "burst {turn}: no node's remote process serves its families"
        ));
    }
    let first_name = &cell.nodes[first].setup.name;
    match source {
        Source::Origin => {
            let requests: f64 = nodes[first]["origin_requests"]
                .as_object()
                .into_iter()
                .flat_map(|by_outcome| by_outcome.values())
                .filter_map(Value::as_f64)
                .sum();
            if requests <= 0.0 {
                faults.push(format!(
                    "burst {turn}: {first_name}, which held nothing, made no request of the origin"
                ));
            }
        }
        Source::Peer => {
            let served = nodes[first]["peer_served_bytes"].as_f64().unwrap_or(0.0);
            if served <= 0.0 {
                faults.push(format!(
                    "burst {turn}: a node that held nothing read no byte from its peer \
                     {first_name}, which the first burst filled"
                ));
            }
            let producer = nodes[PRODUCER]["peer_served_bytes"].as_f64().unwrap_or(0.0);
            if producer > 0.0 {
                faults.push(format!(
                    "burst {turn}: the producer served {producer} bytes to a peer after its \
                     remote process stopped"
                ));
            }
        }
        Source::Held => {}
    }
    // The burst's guests end at once.
    let ids: Vec<SandboxId> = restores.iter().filter_map(|restore| restore.id).collect();
    let deleted = cell.block_on(async {
        let start = Instant::now();
        let mut deletes = JoinSet::new();
        for id in ids {
            let client = client.clone();
            deletes.spawn(async move { client.delete_sandbox(&id).await.map(drop) });
        }
        while deletes.join_next().await.is_some() {}
        start.elapsed()
    });
    if crate::node::until("the burst's guests end", STEP, || cell.live_vmms() == 0).is_err() {
        faults.push(format!(
            "burst {turn}: {} VMMs are left after its deletes",
            cell.live_vmms()
        ));
    }
    let report = json!({
        "turn": turn,
        "source": source.as_str(),
        "width": width,
        "ok": ok,
        "failed_by_status": by_status
            .iter()
            .map(|(status, count)| (status.to_string(), json!(count)))
            .collect::<serde_json::Map<_, _>>(),
        "wall_ms": wall.as_secs_f64() * 1000.0,
        "restore": answered,
        "ready": ready,
        "deleted_ms": deleted.as_secs_f64() * 1000.0,
        "nodes": nodes,
    });
    (report, faults)
}

/// Opens or closes node `index` to placement.
fn open(cell: &Cell, index: usize, open: bool) -> Outcome {
    drain(&cell.nodes[index], if open { "DELETE" } else { "POST" })
}

pub fn cold_restores() -> Outcome {
    parse::self_check()?;
    crate::real::needs_real(
        "lazy restores read through the remote process's ublk devices and userfaultfd pagers, which the simulated backend does not map",
    )?;
    let width = env_number("AGENTRUN_ACCEPTANCE_COLD_WIDTH", WIDTH);
    let bursts = env_number("AGENTRUN_ACCEPTANCE_COLD_BURSTS", BURSTS).max(2);
    let release_shape = width >= WIDTH && mem_available() >= HOST_MEMORY_GIB << 30;
    if width >= WIDTH && !release_shape {
        return Err(format!(
            "{}a burst of {width} wants a host of {HOST_MEMORY_GIB} GiB; this one has {} GiB available (set AGENTRUN_ACCEPTANCE_COLD_WIDTH for a smaller burst)",
            crate::real::NEEDS_HOST,
            mem_available() >> 30
        ));
    }
    let lines = format!(
        "{}\n[capacity.memory]\novercommit = 16\n",
        crate::real::own_node_lines(width as u64)
    );
    let mut cell = Cell::new(&CellSetup {
        nodes: 3,
        replicas: 1,
        node: lines,
        ..CellSetup::default()
    })?;
    let client = cell.client(0)?;
    let consumers: Vec<usize> = (0..cell.nodes.len()).filter(|at| *at != PRODUCER).collect();
    let (first, second) = (consumers[0], consumers[1]);
    // The checkpoint, made on the producer with the consumers closed: a guest filled, published
    // to the origin, ended.
    for &at in &consumers {
        open(&cell, at, false)?;
    }
    let artifact = cell.block_on(async {
        let id = id_of(&crate::steps::create_running(&client).await?)?;
        ensure!(
            crate::rest::busy_node(&cell) == Some(PRODUCER),
            "the source runs on node {:?}, not on the producer {PRODUCER}",
            crate::rest::busy_node(&cell)
        );
        let (code, out) = crate::further::sh(&client, &id, FILL).await?;
        ensure!(code == 0, "the source's fill answered {code}: {out}");
        let artifact = crate::rest::published_snapshot(&client, &id).await?;
        client.delete_sandbox(&id).await.ctx("end the source")?;
        Ok::<_, String>(artifact)
    })?;
    crate::node::until("the source ends", STEP, || cell.live_vmms() == 0)?;
    open(&cell, PRODUCER, false)?;
    // The publication is durable once its operation succeeded: the producer's remote process
    // stops, so it serves no peer, and the first burst reads from the origin alone.
    cell.nodes[PRODUCER].stop_remote();
    let mut reports = Vec::new();
    let mut faults = Vec::new();
    for turn in 1..=bursts {
        let source = match turn {
            1 => Source::Origin,
            2 => Source::Peer,
            _ => Source::Held,
        };
        match source {
            Source::Origin => {
                open(&cell, first, true)?;
                open(&cell, second, false)?;
            }
            Source::Peer => {
                open(&cell, first, false)?;
                open(&cell, second, true)?;
            }
            Source::Held => {
                open(&cell, first, true)?;
                open(&cell, second, true)?;
            }
        }
        let (report, burst_faults) = burst(&cell, &client, &artifact, width, turn, source, first);
        reports.push(report);
        faults.extend(burst_faults);
    }
    for at in 0..cell.nodes.len() {
        let _ = open(&cell, at, true);
    }
    eprintln!(
        "{}",
        json!({
            "scenario": "r2.cold-restores",
            "width": width,
            "release_shape": release_shape,
            "origin_link_ms": std::env::var("AGENTRUN_ACCEPTANCE_ORIGIN_RTT_MS").ok(),
            "artifact": artifact,
            "bursts": reports,
        })
    );
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
