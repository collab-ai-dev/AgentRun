//! What each running sandbox holds of the node's disks: the blocks of the files that its run
//! alone names, so what its guest wrote. A template's image and a sealed delta that a checkpoint
//! holds too have other names and count nothing: neither goes with the run.
//!
//! A pass looks at a bounded number of runs, in turn. It counts for an operator and charges and
//! refuses nothing.

use std::collections::BTreeMap;
use std::ops::Bound;

use agentrun_identity::{ExecutionGeneration, SandboxId};
use agentrun_vmm_driver::Driver;

use crate::engine::Engine;
use crate::entry::relief::checkpoint_bytes;
use crate::metrics::METRICS;
use crate::subsystems::run_dir_name;

/// The runs one pass looks at.
pub(crate) const RUNS_PER_PASS: usize = 64;
/// The runs that a pass names on a disk that runs full.
const NAMED: usize = 5;

/// The host bytes of the running sandboxes, as each was last looked at.
#[derive(Debug, Default)]
pub(crate) struct HostBytes {
    samples: BTreeMap<SandboxId, u64>,
    /// The last run looked at.
    at: Option<SandboxId>,
}

impl HostBytes {
    /// The runs that this pass looks at: at most [`RUNS_PER_PASS`] of `running`, from behind the
    /// last one of the pass before, around. What was known of a run that ended goes.
    fn turn(
        &mut self,
        running: &BTreeMap<SandboxId, ExecutionGeneration>,
    ) -> Vec<(SandboxId, ExecutionGeneration)> {
        self.samples
            .retain(|sandbox, _| running.contains_key(sandbox));
        let from = self.at.map_or(Bound::Unbounded, Bound::Excluded);
        let behind = running.range((from, Bound::Unbounded));
        let turn: Vec<_> = (behind.chain(running))
            .take(RUNS_PER_PASS.min(running.len()))
            .map(|(sandbox, generation)| (*sandbox, *generation))
            .collect();
        self.at = turn.last().map(|(sandbox, _)| *sandbox);
        turn
    }

    /// The runs that hold the most, the most first, and what all of them hold.
    pub fn largest(&self) -> (Vec<(SandboxId, u64)>, u64) {
        let mut largest: Vec<_> = self
            .samples
            .iter()
            .map(|(id, bytes)| (*id, *bytes))
            .collect();
        largest.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
        largest.truncate(NAMED);
        (largest, self.samples.values().sum())
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Looks at the next running sandboxes' files, and says which of all hold the most where a
    /// data directory is above its high mark.
    pub(crate) fn sample_host_bytes(&self) {
        let core = &self.core;
        let running: BTreeMap<_, _> = (core.live.sandboxes().into_iter())
            .map(|(sandbox, _, generation)| (sandbox, generation))
            .collect();
        let turn = core.host_bytes.lock().turn(&running);
        // The walks hold no lock.
        let looked: Vec<(SandboxId, u64)> = turn
            .into_iter()
            .filter_map(|(sandbox, generation)| {
                let name = run_dir_name(sandbox, generation);
                let root = core.shards.of_vm(&name)?;
                // The run's name may be a link to the directory of the process that it was given.
                let dir = std::fs::canonicalize(root.vms().join(name)).ok()?;
                Some((sandbox, checkpoint_bytes(&dir, None).values().sum()))
            })
            .collect();
        let (largest, all) = {
            let mut host_bytes = core.host_bytes.lock();
            host_bytes.samples.extend(looked);
            host_bytes.largest()
        };
        let as_gauge = |bytes: u64| i64::try_from(bytes).unwrap_or(i64::MAX);
        METRICS.sandbox_host_bytes.set(as_gauge(all));
        let most = largest.first().map_or(0, |(_, bytes)| *bytes);
        METRICS.sandbox_host_bytes_largest.set(as_gauge(most));
        let high = core.settings.disk_pressure_ppm.0;
        let full = (core.settings.shard_dirs().into_iter()).any(|dir| {
            core.disk
                .measure(&dir)
                .is_some_and(|reading| reading.used_ppm() > high)
        });
        if full && !largest.is_empty() {
            tracing::warn!(
                ?largest,
                all,
                "a data directory is above its high mark: the running sandboxes that hold the most bytes of their own"
            );
        }
    }
}

#[cfg(test)]
#[path = "host_bytes.test.rs"]
mod tests;
