//! The levels bench's flags: their names, types, defaults and the refusals of a bad mix.

use std::path::PathBuf;

use clap::{ArgAction, Parser, ValueEnum};

/// A level of the bench.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Warm,
    Snapshot,
    Template,
    Exec,
    Supply,
    Density,
    Arrival,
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
        }
    }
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
    #[arg(long, default_value_t = 120)]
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
    /// Unmeasured rounds before the samples.
    #[arg(long, default_value_t = 3)]
    pub warmup: u32,
    /// Measured rounds.
    #[arg(long, default_value_t = 30)]
    pub samples: u32,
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
    /// Toolkits each create mounts, by name.
    #[arg(long, value_delimiter = ',')]
    pub toolkit_mounts: Vec<String>,
    /// Where the fs levels export a guest's files.
    #[arg(long)]
    pub export_path: Option<String>,
    /// Creates sent at once by a density batch.
    #[arg(long, default_value_t = 16)]
    pub batch_size: u32,
    /// A running sandbox the exec level runs in, in place of one it creates.
    #[arg(long)]
    pub sandbox: Option<String>,
    /// A snapshot the snapshot level restores, in place of one it takes.
    #[arg(long)]
    pub from_snapshot: Option<String>,
    /// Requests kept in flight at once.
    #[arg(long, default_value_t = 1)]
    pub concurrency: u32,
    /// A template whose creates are kept in flight beside the measured ones.
    #[arg(long)]
    pub origin_template: Option<String>,
    /// How many creates of `--origin-template` are kept in flight.
    #[arg(long, default_value_t = 0)]
    pub origin_concurrency: u32,
    /// The sleep between density batches.
    #[arg(long, default_value_t = 20)]
    pub density_settle_secs: u64,
    /// The arrival level's rates, creates a second, strictly increasing: `1,2,4`.
    #[arg(long)]
    pub arrival_rates: Option<String>,
    /// How long the warm stock may take to fill.
    #[arg(long, default_value_t = 300)]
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
    /// A baseline file the run is compared with.
    #[arg(long)]
    pub baselines: Option<PathBuf>,
    /// The operator attests the host runs nothing else.
    #[arg(long)]
    pub exclusive_host: bool,
    /// The commit of the tree under test, as the report names it.
    #[arg(long)]
    pub commit: Option<String>,
    /// The command the exec level runs.
    #[arg(long, num_args = 1.., default_values_t = ["true".to_owned()])]
    pub exec_argv: Vec<String>,
    /// The user the exec level's command runs as, by name.
    #[arg(long)]
    pub sandbox_user: Option<String>,
    /// How long a restored guest's network probe may take.
    #[arg(long, default_value_t = 10)]
    pub nic_probe_budget_secs: u64,
    /// The tag of a filesystem the fs levels mount.
    #[arg(long)]
    pub fs_tag: Option<String>,
    /// How long the fs levels hold a filesystem busy.
    #[arg(long, default_value_t = 0)]
    pub fs_busy_hold_secs: u64,
}

impl LevelArgs {
    /// Refuses a bad mix of flags, with the message the operator reads.
    pub fn check(&self) -> Result<(), String> {
        if self.report_only.is_some() {
            return Ok(());
        }
        if self.samples == 0 {
            return Err("--samples must be greater than zero".to_owned());
        }
        if self.concurrency == 0 {
            return Err("--concurrency must be greater than zero".to_owned());
        }
        if self.batch_size == 0 {
            return Err("--batch-size must be greater than zero".to_owned());
        }
        if self.pool_size == 0 {
            return Err("--pool-size must be greater than zero".to_owned());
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
        match self.level {
            Level::Arrival => {
                let text = self
                    .arrival_rates
                    .as_deref()
                    .ok_or("--arrival-rates must not be empty")?;
                parse_rates(text)?;
            }
            _ if self.arrival_rates.is_some() => {
                return Err("--arrival-rates belongs to --level arrival".to_owned());
            }
            _ => {}
        }
        if self.sandbox.is_some() && self.level != Level::Exec {
            return Err("--sandbox names the guest of --level exec".to_owned());
        }
        if self.from_snapshot.is_some() && self.level != Level::Snapshot {
            return Err("--from-snapshot names the snapshot of --level snapshot".to_owned());
        }
        Ok(())
    }

    /// The arrival level's rates.
    pub fn rates(&self) -> Result<Vec<f64>, String> {
        parse_rates(self.arrival_rates.as_deref().unwrap_or_default())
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
