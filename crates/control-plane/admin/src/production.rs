//! The production composition: HTTP clients over the process's pools, fact streams over its
//! mutual-TLS pool, and the derived state in Redis (or in memory without a URL).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_derived::backend::DeadlineWrite;
use agentrun_cp_derived::redis::RedisBackend;
use agentrun_cp_derived::{
    Answer, DeadlineMirror, DerivedBackend, DerivedConfig, Entry, MemoryBackend, QuotaCounter,
    Version,
};
use agentrun_identity::ProcessEpoch;
use agentrun_tls::{ConnectorSettings, HopIdentity, IdentityFiles, PooledConnector};

use crate::api::HttpApiServers;
use crate::clock::{Clock, SystemClock};
use crate::config::{Flags, Settings, Tokens};
use crate::context::{Context, Ports};
use crate::error::{ConfigSnafu, DerivedSnafu, Result};
use crate::facts::stream::StreamFacts;
use crate::http::HttpClient;
use crate::metrics::METRICS;
use crate::nodes::HttpNodes;
use crate::store::HttpStore;
use crate::tenure::Tenure;
use snafu::IntoError;

/// The derived state's backend: Redis, or this process's memory.
#[derive(Clone, Debug)]
pub enum Backend {
    /// Redis, connected in the background.
    Redis(Arc<RedisBackend>),
    /// This process's memory.
    Memory(MemoryBackend),
}

impl DerivedBackend for Backend {
    async fn publish(
        &self,
        key: &str,
        entry: &Entry,
        ttl_secs: u64,
    ) -> agentrun_cp_derived::Result<Answer> {
        match self {
            Backend::Redis(r) => r.publish(key, entry, ttl_secs).await,
            Backend::Memory(m) => m.publish(key, entry, ttl_secs).await,
        }
    }

    async fn remove(&self, key: &str, version: &Version) -> agentrun_cp_derived::Result<Answer> {
        match self {
            Backend::Redis(r) => r.remove(key, version).await,
            Backend::Memory(m) => m.remove(key, version).await,
        }
    }

    async fn read(
        &self,
        key: &str,
        sandbox_id: &str,
    ) -> agentrun_cp_derived::Result<Option<Entry>> {
        match self {
            Backend::Redis(r) => r.read(key, sandbox_id).await,
            Backend::Memory(m) => m.read(key, sandbox_id).await,
        }
    }

    async fn write_deadlines(
        &self,
        key: &str,
        write: &DeadlineWrite,
    ) -> agentrun_cp_derived::Result<bool> {
        match self {
            Backend::Redis(r) => r.write_deadlines(key, write).await,
            Backend::Memory(m) => m.write_deadlines(key, write).await,
        }
    }

    async fn read_deadlines(
        &self,
        key: &str,
    ) -> agentrun_cp_derived::Result<Vec<(String, String)>> {
        match self {
            Backend::Redis(r) => r.read_deadlines(key).await,
            Backend::Memory(m) => m.read_deadlines(key).await,
        }
    }

    async fn quota_acquire(
        &self,
        key: &str,
        ceiling: u64,
    ) -> agentrun_cp_derived::Result<Option<u64>> {
        match self {
            Backend::Redis(r) => r.quota_acquire(key, ceiling).await,
            Backend::Memory(m) => m.quota_acquire(key, ceiling).await,
        }
    }

    async fn quota_adjust(&self, key: &str, delta: i64) -> agentrun_cp_derived::Result<u64> {
        match self {
            Backend::Redis(r) => r.quota_adjust(key, delta).await,
            Backend::Memory(m) => m.quota_adjust(key, delta).await,
        }
    }

    async fn quota_reconcile(
        &self,
        key: &str,
        used: u64,
        fence: u64,
        lease_until_ms: i64,
        margin_ms: i64,
    ) -> agentrun_cp_derived::Result<bool> {
        match self {
            Backend::Redis(r) => {
                r.quota_reconcile(key, used, fence, lease_until_ms, margin_ms)
                    .await
            }
            Backend::Memory(m) => {
                m.quota_reconcile(key, used, fence, lease_until_ms, margin_ms)
                    .await
            }
        }
    }

    async fn now_ms(&self) -> agentrun_cp_derived::Result<i64> {
        match self {
            Backend::Redis(r) => r.now_ms().await,
            Backend::Memory(m) => m.now_ms().await,
        }
    }
}

/// The production clients.
#[derive(Debug)]
pub struct Production;

impl Ports for Production {
    type Store = HttpStore;
    type Nodes = HttpNodes;
    type Warm = HttpApiServers;
    type Migrator = HttpApiServers;
    type Facts = StreamFacts;
    type Quota = QuotaCounter<Backend>;
    type Derived = Backend;
}

fn identity(flags: &Flags) -> Result<Option<HopIdentity>> {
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

/// Checks the flags and the environment without starting anything.
pub fn check(flags: &Flags, tokens: &Tokens) -> Result<Settings> {
    let settings = Settings::from_flags(flags)?;
    let mut derived = DerivedConfig::admin_worker(flags.redis_key_prefix.clone());
    derived.deadline_ms = flags.redis_deadline_ms;
    derived
        .validate()
        .map_err(|source| DerivedSnafu.into_error(source))?;
    if !flags.store_url.starts_with("http://") && !flags.store_url.starts_with("https://") {
        return ConfigSnafu {
            reason: "--store-url is an http or https URL".to_owned(),
        }
        .fail();
    }
    if flags.store_url.starts_with("https://") && flags.tls_cert.is_none() {
        return ConfigSnafu {
            reason: "an https store needs --tls-cert, --tls-key and --tls-ca".to_owned(),
        }
        .fail();
    }
    if let Some(file) = &flags.metrics_file
        && !file.is_absolute()
    {
        return ConfigSnafu {
            reason: "--metrics-file is an absolute path".to_owned(),
        }
        .fail();
    }
    if tokens.store.is_empty() || tokens.node_control.is_empty() {
        return ConfigSnafu {
            reason: "the store and node control tokens are required".to_owned(),
        }
        .fail();
    }
    Ok(settings)
}

/// The composed worker's context.
pub fn build(
    flags: &Flags,
    tokens: Tokens,
    epoch: ProcessEpoch,
) -> Result<Arc<Context<Production>>> {
    let settings = check(flags, &tokens)?;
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
    if tokens.toolkit_seal.is_empty() {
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
        Some(url) => Backend::Redis(
            RedisBackend::connect_in_background(url, &derived)
                .map_err(|source| DerivedSnafu.into_error(source))?,
        ),
        None => Backend::Memory(MemoryBackend::new(clock.now_ms())),
    };
    let backend = Arc::new(backend);
    let quota = QuotaCounter::new(Arc::clone(&backend), derived.clone())
        .map_err(|source| DerivedSnafu.into_error(source))?;
    let deadlines = DeadlineMirror::new(backend, derived);
    let tenure = Tenure::new(
        settings.cell_id.clone(),
        format!("{}/{}", settings.worker_id, epoch),
        settings.lease_ttl,
        Arc::clone(&clock),
    );
    Ok(Arc::new(Context {
        quota,
        settings,
        store,
        nodes,
        warm,
        migrator,
        facts,
        deadlines,
        clock,
        tenure,
        metrics: &METRICS,
        toolkit_seal: tokens.toolkit_seal.clone(),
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

/// How long the worker waits for its loops to stop.
pub const STOP_GRACE: Duration = Duration::from_secs(10);

#[cfg(test)]
#[path = "production.test.rs"]
mod tests;
