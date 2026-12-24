//! The production composition: HTTP clients over the process's pools, fact streams over its
//! mutual-TLS pool, and the derived state in Redis (or in memory without a URL).

use std::path::PathBuf;
use std::sync::Arc;

use agentrun_cp_derived::redis::RedisBackend;
use agentrun_cp_derived::{AnyBackend, DeadlineMirror, DerivedConfig, MemoryBackend, QuotaCounter};
use agentrun_identity::ProcessEpoch;
use agentrun_tls::{ConnectorSettings, DialMode, HopIdentity, IdentityFiles, PooledConnector};

use crate::api::HttpApiServers;
use crate::clock::{Clock, SystemClock};
use crate::config::{Flags, Settings, Tokens};
use crate::context::{Context, Ports};
use crate::directory::DirectoryReader;
use crate::error::{ConfigSnafu, DerivedSnafu, Result};
use crate::facts::stream::StreamFacts;
use crate::http::HttpClient;
use crate::metrics::METRICS;
use crate::nodes::HttpNodes;
use crate::registry::RegistryFeed;
use crate::store::HttpStore;
use crate::tenure::Tenure;
use snafu::IntoError;

/// The production clients.
#[derive(Debug)]
pub struct Production;

impl Ports for Production {
    type Store = HttpStore;
    type Nodes = HttpNodes;
    type Warm = HttpApiServers;
    type Migrator = HttpApiServers;
    type Facts = StreamFacts;
    type Quota = QuotaCounter<AnyBackend>;
    type Derived = AnyBackend;
}

/// The transport identity of the flags' files.
pub fn identity(flags: &Flags) -> Result<Option<HopIdentity>> {
    match (&flags.tls_cert, &flags.tls_key, &flags.tls_ca) {
        (None, None, None) => Ok(None),
        (Some(cert), Some(key), Some(ca)) => {
            let files = IdentityFiles {
                certificate: cert.clone(),
                key: key.clone(),
                ca: ca.clone(),
            };
            HopIdentity::load(&files).map(Some).map_err(|e| {
                ConfigSnafu {
                    reason: format!("the TLS identity does not load: {e}"),
                }
                .build()
            })
        }
        _ => ConfigSnafu {
            reason: "--tls-cert, --tls-key and --tls-ca go together".to_owned(),
        }
        .fail(),
    }
}

/// Checks the flags without starting anything. It reads no file.
pub fn check(flags: &Flags) -> Result<Settings> {
    let settings = Settings::from_flags(flags)?;
    let mut derived = DerivedConfig::admin_worker(flags.redis_key_prefix.clone());
    derived.deadline_ms = flags.redis_deadline_ms;
    derived
        .validate()
        .map_err(|source| DerivedSnafu.into_error(source))?;
    let store = std::iter::once((&flags.store_url, flags.store_transport));
    let api_servers = flags.api_server_url.iter();
    for (url, stated) in store.chain(api_servers.map(|url| (url, flags.api_server_transport))) {
        if let Err(error) = DialMode::of(url, stated, flags.tls_cert.is_some()) {
            let reason = error.to_string();
            return ConfigSnafu { reason }.fail();
        }
    }
    if let Some(file) = &flags.metrics_file
        && !file.is_absolute()
    {
        return ConfigSnafu {
            reason: "--metrics-file is an absolute path".to_owned(),
        }
        .fail();
    }
    Ok(settings)
}

/// Reads every file that a start reads, so that what would fail a start fails before the running
/// worker is stopped.
pub fn check_files(flags: &Flags) -> Result<()> {
    Tokens::read(flags)?;
    identity(flags).map(drop)
}

/// The composed worker's context.
pub fn build(
    flags: &Flags,
    tokens: Tokens,
    epoch: ProcessEpoch,
) -> Result<Arc<Context<Production>>> {
    let settings = check(flags)?;
    let identity = identity(flags)?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let client = HttpClient::new(identity.clone());
    let store = HttpStore::new(
        client.clone(),
        &flags.store_url,
        tokens.store.clone(),
        settings.call_timeout,
    );
    let nodes = HttpNodes::new(
        client.clone(),
        tokens.node_control.clone(),
        settings.call_timeout,
        settings.start_timeout,
    );
    let warm = match (&tokens.warm_controller, flags.api_server_url.is_empty()) {
        // The controller judges the stock by the fact streams, and there are none without it.
        _ if identity.is_none() => {
            tracing::warn!("no TLS identity: no node is heard, and no warm stock is built");
            None
        }
        (Some(token), false) => Some(
            HttpApiServers::new(
                client.clone(),
                &flags.api_server_url,
                token.clone(),
                settings.call_timeout,
            )
            .with_start_timeout(settings.start_timeout),
        ),
        _ => {
            tracing::warn!("no API server URL or warm controller token: no warm stock is built");
            None
        }
    };
    let migrator = match (&tokens.migrator, flags.api_server_url.is_empty()) {
        (Some(token), false) => Some(HttpApiServers::new(
            client,
            &flags.api_server_url,
            token.clone(),
            settings.call_timeout,
        )),
        _ => {
            tracing::warn!(
                "no API server URL or migrator token: the handoff round, the evacuation sweep and replica restores do not run"
            );
            None
        }
    };
    if tokens.toolkit_seal.load().is_empty() {
        tracing::info!(
            "no toolkit seal key: a toolkit build whose send failed waits for its caller's retry"
        );
    }
    let pool = identity
        .map(|id| PooledConnector::<tonic::body::Body>::new(id, ConnectorSettings::default()));
    let facts = StreamFacts::new(
        pool,
        tokens.node_control.clone(),
        consumer_id(&settings.worker_id),
        Arc::clone(&clock),
    );
    let mut derived = DerivedConfig::admin_worker(flags.redis_key_prefix.clone());
    derived.deadline_ms = flags.redis_deadline_ms;
    let backend = match &flags.redis_url {
        Some(url) => AnyBackend::Redis(
            RedisBackend::connect_in_background(url, &derived)
                .map_err(|source| DerivedSnafu.into_error(source))?,
        ),
        None => AnyBackend::Memory(MemoryBackend::new(clock.now_ms())),
    };
    let backend = Arc::new(backend);
    let quota = QuotaCounter::new(Arc::clone(&backend), derived.clone())
        .map_err(|source| DerivedSnafu.into_error(source))?;
    let deadlines = DeadlineMirror::new(Arc::clone(&backend), derived.clone());
    let directory = DirectoryReader::new(backend, derived);
    let tenure = Tenure::new(
        settings.cell_id.clone(),
        format!("{}/{}", settings.worker_id, epoch),
        settings.lease_ttl,
        Arc::clone(&clock),
    );
    Ok(Arc::new(Context {
        registry: RegistryFeed::default(),
        quota,
        settings,
        store,
        nodes,
        warm,
        migrator,
        facts,
        deadlines,
        directory,
        clock,
        tenure,
        metrics: &METRICS,
        toolkit_seal: Arc::clone(&tokens.toolkit_seal),
    }))
}

/// The fact streams' consumer ID: the worker's name in `[a-z0-9._-]`, at most 64 bytes.
pub fn consumer_id(worker_id: &str) -> String {
    let mut id: String = worker_id
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .take(64)
        .collect();
    if id.is_empty() {
        id.push_str("admin");
    }
    id
}

/// The exit snapshot's settings, when the flags ask one.
pub fn export_settings(flags: &Flags) -> Option<agentrun_metrics::ExportSettings> {
    if flags.metrics_exit_file.is_none() && flags.metrics_file.is_none() {
        return None;
    }
    let exit_file = flags
        .metrics_exit_file
        .clone()
        .unwrap_or_else(|| PathBuf::from("/run/agentrun-admin/metrics.prom"));
    Some(agentrun_metrics::ExportSettings {
        exit_snapshot: flags.metrics_exit_file.is_some(),
        exit_file,
        periodic: flags
            .metrics_file
            .clone()
            .map(|file| agentrun_metrics::PeriodicExport {
                interval_secs: flags.metrics_file_interval_secs,
                file,
            }),
    })
}

#[cfg(test)]
#[path = "production.test.rs"]
mod tests;
