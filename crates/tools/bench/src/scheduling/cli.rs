//! The command line.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use serde::Serialize;

use crate::draw::Span;
use crate::error::{Result, refuse};
use crate::node::Broken;

/// The scheduler's benches: the production placement code, no VMM and no network.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-scheduling", version)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Command,
    /// Writes the JSON report here, and a few lines to standard error; standard output otherwise.
    #[arg(long, global = true)]
    pub(crate) output: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// A whole cell: replicas and nodes over a simulated link, under an open-loop load.
    Cell(Box<CellArgs>),
    /// The cost of an engine's rounds: one replica, no offers, one node that never answers and
    /// one answer in a hundred ten times late.
    Round(RoundArgs),
    /// The cost of one placement's parts, on one thread: the choice of a node, the census of a
    /// shape, a report applied, the node list of a round.
    Placement(PartsArgs),
    /// What many threads of a replica do at once: choices, takes of warm stock, reports.
    Threads(ThreadsArgs),
    /// What a replica keeps of each node, and what a node's report costs it.
    Facts(FactsArgs),
}

/// The cell, its load and its faults. Durations are milliseconds; a range is `MIN:MAX`.
#[derive(Clone, Debug, Args, Serialize)]
pub(crate) struct CellArgs {
    /// A built-in scenario (small, mixed, fragmentation, heterogeneous, large-fleet,
    /// business-mix, turnover) or a JSON file.
    #[arg(long, default_value = "mixed")]
    pub(crate) scenario: String,
    #[arg(long, default_value_t = 32, value_parser = clap::value_parser!(u32).range(1..=100_000))]
    pub(crate) nodes: u32,
    /// Scheduler replicas.
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..=64))]
    pub(crate) schedulers: u32,
    /// What a node sells over what it has; a class's own factor wins.
    #[arg(long, default_value_t = 1.0)]
    pub(crate) oversubscription: f64,
    #[arg(long, default_value_t = 20)]
    pub(crate) fill_low_percent: u8,
    #[arg(long, default_value_t = 90)]
    pub(crate) fill_high_percent: u8,
    #[arg(long, default_value_t = 3)]
    pub(crate) ticket_fanout: u32,
    #[arg(long, default_value_t = 8)]
    pub(crate) large_ticket_fanout: u32,
    #[arg(long, default_value_t = 32)]
    pub(crate) large_above_vcpus: u32,
    #[arg(long, default_value_t = 65_536)]
    pub(crate) large_above_memory_mib: u64,
    #[arg(long, default_value_t = 5_000)]
    pub(crate) ticket_reprobe_ms: u64,
    /// No tickets and no offers.
    #[arg(long)]
    pub(crate) disable_offers: bool,
    #[arg(long, default_value_t = 3)]
    pub(crate) node_silent_beats: u32,
    #[arg(long, default_value_t = 1_000)]
    pub(crate) max_queued_operations: u32,
    #[arg(long, default_value_t = 1_024)]
    pub(crate) max_admitted_operations: u32,
    #[arg(long, default_value_t = 10_000)]
    pub(crate) max_running_sandboxes: u32,

    /// Creates, in a fixed number.
    #[arg(long, default_value_t = 1_000, conflicts_with = "duration_ms")]
    pub(crate) requests: u64,
    /// Creates for so long, in whole seconds.
    #[arg(long)]
    pub(crate) duration_ms: Option<u64>,
    /// The first part of the duration, in whole seconds, left out of the measurement.
    #[arg(long, default_value_t = 0)]
    pub(crate) warmup_ms: u64,
    /// Arrivals a second; 0 is one burst.
    #[arg(long, default_value_t = 1_000.0)]
    pub(crate) rate: f64,
    /// Creates that arrive at once beside the rate, at `burst-at-ms`.
    #[arg(long, default_value_t = 0)]
    pub(crate) burst: u64,
    #[arg(long, default_value_t = 0)]
    pub(crate) burst_at_ms: u64,
    #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u32).range(1..=100_000))]
    pub(crate) tenants: u32,
    /// Tenant `k` sends in proportion to `1 / k^skew`.
    #[arg(long, default_value_t = 0.0)]
    pub(crate) tenant_skew: f64,
    #[arg(long, default_value_t = 42)]
    pub(crate) seed: u64,
    /// From a sandbox ready to its end.
    #[arg(long, default_value = "1000")]
    pub(crate) lifetime_ms: Span,
    /// From a create's start at its node to the sandbox ready.
    #[arg(long, default_value = "10")]
    pub(crate) ready_ms: Span,
    /// The caller's budget.
    #[arg(long, default_value_t = 15_000)]
    pub(crate) deadline_ms: u64,
    /// The bytes of a create's start.
    #[arg(long, default_value_t = 1_024)]
    pub(crate) workload_bytes: usize,

    /// One way, for each call, answer and frame.
    #[arg(long, default_value = "1")]
    pub(crate) rpc_delay_ms: Span,
    /// Answers that come late, per mille, and how many times their delay.
    #[arg(long, default_value_t = 0)]
    pub(crate) late_per_mille: u64,
    #[arg(long, default_value_t = 10)]
    pub(crate) late_factor: u64,
    /// At the node, before a create is judged.
    #[arg(long, default_value = "0")]
    pub(crate) create_delay_ms: Span,
    /// From a node's change to the encoding of its report for a replica.
    #[arg(long, default_value = "5")]
    pub(crate) report_delay_ms: Span,
    /// In whole seconds: an inventory states seconds.
    #[arg(long, default_value_t = 5_000)]
    pub(crate) beat_ms: u64,
    /// Starts a node runs at once, and creates it lets wait for one; production's where absent.
    #[arg(long)]
    pub(crate) node_starts: Option<usize>,
    /// The load of a node's host beside its sandboxes, in percent; drawn anew at each interval.
    #[arg(long, default_value = "0")]
    pub(crate) node_load_percent: Span,
    #[arg(long, default_value_t = 1_000)]
    pub(crate) node_load_interval_ms: u64,

    /// The first nodes answer creates with a fault for a while.
    #[arg(long, default_value_t = 0)]
    pub(crate) fault_nodes: u32,
    #[arg(long, default_value_t = 100)]
    pub(crate) fault_at_ms: u64,
    #[arg(long, default_value_t = 1_000)]
    pub(crate) fault_ms: u64,
    /// Nodes that go silent with their connections open, in percent.
    #[arg(long, default_value_t = 0.0)]
    pub(crate) node_loss_percent: f64,
    #[arg(long, default_value_t = 0)]
    pub(crate) node_loss_at_ms: u64,
    /// Each silent node's moment is drawn in this window; all at once at 0.
    #[arg(long, default_value_t = 0)]
    pub(crate) node_loss_window_ms: u64,
    /// How long they are silent; for good at 0.
    #[arg(long, default_value_t = 0)]
    pub(crate) node_loss_ms: u64,
    /// When the connections of a silent node are found broken.
    #[arg(long, default_value_t = 15_000)]
    pub(crate) node_loss_detect_ms: u64,
    /// Nodes that answer no call while their channel is well.
    #[arg(long, default_value_t = 0)]
    pub(crate) mute_nodes: u32,
    /// Nodes that join under load, in percent.
    #[arg(long, default_value_t = 0.0)]
    pub(crate) node_join_percent: f64,
    #[arg(long, default_value_t = 0)]
    pub(crate) node_join_at_ms: u64,
    /// The first replica hears no report for a while.
    #[arg(long, default_value_t = 0)]
    pub(crate) silence_at_ms: u64,
    #[arg(long, default_value_t = 0)]
    pub(crate) silence_ms: u64,
    /// Each channel once sends a change report that builds on a state it never sent.
    #[arg(long)]
    pub(crate) broken_delta_at_ms: Option<u64>,
    /// Sandboxes that end before their time, per mille.
    #[arg(long, default_value_t = 0)]
    pub(crate) early_delete_per_mille: u64,
    /// Breaks a part of the harness, to see the check that must fail.
    #[arg(long, value_enum)]
    pub(crate) broken: Option<Broken>,

    /// Nodes of one runtime.
    #[arg(long, default_value_t = 500, value_parser = clap::value_parser!(u32).range(1..))]
    pub(crate) node_batch: u32,
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u32).range(1..=64))]
    pub(crate) node_workers: u32,
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u32).range(1..=64))]
    pub(crate) scheduler_workers: u32,
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..=64))]
    pub(crate) load_workers: u32,
    /// One thread and a paused clock: long times pass at once, and computing costs none.
    #[arg(long)]
    pub(crate) virtual_time: bool,
    #[arg(long, default_value_t = 1_000)]
    pub(crate) sample_interval_ms: u64,
}

impl Default for CellArgs {
    fn default() -> Self {
        #[derive(Parser)]
        struct Defaults {
            #[command(flatten)]
            cell: CellArgs,
        }
        Defaults::parse_from(["cell"]).cell
    }
}

/// The most worker threads of a run.
const THREADS: u32 = 1_024;

impl CellArgs {
    /// Refuses what a run cannot mean.
    pub(crate) fn check(&self) -> Result<()> {
        let whole = |ms: u64| ms.is_multiple_of(1_000);
        if self.beat_ms == 0 || !whole(self.beat_ms) {
            return refuse("--beat-ms", "not whole seconds");
        }
        if let Some(duration) = self.duration_ms {
            if duration == 0 || !whole(duration) || !whole(self.warmup_ms) {
                return refuse("--duration-ms", "not whole seconds, as the warm-up");
            }
            if self.warmup_ms >= duration {
                return refuse("--warmup-ms", "no shorter than the duration");
            }
            if self.rate <= 0.0 {
                return refuse("--rate", "a duration needs a rate");
            }
        } else if self.warmup_ms > 0 {
            return refuse("--warmup-ms", "a warm-up needs a duration");
        }
        if !(0.0..=1e7).contains(&self.rate) || !(0.0..=4.0).contains(&self.tenant_skew) {
            return refuse("--rate, --tenant-skew", "out of range");
        }
        if !(1.0..=1_000.0).contains(&self.oversubscription) {
            return refuse("--oversubscription", "not from 1 to 1000");
        }
        let percent = 0.0..=100.0;
        if !percent.contains(&self.node_loss_percent) || !percent.contains(&self.node_join_percent)
        {
            return refuse(
                "--node-loss-percent, --node-join-percent",
                "not a percentage",
            );
        }
        let threads = self.batches() * self.node_workers + self.schedulers * self.scheduler_workers;
        if !self.virtual_time && threads + self.load_workers > THREADS {
            return refuse("the workers", format!("more than {THREADS} threads"));
        }
        Ok(())
    }

    /// The runtimes the nodes are spread over.
    pub(crate) fn batches(&self) -> u32 {
        self.nodes.div_ceil(self.node_batch)
    }

    /// The creates that arrive at the rate.
    pub(crate) fn steady(&self) -> u64 {
        match self.duration_ms {
            Some(duration) => (self.rate * duration as f64 / 1_000.0).ceil() as u64,
            None => self.requests,
        }
    }

    /// What widens a limit of production, by name: a run with any is a diagnostic.
    pub(crate) fn overrides(&self) -> Vec<&'static str> {
        [
            (self.oversubscription > 8.0, "oversubscription above 8"),
            (self.max_queued_operations > 1_000, "max_queued_operations"),
            (
                self.max_admitted_operations > 1_024,
                "max_admitted_operations",
            ),
            (self.max_running_sandboxes > 10_000, "max_running_sandboxes"),
            (self.beat_ms != 5_000, "beat"),
            (self.node_starts.is_some(), "node_starts"),
            (self.broken.is_some(), "a part broken on purpose"),
        ]
        .into_iter()
        .filter_map(|(overrides, name)| overrides.then_some(name))
        .collect()
    }
}

/// The parts of a placement at several sizes of the cell.
#[derive(Clone, Debug, Args)]
pub(crate) struct PartsArgs {
    #[arg(long, value_delimiter = ',', default_value = "200,1000,5000")]
    pub(crate) nodes: Vec<u32>,
    /// How often each part is timed, after a tenth more to warm up.
    #[arg(long, default_value_t = 2_000)]
    pub(crate) rounds: usize,
    /// The tenants each node holds something of.
    #[arg(long, default_value_t = 200)]
    pub(crate) tenants: usize,
    /// The ended operations an engine remembers beside the one a round admits.
    #[arg(long, default_value_t = 500_000)]
    pub(crate) ended: usize,
}

/// The parts of a replica that many threads run at once.
#[derive(Clone, Debug, Args)]
pub(crate) struct ThreadsArgs {
    #[arg(long, default_value_t = 5_000)]
    pub(crate) nodes: u32,
    #[arg(long, value_delimiter = ',', default_value = "1,2,4,8")]
    pub(crate) threads: Vec<u32>,
    /// The tenants each reporting node holds something of.
    #[arg(long, default_value_t = 200)]
    pub(crate) tenants: usize,
    /// How long each part runs.
    #[arg(long, default_value_t = 500)]
    pub(crate) millis: u64,
}

/// The nodes' reports at a replica.
#[derive(Clone, Debug, Args)]
pub(crate) struct FactsArgs {
    #[arg(long, default_value_t = 2_000)]
    pub(crate) nodes: usize,
    /// The reports of one moved tenant that are timed.
    #[arg(long, default_value_t = 4_000)]
    pub(crate) rounds: usize,
    /// The shapes of a node, `TENANTS/TEMPLATES`. The memory of a shape is right only where it is
    /// the one shape of the run.
    #[arg(long, value_delimiter = ',', default_value = "200/100")]
    pub(crate) shapes: Vec<String>,
}

/// The engine's rounds at several sizes of the cell.
#[derive(Clone, Debug, Args)]
pub(crate) struct RoundArgs {
    /// Cells of so many nodes, one after the other.
    #[arg(long, value_delimiter = ',', default_value = "500,1000,5000")]
    pub(crate) nodes: Vec<u32>,
    #[arg(long, default_value_t = 200)]
    pub(crate) tenants: u32,
    #[arg(long, default_value_t = 20_000)]
    pub(crate) creates: u64,
    #[arg(long, default_value_t = 5_000.0)]
    pub(crate) rate: f64,
    #[arg(long, default_value_t = 42)]
    pub(crate) seed: u64,
    #[arg(long, default_value_t = 4)]
    pub(crate) scheduler_workers: u32,
    #[arg(long, default_value_t = 4)]
    pub(crate) node_workers: u32,
}

impl RoundArgs {
    /// The cell of `nodes` nodes this bench runs.
    pub(crate) fn cell(&self, nodes: u32) -> CellArgs {
        CellArgs {
            scenario: "small".to_owned(),
            nodes,
            schedulers: 1,
            tenants: self.tenants,
            requests: self.creates,
            rate: self.rate,
            seed: self.seed,
            disable_offers: true,
            mute_nodes: 1,
            late_per_mille: 10,
            late_factor: 10,
            ready_ms: Span { min: 100, max: 100 },
            lifetime_ms: Span {
                min: 60_000,
                max: 60_000,
            },
            node_batch: nodes.div_ceil(2).max(1),
            node_workers: self.node_workers,
            scheduler_workers: self.scheduler_workers,
            ..CellArgs::default()
        }
    }
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;
