//! The data-plane listener: HTTP/1.1, and HTTP/2 with extended CONNECT (RFC 8441), over
//! cleartext on loopback or behind a trusted proxy, TLS, or either told apart by the first byte.
//! A connection carries up to 4,095 streams, whose windows together are below its own, so that one
//! that nobody reads stops only itself, and is pinged every 20 s; every accepted connection sets
//! `TCP_NODELAY`.
//!
//! A drain stops accepting, lets the connections finish for the drain bound, then ends the rest
//! and every session still relayed.

use std::convert::Infallible;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use agentrun_http_server::{LingerIo, Unread};
use agentrun_node_config::Transport;
use agentrun_tls::{
    CONNECTION_WINDOW, HOP_HEAD_BYTES, HOP_HEADERS, HopIdentity, HopListener, ListenerMode,
    ListenerSettings, MAX_PENDING_RESETS, MAX_STREAMS, PeerCertificates, SEND_BUFFER,
    STREAM_WINDOW, SharedEnd,
};
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::server::graceful::GracefulShutdown;
use snafu::ResultExt as _;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Semaphore;
use tokio::time::Sleep;
use tokio_util::sync::CancellationToken;

use crate::error::{ListenSnafu, Result};
use crate::guest::GuestDial;
use crate::metrics::METRICS;
use crate::service::Ingress;

/// The idle ping interval of an HTTP/2 connection.
pub const PING_INTERVAL: Duration = Duration::from_secs(20);

/// How long a kept HTTP/1.1 connection waits for its next request, or for the rest of a request's
/// head. The public ingress closes an unused connection after 30 s: the side that sends closes
/// first, or a request would meet a connection that was just closed.
pub const KEPT_IDLE: Duration = Duration::from_secs(75);

/// The bytes that tell HTTP/2 from HTTP/1.1. A connection has them within the handshake bound.
const PREFACE: usize = 24;

/// The unhandshaken connections of one address. The peers are the public ingress's processes, each
/// of which stands for many clients and dials for them at once.
const WAITING_PER_ADDRESS: usize = 1_024;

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

    /// Accepts on `listener` from now on, in a task of the current runtime.
    pub fn listen(&self, listener: std::net::TcpListener) -> Result<HopListener> {
        let mode = match self.transport {
            Transport::LoopbackCleartext => ListenerMode::LoopbackCleartext,
            Transport::TrustedProxy => ListenerMode::TrustedProxy,
            Transport::Permissive => ListenerMode::Permissive,
            Transport::Tls => ListenerMode::Tls,
        };
        let mut settings = ListenerSettings::new(mode, PeerCertificates::WherePresented);
        settings.waiting_per_address = WAITING_PER_ADDRESS;
        HopListener::from_std(listener, settings, self.identity.clone()).context(ListenSnafu)
    }
}

/// Counted as open until it drops.
struct Open;

impl Open {
    fn new() -> Self {
        METRICS.connections_open.inc();
        Open
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        METRICS.connections_open.dec();
    }
}

/// How long the sessions that a drain ended may take to close.
const CLOSING: Duration = Duration::from_secs(1);

/// Serves `listener` until `accepting` is cancelled, then drains: the connections and the relayed
/// sessions finish for `ingress`'s drain bound, after which those still open end.
pub async fn serve<D: GuestDial>(
    ingress: Arc<Ingress<D>>,
    mut listener: HopListener,
    accepting: CancellationToken,
) {
    let graceful = GracefulShutdown::new();
    let serving = CancellationToken::new();
    tokio::spawn(Arc::clone(&ingress.stalls).run(serving.clone(), |ended| {
        METRICS.stalled_streams_total.add(ended);
    }));
    let _serving = serving.drop_guard();
    let places = (ingress.config.max_node_connections)
        .saturating_add(ingress.config.spare_connections)
        .max(1);
    let places = usize::try_from(places).map_or(Semaphore::MAX_PERMITS, |places| {
        places.min(Semaphore::MAX_PERMITS)
    });
    let places = Arc::new(Semaphore::new(places));
    loop {
        // The place comes first: with none free, connections wait where they cost nothing here.
        let place = match Arc::clone(&places).try_acquire_owned() {
            Ok(place) => place,
            Err(_) => {
                METRICS.connection_waits_total.inc();
                let freed = tokio::select! {
                    freed = Arc::clone(&places).acquire_owned() => freed,
                    () = accepting.cancelled() => break,
                };
                let Ok(place) = freed else { break };
                place
            }
        };
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = accepting.cancelled() => break,
        };
        let Some(accepted) = accepted else { break };
        let served = connection(Arc::clone(&ingress), accepted.stream, graceful.watcher());
        tokio::spawn(async move {
            let _held = (place, Open::new());
            served.await;
        });
    }
    listener.close();
    let late = GracefulShutdown::new();
    // A connection in its handshake was accepted here, so nobody else would answer it.
    let in_hand = async {
        while let Some(accepted) = listener.accept().await {
            tokio::spawn(connection(
                Arc::clone(&ingress),
                accepted.stream,
                late.watcher(),
            ));
        }
        late.shutdown().await;
    };
    let drained = async {
        tokio::join!(graceful.shutdown(), in_hand);
        // A stream that HTTP/1.1 upgraded left its connection, which ended with it: the session
        // alone says that it still runs.
        ingress.limits.all_closed().await;
    };
    if tokio::time::timeout(ingress.config.stop_drain, drained)
        .await
        .is_err()
    {
        tracing::info!(
            sessions = ingress.limits.open(),
            "the drain ended with connections still open"
        );
    }
    ingress.stops.agents.cancel();
    ingress.stops.sessions.cancel();
    // The process ends after this: what the ended ones still say to their peers goes out first.
    let _ = tokio::time::timeout(CLOSING, ingress.limits.all_closed()).await;
}

/// A connection that must say what it speaks: a read that waits for the bytes of its preface past
/// the deadline fails.
struct Prompt<S> {
    stream: S,
    /// The bytes still to come, and until when; `None` once they came.
    due: Option<(usize, Pin<Box<Sleep>>)>,
}

impl<S> Prompt<S> {
    fn new(stream: S, within: Duration) -> Self {
        Prompt {
            stream,
            due: Some((PREFACE, Box::pin(tokio::time::sleep(within)))),
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Prompt<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let Some((missing, deadline)) = &mut this.due else {
            return Pin::new(&mut this.stream).poll_read(cx, buffer);
        };
        let before = buffer.filled().len();
        match Pin::new(&mut this.stream).poll_read(cx, buffer) {
            Poll::Pending => deadline
                .as_mut()
                .poll(cx)
                .map(|()| Err(io::Error::from(io::ErrorKind::TimedOut))),
            Poll::Ready(read) => {
                *missing = missing.saturating_sub(buffer.filled().len() - before);
                if *missing == 0 {
                    this.due = None;
                }
                Poll::Ready(read)
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Prompt<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, bytes)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(cx, parts)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

async fn connection<D, S>(
    ingress: Arc<Ingress<D>>,
    stream: S,
    watcher: hyper_util::server::graceful::Watcher,
) where
    D: GuestDial,
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let within = ingress.config.handshake_timeout;
    let unread = Unread::default();
    let stream = LingerIo::new(Prompt::new(stream, within), unread.clone());
    let service = service_fn(move |request| {
        let (ingress, unread) = (Arc::clone(&ingress), unread.clone());
        let request = unread.watch(request);
        async move { Ok::<_, Infallible>(unread.answer(ingress.handle(request).await)) }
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
