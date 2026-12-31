//! The process pool's families: what each partition holds, aims at and builds, and how each take
//! ended. The pool keeps the gauges current itself, so a scrape needs no call into a driver; the
//! node registers [`METRICS`] with its registry.

use std::time::Duration;

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};
use agentrun_vmm_ir::{JailNetwork, JailShape};

/// A partition's shape, as a label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "jail")]
pub enum JailLabel {
    /// No NIC.
    Isolated,
    /// No NIC, with a `vcpus` child leaf.
    IsolatedResizable,
    /// A jail's TAP queues.
    Jailed,
    /// A jail's TAP queues, with a `vcpus` child leaf.
    JailedResizable,
}

impl JailLabel {
    /// The label of a shape.
    pub const fn of(shape: JailShape) -> Self {
        match (shape.network, shape.resizable) {
            (JailNetwork::Isolated, false) => JailLabel::Isolated,
            (JailNetwork::Isolated, true) => JailLabel::IsolatedResizable,
            (JailNetwork::Jailed, false) => JailLabel::Jailed,
            (JailNetwork::Jailed, true) => JailLabel::JailedResizable,
        }
    }
}

/// How a take ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ClaimOutcome {
    /// A stocked process served it.
    Hit,
    /// None did: the start spawned its own.
    Miss,
}

/// The labels of a take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct ClaimLabels {
    /// The shape the start asked for.
    pub jail: JailLabel,
    /// How the take ended.
    pub outcome: ClaimOutcome,
}

/// How a build of a stocked process ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum BuildEnd {
    /// The process joined the stock.
    Built,
    /// No network slot was ready for it: it is tried again.
    Deferred,
    /// It failed.
    Failed,
}

/// The labels of a build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct BuildLabels {
    /// The shape built.
    pub jail: JailLabel,
    /// How the build ended.
    pub outcome: BuildEnd,
}

/// A step of a VMM's spawn, for the stock or by a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "step")]
pub enum SpawnStep {
    /// Its cgroup leaf was made, or a ready one was fitted to the VM.
    Leaf,
    /// The process was cloned and ran the VMM's program.
    Clone,
    /// Its API socket came to listen.
    Socket,
}

/// The edges of a spawn's steps: 100 µs to 2 s.
const SPAWN_STEP_EDGES: [f64; 11] = [
    0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.025, 0.1, 0.5, 2.0,
];

/// What came of a read-ahead of a flat memory image.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum ReadAheadResult {
    /// A reading started.
    Started,
    /// Left to a reading of the same image that started within the last 2 s.
    SameImage,
    /// Skipped: a burst runs, or as many readings as the driver allows.
    Burst,
}

/// The pool's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct PoolMetrics {
    /// The stocked processes each partition holds ready.
    process_pool_available: Gauge<JailLabel, { JailLabel::CARDINALITY }>,
    /// Each partition's target.
    process_pool_target: Gauge<JailLabel, { JailLabel::CARDINALITY }>,
    /// The processes each partition is building.
    process_pool_refilling: Gauge<JailLabel, { JailLabel::CARDINALITY }>,
    /// The pool's takes, by shape and outcome.
    process_pool_claims_total: Counter<ClaimLabels, { ClaimLabels::CARDINALITY }>,
    /// Stocked processes that ended before any start took them.
    process_pool_died_total: Counter<JailLabel, { JailLabel::CARDINALITY }>,
    /// The builds of stocked processes, by shape and by how each ended.
    process_pool_builds_total: Counter<BuildLabels, { BuildLabels::CARDINALITY }>,
    /// The builds at once that the pool allows itself: below its workers while builds are slow.
    process_pool_parallel_builds: Gauge,
    /// How long the steps of each VMM's spawn took.
    #[metric(buckets = SPAWN_STEP_EDGES)]
    vmm_spawn_step_seconds: Histogram<11, SpawnStep, { SpawnStep::CARDINALITY }>,
    /// Builds that panicked: each counted as a failed one, and its worker went on.
    process_pool_build_panics_total: Counter<JailLabel, { JailLabel::CARDINALITY }>,
    /// CPU shares that could not be written: their VMMs keep the weight of a start.
    vmm_cpu_shares_unwritten_total: Counter,
    /// The empty leaves held ready for starts that spawn their own VMM.
    vmm_cgroup_leaves_ready: Gauge,
    /// The leaves of ended VMMs that wait for their removal.
    vmm_cgroup_leaves_retired: Gauge,
    /// Starts that found no ready leaf and made their own.
    vmm_cgroup_leaves_made_inline_total: Counter,
    /// Leaves whose removal gave up: they stay until the node starts again.
    vmm_cgroup_leaves_unremoved_total: Counter,
    /// The Landlock ABI that VMMs are held at; 0 before the first is planned.
    vmm_landlock_abi: Gauge,
    /// A restore's reads ahead of its memory image, by what came of each.
    restore_reads_ahead_total: Counter<ReadAheadResult, { ReadAheadResult::CARDINALITY }>,
}

impl PoolMetrics {
    /// Sets a partition's gauges.
    pub fn partition(&self, shape: JailShape, ready: usize, target: usize, refilling: usize) {
        let label = JailLabel::of(shape);
        self.process_pool_available.with(label).set(saturate(ready));
        self.process_pool_target.with(label).set(saturate(target));
        self.process_pool_refilling
            .with(label)
            .set(saturate(refilling));
    }

    /// Counts a take of `shape`.
    pub fn claim(&self, shape: JailShape, hit: bool) {
        let outcome = if hit {
            ClaimOutcome::Hit
        } else {
            ClaimOutcome::Miss
        };
        self.process_pool_claims_total
            .with(ClaimLabels {
                jail: JailLabel::of(shape),
                outcome,
            })
            .inc();
    }

    /// Counts a build of `shape` that ended as `outcome` says.
    pub fn build_ended(&self, shape: JailShape, outcome: BuildEnd) {
        self.process_pool_builds_total
            .with(BuildLabels {
                jail: JailLabel::of(shape),
                outcome,
            })
            .inc();
    }

    /// Sets the builds at once that the pool allows itself.
    pub fn parallel_builds(&self, builds: usize) {
        self.process_pool_parallel_builds.set(saturate(builds));
    }

    /// Records how long `step` of a VMM's spawn took.
    pub fn spawn_step(&self, step: SpawnStep, took: Duration) {
        self.vmm_spawn_step_seconds
            .with(step)
            .observe_duration(took);
    }

    /// Counts `units` stocked processes of `shape` that ended while they waited.
    pub fn died(&self, shape: JailShape, units: usize) {
        self.process_pool_died_total
            .with(JailLabel::of(shape))
            .add(u64::try_from(units).unwrap_or(u64::MAX));
    }

    /// Sets the leaves held ready and those waiting for their removal.
    pub fn leaves(&self, ready: usize, retired: usize) {
        self.vmm_cgroup_leaves_ready.set(saturate(ready));
        self.vmm_cgroup_leaves_retired.set(saturate(retired));
    }

    /// Counts a start that found no ready leaf.
    pub fn leaf_made_inline(&self) {
        self.vmm_cgroup_leaves_made_inline_total.inc();
    }

    /// Counts a leaf whose removal gave up.
    pub fn leaf_unremoved(&self) {
        self.vmm_cgroup_leaves_unremoved_total.inc();
    }

    /// Records the Landlock ABI that VMMs are held at.
    pub fn landlock_abi(&self, abi: u32) {
        self.vmm_landlock_abi.set(i64::from(abi));
    }

    /// Counts what came of a read-ahead.
    pub fn read_ahead(&self, result: ReadAheadResult) {
        self.restore_reads_ahead_total.with(result).inc();
    }

    /// Counts a CPU share that could not be written.
    pub fn share_unwritten(&self) {
        self.vmm_cpu_shares_unwritten_total.inc();
    }

    /// Counts a build of `shape` that panicked.
    pub fn build_panicked(&self, shape: JailShape) {
        self.process_pool_build_panics_total
            .with(JailLabel::of(shape))
            .inc();
    }

    /// The takes of `shape` that ended in `outcome` so far.
    pub fn claims(&self, shape: JailShape, outcome: ClaimOutcome) -> u64 {
        self.process_pool_claims_total.get(ClaimLabels {
            jail: JailLabel::of(shape),
            outcome,
        })
    }

    /// The stocked processes of `shape` held ready, as last published.
    pub fn available(&self, shape: JailShape) -> i64 {
        self.process_pool_available.get(JailLabel::of(shape))
    }
}

impl std::fmt::Debug for PoolMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PoolMetrics").finish_non_exhaustive()
    }
}

fn saturate(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// The process's pool families: one backend runs per process.
pub static METRICS: PoolMetrics = PoolMetrics::new();

#[cfg(test)]
#[path = "pool_metrics.test.rs"]
mod tests;
