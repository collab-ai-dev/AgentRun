//! The `/metrics` listener: a process's registry served on its own address, with the health routes
//! of a process that has no other place for them.

use std::fmt;
use std::future::Future;
use std::net::SocketAddr;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentrun_http_server::{ServeBounds, Stop};
use agentrun_metrics::{Registry, TextEncoder};
use axum::Router;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CONTENT_TYPE, WWW_AUTHENTICATE};
use http::{HeaderMap, StatusCode};
use snafu::ResultExt;
use tokio::net::TcpListener;

use crate::access::{Gate, MetricsAccess};
use crate::error::{BindSnafu, Error};

/// A scraper keeps its connection between two scrapes, a probe opens one each time.
const BOUNDS: ServeBounds = ServeBounds {
    connections: 64,
    head: Duration::from_secs(10),
    head_bytes: 16 * 1024,
    idle: Duration::from_secs(120),
    stuck: Duration::from_secs(30),
};

/// How long the scrapes in progress may take after the listener was told to stop.
const STOP: Duration = Duration::from_secs(5);

/// Where a process serves its metrics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetricsAddress {
    /// A TCP address, a loopback one by default.
    Tcp(SocketAddr),
    /// A private Unix socket (mode 0600), beside a worker's management socket.
    #[cfg(unix)]
    Unix(PathBuf),
}

impl fmt::Display for MetricsAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MetricsAddress::Tcp(address) => write!(f, "{address}"),
            #[cfg(unix)]
            MetricsAddress::Unix(path) => write!(f, "unix:{}", path.display()),
        }
    }
}

enum Socket {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(tokio::net::UnixListener),
}

/// A listener that serves `GET /metrics` for one registry, and the routes that its process adds.
pub struct MetricsListener {
    socket: Socket,
    address: MetricsAddress,
    registry: &'static Registry,
    gate: Option<Arc<Gate>>,
    extra: Router,
}

impl MetricsListener {
    /// Binds `address` for the callers of `access`, which is refused first where it leaves a TCP
    /// listener open by omission. A Unix socket replaces a stale socket at its path (never another
    /// kind of file) and is private to the process's user, whatever `access` says.
    pub async fn bind(
        address: MetricsAddress,
        access: &MetricsAccess,
        registry: &'static Registry,
    ) -> Result<Self, Error> {
        match address {
            MetricsAddress::Tcp(requested) => {
                access.check(requested)?;
                let gate = access.gate()?.map(Arc::new);
                let listener = TcpListener::bind(requested).await.context(BindSnafu {
                    address: requested.to_string(),
                })?;
                let bound = listener.local_addr().context(BindSnafu {
                    address: requested.to_string(),
                })?;
                Ok(Self {
                    socket: Socket::Tcp(listener),
                    address: MetricsAddress::Tcp(bound),
                    registry,
                    gate,
                    extra: Router::new(),
                })
            }
            #[cfg(unix)]
            MetricsAddress::Unix(path) => {
                let listener = unix::bind_private(&path)?;
                Ok(Self {
                    socket: Socket::Unix(listener),
                    address: MetricsAddress::Unix(path),
                    registry,
                    gate: None,
                    extra: Router::new(),
                })
            }
        }
    }

    /// Serves on a TCP listener that is already bound: one the service manager kept for the
    /// process across a restart, or one a predecessor handed to it. `access` is checked as at a
    /// bind. Called on the runtime that serves it.
    pub fn from_tcp(
        listener: std::net::TcpListener,
        access: &MetricsAccess,
        registry: &'static Registry,
    ) -> Result<Self, Error> {
        let adopt = |listener: std::net::TcpListener| -> std::io::Result<_> {
            let bound = listener.local_addr()?;
            listener.set_nonblocking(true)?;
            Ok((TcpListener::from_std(listener)?, bound))
        };
        let (listener, bound) = adopt(listener).context(BindSnafu {
            address: "a kept listener",
        })?;
        access.check(bound)?;
        Ok(Self {
            socket: Socket::Tcp(listener),
            address: MetricsAddress::Tcp(bound),
            registry,
            gate: access.gate()?.map(Arc::new),
            extra: Router::new(),
        })
    }

    /// The listener with the routes of `extra` beside `/metrics`: the process's health.
    pub fn with_routes(mut self, extra: Router) -> Self {
        self.extra = extra;
        self
    }

    /// The address bound, with the port the system chose where port 0 was asked for.
    pub fn local_address(&self) -> &MetricsAddress {
        &self.address
    }

    /// Serves until `shutdown` completes, then lets the scrapes in progress finish for a while.
    pub async fn serve<F>(self, shutdown: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let metrics = match self.gate {
            Some(gate) => gated_router(self.registry, gate),
            None => metrics_router(self.registry),
        };
        let router = metrics.merge(self.extra);
        let stop = Stop::default();
        let stopping = {
            let stop = stop.clone();
            async move {
                shutdown.await;
                stop.finish.cancel();
                tokio::time::sleep(STOP).await;
                stop.cut.cancel();
                // The server ends once its connections did.
                std::future::pending::<()>().await;
            }
        };
        let serving = async {
            match self.socket {
                Socket::Tcp(listener) => {
                    agentrun_http_server::serve(listener, router, BOUNDS, stop, |_, _| {}).await;
                }
                #[cfg(unix)]
                Socket::Unix(listener) => {
                    agentrun_http_server::serve(listener, router, BOUNDS, stop, |_, _| {}).await;
                }
            }
        };
        tokio::select! {
            () = serving => {}
            () = stopping => {}
        }
    }
}

impl fmt::Debug for MetricsListener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MetricsListener")
            .field("address", &self.address)
            .field("asks_for_a_token", &self.gate.is_some())
            .field("registry", self.registry)
            .finish()
    }
}

/// `GET /metrics` for `registry`, to serve on a listener of the process's own (the control
/// process's control listener) or merge into its router.
pub fn metrics_router(registry: &'static Registry) -> Router {
    Router::new().route("/metrics", get(move || render_metrics(registry)))
}

/// `GET /metrics` for the callers that `gate` admits.
fn gated_router(registry: &'static Registry, gate: Arc<Gate>) -> Router {
    let scrape = move |headers: HeaderMap| {
        let gate = Arc::clone(&gate);
        async move {
            // The gate looks at its file, so it is asked where blocking is allowed.
            match tokio::task::spawn_blocking(move || gate.admits(&headers)).await {
                Ok(true) => render_metrics(registry).await,
                Ok(false) => {
                    (StatusCode::UNAUTHORIZED, [(WWW_AUTHENTICATE, "Bearer")]).into_response()
                }
                Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            }
        }
    };
    Router::new().route("/metrics", get(scrape))
}

/// The health routes of a process that serves nobody: `GET /livez` and `GET /readyz`, which answer
/// 503 with the reason while `live`, or `ready`, gives one.
pub fn health_router<L, R>(live: L, ready: R) -> Router
where
    L: Fn() -> Result<(), &'static str> + Clone + Send + Sync + 'static,
    R: Fn() -> Result<(), &'static str> + Clone + Send + Sync + 'static,
{
    let answer = |found: Result<(), &'static str>, well| match found {
        Ok(()) => (StatusCode::OK, well),
        Err(why) => (StatusCode::SERVICE_UNAVAILABLE, why),
    };
    Router::new()
        .route("/livez", get(move || async move { answer(live(), "live") }))
        .route(
            "/readyz",
            get(move || async move { answer(ready(), "ready") }),
        )
}

/// The answer to a scrape of `registry`: its text, rendered on a blocking thread so a large
/// registry never holds a runtime thread.
pub async fn render_metrics(registry: &'static Registry) -> Response {
    match tokio::task::spawn_blocking(move || TextEncoder::encode_to_string(registry)).await {
        Ok(text) => ([(CONTENT_TYPE, TextEncoder::CONTENT_TYPE)], text).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};
    use std::path::Path;

    use snafu::{ResultExt, ensure};
    use tokio::net::UnixListener;

    use crate::error::{
        BindSnafu, Error, NotASocketSnafu, RemoveStaleSocketSnafu, SocketPermissionsSnafu,
    };

    /// Binds a Unix socket at `path`, replacing a stale socket there, with mode 0600.
    pub(super) fn bind_private(path: &Path) -> Result<UnixListener, Error> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) => {
                ensure!(metadata.file_type().is_socket(), NotASocketSnafu { path });
                std::fs::remove_file(path).context(RemoveStaleSocketSnafu { path })?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).context(RemoveStaleSocketSnafu { path });
            }
        }
        let listener = UnixListener::bind(path).context(BindSnafu {
            address: format!("unix:{}", path.display()),
        })?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
            .context(SocketPermissionsSnafu { path })?;
        Ok(listener)
    }
}

#[cfg(test)]
#[path = "listener.test.rs"]
mod tests;
