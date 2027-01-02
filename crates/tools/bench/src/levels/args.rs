//! The levels bench's flags: their names, types, defaults and the refusals of a bad mix.
//!
//! The defaults are the reference bench's: 3 warm-up and 30 measured samples, 2 vCPUs and
//! 2,048 MiB, a 60 s create timeout, the native network on every create, a warm stock of 4 that
//! may take 30 s to fill. A level's own defaults: `supply` sends batches of 20, `density` one
//! batch of 16 a sample over 3 samples, `arrival` scans 25, 50, 100, 200 and 400 takes a second.

use std::path::PathBuf;

use clap::{ArgAction, Parser, ValueEnum};
use serde_json::{Value, json};

use crate::levels::node::native_network;

/// A level of the bench. The short names are the report's; the reference's long names are
/// accepted as aliases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// A take of warm stock.
    Warm,
    /// A restore of a snapshot; with `--concurrency` above one, a closed-loop burst.
    Snapshot,
    /// A boot of the template that takes no stock; with `--concurrency` above one, a burst.
    Template,
    /// An exec round trip in one guest.
    Exec,
    /// Synchronous batches of creates, in sandboxes a second.
    #[value(alias = "template-batch-supply-rate")]
    Supply,
    /// The host's available memory each idle sandbox gives up.
    #[value(alias = "host-resident-density")]
    Density,
    /// Takes of warm stock at fixed offered rates.
    #[value(alias = "warm-fixed-arrival-rate-scan")]
    Arrival,
    /// Restores of one snapshot up to the sample count, none torn down until all are built.
    #[value(alias = "snapshot-fanout")]
    Fanout,
    /// A held population that turns over: its creates, and what the node keeps of those that ended.
    Churn,
    /// A guest's own pause with its memory, and its resume after `--paused-secs`.
    Pause,
    /// An exec at the sandbox level of confinement.
    SandboxedExec,
    /// An exec round trip through the data plane's ingress.
    DataPlaneExecRtt,
    /// A take of a cell's warm stock.
    ManagedCellWarm,
    /// A restore placed through a cell.
    ManagedCellSnapshot,
    /// A boot placed through a cell.
    ManagedCellTemplate,
    /// A filesystem device's lifecycle.
    VirtioFsLifecycle,
    /// A rollback with its memory on disk.
    ResumeLocalMemory,
    /// A rollback whose memory a pager serves.
    ResumePagedMemory,
    /// The first outbound packet after a restore into another slot.
    SnapshotRestoreFirstOutboundPacket,
}

impl Level {
    /// The level's name in a report and a baseline.
    pub const fn as_str(self) -> &'static str {
        match self {
            Level::Warm => "warm",
            Level::Snapshot => "snapshot",
            Level::Template => "template",
            Level::Exec => "exec",
            Level::Supply => "supply",
            Level::Density => "density",
            Level::Arrival => "arrival",
            Level::Fanout => "fanout",
            Level::Churn => "churn",
            Level::Pause => "pause",
            Level::SandboxedExec => "sandboxed-exec",
            Level::DataPlaneExecRtt => "data-plane-exec-rtt",
            Level::ManagedCellWarm => "managed-cell-warm",
            Level::ManagedCellSnapshot => "managed-cell-snapshot",
            Level::ManagedCellTemplate => "managed-cell-template",
            Level::VirtioFsLifecycle => "virtio-fs-lifecycle",
            Level::ResumeLocalMemory => "resume-local-memory",
            Level::ResumePagedMemory => "resume-paged-memory",
            Level::SnapshotRestoreFirstOutboundPacket => "snapshot-restore-first-outbound-packet",
        }
    }

    /// Why this build cannot run the level; `None` for a level it runs.
    pub const fn unported(self) -> Option<&'static str> {
        match self {
            Level::Warm
            | Level::Snapshot
            | Level::Template
            | Level::Exec
            | Level::SandboxedExec
            | Level::Supply
            | Level::Density
            | Level::Arrival
            | Level::Fanout
            | Level::Churn
            | Level::Pause => None,
            Level::DataPlaneExecRtt => Some(
                "the round trip goes through the public ingress under a connect ticket, which this bench neither issues nor carries",
            ),
            Level::ManagedCellWarm | Level::ManagedCellSnapshot | Level::ManagedCellTemplate => {
                Some(
                    "a managed level counts the cell's refused creates by placement outcome, which the cell's API answers do not name",
                )
            }
            Level::VirtioFsLifecycle => Some(
                "a filesystem device's cold plug, busy unmount and rebind are not routes of the node's public API",
            ),
            Level::ResumeLocalMemory | Level::ResumePagedMemory => Some(
                "a rollback's faulted pages are not attributed to it by the remote process's metrics",
            ),
            Level::SnapshotRestoreFirstOutboundPacket => Some(
                "the first outbound packet needs a packet witness on the host's side of the guest's slot",
            ),
        }
    }

    /// The level's design goal for its p50, in milliseconds; `None` for a level with no target.
    pub const fn target_ms(self) -> Option<f64> {
        match self {
            Level::Warm => Some(1.0),
            Level::Snapshot | Level::Fanout => Some(50.0),
            Level::Template => Some(500.0),
            Level::Exec => Some(1.5),
            _ => None,
        }
    }

    /// The level's measured samples when `--samples` names none.
    pub const fn default_samples(self) -> u32 {
        match self {
            Level::Density => DENSITY_SAMPLES,
            _ => SAMPLES,
        }
    }

    /// The creates a batch sends at once when `--batch-size` names none; `None` for a level of
    /// no batches.
    pub const fn default_batch_size(self) -> Option<u32> {
        match self {
            Level::Supply => Some(SUPPLY_BATCH),
            Level::Density => Some(DENSITY_BATCH),
            _ => None,
        }
    }
}

/// The measured samples of a level.
pub const SAMPLES: u32 = 30;
/// The measured batches of the density level: three, reporting the p50.
pub const DENSITY_SAMPLES: u32 = 3;
/// The supply level's batch.
pub const SUPPLY_BATCH: u32 = 20;
/// The density level's batch.
pub const DENSITY_BATCH: u32 = 16;
/// The arrival level's offered rates, takes a second.
pub const ARRIVAL_RATES: &str = "25,50,100,200,400";
/// The only guest shape whose density counts: 2 vCPUs and 2,048 MiB.
pub const DENSITY_SHAPE: (u32, u64) = (2, 2048);

/// How the density level's sandboxes start.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    clap::ValueEnum,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DensityStart {
    /// A boot of the template: each guest's memory is its own.
    #[default]
    Boot,
    /// A restore of its startup snapshot, whose pages the guests share.
    Restore,
}

/// `agentrun-bench --level <level>`: one level against one node.
#[derive(Clone, Debug, Parser, serde::Serialize)]
#[command(
    name = "agentrun-bench",
    about = "Runs one latency level against a running node"
)]
pub struct LevelArgs {
    /// The level to run.
    #[arg(long, value_enum)]
    pub level: Level,
    /// The node's control API.
    #[arg(long, default_value = "http://127.0.0.1:2670")]
    pub endpoint: String,
    /// The tenant's bearer.
    #[arg(long)]
    #[serde(skip)]
    pub token: Option<String>,
    /// A file holding the tenant's bearer.
    #[arg(long)]
    pub token_file: Option<PathBuf>,
    /// How long one create may take before the run aborts.
    #[arg(long, default_value_t = 60)]
    pub create_timeout_secs: u64,
    /// The node's admin bearer, for its admin routes.
    #[arg(long)]
    #[serde(skip)]
    pub admin_token: Option<String>,
    /// A file holding the node's admin bearer.
    #[arg(long)]
    pub admin_token_file: Option<PathBuf>,
    /// The node's control bearer, for its metrics.
    #[arg(long)]
    #[serde(skip)]
    pub control_token: Option<String>,
    /// A file holding the node's control bearer.
    #[arg(long)]
    pub control_token_file: Option<PathBuf>,
    /// The remote process's metrics, merged into each scrape.
    #[arg(long)]
    pub remote_metrics: Option<String>,
    /// The template every create boots or restores.
    #[arg(long, default_value = "acceptance")]
    pub template: String,
    /// Unmeasured rounds (batches for `density` and `supply`) before the samples.
    #[arg(long, default_value_t = 3)]
    pub warmup: u32,
    /// Measured rounds: 30, or 3 batches for `density`.
    #[arg(long)]
    pub samples: Option<u32>,
    /// Each guest's vCPUs.
    #[arg(long, default_value_t = 2)]
    pub vcpus: u32,
    /// Each guest's memory.
    #[arg(long, default_value_t = 2048)]
    pub mem_mib: u64,
    /// The warm stock's depth, built in rounds of it.
    #[arg(long, default_value_t = 4)]
    pub pool_size: u32,
    /// The warm stock's source: `template` boots, `startup` restores the template's startup.
    #[arg(long, default_value = "template")]
    pub warm_source: String,
    /// The warm profile the run stocks.
    #[arg(long, default_value = "levels")]
    pub warm_profile: String,
    /// Each create names the node's native network.
    #[arg(long, default_value_t = true, action = ArgAction::Set)]
    pub paired_network: bool,
    /// A network policy each create carries whole, as JSON (`{"allow":..,"deny":..}`).
    #[arg(long)]
    pub inline_policy: Option<String>,
    /// Toolkits each create mounts: `ID:PATH`, or `ID:PATH:MODE` with `ro` or `rw`.
    #[arg(long, value_delimiter = ',')]
    pub toolkit_mounts: Vec<String>,
    /// The guest directory each create names for its exports.
    #[arg(long)]
    pub export_path: Option<String>,
    /// The mounts of each create, as the API's JSON array.
    #[arg(long)]
    pub mounts: Option<String>,
    /// What a capture does with the live mounts of a create that names one.
    #[arg(long, default_value = "no_capture")]
    pub live_fs_capture: String,
    /// Creates sent at once by a batch: 20 for `supply`, 16 for `density`.
    #[arg(long)]
    pub batch_size: Option<u32>,
    /// A running sandbox the exec and pause levels use, in place of one they create.
    #[arg(long)]
    pub sandbox: Option<String>,
    /// The snapshot the snapshot and fanout levels restore: `startup` (the snapshot level's own)
    /// the template's startup snapshot, `take` (the fanout level's own) a checkpoint the level
    /// takes itself, anything else an artifact id.
    #[arg(long)]
    pub from_snapshot: Option<String>,
    /// Requests kept in flight at once: above one, `snapshot` and `template` run a closed-loop
    /// burst.
    #[arg(long, default_value_t = 1)]
    pub concurrency: u32,
    /// A template whose creates are kept in flight beside the measured ones.
    #[arg(long)]
    pub origin_template: Option<String>,
    /// How many creates of `--origin-template` are kept in flight.
    #[arg(long, default_value_t = 0)]
    pub origin_concurrency: u32,
    /// The sleep before a density batch, and its guests' idle before the reading.
    #[arg(long, default_value_t = 20)]
    pub density_settle_secs: u64,
    /// How the density level's sandboxes start; a restore has the node build the startup
    /// snapshot first, under the admin's bearer.
    #[arg(long, value_enum, default_value_t = DensityStart::Boot)]
    pub density_start: DensityStart,
    /// The node's cgroup: the density level also reads each VMM's leaf below it.
    #[arg(long)]
    pub cgroup: Option<PathBuf>,
    /// The arrival level's offered rates, takes a second, strictly increasing.
    #[arg(long)]
    pub arrival_rates: Option<String>,
    /// How long the warm stock may take to fill.
    #[arg(long, default_value_t = 30)]
    pub pool_wait_secs: u64,
    /// Where the JSON report goes; standard output when absent.
    #[arg(long)]
    pub output: Option<PathBuf>,
    /// Fails a run that is not authoritative.
    #[arg(long)]
    pub require_authoritative: bool,
    /// Renders a stored report as text and runs nothing.
    #[arg(long)]
    pub report_only: Option<PathBuf>,
    /// A baseline file, or a directory of them, the run is judged by.
    #[arg(long)]
    pub baselines: Option<PathBuf>,
    /// The operator attests the host runs nothing else.
    #[arg(long)]
    pub exclusive_host: bool,
    /// The commit of the tree under test, as the report names it.
    #[arg(long)]
    pub commit: Option<String>,
    /// The command the exec levels run, and the pause level right after each resume.
    #[arg(long, num_args = 1.., default_values_t = ["true".to_owned()])]
    pub exec_argv: Vec<String>,
    /// The user the exec levels' command runs as, by name: the guest's root by default, and
    /// `nobody` for the sandboxed-exec level, whose command may not be root's.
    #[arg(long)]
    pub sandbox_user: Option<String>,
    /// How long a restored guest's network probe may take.
    #[arg(long, default_value_t = 90)]
    pub nic_probe_budget_secs: u64,
    /// The tag of a filesystem the fs levels mount.
    #[arg(long)]
    pub fs_tag: Option<String>,
    /// How long the fs levels hold a filesystem busy.
    #[arg(long, default_value_t = 60)]
    pub fs_busy_hold_secs: u64,
    /// The churn level's guests at once.
    #[arg(long, default_value_t = 100)]
    pub population: u32,
    /// How long the churn level keeps each guest, and what may come on top.
    #[arg(long, default_value_t = 10_000)]
    pub dwell_ms: u64,
    #[arg(long, default_value_t = 5_000)]
    pub dwell_spread_ms: u64,
    /// How long the churn level lasts: 600 s for its figures, 3,600 s for what grows.
    #[arg(long, default_value_t = 600)]
    pub duration_secs: u64,
    /// The first part of the churn that is not judged.
    #[arg(long, default_value_t = 120)]
    pub warmup_secs: u64,
    /// The churn level's slots begin one after the other over this time.
    #[arg(long, default_value_t = 30)]
    pub ramp_secs: u64,
    /// How long the pause level leaves the guest paused before it resumes it.
    #[arg(long, default_value_t = 5)]
    pub paused_secs: u64,
    /// The p50 the level aims at, in milliseconds, in place of its design goal.
    #[arg(long)]
    pub target_ms: Option<f64>,
    /// Fails a run whose p50 misses its target.
    #[arg(long)]
    pub require_target: bool,
}

impl LevelArgs {
    /// Refuses a bad mix of flags, with the message the operator reads.
    pub fn check(&self) -> Result<(), String> {
        if self.report_only.is_some() {
            return Ok(());
        }
        if let Some(why) = self.level.unported() {
            return Err(format!(
                "not yet ported: --level {}: {why}",
                self.level.as_str()
            ));
        }
        if self.samples() == 0 {
            return Err("--samples must be greater than zero".to_owned());
        }
        if self.concurrency == 0 {
            return Err("--concurrency must be greater than zero".to_owned());
        }
        if self.pool_size == 0 {
            return Err("--pool-size must be greater than zero".to_owned());
        }
        if self.create_timeout_secs == 0 {
            return Err("--create-timeout-secs must be greater than zero".to_owned());
        }
        match (self.level.default_batch_size(), self.batch_size) {
            (None, Some(_)) => {
                return Err("--batch-size belongs to --level supply and --level density".to_owned());
            }
            (Some(_), Some(0)) => {
                return Err("--batch-size must be greater than zero".to_owned());
            }
            _ => {}
        }
        self.members()?;
        if self.inline_policy.is_some() && !self.paired_network {
            return Err("--inline-policy needs --paired-network true".to_owned());
        }
        if self.token.is_some() == self.token_file.is_some() {
            return Err(
                "name the tenant's bearer with exactly one of --token and --token-file".to_owned(),
            );
        }
        if self.admin_token.is_some() && self.admin_token_file.is_some() {
            return Err("--admin-token and --admin-token-file name one bearer".to_owned());
        }
        if self.control_token.is_some() && self.control_token_file.is_some() {
            return Err("--control-token and --control-token-file name one bearer".to_owned());
        }
        if !matches!(self.warm_source.as_str(), "template" | "startup") {
            return Err(format!(
                "--warm-source is `template` or `startup`, not `{}`",
                self.warm_source
            ));
        }
        if self.origin_concurrency > 0 && self.origin_template.is_none() {
            return Err(
                "--origin-concurrency keeps creates of --origin-template in flight: name it"
                    .to_owned(),
            );
        }
        if self.exec_argv.is_empty() {
            return Err("--exec-argv names the command the exec level runs".to_owned());
        }
        if self.concurrency > 1 {
            if !matches!(self.level, Level::Snapshot | Level::Template) {
                return Err(
                    "--concurrency above one is the burst of --level snapshot or --level template"
                        .to_owned(),
                );
            }
            if self.samples() < self.concurrency {
                return Err(
                    "a burst sends at least --concurrency samples: raise --samples".to_owned(),
                );
            }
        }
        match self.level {
            Level::Arrival => {
                parse_rates(self.arrival_rates.as_deref().unwrap_or(ARRIVAL_RATES))?;
                if self.control_token.is_none() && self.control_token_file.is_none() {
                    return Err(
                        "--level arrival reads each rate's takes from the node's metrics: name --control-token or --control-token-file"
                            .to_owned(),
                    );
                }
            }
            Level::Churn => {
                if self.population == 0 || self.warmup_secs >= self.duration_secs {
                    return Err(
                        "--level churn holds a --population above zero and lasts longer than its --warmup-secs"
                            .to_owned(),
                    );
                }
                if self.control_token.is_none() && self.control_token_file.is_none() {
                    return Err(
                        "--level churn reads what the node keeps from its metrics: name --control-token or --control-token-file"
                            .to_owned(),
                    );
                }
            }
            _ if self.arrival_rates.is_some() => {
                return Err("--arrival-rates belongs to --level arrival".to_owned());
            }
            _ => {}
        }
        if self.level != Level::Density
            && (self.density_start != DensityStart::Boot || self.cgroup.is_some())
        {
            return Err("--density-start and --cgroup belong to --level density".to_owned());
        }
        if self.density_start == DensityStart::Restore
            && self.admin_token.is_none()
            && self.admin_token_file.is_none()
        {
            return Err(
                "--density-start restore builds the template's startup snapshot: name --admin-token or --admin-token-file"
                    .to_owned(),
            );
        }
        if self.sandbox.is_some()
            && !matches!(
                self.level,
                Level::Exec | Level::SandboxedExec | Level::Pause
            )
        {
            return Err(
                "--sandbox names the guest of --level exec, sandboxed-exec or pause".to_owned(),
            );
        }
        if self.from_snapshot.is_some() && !matches!(self.level, Level::Snapshot | Level::Fanout) {
            return Err(
                "--from-snapshot names the snapshot of --level snapshot or --level fanout"
                    .to_owned(),
            );
        }
        if let Some(target) = self.target_ms
            && !(target.is_finite() && target > 0.0)
        {
            return Err("--target-ms is a positive number of milliseconds".to_owned());
        }
        if self.require_target && self.target().is_none() {
            return Err(format!(
                "--require-target: --level {} has no target; name one with --target-ms",
                self.level.as_str()
            ));
        }
        Ok(())
    }

    /// What each create of the run names beside its source, stock and network, as the members
    /// of its request.
    pub fn members(&self) -> Result<serde_json::Map<String, Value>, String> {
        let mut members = serde_json::Map::new();
        let mut toolkits = Vec::new();
        for mount in &self.toolkit_mounts {
            let mut parts = mount.split(':');
            let (Some(id), Some(path), mode, None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                return Err(format!(
                    "--toolkit-mounts names ID:PATH or ID:PATH:MODE, not `{mount}`"
                ));
            };
            let mut toolkit = json!({"toolkit": id, "path": path});
            if let Some(mode) = mode {
                toolkit["mode"] = mode.into();
            }
            toolkits.push(toolkit);
        }
        if !toolkits.is_empty() {
            members.insert("toolkits".to_owned(), toolkits.into());
        }
        if let Some(path) = &self.export_path {
            members.insert("exports".to_owned(), path.as_str().into());
        }
        if let Some(mounts) = &self.mounts {
            let mounts: Vec<Value> = serde_json::from_str(mounts)
                .map_err(|error| format!("--mounts is a JSON array of mounts: {error}"))?;
            if mounts.iter().any(|m| m["source"]["kind"] == "provider") {
                members.insert(
                    "live_fs".to_owned(),
                    json!({"delivery": "nfs", "capture": self.live_fs_capture}),
                );
            }
            members.insert("mounts".to_owned(), mounts.into());
        }
        if let Some(policy) = &self.inline_policy {
            let policy: Value = serde_json::from_str(policy)
                .map_err(|error| format!("--inline-policy is a policy document: {error}"))?;
            let mut network = native_network();
            network["policy"]["inline"] = policy;
            members.insert("network".to_owned(), network);
        }
        Ok(members)
    }

    /// The level's measured samples: `--samples`, else the level's default.
    pub fn samples(&self) -> u32 {
        self.samples.unwrap_or(self.level.default_samples())
    }

    /// The creates a batch of the level sends at once: `--batch-size`, else the level's default.
    pub fn batch(&self) -> u32 {
        self.batch_size
            .or(self.level.default_batch_size())
            .unwrap_or(1)
    }

    /// The level's target p50, in milliseconds: `--target-ms`, else the level's design goal.
    pub fn target(&self) -> Option<f64> {
        self.target_ms.or(self.level.target_ms())
    }

    /// The arrival level's rates: `--arrival-rates`, else the reference's scan.
    pub fn rates(&self) -> Result<Vec<f64>, String> {
        parse_rates(self.arrival_rates.as_deref().unwrap_or(ARRIVAL_RATES))
    }

    /// Whether the run's guests are the one shape whose density counts.
    pub fn density_counts(&self) -> bool {
        (self.vcpus, self.mem_mib) == DENSITY_SHAPE
    }
}

/// Parses `--arrival-rates`: a non-empty, strictly increasing list of positive rates.
pub fn parse_rates(text: &str) -> Result<Vec<f64>, String> {
    if text.trim().is_empty() {
        return Err("--arrival-rates must not be empty".to_owned());
    }
    let mut rates = Vec::new();
    for field in text.split(',') {
        let field = field.trim();
        let rate: f64 = field
            .parse()
            .ok()
            .filter(|rate: &f64| rate.is_finite() && *rate > 0.0)
            .ok_or_else(|| format!("invalid --arrival-rates entry {field}"))?;
        rates.push(rate);
    }
    if rates.windows(2).any(|pair| pair[1] <= pair[0]) {
        return Err("--arrival-rates must be a non-empty, strictly increasing list".to_owned());
    }
    Ok(rates)
}

#[cfg(test)]
#[path = "args.test.rs"]
mod tests;
