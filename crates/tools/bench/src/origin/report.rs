//! The cold-cell report, as JSON and as text.
//!
//! A burst's wall is its slowest restore; its first-wave split takes the first 240 restores in
//! the order they began (not the order they ended, which moves the wave's slowest into the
//! rest). A restore's usable time runs from its send to the answer of the first command its
//! guest ran. Times are microseconds, nearest rank.
//!
//! The run's summary, over the reported bursts (warm-ups are not reported): `samples` is the
//! number of bursts; `restore_us` the bursts' walls, each the time to the burst's last answer;
//! `burst_restore_us` every restore of every burst; `usable_us` every restore's usable time;
//! `read_back_us` every read-back; `placed_usable_us` the placed creates' usable times.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::levels::metrics::PhaseDelta;
use crate::levels::report::Population;
use serde::Serialize;

use crate::origin::sample::{HostMemory, Peak, ProcessStat};

/// The report's schema.
pub const SCHEMA: u32 = 1;
/// The restores the first wave holds.
pub const FIRST_WAVE: usize = 240;

/// One restore of a burst.
#[derive(Clone, Debug)]
pub struct Restore {
    pub began: Instant,
    pub ended: Instant,
    pub ok: bool,
    pub status: u16,
    pub reason: Option<String>,
    /// Where the guest was followed: when its first command answered, or why it did not.
    pub usable: Option<Result<Instant, String>>,
}

impl Restore {
    pub fn span(&self) -> Duration {
        self.ended.duration_since(self.began)
    }

    /// From the send to the guest's first command's answer, where it answered.
    pub fn usable_span(&self) -> Option<Duration> {
        match &self.usable {
            Some(Ok(at)) => Some(at.duration_since(self.began)),
            _ => None,
        }
    }
}

/// A checkpoint the producer made.
#[derive(Clone, Debug, Default, Serialize)]
pub struct CheckpointReport {
    pub artifact_id: String,
    pub create_ms: f64,
    pub fill_ms: f64,
    pub pause_ms: f64,
    pub publish_ms: f64,
    pub manifest_digest: Option<String>,
    /// The SHA-256 of the memory fill its guest held.
    pub fill_digest: Option<String>,
}

/// One burst's numbers.
#[derive(Clone, Debug, Default, Serialize)]
pub struct BurstReport {
    pub width: usize,
    pub ok: usize,
    pub failed: usize,
    /// The slowest restore of the burst.
    pub burst_wall_us: u64,
    pub fastest_us: u64,
    pub p50_us: u64,
    pub p99_us: u64,
    pub restores: Population,
    /// The first 240 restores in the order they began, and the rest.
    pub first_wave: Population,
    pub rest: Population,
    /// From the push of the burst's checkpoints to the consumer holding them at their level.
    pub push_settle_ms: Option<f64>,
    /// Each restore's usable time, where its guest was followed.
    pub usable: Option<Population>,
    pub usable_failed: usize,
    pub read_back: Option<Population>,
    pub read_back_failed: usize,
    /// The consumer's remote process from the burst's start to the end of its read-back: its
    /// peak memory, its threads, its context switches, and the host's kernel memory.
    pub peak: Option<Peak>,
    /// The reduced columns of the consumer's metrics over the burst.
    pub counters: BTreeMap<String, f64>,
    /// The same columns from the burst's last answer to the end of its read-back and tail.
    pub tail_counters: BTreeMap<String, f64>,
    pub phases: BTreeMap<String, PhaseDelta>,
    pub host_before: Option<HostMemory>,
    pub host_after: Option<HostMemory>,
    pub processes_after: Vec<ProcessStat>,
    pub remote_cpu_secs: Option<f64>,
    /// The failed restores by the status they answered (0: no answer).
    pub failed_by_status: BTreeMap<u16, usize>,
    /// The first few reasons a restore failed.
    pub failures: Vec<String>,
    /// Where the burst took from the warm stock: the stock, its outage and its takes.
    pub warm: Option<WarmReport>,
}

/// The warm stock a burst took from: built of the burst's checkpoints before it, each stocked
/// guest under a key that names its checkpoint, and (with `--warm-outage`) held across an outage
/// of the remote process.
#[derive(Clone, Debug, Default, Serialize)]
pub struct WarmReport {
    /// The stocked guests asked.
    pub stock: usize,
    pub built: usize,
    pub build_failed: usize,
    /// Each stocked guest's create, to its answer.
    pub build: Option<Population>,
    /// From the first create's send to the last answer.
    pub build_wall_ms: f64,
    /// The stocked guests the consumer listed after the build, before any outage.
    pub listed: usize,
    /// The remote process's outage: from its kill to its metrics answering again.
    pub outage_ms: Option<f64>,
    /// The stocked guests the consumer listed once the remote process was back.
    pub listed_after_outage: Option<usize>,
    /// The takes that took a guest, and those that found no stock.
    pub taken: usize,
    pub no_warm: usize,
    /// The taken guests whose fill does not hold their checkpoint's digest, each with what it
    /// held.
    pub digest_mismatches: Vec<String>,
    /// The guests whose fill was judged.
    pub digests_checked: usize,
    /// Stocked guests no take took, killed after the burst, and those whose kill left them.
    pub left: usize,
    pub left_unkilled: usize,
    /// What failed, each with its step.
    pub failures: Vec<String>,
}

impl WarmReport {
    /// Whether the stock failed the burst: a build failed, stock was lost (in the outage or
    /// before the burst), a take found none while the stock held enough for every take, or a
    /// taken guest's fill does not hold its checkpoint's digest.
    pub fn failed_any(&self, width: usize) -> bool {
        self.build_failed > 0
            || self.listed < self.built
            || self
                .listed_after_outage
                .is_some_and(|listed| listed < self.built)
            || self.taken < self.built.min(width)
            || !self.digest_mismatches.is_empty()
            || !self.failures.is_empty()
    }
}

/// The restores' population, the first wave's and the rest's.
pub fn waves(restores: &[Restore]) -> (Population, Population, Population) {
    let mut began: Vec<&Restore> = restores.iter().filter(|restore| restore.ok).collect();
    began.sort_by_key(|restore| restore.began);
    let spans: Vec<Duration> = began.iter().map(|restore| restore.span()).collect();
    let wave = spans.len().min(FIRST_WAVE);
    (
        Population::of(&spans),
        Population::of(&spans[..wave]),
        Population::of(&spans[wave..]),
    )
}

impl BurstReport {
    /// The numbers of `restores` (in any order).
    pub fn of(restores: &[Restore]) -> BurstReport {
        let (all, first_wave, rest) = waves(restores);
        let followed = restores.iter().any(|restore| restore.usable.is_some());
        let usable: Vec<Duration> = restores.iter().filter_map(Restore::usable_span).collect();
        let usable_failures: Vec<String> = restores
            .iter()
            .filter_map(|restore| match &restore.usable {
                Some(Err(reason)) => Some(reason.clone()),
                _ => None,
            })
            .collect();
        BurstReport {
            width: restores.len(),
            ok: restores.iter().filter(|restore| restore.ok).count(),
            failed: restores.iter().filter(|restore| !restore.ok).count(),
            burst_wall_us: all.max_us,
            fastest_us: all.min_us,
            p50_us: all.p50_us,
            p99_us: all.p99_us,
            restores: all,
            first_wave,
            rest,
            usable: followed.then(|| Population::of(&usable)),
            usable_failed: usable_failures.len(),
            failed_by_status: restores.iter().filter(|restore| !restore.ok).fold(
                BTreeMap::new(),
                |mut counts, restore| {
                    *counts.entry(restore.status).or_insert(0) += 1;
                    counts
                },
            ),
            failures: restores
                .iter()
                .filter_map(|restore| restore.reason.clone())
                .chain(
                    usable_failures
                        .into_iter()
                        .map(|reason| format!("usable: {reason}")),
                )
                .take(10)
                .collect(),
            ..BurstReport::default()
        }
    }

    /// Whether anything of the burst failed: a restore or a take, a guest's first command, a
    /// read-back or the warm stock.
    pub fn failed_any(&self) -> bool {
        self.failed > 0
            || self.usable_failed > 0
            || self.read_back_failed > 0
            || self
                .warm
                .as_ref()
                .is_some_and(|warm| warm.failed_any(self.width))
    }
}

/// A figure's percentiles, in microseconds, nearest rank.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Percentiles {
    pub count: usize,
    pub min: u64,
    pub p50: u64,
    pub p90: u64,
    pub p99: u64,
    pub max: u64,
    pub mean: u64,
}

impl Percentiles {
    /// The percentiles of `us`, or none where it is empty.
    pub fn of(us: &[u64]) -> Option<Percentiles> {
        if us.is_empty() {
            return None;
        }
        let spans: Vec<Duration> = us.iter().map(|us| Duration::from_micros(*us)).collect();
        let population = Population::of(&spans);
        Some(Percentiles {
            count: population.count,
            min: population.min_us,
            p50: population.p50_us,
            p90: population.p90_us,
            p99: population.p99_us,
            max: population.max_us,
            mean: population.mean_us,
        })
    }
}

/// The placed creates: sent at once over the consumer's placement channel.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PlacedReport {
    /// The creates sent.
    pub sent: usize,
    /// From each create's send to the node's answer.
    pub answered: Option<Population>,
    /// From each create's send to its settle: the answer where it answered ready, else the
    /// settle frame its channel carried.
    pub settled: Option<Population>,
    /// From each create's send to its application's business service answering its template's
    /// id, with `--aio-usable`.
    pub usable: Option<Population>,
    pub failed: usize,
    /// The failed creates by class: the reply's outcome or code, or the step that failed.
    pub failed_by_class: BTreeMap<String, usize>,
    /// Guests whose business service answered another template's id.
    pub wrong_template: usize,
    /// The first few failures.
    pub failures: Vec<String>,
}

/// The whole run's report.
#[derive(Clone, Debug, Default, Serialize)]
pub struct OriginReport {
    pub schema: u32,
    pub cell: Option<String>,
    pub started_at: String,
    pub wall_ms: f64,
    pub arguments: serde_json::Value,
    pub source_profile: String,
    pub fetch_config: Option<String>,
    pub checkpoints: Vec<CheckpointReport>,
    /// How long the consumer took to hold what was pushed.
    pub push_settle_ms: Option<f64>,
    pub bursts: Vec<BurstReport>,
    /// The reported bursts.
    pub samples: usize,
    /// The bursts' walls: each the time to its last restore's answer.
    pub restore_us: Option<Percentiles>,
    /// Every restore of every reported burst.
    pub burst_restore_us: Option<Percentiles>,
    /// Every followed restore's usable time.
    pub usable_us: Option<Percentiles>,
    /// Every read-back.
    pub read_back_us: Option<Percentiles>,
    pub warm_restore_us: Option<u64>,
    pub placed: Option<PlacedReport>,
    pub placed_usable_us: Option<Percentiles>,
    pub cycles: Vec<f64>,
    pub restarts: Vec<RestartReport>,
    pub control_outage: Option<ControlOutageReport>,
    pub outage_creates: Option<Population>,
    pub beside_publish_ms: Option<f64>,
    pub recapture: Option<RecaptureReport>,
    pub resize: Option<Population>,
    pub notes: Vec<String>,
}

impl OriginReport {
    /// Fills the summary from the reported bursts and the placed creates.
    pub fn summarize(&mut self) {
        let figures = |pick: &dyn Fn(&BurstReport) -> Vec<u64>| {
            Percentiles::of(&self.bursts.iter().flat_map(pick).collect::<Vec<u64>>())
        };
        let restore_us = figures(&|burst| {
            if burst.ok > 0 {
                vec![burst.burst_wall_us]
            } else {
                Vec::new()
            }
        });
        let burst_restore_us = figures(&|burst| burst.restores.samples_us.clone());
        let usable_us = figures(&|burst| {
            burst
                .usable
                .as_ref()
                .map(|usable| usable.samples_us.clone())
                .unwrap_or_default()
        });
        let read_back_us = figures(&|burst| {
            burst
                .read_back
                .as_ref()
                .map(|read| read.samples_us.clone())
                .unwrap_or_default()
        });
        self.samples = self.bursts.len();
        self.restore_us = restore_us;
        self.burst_restore_us = burst_restore_us;
        self.usable_us = usable_us;
        self.read_back_us = read_back_us;
        self.placed_usable_us = self
            .placed
            .as_ref()
            .and_then(|placed| placed.usable.as_ref())
            .and_then(|usable| Percentiles::of(&usable.samples_us));
    }

    /// Whether a check of the run failed.
    pub fn failed_any(&self) -> bool {
        self.bursts.iter().any(BurstReport::failed_any)
            || self
                .restarts
                .iter()
                .any(|restart| restart.probes_failed > 0)
            || self
                .placed
                .as_ref()
                .is_some_and(|placed| placed.failed > 0 || placed.wrong_template > 0)
            || self
                .control_outage
                .as_ref()
                .is_some_and(|outage| !outage.failures.is_empty())
            || self
                .recapture
                .as_ref()
                .is_some_and(|recapture| recapture.mismatch.is_some())
    }
}

/// The consumer's control process killed with every restored guest running.
#[derive(Clone, Debug, Default, Serialize)]
pub struct ControlOutageReport {
    /// From the kill to the control process's readiness.
    pub down_ms: f64,
    /// The VMM processes on the host before the kill, while the process was down, and after it
    /// was back.
    pub vmms_before: usize,
    pub vmms_down: usize,
    pub vmms_after: usize,
    /// Whether the remote process answered its metrics while the control process was down.
    pub remote_served: bool,
    /// The guests that read their fill back after the outage, and their read-back.
    pub probes_ok: usize,
    pub probe: Option<Population>,
    /// What failed, each with its guest or its step.
    pub failures: Vec<String>,
}

/// A restored guest checkpointed and published again, and a guest restored from that.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RecaptureReport {
    /// The pause, seal and publication on the consumer.
    pub recapture_ms: f64,
    /// The restore of the recaptured checkpoint, to its answer.
    pub restore_us: u64,
    /// The digest the producer's guest wrote, and the one the guest restored from the
    /// recapture held.
    pub wanted: Option<String>,
    pub held: Option<String>,
    /// Why the two differ, where they do.
    pub mismatch: Option<String>,
}

/// One restart of a consumer process, and what its probes found.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RestartReport {
    pub process: String,
    pub down_ms: f64,
    pub probes_ok: usize,
    pub probes_failed: usize,
    pub probe: Option<Population>,
    pub fresh: Option<Population>,
}

fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

fn population(name: &str, population: &Population) -> String {
    format!(
        "  {name}: n {} min {} p50 {} p99 {} max {} ms",
        population.count,
        ms(population.min_us),
        ms(population.p50_us),
        ms(population.p99_us),
        ms(population.max_us)
    )
}

/// The report as text.
pub fn text(report: &OriginReport) -> String {
    let mut lines = vec![format!(
        "cold cell {}: {} checkpoint(s), {} burst(s) in {:.0} ms",
        report.cell.as_deref().unwrap_or("-"),
        report.checkpoints.len(),
        report.bursts.len(),
        report.wall_ms
    )];
    if let Some(settle) = report.push_settle_ms {
        lines.push(format!("  push settled in {settle:.0} ms"));
    }
    for (index, burst) in report.bursts.iter().enumerate() {
        lines.push(format!(
            "burst {index}: width {} ok {} failed {}: wall {} fastest {} p50 {} p99 {} ms",
            burst.width,
            burst.ok,
            burst.failed,
            ms(burst.burst_wall_us),
            ms(burst.fastest_us),
            ms(burst.p50_us),
            ms(burst.p99_us)
        ));
        lines.push(population("first wave", &burst.first_wave));
        lines.push(population("rest", &burst.rest));
        if let Some(usable) = &burst.usable {
            lines.push(population("usable", usable));
        }
        if burst.usable_failed > 0 {
            lines.push(format!("  usable failed: {}", burst.usable_failed));
        }
        if let Some(read_back) = &burst.read_back {
            lines.push(population("read-back", read_back));
        }
        if burst.read_back_failed > 0 {
            lines.push(format!("  read-back failed: {}", burst.read_back_failed));
        }
        if let Some(peak) = &burst.peak {
            lines.push(format!(
                "  remote process: peak resident {} KiB, peak proportional {} KiB, {} threads at the peak",
                peak.hwm_kib.map_or("-".to_owned(), |kib| kib.to_string()),
                peak.pss_peak_kib.map_or("-".to_owned(), |kib| kib.to_string()),
                peak.threads_at_peak.values().sum::<u64>()
            ));
        }
        if let Some(warm) = &burst.warm {
            lines.push(format!(
                "  warm stock: {} asked, {} built ({} failed) in {:.0} ms, {} listed{}; {} taken, {} found none, {} left ({} not killed); fills judged {}, {} mismatched",
                warm.stock,
                warm.built,
                warm.build_failed,
                warm.build_wall_ms,
                warm.listed,
                match (warm.outage_ms, warm.listed_after_outage) {
                    (Some(down), Some(listed)) => {
                        format!(", the remote process out {down:.0} ms, {listed} listed after")
                    }
                    _ => String::new(),
                },
                warm.taken,
                warm.no_warm,
                warm.left,
                warm.left_unkilled,
                warm.digests_checked,
                warm.digest_mismatches.len()
            ));
            if let Some(build) = &warm.build {
                lines.push(population("stock build", build));
            }
            for failure in warm.failures.iter().chain(&warm.digest_mismatches) {
                lines.push(format!("  warm failed: {failure}"));
            }
        }
        for column in ["bytes_fetched", "requests", "joined"] {
            if let Some(value) = burst.counters.get(column) {
                lines.push(format!("  {column}: {value:.0}"));
            }
        }
        for failure in &burst.failures {
            lines.push(format!("  failed: {failure}"));
        }
    }
    for (name, figure) in [
        ("bursts' walls", &report.restore_us),
        ("every restore", &report.burst_restore_us),
        ("every usable", &report.usable_us),
        ("every read-back", &report.read_back_us),
    ] {
        if let Some(figure) = figure {
            lines.push(format!(
                "{name} over {} sample(s): p50 {} p99 {} max {} ms",
                figure.count,
                ms(figure.p50),
                ms(figure.p99),
                ms(figure.max)
            ));
        }
    }
    if let Some(placed) = &report.placed {
        lines.push(format!(
            "placed creates: {} sent, {} failed, {} wrong template",
            placed.sent, placed.failed, placed.wrong_template
        ));
        for (name, value) in [
            ("answered", &placed.answered),
            ("settled", &placed.settled),
            ("usable", &placed.usable),
        ] {
            if let Some(value) = value {
                lines.push(population(name, value));
            }
        }
        for failure in &placed.failures {
            lines.push(format!("  failed: {failure}"));
        }
    }
    for (name, value) in [
        ("outage creates", &report.outage_creates),
        ("resize", &report.resize),
    ] {
        if let Some(value) = value {
            lines.push(population(name, value));
        }
    }
    if let Some(outage) = &report.control_outage {
        lines.push(format!(
            "control outage: down {:.0} ms, VMMs {} / {} / {}, remote served {}, probes ok {}",
            outage.down_ms,
            outage.vmms_before,
            outage.vmms_down,
            outage.vmms_after,
            outage.remote_served,
            outage.probes_ok
        ));
        for failure in &outage.failures {
            lines.push(format!("  failed: {failure}"));
        }
    }
    if let Some(recapture) = &report.recapture {
        lines.push(format!(
            "recapture: {:.0} ms, its restore {} ms{}",
            recapture.recapture_ms,
            ms(recapture.restore_us),
            recapture
                .mismatch
                .as_ref()
                .map_or(String::new(), |why| format!(", failed: {why}"))
        ));
    }
    for restart in &report.restarts {
        lines.push(format!(
            "restart of {}: down {:.0} ms, probes ok {} failed {}",
            restart.process, restart.down_ms, restart.probes_ok, restart.probes_failed
        ));
    }
    for note in &report.notes {
        lines.push(format!("note: {note}"));
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
