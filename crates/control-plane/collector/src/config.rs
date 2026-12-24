//! The collector's configuration file: the store it calls, the collection settings (`[collector]`),
//! the origin it collects (`[origin]`), where it serves metrics (`[metrics]`) and its transport
//! identity (`[tls]`, needed for an `https` store or node). Every unknown key, value out of range
//! and incompatible combination is refused at start.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_internal_api::models::CondemnationMode;
use agentrun_origin::OriginConfig;
use agentrun_tls::IdentityFiles;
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
    /// The collection settings.
    #[serde(default)]
    pub collector: CollectionSettings,
    /// The origin this collector deletes from.
    pub origin: OriginConfig,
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
            call_timeout_secs: 10,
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
            // A device a guest reads from the origin is no claim yet: its node answers for the
            // files it holds only, and the delete would take the bytes from under the guest.
            return refuse(
                "collector.mode is \"dry_run\" or \"observe\": \"enforce\" is refused while a \
                 node's claims leave out what its running sandboxes read from the origin"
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

/// `[metrics]`: where the registry is served.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct MetricsSettings {
    /// The listener; the `--metrics-listen` flag overrides it.
    pub listen: SocketAddr,
}

impl Default for MetricsSettings {
    fn default() -> Self {
        MetricsSettings {
            listen: SocketAddr::from(([127, 0, 0, 1], 2673)),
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

    /// Checks the whole configuration.
    pub fn validate(&self) -> Result<(), CollectorError> {
        self.collector.validate()?;
        self.origin.validate().context(OriginSnafu)?;
        let scheme = self
            .store_url
            .split_once("://")
            .map(|(scheme, rest)| (scheme, rest.is_empty()));
        match scheme {
            Some(("http", false)) => {}
            Some(("https", false)) if self.tls.is_some() => {}
            Some(("https", false)) => {
                return InvalidConfigSnafu {
                    reason: "an https store_url needs [tls]".to_owned(),
                }
                .fail();
            }
            _ => {
                return InvalidConfigSnafu {
                    reason: format!("store_url {:?} is not an http or https URL", self.store_url),
                }
                .fail();
            }
        }
        if self.store_url.parse::<http::Uri>().is_err() {
            return InvalidConfigSnafu {
                reason: format!("store_url {:?} does not parse", self.store_url),
            }
            .fail();
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
