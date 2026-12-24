//! The store's listeners: the store API over the transport its operator chose, and a second port
//! for a supervisor's probes.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_http_server::{ServeBounds, Stop};
use agentrun_tls::{
    HopIdentity, HopListener, HopStream, IdentityFiles, ListenerMode, ListenerSettings,
    PeerCertificates,
};
use axum::serve::{Listener, ListenerExt};
use snafu::ResultExt;

use crate::Store;
use crate::connections;
use crate::error::{ConfigSnafu, Result, TransportSnafu};
use crate::metrics::{Hop, METRICS};

/// What the connections of the probes' port may take: a probe opens one each time.
const PROBES: ServeBounds = ServeBounds {
    connections: 64,
    head: connections::FIRST_HEAD,
    head_bytes: 16 * 1024,
    idle: Duration::from_secs(30),
    stuck: Duration::from_secs(30),
};

/// The listener's flags, shared by the server and its check.
#[derive(Clone, Debug, clap::Args)]
pub struct ListenFlags {
    /// Where the store API listens.
    #[arg(long, default_value = "127.0.0.1:2671")]
    pub listen: SocketAddr,
    /// The store API's transport: `loopback-cleartext`, `trusted-proxy`, `permissive` or `tls`.
    /// `permissive` serves mutual TLS and cleartext on one port, for a rollout.
    #[arg(long, default_value_t = ListenerMode::LoopbackCleartext)]
    pub transport: ListenerMode,
    /// Where `/healthz` and `/readyz` are served by themselves, in cleartext and without a token,
    /// for a probe that shows no certificate.
    #[arg(long)]
    pub health_listen: Option<SocketAddr>,
    /// How long a stopping store serves on while `/readyz` says that it is not ready, so that a
    /// balancer sees it before a connection is refused. None is waited without `--health-listen`.
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u64).range(0..=60))]
    pub lame_duck_secs: u64,
    /// The connections the store API holds at once: the next one waits to be accepted.
    #[arg(long, default_value_t = 4_096, value_parser = clap::value_parser!(u32).range(1..=65_536))]
    pub max_connections: u32,
    /// This process's certificate chain (PEM).
    #[arg(long, requires_all = ["tls_key", "tls_ca"])]
    pub tls_cert: Option<PathBuf>,
    /// The certificate's private key (PEM), under the secret-file rules.
    #[arg(long, requires_all = ["tls_cert", "tls_ca"])]
    pub tls_key: Option<PathBuf>,
    /// The CA of the cell's processes (PEM): a caller shows a certificate it signed.
    #[arg(long, requires_all = ["tls_cert", "tls_key"])]
    pub tls_ca: Option<PathBuf>,
}

impl ListenFlags {
    /// The process's transport identity, read from its files; none without them.
    pub fn identity(&self) -> Result<Option<HopIdentity>> {
        let (Some(certificate), Some(key), Some(ca)) =
            (&self.tls_cert, &self.tls_key, &self.tls_ca)
        else {
            return Ok(None);
        };
        let files = IdentityFiles {
            certificate: certificate.clone(),
            key: key.clone(),
            ca: ca.clone(),
        };
        HopIdentity::load(&files)
            .context(TransportSnafu {
                what: "--tls-cert, --tls-key and --tls-ca",
            })
            .map(Some)
    }

    /// Checks the flags against each other and reads the identity's files. Nothing is bound.
    pub fn check(&self) -> Result<Option<HopIdentity>> {
        let identity = self.identity()?;
        self.transport
            .check(self.listen, identity.as_ref())
            .context(TransportSnafu {
                what: "--transport",
            })?;
        if self.health_listen == Some(self.listen) && self.listen.port() != 0 {
            return ConfigSnafu {
                reason: "--health-listen is a port of its own, not the store API's",
            }
            .fail();
        }
        Ok(identity)
    }

    /// How long a stop serves on: a store that no probe asks does not wait for one.
    pub fn lame_duck(&self) -> Duration {
        let secs = self.health_listen.map_or(0, |_| self.lame_duck_secs);
        Duration::from_secs(secs)
    }

    /// Binds the store API's listener. A TLS caller shows a certificate of the cell's CA; each
    /// connection is counted by its transport, so an operator sees when the last cleartext
    /// caller has moved.
    pub async fn bind(
        &self,
        identity: Option<HopIdentity>,
    ) -> Result<impl Listener<Io = HopStream, Addr = agentrun_tls::HopPeer>> {
        let settings = ListenerSettings::new(self.transport, PeerCertificates::Required);
        let listener = HopListener::bind(self.listen, settings, identity)
            .await
            .context(TransportSnafu { what: "--listen" })?;
        tracing::info!(listen = %listener.local_addr(), transport = %self.transport, "serving the store API");
        Ok(listener.tap_io(|stream| {
            let hop = match stream {
                HopStream::Tls(_) => Hop::Tls,
                HopStream::Cleartext(_) => Hop::Cleartext,
            };
            METRICS.connections_total.with(hop).inc();
        }))
    }

    /// Serves the store API on what `listener` accepts, until `stop`.
    pub async fn serve<L: Listener>(
        &self,
        listener: L,
        router: axum::Router,
        stop: impl Future<Output = ()>,
    ) {
        connections::serve(listener, router, self.max_connections as usize, stop).await;
    }

    /// Serves the probes' port, where there is one, until the process ends.
    pub async fn serve_health(&self, store: &Store) -> Result<()> {
        let Some(listen) = self.health_listen else {
            return Ok(());
        };
        let listener = tokio::net::TcpListener::bind(listen)
            .await
            .map_err(|error| {
                ConfigSnafu {
                    reason: format!("--health-listen {listen}: {error}"),
                }
                .build()
            })?;
        tracing::info!(%listen, transport = "cleartext", "serving the health probes");
        let probes = crate::http::probes(store);
        let stop = Stop::default();
        tokio::spawn(async move {
            agentrun_http_server::serve(listener, probes, PROBES, stop, |_, _| {}).await;
        });
        Ok(())
    }
}
