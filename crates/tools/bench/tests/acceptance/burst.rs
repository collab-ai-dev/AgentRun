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
//! The density bench's library makes and follows each create: every step of a guest is asked again
//! 100 ms apart, and each call of a guest's service has a limit of its own, so an exchange that
//! hangs is asked again. Each send of a create is one request (the client retries nothing of its
//! own): a refusal for capacity fails the create at once (the burst is under the node's restore
//! bound, so nothing frees any), and another retryable refusal is sent again and counted beside the
//! failures. Each burst prints how many were, and its failures by class; its report goes to
//! `burst-<backend>.json` in the logs directory. With `AGENTRUN_BURST_IDLE_MIB` an idle guest that
//! holds more MiB of its VMM's leaf fails the scenario.
//!
//! The node runs two data directories, one on each of the host's two data disks: under the run's
//! directory and under `AGENTRUN_ACCEPTANCE_DATA_DISK`, and a starts lane of 256.

pub mod app;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_bench::density::args::Shell;
use agentrun_bench::density::calls::micros;
use agentrun_bench::density::place::{Followed, Load, follow, is_sent_again};
use agentrun_bench::density::report::Spread;
use agentrun_sdk::{Client, PageQuery, SandboxId, SandboxQuery};
use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::ensure;
use crate::node::{Host, Node, NodeSetup, TEMPLATE};
use crate::runner::Outcome;
use crate::steps::exec;
use app::{AppTemplate, class_of};

const CREATES: usize = 1000;
const VCPUS: u32 = 2;
const MEM_MIB: u64 = 4096;
const CREATE_BOUND: Duration = Duration::from_secs(1200);
/// How long a guest may take to be usable once its create may no longer be answered.
const USABLE_BOUND: Duration = Duration::from_secs(300);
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

/// The ports the kit's guests answer on: the gateway's and the business service's.
type Ports = Option<(u16, u16)>;

/// Why a sandbox of the burst failed: its ID where it was created, and the failure's class.
type Failed = (Option<SandboxId>, String);

/// What a create and its guest are given. Without the kit's services the agent's own command is
/// the only shell that a guest has.
fn load(
    client: &Client,
    templates: &[AppTemplate],
    ports: Ports,
    creates_within: Duration,
) -> Load {
    let load = Load::new(client.clone(), templates.to_vec());
    let (gateway, business) = ports.unwrap_or((load.gateway_port, load.business_port));
    Load {
        shell: if ports.is_some() {
            Shell::Service
        } else {
            Shell::Agent
        },
        gateway_port: gateway,
        business_port: business,
        create_timeout: creates_within,
        usable_timeout: creates_within + USABLE_BOUND,
        sent_again: Some(is_sent_again),
        ..load
    }
}

fn failure(followed: &Followed) -> Option<Failed> {
    let (step, why) = followed.failure.as_ref()?;
    let id = followed.held.as_ref().map(|held| held.id);
    Some((id, format!("{step}: {why}")))
}

/// Median, p99 and the largest of `spans`, in milliseconds.
fn spread_of(spans: Vec<u64>) -> String {
    let ms = |us: u64| us / 1_000;
    Spread::of(spans).map_or_else(
        || "of none".to_owned(),
        |spread| {
            format!(
                "p50 {} p99 {} max {} ms",
                ms(spread.p50),
                ms(spread.p99),
                ms(spread.max)
            )
        },
    )
}

/// The burst's report line, every end point of a create with its spread.
fn report_line(label: &str, templates: usize, wall: Duration, all: &[Followed]) -> String {
    let part = |name: &str, pick: fn(&Followed) -> Option<u64>| {
        let usable = all.iter().filter(|one| one.usable_us.is_some());
        format!("{name} {}", spread_of(usable.filter_map(pick).collect()))
    };
    let count = |of: fn(&Followed) -> bool| all.iter().filter(|one| of(one)).count();
    format!(
        "burst {label}: {CREATES} creates over {templates} templates, ended {} ms after the clock \
         (the last create answered at {} ms): {} created, {} usable, {} wrong_template; {}; {}; \
         {}; {}",
        wall.as_millis(),
        all.iter()
            .filter_map(|one| one.create_us)
            .max()
            .unwrap_or(0)
            / 1_000,
        count(|one| one.held.is_some()),
        count(|one| one.usable_us.is_some()),
        count(|one| one.wrong_template),
        part("create", |one| one.create_us),
        part("ready", |one| one.ready_us),
        part("shell", |one| one.shell_us),
        part("usable", |one| one.usable_us),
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
    idle_limit: Option<u64>,
    reports: &mut Vec<Value>,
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
    let load = Arc::new(load(client, templates, ports, CREATE_BOUND));
    let (connected, wall, mut all, hung) = node.block_on(async {
        // A connection for each create stands before the clock starts.
        let connected = crate::steps::open_connections(client, CREATES).await;
        let start = tokio::time::Instant::now();
        let mut sent = JoinSet::new();
        for n in 0..CREATES {
            let load = Arc::clone(&load);
            sent.spawn(async move {
                let template = &load.templates[n % load.templates.len()];
                follow(&load, template, start).await
            });
        }
        let mut all: Vec<Followed> = Vec::with_capacity(CREATES);
        let ended = std::cell::RefCell::new(BTreeSet::new());
        let ends = async {
            while let Some(done) = sent.join_next().await {
                let done = done.unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()));
                (ended.borrow_mut()).extend(done.held.as_ref().map(|held| held.id.to_string()));
                all.push(done);
            }
        };
        // Each guest has its own bound, which ends before this one.
        let bound = CREATE_BOUND + 2 * USABLE_BOUND;
        let look = || crate::hung::look([node], &ended.borrow());
        let (_, hung) = crate::hung::watched(USABLE_BOUND, bound, ends, look).await;
        (connected, start.elapsed(), all, hung)
    });
    for what in &hung {
        println!("burst {label}: {what}");
    }
    if connected < CREATES {
        faults.push(format!(
            "{label}: {connected} of {CREATES} connections were open before the clock"
        ));
    }
    let failed: Vec<Failed> = all.iter().filter_map(failure).collect();
    let mut calls: BTreeMap<&str, (u64, usize)> = BTreeMap::new();
    for one in &all {
        for (step, count) in one.runs.calls_by_step() {
            let entry = calls.entry(step).or_default();
            entry.0 += u64::from(count);
            entry.1 += usize::from(count > 1);
        }
    }
    let created = all.iter().filter(|one| one.held.is_some()).count();
    println!("{}", report_line(&label, templates.len(), wall, &all));
    let resent = json!({
        "creates": all.iter().filter(|one| one.resent > 0).count(),
        "times": all.iter().map(|one| u64::from(one.resent)).sum::<u64>(),
    });
    println!(
        "burst {label}: {} creates were answered retryable before the node took them or refused \
         them, {} times in all",
        resent["creates"], resent["times"]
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
    let wrong = all.iter().filter(|one| one.wrong_template).count();
    if wrong > 0 {
        faults.push(format!("{label}: {wrong} guests answered another template"));
    }
    let ids: Vec<SandboxId> = all
        .iter()
        .filter(|one| one.usable_us.is_some())
        .filter_map(|one| one.held.as_ref().map(|held| held.id))
        .collect();
    let unusable: Vec<SandboxId> = failed.iter().filter_map(|(id, _)| *id).collect();
    let spread = |of: fn(&Followed) -> Option<u64>| {
        Spread::of(
            all.iter()
                .filter(|one| one.usable_us.is_some())
                .filter_map(of)
                .collect(),
        )
    };
    let times = json!({
        "create_us": spread(|one| one.create_us), "ready_us": spread(|one| one.ready_us),
        "shell_us": spread(|one| one.shell_us), "usable_us": spread(|one| one.usable_us),
    });
    all.sort_by_key(|one| std::cmp::Reverse(one.usable_us.unwrap_or(u64::MAX)));
    let mut report = json!({
        "burst": label, "asked": CREATES, "templates": templates.len(), "created": created,
        "usable": ids.len(), "wrong_template": wrong, "resent": resent,
        "wall_ms": wall.as_secs_f64() * 1_000.0, "times": times,
        "failures": counts(&failed),
        "calls_by_step": calls
            .iter()
            .map(|(step, (count, again))| {
                (step.to_string(), json!({"calls": count, "guests_asked_again": again}))
            })
            .collect::<serde_json::Map<_, _>>(),
        "slowest": all
            .iter()
            .take(TAIL_SHOWN)
            .map(|one| json!({
                "usable_us": one.usable_us,
                "guest": one.held.as_ref().map(|held| held.id.to_string()),
                "failure": one.failure.as_ref().map(|(step, why)| format!("{step}: {why}")),
                "runs": one.runs,
            }))
            .collect::<Vec<_>>(),
    });
    // The idle window, then the host's reading: what the guests gave up, the stock's change
    // taken out, and by part.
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
    if let (Some(limit), Some(idle)) = (idle_limit, cost["leaves"].as_f64())
        && idle > limit as f64
    {
        faults.push(format!(
            "{label}: an idle guest holds {idle} MiB of its VMM's leaf, more than {limit}"
        ));
    }
    report["idle_cost_mib"] = cost;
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
                    micros(start.elapsed()),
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
    println!(
        "burst {label}: {} deletes at once: {answered} answered, {}; {} failed{}",
        all.len(),
        spread_of(spans.clone()),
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
    report["delete_us"] = json!(Spread::of(spans));
    report["deletes_failed"] = json!(undeleted.len());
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
    report["vmms_left"] = json!(node.live_vmms());
    println!("{report}");
    reports.push(report);
    faults
}

/// How often each class of failure is in `failed`.
fn counts(failed: &[Failed]) -> BTreeMap<&str, usize> {
    let mut counts = BTreeMap::new();
    for (_, class) in failed {
        *counts.entry(class.as_str()).or_default() += 1;
    }
    counts
}

/// The [`CLASSES_SHOWN`] most frequent classes of `failed`, each with its count.
fn classes(failed: &[Failed]) -> String {
    let mut counts: Vec<(&str, usize)> = counts(failed).into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    counts
        .iter()
        .take(CLASSES_SHOWN)
        .map(|(class, count)| format!("{count} {class}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The MiB of a VMM's leaf that an idle guest may hold; without it the figure is printed and not
/// judged.
const IDLE_MIB: &str = "AGENTRUN_BURST_IDLE_MIB";

fn idle_limit() -> Result<Option<u64>, String> {
    std::env::var(IDLE_MIB)
        .ok()
        .map(|text| {
            text.parse()
                .map_err(|_| format!("{IDLE_MIB} is a whole number of MiB, not {text:?}"))
        })
        .transpose()
}

/// Files the bursts' reports beside the logs of the node.
fn file_reports(reports: &[Value]) -> Outcome {
    let backend = format!("{:?}", crate::real::backend()).to_lowercase();
    let path = crate::real::kit()?
        .logs
        .join(format!("burst-{backend}.json"));
    let document = json!({
        "mode": format!("burst-{CREATES}"), "vcpus": VCPUS, "mem_mib": MEM_MIB, "bursts": reports
    });
    std::fs::write(&path, format!("{document:#}\n"))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    eprintln!("the burst's report: {}", path.display());
    Ok(())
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
            let load = load(client, std::slice::from_ref(template), ports, USABLE_BOUND);
            let probe = follow(&load, template, tokio::time::Instant::now()).await;
            if let Some(held) = &probe.held {
                let _ = client.delete_sandbox(&held.id).await;
            }
            if let Some((step, why)) = &probe.failure {
                return Err(format!(
                    "the probe of {}: {step}: {why}; its calls: {}",
                    template.name,
                    json!(probe.runs)
                ));
            }
            Ok(())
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
    let idle_limit = idle_limit()?;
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
    let kit = app::kit_from_env()?;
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
            .push_str(&app::node_lines(kit, crate::real::backend())?);
    }
    let outcome = (|| {
        let mut node = Node::new(setup)?;
        node.start()?;
        let mut faults = Vec::new();
        let mut reports = Vec::new();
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
                    idle_limit,
                    &mut reports,
                ));
                file_reports(&reports)?;
            }
        }
        ensure!(faults.is_empty(), "{}", faults.join("; "));
        Ok(())
    })();
    drop(disks);
    outcome
}
