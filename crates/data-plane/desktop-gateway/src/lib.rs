//! The desktop gateway (`agentrun-desktop-gateway`): it lets a browser reach a desktop guest's RDP
//! session over the data plane, and holds nothing a browser does not bring.
//!
//! - **The browser channel** ([`Gateway::router`]): the page's assets, loaded once before the
//!   gateway serves, and the WebSocket at `/connect`, admitted only from the configured browser
//!   origin and within the connection bound (128 by default, 1 to 4,096).
//! - **The port capability** ([`PortCapability`]): the first frame, one RDCleanPath request of at
//!   most 16 KiB, names the desktop's RDP destination and carries the access: a sandbox, one of the
//!   configured owner endpoints, a connect ticket, and the pin of the guest's listener. The owner
//!   verifies the ticket before it opens the guest port ([`SdkPortConnector`]).
//! - **Pinned RDP TLS** ([`PinnedRdpTls`]): the gateway relays the X.224 request, requires
//!   network-level authentication, terminates the guest's TLS (1.2 or 1.3) pinned to the
//!   listener's certificate with handshake signatures verified, answers with the guest's chain,
//!   and relays bytes; CredSSP with the password runs in the browser.
//! - **Revocation**: a close or a fork deletes or replaces the guest's certificate, so a later
//!   connection with the old access fails the pin; the guest's end of a revoked transport ends the
//!   relay with a fixed close reason and no further byte.
//! - **Bounds** ([`Limits`]): 1 MiB messages and frames, a 2 MiB write buffer, a 16 KiB handshake
//!   each way, a 20 s deadline on each handshake read and every write, a heartbeat every 20 s.
//!
//! It never holds a tenant bearer, a node credential, a ticket seed, a store client, a desktop
//! password, or a decoded frame.

#![forbid(unsafe_code)]

mod assets;
mod capability;
mod config;
mod connector;
mod error;
pub mod metrics;
mod refusal;
mod server;
mod session;
mod tls;
mod x224;

use std::future::Future;
use std::time::Duration;

use agentrun_telemetry::{MetricsAddress, MetricsListener};
use agentrun_tls::{HopListener, ListenerMode, ListenerSettings, PeerCertificates};
use snafu::ResultExt;

pub use assets::{Assets, MAX_ASSET_BYTES, MAX_ASSET_FILES};
pub use capability::{MAX_TICKET_BYTES, OwnerEndpoints, PortCapability};
pub use config::{
    BrowserOrigin, DEFAULT_LISTEN, DEFAULT_MAX_CONNECTIONS, DEFAULT_METRICS_LISTEN, FileSettings,
    Limits, MAX_CONNECTIONS, Settings,
};
pub use connector::{OwnerRefusal, PortConnector, SdkPortConnector, owner_refusal};
pub use error::{Error, Result};
pub use refusal::Refusal;
pub use server::Gateway;
pub use session::{GUEST_ADDRESS, RelayEnd};
pub use tls::{HandshakeBudget, PinnedRdpTls};
pub use x224::{
    ConnectionConfirm, ConnectionRequest, PROTOCOL_HYBRID, PROTOCOL_HYBRID_EX, PROTOCOL_SSL,
    X224Refusal, check_confirm, check_request,
};

use crate::error::{ListenSnafu, MetricsSnafu, ReadSnafu, ServeSnafu};

/// How long a stopping gateway waits for its sessions to close.
pub const STOP_DRAIN: Duration = Duration::from_secs(10);

/// What a gateway serves with, prepared from its settings: the assets read and the owner
/// connector built. A configuration check prepares and serves nothing.
pub fn prepare(settings: &Settings) -> Result<(Assets, SdkPortConnector)> {
    let assets = Assets::load(
        &settings.assets_dir,
        settings.browser_origin.socket_origin(),
    )?;
    let ca = match &settings.owner_ca_file {
        Some(path) => Some(std::fs::read(path).context(ReadSnafu { path })?),
        None => None,
    };
    let any_owner = settings
        .owner_endpoints
        .first()
        .map(ToString::to_string)
        .unwrap_or_default();
    let connector = SdkPortConnector::new(&any_owner, ca.as_deref(), settings.limits.io_timeout)?;
    Ok((assets, connector))
}

/// Serves `settings` until `shutdown` completes: the gateway on its loopback listener and the
/// metrics of `registry` on theirs. Then every session closes with `gateway stopping`, and the
/// gateway waits up to [`STOP_DRAIN`] for them.
pub async fn serve<F>(
    settings: Settings,
    registry: &'static agentrun_metrics::Registry,
    shutdown: F,
) -> Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let (assets, connector) = prepare(&settings)?;
    let listen = settings.listen;
    let metrics_listen = settings.metrics_listen;
    let gateway = Gateway::new(settings, connector, assets);
    let listener = HopListener::bind(
        listen,
        ListenerSettings::new(
            ListenerMode::LoopbackCleartext,
            PeerCertificates::WherePresented,
        ),
        None,
    )
    .await
    .context(ListenSnafu)?;
    let metrics = MetricsListener::bind(MetricsAddress::Tcp(metrics_listen), registry)
        .await
        .context(MetricsSnafu)?;
    tracing::info!(
        listen = %listener.local_addr(),
        metrics = %metrics.local_address(),
        "desktop gateway serving"
    );
    let stopped = tokio_util::sync::CancellationToken::new();
    let metrics_stop = stopped.clone();
    let metrics_task =
        tokio::spawn(async move { metrics.serve(metrics_stop.cancelled_owned()).await });
    let stopping = std::sync::Arc::clone(&gateway);
    let served = axum::serve(listener, gateway.router())
        .with_graceful_shutdown(async move {
            shutdown.await;
            stopping.stop();
        })
        .await
        .context(ServeSnafu);
    gateway.stop();
    if !gateway.drained(STOP_DRAIN).await {
        tracing::warn!(
            sessions = gateway.sessions(),
            "desktop sessions still open at stop"
        );
    }
    stopped.cancel();
    if let Ok(Err(error)) = metrics_task.await {
        tracing::warn!(error = %error, "the metrics listener failed");
    }
    served
}
