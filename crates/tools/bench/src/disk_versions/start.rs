//! `start`: the creates of a sandbox by where its disk begins, and the time until a version is
//! durable.
//!
//! The arms: no data disk, an empty one, a version whose files lie on the node, a version of the
//! root. With `--durable`, which needs a node with an origin: a source writes random data and
//! takes a durable version, then changes a little and takes another, again and again; the source
//! ends, the node forgets its files, and a sandbox begins with each version that only the origin
//! has, and once more with the same one.
//!
//! Each version has a mark in it that its clone must show.

use std::time::{Duration, Instant};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::levels::error::{NodeSnafu, Result, TimeoutSnafu, UsageSnafu};
use agentrun_bench::levels::metrics::family;
use agentrun_bench::stats::Summary;
use agentrun_sdk::SandboxId;
use agentrun_sdk::models::{DiskVersion, DiskVersionDurability};
use serde::Serialize;

use crate::node::{Bench, DATA, Disks};

/// How often a version is asked whether it is durable.
const ASK: Duration = Duration::from_millis(20);
/// The bound of one upload.
const DURABLE: Duration = Duration::from_secs(600);
/// The node's counter of the versions it brought from the origin.
const IMPORTS: &str = "agentrun_disk_version_imports_ended_total";
/// The versions a source keeps: each one that the bench takes.
const KEEP: u32 = 100;

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    /// The creates of each arm.
    #[arg(long, default_value_t = 5)]
    creates: u32,
    /// Also the versions of a root disk.
    #[arg(long)]
    root: bool,
    /// Also the times until a version is durable, and the starts from the origin.
    #[arg(long)]
    durable: bool,
    /// The random data under the first version.
    #[arg(long, default_value_t = 1_024)]
    content_mib: u64,
    /// The random data between two versions.
    #[arg(long, default_value_t = 64)]
    change_mib: u64,
    /// How long after the end of the source its files are gone from the node: longer than two of
    /// its sweeps.
    #[arg(long, default_value_t = 25)]
    gone_secs: u64,
}

/// One create.
#[derive(Clone, Debug, Serialize)]
struct Start {
    arm: &'static str,
    /// The create's own time.
    create_ms: f64,
    /// Until the guest has read its mark, where it has one.
    read_ms: f64,
}

/// One durable version.
#[derive(Clone, Debug, Serialize)]
struct Upload {
    /// The first version of the disk: all of its data.
    first: bool,
    written_mib: u64,
    /// From the take's answer to the version's `durable`.
    durable_ms: f64,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Cell {
    arm: &'static str,
    create_ms: Option<Summary>,
    read_ms: Option<Summary>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Report {
    cells: Vec<Cell>,
    starts: Vec<Start>,
    uploads: Vec<Upload>,
    /// The versions that the node says it brought from the origin; `None` without its metrics.
    imports: Option<f64>,
    pub(crate) unsound: Vec<String>,
}

impl Report {
    fn durable(&self, first: bool) -> Option<Summary> {
        let of = self.uploads.iter().filter(|upload| upload.first == first);
        Summary::of(&of.map(|upload| upload.durable_ms).collect::<Vec<_>>())
    }

    pub(crate) fn text(&self) -> String {
        let row = |name: &str, summary: Option<Summary>| {
            summary.map_or(String::new(), |s| {
                format!("\n{name:<34}{:>10.1}{:>10.1}{:>10.1}", s.min, s.p50, s.max)
            })
        };
        let mut text = format!("{:<34}{:>10}{:>10}{:>10}", "ms", "min", "p50", "max");
        for cell in &self.cells {
            text.push_str(&row(&format!("create, {}", cell.arm), cell.create_ms));
            text.push_str(&row(&format!("  and read, {}", cell.arm), cell.read_ms));
        }
        text.push_str(&row("durable, the first version", self.durable(true)));
        text.push_str(&row("durable, each later version", self.durable(false)));
        text
    }
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        for cell in &self.cells {
            let p50 = |summary: Option<Summary>| summary.map(|summary| summary.p50);
            metrics.lower(format!("{}/create", cell.arm), p50(cell.create_ms), "ms");
            metrics.lower(format!("{}/read", cell.arm), p50(cell.read_ms), "ms");
        }
        for (name, first) in [("durable/first", true), ("durable/later", false)] {
            metrics.lower(name, self.durable(first).map(|s| s.p50), "ms");
        }
    }
}

pub(crate) async fn run(bench: &Bench, args: &Args) -> Result<Report> {
    if args.creates == 0 {
        return UsageSnafu {
            message: "a run has a create at least",
        }
        .fail();
    }
    let mut starts = Vec::new();
    for _ in 0..args.creates {
        starts.push(start(bench, "no-disk", &Disks::default(), None).await?);
        starts.push(start(bench, "empty-disk", &data(None), None).await?);
    }
    local(bench, args, "version-on-node", false, &mut starts).await?;
    if args.root {
        local(bench, args, "root-version", true, &mut starts).await?;
    }
    let mut uploads = Vec::new();
    let mut imports = None;
    let mut unsound = Vec::new();
    if args.durable {
        let versions = durable(bench, args, &mut uploads).await?;
        tokio::time::sleep(Duration::from_secs(args.gone_secs)).await;
        let before = imported(bench).await?;
        for (mark, version) in versions.iter().enumerate() {
            let disks = data(Some(version));
            let mark = Some(mark.to_string());
            starts.push(start(bench, "origin", &disks, mark.as_deref()).await?);
            starts.push(start(bench, "origin-again", &disks, mark.as_deref()).await?);
        }
        imports = imported(bench)
            .await?
            .zip(before)
            .map(|(after, before)| after - before);
        if let Some(imports) = imports
            && imports != versions.len() as f64
        {
            unsound.push(format!(
                "the node brought {imports} versions from the origin for {} of them",
                versions.len()
            ));
        }
    }
    let mut arms: Vec<&'static str> = starts.iter().map(|start| start.arm).collect();
    arms.sort_unstable();
    arms.dedup();
    let cells = arms.into_iter().map(|arm| {
        let times = |figure: fn(&Start) -> f64| {
            let of = starts.iter().filter(|start| start.arm == arm);
            Summary::of(&of.map(figure).collect::<Vec<_>>())
        };
        Cell {
            arm,
            create_ms: times(|start| start.create_ms),
            read_ms: times(|start| start.read_ms),
        }
    });
    Ok(Report {
        cells: cells.collect(),
        starts,
        uploads,
        imports,
        unsound,
    })
}

fn data(from: Option<&String>) -> Disks {
    Disks {
        data: true,
        root: false,
        from: from.cloned(),
        keep_last: KEEP,
    }
}

/// The sum of the node's counter of imports.
async fn imported(bench: &Bench) -> Result<Option<f64>> {
    if !bench.node.reads_metrics() {
        return Ok(None);
    }
    let scrape = bench.node.metrics().await?;
    let of = scrape
        .iter()
        .filter(|(series, _)| family(series) == IMPORTS);
    Ok(Some(of.map(|(_, value)| value).sum()))
}

/// One create of `arm`, deleted at its end. With a mark the guest must read it.
async fn start(
    bench: &Bench,
    arm: &'static str,
    disks: &Disks,
    mark: Option<&str>,
) -> Result<Start> {
    let began = Instant::now();
    let created = bench.create(disks).await?;
    let path = mark_of(disks);
    let script = match mark {
        Some(_) => format!("until cat {path} 2>/dev/null; do sleep 0.01; done"),
        None => "true".to_owned(),
    };
    let read =
        tokio::time::timeout(Duration::from_secs(60), bench.shell(&created.id, &script)).await;
    let read_ms = began.elapsed().as_secs_f64() * 1e3;
    bench.node.delete(&created.id).await?;
    let read = read.map_err(|_| {
        TimeoutSnafu {
            what: "a clone's read of its mark",
            secs: 60u64,
        }
        .build()
    })??;
    if let Some(mark) = mark
        && read.trim() != mark
    {
        return NodeSnafu {
            what: "a clone",
            reason: format!("it reads the mark `{}` and not `{mark}`", read.trim()),
        }
        .fail();
    }
    Ok(Start {
        arm,
        create_ms: created.span.as_secs_f64() * 1e3,
        read_ms,
    })
}

fn mark_of(disks: &Disks) -> String {
    if disks.root {
        "/var/lib/agentrun-bench-mark".to_owned()
    } else {
        format!("{DATA}/mark")
    }
}

/// The creates from a version of a source that runs on.
async fn local(
    bench: &Bench,
    args: &Args,
    arm: &'static str,
    root: bool,
    starts: &mut Vec<Start>,
) -> Result<()> {
    let disks = Disks {
        data: !root,
        root,
        ..data(None)
    };
    let source = bench.create(&disks).await?;
    let made = async {
        bench.equip(&source.id, &disks).await?;
        let version = marked(bench, &source.id, &disks, 7, 64, false).await?;
        let from = Disks {
            from: Some(version.id),
            ..disks.clone()
        };
        for _ in 0..args.creates {
            starts.push(start(bench, arm, &from, Some("7")).await?);
        }
        Ok(())
    };
    let made = made.await;
    bench.node.delete(&source.id).await?;
    made
}

/// Writes `mib` random MiB and the mark, and takes a version.
async fn marked(
    bench: &Bench,
    id: &SandboxId,
    disks: &Disks,
    mark: u32,
    mib: u64,
    durable: bool,
) -> Result<DiskVersion> {
    let path = mark_of(disks);
    let file = format!("{path}.{mark}.bytes");
    let mib = mib.to_string();
    bench
        .program(id, &["disk-fill", "--file", &file, "--mib", &mib])
        .await?;
    bench.shell(id, &format!("echo {mark} > {path}")).await?;
    let (_, taken) = bench.take(id, disks.root, durable).await?;
    taken.map_err(|status| {
        NodeSnafu {
            what: "a take",
            reason: format!("the node answered {status}"),
        }
        .build()
    })
}

/// The durable versions of a source that ends then: the first of all its data, each later one of
/// a small change.
async fn durable(bench: &Bench, args: &Args, uploads: &mut Vec<Upload>) -> Result<Vec<String>> {
    let disks = data(None);
    let source = bench.create(&disks).await?;
    let made = async {
        bench.equip(&source.id, &disks).await?;
        let mut versions = Vec::new();
        for mark in 0..=args.creates {
            let written_mib = if mark == 0 {
                args.content_mib
            } else {
                args.change_mib
            };
            let version = marked(bench, &source.id, &disks, mark, written_mib, true).await?;
            let began = Instant::now();
            until_durable(bench, &source.id, &version.id).await?;
            uploads.push(Upload {
                first: mark == 0,
                written_mib,
                durable_ms: began.elapsed().as_secs_f64() * 1e3,
            });
            versions.push(version.id);
        }
        Ok(versions)
    };
    let made = made.await;
    bench.node.delete(&source.id).await?;
    made
}

async fn until_durable(bench: &Bench, id: &SandboxId, version: &str) -> Result<()> {
    let began = Instant::now();
    loop {
        let page = bench.versions(id).await?;
        let durable = (page.versions.iter())
            .find(|of| of.id == version)
            .is_some_and(|of| of.durability == DiskVersionDurability::Durable);
        if durable {
            return Ok(());
        }
        if began.elapsed() > DURABLE {
            return TimeoutSnafu {
                what: "a version's upload",
                secs: DURABLE.as_secs(),
            }
            .fail();
        }
        tokio::time::sleep(ASK).await;
    }
}
