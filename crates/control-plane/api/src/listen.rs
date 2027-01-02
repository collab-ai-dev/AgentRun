//! The loop that serves a replica's listener, and what bounds its connections.
//!
//! | A connection | Bound |
//! |---|---|
//! | at all | [`ConnectionBounds::connections`] in the replica: the next one waits in the kernel's backlog. [`ConnectionBounds::per_address`] of one client address: the next one is closed. A peer with a certificate of the cell, and every peer behind a trusted proxy, is no client address |
//! | that began the head of an HTTP/1 request | [`HEAD`] for the whole head, of [`HEAD_BYTES`] at most |
//! | with no request open | [`IDLE`] since the last one ended, then a graceful close |
//! | whose client takes nothing of what is written | [`STUCK`] |
//! | of HTTP/2 | [`STREAMS`] requests at once, and a ping every [`PING`] |
//!
//! A request has its own bounds for its body and its work. The connection notes what moves on its
//! socket, and its one timer looks at that when it fires, so a request pays for no timer.
//!
//! A stop has two steps: [`Stop::finish`] accepts nothing more and lets what is open end, and
//! [`Stop::cut`] drops the rest, whose requests then end as if their clients had gone.

use std::convert::Infallible;
use std::future::{Future, poll_fn};
use std::io;
use std::net::{IpAddr, Ipv6Addr};
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use agentrun_http_server::{LingerIo, Unread};
use agentrun_tls::{HopConnection, HopListener, HopPeer, HopStream};
use ahash::AHashMap;
use axum::Router;
use axum::body::Body;
use axum::http::{HeaderValue, Request, Response, Version, header};
use hyper::body::Incoming;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use parking_lot::Mutex;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::Semaphore;
use tokio::time::{Instant, Sleep, sleep_until};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use tower::ServiceExt as _;

use crate::body::Guarded;
use crate::error::{ApiError, Result};
use crate::metrics::API_METRICS;

/// From the first byte of a request's head to its last.
pub const HEAD: Duration = Duration::from_secs(10);

/// Without a request.
pub const IDLE: Duration = Duration::from_secs(120);

/// With an answer that its client does not take.
pub const STUCK: Duration = Duration::from_secs(60);

/// The largest head of a request.
pub const HEAD_BYTES: usize = 32 * 1024;

/// The requests one HTTP/2 connection carries at once.
pub const STREAMS: u32 = 128;

/// Between two pings of an HTTP/2 connection with a request open, and the time to answer one.
pub const PING: (Duration, Duration) = (Duration::from_secs(30), Duration::from_secs(10));

/// How long a connection told to close may take for it.
const CLOSE: Duration = Duration::from_secs(5);

/// At most one line of refused addresses in this time.
const LOG_PERIOD: Duration = Duration::from_secs(60);

/// Raises the process's limit so that it may open `need` descriptors, as far as the system lets
/// it. Refuses where it cannot have them: a process without a free descriptor also loses its own
/// calls to the nodes and to the store.
pub fn raise_descriptors(need: u64) -> Result<()> {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let limit = getrlimit(Resource::Nofile);
    let is_enough = |most: Option<u64>| most.is_none_or(|most| most >= need);
    let refused = |most: Option<u64>| {
        let most = most.unwrap_or(u64::MAX);
        Err(ApiError::config(format!(
            "the process may open {most} descriptors and needs {need}: raise its limit \
             (LimitNOFILE), or lower api.max_connections"
        )))
    };
    if !is_enough(limit.maximum) {
        return refused(limit.maximum);
    }
    let wanted = limit.maximum.unwrap_or(need);
    if limit.current.is_none_or(|current| current >= wanted) {
        return Ok(());
    }
    let raise = |current| {
        let maximum = limit.maximum;
        let current = Some(current);
        setrlimit(Resource::Nofile, Rlimit { current, maximum })
    };
    // A system may have a bound of its own below the hard limit.
    if raise(wanted).or_else(|_| raise(need)).is_err() && !is_enough(limit.current) {
        return refused(limit.current);
    }
    Ok(())
}

/// How many connections a replica holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionBounds {
    /// In all.
    pub connections: usize,
    /// Of one client address: an IPv4 address or an IPv6 network of 64 bits. 0 for no bound.
    pub per_address: usize,
}

/// The two steps of a stop.
#[derive(Clone, Debug, Default)]
pub struct Stop {
    /// The replica will stop: an HTTP/1 answer tells its client to open another connection.
    pub leaving: CancellationToken,
    /// Nothing is accepted any more, and each connection ends with what it has open.
    pub finish: CancellationToken,
    /// What is still open is dropped.
    pub cut: CancellationToken,
}

/// The connections of each client address.
#[derive(Debug)]
struct Clients {
    bound: usize,
    held: Mutex<Counted>,
}

#[derive(Debug, Default)]
struct Counted {
    of: AHashMap<IpAddr, usize>,
    said: Option<Instant>,
}

/// One connection of a client address, until dropped.
#[derive(Debug)]
struct Entered {
    clients: Arc<Clients>,
    client: IpAddr,
}

/// What counts as one client: whoever has an IPv6 address has the 64 bits below its network.
fn client_of(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V4(address) => IpAddr::V4(address),
        IpAddr::V6(address) => {
            IpAddr::V6(Ipv6Addr::from_bits(address.to_bits() & (u128::MAX << 64)))
        }
    }
}

impl Clients {
    /// A place for one more connection of `address`; none where it has all it may.
    fn enter(self: &Arc<Self>, address: IpAddr) -> Option<Entered> {
        let client = client_of(address);
        let mut held = self.held.lock();
        let open = held.of.entry(client).or_default();
        if *open < self.bound {
            *open += 1;
            return Some(Entered {
                clients: Arc::clone(self),
                client,
            });
        }
        let open = *open;
        if held.said.is_none_or(|at| at.elapsed() >= LOG_PERIOD) {
            held.said = Some(Instant::now());
            drop(held);
            tracing::warn!(%client, open, "a client address has too many connections: the next ones are closed");
        }
        None
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        let mut held = self.clients.held.lock();
        if let Some(open) = held.of.get_mut(&self.client) {
            *open -= 1;
            if *open == 0 {
                held.of.remove(&self.client);
            }
        }
    }
}

/// Counts the connection as open.
#[derive(Debug)]
struct Open;

impl Open {
    fn new() -> Self {
        API_METRICS.connections.inc();
        Open
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        API_METRICS.connections.dec();
    }
}

/// Serves `router` on what `listener` accepts, until the stop has let the last connection end or
/// has cut it. Each request carries its [`HopPeer`].
pub async fn serve(
    mut listener: HopListener,
    router: Router,
    bounds: ConnectionBounds,
    stop: Stop,
) -> io::Result<()> {
    let slots = Arc::new(Semaphore::new(bounds.connections));
    let clients = Arc::new(Clients {
        bound: bounds.per_address,
        held: Mutex::default(),
    });
    let tasks = TaskTracker::new();
    let mut lost = false;
    loop {
        // The place comes first: a connection past the bound waits where it costs nothing here.
        let place = match Arc::clone(&slots).try_acquire_owned() {
            Ok(place) => Ok(place),
            Err(_) => {
                API_METRICS.connection_waits_total.inc();
                tokio::select! {
                    place = Arc::clone(&slots).acquire_owned() => place,
                    () = stop.finish.cancelled() => break,
                }
            }
        };
        let accepted = tokio::select! {
            biased;
            () = stop.finish.cancelled() => break,
            accepted = listener.accept() => accepted,
        };
        let (Ok(place), Some(HopConnection { stream, peer })) = (place, accepted) else {
            lost = true;
            break;
        };
        let is_client = bounds.per_address > 0 && !peer.has_certificate();
        let entered = is_client.then(|| clients.enter(peer.address.ip()));
        if let Some(None) = entered {
            API_METRICS.connections_refused_total.inc();
            continue;
        }
        let (router, stop) = (router.clone(), stop.clone());
        tasks.spawn(async move {
            let _held = (place, entered, Open::new());
            connection(stream, peer, router, stop).await;
        });
    }
    drop(listener);
    tasks.close();
    tasks.wait().await;
    if lost {
        return Err(io::Error::other("the listener accepts no more"));
    }
    Ok(())
}

/// What a connection's time is up for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Due {
    /// The head of a request takes too long.
    Head,
    /// No request is open.
    Idle,
    /// The client takes nothing.
    Stuck,
    /// Nothing yet: look again.
    Look,
}

/// What moved on a connection. Times are milliseconds since it opened, and one more; 0 is never.
#[derive(Debug)]
struct Activity {
    opened: Instant,
    is_h2: bool,
    /// The requests whose answers have not been sent.
    open: AtomicUsize,
    /// Since when no request is open.
    quiet: AtomicU64,
    /// Since when a head is under way.
    head: AtomicU64,
    /// Since when what is written waits for the client.
    stuck: AtomicU64,
}

impl Activity {
    fn new(is_h2: bool) -> Arc<Self> {
        Arc::new(Activity {
            opened: Instant::now(),
            is_h2,
            open: AtomicUsize::new(0),
            quiet: AtomicU64::new(1),
            head: AtomicU64::new(0),
            stuck: AtomicU64::new(0),
        })
    }

    fn now(&self) -> u64 {
        let since = self.opened.elapsed().as_millis();
        u64::try_from(since).unwrap_or(u64::MAX - 1) + 1
    }

    fn at(&self, noted: u64, bound: Duration) -> Instant {
        self.opened + Duration::from_millis(noted - 1) + bound
    }

    /// When the connection's time is up if nothing more happens, and why.
    fn due(&self) -> (Instant, Due) {
        let stuck = self.stuck.load(Ordering::Relaxed);
        if stuck != 0 {
            return (self.at(stuck, STUCK), Due::Stuck);
        }
        if self.open.load(Ordering::Relaxed) > 0 {
            // An HTTP/2 answer ends in a task of its own, which does not wake the connection's.
            return (Instant::now() + IDLE / 2, Due::Look);
        }
        let head = self.head.load(Ordering::Relaxed);
        if head != 0 {
            return (self.at(head, HEAD), Due::Head);
        }
        (self.at(self.quiet.load(Ordering::Relaxed), IDLE), Due::Idle)
    }

    /// Bytes came. Of an HTTP/1 connection with no request open they begin a head.
    fn read(&self) {
        if !self.is_h2
            && self.open.load(Ordering::Relaxed) == 0
            && self.head.load(Ordering::Relaxed) == 0
        {
            self.head.store(self.now(), Ordering::Relaxed);
        }
    }

    fn wrote(&self, waits: bool) {
        if !waits {
            if self.stuck.load(Ordering::Relaxed) != 0 {
                self.stuck.store(0, Ordering::Relaxed);
            }
        } else if self.stuck.load(Ordering::Relaxed) == 0 {
            self.stuck.store(self.now(), Ordering::Relaxed);
        }
    }

    fn begin(self: &Arc<Self>) -> Exchange {
        self.open.fetch_add(1, Ordering::Relaxed);
        self.head.store(0, Ordering::Relaxed);
        Exchange(Arc::clone(self))
    }
}

/// A request that is open, until dropped.
#[derive(Debug)]
struct Exchange(Arc<Activity>);

impl Drop for Exchange {
    fn drop(&mut self) {
        self.0.quiet.store(self.0.now(), Ordering::Relaxed);
        self.0.open.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The socket of a connection, which notes what moves on it.
#[derive(Debug)]
struct Socket {
    stream: HopStream,
    activity: Arc<Activity>,
}

impl AsyncRead for Socket {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        ready!(Pin::new(&mut this.stream).poll_read(cx, buf))?;
        if buf.filled().len() > before {
            this.activity.read();
        }
        Poll::Ready(Ok(()))
    }
}

impl Socket {
    fn noted<T>(&self, written: Poll<T>) -> Poll<T> {
        self.activity.wrote(written.is_pending());
        written
    }
}

impl AsyncWrite for Socket {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let written = Pin::new(&mut this.stream).poll_write(cx, buf);
        this.noted(written)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let flushed = Pin::new(&mut this.stream).poll_flush(cx);
        this.noted(flushed)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().stream).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let written = Pin::new(&mut this.stream).poll_write_vectored(cx, bufs);
        this.noted(written)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }
}

/// Answers the requests of one connection.
#[derive(Clone)]
struct Requests {
    router: Router,
    peer: HopPeer,
    activity: Arc<Activity>,
    leaving: CancellationToken,
    unread: Unread,
}

impl hyper::service::Service<Request<Incoming>> for Requests {
    type Response = Response<Guarded<Exchange>>;
    type Error = Infallible;
    type Future =
        Pin<Box<dyn Future<Output = std::result::Result<Self::Response, Infallible>> + Send>>;

    fn call(&self, request: Request<Incoming>) -> Self::Future {
        let exchange = self.activity.begin();
        let leaving = (request.version() < Version::HTTP_2).then(|| self.leaving.clone());
        let mut request = self.unread.watch(request).map(Body::new);
        request.extensions_mut().insert(self.peer.clone());
        let answer = self.router.clone().oneshot(request);
        let unread = self.unread.clone();
        Box::pin(async move {
            let mut answer = unread.answer(answer.await?);
            if leaving.is_some_and(|leaving| leaving.is_cancelled()) {
                answer
                    .headers_mut()
                    .insert(header::CONNECTION, HeaderValue::from_static("close"));
            }
            Ok(answer.map(|body| Guarded::new(body, exchange)))
        })
    }
}

fn builder() -> auto::Builder<TokioExecutor> {
    let mut builder = auto::Builder::new(TokioExecutor::new());
    builder
        .http1()
        .timer(TokioTimer::new())
        // This loop bounds the head; the library's bound would count the time before it too.
        .header_read_timeout(None)
        .max_buf_size(HEAD_BYTES);
    builder
        .http2()
        .timer(TokioTimer::new())
        .max_concurrent_streams(STREAMS)
        .max_header_list_size(HEAD_BYTES as u32)
        .keep_alive_interval(PING.0)
        .keep_alive_timeout(PING.1);
    builder
}

/// Whether the client of `stream` speaks HTTP/2: by the protocol TLS chose, or by the first bytes
/// of a cleartext connection, which begin no HTTP/1 request. None where it sent nothing in time.
async fn speaks_h2(stream: &HopStream, peer: &HopPeer) -> Option<bool> {
    let HopStream::Cleartext(stream) = stream else {
        return Some(peer.speaks_h2());
    };
    let mut first = [0; 3];
    match tokio::time::timeout(IDLE, stream.peek(&mut first)).await {
        Ok(Ok(read)) if read > 0 => Some(&first == b"PRI"),
        _ => None,
    }
}

async fn connection(stream: HopStream, peer: HopPeer, router: Router, stop: Stop) {
    let is_h2 = tokio::select! {
        is_h2 = speaks_h2(&stream, &peer) => is_h2,
        () = stop.finish.cancelled() => return,
    };
    let Some(is_h2) = is_h2 else { return };
    let activity = Activity::new(is_h2);
    let unread = Unread::default();
    let requests = Requests {
        router,
        peer,
        activity: Arc::clone(&activity),
        leaving: stop.leaving,
        unread: unread.clone(),
    };
    let socket = Socket {
        stream,
        activity: Arc::clone(&activity),
    };
    let socket = LingerIo::new(socket, unread);
    let builder = builder();
    let mut served = pin!(builder.serve_connection(TokioIo::new(socket), requests));
    let mut finish = pin!(stop.finish.cancelled());
    let mut cut = pin!(stop.cut.cancelled());
    let mut timer: Pin<Box<Sleep>> = Box::pin(sleep_until(activity.due().0));
    // Set once the connection was told to close: when it must have.
    let mut closing: Option<Instant> = None;
    let mut finishing = false;
    poll_fn(|cx| {
        if cut.as_mut().poll(cx).is_ready() {
            return Poll::Ready(());
        }
        if !finishing && finish.as_mut().poll(cx).is_ready() {
            finishing = true;
            served.as_mut().graceful_shutdown();
        }
        loop {
            if served.as_mut().poll(cx).is_ready() {
                return Poll::Ready(());
            }
            let (at, due) = match closing {
                Some(at) => (at, Due::Stuck),
                None => activity.due(),
            };
            if at < timer.deadline() || timer.is_elapsed() {
                timer.as_mut().reset(at);
            }
            ready!(timer.as_mut().poll(cx));
            if Instant::now() < at {
                // The timer was set for something that has ended since.
                timer.as_mut().reset(at);
                ready!(timer.as_mut().poll(cx));
            }
            match due {
                Due::Look => timer.as_mut().reset(Instant::now() + IDLE / 2),
                Due::Idle => {
                    closing = Some(Instant::now() + CLOSE);
                    served.as_mut().graceful_shutdown();
                }
                Due::Head | Due::Stuck => return Poll::Ready(()),
            }
        }
    })
    .await;
}

#[cfg(test)]
#[path = "listen.test.rs"]
mod tests;
