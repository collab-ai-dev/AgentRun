//! The public listener: HTTP/1.1 with upgrades, every accepted connection with `TCP_NODELAY` and
//! keepalive probes. A stop closes admission (no new connection, an idle one closes, and one with
//! a request finishes it and closes), and ends every connection once the drain ends.

use std::convert::Infallible;
use std::future::{Future, poll_fn};
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Poll, ready};
use std::time::Duration;

use agentrun_http_server::{LingerIo, Unread};
use agentrun_tls::{HEAD_BYTES, HEAD_HEADERS};
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use socket2::{SockRef, TcpKeepalive};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::time::Instant;

use crate::connection::{ClientConnection, ClientSocket, Due};
use crate::crowd::Slot;
use crate::descriptors::Spare;
use crate::metrics::METRICS;
use crate::owners::ControlPlane;
use crate::proxy::PublicIngress;

/// The read buffer of a connection. It is larger than the largest head, so that the ingress answers
/// an oversize head with its own error body.
pub const READ_BUFFER_BYTES: usize = HEAD_BYTES + 32 * 1024;

/// The headers the HTTP library takes from a client. It answers a request with more with a `431`
/// that has no body, so this is above the ingress's own bound, which names itself in a `400`.
pub const MAX_HEADERS: usize = 2 * HEAD_HEADERS;

/// From the first byte of a request's head to its last.
pub const HEAD_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a client is quiet before the kernel asks whether it is still there. With the probes
/// that follow, one that vanished while nothing was in flight is found within two minutes.
pub const CLIENT_KEEPALIVE_IDLE: Duration = Duration::from_secs(60);

/// The time between two of those questions.
pub const CLIENT_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);

/// The questions without an answer that end a connection.
pub const CLIENT_KEEPALIVE_PROBES: u32 = 4;

/// How many connections wait for the ingress to accept them. Past it the kernel drops a client's
/// first packet, which the client sends again after a second. It takes `net.core.somaxconn` where
/// that is less.
pub const BACKLOG: u32 = 4_096;

/// The public listener at `address`, with a queue of [`BACKLOG`].
pub fn listen(address: SocketAddr) -> std::io::Result<TcpListener> {
    let socket = match address {
        SocketAddr::V4(_) => TcpSocket::new_v4(),
        SocketAddr::V6(_) => TcpSocket::new_v6(),
    }?;
    // A replica that starts again takes its address back from the connections it left behind.
    socket.set_reuseaddr(true)?;
    socket.bind(address)?;
    let limit = std::fs::read_to_string("/proc/sys/net/core/somaxconn").ok();
    let limit = limit.and_then(|text| text.trim().parse::<u32>().ok());
    if let Some(limit) = limit.filter(|limit| *limit < BACKLOG) {
        tracing::warn!(
            limit,
            wanted = BACKLOG,
            "net.core.somaxconn is low: a burst of clients past it connects a second late"
        );
    }
    socket.listen(BACKLOG)
}

/// Serves `listener` until the ingress's drain closes admission.
pub async fn serve<C: ControlPlane>(listener: TcpListener, ingress: Arc<PublicIngress<C>>) {
    let closing = ingress.drain().idle().clone();
    let sweeping = Arc::clone(ingress.stalls()).run(ingress.drain().streams().clone(), |ended| {
        METRICS.stalled_streams_total.add(ended);
    });
    tokio::spawn(sweeping);
    let mut spare = Spare::new();
    let mut slot = None;
    loop {
        // A full replica stops like any other: both waits end with the drain.
        let accepted = tokio::select! {
            accepted = async {
                if slot.is_none() {
                    slot = ingress.connections().slot().await;
                }
                listener.accept().await
            } => accepted,
            () = closing.cancelled() => return,
        };
        match accepted {
            Ok((stream, peer)) => {
                if let Some(slot) = slot.take() {
                    tokio::spawn(connection(stream, peer, slot, Arc::clone(&ingress)));
                }
            }
            Err(error) => {
                if Spare::is_needed(&error) {
                    spare.shed(&listener).await;
                }
                tracing::warn!(error = %error, "accept failed");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

/// Sets what every accepted socket has: no delay of small writes, and probes that find a client
/// that vanished. There is no bound on unacknowledged data (`TCP_USER_TIMEOUT`): it would also
/// end a client that is there and does not read for a while, such as a paused player.
fn prepare(stream: &TcpStream) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    SockRef::from(stream).set_tcp_keepalive(
        &TcpKeepalive::new()
            .with_time(CLIENT_KEEPALIVE_IDLE)
            .with_interval(CLIENT_KEEPALIVE_INTERVAL)
            .with_retries(CLIENT_KEEPALIVE_PROBES),
    )
}

async fn connection<C: ControlPlane>(
    stream: TcpStream,
    peer: SocketAddr,
    slot: Slot,
    ingress: Arc<PublicIngress<C>>,
) {
    if let Err(error) = prepare(&stream) {
        tracing::debug!(error = %error, "cannot set the options of a client's socket");
    }
    let drain = ingress.drain();
    let client = ClientConnection::new(
        peer,
        drain.streams().child_token(),
        drain.guard(),
        slot,
        Arc::clone(&ingress.connections().crowd),
        !ingress.is_proxy(peer.ip()),
    );
    let closing = drain.idle().child_token();
    let bounds = ingress.live().connection;
    let unread = Unread::default();
    let service = service_fn({
        let (ingress, client, unread) = (Arc::clone(&ingress), Arc::clone(&client), unread.clone());
        move |request| {
            let (ingress, client) = (Arc::clone(&ingress), Arc::clone(&client));
            let unread = unread.clone();
            let request = unread.watch(request);
            async move {
                let response = ingress.handle(request, &client).await;
                Ok::<_, Infallible>(unread.answer(response))
            }
        }
    });
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        // The connection's own timer bounds a slow head and an idle connection.
        .header_read_timeout(None)
        .max_buf_size(READ_BUFFER_BYTES)
        .max_headers(MAX_HEADERS)
        .keep_alive(true);
    let socket = LingerIo::new(ClientSocket::new(stream, Arc::clone(&client)), unread);
    let mut conn = pin!(
        builder
            .serve_connection(TokioIo::new(socket), service)
            .with_upgrades()
    );
    // Tokens and a timer of this connection alone: a wait that connections share would take a
    // lock they share at each wake of each of them.
    let mut stopped = pin!(client.stop().cancelled());
    let mut admission_closed = pin!(closing.cancelled());
    let mut finishing = false;
    let mut timer = pin!(tokio::time::sleep(bounds.idle));
    let ended = poll_fn(|cx| {
        if stopped.as_mut().poll(cx).is_ready() || conn.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        if !finishing && admission_closed.as_mut().poll(cx).is_ready() {
            finishing = true;
            if client.is_idle() {
                return Poll::Ready(None);
            }
            conn.as_mut().graceful_shutdown();
            if conn.as_mut().poll(cx).is_ready() {
                return Poll::Ready(None);
            }
        }
        // The timer moves back only when an earlier end came up, and forward only when it fires.
        while let Some((at, due)) = client.due(&bounds) {
            if at < timer.deadline() {
                timer.as_mut().reset(at);
            }
            ready!(timer.as_mut().poll(cx));
            if at <= Instant::now() {
                return Poll::Ready(Some(due));
            }
            timer.as_mut().reset(at);
        }
        Poll::Pending
    })
    .await;
    match ended {
        Some(Due::Silence) => {
            METRICS.silent_connections_total.inc();
            tracing::debug!(%peer, "no byte moved while an exchange was open; the connection ends");
        }
        Some(due) => tracing::debug!(%peer, ?due, "a client's connection ends"),
        None => {}
    }
}

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
