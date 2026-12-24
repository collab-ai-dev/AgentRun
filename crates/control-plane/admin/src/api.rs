//! The API server routes the admin worker calls: the warm controller's warm-stock routes (its own
//! token) and the migrator's routes (handoff advance, migrations, replica restores), behind a
//! trait so each job's decisions are tested against a fake ([`HttpApiServers`] in production).
//!
//! The worker knows at most 16 API servers; calls rotate over them, and a call that finds one
//! unreachable tries the next before it fails.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_internal_api::models::{
    MigrationRequest, MigrationView, WarmCreateRequest, WarmCreated, WarmResolution,
    WarmResolveRequest, WarmStockKillRequest, WarmStockKilled, WarmStockList, WarmStockListRequest,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_secret_file::Token;
use bytes::Bytes;
use http::Method;
use http::header::HeaderName;

use crate::error::{CallError, CallResult};
use crate::http::{Call, HttpClient, Raw, decode, encode};

/// The most API servers a worker uses.
pub const MAX_API_SERVERS: usize = 16;

/// The header that carries a mutation's idempotency key.
pub const IDEMPOTENCY_KEY: &str = "idempotency-key";

/// The warm controller's routes.
pub trait WarmApi: Send + Sync + 'static {
    /// Resolves a profile's source to the key its stock is built for.
    fn resolve(
        &self,
        request: &WarmResolveRequest,
    ) -> impl Future<Output = CallResult<WarmResolution>> + Send;

    /// Creates one warm sandbox.
    fn create(
        &self,
        request: &WarmCreateRequest,
    ) -> impl Future<Output = CallResult<WarmCreated>> + Send;

    /// Lists a tenant's idle stock of a key across the nodes that hold it.
    fn list(
        &self,
        request: &WarmStockListRequest,
    ) -> impl Future<Output = CallResult<WarmStockList>> + Send;

    /// Kills named idle stock.
    fn kill(
        &self,
        request: &WarmStockKillRequest,
    ) -> impl Future<Output = CallResult<WarmStockKilled>> + Send;
}

/// The migrator's routes.
pub trait MigratorApi: Send + Sync + 'static {
    /// Does the next step of a committed handoff now.
    fn advance(
        &self,
        migration_id: agentrun_identity::Uuid,
    ) -> impl Future<Output = CallResult<MigrationView>> + Send;

    /// Starts a migration under an idempotency key.
    fn migrate(
        &self,
        request: &MigrationRequest,
        idempotency_key: &str,
    ) -> impl Future<Output = CallResult<MigrationView>> + Send;

    /// Reads a migration.
    fn migration(
        &self,
        migration_id: agentrun_identity::Uuid,
    ) -> impl Future<Output = CallResult<MigrationView>> + Send;

    /// Restores a replicated sandbox whose owner's incarnation is withdrawn.
    fn recover(&self, sandbox_id: &str) -> impl Future<Output = CallResult<()>> + Send;
}

/// Calls to a rotating set of API servers with one role's token.
#[derive(Clone)]
pub struct HttpApiServers {
    client: HttpClient,
    bases: Arc<Vec<String>>,
    next: Arc<AtomicUsize>,
    token: Token,
    timeout: Duration,
    /// The deadline of a call that waits on a VM start (a warm create).
    start_timeout: Duration,
}

impl std::fmt::Debug for HttpApiServers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpApiServers")
            .field("bases", &self.bases)
            .finish_non_exhaustive()
    }
}

impl HttpApiServers {
    /// The API servers at `bases` (the first 16), called with `token`.
    pub fn new(client: HttpClient, bases: &[String], token: Token, timeout: Duration) -> Self {
        let bases = bases
            .iter()
            .take(MAX_API_SERVERS)
            .map(|b| b.trim_end_matches('/').to_owned())
            .collect();
        HttpApiServers {
            client,
            bases: Arc::new(bases),
            next: Arc::new(AtomicUsize::new(0)),
            token,
            timeout,
            start_timeout: timeout,
        }
    }

    /// The same servers, waiting `timeout` on a call that waits on a VM start.
    pub fn with_start_timeout(mut self, timeout: Duration) -> Self {
        self.start_timeout = timeout;
        self
    }

    async fn send(
        &self,
        what: &'static str,
        method: Method,
        path: &InternalPath,
        body: Option<Bytes>,
        headers: Vec<(HeaderName, String)>,
    ) -> CallResult<Raw> {
        self.send_within(what, method, path, body, headers, self.timeout)
            .await
    }

    async fn send_within(
        &self,
        what: &'static str,
        method: Method,
        path: &InternalPath,
        body: Option<Bytes>,
        headers: Vec<(HeaderName, String)>,
        timeout: Duration,
    ) -> CallResult<Raw> {
        if self.bases.is_empty() {
            return Err(CallError::transport(what, "no API server is configured"));
        }
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        let mut last = None;
        // One more server after an unreachable one; a refusal is an answer.
        for i in 0..self.bases.len().min(2) {
            let base = &self.bases[(start + i) % self.bases.len()];
            let call = Call {
                what,
                method: method.clone(),
                url: path.at(base),
                token: self.token.get(),
                body: body.clone(),
                headers: headers.clone(),
                timeout,
            };
            match self.client.call(call).await {
                Ok(raw) => return Ok(raw),
                Err(e) if e.answered() => return Err(e),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| CallError::transport(what, "no API server answered")))
    }

    async fn json<T, B>(
        &self,
        what: &'static str,
        method: Method,
        path: &InternalPath,
        body: &B,
    ) -> CallResult<T>
    where
        T: agentrun_internal_api::validate::Validated + serde::de::DeserializeOwned,
        B: serde::Serialize,
    {
        let body = encode(what, body)?;
        let raw = self
            .send(what, method, path, Some(body), Vec::new())
            .await?;
        decode(what, &raw)
    }
}

impl WarmApi for HttpApiServers {
    async fn resolve(&self, request: &WarmResolveRequest) -> CallResult<WarmResolution> {
        self.json(
            "resolve a warm source",
            Method::POST,
            &InternalPath::new("/internal/v1/warm-stock:resolve"),
            request,
        )
        .await
    }

    async fn create(&self, request: &WarmCreateRequest) -> CallResult<WarmCreated> {
        let what = "create warm stock";
        let body = encode(what, request)?;
        let raw = self
            .send_within(
                what,
                Method::POST,
                &InternalPath::new("/internal/v1/warm-stock:create"),
                Some(body),
                Vec::new(),
                self.start_timeout,
            )
            .await?;
        decode(what, &raw)
    }

    async fn list(&self, request: &WarmStockListRequest) -> CallResult<WarmStockList> {
        self.json(
            "list warm stock",
            Method::POST,
            &InternalPath::new("/internal/v1/warm-stock:list"),
            request,
        )
        .await
    }

    async fn kill(&self, request: &WarmStockKillRequest) -> CallResult<WarmStockKilled> {
        self.json(
            "kill warm stock",
            Method::POST,
            &InternalPath::new("/internal/v1/warm-stock:kill"),
            request,
        )
        .await
    }
}

impl MigratorApi for HttpApiServers {
    async fn advance(&self, migration_id: agentrun_identity::Uuid) -> CallResult<MigrationView> {
        let what = "advance a migration";
        let path = InternalPath::new("/internal/v1/migrations")
            .segment(migration_id)
            .verb("advance");
        let raw = self
            .send(what, Method::POST, &path, None, Vec::new())
            .await?;
        decode(what, &raw)
    }

    async fn migrate(
        &self,
        request: &MigrationRequest,
        idempotency_key: &str,
    ) -> CallResult<MigrationView> {
        let what = "start a migration";
        let body = encode(what, request)?;
        let headers = vec![(
            HeaderName::from_static(IDEMPOTENCY_KEY),
            idempotency_key.to_owned(),
        )];
        let raw = self
            .send(
                what,
                Method::POST,
                &InternalPath::new("/internal/v1/migrations"),
                Some(body),
                headers,
            )
            .await?;
        decode(what, &raw)
    }

    async fn migration(&self, migration_id: agentrun_identity::Uuid) -> CallResult<MigrationView> {
        let what = "read a migration";
        let path = InternalPath::new("/internal/v1/migrations").segment(migration_id);
        let raw = self
            .send(what, Method::GET, &path, None, Vec::new())
            .await?;
        decode(what, &raw)
    }

    async fn recover(&self, sandbox_id: &str) -> CallResult<()> {
        let path = InternalPath::new("/internal/v1/sandboxes")
            .segment(sandbox_id)
            .verb("recover");
        self.send("recover a sandbox", Method::POST, &path, None, Vec::new())
            .await
            .map(|_| ())
    }
}
