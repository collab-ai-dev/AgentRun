//! `io`: a guest loads its disk while versions of it are taken.
//!
//! An arm is a choice of disks that keep versions and a time between two takes. A round runs every
//! arm once, in an order that moves with the round, and judges each against the arm of the same
//! disks without a take in the same round. The first take comes half a period after the load
//! starts; a take that is late is counted and not made up for.
//!
//! Without versions the median of the longest request must stay under 5 ms: a host that does not
//! hold that was busy, and the run says nothing about versions.

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::levels::error::{Result, UsageSnafu};
use agentrun_bench::stats::{Summary, median};
use agentrun_sdk::SandboxId;
use clap::ValueEnum;
use serde::Serialize;
use tokio::time::{Instant, MissedTickBehavior};

use crate::guest::{Load, Loaded, loaded};
use crate::node::{Bench, DATA, Disks};

/// The median of the longest requests without versions that a quiet host holds.
const QUIET_US: f64 = 5_000.0;

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    /// What the guests do.
    #[arg(long, value_enum, value_delimiter = ',', default_values_t = [Load::Commit, Load::Mixed])]
    loads: Vec<Load>,
    /// The disks that keep versions. `none` is a sandbox without any: it must not move between two
    /// trees.
    #[arg(long, value_enum, value_delimiter = ',', default_values_t = [Kept::None, Kept::Data])]
    disks: Vec<Kept>,
    /// The seconds between two takes; an arm without a take is always there.
    #[arg(long, value_delimiter = ',', default_values_t = [10.0, 1.0])]
    every_secs: Vec<f64>,
    #[arg(long, default_value_t = 5)]
    rounds: u32,
    /// How long one load lasts.
    #[arg(long, default_value_t = 20)]
    seconds: u64,
    /// The file that is loaded.
    #[arg(long, default_value_t = 512)]
    file_mib: u64,
    /// The newest versions that each sandbox keeps.
    #[arg(long, default_value_t = 25)]
    keep_last: u32,
}

/// Which disks of an arm keep versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
enum Kept {
    None,
    Data,
    Root,
    Both,
}

/// One arm.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd, Serialize)]
struct Arm {
    load: Load,
    kept: Kept,
    /// The seconds between two takes; none are taken without it.
    every_secs: Option<f64>,
}

impl Arm {
    fn name(&self) -> String {
        let kept = match self.kept {
            Kept::None => "none",
            Kept::Data => "data",
            Kept::Root => "root",
            Kept::Both => "both",
        };
        let every = match self.every_secs {
            None => "no-takes".to_owned(),
            Some(every) => format!("every-{every}s"),
        };
        format!("{}/{kept}/{every}", self.load.as_str())
    }

    /// The arm that this one is judged against.
    fn base(&self) -> Arm {
        Arm {
            every_secs: None,
            ..*self
        }
    }

    fn disks(&self, keep_last: u32) -> Disks {
        Disks {
            data: matches!(self.kept, Kept::Data | Kept::Both),
            root: matches!(self.kept, Kept::Root | Kept::Both),
            from: None,
            keep_last,
        }
    }

    /// The loaded file, on a disk that is cut.
    fn file(&self) -> String {
        match self.kept {
            Kept::Data | Kept::Both => format!("{DATA}/load"),
            Kept::None | Kept::Root => "/var/tmp/load".to_owned(),
        }
    }
}

/// One take of a sample.
#[derive(Clone, Debug, Serialize)]
struct Taken {
    /// When it was sent, after the start of the load.
    at_ms: f64,
    took_ms: f64,
    /// The status that refused it.
    refused: Option<u16>,
}

/// One sandbox's run.
#[derive(Clone, Debug, Serialize)]
struct Sample {
    round: u32,
    arm: String,
    guest: Loaded,
    takes: Vec<Taken>,
    /// The takes that were due while one still ran.
    late: u64,
    /// The versions and the files of the disk's chain at the end.
    versions: usize,
    layers: u64,
    /// The host's load average at the end.
    load_average: Option<f64>,
}

/// What an arm's rounds came to.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Cell {
    arm: String,
    rounds: usize,
    /// The median of the rates against the arm without takes of the same round.
    rate_ratio: Option<f64>,
    per_second: Option<f64>,
    p50_us: Option<f64>,
    p99_us: Option<f64>,
    p999_us: Option<f64>,
    /// The longest request of each round.
    longest_us: Option<Summary>,
    /// All takes of the arm in one pool.
    take_ms: Option<Summary>,
    takes: usize,
    refused: usize,
    late: u64,
    flushes: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct Report {
    cells: Vec<Cell>,
    samples: Vec<Sample>,
    pub(crate) unsound: Vec<String>,
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        for cell in &self.cells {
            let name = |figure: &str| format!("{}/{figure}", cell.arm);
            metrics.higher(name("rate"), cell.per_second, "per second");
            metrics.higher(name("rate-ratio"), cell.rate_ratio, "ratio");
            metrics.lower(name("p50"), cell.p50_us, "us");
            metrics.lower(name("p99"), cell.p99_us, "us");
            metrics.lower(name("longest"), cell.longest_us.map(|s| s.p50), "us");
            metrics.lower(name("take-p50"), cell.take_ms.map(|s| s.p50), "ms");
            metrics.lower(name("take-max"), cell.take_ms.map(|s| s.max), "ms");
        }
    }
}

impl Report {
    pub(crate) fn text(&self) -> String {
        let mut text = format!(
            "{:<28}{:>9}{:>7}{:>9}{:>9}{:>11}{:>20}{:>7}{:>16}",
            "arm",
            "per s",
            "ratio",
            "p50 us",
            "p99 us",
            "longest us",
            "(range)",
            "takes",
            "take p50/max ms"
        );
        let number = |value: Option<f64>, digits: usize| {
            value.map_or("-".to_owned(), |value| format!("{value:.digits$}"))
        };
        for cell in &self.cells {
            let range = cell
                .longest_us
                .map_or("-".to_owned(), |s| format!("{:.0} to {:.0}", s.min, s.max));
            let takes = cell
                .take_ms
                .map_or("-".to_owned(), |s| format!("{:.1}/{:.1}", s.p50, s.max));
            text.push_str(&format!(
                "\n{:<28}{:>9}{:>7}{:>9}{:>9}{:>11}{range:>20}{:>7}{takes:>16}",
                cell.arm,
                number(cell.per_second, 0),
                number(cell.rate_ratio, 2),
                number(cell.p50_us, 0),
                number(cell.p99_us, 0),
                number(cell.longest_us.map(|s| s.p50), 0),
                cell.takes,
            ));
        }
        text
    }
}

fn arms(args: &Args) -> Vec<Arm> {
    let mut arms = Vec::new();
    for &load in &args.loads {
        for &kept in &args.disks {
            let base = Arm {
                load,
                kept,
                every_secs: None,
            };
            arms.push(base);
            if kept != Kept::None {
                arms.extend(args.every_secs.iter().map(|every| Arm {
                    every_secs: Some(*every),
                    ..base
                }));
            }
        }
    }
    arms
}

pub(crate) async fn run(bench: &Bench, args: &Args) -> Result<Report> {
    let positive = args.every_secs.iter().all(|every| *every > 0.0);
    if args.rounds == 0 || args.seconds == 0 || args.file_mib == 0 || !positive {
        return UsageSnafu {
            message: "a run has a round, a second, a MiB and a time between two takes at least",
        }
        .fail();
    }
    let arms = arms(args);
    let mut samples = Vec::new();
    for round in 0..args.rounds {
        // A host that gets slower or faster meets every arm alike.
        for place in 0..arms.len() {
            let arm = arms[(place + round as usize) % arms.len()];
            eprintln!("round {} of {}: {}", round + 1, args.rounds, arm.name());
            samples.push(sample(bench, args, round, &arm).await?);
        }
    }
    Ok(judge(&arms, samples))
}

async fn sample(bench: &Bench, args: &Args, round: u32, arm: &Arm) -> Result<Sample> {
    let disks = arm.disks(args.keep_last);
    let created = bench.create(&disks).await?;
    let sampled = in_sandbox(bench, args, round, arm, &disks, &created.id).await;
    let deleted = bench.node.delete(&created.id).await;
    let sample = sampled?;
    deleted?;
    Ok(sample)
}

async fn in_sandbox(
    bench: &Bench,
    args: &Args,
    round: u32,
    arm: &Arm,
    disks: &Disks,
    id: &SandboxId,
) -> Result<Sample> {
    bench.equip(id, disks).await?;
    let file = arm.file();
    let mib = args.file_mib.to_string();
    let fill = ["disk-fill", "--file", &file, "--mib", &mib];
    bench.program(id, &fill).await?;
    let seconds = args.seconds.to_string();
    let load = [
        "disk",
        "--file",
        &file,
        "--load",
        arm.load.as_str(),
        "--seconds",
        &seconds,
    ];
    let start = Instant::now();
    let guest = bench.program(id, &load);
    let takes = takes(
        bench,
        id,
        arm,
        disks.root,
        start,
        Duration::from_secs(args.seconds),
    );
    let (guest, takes) = tokio::join!(guest, takes);
    let guest = loaded(&guest?)?;
    let (takes, late) = takes?;
    let (versions, layers) = if disks.data || disks.root {
        let page = bench.versions(id).await?;
        (page.versions.len(), page.layers)
    } else {
        (0, 0)
    };
    Ok(Sample {
        round,
        arm: arm.name(),
        guest,
        takes,
        late,
        versions,
        layers,
        load_average: std::fs::read_to_string("/proc/loadavg")
            .ok()
            .and_then(|text| text.split_whitespace().next()?.parse().ok()),
    })
}

/// Takes a version each period while the load runs.
async fn takes(
    bench: &Bench,
    id: &SandboxId,
    arm: &Arm,
    root: bool,
    start: Instant,
    run: Duration,
) -> Result<(Vec<Taken>, u64)> {
    let mut taken = Vec::new();
    let Some(every) = arm.every_secs else {
        return Ok((taken, 0));
    };
    let every = Duration::from_secs_f64(every);
    let mut ticks = tokio::time::interval_at(start + every / 2, every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut due = 0u64;
    loop {
        let at = ticks.tick().await;
        if at >= start + run {
            break;
        }
        let sent = start.elapsed();
        due = (sent.as_secs_f64() / every.as_secs_f64()) as u64 + 1;
        let (took, answer) = bench.take(id, root, false).await?;
        taken.push(Taken {
            at_ms: sent.as_secs_f64() * 1e3,
            took_ms: took.as_secs_f64() * 1e3,
            refused: answer.err(),
        });
    }
    let late = due.saturating_sub(taken.len() as u64);
    Ok((taken, late))
}

fn judge(arms: &[Arm], samples: Vec<Sample>) -> Report {
    let mut of: BTreeMap<&str, Vec<&Sample>> = BTreeMap::new();
    for sample in &samples {
        of.entry(&sample.arm).or_default().push(sample);
    }
    let mut unsound = Vec::new();
    let mut cells = Vec::new();
    for arm in arms {
        let name = arm.name();
        let own = of.get(name.as_str()).cloned().unwrap_or_default();
        let base = of
            .get(arm.base().name().as_str())
            .cloned()
            .unwrap_or_default();
        let ratios = own.iter().filter_map(|sample| {
            let base = base.iter().find(|base| base.round == sample.round)?;
            Some(sample.guest.per_second / base.guest.per_second)
        });
        let of_rounds =
            |figure: fn(&Loaded) -> f64| median(own.iter().map(|sample| figure(&sample.guest)));
        let longest: Vec<f64> = own.iter().map(|sample| sample.guest.longest_us).collect();
        let times: Vec<f64> = (own.iter())
            .flat_map(|sample| &sample.takes)
            .filter(|take| take.refused.is_none())
            .map(|take| take.took_ms)
            .collect();
        let refused = (own.iter())
            .flat_map(|sample| &sample.takes)
            .filter(|take| take.refused.is_some())
            .count();
        let cell = Cell {
            rounds: own.len(),
            rate_ratio: arm.every_secs.and_then(|_| median(ratios)),
            per_second: of_rounds(|guest| guest.per_second),
            p50_us: of_rounds(|guest| guest.p50_us),
            p99_us: of_rounds(|guest| guest.p99_us),
            p999_us: of_rounds(|guest| guest.p999_us),
            longest_us: Summary::of(&longest),
            take_ms: Summary::of(&times),
            takes: times.len(),
            refused,
            late: own.iter().map(|sample| sample.late).sum(),
            flushes: own.iter().map(|sample| sample.guest.flushes).sum(),
            arm: name,
        };
        if arm.every_secs.is_none()
            && let Some(longest) = cell.longest_us
            && longest.p50 >= QUIET_US
        {
            unsound.push(format!(
                "the host was busy: without a take the longest request of {} is {:.1} ms at the median",
                cell.arm,
                longest.p50 / 1e3
            ));
        }
        if cell.refused > 0 {
            unsound.push(format!(
                "{} takes of {} were refused",
                cell.refused, cell.arm
            ));
        }
        cells.push(cell);
    }
    Report {
        cells,
        samples,
        unsound,
    }
}

#[cfg(test)]
#[path = "io.test.rs"]
mod tests;
