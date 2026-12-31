//! The `lifecycle`, `classes`, `warm`, `hydration`, `publication`, `snapshot`, `reclaim` and
//! `local_cow` sections.

use std::path::PathBuf;

use agentrun_domain::{NEW_FLOWS_PER_SEC_MAX, SandboxClass};
use serde::{Deserialize, Deserializer};

use crate::values::{Check, TextDuration, number};

/// The longest of the create and publication bounds, in seconds.
pub const DAY_SECS: u64 = 86_400;

/// The `[lifecycle]` section: timers and retention.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LifecycleSettings {
    /// How long an ended row, a finished node operation and its key are kept, in seconds.
    pub terminal_retention_secs: u64,
    /// The longest budget a create may ask for, in seconds.
    pub max_create_budget_secs: u64,
    /// Bounds a create's `not_after` and how long a cancel record is kept, in seconds.
    pub create_operation_lifetime_secs: u64,
    /// One archive attempt's commit deadline, in seconds.
    pub publication_deadline_secs: u64,
    /// How long a kept copy outlives an origin's hold of it, in seconds.
    pub kept_copy_max_age_secs: u64,
    /// The agent probe's period, in seconds.
    pub agent_probe_period_secs: u64,
    /// The lifecycle sweep's period, in seconds.
    pub sweep_interval_secs: u64,
    /// Files younger than this are kept by the sweep of unclaimed files, in seconds.
    pub orphan_age_guard_secs: u64,
    /// The TTL of a standalone request that names none.
    pub expire_ttl: TextDuration,
    /// A standalone node's idle auto-pause.
    pub idle_pause_ttl: TextDuration,
}

impl Default for LifecycleSettings {
    fn default() -> Self {
        LifecycleSettings {
            terminal_retention_secs: DAY_SECS,
            max_create_budget_secs: 3_600,
            create_operation_lifetime_secs: 3_600,
            publication_deadline_secs: 1_800,
            kept_copy_max_age_secs: 300,
            agent_probe_period_secs: 60,
            sweep_interval_secs: 10,
            orphan_age_guard_secs: 600,
            expire_ttl: TextDuration::from_secs(DAY_SECS),
            idle_pause_ttl: TextDuration::from_secs(30 * 60),
        }
    }
}

impl LifecycleSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        check.range(
            "lifecycle.sweep_interval_secs",
            self.sweep_interval_secs,
            1,
            3_600,
        );
        check.at_least(
            "lifecycle.terminal_retention_secs",
            self.terminal_retention_secs,
            // A caller asks again under the same key for as long: a row gone by then would let the
            // operation run twice.
            self.sweep_interval_secs
                .max(self.create_operation_lifetime_secs)
                .max(self.publication_deadline_secs),
        );
        check.at_least(
            "lifecycle.orphan_age_guard_secs",
            self.orphan_age_guard_secs,
            self.sweep_interval_secs,
        );
        check.range(
            "lifecycle.agent_probe_period_secs",
            self.agent_probe_period_secs,
            1,
            DAY_SECS,
        );
        check.at_least(
            "lifecycle.kept_copy_max_age_secs",
            self.kept_copy_max_age_secs,
            1,
        );
        for (key, value) in [
            (
                "lifecycle.max_create_budget_secs",
                self.max_create_budget_secs,
            ),
            (
                "lifecycle.create_operation_lifetime_secs",
                self.create_operation_lifetime_secs,
            ),
            (
                "lifecycle.publication_deadline_secs",
                self.publication_deadline_secs,
            ),
        ] {
            check.range(key, value, 1, DAY_SECS);
        }
        check.at_least("lifecycle.expire_ttl", self.expire_ttl.secs(), 1);
        check.at_least("lifecycle.idle_pause_ttl", self.idle_pause_ttl.secs(), 1);
    }
}

/// A latency-sensitive guest's reclaim age, in milliseconds.
pub const LATENCY_SENSITIVE_RECLAIM_MIN_AGE_MS: u64 = 30_000;

/// A best-effort guest's reclaim age, in milliseconds.
pub const BEST_EFFORT_RECLAIM_MIN_AGE_MS: u64 = 5_000;

/// The longest reclaim age, in milliseconds: a day.
pub const RECLAIM_MIN_AGE_MAX_MS: u64 = DAY_SECS * 1_000;

/// The `[classes]` section: each class's reclaim age and standalone limits. A class's section
/// that names no age keeps its class's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClassesSettings {
    /// Latency-sensitive sandboxes.
    #[serde(deserialize_with = "latency_sensitive")]
    pub latency_sensitive: ClassSettings,
    /// Best-effort sandboxes.
    #[serde(deserialize_with = "best_effort")]
    pub best_effort: ClassSettings,
}

impl Default for ClassesSettings {
    fn default() -> Self {
        ClassesSettings {
            latency_sensitive: ClassSettings::with_age(LATENCY_SENSITIVE_RECLAIM_MIN_AGE_MS),
            best_effort: ClassSettings::with_age(BEST_EFFORT_RECLAIM_MIN_AGE_MS),
        }
    }
}

/// One class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClassSettings {
    /// The guest evicts file pages untouched for this long, in milliseconds.
    pub reclaim_min_age_ms: u64,
    /// Per-vCPU ceilings of a standalone node.
    pub limits: ClassLimits,
}

impl Default for ClassSettings {
    fn default() -> Self {
        ClassSettings::with_age(LATENCY_SENSITIVE_RECLAIM_MIN_AGE_MS)
    }
}

impl ClassSettings {
    /// A class of `reclaim_min_age_ms` and no limits.
    pub const fn with_age(reclaim_min_age_ms: u64) -> Self {
        ClassSettings {
            reclaim_min_age_ms,
            limits: ClassLimits::DEFAULT,
        }
    }
}

/// A class's section as the file writes it: an age it leaves out is its class's own.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ClassSection {
    reclaim_min_age_ms: Option<u64>,
    limits: ClassLimits,
}

fn class_with_age<'de, D: Deserializer<'de>>(
    deserializer: D,
    age_ms: u64,
) -> Result<ClassSettings, D::Error> {
    let section = ClassSection::deserialize(deserializer)?;
    Ok(ClassSettings {
        reclaim_min_age_ms: section.reclaim_min_age_ms.unwrap_or(age_ms),
        limits: section.limits,
    })
}

fn latency_sensitive<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<ClassSettings, D::Error> {
    class_with_age(deserializer, LATENCY_SENSITIVE_RECLAIM_MIN_AGE_MS)
}

fn best_effort<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ClassSettings, D::Error> {
    class_with_age(deserializer, BEST_EFFORT_RECLAIM_MIN_AGE_MS)
}

/// A class's ceilings. Those of a rate are for each vCPU: n vCPUs get n times each, and unset is
/// unlimited. Those of flows are for a whole sandbox: a flow costs an entry of a table that all
/// guests of the host share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClassLimits {
    /// Disk bandwidth.
    pub disk_mib_per_sec: Option<u64>,
    /// Disk operations.
    pub disk_iops: Option<u64>,
    /// Egress bandwidth.
    pub egress_mbit_per_sec: Option<u64>,
    /// Egress packets.
    pub egress_packets_per_sec: Option<u64>,
    /// The buckets' burst, in seconds.
    pub burst_secs: u32,
    /// The most new flows a second that a create may ask for; unset is 512.
    pub new_flows_per_sec: Option<u32>,
    /// The most flows open at once that a create may ask for; unset is 4,096, or as many as one
    /// sandbox can get of an egress worker where that is less.
    pub open_flows: Option<u32>,
}

/// The vCPUs a class's rates are checked for: no sandbox has more.
const CLASS_VCPUS_MAX: u64 = 1_024;

impl Default for ClassLimits {
    fn default() -> Self {
        ClassLimits::DEFAULT
    }
}

impl ClassLimits {
    /// No rate, and buckets of 30 s.
    pub const DEFAULT: ClassLimits = ClassLimits {
        disk_mib_per_sec: None,
        disk_iops: None,
        egress_mbit_per_sec: None,
        egress_packets_per_sec: None,
        burst_secs: 30,
        new_flows_per_sec: None,
        open_flows: None,
    };

    /// Whether a rate is set.
    pub fn sets_a_rate(&self) -> bool {
        self.disk_mib_per_sec.is_some()
            || self.disk_iops.is_some()
            || self.egress_mbit_per_sec.is_some()
            || self.egress_packets_per_sec.is_some()
    }

    /// Whether a ceiling of flows is set.
    fn names_flows(&self) -> bool {
        self.new_flows_per_sec.is_some() || self.open_flows.is_some()
    }
}

impl ClassesSettings {
    /// The settings of `class`.
    pub const fn of(&self, class: SandboxClass) -> &ClassSettings {
        match class {
            SandboxClass::LatencySensitive => &self.latency_sensitive,
            SandboxClass::BestEffort => &self.best_effort,
        }
    }

    /// Checks the section; `reach` is the flows one sandbox can get of an egress worker.
    pub(crate) fn check(&self, reach: u32, check: &mut Check) {
        for (name, class) in [
            ("latency_sensitive", &self.latency_sensitive),
            ("best_effort", &self.best_effort),
        ] {
            for (flows, value, most) in [
                (
                    "new_flows_per_sec",
                    class.limits.new_flows_per_sec,
                    NEW_FLOWS_PER_SEC_MAX,
                ),
                ("open_flows", class.limits.open_flows, reach),
            ] {
                if let Some(value) = value {
                    check.range(&format!("classes.{name}.limits.{flows}"), value, 1, most);
                }
            }
            check.range(
                &format!("classes.{name}.reclaim_min_age_ms"),
                class.reclaim_min_age_ms,
                1,
                RECLAIM_MIN_AGE_MAX_MS,
            );
            let limits = &class.limits;
            for (rate, value, unit) in [
                ("disk_mib_per_sec", limits.disk_mib_per_sec, 1 << 20),
                ("disk_iops", limits.disk_iops, 1),
                ("egress_mbit_per_sec", limits.egress_mbit_per_sec, 125_000),
                ("egress_packets_per_sec", limits.egress_packets_per_sec, 1),
            ] {
                let Some(value) = value else { continue };
                if value == 0 {
                    check.fail(format!("classes.{name}.limits.{rate}"), "at least 1");
                }
                // Saturated it would read as no limit.
                let bucket = [unit, u64::from(limits.burst_secs), CLASS_VCPUS_MAX]
                    .iter()
                    .try_fold(value, |bucket, by| bucket.checked_mul(*by));
                if bucket.is_none() {
                    check.fail(
                        format!("classes.{name}.limits.{rate}"),
                        "a rate whose burst fits 64 bits for 1,024 vCPUs",
                    );
                }
            }
            check.range(
                &format!("classes.{name}.limits.burst_secs"),
                limits.burst_secs,
                1,
                3_600,
            );
        }
    }

    /// Whether either class sets a ceiling of flows.
    pub(crate) fn names_flows(&self) -> bool {
        self.latency_sensitive.limits.names_flows() || self.best_effort.limits.names_flows()
    }

    /// Whether either class sets a rate.
    pub fn sets_a_rate(&self) -> bool {
        self.latency_sensitive.limits.sets_a_rate() || self.best_effort.limits.sets_a_rate()
    }
}

/// The `[warm]` section.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WarmSettings {
    /// Idle and building stock's share of the vCPUs and memory the node sells.
    #[serde(deserialize_with = "number")]
    pub max_fraction: f64,
    /// How often each idle running guest is probed, in seconds.
    pub probe_period_secs: u64,
}

impl Default for WarmSettings {
    fn default() -> Self {
        WarmSettings {
            max_fraction: 0.25,
            probe_period_secs: 30,
        }
    }
}

impl WarmSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        if !(self.max_fraction > 0.0 && self.max_fraction <= 1.0) {
            check.fail("warm.max_fraction", "in (0, 1]");
        }
        check.at_least("warm.probe_period_secs", self.probe_period_secs, 1);
    }
}

/// The `[hydration]` section.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HydrationSettings {
    /// Store directories, one per filesystem; empty is `hydrated/` in each data directory.
    pub dirs: Vec<PathBuf>,
    /// Bytes the store may hold beyond objects a running guest reads; 0 is
    /// min(filesystem / 4, 1 TiB).
    pub max_bytes: u64,
    /// Whether each running guest's chains are filled; off, they are left to their origins.
    pub automatic: bool,
    /// Fills of memory chains at once, and as many of disks and images.
    pub max_fills: u32,
    /// How long the disk of a running guest waits before its fill starts, in seconds: a burst's
    /// link goes to the guests' memory first.
    pub disk_delay_secs: u64,
    /// The most bytes one hot fill warms of a memory chain's plan.
    pub hot_memory_cap_bytes: u64,
    /// The most bytes one hot fill warms of a disk chain's read record.
    pub hot_disk_cap_bytes: u64,
    /// The most bytes one hot fill warms of an overlay image's recorded first reads.
    pub hot_image_cap_bytes: u64,
    /// The bytes the ledger of hot entries may hold in the sparse cache.
    pub hot_budget_bytes: u64,
    /// The days a hot entry stays while nothing of its template starts.
    pub hot_idle_days: u32,
    /// Whether a fill checks a whole object against its digest; its chunks are checked either
    /// way.
    pub verify_digest: bool,
}

impl Default for HydrationSettings {
    fn default() -> Self {
        HydrationSettings {
            dirs: Vec::new(),
            max_bytes: 0,
            automatic: true,
            max_fills: 8,
            disk_delay_secs: 30,
            hot_memory_cap_bytes: 128 << 20,
            hot_disk_cap_bytes: 128 << 20,
            hot_image_cap_bytes: 256 << 20,
            hot_budget_bytes: 10 << 30,
            hot_idle_days: 10,
            verify_digest: false,
        }
    }
}

impl HydrationSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        for dir in &self.dirs {
            check.absolute("hydration.dirs", dir);
        }
        check.at_least("hydration.max_fills", self.max_fills, 1);
        check.at_least(
            "hydration.hot_memory_cap_bytes",
            self.hot_memory_cap_bytes,
            4096,
        );
        check.at_least(
            "hydration.hot_disk_cap_bytes",
            self.hot_disk_cap_bytes,
            4096,
        );
        check.at_least(
            "hydration.hot_image_cap_bytes",
            self.hot_image_cap_bytes,
            4096,
        );
        check.at_least("hydration.hot_idle_days", self.hot_idle_days, 1);
    }
}

/// The `[publication]` section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PublicationSettings {
    /// Publication jobs at once.
    pub concurrent_jobs: u32,
    /// A failed job's retry, in seconds, jittered.
    pub retry_after_secs: u64,
}

impl Default for PublicationSettings {
    fn default() -> Self {
        PublicationSettings {
            concurrent_jobs: 4,
            retry_after_secs: 15,
        }
    }
}

impl PublicationSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        check.at_least("publication.concurrent_jobs", self.concurrent_jobs, 1);
        check.at_least("publication.retry_after_secs", self.retry_after_secs, 1);
    }
}

/// How a capture finds the pages a guest wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SnapshotMode {
    /// KVM's dirty log, or the VMM's pagemap for a VM restored from a file.
    #[default]
    SoftDirty,
    /// The VMM scans its resident private pages.
    Anon,
    /// Every page is dumped (Cloud Hypervisor only).
    Full,
}

/// An object encoding, spelled `lz4`, `zstd:N` (N from 1 to 22) or `none`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub enum Compression {
    /// LZ4.
    #[default]
    Lz4,
    /// zstd at a level from 1 to 22.
    Zstd(u8),
    /// None.
    None,
}

impl TryFrom<String> for Compression {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        match text.as_str() {
            "lz4" => Ok(Compression::Lz4),
            "none" => Ok(Compression::None),
            other => match other.strip_prefix("zstd:").map(str::parse::<u8>) {
                Some(Ok(level)) if (1..=22).contains(&level) => Ok(Compression::Zstd(level)),
                _ => Err(format!(
                    "`{other}`: `lz4`, `zstd:N` (N from 1 to 22) or `none`"
                )),
            },
        }
    }
}

/// The `[snapshot]` section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SnapshotSettings {
    /// One capture mode for every capture on the node.
    pub mode: SnapshotMode,
    /// Disk-layer encoding when an operation names none.
    pub disk_object_compression: Compression,
    /// Memory-generation encoding when an operation names none: `zstd:1` by default.
    pub memory_object_compression: Compression,
    /// Threads of the memory frame pool.
    pub encode_threads: u32,
}

impl Default for SnapshotSettings {
    fn default() -> Self {
        SnapshotSettings {
            mode: SnapshotMode::SoftDirty,
            disk_object_compression: Compression::Lz4,
            memory_object_compression: Compression::Zstd(1),
            encode_threads: 4,
        }
    }
}

impl SnapshotSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        check.range("snapshot.encode_threads", self.encode_threads, 1, 64);
    }
}

/// The steps reclaim may never name among a pause's steps. A compaction moves pages to new
/// addresses: each it moves is one more that this guest no longer shares with the others of its
/// image, and one more in its capture. A startup build, which makes the image, may name it.
const RESERVED_RECLAIM_STEPS: [&str; 3] = ["fstrim", "stop_reclaim", "compact_memory"];

/// The `[reclaim]` section: a pause's guest reclaim.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReclaimSettings {
    /// The steps the agent runs before a pause that keeps memory.
    pub steps: Vec<String>,
    /// Each step's bound, in milliseconds.
    pub step_budget_ms: u64,
    /// The guest's trim of its disks before a capture, in milliseconds.
    pub trim_budget_ms: u64,
}

impl Default for ReclaimSettings {
    fn default() -> Self {
        ReclaimSettings {
            steps: vec!["sync".into()],
            step_budget_ms: 500,
            trim_budget_ms: 1_000,
        }
    }
}

impl ReclaimSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        for step in &self.steps {
            check.not_empty("reclaim.steps", step);
            if RESERVED_RECLAIM_STEPS.contains(&step.as_str()) {
                check.fail("reclaim.steps", format!("names {step}"));
            }
        }
        check.at_least("reclaim.step_budget_ms", self.step_budget_ms, 1);
        check.range("reclaim.trim_budget_ms", self.trim_budget_ms, 1, 2_000);
    }
}

/// The most sealed deltas a hold may keep: a chain is 32 layers, and a restore needs room for its
/// writer and for one more cut.
const HOLD_MOST_MAX: u32 = 30;

/// The `[local_cow]` section: the local delta engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalCowSettings {
    /// The chunk allocated at a writer's first write into it: a power of two from 8 to 1024
    /// KiB, or 0.
    pub allocate_ahead_kib: u32,
    /// The bound of the drain at a cut of a running Cloud Hypervisor drive, in milliseconds.
    pub settle_wait_ms: u64,
    /// The run of deltas of one level that a capture's fold takes.
    pub fold_fanin: u32,
    /// The sealed deltas that a capture leaves in a hold: past it, the oldest fold into one.
    pub hold_most: u32,
}

impl Default for LocalCowSettings {
    fn default() -> Self {
        LocalCowSettings {
            allocate_ahead_kib: 32,
            settle_wait_ms: 150,
            fold_fanin: 4,
            hold_most: 16,
        }
    }
}

impl LocalCowSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        let ahead = self.allocate_ahead_kib;
        if ahead != 0 && !(ahead.is_power_of_two() && (8..=1_024).contains(&ahead)) {
            check.fail(
                "local_cow.allocate_ahead_kib",
                "a power of two from 8 to 1024, or 0",
            );
        }
        check.at_least("local_cow.settle_wait_ms", self.settle_wait_ms, 1);
        check.range("local_cow.fold_fanin", self.fold_fanin, 2, HOLD_MOST_MAX);
        check.range("local_cow.hold_most", self.hold_most, 1, HOLD_MOST_MAX);
    }
}

#[cfg(test)]
#[path = "lifecycle.test.rs"]
mod tests;
