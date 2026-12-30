//! `version-reports`: what the reports of many nodes about the disk versions of their sandboxes
//! cost the calls beside them. The commit of an archive and the commit of a durable version are
//! timed twice: alone, and while the nodes report.
//!
//! Every report stands on the one before it and brings some new versions. At the end the store
//! must hold the last list of every sandbox: it then takes one more report over it and asks for
//! nothing whole.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_cp_store::backend::Access;
use agentrun_cp_store::logic::{archives, disk_version_index, disk_versions, nodes, tenants};
use agentrun_cp_store::{CallBounds, Store};
use agentrun_identity::{DiskVersionId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{
    ArchiveCommitOutcome, DiskVersionCommitOutcome, StoreArchiveCommit, StoreDiskVersionCommit,
    StoreDiskVersionReport, TenantPolicy, TenantRegistration,
};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{Value, json};
use snafu::ResultExt;

use crate::database::{DatabaseArgs, fresh};
use crate::error::{Error, JsonSnafu, Result, part, refuse};
use crate::life::{Life, Node, digest, object_copy};
use crate::registrations::Times;

const MIB: u64 = 1 << 20;

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    #[command(flatten)]
    database: DatabaseArgs,
    /// The nodes that report.
    #[arg(long, default_value_t = 100)]
    nodes: usize,
    /// The sandboxes with versions of each node; one report tells of all of them.
    #[arg(long, default_value_t = 4)]
    sandboxes: usize,
    /// The new versions of a sandbox in each report.
    #[arg(long, default_value_t = 5)]
    versions: usize,
    /// The reports on their way at once.
    #[arg(long, default_value_t = 8)]
    reporters: usize,
    /// The time between two reports of one node; they follow each other at once with 0.
    #[arg(long, default_value_t = 1_000)]
    every_ms: u64,
    /// The commits of each kind that are timed alone, and again beside the reports.
    #[arg(long, default_value_t = 200)]
    commits: usize,
    /// A short run, judged by what the store holds.
    #[arg(long)]
    check: bool,
    /// The store is told of a list that it was never sent: the run must call itself unsound.
    #[arg(long, hide = true)]
    broken: bool,
}

/// The commits of one phase.
#[derive(Clone, Debug, Default, Serialize)]
struct Commits {
    archive: Times,
    version: Times,
}

/// What a run came to.
#[derive(Debug, Serialize)]
pub(crate) struct Report {
    backend: &'static str,
    schema_left: Option<String>,
    nodes: usize,
    sandboxes: usize,
    versions: usize,
    every_ms: u64,
    alone: Commits,
    beside: Commits,
    report: Times,
    pub(crate) unsound: Vec<String>,
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        self.report.figures("report", metrics);
        for (phase, commits) in [("alone", &self.alone), ("beside", &self.beside)] {
            commits
                .archive
                .figures(&format!("archive/{phase}"), metrics);
            commits
                .version
                .figures(&format!("version/{phase}"), metrics);
        }
    }
}

impl Report {
    pub(crate) fn text(&self) -> String {
        format!(
            "{}: {} nodes with {} sandboxes each report {} new versions of each every {} ms\n{:<30}{:>8}{:>11}{:>11}{:>11}{}{}{}{}{}",
            self.backend,
            self.nodes,
            self.sandboxes,
            self.versions,
            self.every_ms,
            "",
            "calls",
            "p50 us",
            "p99 us",
            "max us",
            self.report.row("report"),
            self.alone.archive.row("archive commit, alone"),
            self.beside.archive.row("archive commit, beside"),
            self.alone.version.row("version commit, alone"),
            self.beside.version.row("version commit, beside"),
        )
    }
}

/// The disk of one sandbox as its node tells of it.
#[derive(Clone, Debug)]
struct Disk {
    sandbox: SandboxId,
    /// The versions told so far, and the reports.
    told: usize,
    reports: usize,
}

impl Disk {
    fn digest(&self, reports: usize) -> String {
        digest(&format!("list {} {reports}", self.sandbox))
    }

    fn version(&self, n: usize, durability: &str, now_ms: i64) -> Value {
        let id = DiskVersionId::new(self.sandbox, Uuid::now_v7());
        json!({
            "id": id.to_string(), "sequence": n + 1, "taken_at_ms": now_ms,
            "data_disk_bytes": 1024 * MIB, "labels": {}, "keep": false, "durability": durability
        })
    }

    /// What changed since the last report: `versions` new ones.
    fn change(&mut self, versions: usize, now_ms: i64) -> Value {
        let news: Vec<Value> = (0..versions)
            .map(|n| self.version(self.told + n, "local", now_ms))
            .collect();
        let mut change = json!({
            "sandbox_id": self.sandbox.to_string(),
            "digest": self.digest(self.reports + 1),
            "size_bytes": 1024 * MIB, "held_bytes": 64 * MIB, "versions": news
        });
        if self.reports > 0 {
            change["base"] = json!(self.digest(self.reports));
        }
        self.told += versions;
        self.reports += 1;
        change
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// One node with its sandboxes, and the store that it tells.
struct Reporter<'a> {
    store: &'a Store,
    node: Node,
    disks: Vec<Disk>,
}

impl Reporter<'_> {
    /// Sends one report; how long it took, and the sandboxes that the store wants whole.
    fn report(&mut self, versions: usize) -> Result<(f64, usize)> {
        let now_ms = now_ms();
        let disks: Vec<Value> = (self.disks.iter_mut())
            .map(|disk| disk.change(versions, now_ms))
            .collect();
        let request = json!({"caller": self.node.json(), "report": {"disks": disks}});
        let request: StoreDiskVersionReport =
            boundary::from_value(request).map_err(part("a report"))?;
        let began = Instant::now();
        let answer = self
            .store
            .call_blocking(Access::Write, &|tx| {
                disk_version_index::report(tx, &request)
            })
            .map_err(part("a report"))?;
        Ok((began.elapsed().as_secs_f64() * 1e6, answer.whole.len()))
    }
}

/// What commits go to: the node that sends them and the tenant of the versions.
struct Commit<'a> {
    store: &'a Store,
    node: &'a Node,
    other: &'a Node,
    tenant: TenantId,
}

impl Commit<'_> {
    fn archive(&self, n: u64) -> Result<f64> {
        let life = Life::new(n, self.node, self.other, now_ms())?;
        let request: StoreArchiveCommit =
            serde_json::from_slice(&life.archive).context(JsonSnafu {
                what: "reading an archive's body",
            })?;
        let began = Instant::now();
        let outcome = self
            .store
            .call_blocking(Access::Write, &|tx| archives::commit(tx, &request))
            .map_err(part("the commit of an archive"))?;
        let took = began.elapsed().as_secs_f64() * 1e6;
        if outcome != ArchiveCommitOutcome::Committed {
            return refuse(format!("the commit of an archive answered {outcome:?}"));
        }
        Ok(took)
    }

    /// The first durable version of a new sandbox: a document and eight layers.
    fn version(&self) -> Result<f64> {
        let sandbox = SandboxId::from_uuid(self.tenant, Uuid::now_v7(), self.node.tag);
        let disk = Disk {
            sandbox,
            told: 0,
            reports: 0,
        };
        let now_ms = now_ms();
        let document = digest(&format!("document {sandbox}"));
        let objects: Vec<Value> = std::iter::once(document.clone())
            .chain((0..8).map(|n| digest(&format!("layer {n} {sandbox}"))))
            .map(
                |name| json!({"name": name, "bytes": MIB, "copy": object_copy(&name), "new": true}),
            )
            .collect();
        let request = json!({"caller": self.node.json(), "commit": {
            "version": disk.version(0, "uploading", now_ms), "origin_id": "o1",
            "document": document, "objects": objects,
            "commit_not_after": now_ms + 300_000, "sent": true
        }});
        let request: StoreDiskVersionCommit =
            boundary::from_value(request).map_err(part("the commit of a version"))?;
        let began = Instant::now();
        let answer = self
            .store
            .call_blocking(Access::Write, &|tx| disk_versions::commit(tx, &request))
            .map_err(part("the commit of a version"))?;
        let took = began.elapsed().as_secs_f64() * 1e6;
        if answer.outcome != DiskVersionCommitOutcome::Committed {
            return refuse(format!(
                "the commit of a version answered {:?}",
                answer.outcome
            ));
        }
        Ok(took)
    }

    /// `count` commits of each kind, one after the other in turns.
    fn both(&self, from: usize, count: usize) -> Result<Commits> {
        let (mut archives, mut versions) = (Vec::new(), Vec::new());
        for n in from..from + count {
            archives.push(self.archive(n as u64)?);
            versions.push(self.version()?);
        }
        Ok(Commits {
            archive: Times::of(archives),
            version: Times::of(versions),
        })
    }
}

fn policy(tenant: TenantId) -> Result<TenantPolicy> {
    let policy = json!({
        "tenant_id": tenant.to_string(), "auth_epoch": 1, "revoked": false,
        "quota_mode": "approx", "quota_limit": 100, "quota_margin": 10,
        "redis_degrade": "fail_closed", "local_bucket_capacity": 10,
        "local_refill_per_second": 1.5, "archive_target": "object_storage",
        "archive_after_secs": 600, "artifact_sharing": "none", "fork_max": 4,
        "sandbox_vcpus_max": 8, "sandbox_mem_mib_max": 16_384,
        "default_class": "best_effort", "max_class": "latency_sensitive",
        "remote_memory": ["device"], "rootfs": ["served"], "virt": "any", "updated_at": 0
    });
    boundary::from_value(policy).map_err(part("the tenant's policy"))
}

pub(crate) fn run(args: &Args) -> Result<Report> {
    let mut args = args.clone();
    if args.check {
        (args.nodes, args.commits, args.every_ms) = (10, 10, 0);
    }
    let counts = [
        args.nodes,
        args.sandboxes,
        args.versions,
        args.reporters,
        args.commits,
    ];
    if counts.contains(&0) {
        return refuse("--nodes, --sandboxes, --versions, --reporters and --commits are above 0");
    }
    if args.sandboxes * (args.versions + 1) > disk_version_index::REPORT_ROWS {
        return refuse(format!(
            "a report has {} rows at the most: one for each sandbox and each version",
            disk_version_index::REPORT_ROWS
        ));
    }
    let threads = args.reporters + 1;
    let (database, held) = fresh(&args.database, threads)?;
    let store = Store::new(
        database,
        CallBounds {
            call_threads: threads,
            ..CallBounds::default()
        },
    );
    let write = |what: &'static str, node: &Node| {
        let record = node.record()?;
        store
            .call_blocking(Access::Write, &|tx| nodes::register(tx, &record))
            .map(drop)
            .map_err(part(what))
    };
    let tenant = store
        .call_blocking(Access::Write, &|tx| {
            tenants::register(tx, &TenantRegistration::new("bench".to_owned()))
        })
        .map_err(part("giving the store a tenant"))?;
    let tenant =
        TenantId::parse(&tenant.record.tenant_id).map_err(part("reading the tenant's ID"))?;
    // A tenant without a policy has no durable versions, and one with it has the cell's default.
    let policy = policy(tenant)?;
    store
        .call_blocking(Access::Write, &|tx| tenants::put_policy(tx, &policy))
        .map_err(part("giving the tenant a policy"))?;
    let mut reporters = Vec::new();
    for n in 0..args.nodes {
        let node = Node::new(n)?;
        write("registering a node", &node)?;
        let disks = (0..args.sandboxes)
            .map(|_| Disk {
                sandbox: SandboxId::from_uuid(tenant, Uuid::now_v7(), node.tag),
                told: 0,
                reports: 0,
            })
            .collect();
        reporters.push(Mutex::new(Reporter {
            store: &store,
            node,
            disks,
        }));
    }
    // The two nodes of the commits report nothing.
    let (node, other) = (Node::new(args.nodes)?, Node::new(args.nodes + 1)?);
    write("registering a node", &node)?;
    write("registering a node", &other)?;
    let commit = Commit {
        store: &store,
        node: &node,
        other: &other,
        tenant,
    };

    let alone = commit.both(0, args.commits)?;
    let is_over = AtomicBool::new(false);
    let next = AtomicUsize::new(0);
    let sent = Mutex::new((Vec::new(), 0usize));
    let first_error: Mutex<Option<Error>> = Mutex::new(None);
    let began = Instant::now();
    let report = || {
        let mut times = Vec::new();
        let mut whole = 0;
        while !is_over.load(Ordering::Acquire) {
            // The nodes have their turns, spread over the time between two reports of one.
            let turn = next.fetch_add(1, Ordering::Relaxed);
            let due = Duration::from_millis(args.every_ms).mul_f64(turn as f64 / args.nodes as f64);
            while began.elapsed() < due && !is_over.load(Ordering::Acquire) {
                std::thread::sleep((due - began.elapsed().min(due)).min(Duration::from_millis(5)));
            }
            match reporters[turn % args.nodes].lock().report(args.versions) {
                Ok((took, asked)) => {
                    times.push(took);
                    whole += asked;
                }
                Err(error) => {
                    is_over.store(true, Ordering::Release);
                    first_error.lock().get_or_insert(error);
                }
            }
        }
        let mut sent = sent.lock();
        sent.0.extend(times);
        sent.1 += whole;
    };
    let beside = std::thread::scope(|scope| {
        for _ in 0..args.reporters {
            scope.spawn(report);
        }
        let beside = commit.both(args.commits, args.commits);
        is_over.store(true, Ordering::Release);
        beside
    });
    if let Some(error) = first_error.into_inner() {
        return Err(error);
    }
    let beside = beside?;

    let mut unsound = Vec::new();
    let (times, whole) = sent.into_inner();
    if whole > 0 {
        unsound.push(format!(
            "{whole} sandboxes were asked for whole while their node reported"
        ));
    }
    if args.broken {
        reporters[0].lock().disks[0].reports += 1;
    }
    let mut lost = 0;
    for reporter in &reporters {
        lost += reporter.lock().report(1)?.1;
    }
    if lost > 0 {
        unsound.push(format!(
            "the store holds another list than was told of {lost} sandboxes"
        ));
    }
    Ok(Report {
        backend: store.database().backend(),
        schema_left: held.schema.clone(),
        nodes: args.nodes,
        sandboxes: args.sandboxes,
        versions: args.versions,
        every_ms: args.every_ms,
        alone,
        beside,
        report: Times::of(times),
        unsound,
    })
}
