//! The report: every sample, and the figures by name.

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::stats::{Summary, median};
use serde::Serialize;

use crate::host::{Kvm, Memory, ShadowCounters};

/// One run of a workload.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Run {
    pub(crate) workload: &'static str,
    pub(crate) round: u32,
    pub(crate) us: u64,
    /// What KVM did with the guest's shadow pages meanwhile.
    pub(crate) shadow: Option<ShadowCounters>,
}

/// One restore, of those that began together.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Restore {
    /// The runs of the memory layer it was restored over; 0 for the memory file alone.
    pub(crate) layered_runs: u64,
    pub(crate) together: usize,
    pub(crate) round: u32,
    /// The load, which lets the guest run.
    pub(crate) load_us: u64,
    /// From the start of the load to the agent's answer, which took the restore's seed.
    pub(crate) to_agent_us: u64,
    /// The VMM's faults meanwhile: the memory that the restore touched.
    pub(crate) minor_faults: u64,
    pub(crate) major_faults: u64,
    pub(crate) mappings: usize,
    pub(crate) shadow: Option<ShadowCounters>,
    /// From the end of every VMM that began together to the last one's exit.
    pub(crate) end_us: u64,
}

/// What a guest costs on this host's KVM.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Report {
    pub(crate) kvm: Kvm,
    pub(crate) vcpus: u32,
    pub(crate) memory_mib: u64,
    pub(crate) boot_args: String,
    pub(crate) vmm_flags: Vec<&'static str>,
    /// The guest's own word on its kernel: its command line and each vulnerability of its CPU.
    pub(crate) guest_kernel: Vec<String>,
    /// From the start of a VMM to its guest's agent, for each boot.
    pub(crate) boot_us: Vec<u64>,
    pub(crate) idle: Memory,
    pub(crate) after_work: Memory,
    pub(crate) runs: Vec<Run>,
    pub(crate) restores: Vec<Restore>,
}

impl Report {
    /// The kinds of restores there are: the runs of the layer and how many began together.
    fn kinds(&self) -> Vec<(u64, usize)> {
        let mut kinds: Vec<(u64, usize)> = Vec::new();
        for restore in &self.restores {
            let kind = (restore.layered_runs, restore.together);
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        kinds
    }
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        let boots = self.boot_us.iter().map(|us| *us as f64);
        metrics.lower("boot_to_agent_p50", median(boots), "us");
        let mut names: Vec<&str> = Vec::new();
        for run in &self.runs {
            if !names.contains(&run.workload) {
                names.push(run.workload);
            }
        }
        for name in names {
            let of = || self.runs.iter().filter(|run| run.workload == name);
            // The first run finds the guest's memory untouched: several times slower than the
            // others under shadow paging, and a figure of its own.
            let first = of().find(|run| run.round == 0).map(|run| run.us as f64);
            metrics.lower(format!("{name}_first"), first, "us");
            let later = of().filter(|run| run.round > 0).map(|run| run.us as f64);
            metrics.lower(format!("{name}_p50"), median(later), "us");
        }
        for (when, memory) in [("idle", &self.idle), ("after_work", &self.after_work)] {
            metrics.lower(
                format!("{when}_vmm_private_dirty"),
                Some(memory.vmm_private_dirty_kib as f64),
                "KiB",
            );
            let tables = memory.group.map(|group| group.sec_pagetables as f64);
            metrics.lower(format!("{when}_shadow_page_tables"), tables, "B");
            let kernel = memory.group.map(|group| group.kernel as f64);
            metrics.lower(format!("{when}_kernel_memory"), kernel, "B");
        }
        for (runs, together) in self.kinds() {
            let of = |figure: fn(&Restore) -> u64| {
                let samples: Vec<f64> = self
                    .restores
                    .iter()
                    .filter(|one| (one.layered_runs, one.together) == (runs, together))
                    .map(|one| figure(one) as f64)
                    .collect();
                Summary::of(&samples)
            };
            let name = format!("restore_{runs}_runs_{together}_together");
            for (part, figure) in [
                ("load", of(|one| one.load_us)),
                ("to_agent", of(|one| one.to_agent_us)),
                ("end", of(|one| one.end_us)),
            ] {
                metrics.lower(format!("{name}_{part}_p50"), figure.map(|f| f.p50), "us");
                metrics.lower(format!("{name}_{part}_p99"), figure.map(|f| f.p99), "us");
            }
        }
    }
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
