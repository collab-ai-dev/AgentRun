//! The API server routes the admin worker calls: the warm controller's warm-stock routes (its own
//! token) and the migrator's routes (handoff advance, migrations, replica restores, when each
//! server heard a node), behind a trait so each job's decisions are tested against a fake ([`HttpApiServers`] in production).
//!
//! The worker knows at most 16 API servers. A call starts at the next one in turn, or, where it is
//! pinned, at the one its pin names; one that gets no answer goes on to the next until each was
//! asked once or its time is over. A refusal is an answer.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_internal_api::models::{
    MigrationRequest, MigrationView, NodeContactQuery, NodesHeard, WarmCreateRequest, WarmCreated,
    WarmResolution, WarmResolveRequest, WarmStockKillRequest, WarmStockKilled, WarmStockList,
    WarmStockListRequest,
};
use agentrun_internal_api::path::InternalPath;
use agentrun_secret_file::Token;
use bytes::Bytes;
use http::Method;
use http::header::HeaderName;

use crate::error::{CallError, CallResult};
use crate::http::{Call, HttpClient, Raw, decode, encode};
use crate::join::join_limited;

/// The most API servers a worker uses.
pub const MAX_API_SERVERS: usize = 16;

/// The header that carries a mutation's idempotency key.
pub const IDEMPOTENCY_KEY: &str = "idempotency-key";

/// The warm controller's routes.
pub trait WarmApi: Send + Sync + 'static {
    /// Resolves a profile's source to the key its stock is built for. Questions with one `pin`
    /// go to one API server while it answers.
    fn resolve(
        &self,
        request: &WarmResolveRequest,
        pin: u64,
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

    /// Asks every API server at once how long ago it heard each of `nodes`, for at most `within`:
    /// one answer for each server.
    fn heard(
        &self,
        nodes: &NodeContactQuery,
        within: Duration,
    ) -> impl Future<Output = Vec<CallResult<NodesHeard>>> + Send;
}

/// Calls to a rotating set of API servers with one role's token.
#[derive(Clone)]
pub struct HttpApiServers {
    client: HttpClient,
    bases: Arc<Vec<String>>,
    next: Arc<AtomicUsize>,
    token: Token,
    timeout: Duration,
    /// The deadline of a call that waits on virtual machines (a warm create, a kill).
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
        let start = self.next.fetch_add(1, Ordering::Relaxed);
        self.send_within(what, method, path, body, headers, self.timeout, start)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn send_within(
        &self,
        what: &'static str,
        method: Method,
        path: &InternalPath,
        body: Option<Bytes>,
        headers: Vec<(HeaderName, String)>,
        timeout: Duration,
        start: usize,
    ) -> CallResult<Raw> {
        let servers = self.bases.len();
        let until = tokio::time::Instant::now() + timeout;
        let mut last = None;
        for i in 0..servers {
            let timeout = until.saturating_duration_since(tokio::time::Instant::now());
            if timeout.is_zero() {
                break;
            }
            let base = &self.bases[(start % servers + i) % servers];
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
        Err(last.unwrap_or_else(|| CallError::transport(what, "no API server is configured")))
    }

    async fn post<T, B>(
        &self,
        what: &'static str,
        path: &'static str,
        body: &B,
        timeout: Duration,
        pin: Option<u64>,
    ) -> CallResult<T>
    where
        T: agentrun_internal_api::validate::Validated + serde::de::DeserializeOwned,
        B: serde::Serialize,
    {
        let body = encode(what, body)?;
        let path = InternalPath::new(path);
        let start = match pin {
            Some(pin) => usize::try_from(pin % self.bases.len().max(1) as u64).unwrap_or(0),
            None => self.next.fetch_add(1, Ordering::Relaxed),
        };
        let headers = Vec::new();
        let raw = self
            .send_within(
                what,
                Method::POST,
                &path,
                Some(body),
                headers,
                timeout,
                start,
            )
            .await?;
        decode(what, &raw)
    }
}

impl WarmApi for HttpApiServers {
    async fn resolve(&self, request: &WarmResolveRequest, pin: u64) -> CallResult<WarmResolution> {
        let path = "/internal/v1/warm-stock:resolve";
        self.post(
            "resolve a warm source",
            path,
            request,
            self.timeout,
            Some(pin),
        )
        .await
    }

    async fn create(&self, request: &WarmCreateRequest) -> CallResult<WarmCreated> {
        let path = "/internal/v1/warm-stock:create";
        self.post("create warm stock", path, request, self.start_timeout, None)
            .await
    }

    async fn list(&self, request: &WarmStockListRequest) -> CallResult<WarmStockList> {
        let path = "/internal/v1/warm-stock:list";
        self.post("list warm stock", path, request, self.timeout, None)
            .await
    }

    async fn kill(&self, request: &WarmStockKillRequest) -> CallResult<WarmStockKilled> {
        let path = "/internal/v1/warm-stock:kill";
        // A kill waits until its virtual machines ended.
        self.post("kill warm stock", path, request, self.start_timeout, None)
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

    async fn heard(
        &self,
        nodes: &NodeContactQuery,
        within: Duration,
    ) -> Vec<CallResult<NodesHeard>> {
        let what = "ask who heard a node";
        let path = InternalPath::new("/internal/v1/nodes:heard");
        let Ok(body) = encode(what, nodes) else {
            return Vec::new();
        };
        let ask = |base: &String| {
            let url = path.at(base);
            let body = Some(body.clone());
            async move {
                let call = Call {
                    what,
                    method: Method::POST,
                    url,
                    token: self.token.get(),
                    body,
                    headers: Vec::new(),
                    timeout: within,
                };
                decode(what, &self.client.call(call).await?)
            }
        };
        join_limited(self.bases.iter().map(ask), MAX_API_SERVERS).await
    }
}
