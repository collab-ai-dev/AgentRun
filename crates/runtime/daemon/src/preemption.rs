//! How the host's kernel preempts a running task, read once at the start.
//!
//! A best-effort guest runs in the idle CPU class: any other task that wakes takes its CPU. Under
//! lazy preemption the kernel lets the guest run on until the next tick first, so each wakeup of
//! the node's own processes, and of the guests beside it, can wait that long. Nothing else shows
//! it: no error, only slower starts. The node says so and serves, since the cost is latency alone.

use std::path::Path;

use agentrun_metrics::{Collection, Gauge, LabelSet};

/// Where the kernel tells its preemption modes, the one in force in parentheses.
const MODES: &str = "/sys/kernel/debug/sched/preempt";

/// The kernel's preemption mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "mode")]
pub enum Preemption {
    /// A waking task takes the CPU at once.
    Full,
    /// At the kernel's own preemption points, and at once from a guest.
    Voluntary,
    /// As voluntary, with fewer points.
    None,
    /// At the next tick.
    Lazy,
    /// The kernel tells none: the file is absent, closed or names a mode this build does not know.
    Unknown,
}

impl Preemption {
    /// The mode that `modes`, the kernel's own text, says is in force.
    fn of(modes: &str) -> Self {
        let mut words = modes.split_whitespace();
        let in_force = words.find_map(|word| word.strip_prefix('(')?.strip_suffix(')'));
        match in_force {
            Some("full") => Preemption::Full,
            Some("voluntary") => Preemption::Voluntary,
            Some("none") => Preemption::None,
            Some("lazy") => Preemption::Lazy,
            _ => Preemption::Unknown,
        }
    }

    /// What the operator is told of it: nothing where a waking task stops a best-effort guest.
    const fn advice(self) -> Option<&'static str> {
        match self {
            Preemption::Lazy => Some(
                "the host's kernel preempts lazily: a task that wakes beside a best-effort \
                 guest waits for the next tick; boot the host with preempt=full",
            ),
            _ => None,
        }
    }
}

/// The families of the host's kernel.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct HostKernelMetrics {
    /// 1 at the preemption mode of the host's kernel, as read at the start.
    host_preemption: Gauge<Preemption, { Preemption::CARDINALITY }>,
}

impl std::fmt::Debug for HostKernelMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostKernelMetrics").finish_non_exhaustive()
    }
}

/// The process's families of the host's kernel.
pub static METRICS: HostKernelMetrics = HostKernelMetrics::new();

/// Reads the mode, exports it and tells the operator of one that costs latency.
pub fn look() -> Preemption {
    look_at(Path::new(MODES))
}

fn look_at(modes: &Path) -> Preemption {
    let mode = match std::fs::read_to_string(modes) {
        Ok(modes) => Preemption::of(&modes),
        Err(error) => {
            tracing::debug!(%error, path = %modes.display(), "the kernel tells no preemption mode");
            Preemption::Unknown
        }
    };
    METRICS.host_preemption.with(mode).set(1);
    match mode.advice() {
        Some(advice) => tracing::warn!("{advice}"),
        None => tracing::info!(?mode, "the preemption mode of the host's kernel"),
    }
    mode
}

#[cfg(test)]
#[path = "preemption.test.rs"]
mod tests;
