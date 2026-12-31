//! Who still works in a guest at rest. A helper of an image that asks its server ten times a second
//! costs a full host more than all its VMMs do, and the host sees only a vCPU that wakes up.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_sdk::SandboxId;
use serde::Serialize;
use tokio::task::JoinSet;

use crate::density::guest::CALL;
use crate::density::place::{Load, agent};
use crate::density::report::Spread;
use crate::density::sample::stat_ticks;

/// The time between the two looks at a guest.
const BETWEEN: Duration = Duration::from_secs(30);
/// The programs a report names.
const NAMED: usize = 10;
/// Clock ticks a second, which Linux fixes for every program.
const TICKS_A_SECOND: f64 = 100.0;

/// Prints the guest's uptime, each process, and how often each of its threads went to sleep: twice.
const SCRIPT: &str = r#"look() {
  cut -d' ' -f1 /proc/uptime
  cat /proc/[0-9]*/stat 2>/dev/null
  grep -H '^voluntary_ctxt_switches' /proc/[0-9]*/task/[0-9]*/status 2>/dev/null
}
look; echo ==; sleep 30; look"#;

/// What some guests do at rest.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Restless {
    pub asked: usize,
    /// What the processes of a guest use together, in thousandths of a CPU.
    pub millicores: Option<Spread>,
    pub wakes_a_second: Option<Spread>,
    /// The programs that use most, by name.
    pub programs: Vec<Program>,
    pub failures: Vec<String>,
}

/// A program over the guests that were asked: the mean of a guest.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Program {
    pub name: String,
    pub millicores: f64,
    pub wakes_a_second: f64,
}

/// A process at one look.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Process {
    name: String,
    ticks: u64,
    sleeps: u64,
}

/// One look at a guest: when, in seconds since it booted, and its processes.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    at: f64,
    processes: BTreeMap<u32, Process>,
}

impl Look {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.trim().lines();
        let mut look = Look {
            at: lines.next()?.trim().parse().ok()?,
            ..Look::default()
        };
        for line in lines {
            if let Some(rest) = line.strip_prefix("/proc/") {
                let pid = rest.split('/').next().and_then(|pid| pid.parse().ok());
                let sleeps = rest.rsplit(':').next().and_then(|n| n.trim().parse().ok());
                if let (Some(pid), Some(sleeps)) = (pid, sleeps) {
                    let sleeps: u64 = sleeps;
                    look.processes.entry(pid).or_default().sleeps += sleeps;
                }
            } else if let Some((pid, after)) = line.split_once(" (")
                && let (Ok(pid), Some(ticks)) = (pid.parse(), stat_ticks(line))
            {
                let process = look.processes.entry(pid).or_default();
                process.name = after
                    .rsplit_once(')')
                    .map_or(after, |(name, _)| name)
                    .to_owned();
                process.ticks = ticks;
            }
        }
        Some(look)
    }
}

/// What the programs of a guest used between the two looks of `output`, by name: thousandths of a
/// CPU and wakes a second. A process of one look alone is left out: the look itself runs some.
fn between(output: &str) -> Option<BTreeMap<String, (f64, f64)>> {
    let (first, second) = output.split_once("\n==\n")?;
    let (first, second) = (Look::parse(first)?, Look::parse(second)?);
    let took = second.at - first.at;
    if took <= 0.0 {
        return None;
    }
    let mut programs: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for (pid, after) in second.processes {
        let Some(before) = (first.processes.get(&pid)).filter(|before| before.name == after.name)
        else {
            continue;
        };
        let ticks = after.ticks.saturating_sub(before.ticks) as f64;
        let sleeps = after.sleeps.saturating_sub(before.sleeps) as f64;
        let program = programs.entry(after.name).or_default();
        program.0 += ticks / TICKS_A_SECOND / took * 1e3;
        program.1 += sleeps / took;
    }
    Some(programs)
}

/// Looks twice at the guests of `ids` through their agents, all at once.
pub async fn read(load: &Arc<Load>, ids: &[SandboxId]) -> Restless {
    let mut asked = JoinSet::new();
    for id in ids {
        let (load, id) = (Arc::clone(load), *id);
        asked.spawn(async move { agent(&load, &id, SCRIPT, BETWEEN + CALL).await });
    }
    let mut guests = Vec::new();
    let mut failures = Vec::new();
    for answer in asked.join_all().await {
        match answer.map(|output| between(&output)) {
            Ok(Some(programs)) => guests.push(programs),
            Ok(None) => failures.push("the answer holds no two looks".to_owned()),
            Err(why) => failures.push(why),
        }
    }
    Restless {
        asked: ids.len(),
        failures,
        ..Restless::of(&guests)
    }
}

impl Restless {
    fn of(guests: &[BTreeMap<String, (f64, f64)>]) -> Self {
        let sum = |of: fn(&(f64, f64)) -> f64| {
            let each = guests
                .iter()
                .map(|programs| programs.values().map(of).sum::<f64>().round() as u64);
            Spread::of(each.collect())
        };
        let mut all: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
        for (name, used) in guests.iter().flatten() {
            let program = all.entry(name).or_default();
            program.0 += used.0;
            program.1 += used.1;
        }
        let mean = |total: f64| (total / guests.len().max(1) as f64 * 100.0).round() / 100.0;
        let mut programs: Vec<Program> = all
            .into_iter()
            .map(|(name, used)| Program {
                name: name.to_owned(),
                millicores: mean(used.0),
                wakes_a_second: mean(used.1),
            })
            .collect();
        programs.sort_by(|a, b| {
            (b.millicores.total_cmp(&a.millicores))
                .then(b.wakes_a_second.total_cmp(&a.wakes_a_second))
        });
        programs.truncate(NAMED);
        Restless {
            millicores: sum(|used| used.0),
            wakes_a_second: sum(|used| used.1),
            programs,
            ..Restless::default()
        }
    }
}

#[cfg(test)]
#[path = "restless.test.rs"]
mod tests;
