//! r1.burst.1000: 1,000 creates at once of 2 vCPU / 4 GiB startup checkpoints on one node of
//! the release's host class.
//!
//! Two arms: `spread` sends its creates over the kit's twenty application templates in turn, and
//! `one` all over one of them. Each arm runs three times, in turn: `cold`, every file the node
//! reads evicted from the page cache first (its system and data directories, its artifact root
//! and the kits' images); `first-reads`, evicted and then each flat image's first reads read back
//! in; and `whole`, evicted and then every extent each flat image holds data in read back in (a
//! hole reads as zeros from no disk, so warming it would only spend memory). Only those files are
//! evicted: the host is shared, and its whole cache is not the run's to drop. A connection for
//! each create is open before the clock starts, so the burst arrives at once.
//!
//! Four times a guest, each from the burst's start: `create` (the node API's answer, which is
//! the guest's agent ready), `ready` (the gateway answers a ping through the node's ingress),
//! `shell` (a command run through the image's shell service answers its computed line) and
//! `usable` (the business service answers its own template's ID). The burst's time runs to its
//! last guest's end, not to its last create's answer. Every create must be served from the
//! startup checkpoint. Every call a create makes is kept as runs of consecutive calls of one step
//! that ended alike; each burst prints the runs of its slowest guests.
//!
//! The host's `MemAvailable` is read before the burst and at the end of a 120 s idle window: the
//! difference, over the sandboxes created, with the stock of empty VMMs counted apart, is the
//! idle cost of a guest. It is split by part from the same two readings: what the cgroup leaves
//! of the VMMs that run a VM are charged (anonymous, page cache, shared and kernel memory, and the
//! rest of the leaf), what the node's own processes grew by, and the rest, which no leaf or node
//! process holds. A warmed arm's readings both hold what its warming read, so its cost compares
//! only with another warmed arm's. Then each guest is written a mark that names its sandbox, its
//! CPUs, memory and clock are read, and once every guest holds its mark each mark is read back.
//! Then 1,000 deletes at once, each timed; no sandbox of the burst may stay listed and every VMM
//! must end.
//!
//! Before the first burst the startup builds must have settled (no settle command of theirs
//! failed, went unrun or ran past its bound), and each template is probed once: a create,
//! followed until usable, then deleted, and its flat memory image must hold first reads within a
//! minute.
//!
//! Every step of a guest is asked again a [`POLL`] apart until [`USABLE_BOUND`]; each call of a
//! guest's service is bounded by [`app::CALL`] within it, so an exchange that hangs is asked
//! again. Each send of a create is one request (the client retries nothing of its own): a refusal
//! for capacity fails the create at once (the burst is under the node's restore bound, so nothing
//! frees any), and another retryable refusal is sent again and counted. Each burst prints how many
//! were, and its failures by class.
//!
//! The node runs two data directories, one on each of the host's two data disks: under the run's
//! directory and under `AGENTRUN_ACCEPTANCE_DATA_DISK`, and a starts lane of 256.

mod app;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_sdk::data_plane::DataPlaneTarget;
use agentrun_sdk::models::{Sandbox, ServedFrom};
use agentrun_sdk::{Client, PageQuery, SandboxId, SandboxQuery};
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::ensure;
use crate::node::{Host, Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::{exec, id_of};
use app::{AppTemplate, Kit, class_of};

const CREATES: usize = 1000;
const VCPUS: u32 = 2;
const MEM_MIB: u64 = 4096;
const CREATE_BOUND: Duration = Duration::from_secs(1200);
/// How long a guest may take to be usable after its create answered.
const USABLE_BOUND: Duration = Duration::from_secs(300);
/// The pause between two asks of a guest's step.
const POLL: Duration = Duration::from_millis(100);
/// How long a probed template's flat memory image may take to hold its first reads.
const FIRST_READS_BOUND: Duration = Duration::from_secs(60);
/// The failure classes a burst prints, the most frequent first.
const CLASSES_SHOWN: usize = 8;
/// The release's host class.
const HOST_MEMORY_GIB: u64 = 256;
/// Sandboxes marked, read or deleted at once outside the burst.
const WAVE: usize = 100;
/// The starts lane's places.
const STARTS_LANE: u32 = 256;
/// The application templates the spread arm is over.
const KIT_TEMPLATES: usize = 20;
/// The most runs of calls a guest keeps.
const RUNS_KEPT: usize = 128;
/// The slowest guests whose runs a burst prints.
const TAIL_SHOWN: usize = 10;
/// How far a guest's clock may stand from the host's, in seconds.
const CLOCK_SKEW_SECS: u64 = 5;
/// How long the deletes' residue may take to go.
const RESIDUE_BOUND: Duration = Duration::from_secs(300);
/// The failures of one kind a fault names.
const SHOWN: usize = 3;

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

/// The node's stock of empty VMMs: how many, and the memory their leaves are charged.
fn stock(node: &Node) -> (usize, u64) {
    match &node.host {
        Host::Real(host) => host.stock(),
        Host::Sim(_) => (0, 0),
    }
}

/// The processes of the node binary on the host: this node's (its command line names this node's
/// directory) by their proportional set, and every other, by its process ID and command line. A
/// process is matched by its executable's path, never by its kernel name.
#[derive(Debug, Default)]
struct NodeProcesses {
    /// The proportional set of this node's processes, in bytes.
    own_pss: u64,
    /// The other nodes' processes.
    others: Vec<String>,
}

fn node_processes(node: &Node) -> NodeProcesses {
    let mut found = NodeProcesses::default();
    let Ok(kit) = crate::real::kit() else {
        return found;
    };
    let binary = std::fs::canonicalize(&kit.agentrund).unwrap_or_else(|_| kit.agentrund.clone());
    let own = node.root.display().to_string();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return found;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        if std::fs::read_link(entry.path().join("exe")).ok().as_ref() != Some(&binary) {
            continue;
        }
        let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let cmdline = String::from_utf8_lossy(&cmdline).replace('\0', " ");
        if cmdline.contains(&own) {
            found.own_pss += std::fs::read_to_string(entry.path().join("smaps_rollup"))
                .ok()
                .and_then(|text| app::kib_of(&text, "Pss"))
                .map_or(0, |kib| kib << 10);
        } else {
            found.others.push(format!("{pid}: {}", cmdline.trim()));
        }
    }
    found.others.sort();
    found
}

/// Each block device's read-ahead as the burst starts, grouped by its value: a host tuning
/// service may change it after a device is added.
fn read_ahead() -> String {
    let Ok(entries) = std::fs::read_dir("/sys/block") else {
        return "unread".to_owned();
    };
    let mut by_value: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    for entry in entries.flatten() {
        if let Some(kib) = std::fs::read_to_string(entry.path().join("queue/read_ahead_kb"))
            .ok()
            .and_then(|kib| kib.trim().parse().ok())
        {
            by_value
                .entry(kib)
                .or_default()
                .push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    by_value
        .into_iter()
        .map(|(kib, mut devices)| {
            devices.sort();
            let first: Vec<&str> = devices.iter().take(4).map(String::as_str).collect();
            format!(
                "{kib} KiB on {} devices ({})",
                devices.len(),
                first.join(" ")
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_secs())
}

/// Raises the soft limit of open files to the hard one: a thousand guests' connections.
fn raise_open_files() {
    let limit = rustix::process::getrlimit(rustix::process::Resource::Nofile);
    let _ = rustix::process::setrlimit(
        rustix::process::Resource::Nofile,
        rustix::process::Rlimit {
            current: limit.maximum,
            maximum: limit.maximum,
        },
    );
}

/// The page cache a burst starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cache {
    /// Every file the node reads evicted.
    Cold,
    /// Evicted, then each flat image's first reads read back in.
    FirstReads,
    /// Evicted, then every extent each flat image holds data in read back in.
    Whole,
}

impl Cache {
    /// The arms' turns, in order.
    const TURNS: [Cache; 3] = [Cache::Cold, Cache::FirstReads, Cache::Whole];

    const fn as_str(self) -> &'static str {
        match self {
            Cache::Cold => "cold",
            Cache::FirstReads => "first-reads",
            Cache::Whole => "whole",
        }
    }
}

/// What the cgroup leaves of the node's VMMs that run a VM are charged, in bytes, by part: the
/// stock's leaves are left out, so the stock is counted apart.
#[derive(Clone, Copy, Debug, Default)]
struct Charged {
    vmms: usize,
    current: u64,
    parts: app::MemoryParts,
}

/// One reading of the host a guest's idle cost is the difference of two of.
#[derive(Clone, Copy, Debug, Default)]
struct Reading {
    /// The host's `MemAvailable`, in bytes.
    available: u64,
    /// The stock of empty VMMs: how many, and their leaves' charge.
    stock: (usize, u64),
    charged: Charged,
    /// The proportional set of the node's own processes, in bytes.
    node: u64,
}

/// The leaves of the node's VMMs that run a VM, summed.
fn charged(node: &Node) -> Charged {
    let Host::Real(host) = &node.host else {
        return Charged::default();
    };
    let mut charged = Charged::default();
    for vmm in host.live() {
        let leaf = host.leaf(vmm);
        let Some(current) = std::fs::read_to_string(leaf.join("memory.current"))
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
        else {
            continue;
        };
        charged.vmms += 1;
        charged.current += current;
        if let Ok(stat) = std::fs::read_to_string(leaf.join("memory.stat")) {
            charged.parts.add(&app::memory_parts(&stat));
        }
    }
    charged
}

/// The host as it stands: its available memory, the stock, the live VMMs' leaves and the node's
/// own processes.
fn reading(node: &Node) -> Reading {
    Reading {
        available: mem_available(),
        stock: stock(node),
        charged: charged(node),
        node: node_processes(node).own_pss,
    }
}

/// A guest's idle cost by part, in MiB, as JSON: from `before` the burst to `after` its idle
/// window, over the `created` sandboxes, the stock's change taken out. `host` is the host's
/// `MemAvailable` given; `leaves` what the live VMMs' leaves are charged, by part (`other` the
/// leaves' charge no part names); `node` the node's own processes' growth; `rest` what the host
/// gave that no leaf or node process holds.
fn idle_cost(before: &Reading, after: &Reading, created: usize) -> Value {
    let per_guest = |bytes: i128| -> f64 {
        if created == 0 {
            return 0.0;
        }
        let mib = bytes as f64 / created as f64 / f64::from(1u32 << 20);
        (mib * 10.0).round() / 10.0
    };
    let grew = |after: u64, before: u64| i128::from(after) - i128::from(before);
    let host = grew(before.available, after.available) - grew(after.stock.1, before.stock.1);
    let leaves = grew(after.charged.current, before.charged.current);
    let (end, start) = (&after.charged.parts, &before.charged.parts);
    let anon = grew(end.anon, start.anon);
    let file = grew(end.file, start.file);
    let shmem = grew(end.shmem, start.shmem);
    let kernel = grew(end.kernel, start.kernel);
    let node = grew(after.node, before.node);
    json!({
        "host": per_guest(host),
        "leaves": per_guest(leaves),
        "anon": per_guest(anon),
        "page_cache": per_guest(file - shmem),
        "shmem": per_guest(shmem),
        "kernel": per_guest(kernel),
        "other": per_guest(leaves - anon - file - kernel),
        "node": per_guest(node),
        "rest": per_guest(host - leaves - node),
        "created": created,
        "vmms_before": before.charged.vmms,
        "vmms_after": after.charged.vmms,
    })
}

/// A create of `template`'s startup checkpoint that takes no stock.
fn startup_restore(template: &str) -> Result<agentrun_sdk::models::CreateSandboxRequest, String> {
    serde_json::from_value(json!({
        "source": {"kind": "restore", "from": {"kind": "startup"}, "template": template},
        "delivery": {"warm": "never"}
    }))
    .map_err(|e| e.to_string())
}

/// A guest's calls, as runs of consecutive calls of one step that ended alike: at most
/// [`RUNS_KEPT`] runs; past them a call is counted only where it extends the last run.
#[derive(Clone, Debug, Default)]
struct Runs(Vec<(&'static str, String, u32)>);

impl Runs {
    fn record(&mut self, step: &'static str, ended: &str) {
        if let Some((last, how, calls)) = self.0.last_mut()
            && *last == step
            && how.as_str() == ended
        {
            *calls += 1;
        } else if self.0.len() < RUNS_KEPT {
            self.0.push((step, ended.to_owned(), 1));
        }
    }

    /// The calls of each step.
    fn calls_by_step(&self) -> BTreeMap<&'static str, u32> {
        let mut calls = BTreeMap::new();
        for (step, _, count) in &self.0 {
            *calls.entry(*step).or_default() += count;
        }
        calls
    }

    fn to_json(&self) -> Value {
        Value::Array(
            self.0
                .iter()
                .map(|(step, ended, calls)| json!({"step": step, "ended": ended, "calls": calls}))
                .collect(),
        )
    }
}

/// Asks `$call` (an expression that awaits to a `Result<_, String>`) until it answers, a
/// [`POLL`] apart, until `$deadline`, each call kept in `$runs` under `$step`: its answer, or the
/// last error it gave.
macro_rules! until {
    ($runs:expr, $step:literal, $deadline:expr, $call:expr) => {
        loop {
            let error = match $call {
                Ok(answer) => {
                    $runs.record($step, "ok");
                    break Ok(answer);
                }
                Err(error) => error,
            };
            $runs.record($step, &error);
            if Instant::now() + POLL >= $deadline {
                break Err::<_, String>(error);
            }
            tokio::time::sleep(POLL).await;
        }
    };
}

/// `step`, bounded by `deadline`.
async fn within<T>(
    deadline: Instant,
    step: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let left = deadline
        .saturating_duration_since(Instant::now())
        .max(Duration::from_millis(1));
    tokio::time::timeout(left, step)
        .await
        .unwrap_or_else(|_| Err("no answer within the step's bound".to_owned()))
}

/// Whether a create refused with `status`, its body's `retryable` and its `code` is sent again:
/// a retryable refusal is, for a reason the burst can outlast (a full lane), but not one for
/// capacity: the burst is under the node's restore bound, so within it nothing frees any.
fn sent_again(status: Option<u16>, retryable: bool, code: &str) -> bool {
    (status == Some(503) || retryable) && code != "capacity_unavailable"
}

/// The creates' own check of which refusals are sent again.
fn sent_again_self_check() -> Outcome {
    let cases = [
        (Some(503), true, "capacity_unavailable", false),
        (Some(503), false, "capacity_unavailable", false),
        (Some(503), false, "lane_full", true),
        (Some(429), true, "rate_limited", true),
        (Some(400), false, "invalid_request", false),
        (None, false, "", false),
    ];
    for (status, retryable, code, again) in cases {
        ensure!(
            sent_again(status, retryable, code) == again,
            "a create refused {status:?} `{code}` (retryable {retryable}) is {}sent again",
            if again { "not " } else { "" }
        );
    }
    Ok(())
}

/// A create of `template`'s startup checkpoint, sent again while the node answers it a refusal
/// [`sent_again`] holds, up to `deadline`; `retried` counts those answers. Any other refusal is
/// the create's failure at once.
async fn create(
    client: &Client,
    template: &str,
    deadline: Instant,
    retried: &mut usize,
    runs: &mut Runs,
) -> Result<Sandbox, String> {
    let request = startup_restore(template)?;
    loop {
        match client.create_sandbox(&request).await {
            Ok(created) => {
                runs.record("create", "ok");
                return Ok(created);
            }
            Err(error) => {
                let class = class_of(&error);
                runs.record("create", &class);
                let retryable = error.body().is_some_and(|body| body.retryable);
                let code = crate::steps::code_of(&error);
                if sent_again(error.status(), retryable, &code) && Instant::now() < deadline {
                    *retried += 1;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                return Err(class);
            }
        }
    }
}

/// One guest's times, each from the burst's start, and how its create was served.
#[derive(Clone, Debug)]
struct Times {
    id: SandboxId,
    create: Duration,
    ready: Duration,
    shell: Duration,
    usable: Duration,
    served_from: Option<ServedFrom>,
    wrong_template: bool,
}

/// The ports the kit's guests answer on: the gateway's and the business service's.
type Ports = Option<(u16, u16)>;

/// Why a guest of the burst failed: its sandbox where it was created, and the failure's class.
type Failed = (Option<SandboxId>, String);

/// One guest of a burst: how many times its create was answered retryable, its calls, and its
/// times or its failure.
struct Guest {
    retried: usize,
    runs: Runs,
    outcome: Result<Times, Failed>,
}

/// One guest of the burst: its create, then its readiness and usability.
async fn guest(
    client: Client,
    template: AppTemplate,
    ports: Ports,
    start: Instant,
    deadline: Instant,
) -> Guest {
    let mut retried = 0;
    let mut runs = Runs::default();
    let outcome = guest_steps(
        &client,
        &template,
        ports,
        start,
        deadline,
        &mut retried,
        &mut runs,
    )
    .await;
    Guest {
        retried,
        runs,
        outcome,
    }
}

async fn guest_steps(
    client: &Client,
    template: &AppTemplate,
    ports: Ports,
    start: Instant,
    deadline: Instant,
    retried: &mut usize,
    runs: &mut Runs,
) -> Result<Times, Failed> {
    let created = create(client, &template.name, deadline, retried, runs)
        .await
        .map_err(|class| (None, format!("create: {class}")))?;
    let id = id_of(&created).map_err(|error| (None, error))?;
    let answered = start.elapsed();
    checks(client, template, ports, start, &created, answered, runs)
        .await
        .map_err(|class| (Some(id), class))
}

/// A created guest's readiness and usability, each step asked until it answers, within
/// [`USABLE_BOUND`] of the create's answer; a failure answers its step and class.
async fn checks(
    client: &Client,
    template: &AppTemplate,
    ports: Ports,
    start: Instant,
    created: &Sandbox,
    answered: Duration,
    runs: &mut Runs,
) -> Result<Times, String> {
    let id = id_of(created)?;
    let deadline = Instant::now() + USABLE_BOUND;
    // The record's own target serves every call; a record without one asks the API for it.
    let mut target = match DataPlaneTarget::from_record(created) {
        Ok(Some(target)) => target,
        Ok(None) | Err(_) => until!(
            runs,
            "data plane",
            deadline,
            within(deadline, async {
                client
                    .data_plane(&id)
                    .await
                    .map_err(|error| format!("the data plane: {}", class_of(&error)))
            })
            .await
        )?,
    };
    let (ready, shell) = match ports {
        Some((gateway, _)) => {
            until!(
                runs,
                "ready",
                deadline,
                app::ping(client, &mut target, gateway, deadline).await
            )
            .map_err(|class| format!("ready: {class}"))?;
            let ready = start.elapsed();
            until!(
                runs,
                "shell",
                deadline,
                app::shell(client, &mut target, gateway, deadline).await
            )
            .map_err(|class| format!("shell: {class}"))?;
            (ready, start.elapsed())
        }
        // No application: the agent's own command is the only shell the guest has.
        None => {
            until!(
                runs,
                "shell",
                deadline,
                agent_shell(client, &id, deadline).await
            )
            .map_err(|class| format!("shell: {class}"))?;
            (answered, start.elapsed())
        }
    };
    let wrong_template = match ports {
        Some((_, business)) => {
            until!(
                runs,
                "usable",
                deadline,
                app::business_id(client, &mut target, business, deadline).await
            )
            .map_err(|class| format!("business id: {class}"))?
                != template.id
        }
        None => {
            let read = until!(
                runs,
                "usable",
                deadline,
                within(deadline, async {
                    client
                        .get_sandbox(&id)
                        .await
                        .map_err(|error| class_of(&error))
                })
                .await
            )
            .map_err(|class| format!("read: {class}"))?;
            let read = serde_json::to_value(&read).map_err(|e| e.to_string())?;
            !read["template"]
                .as_str()
                .is_some_and(|name| name.contains(&template.name))
        }
    };
    Ok(Times {
        id,
        create: answered,
        ready,
        shell,
        usable: start.elapsed(),
        served_from: created.served_from,
        wrong_template,
    })
}

/// A command through the guest's agent answers 0 within the step's bound.
async fn agent_shell(client: &Client, id: &SandboxId, deadline: Instant) -> Result<(), String> {
    match within(deadline, exec(client, id, &["sh", "-c", "true"])).await? {
        (0, _) => Ok(()),
        (code, _) => Err(format!("a shell command answered {code}")),
    }
}

/// Nearest-rank p50, p99 and the largest, in milliseconds.
fn spread_of(mut spans: Vec<Duration>) -> (u128, u128, u128) {
    spans.sort_unstable();
    let rank = |q: f64| -> u128 {
        if spans.is_empty() {
            return 0;
        }
        let at = ((q * spans.len() as f64).ceil() as usize).clamp(1, spans.len());
        spans[at - 1].as_millis()
    };
    (
        rank(0.50),
        rank(0.99),
        spans.last().map_or(0, Duration::as_millis),
    )
}

/// The burst's report line, every end point of a create with its spread.
fn report_line(
    label: &str,
    templates: usize,
    (wall, last_create): (Duration, Duration),
    times: &[Times],
    created: usize,
) -> String {
    let part = |name: &str, pick: fn(&Times) -> Duration| {
        let (p50, p99, max) = spread_of(times.iter().map(pick).collect());
        format!("{name} p50 {p50} p99 {p99} max {max} ms")
    };
    format!(
        "burst {label}: {CREATES} creates over {templates} templates, ended {} ms after the clock (the last create answered at {} ms): {created} created, {} usable, {} wrong_template, {} not served from the startup checkpoint; {}; {}; {}; {}",
        wall.as_millis(),
        last_create.as_millis(),
        times.len(),
        times.iter().filter(|times| times.wrong_template).count(),
        times
            .iter()
            .filter(|times| times.served_from != Some(ServedFrom::Snapshot))
            .count(),
        part("create", |times| times.create),
        part("ready", |times| times.ready),
        part("shell", |times| times.shell),
        part("usable", |times| times.usable),
    )
}

/// A fault that counts `items` of one `kind` and names the first [`SHOWN`].
fn counted(kind: &str, items: &[String]) -> Option<String> {
    (!items.is_empty()).then(|| {
        format!(
            "{} {kind}, the first: {:?}",
            items.len(),
            &items[..items.len().min(SHOWN)]
        )
    })
}

/// After the idle window: a mark that names each guest's sandbox written into the guest, in
/// waves of [`WAVE`], each write reading the guest's CPUs, memory and clock; once every guest
/// holds its mark, each mark read back: every guest shows its own. A read that does not parse is
/// read once more.
async fn marks(client: &Client, ids: &[SandboxId]) -> Vec<String> {
    let mut unwritten = Vec::new();
    let mut unparsed = Vec::new();
    let mut cpus = Vec::new();
    let mut memory = BTreeMap::<u64, usize>::new();
    let mut skewed = Vec::new();
    let mut marked = Vec::new();
    for chunk in ids.chunks(WAVE) {
        let mut writes = JoinSet::new();
        for id in chunk {
            let (client, id) = (client.clone(), *id);
            writes.spawn(async move {
                let command = app::write_mark(&id.to_string());
                let argv: Vec<&str> = command.iter().map(String::as_str).collect();
                (id, exec(&client, &id, &argv).await, unix_secs())
            });
        }
        while let Some(written) = writes.join_next().await {
            let (id, answer, host_clock) = match written {
                Ok(written) => written,
                Err(error) => {
                    unwritten.push(error.to_string());
                    continue;
                }
            };
            let out = match answer {
                Ok((0, out)) => out,
                other => {
                    unwritten.push(format!("{id}: {other:?}"));
                    continue;
                }
            };
            marked.push(id);
            let Some(facts) = app::parse_facts(&out) else {
                unparsed.push(format!("{id}: {out:?}"));
                continue;
            };
            if facts.cpus != u64::from(VCPUS) {
                cpus.push(format!("{id}: {} CPUs", facts.cpus));
            }
            *memory.entry(facts.mem_kib).or_default() += 1;
            if facts.clock_secs.abs_diff(host_clock) > CLOCK_SKEW_SECS {
                skewed.push(format!(
                    "{id}: its clock reads {}, the host's {host_clock}",
                    facts.clock_secs
                ));
            }
        }
    }
    println!(
        "marks: {} of {} guests marked; their memory, KiB by guests: {memory:?}",
        marked.len(),
        ids.len()
    );
    let mut faults: Vec<String> = [
        counted("marks were not written", &unwritten),
        counted("guests' facts did not parse", &unparsed),
        counted(&format!("guests run other than {VCPUS} CPUs"), &cpus),
        counted(
            &format!("guests' clocks stand more than {CLOCK_SKEW_SECS} s from the host's"),
            &skewed,
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    // Every guest of the burst runs the same memory, within its 4 GiB.
    if memory.len() > 1 || memory.keys().any(|kib| *kib > MEM_MIB << 10) {
        faults.push(format!(
            "the guests' memory differs or passes {MEM_MIB} MiB: KiB by guests {memory:?}"
        ));
    }
    let mut unread = Vec::new();
    let mut foreign = Vec::new();
    for chunk in marked.chunks(WAVE) {
        let mut reads = JoinSet::new();
        for id in chunk {
            let (client, id) = (client.clone(), *id);
            reads.spawn(async move {
                let command = app::read_mark();
                let argv: Vec<&str> = command.iter().map(String::as_str).collect();
                for _ in 0..2 {
                    let (code, out) = exec(&client, &id, &argv).await?;
                    if code == 0
                        && let Some(mark) = app::parse_mark(&out)
                    {
                        return Ok((id, mark));
                    }
                }
                Err(format!("{id}: its mark read did not parse twice"))
            });
        }
        while let Some(read) = reads.join_next().await {
            match read {
                Ok(Ok((id, mark))) => {
                    if mark != id.to_string() {
                        foreign.push(format!("{id} shows {mark}"));
                    }
                }
                Ok(Err(error)) => unread.push(error),
                Err(error) => unread.push(error.to_string()),
            }
        }
    }
    faults.extend(counted("marks were not read back", &unread));
    faults.extend(counted("guests show a mark not their own", &foreign));
    faults
}

/// The sandboxes of `ids` the node still lists, every page read.
async fn listed(client: &Client, ids: &[SandboxId]) -> Result<Vec<String>, String> {
    let wanted: BTreeSet<String> = ids.iter().map(ToString::to_string).collect();
    let mut query = SandboxQuery::default();
    let mut left = Vec::new();
    for _ in 0..ids.len().max(1) {
        let page = client
            .list_sandboxes(&query)
            .await
            .map_err(|error| format!("the list: {}", class_of(&error)))?;
        left.extend(
            page.sandboxes
                .iter()
                .filter(|sandbox| wanted.contains(&sandbox.sandbox_id))
                .map(|sandbox| sandbox.sandbox_id.clone()),
        );
        match page.next_cursor {
            Some(cursor) => {
                query.page = PageQuery {
                    cursor: Some(cursor),
                    limit: None,
                }
            }
            None => return Ok(left),
        }
    }
    Err("the list did not end".to_owned())
}

/// One burst of an arm: answers its faults.
#[allow(clippy::too_many_arguments)]
fn run_burst(
    node: &Node,
    client: &Client,
    lister: &Client,
    arm: &str,
    templates: &[AppTemplate],
    ports: Ports,
    cache: Cache,
    (roots, data_dirs): (&[PathBuf], &[PathBuf]),
) -> Vec<String> {
    let label = format!("{arm}-{CREATES} cache {}", cache.as_str());
    let mut faults = Vec::new();
    let evicted = app::evict(roots);
    let warmed = match cache {
        Cache::Cold => Ok((0, 0)),
        Cache::FirstReads => app::read_first(data_dirs),
        Cache::Whole => app::read_whole(data_dirs),
    };
    let (images, read_back) = match warmed {
        Ok(read) => read,
        Err(error) => {
            faults.push(format!("{label}: {error}"));
            return faults;
        }
    };
    eprintln!(
        "burst {label}: {evicted} files evicted, {read_back} bytes ({} MiB) of {} of {images} flat \
         images read back",
        read_back >> 20,
        match cache {
            Cache::Whole => "every extent with data",
            _ => "the first reads",
        }
    );
    println!(
        "burst {label}: block devices' read-ahead at the burst: {}",
        read_ahead()
    );
    let before = reading(node);
    let (connected, wall, guests) = node.block_on(async {
        // A connection for each create stands before the clock starts.
        let connected = crate::steps::open_connections(client, CREATES).await;
        let start = Instant::now();
        let deadline = start + CREATE_BOUND;
        let mut sent = JoinSet::new();
        for n in 0..CREATES {
            sent.spawn(guest(
                client.clone(),
                templates[n % templates.len()].clone(),
                ports,
                start,
                deadline,
            ));
        }
        let mut guests = Vec::with_capacity(CREATES);
        while let Some(answer) = sent.join_next().await {
            guests.push(answer.unwrap_or_else(|error| Guest {
                retried: 0,
                runs: Runs::default(),
                outcome: Err((None, format!("the guest's task: {error}"))),
            }));
        }
        (connected, start.elapsed(), guests)
    });
    if connected < CREATES {
        faults.push(format!(
            "{label}: {connected} of {CREATES} connections were open before the clock"
        ));
    }
    let mut times = Vec::new();
    let mut failed: Vec<Failed> = Vec::new();
    let mut retried = Vec::new();
    let mut calls: BTreeMap<&str, (u64, usize)> = BTreeMap::new();
    let mut tail: Vec<(Duration, String, Runs)> = Vec::new();
    for guest in guests {
        retried.push(guest.retried);
        for (step, count) in guest.runs.calls_by_step() {
            let entry = calls.entry(step).or_default();
            entry.0 += u64::from(count);
            entry.1 += usize::from(count > 1);
        }
        match guest.outcome {
            Ok(one) => {
                tail.push((one.usable, one.id.to_string(), guest.runs));
                times.push(one);
            }
            Err(failure) => {
                tail.push((wall, failure.1.clone(), guest.runs));
                failed.push(failure);
            }
        }
    }
    tail.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    tail.truncate(TAIL_SHOWN);
    let unusable: Vec<SandboxId> = failed.iter().filter_map(|(id, _)| *id).collect();
    let created = times.len() + unusable.len();
    let last_create = times
        .iter()
        .map(|times| times.create)
        .max()
        .unwrap_or_default();
    println!(
        "{}",
        report_line(
            &label,
            templates.len(),
            (wall, last_create),
            &times,
            created
        )
    );
    println!(
        "{}",
        json!({
            "burst": label,
            "calls_by_step": calls
                .iter()
                .map(|(step, (count, again))| (step.to_string(), json!({"calls": count, "guests_asked_again": again})))
                .collect::<serde_json::Map<_, _>>(),
            "slowest": tail
                .iter()
                .map(|(ended, guest, runs)| json!({
                    "ended_ms": ended.as_secs_f64() * 1000.0,
                    "guest": guest,
                    "runs": runs.to_json(),
                }))
                .collect::<Vec<_>>(),
        })
    );
    println!(
        "burst {label}: {} creates were answered retryable before the node took them or refused \
         them, {} times in all",
        retried.iter().filter(|again| **again > 0).count(),
        retried.iter().sum::<usize>()
    );
    if !failed.is_empty() {
        println!("burst {label}: failures by class: {}", classes(&failed));
        faults.push(format!(
            "{label}: {} guests failed, the first: {:?}",
            failed.len(),
            failed
                .iter()
                .take(SHOWN)
                .map(|(_, error)| error)
                .collect::<Vec<_>>()
        ));
    }
    let wrong = times.iter().filter(|times| times.wrong_template).count();
    if wrong > 0 {
        faults.push(format!("{label}: {wrong} guests answered another template"));
    }
    let unserved: Vec<String> = times
        .iter()
        .filter(|times| times.served_from != Some(ServedFrom::Snapshot))
        .map(|times| {
            format!(
                "{} served from {}",
                times.id,
                times
                    .served_from
                    .map_or_else(|| "nothing named".to_owned(), |from| from.to_string())
            )
        })
        .collect();
    faults.extend(
        counted(
            "creates were not served from the startup checkpoint",
            &unserved,
        )
        .map(|fault| format!("{label}: {fault}")),
    );
    // The idle window, then the host's reading: what the guests gave up, the stock's change
    // taken out, and by part.
    let ids: Vec<SandboxId> = times.iter().map(|times| times.id).collect();
    std::thread::sleep(app::IDLE_WINDOW);
    let after = reading(node);
    let cost = idle_cost(&before, &after, created);
    let others = node_processes(node).others;
    println!(
        "burst {label}: idle {} MiB a guest: the host's MemAvailable {} MiB before the burst and \
         {} MiB at the end of the {} s idle window, over {created} sandboxes created; the stock of \
         empty VMMs, taken out: {} VMMs ({} MiB) before, {} ({} MiB) after; other nodes on the \
         host: {}",
        cost["host"],
        before.available >> 20,
        after.available >> 20,
        app::IDLE_WINDOW.as_secs(),
        before.stock.0,
        before.stock.1 >> 20,
        after.stock.0,
        after.stock.1 >> 20,
        if others.is_empty() {
            "none".to_owned()
        } else {
            others.join(" | ")
        }
    );
    println!(
        "burst {label}: idle cost a guest by part, MiB: the VMMs' leaves {} (anonymous {}, page \
         cache {}, shared {}, kernel {}, other {}), the node's processes {}, the rest {}; {} VMMs \
         ran a VM at the end{}",
        cost["leaves"],
        cost["anon"],
        cost["page_cache"],
        cost["shmem"],
        cost["kernel"],
        cost["other"],
        cost["node"],
        cost["rest"],
        after.charged.vmms,
        if cache == Cache::Cold {
            ""
        } else {
            "; a warmed arm: both readings hold what the warming read, so this compares only with \
             another warmed arm"
        }
    );
    println!("{}", json!({"burst": label, "idle_cost_mib": cost}));
    faults.extend(
        node.block_on(marks(client, &ids))
            .into_iter()
            .map(|fault| format!("{label}: {fault}")),
    );
    // Every sandbox of the burst ends at once, each delete timed from the deletes' start.
    let all: Vec<SandboxId> = ids.iter().chain(&unusable).copied().collect();
    let (spans, undeleted) = node.block_on(async {
        let start = Instant::now();
        let mut deletes = JoinSet::new();
        for id in all.iter().copied() {
            let client = client.clone();
            deletes.spawn(async move {
                let answer = client.delete_sandbox(&id).await.map(drop);
                (
                    id,
                    start.elapsed(),
                    answer.map_err(|error| class_of(&error)),
                )
            });
        }
        let mut spans = Vec::new();
        let mut undeleted: Vec<Failed> = Vec::new();
        while let Some(done) = deletes.join_next().await {
            match done {
                Ok((_, span, Ok(()))) => spans.push(span),
                Ok((id, _, Err(class))) => undeleted.push((Some(id), class)),
                Err(error) => undeleted.push((None, error.to_string())),
            }
        }
        (spans, undeleted)
    });
    let answered = spans.len();
    let (p50, p99, max) = spread_of(spans);
    println!(
        "burst {label}: {} deletes at once: {answered} answered, p50 {p50} p99 {p99} max {max} ms; \
         {} failed{}",
        all.len(),
        undeleted.len(),
        if undeleted.is_empty() {
            String::new()
        } else {
            format!(", by class: {}", classes(&undeleted))
        }
    );
    if !undeleted.is_empty() {
        faults.push(format!(
            "{label}: {} of {} deletes failed: {}",
            undeleted.len(),
            all.len(),
            classes(&undeleted)
        ));
    }
    let residue = crate::node::until("every VMM ends after the deletes", RESIDUE_BOUND, || {
        node.live_vmms() == 0
    });
    let leaked = node.block_on(listed(lister, &all));
    println!(
        "burst {label}: {} s after the deletes, {} of the burst's sandboxes listed and {} VMMs left",
        RESIDUE_BOUND.as_secs(),
        leaked
            .as_ref()
            .map_or_else(|error| error.clone(), |left| left.len().to_string()),
        node.live_vmms()
    );
    match leaked {
        Ok(left) => faults.extend(
            counted("sandboxes are still listed after the deletes", &left)
                .map(|fault| format!("{label}: {fault}")),
        ),
        Err(error) => faults.push(format!("{label}: the residue's list: {error}")),
    }
    if residue.is_err() {
        faults.push(format!(
            "{label}: {} VMMs are left {} s after the deletes",
            node.live_vmms(),
            RESIDUE_BOUND.as_secs()
        ));
    }
    faults
}

/// The [`CLASSES_SHOWN`] most frequent classes of `failed`, each with its count.
fn classes(failed: &[Failed]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, class) in failed {
        *counts.entry(class.as_str()).or_default() += 1;
    }
    let mut counts: Vec<(&str, usize)> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    counts
        .iter()
        .take(CLASSES_SHOWN)
        .map(|(class, count)| format!("{count} {class}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The node's data directories, one on each of the host's two data disks: under the run's
/// directory and under `AGENTRUN_ACCEPTANCE_DATA_DISK`. A thousand writable disks of the
/// templates' size are more than one disk sells. Both are removed at the run's end, even when the
/// scenario never answers.
fn two_data_disks() -> Result<[tempfile::TempDir; 2], String> {
    use std::os::unix::fs::MetadataExt as _;
    let Some(second) = std::env::var_os(app::DATA_DISK) else {
        return Err(format!(
            "{}1,000 guests' disks want the host's two data disks; {} names no directory on \
             the second",
            crate::real::NEEDS_HOST,
            app::DATA_DISK
        ));
    };
    // The VMMs run as accounts of their own, which open their disks by path.
    if let Some(closed) = std::path::Path::new(&second)
        .ancestors()
        .find(|dir| std::fs::metadata(dir).is_ok_and(|meta| meta.mode() & 0o001 == 0))
    {
        return Err(format!(
            "{}: {} is not searchable by other users, so a VMM account opens no disk under it; \
             name a directory of the disk where it is",
            app::DATA_DISK,
            closed.display()
        ));
    }
    let first = crate::node::short_dir("bd")?;
    let second = crate::node::dir_under(std::path::Path::new(&second), "bd")?;
    let device = |dir: &tempfile::TempDir| {
        std::fs::metadata(dir.path())
            .map(|meta| meta.dev())
            .map_err(|e| format!("{}: {e}", dir.path().display()))
    };
    if device(&first)? == device(&second)? {
        return Err(format!(
            "{}{} ({}) is on the disk of the run's directory",
            crate::real::NEEDS_HOST,
            app::DATA_DISK,
            second.path().display()
        ));
    }
    Ok([first, second])
}

/// Probes each template once before the bursts: a create followed until usable, then deleted;
/// then the node must hold a flat memory image with first reads for each template probed so far,
/// within [`FIRST_READS_BOUND`] of the probe. Without them, the first-reads and whole arms would
/// read nothing back and run cold. An image names its chain, not its template, so the count names
/// the first template it falls short at.
fn probe_each(
    node: &Node,
    client: &Client,
    templates: &[AppTemplate],
    ports: Ports,
    data_dirs: &[PathBuf],
) -> Outcome {
    for (probed, template) in templates.iter().enumerate() {
        node.block_on(async {
            let start = Instant::now();
            let probe = guest(
                client.clone(),
                template.clone(),
                ports,
                start,
                start + USABLE_BOUND,
            )
            .await;
            match probe.outcome {
                Ok(times) => {
                    let _ = client.delete_sandbox(&times.id).await;
                    ensure!(
                        !times.wrong_template,
                        "the probe of {} answered another template",
                        template.name
                    );
                    ensure!(
                        times.served_from == Some(ServedFrom::Snapshot),
                        "the probe of {} was served from {:?}, not its startup checkpoint",
                        template.name,
                        times.served_from
                    );
                    Ok(())
                }
                Err((id, class)) => {
                    if let Some(id) = id {
                        let _ = client.delete_sandbox(&id).await;
                    }
                    Err(format!(
                        "the probe of {}: {class}; its calls: {}",
                        template.name,
                        probe.runs.to_json()
                    ))
                }
            }
        })?;
        crate::node::until("", FIRST_READS_BOUND, || {
            app::flat_images(data_dirs).len() > probed
        })
        .map_err(|_| {
            format!(
                "{} has no flat memory image with first reads {} s after its probe: the node \
                 holds {} for the {} templates probed",
                template.name,
                FIRST_READS_BOUND.as_secs(),
                app::flat_images(data_dirs).len(),
                probed + 1
            )
        })?;
    }
    crate::node::until("every probe's VMM ends", Duration::from_secs(60), || {
        node.live_vmms() == 0
    })
}

pub fn burst_1000() -> Outcome {
    app::self_check()?;
    sent_again_self_check()?;
    crate::real::needs_real(
        "the pass condition is a count of real KVM guests on the release's host class",
    )?;
    if mem_available() < HOST_MEMORY_GIB << 30 {
        return Err(format!(
            "{}1,000 guests of 4 GiB want a host of {HOST_MEMORY_GIB} GiB; this one has {} GiB available",
            crate::real::NEEDS_HOST,
            mem_available() >> 30
        ));
    }
    let disks = two_data_disks()?;
    raise_open_files();
    let kit = Kit::from_env()?;
    let mut setup = NodeSetup::standalone("node-a");
    let plane = crate::slot::plane(&setup.name)?;
    let data_dirs: Vec<PathBuf> = disks.iter().map(|dir| dir.path().to_path_buf()).collect();
    // 4,096 transit generations; an overcommit of 9 admits only about 850 guests.
    setup.extra = format!(
        "\n[node]\ndata_dirs = [{}]\n[node.lanes]\nstarts = {STARTS_LANE}\n[admission]\nmax_network_slots = 1100\n[capacity.memory]\novercommit = 16\n[network.native]\nipv4_cidr = \"10.{}.0.0/19\"\n",
        data_dirs
            .iter()
            .map(|dir| format!("{:?}", dir.display().to_string()))
            .collect::<Vec<_>>()
            .join(", "),
        40 + plane
    );
    if let Some(kit) = &kit {
        setup
            .extra
            .push_str(&kit.node_lines(crate::real::backend())?);
    }
    let outcome = (|| {
        let mut node = Node::new(setup)?;
        node.start()?;
        let mut faults = Vec::new();
        let (arms, ports): (Vec<(&str, Vec<AppTemplate>)>, Ports) = match &kit {
            Some(kit) => {
                if kit.templates.len() != KIT_TEMPLATES {
                    faults.push(format!(
                        "the kit holds {} application templates, not the {KIT_TEMPLATES} the \
                         spread arm is over",
                        kit.templates.len()
                    ));
                }
                (
                    vec![
                        ("spread", kit.templates.clone()),
                        ("one", kit.templates[..1].to_vec()),
                    ],
                    Some((kit.gateway_port, kit.business_port)),
                )
            }
            None => {
                faults.push(format!(
                    "the spread arm is not run: no kit of application templates ({} is not set)",
                    app::APP_TEMPLATES
                ));
                (
                    vec![(
                        "one",
                        vec![AppTemplate {
                            name: TEMPLATE.to_owned(),
                            id: String::new(),
                        }],
                    )],
                    None,
                )
            }
        };
        // Each template's startup checkpoint, taken after its guest settles.
        let mut built = BTreeSet::new();
        for (_, templates) in &arms {
            for template in templates {
                if !built.insert(template.name.clone()) {
                    continue;
                }
                let answer = crate::raw::call_within(
                    node.api,
                    "POST",
                    &format!("/v1/templates/{}/startup", template.name),
                    crate::node::ADMIN_TOKEN,
                    &[],
                    Some(&json!({"vcpus": VCPUS, "mem_mib": MEM_MIB})),
                    Duration::from_secs(600),
                )?;
                ensure!(
                    answer.status == 200 && answer.body["built_at"].is_number(),
                    "the startup build of {} answered {} {}",
                    template.name,
                    answer.status,
                    answer.body
                );
            }
        }
        // A checkpoint captured before its guest settled would make the burst measure services
        // starting: every settle command of the builds ran, answered 0 and within its bound.
        let unsettled = node.log_lines("control", "a settle command");
        ensure!(
            unsettled.is_empty(),
            "{} settle commands of the startup builds did not run whole, the first: {:?}",
            unsettled.len(),
            &unsettled[..unsettled.len().min(SHOWN)]
        );
        // Each send of a create is one request, which waits as long as the burst may: a resend is
        // the burst's own, and counted.
        let client = node.client_once(CREATE_BOUND + Duration::from_secs(60))?;
        let lister = node.client()?;
        // Each template once, before any burst: usable, and its first reads held.
        let mut probed = BTreeSet::new();
        let each: Vec<AppTemplate> = arms
            .iter()
            .flat_map(|(_, templates)| templates.iter())
            .filter(|template| probed.insert(template.name.clone()))
            .cloned()
            .collect();
        probe_each(&node, &client, &each, ports, &data_dirs)?;
        // Every file a create reads: the node's directories, its artifact root and the kits.
        let mut roots = vec![node.configuration.node.system_dir.clone()];
        roots.extend(data_dirs.iter().cloned());
        roots.push(
            node.configuration
                .artifact_storage
                .root
                .clone()
                .unwrap_or_else(|| data_dirs[0].join("artifacts")),
        );
        if let Some(kit) = &kit {
            roots.push(kit.dir.clone());
        }
        if let Ok(real) = crate::real::kit() {
            roots.push(real.dir.clone());
        }
        roots.sort();
        roots.dedup();
        for (arm, templates) in &arms {
            for cache in Cache::TURNS {
                faults.extend(run_burst(
                    &node,
                    &client,
                    &lister,
                    arm,
                    templates,
                    ports,
                    cache,
                    (roots.as_slice(), data_dirs.as_slice()),
                ));
            }
        }
        ensure!(faults.is_empty(), "{}", faults.join("; "));
        Ok(())
    })();
    drop(disks);
    outcome
}
