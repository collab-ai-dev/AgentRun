//! The gateway's listener: the page's assets, and the WebSocket every session starts from, behind
//! the origin check and the admission bound.

use std::sync::Arc;
use std::time::Duration;

use agentrun_desktop_protocol::SOCKET_PATH;
use axum::Router;
use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{ORIGIN, RETRY_AFTER};
use http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::assets::Assets;
use crate::config::Settings;
use crate::connector::PortConnector;
use crate::metrics::{METRICS, REQUEST_LAYER};
use crate::refusal::Refusal;
use crate::session::{self, Context};

/// A gateway: its settings, its owner connector, its assets and its sessions' bound. It holds no
/// credential beyond what each browser brings, and no state shared with another replica.
pub struct Gateway<C> {
    settings: Settings,
    connector: C,
    assets: Assets,
    admission: Arc<Semaphore>,
    stopping: CancellationToken,
}

impl<C> std::fmt::Debug for Gateway<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gateway")
            .field("settings", &self.settings)
            .field("assets", &self.assets)
            .field("free", &self.admission.available_permits())
            .finish_non_exhaustive()
    }
}

impl<C: PortConnector> Gateway<C> {
    /// A gateway over loaded assets.
    pub fn new(settings: Settings, connector: C, assets: Assets) -> Arc<Self> {
        let admission = Arc::new(Semaphore::new(settings.limits.max_connections));
        Arc::new(Gateway {
            settings,
            connector,
            assets,
            admission,
            stopping: CancellationToken::new(),
        })
    }

    /// The gateway's routes: `GET /connect` upgrades to a session's WebSocket; every other `GET`
    /// or `HEAD` serves an asset.
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route(SOCKET_PATH, get(connect::<C>))
            .fallback(get(asset::<C>))
            .layer(REQUEST_LAYER)
            .with_state(Arc::clone(self))
    }

    /// Stops the gateway: every session closes with `gateway stopping`, and no new one starts.
    pub fn stop(&self) {
        self.stopping.cancel();
        self.admission.close();
    }

    /// Waits up to `bound` for every session to end; answers whether they all did.
    pub async fn drained(&self, bound: Duration) -> bool {
        let start = tokio::time::Instant::now();
        loop {
            if self.sessions() == 0 {
                return true;
            }
            if start.elapsed() >= bound {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Sessions running now.
    pub fn sessions(&self) -> usize {
        self.settings
            .limits
            .max_connections
            .saturating_sub(self.admission.available_permits())
    }
}

async fn asset<C: PortConnector>(
    State(gateway): State<Arc<Gateway<C>>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    gateway.assets.serve(&method, uri.path(), &headers)
}

fn refuse(refusal: Refusal, status: StatusCode) -> Response {
    METRICS.refusals_total.with(refusal).inc();
    tracing::info!(reason = refusal.as_str(), "desktop session refused");
    let mut response = status.into_response();
    if status == StatusCode::SERVICE_UNAVAILABLE {
        response
            .headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from_static("1"));
    }
    response
}

async fn connect<C: PortConnector>(
    State(gateway): State<Arc<Gateway<C>>>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let origin_ok = headers
        .get(ORIGIN)
        .is_some_and(|origin| gateway.settings.browser_origin.admits(origin.as_bytes()));
    if !origin_ok {
        return refuse(Refusal::Origin, StatusCode::FORBIDDEN);
    }
    let Ok(permit) = Arc::clone(&gateway.admission).try_acquire_owned() else {
        return refuse(Refusal::Admission, StatusCode::SERVICE_UNAVAILABLE);
    };
    let limits = gateway.settings.limits;
    upgrade
        .max_message_size(limits.message_bytes)
        .max_frame_size(limits.message_bytes)
        .max_write_buffer_size(limits.write_buffer_bytes)
        .on_upgrade(move |socket| async move {
            let _active = Active::start(permit);
            let context = Context {
                connector: &gateway.connector,
                owners: &gateway.settings.owner_endpoints,
                limits,
                stopping: &gateway.stopping,
            };
            session::run(socket, context).await;
        })
}

/// A running session: counted in the gauge, holding its admission, until it drops.
struct Active {
    _permit: OwnedSemaphorePermit,
}

impl Active {
    fn start(permit: OwnedSemaphorePermit) -> Self {
        METRICS.sessions.inc();
        Active { _permit: permit }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        METRICS.sessions.dec();
    }
}
