//! The admin worker's settings: flags alone, and the files of its secrets, which they name.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::seal::SealKeys;
use agentrun_secret_file::{FileMarks, NodeTokens, Token, read_secret_file};
use agentrun_telemetry::MetricsAccess;
use agentrun_tls::DialMode;
use arc_swap::ArcSwap;
use clap::Parser;

use crate::error::{ConfigSnafu, Result};

/// What a check reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Check {
    /// The flags alone.
    Flags,
    /// Every file a start reads, too.
    Full,
}

/// The admin worker's flags.
#[derive(Clone, Debug, Parser)]
#[command(name = "agentrun-admin", version)]
pub struct Flags {
    /// Checks the settings and exits; `--check=full` reads the secret files and the certificate that
    /// they name too.
    #[arg(long, value_enum, num_args = 0..=1, require_equals = true, default_missing_value = "flags")]
    pub check: Option<Check>,
    /// Copies the files of a mounted Secret into the directory of `--into`, as this process may read
    /// them, prints their names and exits. Needs no other option: a pod's first container runs it.
    #[arg(long, value_name = "DIR", requires = "into")]
    pub install_secrets: Option<PathBuf>,
    /// Where `--install-secrets` puts them.
    #[arg(long, value_name = "DIR", requires = "install_secrets")]
    pub into: Option<PathBuf>,
    /// This worker's name; it holds the tenure under it.
    #[arg(long)]
    pub worker_id: Option<String>,
    /// The cell whose tenure this worker claims.
    #[arg(long, default_value = "default")]
    pub cell_id: String,
    /// The control store.
    #[arg(long, default_value = "http://127.0.0.1:2671")]
    pub store_url: String,
    /// How the store is reached: `tls`, `loopback-cleartext` or `trusted-proxy`. The URL's scheme
    /// says which where this is absent, and cleartext off the host needs `trusted-proxy`.
    #[arg(long)]
    pub store_transport: Option<DialMode>,
    /// An API server the warm controller and the migrator call; repeatable, at most 16.
    #[arg(long)]
    pub api_server_url: Vec<String>,
    /// How the API servers are reached, as `--store-transport`.
    #[arg(long)]
    pub api_server_transport: Option<DialMode>,
    /// The token of the store's admin role: a secret file, as each of these.
    #[arg(long)]
    pub store_token_file: Option<PathBuf>,
    /// Each node's control token, a `node_id=token` line for each.
    #[arg(long)]
    pub node_control_token_file: Option<PathBuf>,
    /// Whether a node that states an `http://` address off this host is refused. Without it, it is
    /// where the store and every API server are reached over TLS.
    #[arg(long)]
    pub node_require_tls: Option<bool>,
    /// A network that the nodes are in; repeatable. Without any they may be at every address but
    /// loopback, link-local, multicast and unspecified ones.
    #[arg(long, value_name = "CIDR")]
    pub node_allowed_cidr: Vec<String>,
    /// The certificate of each node must carry the URI name `agentrun-node:<node_id>`.
    #[arg(long)]
    pub node_require_name: bool,
    /// The warm controller's token for the API servers. With an API server the worker needs it,
    /// or `--no-warm-controller`.
    #[arg(long, conflicts_with = "no_warm_controller")]
    pub warm_controller_token_file: Option<PathBuf>,
    /// This cell keeps no warm stock.
    #[arg(long)]
    pub no_warm_controller: bool,
    /// The migrator's token for the API servers: under it handoffs are stepped, nodes evacuated and
    /// replicas restored. With an API server the worker needs it.
    #[arg(long)]
    pub migrator_token_file: Option<PathBuf>,
    /// The cell's toolkit seal keys, each 32 bytes as unpadded base64url. Without it no toolkit
    /// build is sent again.
    #[arg(long)]
    pub toolkit_seal_key_file: Option<PathBuf>,
    /// The period of the reconciliation and of the tenure holder's rounds.
    #[arg(long, default_value_t = 5)]
    pub interval_secs: u64,
    /// The cell tenure's lease.
    #[arg(long, default_value_t = 15)]
    pub lease_ttl_secs: u64,
    /// The deadline of every store call and every node call that reads or dispatches.
    #[arg(long, default_value_t = 10)]
    pub call_timeout_secs: u64,
    /// The deadline of a node call that waits on a VM start.
    #[arg(long, default_value_t = 120)]
    pub start_timeout_secs: u64,
    /// Fork children a pass sends at once.
    #[arg(long, default_value_t = 32)]
    pub fork_child_concurrency: usize,
    /// How long a fork child stays bound to its node.
    #[arg(long, default_value_t = 600)]
    pub fork_child_deadline_secs: u64,
    /// Node silence after which its expired sandboxes may be recorded terminal.
    #[arg(long, default_value_t = 3600)]
    pub evict_after_secs: u64,
    /// The deadline snapshot interval.
    #[arg(long, default_value_t = 30)]
    pub snapshot_interval_secs: u64,
    /// How long a probe waits on the held fact stream.
    #[arg(long, default_value_t = 5)]
    pub probe_timeout_secs: u64,
    /// The share of probe failures above which the cell stops judging.
    #[arg(long, default_value_t = 0.30)]
    pub probe_failure_fraction_limit: f64,
    /// Probe failures below which the share is not judged.
    #[arg(long, default_value_t = 4)]
    pub probe_failure_floor: usize,
    /// Tombstones a round writes at most.
    #[arg(long, default_value_t = 64)]
    pub tombstone_rate_limit: usize,
    /// Between two tombstone prunes.
    #[arg(long, default_value_t = 600)]
    pub tombstone_prune_interval_secs: u64,
    /// How long a tombstone is kept.
    #[arg(long, default_value_t = 259_200)]
    pub tombstone_retention_secs: u64,
    /// Between two absolute overwrites of the approximate quota.
    #[arg(long, default_value_t = 30)]
    pub quota_reconcile_interval_secs: u64,
    /// The warm round's period.
    #[arg(long, default_value_t = 10)]
    pub warm_interval_secs: u64,
    /// The warm controller's calls in flight cell-wide.
    #[arg(long, default_value_t = 8)]
    pub warm_max_in_flight: usize,
    /// Places listings take at most.
    #[arg(long, default_value_t = 2)]
    pub warm_max_lists_in_flight: usize,
    /// Places resolutions take at most.
    #[arg(long, default_value_t = 4)]
    pub warm_max_resolves_in_flight: usize,
    /// Creates of one profile a round.
    #[arg(long, default_value_t = 32)]
    pub warm_max_creates_per_profile: u32,
    /// How long an unsettled create counts as stock.
    #[arg(long, default_value_t = 120)]
    pub warm_replay_window_secs: u64,
    /// The renewal age; 0 never renews.
    #[arg(long, default_value_t = 3600)]
    pub warm_max_idle_age_secs: u64,
    /// How long a resolution is remembered; 0 never.
    #[arg(long, default_value_t = 60)]
    pub warm_resolve_ttl_secs: u64,
    /// Over how long a round spreads its resolutions; 0 for no pacing.
    #[arg(long, default_value_t = 5)]
    pub warm_resolve_spread_secs: u64,
    /// The deadline mirror's Redis; without it the mirror lives in memory.
    #[arg(long)]
    pub redis_url: Option<String>,
    /// The prefix of every derived key; must equal the API servers'.
    #[arg(long, default_value = "cp")]
    pub redis_key_prefix: String,
    /// Every Redis call's deadline.
    #[arg(long, default_value_t = 500)]
    pub redis_deadline_ms: u64,
    /// Where metrics are served.
    #[arg(long, default_value = "127.0.0.1:2672")]
    pub metrics_listen: SocketAddr,
    /// The secret file of the scraper's bearer tokens, one a line. A metrics listener that other
    /// hosts reach needs it, or --metrics-open.
    #[arg(long)]
    pub metrics_token_file: Option<PathBuf>,
    /// The metrics are for whoever reaches the listener.
    #[arg(long, conflicts_with = "metrics_token_file")]
    pub metrics_open: bool,
    /// A file the metrics are written to at exit.
    #[arg(long)]
    pub metrics_exit_file: Option<PathBuf>,
    /// A file the metrics are written to every interval.
    #[arg(long)]
    pub metrics_file: Option<PathBuf>,
    /// The periodic metrics file's interval.
    #[arg(long, default_value_t = 60)]
    pub metrics_file_interval_secs: u64,
    /// This process's certificate (PEM), for https store, node and API server URLs.
    #[arg(long)]
    pub tls_cert: Option<PathBuf>,
    /// Its key (PEM), a secret file.
    #[arg(long)]
    pub tls_key: Option<PathBuf>,
    /// The CA its peers' certificates chain to (PEM).
    #[arg(long)]
    pub tls_ca: Option<PathBuf>,
}

impl Flags {
    /// Who may read the metrics.
    pub fn metrics_access(&self) -> MetricsAccess {
        MetricsAccess {
            token_file: self.metrics_token_file.clone(),
            is_open: self.metrics_open,
        }
    }
}

/// The secrets the worker holds, each replaced whole at a reload: every clone is the same.
#[derive(Clone)]
pub struct Tokens {
    /// The store's admin role.
    pub store: Token,
    /// Each node's control token.
    pub node_control: NodeTokens,
    /// The warm controller's role on the API servers.
    pub warm_controller: Option<Token>,
    /// The migrator's role on the API servers.
    pub migrator: Option<Token>,
    /// The keys a toolkit build's sealed source opens under; empty without their file.
    pub toolkit_seal: Arc<ArcSwap<SealKeys>>,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tokens(..)")
    }
}

fn unread(error: agentrun_secret_file::Error) -> crate::error::AdminError {
    let reason = error.to_string();
    ConfigSnafu { reason }.build()
}

impl Tokens {
    /// Reads the files that the flags name. One secret is one identity: a token or a key that two
    /// of them hold refuses all.
    pub fn read(flags: &Flags) -> Result<Self> {
        let required = |file: &Option<PathBuf>, flag: &str| match file {
            Some(file) => Ok(file.clone()),
            None => refuse(format!("{flag} is required")),
        };
        let store = required(&flags.store_token_file, "--store-token-file")?;
        let nodes = required(&flags.node_control_token_file, "--node-control-token-file")?;
        let optional = |file: &Option<PathBuf>| {
            let read = file.as_deref().map(Token::read).transpose();
            read.map_err(unread)
        };
        let tokens = Tokens {
            store: Token::read(&store).map_err(unread)?,
            node_control: NodeTokens::read(&nodes).map_err(unread)?,
            warm_controller: optional(&flags.warm_controller_token_file)?,
            migrator: optional(&flags.migrator_token_file)?,
            toolkit_seal: Arc::default(),
        };
        let mut own = vec![("the store token", tokens.store.get())];
        for (what, token) in [
            ("the warm controller's token", &tokens.warm_controller),
            ("the migrator's token", &tokens.migrator),
        ] {
            own.extend(token.as_ref().map(|token| (what, token.get())));
        }
        for (at, (what, token)) in own.iter().enumerate() {
            if tokens.node_control.holds(token) {
                return refuse(format!("{what} is also a node's control token"));
            }
            if let Some((other, _)) = own[at + 1..].iter().find(|(_, other)| other == token) {
                return refuse(format!("{what} is also {other}"));
            }
        }
        if let Some(file) = &flags.toolkit_seal_key_file {
            let (keys, text) = seal_keys(file)?;
            let presented = |key: &str| {
                tokens.node_control.holds(key) || own.iter().any(|(_, token)| **token == *key)
            };
            if text.split_ascii_whitespace().any(presented) {
                return refuse("a toolkit seal key is also a token the worker presents");
            }
            tokens.toolkit_seal.store(Arc::new(keys));
        }
        Ok(tokens)
    }

    /// Reads the files again and takes what they hold, all of it or nothing.
    pub fn reload(&self, flags: &Flags) -> Result<()> {
        let next = Tokens::read(flags)?;
        self.store.replace(&next.store);
        self.node_control.replace(&next.node_control);
        for (held, next) in [
            (&self.warm_controller, &next.warm_controller),
            (&self.migrator, &next.migrator),
        ] {
            if let (Some(held), Some(next)) = (held, next) {
                held.replace(next);
            }
        }
        self.toolkit_seal.store(next.toolkit_seal.load_full());
        Ok(())
    }

    /// The marks of the files that the flags name, by which a change of one shows.
    pub fn marks(flags: &Flags) -> FileMarks {
        let files = [
            &flags.store_token_file,
            &flags.node_control_token_file,
            &flags.warm_controller_token_file,
            &flags.migrator_token_file,
            &flags.toolkit_seal_key_file,
        ];
        FileMarks::of(files.into_iter().flatten())
    }
}

/// The keys of a seal key file, and its text.
fn seal_keys(file: &Path) -> Result<(SealKeys, String)> {
    let bytes = read_secret_file(file).map_err(unread)?;
    let Ok(text) = String::from_utf8(bytes) else {
        return refuse(format!("{} is not text", file.display()));
    };
    match SealKeys::parse(&text) {
        Ok(keys) => Ok((keys, text)),
        Err(error) => refuse(format!("{}: {error}", file.display())),
    }
}

/// The settings each loop reads, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub worker_id: String,
    pub cell_id: String,
    pub interval: Duration,
    pub lease_ttl: Duration,
    pub call_timeout: Duration,
    pub start_timeout: Duration,
    pub fork_child_concurrency: usize,
    pub fork_child_deadline: Duration,
    pub evict_after: Duration,
    pub snapshot_interval: Duration,
    pub probe_timeout: Duration,
    pub probe_failure_fraction_limit: f64,
    pub probe_failure_floor: usize,
    pub tombstone_rate_limit: usize,
    pub tombstone_prune_interval: Duration,
    pub tombstone_retention: Duration,
    pub quota_reconcile_interval: Duration,
    pub warm: WarmSettings,
}

/// The warm controller's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarmSettings {
    pub interval: Duration,
    pub max_in_flight: usize,
    pub max_lists_in_flight: usize,
    pub max_resolves_in_flight: usize,
    pub max_creates_per_profile: u32,
    pub replay_window: Duration,
    pub max_idle_age: Duration,
    pub resolve_ttl: Duration,
    pub resolve_spread: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            worker_id: "admin".to_owned(),
            cell_id: "default".to_owned(),
            interval: Duration::from_secs(5),
            lease_ttl: Duration::from_secs(15),
            call_timeout: Duration::from_secs(10),
            start_timeout: Duration::from_secs(120),
            fork_child_concurrency: 32,
            fork_child_deadline: Duration::from_secs(600),
            evict_after: Duration::from_secs(3600),
            snapshot_interval: Duration::from_secs(30),
            probe_timeout: Duration::from_secs(5),
            probe_failure_fraction_limit: 0.30,
            probe_failure_floor: 4,
            tombstone_rate_limit: 64,
            tombstone_prune_interval: Duration::from_secs(600),
            tombstone_retention: Duration::from_secs(259_200),
            quota_reconcile_interval: Duration::from_secs(30),
            warm: WarmSettings::default(),
        }
    }
}

impl Default for WarmSettings {
    fn default() -> Self {
        WarmSettings {
            interval: Duration::from_secs(10),
            max_in_flight: 8,
            max_lists_in_flight: 2,
            max_resolves_in_flight: 4,
            max_creates_per_profile: 32,
            replay_window: Duration::from_secs(120),
            max_idle_age: Duration::from_secs(3600),
            resolve_ttl: Duration::from_secs(60),
            resolve_spread: Duration::from_secs(5),
        }
    }
}

fn refuse<T>(reason: impl Into<String>) -> Result<T> {
    ConfigSnafu {
        reason: reason.into(),
    }
    .fail()
}

impl Settings {
    /// The settings the flags name, checked.
    pub fn from_flags(flags: &Flags) -> Result<Self> {
        let s = |secs: u64| Duration::from_secs(secs);
        let worker_id = match flags.worker_id.as_deref().map(str::trim) {
            Some(id) if !id.is_empty() => id.to_owned(),
            _ => return refuse("--worker-id is required"),
        };
        let settings = Settings {
            worker_id,
            cell_id: flags.cell_id.clone(),
            interval: s(flags.interval_secs),
            lease_ttl: s(flags.lease_ttl_secs),
            call_timeout: s(flags.call_timeout_secs),
            start_timeout: s(flags.start_timeout_secs),
            fork_child_concurrency: flags.fork_child_concurrency,
            fork_child_deadline: s(flags.fork_child_deadline_secs),
            evict_after: s(flags.evict_after_secs),
            snapshot_interval: s(flags.snapshot_interval_secs),
            probe_timeout: s(flags.probe_timeout_secs),
            probe_failure_fraction_limit: flags.probe_failure_fraction_limit,
            probe_failure_floor: flags.probe_failure_floor,
            tombstone_rate_limit: flags.tombstone_rate_limit,
            tombstone_prune_interval: s(flags.tombstone_prune_interval_secs),
            tombstone_retention: s(flags.tombstone_retention_secs),
            quota_reconcile_interval: s(flags.quota_reconcile_interval_secs),
            warm: WarmSettings {
                interval: s(flags.warm_interval_secs),
                max_in_flight: flags.warm_max_in_flight,
                max_lists_in_flight: flags.warm_max_lists_in_flight,
                max_resolves_in_flight: flags.warm_max_resolves_in_flight,
                max_creates_per_profile: flags.warm_max_creates_per_profile,
                replay_window: s(flags.warm_replay_window_secs),
                max_idle_age: s(flags.warm_max_idle_age_secs),
                resolve_ttl: s(flags.warm_resolve_ttl_secs),
                resolve_spread: s(flags.warm_resolve_spread_secs),
            },
        };
        settings.check()?;
        Ok(settings)
    }

    /// Refuses settings outside their bounds.
    pub fn check(&self) -> Result<()> {
        if self.cell_id.is_empty() || self.cell_id.len() > 256 {
            return refuse("the cell ID is 1 to 256 bytes");
        }
        if self.interval.is_zero() || self.interval >= self.lease_ttl {
            return refuse("interval_secs must be above 0 and below the lease");
        }
        if self.call_timeout < Duration::from_secs(1) || self.call_timeout >= self.lease_ttl {
            return refuse("call_timeout_secs must be 1 to below the lease");
        }
        if self.start_timeout < self.call_timeout {
            return refuse("start_timeout_secs must be at least call_timeout_secs");
        }
        if self.quota_reconcile_interval.is_zero() {
            return refuse("quota_reconcile_interval_secs must be above 0");
        }
        if self.tombstone_retention < Duration::from_secs(86_400) {
            return refuse("tombstone_retention_secs must be at least a day");
        }
        if self.tombstone_prune_interval.is_zero() {
            return refuse("tombstone_prune_interval_secs must be above 0");
        }
        if self.fork_child_concurrency == 0 {
            return refuse("fork_child_concurrency must be above 0");
        }
        if self.fork_child_deadline < self.start_timeout {
            return refuse("fork_child_deadline_secs must be at least start_timeout_secs");
        }
        if !(self.probe_failure_fraction_limit > 0.0 && self.probe_failure_fraction_limit <= 1.0) {
            return refuse("probe_failure_fraction_limit must be above 0 and at most 1");
        }
        if self.probe_timeout.is_zero() || self.snapshot_interval.is_zero() {
            return refuse("probe_timeout_secs and snapshot_interval_secs must be above 0");
        }
        self.warm.check()
    }
}

impl WarmSettings {
    /// Refuses warm bounds outside their rules.
    pub fn check(&self) -> Result<()> {
        if self.interval.is_zero() {
            return refuse("warm_interval_secs must be above 0");
        }
        if self.max_in_flight == 0
            || self.max_lists_in_flight == 0
            || self.max_resolves_in_flight == 0
        {
            return refuse("the warm controller's places must be above 0");
        }
        if self.max_creates_per_profile == 0 {
            return refuse("warm_max_creates_per_profile must be above 0");
        }
        if self.replay_window < self.interval * 2 {
            return refuse("warm_replay_window_secs must be at least twice the warm interval");
        }
        if !self.max_idle_age.is_zero() && self.max_idle_age < self.replay_window {
            return refuse("warm_max_idle_age_secs must be 0 or at least the replay window");
        }
        if !self.resolve_ttl.is_zero() && self.resolve_ttl < self.interval {
            return refuse("warm_resolve_ttl_secs must be 0 or at least the warm interval");
        }
        if self.resolve_spread > self.interval {
            return refuse("warm_resolve_spread_secs must be at most the warm interval");
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
