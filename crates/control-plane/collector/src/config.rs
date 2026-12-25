//! The collector's configuration file: the store it calls, the collection settings (`[collector]`),
//! the origin it collects (`[origin]`), where the nodes may be (`[node_addresses]`), where it serves
//! metrics (`[metrics]`) and its transport identity (`[tls]`, needed for an `https` store or node). Every unknown key, value out of range
//! and incompatible combination is refused at start.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::CondemnationMode;
use agentrun_origin::OriginConfig;
use agentrun_telemetry::MetricsAccess;
use agentrun_tls::{AddressRule, DialMode, IdentityFiles, StatedNodes};
use serde::Deserialize;
use snafu::ResultExt;

use crate::error::{
    CollectorError, InvalidConfigSnafu, OriginSnafu, ParseConfigSnafu, ReadConfigSnafu,
};

/// The store a collector calls unless configured otherwise.
pub const DEFAULT_STORE_URL: &str = "http://127.0.0.1:2671";

/// The most candidates one condemnation may take: the store API's bound.
pub const MAX_CANDIDATES_LIMIT: usize = 50_000;

/// The shortest and longest lease of an origin's tenure, in seconds.
pub const LEASE_TTL_SECS_RANGE: (u64, u64) = (3, 300);

/// The collector's configuration file.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollectorConfig {
    /// The control store's API.
    #[serde(default = "default_store_url")]
    pub store_url: String,
    /// `tls`, `loopback-cleartext` or `trusted-proxy`; the URL's scheme says which where this is
    /// absent, and cleartext off the host needs `trusted-proxy`.
    #[serde(default)]
    pub store_transport: Option<String>,
    /// The token of the store's collector role: a secret file.
    pub store_token_file: PathBuf,
    /// Each node's control token, a `node_id=token` line for each: a secret file.
    pub node_control_token_file: PathBuf,
    /// The collection settings.
    #[serde(default)]
    pub collector: CollectionSettings,
    /// The origin this collector deletes from.
    pub origin: OriginConfig,
    /// What is asked of the addresses that nodes state.
    #[serde(default)]
    pub node_addresses: NodeAddressSettings,
    /// The metrics listener.
    #[serde(default)]
    pub metrics: MetricsSettings,
    /// The transport identity for `https` peers.
    #[serde(default)]
    pub tls: Option<TlsSettings>,
}

/// `[collector]`: how rounds run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CollectionSettings {
    /// `dry_run`, `observe` or `enforce`.
    pub mode: CondemnationMode,
    /// The round period.
    pub interval_secs: u64,
    /// The origin tenure's lease, renewed every third of it.
    pub lease_ttl_secs: u64,
    /// A copy whose upload is younger than this is never a candidate.
    pub min_object_age_secs: u64,
    /// Objects a round condemns at most.
    pub max_candidates: usize,
    /// Every store and node call.
    pub call_timeout_secs: u64,
    /// Deletes in flight.
    pub delete_concurrency: usize,
    /// Nodes asked at once.
    pub node_concurrency: usize,
}

impl Default for CollectionSettings {
    fn default() -> Self {
        CollectionSettings {
            mode: CondemnationMode::DryRun,
            interval_secs: 600,
            lease_ttl_secs: 60,
            min_object_age_secs: 86_400,
            max_candidates: 10_000,
            call_timeout_secs: 20,
            delete_concurrency: 16,
            node_concurrency: 16,
        }
    }
}

impl CollectionSettings {
    /// The round period.
    pub fn interval(&self) -> Duration {
        Duration::from_secs(self.interval_secs)
    }

    /// The tenure's lease.
    pub fn lease_ttl(&self) -> Duration {
        Duration::from_secs(self.lease_ttl_secs)
    }

    /// The minimum age of a candidate copy.
    pub fn min_object_age(&self) -> Duration {
        Duration::from_secs(self.min_object_age_secs)
    }

    /// The bound of every store and node call.
    pub fn call_timeout(&self) -> Duration {
        Duration::from_secs(self.call_timeout_secs)
    }

    /// Checks every bound and combination.
    pub fn validate(&self) -> Result<(), CollectorError> {
        let refuse = |reason: String| InvalidConfigSnafu { reason }.fail();
        if self.interval_secs == 0 {
            return refuse("collector.interval_secs is above 0".to_owned());
        }
        let (low, high) = LEASE_TTL_SECS_RANGE;
        if !(low..=high).contains(&self.lease_ttl_secs) {
            return refuse(format!(
                "collector.lease_ttl_secs is {low} to {high}, not {}",
                self.lease_ttl_secs
            ));
        }
        if self.call_timeout_secs == 0 || self.call_timeout_secs >= self.lease_ttl_secs {
            return refuse(format!(
                "collector.call_timeout_secs is at least 1 and below the lease ({} s), not {}",
                self.lease_ttl_secs, self.call_timeout_secs
            ));
        }
        if !(1..=MAX_CANDIDATES_LIMIT).contains(&self.max_candidates) {
            return refuse(format!(
                "collector.max_candidates is 1 to {MAX_CANDIDATES_LIMIT}, not {}",
                self.max_candidates
            ));
        }
        if self.mode == CondemnationMode::Enforce {
            // A node's claims name all that its running sandboxes read. A claim that is missing
            // would show in `observe` as a read of a condemned object, and here as lost data.
            return refuse(
                "collector.mode is \"dry_run\" or \"observe\": \"enforce\" is refused until rounds \
                 in \"observe\" under real load have ended with no read of a condemned object \
                 (agentrun_condemned_object_touches_total stays 0 on every node)"
                    .to_owned(),
            );
        }
        if !(1..=1024).contains(&self.delete_concurrency) {
            return refuse(format!(
                "collector.delete_concurrency is 1 to 1024, not {}",
                self.delete_concurrency
            ));
        }
        if !(1..=1024).contains(&self.node_concurrency) {
            return refuse(format!(
                "collector.node_concurrency is 1 to 1024, not {}",
                self.node_concurrency
            ));
        }
        Ok(())
    }
}

/// `[node_addresses]`: where the nodes may be, which each states itself. A node's control token goes
/// there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct NodeAddressSettings {
    /// Whether an `http://` address off this host is refused. Absent, it is where the store is
    /// reached over TLS.
    pub require_tls: Option<bool>,
    /// The networks the nodes are in; without any, every address but loopback, link-local,
    /// multicast and unspecified ones.
    pub allowed_cidrs: Vec<String>,
    /// Whether the certificate of a node must carry the URI name `agentrun-node:<node_id>`.
    pub require_name: bool,
}

/// `[metrics]`: where the registry is served.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MetricsSettings {
    /// The listener; the `--metrics-listen` flag overrides it.
    pub listen: SocketAddr,
    /// The secret file of the scraper's bearer tokens, one a line. A listener that other hosts
    /// reach needs it, or `open`.
    pub token_file: Option<PathBuf>,
    /// Whether the metrics are for whoever reaches the listener.
    pub open: bool,
}

impl MetricsSettings {
    /// Who may read them.
    pub fn access(&self) -> MetricsAccess {
        MetricsAccess {
            token_file: self.token_file.clone(),
            is_open: self.open,
        }
    }
}

impl Default for MetricsSettings {
    fn default() -> Self {
        MetricsSettings {
            listen: SocketAddr::from(([127, 0, 0, 1], 2673)),
            token_file: None,
            open: false,
        }
    }
}

/// `[tls]`: the files of the process's transport identity.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsSettings {
    /// The certificate chain, PEM, leaf first.
    pub certificate: PathBuf,
    /// The private key, PEM: a secret file.
    pub key: PathBuf,
    /// The CA the peers' certificates chain to, PEM.
    pub ca: PathBuf,
}

impl TlsSettings {
    /// The identity's files.
    pub fn files(&self) -> IdentityFiles {
        IdentityFiles {
            certificate: self.certificate.clone(),
            key: self.key.clone(),
            ca: self.ca.clone(),
        }
    }
}

fn default_store_url() -> String {
    DEFAULT_STORE_URL.to_owned()
}

impl CollectorConfig {
    /// Parses and checks the text of a configuration file.
    pub fn parse(text: &str, path: &Path) -> Result<Self, CollectorError> {
        let config: CollectorConfig = toml::from_str(text).context(ParseConfigSnafu { path })?;
        config.validate()?;
        Ok(config)
    }

    /// Reads, parses and checks a configuration file. It reads no secret.
    pub fn load(path: &Path) -> Result<Self, CollectorError> {
        let text = std::fs::read_to_string(path).context(ReadConfigSnafu { path })?;
        Self::parse(&text, path)
    }

    /// What a dial asks of a node.
    pub fn stated_nodes(&self) -> Result<StatedNodes, CollectorError> {
        let section = &self.node_addresses;
        let allowed = (section.allowed_cidrs.iter())
            .map(|text| {
                text.parse().map_err(|_| {
                    InvalidConfigSnafu {
                        reason: format!("node_addresses.allowed_cidrs: {text:?} is not a CIDR"),
                    }
                    .build()
                })
            })
            .collect::<Result<_, _>>()?;
        let store = std::iter::once(self.store_url.as_str());
        let rule = AddressRule::beside(store, section.require_tls, allowed);
        Ok(StatedNodes::new(Arc::new(rule), section.require_name))
    }

    /// Checks the whole configuration.
    pub fn validate(&self) -> Result<(), CollectorError> {
        self.collector.validate()?;
        self.stated_nodes()?;
        self.origin.validate().context(OriginSnafu)?;
        let stated = self.store_transport.as_deref().map(str::parse).transpose();
        stated
            .and_then(|stated| DialMode::of(&self.store_url, stated, self.tls.is_some()))
            .map_err(|error| {
                InvalidConfigSnafu {
                    reason: format!("the control store: {error}"),
                }
                .build()
            })?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
