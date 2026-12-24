//! The connections to owners. For a cleartext owner, one of 8 HTTP/1.1 client pools picked by the
//! owner's origin (at most 64 idle connections to an owner, each at most 30 s); for a TLS owner, one
//! of 8 pooled HTTP/2 clients over mutual TLS picked by owner and sandbox, an upgrade being an
//! extended CONNECT stream. Every connection sets `TCP_NODELAY`, and opens only where the operator's
//! [`AddressRule`] admits the owner: each stated its address itself.

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_tls::{
    AddressRule, ConnectorSettings, GuardedConnector, HOP_HEAD_BYTES, HOP_HEADERS, HopIdentity,
    PeerGuard, PooledConnector, StatedNodes,
};
use http::{Request, Response};
use hyper::body::Incoming;
use hyper_util::client::legacy::Client;
use hyper_util::rt::{TokioExecutor, TokioTimer};

use crate::body::LentBody;
use crate::metrics::count_cut;

/// The client pools of each transport.
pub const POOLS: usize = 8;

/// Idle connections kept to one cleartext owner.
pub const IDLE_PER_OWNER: usize = 64;

/// How long an idle connection to a cleartext owner is kept.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a connection to a cleartext owner is quiet before the kernel probes it.
pub const KEEPALIVE_IDLE: Duration = Duration::from_secs(15);

/// The time between two probes of a quiet connection.
pub const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);

/// The probes without an answer that end a connection.
pub const KEEPALIVE_PROBES: u32 = 3;

/// How one send ended.
#[derive(Debug)]
pub enum Sent {
    /// The owner answered with this head.
    Answered(Response<Incoming>),
    /// No connection opened: nothing was sent.
    NeverConnected {
        /// What the client said.
        reason: String,
        /// Whether a connection was tried and failed. Requests to a TLS owner share one
        /// connection, and its dial belongs to the request that came first: when that client
        /// leaves, the others lose the dial, which says nothing about the owner.
        dialed: bool,
    },
    /// The request went, and no answer came.
    Failed(String),
}

/// The pools of connections to owners.
pub struct OwnerClients {
    cleartext: Vec<Client<GuardedConnector, LentBody>>,
    tls: Option<Vec<PooledConnector<LentBody>>>,
    hasher: ahash::RandomState,
}

impl std::fmt::Debug for OwnerClients {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnerClients")
            .field("cleartext", &self.cleartext.len())
            .field("tls", &self.tls.as_ref().map(Vec::len))
            .finish()
    }
}

/// A send this process cannot even try; another try at the same owner cannot help.
fn refused_here(reason: &str) -> Sent {
    Sent::NeverConnected {
        reason: reason.to_owned(),
        dialed: true,
    }
}

/// Whether the TLS connector's own error is behind `error`: its dial ran and failed.
fn caused_by_dial(error: &(dyn std::error::Error + 'static)) -> bool {
    std::iter::successors(error.source(), |cause| cause.source())
        .any(|cause| cause.is::<agentrun_tls::Error>())
}

impl OwnerClients {
    /// Pools whose connections open within `connect_timeout`, to owners where `addresses` admits
    /// them; a TLS owner needs `identity`.
    pub fn new(
        identity: Option<HopIdentity>,
        connect_timeout: Duration,
        addresses: AddressRule,
    ) -> Self {
        let addresses = Arc::new(addresses);
        // The table of the nodes gives their tags, not the IDs that their certificates name.
        let guard: Arc<dyn PeerGuard> = Arc::new(StatedNodes::new(Arc::clone(&addresses), false));
        let cleartext = (0..POOLS)
            .map(|_| {
                let connector = GuardedConnector::new(Arc::clone(&addresses), |connector| {
                    connector.set_nodelay(true);
                    connector.set_connect_timeout(Some(connect_timeout));
                    // Finds a dead node under a silent tunnel. No bound on unacknowledged data
                    // (`TCP_USER_TIMEOUT`): it would also end an upload to a living guest that
                    // pauses.
                    connector.set_keepalive(Some(KEEPALIVE_IDLE));
                    connector.set_keepalive_interval(Some(KEEPALIVE_INTERVAL));
                    connector.set_keepalive_retries(Some(KEEPALIVE_PROBES));
                });
                Client::builder(TokioExecutor::new())
                    .timer(TokioTimer::new())
                    .pool_timer(TokioTimer::new())
                    .pool_max_idle_per_host(IDLE_PER_OWNER)
                    .pool_idle_timeout(IDLE_TIMEOUT)
                    .http1_max_headers(HOP_HEADERS)
                    .http1_max_buf_size(HOP_HEAD_BYTES as usize)
                    .build(connector)
            })
            .collect();
        let tls = identity.map(|identity| {
            (0..POOLS)
                .map(|_| {
                    PooledConnector::guarded(
                        identity.clone(),
                        ConnectorSettings {
                            connect_timeout,
                            dial_timeout: connect_timeout,
                            shared: true,
                            ..ConnectorSettings::default()
                        },
                        Some(Arc::clone(&guard)),
                    )
                })
                .collect()
        });
        OwnerClients {
            cleartext,
            tls,
            hasher: ahash::RandomState::new(),
        }
    }

    fn pick(&self, key: impl std::hash::Hash) -> usize {
        usize::try_from(self.hasher.hash_one(key) % POOLS as u64).unwrap_or(0)
    }

    /// Whether `origin` is a TLS owner.
    pub fn is_tls(origin: &str) -> bool {
        origin.starts_with("https://")
    }

    /// Sends `request` (its URI absolute, at `origin`) for `sandbox`.
    pub async fn send(
        &self,
        origin: &str,
        sandbox: &SandboxId,
        request: Request<LentBody>,
    ) -> Sent {
        let result = if Self::is_tls(origin) {
            let Some(pools) = &self.tls else {
                return refused_here("a TLS owner needs a transport identity");
            };
            let Some(pool) = pools.get(self.pick((origin, sandbox))) else {
                return refused_here("no pool");
            };
            pool.request(request).await
        } else {
            let Some(pool) = self.cleartext.get(self.pick(origin)) else {
                return refused_here("no pool");
            };
            pool.request(request).await
        };
        match result {
            Ok(response) => Sent::Answered(response),
            Err(error) if error.is_connect() => Sent::NeverConnected {
                // A cleartext connection carries one request, so its dial is this request's own.
                dialed: !Self::is_tls(origin) || caused_by_dial(&error),
                reason: error.to_string(),
            },
            Err(error) => {
                if Self::is_tls(origin) {
                    count_cut(&error);
                }
                Sent::Failed(error.to_string())
            }
        }
    }
}

#[cfg(test)]
#[path = "owner_client.test.rs"]
mod tests;
