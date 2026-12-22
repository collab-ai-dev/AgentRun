//! The report of a run: what was asked, what came of it, and whether the run itself holds.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use agentrun_bench::authority::{Authority, Conditions, decide};
use agentrun_bench::host::{Host, command_output};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::cell::{Busy, CellSample, Ran, loses_nodes};
use crate::cli::CellArgs;
use crate::load::{Ending, Got};
use crate::readings::Readings;
use crate::scenario::Scenario;

/// The version of the reports; results of two versions are not compared.
const SCHEMA: u32 = 1;

/// What no run of the harness can show.
const LIMITS: [&str; 6] = [
    "Replicas and nodes share one host: a rate is that host's, not a deployment's.",
    "The link is in process: HTTP/2, TLS and the kernel cost nothing here.",
    "A sandbox is a charge and a timer: no VMM, image, disk or guest.",
    "Callers use the placement worker directly: no HTTP, authentication or store.",
    "Every take of warm stock finds none.",
    "In virtual time computing costs nothing: policy shows, throughput does not.",
];

/// Where and of what a run was made.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Origin {
    schema: u32,
    commit: Option<String>,
    /// The tree differed from the commit.
    dirty: Option<bool>,
    binary_sha256: Option<String>,
    build: &'static str,
    command: Vec<String>,
    host: Host,
    load_average: Option<String>,
    authority: Authority,
    authority_reasons: Vec<&'static str>,
}

impl Origin {
    pub(crate) fn read() -> Self {
        let host = Host::read(false);
        let debug_build = cfg!(debug_assertions);
        let decision = decide(&Conditions {
            debug_build,
            linux: cfg!(target_os = "linux"),
            nested_guest: host.nested_guest,
            simulated_vmm: false,
            attested_exclusive: false,
            pressure_readable: false,
            stall_within_baseline: None,
            other_runs_seen: false,
        });
        let binary = std::env::current_exe().and_then(std::fs::read).ok();
        let load_average = if cfg!(target_os = "linux") {
            std::fs::read_to_string("/proc/loadavg").ok()
        } else {
            command_output("sysctl", &["-n", "vm.loadavg"])
        };
        Origin {
            schema: SCHEMA,
            commit: command_output("git", &["rev-parse", "HEAD"]),
            dirty: command_output("git", &["status", "--porcelain", "--untracked-files=no"])
                .map(|changes| !changes.trim().is_empty()),
            binary_sha256: binary.map(|bytes| hex::encode(Sha256::digest(bytes))),
            build: if debug_build { "debug" } else { "release" },
            command: std::env::args().collect(),
            host,
            load_average: load_average.map(|text| text.trim().to_owned()),
            authority: decision.authority,
            authority_reasons: decision.reasons,
        }
    }
}

/// Exact order statistics, by nearest rank.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Quantiles {
    pub(crate) p50: f64,
    pub(crate) p95: f64,
    pub(crate) p99: f64,
    pub(crate) max: f64,
}

impl Quantiles {
    /// Of `values`, each divided by `unit`; none of no values.
    pub(crate) fn of(mut values: Vec<u64>, unit: f64) -> Option<Self> {
        values.sort_unstable();
        let last = values.last().copied()?;
        let rank = |percent: usize| {
            let at = (values.len() * percent).div_ceil(100).max(1) - 1;
            values.get(at).copied().unwrap_or(last) as f64 / unit
        };
        Some(Quantiles {
            p50: rank(50),
            p95: rank(95),
            p99: rank(99),
            max: last as f64 / unit,
        })
    }
}

/// How the creates of one shape ended.
#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Shape {
    pub(crate) submitted: u64,
    pub(crate) ready: u64,
    pub(crate) failed: u64,
    pub(crate) timed_out: u64,
    /// From arrival to the caller's answer, of the ready ones.
    pub(crate) latency_ms: Option<Quantiles>,
    #[serde(skip)]
    latencies: Vec<u64>,
}

/// One second of the load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Second {
    pub(crate) submitted: u64,
    pub(crate) admitted: u64,
    pub(crate) ready: u64,
    pub(crate) failed: u64,
    pub(crate) timed_out: u64,
}

/// What arrived and what came out, in the measured part of the load.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Throughput {
    pub(crate) planned: u64,
    /// Creates the generator did not send before the arrivals ended: a run with any measured the
    /// generator.
    pub(crate) not_injected: u64,
    pub(crate) injected_per_second: f64,
    /// From the planned to the real arrival.
    pub(crate) lag_ms: Option<Quantiles>,
    pub(crate) from_ms: u64,
    pub(crate) to_ms: u64,
    pub(crate) submitted: u64,
    pub(crate) ready: u64,
    pub(crate) ready_per_second: f64,
    /// The fewest ready answers of a second of the measured part.
    pub(crate) lowest_ready_second: u64,
    pub(crate) seconds: Vec<Second>,
}

/// One statement about the run that must hold.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Check {
    pub(crate) name: &'static str,
    pub(crate) held: bool,
    pub(crate) detail: String,
}

/// A cell's report.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct CellReport {
    /// What widened a limit of production: a run with any is a diagnostic.
    pub(crate) overrides: Vec<&'static str>,
    pub(crate) time: &'static str,
    /// The first figures to read: a good latency over few survivors means nothing.
    pub(crate) lowest_live_nodes: i64,
    pub(crate) largest_result_backlog: i64,
    pub(crate) submitted: u64,
    pub(crate) ready: u64,
    pub(crate) failed: u64,
    pub(crate) timed_out: u64,
    pub(crate) reasons: BTreeMap<String, u64>,
    pub(crate) throughput: Throughput,
    pub(crate) latency_ms: Option<Quantiles>,
    pub(crate) shapes: BTreeMap<String, Shape>,
    /// How long a submission held its caller's thread.
    pub(crate) door_us: Option<Quantiles>,
    /// The part of one core the engines' turns took: all replicas' together.
    pub(crate) engine_cores: f64,
    pub(crate) busy_cores: Busy,
    pub(crate) messages: Messages,
    /// Creates more than one node admitted, and attempts the scheduler went on without.
    pub(crate) admitted_twice: u64,
    pub(crate) passed_over: u64,
    pub(crate) lost_nodes: u64,
    pub(crate) joined_nodes: u64,
    pub(crate) sandboxes_left: u64,
    pub(crate) setup_ms: u64,
    pub(crate) wall_ms: u64,
    pub(crate) lasted_ms: u64,
    pub(crate) drained: bool,
    pub(crate) checks: Vec<Check>,
    /// The creates each node admitted.
    pub(crate) admitted_by_node: Vec<u64>,
    /// The ready creates of each tenant, in the tenants' order.
    pub(crate) ready_by_tenant: Vec<u64>,
    pub(crate) samples: Vec<CellSample>,
    /// The scheduler's own families, over the load; every replica counts in them.
    pub(crate) placement: Readings,
    pub(crate) args: CellArgs,
    pub(crate) scenario: Scenario,
    pub(crate) limits: [&'static str; 6],
}

/// What went between replicas and nodes.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub(crate) struct Messages {
    pub(crate) direct_creates: u64,
    pub(crate) tickets: u64,
    pub(crate) offers: u64,
    pub(crate) offered_creates: u64,
    pub(crate) reports: u64,
    pub(crate) report_bytes: u64,
    pub(crate) resyncs: u64,
    pub(crate) broken_deltas: u64,
    /// Creates, tickets and offers for each ready create.
    pub(crate) for_each_ready: f64,
}

impl CellReport {
    pub(crate) fn of(args: &CellArgs, ran: Ran) -> Self {
        let load = &ran.load;
        let mut shapes: BTreeMap<String, Shape> = BTreeMap::new();
        let mut ready_by_tenant = vec![0; load.tenants.len()];
        let seconds = ran.tally.by_second.len();
        let mut by_second = vec![Second::default(); seconds];
        let second = |us: u64| usize::try_from(us / 1_000_000).unwrap_or(usize::MAX);
        let (mut lags, mut doors) = (Vec::new(), Vec::new());
        let (mut submitted, mut unanswered) = (0, 0);
        let mut last_sent = 0;
        for (index, slot) in load.slots.iter().enumerate() {
            let index = index as u64;
            let Some(sent) = slot.submitted_us() else {
                continue;
            };
            submitted += 1;
            last_sent = last_sent.max(sent);
            lags.push(sent.saturating_sub(load.planned_us(index)));
            let of = load.scenario.workload(load.seed, index);
            let shape = shapes
                .entry(load.scenario.workloads[of].name.clone())
                .or_default();
            shape.submitted += 1;
            if let Some(at) = by_second.get_mut(second(sent)) {
                at.submitted += 1;
            }
            let Some(got) = slot.got() else {
                unanswered += 1;
                continue;
            };
            doors.push(u64::from(got.door_ns));
            shape.ended(&got);
            if let Some(at) = by_second.get_mut(second(got.ended_us)) {
                match got.ending {
                    Ending::Ready => at.ready += 1,
                    Ending::Failed => at.failed += 1,
                    Ending::TimedOut => at.timed_out += 1,
                }
            }
            if got.ending == Ending::Ready {
                ready_by_tenant[load.tenant(index)] += 1;
            }
        }
        for (at, second) in by_second.iter_mut().enumerate() {
            second.admitted = ran.tally.by_second[at].load(Ordering::Relaxed);
        }
        let latencies = shapes.values().flat_map(|shape| &shape.latencies).copied();
        let latency_ms = Quantiles::of(latencies.collect(), 1e3);
        for shape in shapes.values_mut() {
            shape.latency_ms = Quantiles::of(std::mem::take(&mut shape.latencies), 1e3);
        }
        let sum = |of: fn(&Shape) -> u64| shapes.values().map(of).sum::<u64>();
        let (ready, failed, timed_out) = (
            sum(|shape| shape.ready),
            sum(|shape| shape.failed),
            sum(|shape| shape.timed_out),
        );
        let from_ms = args.warmup_ms;
        let to_ms = args.duration_ms.unwrap_or(ran.lasted_ms).max(from_ms + 1);
        // The last second is measured where the load filled it.
        let measured = usize::try_from(from_ms / 1_000).unwrap_or(0)
            ..usize::try_from(to_ms / 1_000)
                .unwrap_or(usize::MAX)
                .min(seconds);
        let within = by_second.get(measured).unwrap_or_default();
        let part = |of: fn(&Second) -> u64| within.iter().map(of).sum::<u64>();
        let (part_submitted, part_ready) = (part(|of| of.submitted), part(|of| of.ready));
        let long = within.len().max(1) as f64;
        let ready_per_second = if within.is_empty() {
            ready as f64 * 1e3 / to_ms as f64
        } else {
            part_ready as f64 / long
        };
        let throughput = Throughput {
            planned: load.slots.len() as u64,
            not_injected: load.slots.len() as u64 - submitted,
            injected_per_second: submitted as f64 * 1e6 / last_sent.max(1) as f64,
            lag_ms: Quantiles::of(lags, 1e3),
            from_ms,
            to_ms,
            submitted: part_submitted,
            ready: part_ready,
            ready_per_second,
            lowest_ready_second: within.iter().map(|of| of.ready).min().unwrap_or_default(),
            seconds: trimmed(by_second),
        };
        let messages = messages(&ran, ready);
        let mut report = CellReport {
            overrides: args.overrides(),
            time: if args.virtual_time { "virtual" } else { "wall" },
            lowest_live_nodes: ran.readings.gauge("live_nodes_lowest"),
            largest_result_backlog: ran.readings.gauge("result_backlog_largest"),
            submitted,
            ready,
            failed,
            timed_out,
            reasons: load.reasons.lock().clone(),
            throughput,
            latency_ms,
            shapes,
            door_us: Quantiles::of(doors, 1e3),
            engine_cores: ran.readings.total("turn_seconds") / ran.wall.as_secs_f64().max(1e-9),
            busy_cores: ran.busy,
            messages,
            admitted_twice: ran.tally.admitted_twice(),
            passed_over: ran.readings.count("attempts_passed_over_total"),
            lost_nodes: ran.lost_nodes,
            joined_nodes: ran.joined_nodes,
            sandboxes_left: ran.live,
            setup_ms: u64::try_from(ran.setup.as_millis()).unwrap_or(u64::MAX),
            wall_ms: u64::try_from(ran.wall.as_millis()).unwrap_or(u64::MAX),
            lasted_ms: ran.lasted_ms,
            drained: ran.drained,
            checks: Vec::new(),
            admitted_by_node: ran.by_node.clone(),
            ready_by_tenant,
            samples: ran.samples.clone(),
            placement: ran.readings.clone(),
            args: args.clone(),
            scenario: Scenario::clone(&load.scenario),
            limits: LIMITS,
        };
        report.checks = report.check(&ran, unanswered);
        report
    }

    fn check(&self, ran: &Ran, unanswered: u64) -> Vec<Check> {
        let mut checks = Vec::new();
        let mut hold = |name, held, detail: String| checks.push(Check { name, held, detail });
        let ended = self.ready + self.failed + self.timed_out;
        hold(
            "every create ended once for its caller",
            ended == self.submitted && unanswered == 0,
            format!("{} submitted, {ended} ended", self.submitted),
        );
        hold(
            "the generator sent every create in time",
            self.throughput.not_injected == 0
                && self
                    .throughput
                    .lag_ms
                    .is_none_or(|lag| lag.p99 <= LAG_MS as f64),
            format!(
                "{} not sent, lag {:?}",
                self.throughput.not_injected, self.throughput.lag_ms
            ),
        );
        let violations = ran.tally.violations.lock().clone();
        hold(
            "no node sold more than it has, and its sums agree",
            violations.is_empty(),
            violations.join("; "),
        );
        hold(
            "what was admitted and not released is what the nodes hold",
            ran.live == ran.live_at_nodes,
            format!(
                "{} by the counts, {} at the nodes",
                ran.live, ran.live_at_nodes
            ),
        );
        let ends = self.args.virtual_time || self.args.lifetime_ms.max <= 10_000;
        hold(
            "every sandbox ended by its lifetime",
            !ends || ran.drained,
            format!("{} left", ran.live),
        );
        hold(
            "a create ran twice only where an attempt was passed over",
            self.admitted_twice <= self.passed_over,
            format!(
                "{} admitted twice, {} passed over",
                self.admitted_twice, self.passed_over
            ),
        );
        let misplaced = misplaced(ran);
        hold(
            "every create ran where its requirement is met",
            misplaced == 0,
            format!("{misplaced} did not"),
        );
        hold(
            "each broken change report was answered by one resync",
            self.messages.resyncs == self.messages.broken_deltas,
            format!(
                "{} resyncs for {}",
                self.messages.resyncs, self.messages.broken_deltas
            ),
        );
        if !loses_nodes(&self.args) {
            let present = i64::from(self.args.nodes) - self.joined_nodes as i64;
            hold(
                "no replica lost sight of a node that is well",
                self.lowest_live_nodes >= present,
                format!("{} of {present} live", self.lowest_live_nodes),
            );
        }
        // Every replica writes the one gauge: it says what one replica holds.
        if self.args.schedulers == 1 && ran.drained {
            let left: i64 = self
                .placement
                .gauges
                .iter()
                .filter(|(name, _)| name.starts_with("charges"))
                .map(|(_, held)| held)
                .sum();
            hold(
                "a replica at rest holds no charge",
                left == 0,
                format!("{left} held"),
            );
        }
        checks
    }

    /// The checks that did not hold.
    pub(crate) fn failed_checks(&self) -> Vec<String> {
        self.checks
            .iter()
            .filter(|check| !check.held)
            .map(|check| format!("{} ({})", check.name, check.detail))
            .collect()
    }

    /// The run in a few lines.
    pub(crate) fn text(&self) -> String {
        let latency = self.latency_ms.unwrap_or_default();
        let mut text = format!(
            "{} nodes, {} replicas, {} time: {} of {} ready, {} failed, {} timed out, {} not sent\n\
             live nodes at least {}, backlog at most {}, {:.0} ready/s, p50 {:.1} ms, p99 {:.1} ms\n\
             engines {:.3} cores; runtimes: schedulers {:.2}, nodes {:.2}, load {:.2} cores",
            self.args.nodes,
            self.args.schedulers,
            self.time,
            self.ready,
            self.submitted,
            self.failed,
            self.timed_out,
            self.throughput.not_injected,
            self.lowest_live_nodes,
            self.largest_result_backlog,
            self.throughput.ready_per_second,
            latency.p50,
            latency.p99,
            self.engine_cores,
            self.busy_cores.schedulers,
            self.busy_cores.nodes,
            self.busy_cores.load,
        );
        if !self.reasons.is_empty() {
            text.push_str(&format!("\nnot ready: {:?}", self.reasons));
        }
        if !self.overrides.is_empty() {
            text.push_str(&format!("\na diagnostic: {}", self.overrides.join(", ")));
        }
        for failed in self.failed_checks() {
            text.push_str(&format!("\nDID NOT HOLD: {failed}"));
        }
        text
    }
}

/// The lag of the arrivals above which the run measured its generator.
const LAG_MS: u64 = 100;

impl Shape {
    fn ended(&mut self, got: &Got) {
        match got.ending {
            Ending::Ready => {
                self.ready += 1;
                self.latencies
                    .push(got.ended_us.saturating_sub(got.submitted_us));
            }
            Ending::Failed => self.failed += 1,
            Ending::TimedOut => self.timed_out += 1,
        }
    }
}

/// Creates that ran on a node without the capability they require.
fn misplaced(ran: &Ran) -> u64 {
    let (load, tally) = (&ran.load, &ran.tally);
    let mut misplaced = 0;
    for (index, (nodes, last)) in tally.admissions.iter().enumerate() {
        let of = load.scenario.workload(load.seed, index as u64);
        let Some(requires) = &load.scenario.workloads[of].requires else {
            continue;
        };
        let at = last.load(Ordering::Relaxed) as usize;
        let class = &load.scenario.node_classes[ran.classes[at]];
        let ran_there = nodes.load(Ordering::Relaxed) > 0;
        misplaced += u64::from(ran_there && !class.capabilities.contains(requires));
    }
    misplaced
}

fn messages(ran: &Ran, ready: u64) -> Messages {
    let tally = &ran.tally;
    let of = |count: &std::sync::atomic::AtomicU64| count.load(Ordering::Relaxed);
    let sent = of(&tally.direct_creates)
        + of(&tally.tickets)
        + of(&tally.offers)
        + of(&tally.offered_creates);
    Messages {
        direct_creates: of(&tally.direct_creates),
        tickets: of(&tally.tickets),
        offers: of(&tally.offers),
        offered_creates: of(&tally.offered_creates),
        reports: of(&tally.reports),
        report_bytes: of(&tally.report_bytes),
        resyncs: of(&tally.resyncs),
        broken_deltas: ran.broken_links,
        for_each_ready: sent as f64 / ready.max(1) as f64,
    }
}

/// The seconds up to the last in which anything happened.
fn trimmed(mut seconds: Vec<Second>) -> Vec<Second> {
    while seconds.last() == Some(&Second::default()) {
        seconds.pop();
    }
    seconds
}
