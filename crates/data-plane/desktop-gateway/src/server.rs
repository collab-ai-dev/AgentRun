//! The gateway's listener: the page's assets, and the WebSocket every session starts from, behind
//! the origin check and the two stages of admission. And the gateway's stop, in three phases:
//!
//! | Phase | Ready | New sockets | Sessions | Ends |
//! |---|---|---|---|---|
//! | Lame duck | no | served | go on | after [`StopPhases::lame_duck`] |
//! | Drain | no | refused | go on | when none is left, or after [`StopPhases::drain`] |
//! | Close | no | refused | closed, spread over [`StopPhases::spread`] | when none is left, or after [`StopPhases::close`] |

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use agentrun_desktop_protocol::{CertificatePin, SOCKET_PATH};
use agentrun_sdk::SandboxId;
use agentrun_telemetry::request_id_or_new;
use axum::Router;
use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{ORIGIN, RETRY_AFTER};
use http::{Extensions, HeaderMap, HeaderValue, StatusCode, Uri};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::admission::{Negotiators, Session, Sessions};
use crate::assets::Assets;
use crate::config::{Limits, Settings, StopPhases};
use crate::connector::PortConnector;
use crate::metrics::{METRICS, REQUEST_LAYER};
use crate::owners::Owners;
use crate::refusal::Refusal;
use crate::session::{self, Visit};

/// The address of a connection's other end, in the extensions of its requests.
#[derive(Clone, Copy, Debug)]
pub struct Peer(pub IpAddr);

/// Where the gateway is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Phase {
    /// Serving.
    Serving,
    /// Serving, and not ready.
    LameDuck,
    /// Taking no new session.
    Draining,
    /// Closing the sessions that are left.
    Closing,
}

/// A gateway: its settings, its owner connector, its assets and its sessions' bounds. It holds no
/// credential beyond what each browser brings, and no state shared with another replica.
pub struct Gateway<C> {
    settings: Settings,
    connector: C,
    owners: Owners,
    assets: Assets,
    negotiators: Arc<Negotiators>,
    sessions: Arc<Sessions>,
    phase: AtomicU8,
    closing: CancellationToken,
}

impl<C> std::fmt::Debug for Gateway<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gateway")
            .field("settings", &self.settings)
            .field("assets", &self.assets)
            .field("sessions", &self.sessions.len())
            .finish_non_exhaustive()
    }
}

impl<C: PortConnector> Gateway<C> {
    /// A gateway over loaded assets, whose browsers may name `owners`.
    pub fn new(settings: Settings, owners: Owners, connector: C, assets: Assets) -> Arc<Self> {
        let limits = settings.limits;
        Arc::new(Gateway {
            settings,
            connector,
            owners,
            assets,
            negotiators: Negotiators::new(limits.max_negotiating, limits.negotiating_per_client),
            sessions: Sessions::new(limits.max_connections, limits.max_sessions_per_sandbox),
            phase: AtomicU8::new(Phase::Serving as u8),
            closing: CancellationToken::new(),
        })
    }

    /// The gateway's routes: `GET /connect` upgrades to a session's WebSocket; every other `GET`
    /// or `HEAD` serves an asset. A request's extensions hold its [`Peer`].
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route(SOCKET_PATH, get(connect::<C>))
            .fallback(get(asset::<C>))
            .layer(REQUEST_LAYER)
            .with_state(Arc::clone(self))
    }

    /// `/livez`, which answers while the process runs, and `/readyz`, which answers 200 until the
    /// gateway stops. They are for the metrics listener: the public paths are the page's.
    pub fn health(self: &Arc<Self>) -> Router {
        let gateway = Arc::clone(self);
        let ready = move || {
            let phase = gateway.phase();
            async move {
                match phase {
                    Phase::Serving => (StatusCode::OK, "ready"),
                    _ => (StatusCode::SERVICE_UNAVAILABLE, "stopping"),
                }
            }
        };
        Router::new()
            .route("/livez", get(|| async { "live" }))
            .route("/readyz", get(ready))
    }

    /// The owner endpoints a browser may name.
    pub fn owners(&self) -> &Owners {
        &self.owners
    }

    /// The way to the owners.
    pub fn connector(&self) -> &C {
        &self.connector
    }

    /// How many files the page has.
    pub fn assets(&self) -> usize {
        self.assets.len()
    }

    pub(crate) fn limits(&self) -> Limits {
        self.settings.limits
    }

    pub(crate) fn stop_phases(&self) -> StopPhases {
        self.settings.stop
    }

    /// Cancelled when the sessions close.
    pub(crate) fn closing(&self) -> &CancellationToken {
        &self.closing
    }

    pub(crate) fn admit(&self, id: SandboxId, pin: CertificatePin) -> Result<Session, Refusal> {
        self.sessions.admit(id, pin)
    }

    /// Where the gateway is in its life.
    pub fn phase(&self) -> Phase {
        match self.phase.load(Ordering::Relaxed) {
            0 => Phase::Serving,
            1 => Phase::LameDuck,
            2 => Phase::Draining,
            _ => Phase::Closing,
        }
    }

    fn enter(&self, phase: Phase) {
        self.phase.fetch_max(phase as u8, Ordering::Relaxed);
    }

    /// Stops the gateway in its phases; `unlisten` is called where the last one begins. Answers the
    /// sessions that are left after it.
    pub async fn stop(&self, unlisten: impl FnOnce()) -> usize {
        let phases = self.settings.stop;
        self.enter(Phase::LameDuck);
        tracing::info!(
            sessions = self.sessions(),
            "stopping: not ready from now on"
        );
        tokio::time::sleep(phases.lame_duck).await;
        self.enter(Phase::Draining);
        self.drained(phases.drain).await;
        unlisten();
        self.close();
        self.drained(phases.close).await;
        self.sessions()
    }

    /// Begins the last phase: every session closes with `gateway stopping`, and no new one starts.
    pub fn close(&self) {
        self.enter(Phase::Closing);
        self.closing.cancel();
    }

    /// Waits up to `bound` for every session and every negotiation to end; answers whether they
    /// all did.
    pub async fn drained(&self, bound: Duration) -> bool {
        let start = tokio::time::Instant::now();
        loop {
            if self.sessions() == 0 && self.negotiators.len() == 0 {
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
        self.sessions.len()
    }

    /// The browser's address, where a trusted proxy in front names one.
    fn client(&self, extensions: &Extensions, headers: &HeaderMap) -> Option<IpAddr> {
        let trusted = &self.settings.trusted_proxies;
        let Peer(peer) = extensions.get::<Peer>()?;
        let is_named = trusted.trusts(*peer) && !trusted.is_ambiguous(*peer, headers);
        is_named.then(|| trusted.client(*peer, headers))
    }
}

async fn asset<C: PortConnector>(
    State(gateway): State<Arc<Gateway<C>>>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    // Nothing of the page has a query. One that holds a link's ticket by mistake would stand in the
    // log of every proxy on the way: the mistake shows at the first try.
    if uri.query().is_some() {
        return StatusCode::NOT_FOUND.into_response();
    }
    gateway.assets.serve(uri.path(), &headers)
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

/// Whether a request comes from the page: exactly one `Origin`, the configured one.
fn is_from_page<C>(gateway: &Gateway<C>, headers: &HeaderMap) -> bool {
    let mut origins = headers.get_all(ORIGIN).iter();
    match (origins.next(), origins.next()) {
        (Some(origin), None) => gateway.settings.browser_origin.admits(origin.as_bytes()),
        _ => false,
    }
}

async fn connect<C: PortConnector>(
    State(gateway): State<Arc<Gateway<C>>>,
    uri: Uri,
    headers: HeaderMap,
    extensions: Extensions,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !is_from_page(&gateway, &headers) {
        return refuse(Refusal::Origin, StatusCode::FORBIDDEN);
    }
    // The first frame carries the access. A client that writes one into a query would find its
    // ticket in the log of the proxy in front.
    if uri.query().is_some() {
        return refuse(Refusal::FirstFrame, StatusCode::BAD_REQUEST);
    }
    let client = gateway.client(&extensions, &headers);
    let place = match gateway.phase() {
        Phase::Serving | Phase::LameDuck => gateway.negotiators.enter(client),
        Phase::Draining | Phase::Closing => None,
    };
    let Some(place) = place else {
        return refuse(Refusal::Admission, StatusCode::SERVICE_UNAVAILABLE);
    };
    let visit = Visit {
        request_id: request_id_or_new(),
        client,
        began: Instant::now(),
    };
    let limits = gateway.limits();
    upgrade
        .max_message_size(limits.message_bytes)
        .max_frame_size(limits.message_bytes)
        // The library fills this buffer with zeros before each look at the socket. A browser's
        // events are small, and a larger message makes room for itself.
        .read_buffer_size(READ_BUFFER_BYTES)
        // Each message is flushed after it is written, so nothing is collected.
        .write_buffer_size(0)
        .max_write_buffer_size(limits.write_buffer_bytes)
        .on_upgrade(move |socket| async move { session::run(socket, gateway, visit, place).await })
}

/// The buffer that a socket is read into.
const READ_BUFFER_BYTES: usize = 4 << 10;
