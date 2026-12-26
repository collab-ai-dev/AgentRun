//! Makes a run that broke an invariant small. A run has minutes of simulated time, a dozen nodes
//! and hundreds of thousands of trace lines, and the violation needs a few of them. The reducer
//! takes parts away, one at a time, and keeps what still breaks the same invariant.
//!
//! Every draw of a run comes from one stream, so a run with a part less is another run: the same
//! violation may need another seed. Each smaller run is therefore tried under the twenty seeds of
//! its block (`seed / 20`). A block and not the seeds that follow, so that every seed of it names
//! the same twenty, and a second reduction of the result finds nothing left to take.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use crate::error::Result;
use crate::invariants::ViolationKind;
use crate::sim::Simulation;
use crate::workload::{Episodes, Faults, Scripted, SimConfig};

/// The seeds a smaller run is tried under.
pub const SEEDS: u64 = 20;

/// Where a run broke its invariant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// What broke.
    pub kind: ViolationKind,
    /// The details.
    pub detail: String,
    /// When, after the run's start.
    pub after: Duration,
    /// Every fault that had begun by then.
    pub faults: Vec<Scripted>,
}

/// A run that still breaks its invariant, and out of which no part can be taken.
#[derive(Clone, Debug, PartialEq)]
pub struct Reduced {
    /// The run.
    pub config: SimConfig,
    /// Its violation.
    pub found: Found,
    /// How many runs it took.
    pub runs: u64,
}

/// The first violation of `kind` that the run `config` meets, or of any kind where none is named.
pub fn first_violation(config: &SimConfig, kind: Option<ViolationKind>) -> Result<Option<Found>> {
    let mut sim = Simulation::new(config.clone())?;
    let mut is_running = true;
    while is_running {
        is_running = sim.step()?;
        if !is_running {
            sim.finish();
        }
        if let Some(found) = found_in(&sim, kind) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// The trace of `reduced` up to its violation, without the lines that name nothing of it: neither
/// what the violation's text names, nor the node, tenant and creates of a sandbox in that text.
/// Every fault stays. Where the text names nothing, so does every line.
pub fn trace(reduced: &Reduced) -> Result<Vec<String>> {
    let lines = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&lines);
    let mut sim = Simulation::new(reduced.config.clone())?
        .traced(move |at, line| sink.borrow_mut().push(format!("{at:>9} {line}")));
    let kind = Some(reduced.found.kind);
    while sim.step()? && found_in(&sim, kind).is_none() {}
    let names = names_in(&sim, &reduced.found.detail);
    drop(sim);
    let mut lines = lines.take();
    if !names.is_empty() {
        lines
            .retain(|line| line.contains("Fault") || names.iter().any(|name| names_it(line, name)));
    }
    Ok(lines)
}

/// Whether `line` holds `name` as a word: `Node(1)` is not in a line about `Node(12)`, and a
/// tenant is not named by the ID of each of its sandboxes.
fn names_it(line: &str, name: &str) -> bool {
    let in_word = |c: char| c.is_ascii_alphanumeric() || c == '-';
    line.match_indices(name).any(|(at, _)| {
        !line[..at].ends_with(in_word) && !line[at + name.len()..].starts_with(in_word)
    })
}

fn names_in(sim: &Simulation, detail: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut nodes = BTreeSet::new();
    for (i, node) in sim.nodes.iter().enumerate() {
        if names_it(detail, &node.node_id.to_string()) {
            nodes.insert(i);
        }
    }
    for tenant in &sim.tenants {
        if names_it(detail, &tenant.id.to_string()) {
            names.insert(tenant.id.to_string());
        }
    }
    for (sandbox, life) in &sim.lives {
        let creates = std::iter::once(&life.operation).chain(&life.taken_by);
        let of_it: Vec<String> = std::iter::once(sandbox.to_string())
            .chain(creates.map(ToString::to_string))
            .collect();
        if of_it.iter().any(|name| names_it(detail, name)) {
            names.extend(of_it);
            nodes.insert(life.node);
        }
    }
    for i in nodes {
        names.insert(sim.nodes[i].node_id.to_string());
        names.insert(format!("node: {i}"));
    }
    names
}

fn found_in(sim: &Simulation, kind: Option<ViolationKind>) -> Option<Found> {
    sim.violations
        .iter()
        .find(|violation| kind.is_none_or(|kind| kind == violation.kind))
        .map(|violation| Found {
            kind: violation.kind,
            detail: violation.detail.clone(),
            after: Duration::from_millis(violation.at.since(sim.start)),
            faults: sim.begun.clone(),
        })
}

/// Reduces `config` as far as `fails` still finds the violation of its first run; `None` where
/// that run has none. `fails` is handed the kind to look for, none at the first run.
pub fn reduce(
    config: &SimConfig,
    mut fails: impl FnMut(&SimConfig, Option<ViolationKind>) -> Result<Option<Found>>,
) -> Result<Option<Reduced>> {
    let Some(found) = fails(config, None)? else {
        return Ok(None);
    };
    let mut smallest = Reduced {
        config: config.clone(),
        found,
        runs: 1,
    };
    let kind = Some(smallest.found.kind);
    let mut is_smaller = true;
    while is_smaller {
        is_smaller = false;
        for cut in CUTS {
            while let Some(next) =
                first_that_fails(cut(&smallest), &mut smallest.runs, |run| fails(run, kind))?
            {
                (smallest.config, smallest.found) = next;
                is_smaller = true;
            }
        }
    }
    Ok(Some(smallest))
}

/// The first of `smaller` that fails under a seed of its block, its own seed before the others.
fn first_that_fails(
    smaller: Vec<SimConfig>,
    runs: &mut u64,
    mut fails: impl FnMut(&SimConfig) -> Result<Option<Found>>,
) -> Result<Option<(SimConfig, Found)>> {
    for mut run in smaller {
        let own = run.seed;
        let block = own - own % SEEDS;
        let others = (0..SEEDS)
            .filter_map(|i| block.checked_add(i))
            .filter(|seed| *seed != own);
        for seed in std::iter::once(own).chain(others) {
            run.seed = seed;
            *runs += 1;
            if let Some(found) = fails(&run)? {
                return Ok(Some((run, found)));
            }
        }
    }
    Ok(None)
}

/// The ways to take something away, those that take most first. Each answers runs that are
/// smaller than its argument, none where nothing of its sort is left. The time a run settles in
/// is never cut: a create that had no time to end would look like one that was lost.
const CUTS: [fn(&Reduced) -> Vec<SimConfig>; 8] = [
    without_later_load,
    with_faults_named,
    with_fewer_faults,
    without_rates_of_loss,
    with_fewer_tenants,
    with_fewer_machines,
    with_less_load,
    with_fewer_creates,
];

/// What `change` makes of `config`, with the faults that still have a target and a time.
fn with(config: &SimConfig, change: impl FnOnce(&mut SimConfig)) -> SimConfig {
    let mut run = config.clone();
    change(&mut run);
    let (nodes, replicas, admins, load) = (run.nodes, run.replicas, run.admins, run.load);
    run.scripted.retain(|fault| {
        let has_target = match fault.actor() {
            Some(crate::SimActor::Node(i)) => i < nodes,
            Some(crate::SimActor::Replica(i)) => i < replicas,
            Some(crate::SimActor::Admin(i)) => i < admins,
            None => true,
        };
        has_target && fault.at < load
    });
    run
}

/// The load ends where the violation came.
fn without_later_load(of: &Reduced) -> Vec<SimConfig> {
    let until = of.found.after.max(Duration::from_millis(1));
    if until >= of.config.load {
        return Vec::new();
    }
    vec![with(&of.config, |run| run.load = until)]
}

/// The episodes that a run drew become the list of them, so that each can go alone.
fn with_faults_named(of: &Reduced) -> Vec<SimConfig> {
    let mut quiet = of.config.faults;
    for episodes in episodes_of(&mut quiet) {
        *episodes = Episodes::NONE;
    }
    if quiet == of.config.faults {
        return Vec::new();
    }
    vec![with(&of.config, |run| {
        run.faults = quiet;
        run.scripted = of.found.faults.clone();
    })]
}

fn episodes_of(faults: &mut Faults) -> [&mut Episodes; 9] {
    [
        &mut faults.silent,
        &mut faults.crash,
        &mut faults.drain,
        &mut faults.leave,
        &mut faults.replica_crash,
        &mut faults.admin_crash,
        &mut faults.store_outage,
        &mut faults.derived_outage,
        &mut faults.derived_loss,
    ]
}

/// The list without a half of it, a quarter, and so on down to one; and each sort of episode that
/// could not be named goes whole.
fn with_fewer_faults(of: &Reduced) -> Vec<SimConfig> {
    let count = of.config.scripted.len();
    let mut smaller = Vec::new();
    let mut part = count.div_ceil(2);
    while part > 0 {
        for from in (0..count).step_by(part) {
            smaller.push(with(&of.config, |run| {
                run.scripted.drain(from..(from + part).min(count));
            }));
        }
        part = if part == 1 { 0 } else { part.div_ceil(2) };
    }
    let mut faults = of.config.faults;
    for i in 0..episodes_of(&mut faults).len() {
        let mut fewer = of.config.faults;
        *episodes_of(&mut fewer)[i] = Episodes::NONE;
        if fewer != of.config.faults {
            smaller.push(with(&of.config, |run| run.faults = fewer));
        }
    }
    smaller
}

/// No message lost, no call refused, no start failing: one of them at a time.
fn without_rates_of_loss(of: &Reduced) -> Vec<SimConfig> {
    let rates: [fn(&mut Faults) -> &mut u32; 9] = [
        |f| &mut f.lost_request_ppm,
        |f| &mut f.lost_reply_ppm,
        |f| &mut f.store_error_ppm,
        |f| &mut f.store_lost_reply_ppm,
        |f| &mut f.host_fault_ppm,
        |f| &mut f.guest_fault_ppm,
        |f| &mut f.busy_ppm,
        |f| &mut f.caller_leaves_ppm,
        |f| &mut f.source_refused_ppm,
    ];
    let mut faults = of.config.faults;
    rates
        .into_iter()
        .filter(|rate| *rate(&mut faults) > 0)
        .map(|rate| with(&of.config, |run| *rate(&mut run.faults) = 0))
        .collect()
}

/// One tenant less. A batch names its tenant by its place, so the batches of the one that goes
/// go with it, and those behind it move up.
fn with_fewer_tenants(of: &Reduced) -> Vec<SimConfig> {
    (0..of.config.tenants.len())
        .rev()
        .map(|gone| {
            with(&of.config, |run| {
                run.tenants.remove(gone);
                run.batches.retain(|batch| batch.tenant != gone);
                for batch in &mut run.batches {
                    batch.tenant -= usize::from(batch.tenant > gone);
                }
            })
        })
        .filter(|run| run.tenants.iter().any(|tenant| tenant.arrivals > 0))
        .collect()
}

/// A fault whose machine went strikes one of those that are left: the violation needs that a node
/// crashes, not that the seventh does.
fn move_targets(run: &mut SimConfig) {
    let (nodes, replicas, admins) = (run.nodes, run.replicas, run.admins);
    for fault in &mut run.scripted {
        let left = match fault.actor() {
            Some(crate::SimActor::Node(_)) => nodes,
            Some(crate::SimActor::Replica(_)) => replicas,
            Some(crate::SimActor::Admin(_)) => admins,
            None => continue,
        };
        fault.target %= left.max(1);
    }
}

/// Half the nodes, replicas and admin workers, and one less of each.
fn with_fewer_machines(of: &Reduced) -> Vec<SimConfig> {
    let counts: [fn(&mut SimConfig) -> &mut usize; 3] = [
        |run| &mut run.nodes,
        |run| &mut run.replicas,
        |run| &mut run.admins,
    ];
    let mut smaller = Vec::new();
    for count in counts {
        let now = *count(&mut of.config.clone());
        for fewer in fewer_than(now as u64, 1) {
            smaller.push(with(&of.config, |run| {
                *count(run) = fewer as usize;
                move_targets(run);
            }));
        }
    }
    smaller
}

/// Half the time in which creates arrive, and half the creates a second.
fn with_less_load(of: &Reduced) -> Vec<SimConfig> {
    let load = crate::sim::millis(of.config.load);
    let mut smaller = Vec::new();
    if load > 1 {
        smaller.push(with(&of.config, |run| {
            run.load = Duration::from_millis(load / 2);
        }));
    }
    if of.config.batches.is_empty() {
        for rate in fewer_than(of.config.rate_per_sec, 1) {
            smaller.push(with(&of.config, |run| run.rate_per_sec = rate));
        }
    }
    smaller
}

/// Half the creates of a batch, one less, and none of it.
fn with_fewer_creates(of: &Reduced) -> Vec<SimConfig> {
    let mut smaller = Vec::new();
    for (i, batch) in of.config.batches.iter().enumerate() {
        if of.config.batches.len() > 1 {
            smaller.push(with(&of.config, |run| {
                run.batches.remove(i);
            }));
        }
        for creates in fewer_than(u64::from(batch.creates), 1) {
            smaller.push(with(&of.config, |run| {
                run.batches[i].creates = creates as u32;
            }));
        }
    }
    smaller
}

/// Half of `count` and one less than it, neither under `least`.
fn fewer_than(count: u64, least: u64) -> Vec<u64> {
    let mut fewer = vec![count / 2, count.saturating_sub(1)];
    fewer.dedup();
    fewer.retain(|n| *n >= least && *n < count);
    fewer
}

#[cfg(test)]
#[path = "reduce.test.rs"]
mod tests;
