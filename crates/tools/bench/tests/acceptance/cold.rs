//! r2.cold-restores: restores of a published checkpoint, sent through the cell at once, on nodes
//! that hold nothing of it: the first burst's node reads it from the origin, the second's from a
//! peer that the first burst filled, and three more bursts land on both, held. Five bursts in
//! all, each of `AGENTRUN_ACCEPTANCE_COLD_WIDTH` restores (two for each CPU by default).
//!
//! The checkpoint is made on the [`PRODUCER`] while the other nodes are closed to placement, so
//! the roles are known by construction. Once its source ended, the producer's remote process is
//! stopped: it serves no peer, so the first burst can read from the origin alone.
//!
//! Two cases a burst: a restore ends at the cell's answer, and then each restored guest reads its
//! whole fill back, memory and disk, and must read the source's MD5 sums; the read-back case
//! holds each remote process's peak resident set, reset before the burst. The restores are sent
//! once over connections opened before the clock starts, so a refusal is counted by its status.
//! The producer and a consumer closed to placement must hold none of a burst's guests.
//!
//! The nodes run the stocks the reference bench keeps and a placement queue that holds the
//! whole burst, so no placed restore meets the queue's bound. Each burst reads, on every node,
//! the control process's scrape merged with the remote process's: what the origin and the peers
//! served, the single flights, the ublk reads and the device stock's hits.
//!
//! What it shows is where each burst's bytes come from and that every guest reads the source's.
//! The cell's origin is a directory of the host: the times say nothing of an origin that a link
//! puts 30 ms away.

pub(crate) mod parse;

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::node::{Node, TEMPLATE};
use crate::paged::drain;
use crate::runner::Outcome;
use crate::steps::{Ctx, exec, id_of, model};
use parse::Scrape;

/// The burst's width for each CPU where the environment names none.
const WIDTH_PER_CPU: usize = 2;
/// Bursts in all: one from the origin, one from a peer, three held.
const BURSTS: usize = 5;
/// The node that makes the checkpoint; the others consume it.
const PRODUCER: usize = 0;
/// What a restored guest may take of the host's memory.
const GUEST_MEMORY: u64 = 256 << 20;
/// How long a burst may take to land.
const BURST_BOUND: Duration = Duration::from_secs(900);
/// How long a step outside the bursts may take.
const STEP: Duration = Duration::from_secs(300);
/// The source guest's fill: memory and disk the restores read.
const FILL: &str = "mkdir -p /mnt/mem && (mountpoint -q /mnt/mem || mount -t tmpfs -o size=160m tmpfs /mnt/mem) \
     && dd if=/dev/urandom of=/mnt/mem/fill bs=1M count=128 2>/dev/null \
     && dd if=/dev/urandom of=/var/tmp/fill bs=1M count=64 2>/dev/null && sync";
/// The fill read back whole: the memory fill's bytes and the disk fill's, by their MD5 sums.
/// The source's sums are the reference; every restored guest must read the same.
const READ_BACK: &str = "md5sum /mnt/mem/fill /var/tmp/fill";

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
#[derive(Clone, Debug, Default)]
struct Restore {
    /// From the burst's start to the cell's answer.
    answered: Duration,
    /// From the burst's start to the guest's first command.
    ready: Option<Duration>,
    /// From the burst's start to the guest's read-back of its whole fill, its sums the source's.
    read_back: Option<Duration>,
    id: Option<SandboxId>,
    /// The status of a refused restore, 0 where none came.
    status: u16,
    error: Option<String>,
}

/// The MD5 sums of a read-back's answer, one a line, in its order.
fn sums_of(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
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

/// One restore, sent once by a client that never retries, so a refusal is the restore's answer
/// and counted by its status: its answer, its first command, then its read-back of the whole
/// fill, whose sums must be `sums`, the source's.
async fn restore(client: Client, artifact: String, sums: Vec<String>, start: Instant) -> Restore {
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
                error: Some(error),
                ..Restore::default()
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
                status: status_of(&error),
                error: Some(error.to_string()),
                ..Restore::default()
            };
        }
    };
    let id = match id_of(&created) {
        Ok(id) => id,
        Err(error) => {
            return Restore {
                answered,
                error: Some(error),
                ..Restore::default()
            };
        }
    };
    let mut restore = Restore {
        answered,
        id: Some(id),
        ..Restore::default()
    };
    match exec(&client, &id, &["sh", "-c", "true"]).await {
        Ok((0, _)) => restore.ready = Some(start.elapsed()),
        Ok((code, out)) => {
            restore.error = Some(format!("{id}: its first command answered {code}: {out}"));
            return restore;
        }
        Err(error) => {
            restore.error = Some(format!("{id}: its first command: {error}"));
            return restore;
        }
    }
    match exec(&client, &id, &["sh", "-c", READ_BACK]).await {
        Ok((0, out)) if sums_of(&out) == sums => restore.read_back = Some(start.elapsed()),
        Ok((0, out)) => {
            restore.error = Some(format!(
                "{id}: its read-back's sums {:?} are not the source's {sums:?}",
                sums_of(&out)
            ));
        }
        Ok((code, out)) => {
            restore.error = Some(format!("{id}: its read-back answered {code}: {out}"));
        }
        Err(error) => restore.error = Some(format!("{id}: its read-back: {error}")),
    }
    restore
}

/// The remote process of each node: its peak resident set reset, so a reading after a burst is
/// that burst's peak. Answers the nodes whose peak could not be reset, each with why.
fn reset_remote_peaks(cell: &Cell) -> Vec<String> {
    cell.nodes
        .iter()
        .filter_map(|node| {
            let pid = node.remote_pid()?;
            std::fs::write(format!("/proc/{pid}/clear_refs"), "5")
                .err()
                .map(|error| {
                    format!(
                        "{}'s remote process ({pid}): its peak was not reset: {error}",
                        node.setup.name
                    )
                })
        })
        .collect()
}

/// The peak resident set of `node`'s remote process since its last reset, in bytes.
fn remote_peak(node: &Node) -> Option<u64> {
    let pid = node.remote_pid()?;
    std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()?
        .lines()
        .find_map(|line| {
            line.strip_prefix("VmHWM:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .map(|kib| kib << 10)
}

/// Every node's merged scrape.
pub(crate) fn scrapes(cell: &Cell) -> Vec<Scrape> {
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
        "remote_proportional_set_bytes": after.sum("agentrun_remote_proportional_set_bytes"),
        // Read after the read-back: the burst's peak, the read-back case's figure.
        "remote_peak_bytes": remote_peak(node),
    })
}

/// The nodes a burst's restores may land on.
fn open_to(source: Source, first: usize, second: usize) -> Vec<usize> {
    match source {
        Source::Origin => vec![first],
        Source::Peer => vec![second],
        Source::Held => vec![first, second],
    }
}

/// One burst: `width` restores of `artifact` sent at once through the cell, each read back
/// against the source's `sums`; `first` is the node the origin burst lands on, which a peer
/// burst reads from, and `second` the other consumer. Answers its report and its faults.
#[allow(clippy::too_many_arguments)]
fn burst(
    cell: &Cell,
    client: &Client,
    artifact: &str,
    sums: &[String],
    width: usize,
    turn: usize,
    source: Source,
    (first, second): (usize, usize),
) -> (Value, Vec<String>) {
    let mut faults = reset_remote_peaks(cell);
    let before = scrapes(cell);
    let (restores, wall, connected, hung) = cell.block_on(async {
        // A connection for each restore stands before the clock starts.
        let connected = crate::steps::open_connections(client, width).await;
        let start = Instant::now();
        let mut sent = JoinSet::new();
        for _ in 0..width {
            sent.spawn(restore(
                client.clone(),
                artifact.to_owned(),
                sums.to_vec(),
                start,
            ));
        }
        let mut restores = Vec::with_capacity(width);
        let ended = std::cell::RefCell::new(BTreeSet::new());
        let all = async {
            while let Some(done) = sent.join_next().await {
                if let Ok(done) = done {
                    (ended.borrow_mut()).extend(done.id.as_ref().map(ToString::to_string));
                    restores.push(done);
                }
            }
        };
        let look = || crate::hung::look(&cell.nodes, &ended.borrow());
        let (_, hung) = crate::hung::watched(BURST_BOUND / 2, BURST_BOUND, all, look).await;
        // Those that did not end are given up with their set.
        drop(sent);
        (restores, start.elapsed(), connected, hung)
    });
    for what in &hung {
        println!("burst {turn}: {what}");
    }
    if connected < width {
        faults.push(format!(
            "burst {turn}: only {connected} of {width} connections opened before the burst"
        ));
    }
    if restores.len() < width {
        faults.push(format!(
            "burst {turn}: {} of {width} restores did not end within {} s",
            width - restores.len(),
            BURST_BOUND.as_secs()
        ));
    }
    // The nodes the burst could not land on hold none of its guests: the producer, whose remote
    // process stopped, and a consumer closed to placement.
    let open = open_to(source, first, second);
    for (at, node) in cell.nodes.iter().enumerate() {
        let held = node.live_vmms();
        if !open.contains(&at) && held > 0 {
            faults.push(format!(
                "burst {turn}: {} holds {held} guests, though the burst could not land there{}",
                node.setup.name,
                if at == PRODUCER {
                    " (the producer)"
                } else {
                    ""
                }
            ));
        }
    }
    let after = scrapes(cell);
    let ok = restores
        .iter()
        .filter(|restore| restore.error.is_none())
        .count();
    let read_back = spread(
        restores
            .iter()
            .filter_map(|restore| restore.read_back)
            .collect(),
    );
    let mut by_status = std::collections::BTreeMap::<u16, usize>::new();
    // The restores the cell did not create, by the status they answered (0: no answer).
    for restore in restores
        .iter()
        .filter(|restore| restore.id.is_none() && restore.error.is_some())
    {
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
    let peak: f64 = nodes
        .iter()
        .filter_map(|node| node["remote_peak_bytes"].as_f64())
        .fold(0.0, f64::max);
    let ms = |spread: &Value, key: &str| spread[key].as_f64().unwrap_or(0.0);
    println!(
        "cold burst {turn} {}: {width} restores through the cell in {} ms: {ok} ok, {} failed; restore p50 {:.1} p99 {:.1} max {:.1} ms; ready p50 {:.1} p99 {:.1} max {:.1} ms; read-back p50 {:.1} p99 {:.1} max {:.1} ms; fetched memory {} rootfs {} bytes, peers served {} bytes; remote process peak {} MiB",
        source.as_str(),
        wall.as_millis(),
        width - ok,
        ms(&answered, "p50_ms"),
        ms(&answered, "p99_ms"),
        ms(&answered, "max_ms"),
        ms(&ready, "p50_ms"),
        ms(&ready, "p99_ms"),
        ms(&ready, "max_ms"),
        ms(&read_back, "p50_ms"),
        ms(&read_back, "p99_ms"),
        ms(&read_back, "max_ms"),
        fetched("memory"),
        fetched("rootfs"),
        peer_bytes,
        (peak as u64) >> 20,
    );
    // Each failed restore by the step it failed at: not created (by its status), its first
    // command, or its read-back.
    let refused: usize = by_status.values().sum();
    let unready = restores
        .iter()
        .filter(|restore| restore.id.is_some() && restore.ready.is_none())
        .count();
    let unread = restores
        .iter()
        .filter(|restore| restore.ready.is_some() && restore.error.is_some())
        .count();
    if ok < width {
        let first: Vec<&str> = restores
            .iter()
            .filter_map(|restore| restore.error.as_deref())
            .take(3)
            .collect();
        faults.push(format!(
            "burst {turn} ({}): {} of {width} restores failed: {refused} not created, by status {by_status:?}; {unready} with no first command; {unread} whose read-back was not the source's fill; the first: {first:?}",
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
    let (deleted, undeleted) = cell.block_on(async {
        let start = Instant::now();
        let mut deletes = JoinSet::new();
        for id in ids {
            let client = client.clone();
            deletes.spawn(async move {
                client
                    .delete_sandbox(&id)
                    .await
                    .map(drop)
                    .map_err(|error| format!("{id}: {error}"))
            });
        }
        let mut undeleted = Vec::new();
        while let Some(done) = deletes.join_next().await {
            match done {
                Ok(Ok(())) => {}
                Ok(Err(error)) => undeleted.push(error),
                Err(error) => undeleted.push(error.to_string()),
            }
        }
        (start.elapsed(), undeleted)
    });
    if !undeleted.is_empty() {
        faults.push(format!(
            "burst {turn}: {} deletes failed, the first: {:?}",
            undeleted.len(),
            undeleted.iter().take(3).collect::<Vec<_>>()
        ));
    }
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
        "read_back": read_back,
        "read_back_failed": unread,
        "connections_opened": connected,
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
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let width = env_number("AGENTRUN_ACCEPTANCE_COLD_WIDTH", WIDTH_PER_CPU * cpus);
    let bursts = env_number("AGENTRUN_ACCEPTANCE_COLD_BURSTS", BURSTS).max(2);
    let wanted = width as u64 * GUEST_MEMORY;
    if mem_available() < wanted {
        return Err(format!(
            "{}a burst of {width} wants {} GiB; this host has {} GiB available (set AGENTRUN_ACCEPTANCE_COLD_WIDTH for a smaller burst)",
            crate::real::NEEDS_HOST,
            wanted >> 30,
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
    // The bursts' client sends each restore once: a refusal is the restore's answer, counted by
    // its status, never retried into a later success. A call waits as long as the burst may.
    let once = cell.client_once_within(0, BURST_BOUND)?;
    let consumers: Vec<usize> = (0..cell.nodes.len()).filter(|at| *at != PRODUCER).collect();
    let (first, second) = (consumers[0], consumers[1]);
    // The checkpoint, made on the producer with the consumers closed: a guest filled, published
    // to the origin, ended.
    for &at in &consumers {
        open(&cell, at, false)?;
    }
    let (artifact, sums) = cell.block_on(async {
        let id = id_of(&crate::steps::create_running(&client).await?)?;
        ensure!(
            crate::rest::busy_node(&cell) == Some(PRODUCER),
            "the source runs on node {:?}, not on the producer {PRODUCER}",
            crate::rest::busy_node(&cell)
        );
        let (code, out) = crate::further::sh(&client, &id, FILL).await?;
        ensure!(code == 0, "the source's fill answered {code}: {out}");
        let (code, out) = crate::further::sh(&client, &id, READ_BACK).await?;
        let sums = sums_of(&out);
        ensure!(
            code == 0 && sums.len() == 2,
            "the source's read of its fill answered {code}: {out}"
        );
        let artifact = crate::rest::published_snapshot(&client, &id).await?;
        client.delete_sandbox(&id).await.ctx("end the source")?;
        Ok::<_, String>((artifact, sums))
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
        let (report, burst_faults) = burst(
            &cell,
            &once,
            &artifact,
            &sums,
            width,
            turn,
            source,
            (first, second),
        );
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
            "origin": "a directory of the host",
            "artifact": artifact,
            "bursts": reports,
        })
    );
    ensure!(faults.is_empty(), "{}", faults.join("; "));
    Ok(())
}
