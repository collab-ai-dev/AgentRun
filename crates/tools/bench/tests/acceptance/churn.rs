//! A cell that holds a population while it turns over. Every other scenario makes a few sandboxes
//! and ends; what stays behind for each of them (a map entry, a stream, a row, a slot) shows only
//! after thousands. Each slot of the population creates a sandbox, runs one command in it, keeps
//! it for a while and ends it, and starts again; some pause, archive, fork or lose their caller on
//! the way, and a replica restarts. Every size that the cell's processes state is sampled, and a
//! line through each says whether it grows.
//!
//! It runs for under a minute here. A soak is the same run made longer, by the environment:
//!
//! ```text
//! AGENTRUN_CHURN_SECS=3600 AGENTRUN_CHURN_POPULATION=300 AGENTRUN_CHURN_REPORT=/tmp/churn.json \
//!   cargo test --release -p agentrun-bench --test acceptance -- r2.churn --exact
//! ```
//!
//! | Variable | What it sets |
//! |---|---|
//! | `AGENTRUN_CHURN_SECS` | How long the load lasts (30; 120 with real guests) |
//! | `AGENTRUN_CHURN_WARMUP_SECS` | What of it is not judged (a third) |
//! | `AGENTRUN_CHURN_POPULATION` | Sandboxes at once (24; 6 with real guests) |
//! | `AGENTRUN_CHURN_DWELL_MS`, `_DWELL_SPREAD_MS` | How long each is kept (500, 250) |
//! | `AGENTRUN_CHURN_ARCHIVE_EVERY` | One life in this many is paused to its archive (50) |
//! | `AGENTRUN_CHURN_RESTART_SECS` | A replica restarts this often (half of the load) |
//! | `AGENTRUN_CHURN_REPORT` | The report's file |
//! | `AGENTRUN_CHURN_LEAK_BYTES` | A defect: this much stays for each create |
//!
//! With real guests every life begins with a cold boot, and a host that is itself a guest makes few
//! of them at once: bare VMMs there end one boot in two seconds however many start together. So a
//! run with them holds fewer sandboxes for longer, and is judged by whether each slot turned over.
//!
//! The whole cell and its load are one process here, so the memory is that of all of them. It is
//! judged from 16 minutes on, so a run under 27 says nothing of it. The gauges are the process's
//! too: another scenario's cell beside this one would count as growth, so none runs beside it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_bench::levels::metrics::parse;
use agentrun_bench::soak::{Rule, Sizes, counts_of, growing, rule_of};
use agentrun_bench::stats::Summary;
use agentrun_sdk::models::{PauseRequest, ResumeRequest};
use agentrun_sdk::{Client, PauseOutcome, SandboxId, SandboxQuery};
use clap::Parser as _;
use parking_lot::Mutex;
use serde_json::json;

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::runner::Outcome;
use crate::steps::{Ctx, code_of, exec, id_of, model};

/// How long after the load everything of it may take to end.
const DRAIN: Duration = Duration::from_secs(120);
/// How long a sandbox lives whose caller left before its answer, at most.
const TTL_SECS: u64 = 60;

/// The life of a sandbox whose caller left, well inside the time the cell has to end empty.
const LEFT_TTL_SECS: u64 = 15;

/// The label `churn` of a fork's children.
const CHILD: &str = "child";

/// Tables that keep a sandbox after its end on purpose, until the retention the collector prunes
/// them by, a day and more.
const HISTORY: [&str; 10] = [
    "operations",
    "anchors",
    "archive_attempts",
    "handoffs",
    "artifacts",
    "artifact_refs",
    "artifact_blobs",
    "artifact_contents",
    "artifact_copies",
    "stamps",
];

#[derive(Clone, Copy, Debug, serde::Serialize)]
struct Plan {
    secs: u64,
    warmup_secs: u64,
    population: u64,
    dwell_ms: u64,
    dwell_spread_ms: u64,
    archive_every: u64,
    restart_secs: u64,
    leak_bytes: usize,
}

fn number(name: &str, otherwise: u64) -> u64 {
    std::env::var(format!("AGENTRUN_CHURN_{name}"))
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(otherwise)
}

/// How long the load lasts, in seconds.
fn load_secs() -> u64 {
    number("SECS", if crate::real::is_real() { 120 } else { 30 }).max(10)
}

impl Plan {
    fn read() -> Plan {
        let secs = load_secs();
        let population = if crate::real::is_real() { 6 } else { 24 };
        Plan {
            secs,
            warmup_secs: number("WARMUP_SECS", secs / 3).min(secs / 2),
            population: number("POPULATION", population).max(1),
            dwell_ms: number("DWELL_MS", 500),
            dwell_spread_ms: number("DWELL_SPREAD_MS", 250),
            archive_every: number("ARCHIVE_EVERY", 50).max(1),
            restart_secs: number("RESTART_SECS", secs / 2).max(5),
            leak_bytes: usize::try_from(number("LEAK_BYTES", 0)).unwrap_or(0),
        }
    }
}

/// The scenario's bound: the load, the drain, and what a cell takes to start.
pub fn bound() -> Duration {
    Duration::from_secs(load_secs()) + DRAIN + Duration::from_secs(120)
}

/// What the slots did.
struct Tally {
    began: Instant,
    lives: AtomicU64,
    /// When each create began, in seconds since the load did, and how long it took in ms.
    creates: Mutex<Vec<(f64, f64)>>,
    failures: Mutex<BTreeMap<String, u64>>,
    /// What the first create that failed was answered.
    refused: std::sync::OnceLock<String>,
    /// The sandboxes whose delete failed. A paused one has no deadline: nothing else ends it.
    to_end: Mutex<Vec<SandboxId>>,
    leaked: Mutex<Vec<Vec<u8>>>,
}

impl Tally {
    fn failed(&self, step: &str, why: &str) {
        *self
            .failures
            .lock()
            .entry(format!("{step}: {why}"))
            .or_default() += 1;
    }
}

pub fn churn() -> Outcome {
    let plan = Plan::read();
    let mut cell = Cell::new(&CellSetup {
        nodes: 3,
        replicas: 2,
        node: crate::node::sim_room(),
        ..CellSetup::default()
    })?;
    let clients = [cell.client_once(0)?, cell.client_once(1)?];
    let before = sizes_now(&cell, &plan)?;
    let tally = Arc::new(Tally {
        began: Instant::now(),
        lives: AtomicU64::new(0),
        creates: Mutex::default(),
        failures: Mutex::default(),
        refused: std::sync::OnceLock::new(),
        to_end: Mutex::default(),
        leaked: Mutex::default(),
    });
    let is_over = Arc::new(AtomicBool::new(false));

    let slots: Vec<_> = (0..plan.population)
        .map(|slot| {
            let (clients, tally, is_over) =
                (clients.clone(), Arc::clone(&tally), Arc::clone(&is_over));
            cell.runtime.spawn(async move {
                let mut turn = slot;
                while !is_over.load(Ordering::Relaxed) {
                    // Two slots never draw the same turns, and a run draws the same each time.
                    live_once(&clients, turn, &plan, &tally).await;
                    turn += plan.population;
                }
            })
        })
        .collect();

    let mut sizes = Sizes::default();
    let began = Instant::now();
    let every = Duration::from_secs((plan.secs / 60).clamp(1, 10));
    let mut restart_at = Duration::from_secs(plan.restart_secs);
    let mut restarts = Vec::new();
    while began.elapsed() < Duration::from_secs(plan.secs) {
        std::thread::sleep(every);
        cell.nodes
            .iter()
            .for_each(|node| node.forget_ended_guests());
        for (name, (rule, value)) in sizes_now(&cell, &plan)? {
            sizes.sample(began.elapsed().as_secs_f64(), &name, rule, value);
        }
        if began.elapsed() >= restart_at {
            let killed = began.elapsed();
            cell.kill_replica(1);
            cell.start_replica(1)?;
            let took_ms = (began.elapsed() - killed).as_millis() as u64;
            restarts.push(json!({"at_secs": killed.as_secs_f64(), "took_ms": took_ms}));
            restart_at += Duration::from_secs(plan.restart_secs);
        }
    }
    is_over.store(true, Ordering::Relaxed);
    cell.block_on(async {
        for slot in slots {
            slot.await
                .map_err(|error| format!("a slot ended: {error}"))?;
        }
        Ok::<_, String>(())
    })?;

    let slopes = sizes.judge(plan.warmup_secs as f64);
    let grows = growing(&slopes);
    // The answer to a fork is lost with the replica that restarts under it, and its children live
    // an hour: their caller ends them by their label. After any other fork each has been ended.
    let is_fork = |failure: &String| failure.starts_with("fork:");
    let forks_failed = tally.failures.lock().keys().any(is_fork);
    let mut left = drained(&cell, &before, &plan, &clients[0], &tally, forks_failed);
    if !left.is_empty() {
        left.push(still_there(&cell, &clients[0]));
    }
    let mut creates = tally.creates.lock().clone();
    let warm = |(at, ms): &(f64, f64)| (*at >= plan.warmup_secs as f64).then_some(*ms);
    let create_ms = Summary::of(&creates.iter().filter_map(warm).collect::<Vec<_>>());
    creates.sort_by(|a, b| b.1.total_cmp(&a.1));
    creates.truncate(20);
    let failures = tally.failures.lock().clone();
    let lives = tally.lives.load(Ordering::Relaxed);
    if let Ok(path) = std::env::var("AGENTRUN_CHURN_REPORT") {
        let report = json!({
            "plan": plan,
            "lives": lives,
            "lives_per_sec": lives as f64 / plan.secs as f64,
            "create_ms": create_ms,
            "slowest_creates_at_secs_and_ms": creates,
            "restarts": restarts,
            "failures": failures,
            "slopes": slopes,
            "left_after_the_end": left,
        });
        let text = serde_json::to_string_pretty(&report).ctx("encode the report")?;
        std::fs::write(&path, text).map_err(|error| format!("write {path}: {error}"))?;
    }
    // Sizes over a load that never ran say nothing.
    ensure!(
        lives >= plan.population,
        "{lives} lives of {} slots: nothing turned over ({failures:?}); the first create that \
         failed: {:?}",
        plan.population,
        tally.refused.get()
    );
    ensure!(
        grows.is_empty(),
        "after {lives} lives: {}",
        grows.join("; ")
    );
    ensure!(
        left.is_empty(),
        "{DRAIN:?} after the end: {}; the steps that failed: {failures:?}",
        left.join("; ")
    );
    let failed: u64 = failures.values().sum();
    ensure!(
        failed * 20 <= lives,
        "{failed} steps failed in {lives} lives, with the restarts {restarts:?}: {failures:?}"
    );
    Ok(())
}

/// The bench's level of the same turnover against one node, for as long as a test may take.
pub fn one_node() -> Outcome {
    let mut setup = crate::node::NodeSetup::standalone("node-a");
    setup.extra = crate::node::sim_room();
    let mut node = crate::node::Node::new(setup)?;
    node.start()?;
    let endpoint = format!("http://{}", node.api);
    let population = number("POPULATION", 8);
    // How fast a real guest boots is the host's: there each slot has to turn over.
    let least = if crate::real::is_real() {
        population
    } else {
        100
    };
    let control = node.control_token()?;
    let args = agentrun_bench::levels::args::LevelArgs::parse_from([
        "agentrun-bench",
        "--level=churn",
        &format!("--population={population}"),
        "--dwell-ms=200",
        "--dwell-spread-ms=100",
        "--duration-secs=40",
        "--warmup-secs=8",
        "--ramp-secs=1",
        "--paired-network=false",
        "--vcpus=1",
        "--mem-mib=512",
        "--template",
        crate::node::TEMPLATE,
        "--endpoint",
        &endpoint,
        "--token",
        crate::node::TENANT_TOKEN,
        "--control-token",
        &control,
    ]);
    let report = agentrun_bench::levels::run::run(&args, None).ctx("the churn level")?;
    ensure!(report.failure.is_none(), "{:?}", report.failure);
    let churn = report.churn.unwrap_or_default();
    ensure!(
        churn.lives >= least,
        "{} lives, whose steps took {:?}: {churn:?}",
        churn.lives,
        report.populations
    );
    ensure!(!churn.slopes.is_empty(), "no size of the node was read");
    Ok(())
}

/// One sandbox's life. A step that fails is counted by its code, and the slot goes on.
async fn live_once(clients: &[Client; 2], turn: u64, plan: &Plan, tally: &Tally) {
    let client = &clients[(turn % 2) as usize];
    let leaves = turn % 200 == 199;
    let request = match model(json!({
        "source": {"kind": "boot", "template": crate::node::TEMPLATE},
        "lifecycle": {"ttl_secs": if leaves { LEFT_TTL_SECS } else { TTL_SECS }}
    })) {
        Ok(request) => request,
        Err(why) => return tally.failed("request", &why),
    };
    if leaves {
        // The caller never learns the id of a create that ended all the same: only the end of the
        // sandbox's life takes it away.
        let _ =
            tokio::time::timeout(Duration::from_millis(5), client.create_sandbox(&request)).await;
        return;
    }
    let began = Instant::now();
    let created = client.create_sandbox(&request).await;
    if let Err(error) = &created {
        tally.refused.get_or_init(|| error.to_string());
    }
    let id = match created.as_ref().map_err(code_of).and_then(id_of) {
        Ok(id) => id,
        Err(why) => {
            tally.failed("create", &why);
            // As a caller that asks again: a refused connection answers in no time, and slots that
            // spin on one take the processors from the replica that starts.
            return tokio::time::sleep(Duration::from_millis(plan.dwell_ms)).await;
        }
    };
    let at = began.duration_since(tally.began).as_secs_f64();
    let took = began.elapsed().as_secs_f64() * 1e3;
    tally.creates.lock().push((at, took));
    if plan.leak_bytes > 0 {
        tally.leaked.lock().push(vec![1; plan.leak_bytes]);
    }
    if let Err(why) = exec(client, &id, &["/bin/sh", "-c", "true"]).await {
        tally.failed("exec", &why);
    }
    let spread = plan.dwell_spread_ms * (turn * 7_919 % 1_000) / 1_000;
    tokio::time::sleep(Duration::from_millis(plan.dwell_ms + spread)).await;
    let archived = turn % plan.archive_every == plan.archive_every - 1;
    if (archived || turn % 20 == 19)
        && let Err(why) = pause_and_resume(client, &id, archived).await
    {
        tally.failed(if archived { "archive" } else { "pause" }, &why);
    }
    let mut ends = vec![id];
    if turn % 100 == 98 {
        match fork(client, &ends[0]).await {
            Ok(children) => ends.extend(children),
            Err(why) => tally.failed("fork", &why),
        }
    }
    for id in &ends {
        if let Err(error) = client.delete_sandbox(id).await {
            tally.failed("delete", &code_of(&error));
            tally.to_end.lock().push(*id);
        }
    }
    tally.lives.fetch_add(1, Ordering::Relaxed);
}

async fn pause_and_resume(client: &Client, id: &SandboxId, archived: bool) -> Result<(), String> {
    let retention = if archived { "archived" } else { "node_local" };
    let request: PauseRequest = model(json!({"retention": retention}))?;
    let paused = client
        .pause_sandbox(id, &request)
        .await
        .map_err(|error| code_of(&error))?;
    if archived
        && let Err(why) = crate::steps::until_archived(client, id, Duration::from_secs(30)).await
    {
        // The archive's own word tells one that failed from one that is only late.
        let word = match &paused {
            PauseOutcome::Archiving(operation) => client
                .get_operation(&operation.operation_id)
                .await
                .map(|now| format!("{:?}, {:?}", now.state, now.error))
                .unwrap_or_else(|error| code_of(&error)),
            PauseOutcome::Paused(_) => "the pause made no operation".to_owned(),
        };
        return Err(format!("{why}; its operation: {word}"));
    }
    client
        .resume_sandbox(id, &ResumeRequest::default())
        .await
        .map_err(|error| code_of(&error))?;
    Ok(())
}

async fn fork(client: &Client, id: &SandboxId) -> Result<Vec<SandboxId>, String> {
    let accepted = client
        .fork_sandbox(id, &model(json!({"count": 4, "labels": {"churn": CHILD}}))?)
        .await
        .map_err(|error| code_of(&error))?;
    crate::steps::fork_children(client, accepted, Duration::from_secs(60)).await
}

/// Every size of the cell now, with what it may do; the store's tables are counted by their rows.
/// A count of a node moves with the share of the population that the scheduler gives it: what a
/// short run cannot tell from a leak there, the end of the load does.
fn sizes_now(cell: &Cell, plan: &Plan) -> Result<BTreeMap<String, (Rule, f64)>, String> {
    let slack = Rule::Count(4.0);
    let of_a_node = 4.0 + plan.population as f64 / 2.0;
    let mut sizes = BTreeMap::new();
    let text = crate::cell::scrape() + &cell.nodes[0].metrics()?.0;
    for (name, value) in counts_of(&parse(&text)) {
        let rule = match rule_of(&name) {
            Rule::Count(_) => Rule::Count(of_a_node * taken_by_one(&name)),
            other => other,
        };
        sizes.insert(name, (rule, value));
    }
    for (table, rows) in cell.store.rows()? {
        let rule = if HISTORY.contains(&table) {
            Rule::History
        } else {
            slack
        };
        sizes.insert(format!("rows of {table}"), (rule, rows as f64));
    }
    if let Some(kib) = agentrun_bench::host::resident_kib() {
        sizes.insert("resident KiB".to_owned(), (Rule::Share(0.02), kib));
    }
    if let Ok(open) = std::fs::read_dir("/dev/fd") {
        // A connection pool closes what stands idle at its own time.
        let open = open.count() as f64;
        sizes.insert("open descriptors".to_owned(), (Rule::Share(0.10), open));
    }
    // A sandbox whose caller left lives on for its `LEFT_TTL_SECS`, and a fork has four children:
    // the VMMs of a short run breathe by as many. None may be left at the end.
    let vmms = cell.live_vmms() as f64;
    sizes.insert("VMMs".to_owned(), (Rule::Count(of_a_node), vmms));
    Ok(sizes)
}

/// How many of what the gauge `name` counts one guest takes, at most. A start commits its host
/// objects all at once and its end lets them all go: the VMM processes among them are one for each
/// guest, and tell a start whose room stays taken.
fn taken_by_one(name: &str) -> f64 {
    const DESCRIPTORS: f64 = 8.0;
    if name.starts_with("agentrun_launch_committed{") && !name.contains("vmm_processes") {
        DESCRIPTORS
    } else {
        1.0
    }
}

/// What is still above its size before the load once everything had the time to end.
/// The caller asks again for each delete that failed, and where a fork failed for the end of the
/// children that it still finds. What a delete was answered for and is still there is a leak.
fn drained(
    cell: &Cell,
    before: &BTreeMap<String, (Rule, f64)>,
    plan: &Plan,
    client: &Client,
    tally: &Tally,
    forks_failed: bool,
) -> Vec<String> {
    let until = Instant::now() + DRAIN;
    loop {
        cell.block_on(end_again(client, tally));
        if forks_failed {
            cell.block_on(end_children(client));
        }
        let left = match sizes_now(cell, plan) {
            Ok(now) => above(before, &now, plan),
            Err(why) => vec![why],
        };
        if left.is_empty() || Instant::now() > until {
            return left;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

async fn end_again(client: &Client, tally: &Tally) {
    let to_end = std::mem::take(&mut *tally.to_end.lock());
    for id in to_end {
        if client.delete_sandbox(&id).await.is_err() {
            tally.to_end.lock().push(id);
        }
    }
}

async fn end_children(client: &Client) {
    let query = SandboxQuery {
        labels: vec![("churn".to_owned(), CHILD.to_owned())],
        ..SandboxQuery::default()
    };
    // What is not ended now is asked for again a second later.
    let Ok(page) = client.list_sandboxes(&query).await else {
        return;
    };
    for sandbox in &page.sandboxes {
        if let Ok(id) = SandboxId::parse(&sandbox.sandbox_id) {
            let _ = client.delete_sandbox(&id).await;
        }
    }
}

/// The sandboxes that the cell still has, and the VMMs of each node, for a failure's message.
fn still_there(cell: &Cell, client: &Client) -> String {
    let listed = cell.block_on(client.list_sandboxes(&SandboxQuery::default()));
    let sandboxes: Vec<String> = match listed {
        Ok(page) => (page.sandboxes.iter())
            .map(|one| serde_json::to_string(one).unwrap_or_default())
            .collect(),
        Err(error) => vec![error.to_string()],
    };
    let vmms: Vec<usize> = cell.nodes.iter().map(|node| node.live_vmms()).collect();
    format!("the cell lists {sandboxes:?}, its nodes run {vmms:?} VMMs")
}

/// The counts that are above what they were. A cache may keep what the load filled it with, and
/// is bounded; a load of `population` at once explains no more than twice as much.
fn above(
    before: &BTreeMap<String, (Rule, f64)>,
    now: &BTreeMap<String, (Rule, f64)>,
    plan: &Plan,
) -> Vec<String> {
    let mut left = Vec::new();
    for (name, (rule, value)) in now {
        let Rule::Count(_) = rule else { continue };
        let was = before.get(name).map_or(0.0, |(_, value)| *value);
        let lives_only = [
            "VMMs",
            "operations_active",
            "sandboxes",
            "streams",
            "claims",
        ]
        .iter()
        .any(|word| name.contains(word));
        let allowed = if lives_only {
            0.0
        } else {
            plan.population as f64 * 2.0
        };
        if *value > was + allowed {
            left.push(format!("{name} is {value:.0}, and was {was:.0}"));
        }
    }
    left
}
