//! The loop that serves the store API, and what bounds its connections. The probes' port is one of
//! the small listeners that `agentrun-http-server` serves.
//!
//! | A connection | Bound |
//! |---|---|
//! | at all | A place of those the listener has: the next one waits in the kernel's backlog |
//! | that has sent no whole head of a request yet | [`FIRST_HEAD`] since it was accepted |
//! | of HTTP/1, between two requests or in the head of one | [`NEXT_HEAD`] |
//! | that began a head | [`HEAD_BYTES`] of it at most |
//! | of HTTP/2 | [`STREAMS`] requests at once, a ping every [`PING`], and an end of the connection for a caller that resets its requests faster than they are dropped |
//!
//! The callers are the cell's own processes, which keep a few connections each; a request has its
//! own bounds for its body and its work.

use std::future::{Future, pending};
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use agentrun_http_server::{LingerIo, Unread};
use axum::Router;
use axum::serve::Listener;
use hyper::service::{Service, service_fn};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use hyper_util::service::TowerToHyperService;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::metrics::METRICS;

/// From the accept of a connection to the end of its first request's head.
pub const FIRST_HEAD: Duration = Duration::from_secs(10);

/// From the end of an answer over HTTP/1 to the end of the next request's head.
pub const NEXT_HEAD: Duration = Duration::from_secs(120);

/// The largest head of a request: a token, some revisions and a path.
pub const HEAD_BYTES: u32 = 32 * 1024;

/// The requests one HTTP/2 connection carries at once.
pub const STREAMS: u32 = 1_024;

/// Between two pings of an HTTP/2 connection, and the time to answer one.
pub const PING: (Duration, Duration) = (Duration::from_secs(30), Duration::from_secs(10));

/// What a stop leaves to the requests that are open.
pub const FINISH: Duration = Duration::from_secs(30);

/// Counts a connection as open.
struct Open;

impl Open {
    fn new() -> Self {
        METRICS.connections.inc();
        Open
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        METRICS.connections.dec();
    }
}

/// Serves `router` on what `listener` accepts, at most `most` connections at once, until `stop`.
/// Then nothing more is accepted, and what is open ends with the requests it has.
pub async fn serve<L: Listener>(
    mut listener: L,
    router: Router,
    most: usize,
    stop: impl Future<Output = ()>,
) {
    let places = Arc::new(Semaphore::new(most));
    let leave = CancellationToken::new();
    let tasks = TaskTracker::new();
    let mut stop = pin!(stop);
    loop {
        // The place comes first: a connection past the bound costs nothing here.
        let accepted = async {
            let place = Arc::clone(&places).acquire_owned().await;
            (place, listener.accept().await.0)
        };
        let (place, stream) = tokio::select! {
            () = &mut stop => break,
            accepted = accepted => accepted,
        };
        let (router, leave) = (router.clone(), leave.clone());
        tasks.spawn(async move {
            let _held = (place, Open::new());
            connection(stream, router, leave).await;
        });
    }
    drop(listener);
    leave.cancel();
    tasks.close();
    if tokio::time::timeout(FINISH, tasks.wait()).await.is_err() {
        tracing::warn!(
            open = tasks.len(),
            "requests were open at the end of a stop"
        );
    }
}

async fn connection<I>(stream: I, router: Router, leave: CancellationToken)
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let asked = CancellationToken::new();
    let unread = Unread::default();
    let stream = LingerIo::new(stream, unread.clone());
    let service = {
        let (asked, router) = (asked.clone(), TowerToHyperService::new(router));
        service_fn(move |request| {
            asked.cancel();
            let answer = router.call(unread.watch(request));
            let unread = unread.clone();
            async move { answer.await.map(|answer| unread.answer(answer)) }
        })
    };
    let mut builder = auto::Builder::new(TokioExecutor::new());
    builder
        .http1()
        .timer(TokioTimer::new())
        .header_read_timeout(NEXT_HEAD)
        .max_buf_size(HEAD_BYTES as usize);
    builder
        .http2()
        .timer(TokioTimer::new())
        .max_concurrent_streams(STREAMS)
        .max_header_list_size(HEAD_BYTES)
        .max_pending_accept_reset_streams(agentrun_tls::MAX_PENDING_RESETS)
        .keep_alive_interval(PING.0)
        .keep_alive_timeout(PING.1);
    let mut open = pin!(builder.serve_connection(TokioIo::new(stream), service));
    let silent = async {
        tokio::time::sleep(FIRST_HEAD).await;
        if asked.is_cancelled() {
            pending::<()>().await;
        }
    };
    let ended = tokio::select! {
        ended = open.as_mut() => ended,
        () = silent => {
            METRICS.connections_cut_total.inc();
            return;
        }
        () = leave.cancelled() => {
            open.as_mut().graceful_shutdown();
            open.await
        }
    };
    if let Err(error) = ended {
        tracing::debug!(%error, "a connection ended");
    }
}
