//! The accept loop, and the task of one connection.

use std::convert::Infallible;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Poll, ready};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::serve::Listener;
use http::{Extensions, Request};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Semaphore;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tower::ServiceExt as _;

use crate::activity::{Activity, Socket};
use crate::linger::{LingerIo, Unread};
use crate::metrics::{Cut, METRICS};

/// What a listener's connections may take. Each process passes its own numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServeBounds {
    /// Connections open at once.
    pub connections: usize,
    /// From the first byte of a request's head to its last.
    pub head: Duration,
    /// The largest head of a request.
    pub head_bytes: usize,
    /// Without a request. A proxy that keeps connections to the listener must close first.
    pub idle: Duration,
    /// Without a byte either way while a request is open.
    pub stuck: Duration,
}

/// The two steps of a listener's stop.
#[derive(Clone, Debug, Default)]
pub struct Stop {
    /// Accepts nothing more; each connection ends with the request it has open.
    pub finish: CancellationToken,
    /// Ends every connection at once.
    pub cut: CancellationToken,
}

/// Counted as open until it drops.
struct Counted;

impl Counted {
    fn new() -> Self {
        METRICS.connections.inc();
        Counted
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        METRICS.connections.dec();
    }
}

/// Serves `router` on what `listener` accepts until `stop` has let the last connection end, or has
/// cut it. `mark` writes what a handler may ask of the connection's peer into each request.
pub async fn serve<L, M>(mut listener: L, router: Router, bounds: ServeBounds, stop: Stop, mark: M)
where
    L: Listener,
    L::Addr: Send + Sync + 'static,
    M: Fn(&L::Addr, &mut Extensions) + Clone + Send + Sync + 'static,
{
    let places = Arc::new(Semaphore::new(bounds.connections));
    let connections = TaskTracker::new();
    loop {
        // The place comes first: with none free, a connection waits where it costs nothing here.
        let place = match Arc::clone(&places).try_acquire_owned() {
            Ok(place) => place,
            Err(_) => {
                METRICS.connection_waits_total.inc();
                let freed = tokio::select! {
                    freed = Arc::clone(&places).acquire_owned() => freed,
                    () = stop.finish.cancelled() => break,
                };
                let Ok(place) = freed else { break };
                place
            }
        };
        let (io, address) = tokio::select! {
            biased;
            () = stop.finish.cancelled() => break,
            accepted = listener.accept() => accepted,
        };
        let served = connection(
            io,
            address,
            router.clone(),
            bounds,
            stop.clone(),
            mark.clone(),
        );
        connections.spawn(async move {
            let _held = (place, Counted::new());
            served.await;
        });
    }
    drop(listener);
    connections.close();
    connections.wait().await;
}

async fn connection<S, A, M>(
    io: S,
    address: A,
    router: Router,
    bounds: ServeBounds,
    stop: Stop,
    mark: M,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    A: Send + Sync + 'static,
    M: Fn(&A, &mut Extensions) + Clone + Send + Sync + 'static,
{
    let activity = Activity::new();
    let address = Arc::new(address);
    let unread = Unread::default();
    let service = service_fn({
        let (activity, unread) = (Arc::clone(&activity), unread.clone());
        move |request: Request<Incoming>| {
            let open = activity.open();
            let mut request = unread.watch(request).map(Body::new);
            mark(&address, request.extensions_mut());
            let (router, unread) = (router.clone(), unread.clone());
            async move {
                let response = match router.oneshot(request).await {
                    Ok(response) => response,
                    Err(never) => match never {},
                };
                Ok::<_, Infallible>(unread.answer(response).map(|body| open.hold(body)))
            }
        }
    });
    let mut builder = hyper::server::conn::http1::Builder::new();
    builder
        // The connection's own timer bounds a slow head and an idle connection.
        .header_read_timeout(None)
        .max_buf_size(bounds.head_bytes.max(MIN_BUFFER))
        .keep_alive(true);
    let socket = LingerIo::new(Socket::new(io, Arc::clone(&activity)), unread);
    let mut conn = pin!(
        builder
            .serve_connection(TokioIo::new(socket), service)
            .with_upgrades()
    );
    let mut cut = pin!(stop.cut.cancelled());
    let mut finish = pin!(stop.finish.cancelled());
    let mut finishing = false;
    let mut timer = pin!(tokio::time::sleep_until(activity.due(&bounds).0));
    let ended: Option<Cut> = poll_fn(|cx| {
        if cut.as_mut().poll(cx).is_ready() || conn.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        if !finishing && finish.as_mut().poll(cx).is_ready() {
            finishing = true;
            if activity.is_idle() {
                return Poll::Ready(None);
            }
            conn.as_mut().graceful_shutdown();
            if conn.as_mut().poll(cx).is_ready() {
                return Poll::Ready(None);
            }
        }
        // The timer moves back only when an earlier end came up, and forward only when it fires.
        loop {
            let (at, why) = activity.due(&bounds);
            if at < timer.deadline() {
                timer.as_mut().reset(at);
            }
            ready!(timer.as_mut().poll(cx));
            if at <= Instant::now() {
                return Poll::Ready(Some(why));
            }
            timer.as_mut().reset(at);
        }
    })
    .await;
    if let Some(why) = ended {
        METRICS.connections_cut_total.with(why).inc();
        tracing::debug!(?why, "a connection's time is up");
    }
}

/// The least buffer that the HTTP library takes.
const MIN_BUFFER: usize = 8 * 1024;

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
