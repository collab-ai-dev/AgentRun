//! The data-plane listener: HTTP/1.1, and HTTP/2 with extended CONNECT (RFC 8441), over
//! cleartext on loopback or behind a trusted proxy, TLS, or either told apart by the first byte.
//! A connection carries up to 4,095 streams, whose windows together are below its own, so that one
//! that nobody reads stops only itself, and is pinged every 20 s; every accepted connection sets
//! `TCP_NODELAY`.
//!
//! A drain stops accepting, lets the connections finish for the drain bound, then ends the rest
//! and every session still relayed.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use agentrun_node_config::Transport;
use agentrun_tls::{
    CONNECTION_WINDOW, HOP_HEAD_BYTES, HOP_HEADERS, HopIdentity, MAX_PENDING_RESETS, MAX_STREAMS,
    PeerCertificates, SEND_BUFFER, STREAM_WINDOW, SharedEnd,
};
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::server::graceful::GracefulShutdown;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use crate::guest::GuestDial;
use crate::metrics::METRICS;
use crate::service::Ingress;

/// The idle ping interval of an HTTP/2 connection.
pub const PING_INTERVAL: Duration = Duration::from_secs(20);

/// How long a kept HTTP/1.1 connection waits for its next request, or for the rest of a request's
/// head. The public ingress closes an unused connection after 30 s: the side that sends closes
/// first, or a request would meet a connection that was just closed.
pub const KEPT_IDLE: Duration = Duration::from_secs(75);

/// The first byte of a TLS handshake record.
const TLS_HANDSHAKE: u8 = 22;

/// The listener's transport, with the identity a TLS transport serves.
#[derive(Clone, Debug)]
pub struct ListenerTransport {
    /// The transport.
    pub transport: Transport,
    /// The identity; required where the transport serves TLS.
    pub identity: Option<HopIdentity>,
}

impl ListenerTransport {
    /// Cleartext.
    pub fn cleartext() -> Self {
        ListenerTransport {
            transport: Transport::LoopbackCleartext,
            identity: None,
        }
    }
}

/// Serves `listener` until `accepting` is cancelled, then drains: the connections finish for
/// `ingress`'s drain bound, after which they and every relayed session end.
pub async fn serve<D: GuestDial>(
    ingress: Arc<Ingress<D>>,
    listener: TcpListener,
    transport: ListenerTransport,
    accepting: CancellationToken,
) {
    let graceful = GracefulShutdown::new();
    let serving = CancellationToken::new();
    tokio::spawn(Arc::clone(&ingress.stalls).run(serving.clone(), |ended| {
        METRICS.stalled_streams_total.add(ended);
    }));
    let _serving = serving.drop_guard();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = accepting.cancelled() => break,
        };
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::warn!(%error, "the data-plane accept failed");
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        if let Err(error) = stream.set_nodelay(true) {
            tracing::debug!(%peer, %error, "TCP_NODELAY could not be set");
        }
        let ingress = Arc::clone(&ingress);
        let transport = transport.clone();
        let watcher = graceful.watcher();
        tokio::spawn(async move {
            let handshake = ingress.config.handshake_timeout;
            match tokio::time::timeout(handshake, secure(stream, &transport)).await {
                Ok(Ok(Secured::Cleartext(stream))) => connection(ingress, stream, watcher).await,
                Ok(Ok(Secured::Tls(stream))) => connection(ingress, *stream, watcher).await,
                Ok(Err(error)) => tracing::debug!(%peer, %error, "a TLS handshake failed"),
                Err(_) => tracing::debug!(%peer, "a handshake timed out"),
            }
        });
    }
    drop(listener);
    let drain = ingress.config.stop_drain;
    if tokio::time::timeout(drain, graceful.shutdown())
        .await
        .is_err()
    {
        tracing::info!("the drain ended with connections still open");
    }
    ingress.stops.agents.cancel();
    ingress.stops.sessions.cancel();
}

enum Secured {
    Cleartext(TcpStream),
    Tls(Box<tokio_rustls::server::TlsStream<TcpStream>>),
}

async fn secure(stream: TcpStream, transport: &ListenerTransport) -> std::io::Result<Secured> {
    let tls = match transport.transport {
        Transport::LoopbackCleartext | Transport::TrustedProxy => false,
        Transport::Tls => true,
        Transport::Permissive => {
            let mut first = [0u8; 1];
            let read = stream.peek(&mut first).await?;
            read == 1 && first[0] == TLS_HANDSHAKE
        }
    };
    if !tls {
        return Ok(Secured::Cleartext(stream));
    }
    let identity = transport
        .identity
        .as_ref()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Unsupported, "no TLS identity"))?;
    let acceptor = TlsAcceptor::from(identity.server_config(PeerCertificates::WherePresented));
    Ok(Secured::Tls(Box::new(acceptor.accept(stream).await?)))
}

async fn connection<D, S>(
    ingress: Arc<Ingress<D>>,
    stream: S,
    watcher: hyper_util::server::graceful::Watcher,
) where
    D: GuestDial,
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let service = service_fn(move |request| {
        let ingress = Arc::clone(&ingress);
        async move { Ok::<_, Infallible>(ingress.handle(request).await) }
    });
    let mut builder = auto::Builder::new(TokioExecutor::new());
    builder
        .http1()
        .timer(TokioTimer::new())
        .max_headers(HOP_HEADERS)
        .max_buf_size(HOP_HEAD_BYTES as usize)
        .header_read_timeout(KEPT_IDLE);
    builder
        .http2()
        .timer(TokioTimer::new())
        .enable_connect_protocol()
        .max_concurrent_streams(MAX_STREAMS)
        .max_pending_accept_reset_streams(MAX_PENDING_RESETS)
        .initial_stream_window_size(STREAM_WINDOW)
        .initial_connection_window_size(CONNECTION_WINDOW)
        .max_send_buf_size(SEND_BUFFER)
        .max_header_list_size(HOP_HEAD_BYTES)
        .keep_alive_interval(PING_INTERVAL);
    let served = builder
        .serve_connection_with_upgrades(TokioIo::new(stream), service)
        .into_owned();
    if let Err(error) = watcher.watch(served).await {
        if let Some(reason) = SharedEnd::of(error.as_ref()) {
            METRICS.connection_errors_total.with(reason).inc();
        }
        tracing::debug!(%error, "a data-plane connection ended");
    }
}

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
