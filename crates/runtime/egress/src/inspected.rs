//! The inspected HTTP/1 connection of a guest: each request judged by its host, and sent on over
//! an upstream connection that is kept between them.
//!
//! - The guest's connection waits [`HEAD_WITHIN`] for the head of a request, from its start or from
//!   the end of the last answer: past it a head that never ends and a connection that nobody uses
//!   give their places back.
//! - A denied request is answered at once, whether or not the connect that its flow began with has
//!   an answer. Where that connect fails, the request that needs it gets one `502`.
//! - A kept upstream connection may end as a request goes out on it. A request that was not
//!   written is sent again over a new one, and so is one that was, where its method may be repeated
//!   and it has no body; no request is sent three times.
//! - A server may answer before it has read the request's body. The library reads the guest's next
//!   request only past that body, so an upstream connection that does not take the rest within
//!   [`UNREAD`] ends, and the guest's ends with it, once its answer is whole.
//! - A live update finds a request under way by what that request proved, and a connection between
//!   two requests goes on: the next is judged by the policy that stands then.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use agentrun_network_policy::Audit;
use bytes::Bytes;
use http::{Method, Request, Response, StatusCode};
use http_body_util::BodyExt;
use http_body_util::combinators::BoxBody;
use hyper::body::Incoming;
use hyper::client::conn::http1::SendRequest;
use hyper_util::rt::{TokioIo, TokioTimer};
use parking_lot::Mutex;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::task::AbortOnDropHandle;

use crate::audit::{AuditEvent, AuditProtocol, AuditRecord};
use crate::cache::DnsTransport;
use crate::flow::{Connecting, FlowContext, FlowEnd, Prefixed, Upstream};
use crate::http1::{self, HttpClaim, RequestHost};
use crate::judge::{Denial, VerifiedName};
use crate::live::{LiveFlowRef, Proof};
use crate::metrics::FlowKind;
use crate::relay::Broken;

/// The most bytes the HTTP library buffers on each side of a connection, and so the longest head of
/// a request: with it a connection whose two ends read nothing stays within its two places.
pub const HTTP_BUFFER_BYTES: usize = 32 * 1024;

/// How long the head of a request may take: also how long a connection stays that nobody uses.
pub const HEAD_WITHIN: Duration = Duration::from_secs(60);

/// How long a kept upstream connection may be unused before the next request takes a new one:
/// shorter than the usual limits of servers, which end it at that moment.
const KEPT: Duration = Duration::from_secs(4);

/// How long an upstream connection has to take what is left of a request's body once its answer has
/// ended, or once another request waits for it.
const UNREAD: Duration = Duration::from_secs(1);

/// How often a guest's connection is looked at: the library does not read it, and so does not see
/// its reset, while the request before waits for its server.
const LOOK_EVERY: Duration = Duration::from_secs(5);

type Body = BoxBody<Bytes, hyper::Error>;

/// The upstream side of a guest's connection.
struct Kept<S> {
    /// The connect the flow began with, until a request needs it.
    early: Option<Connecting<S>>,
    sender: Option<SendRequest<Body>>,
}

/// What of a guest's connection is seen beside its present request.
#[derive(Default)]
struct Exchange {
    /// The task that carries the upstream connection. It ends with the guest's connection, whatever
    /// the upstream does: a server that stops reading would keep it, its socket and its buffers,
    /// while the flow's places are free again.
    driver: Mutex<Option<AbortOnDropHandle<Result<(), hyper::Error>>>>,
    /// Whether the body of the last request that went upstream is still to be read: also which
    /// request that is.
    unread: Mutex<Arc<AtomicBool>>,
    /// When the last answer ended.
    ended: Mutex<Option<Instant>>,
    answered: Notify,
}

impl Exchange {
    /// Ends each upstream connection that does not take the rest of a request whose answer ended.
    async fn end_unread(&self) {
        loop {
            self.answered.notified().await;
            let unread = Arc::clone(&self.unread.lock());
            if unread.load(Ordering::Acquire) {
                tokio::time::sleep(UNREAD).await;
                if unread.load(Ordering::Acquire) {
                    self.driver.lock().take();
                }
            }
        }
    }
}

/// The body of a request, its trailers discarded.
struct Upload {
    body: Incoming,
    unread: Arc<AtomicBool>,
}

impl hyper::body::Body for Upload {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<hyper::body::Frame<Bytes>, hyper::Error>>> {
        loop {
            match Pin::new(&mut self.body).poll_frame(cx) {
                Poll::Ready(Some(Ok(frame))) if !frame.is_data() => continue,
                Poll::Ready(Some(Ok(frame))) => return Poll::Ready(Some(Ok(frame))),
                Poll::Ready(ended) => {
                    self.unread.store(false, Ordering::Release);
                    return Poll::Ready(ended);
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        self.unread.store(false, Ordering::Release);
    }
}

/// The body of an answer: its end is told, and whether it broke off.
struct Answer {
    body: Incoming,
    exchange: Arc<Exchange>,
    broken: Arc<AtomicBool>,
    /// The request it answers.
    request: Arc<AtomicBool>,
    /// The connection among the admission's live flows, and what it proves between two requests.
    between: Option<(LiveFlowRef, Proof)>,
}

impl hyper::body::Body for Answer {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<hyper::body::Frame<Bytes>, hyper::Error>>> {
        let frame = Pin::new(&mut self.body).poll_frame(cx);
        if matches!(frame, Poll::Ready(Some(Err(_)))) {
            self.broken.store(true, Ordering::Relaxed);
        }
        frame
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        self.body.size_hint()
    }
}

impl Drop for Answer {
    fn drop(&mut self) {
        *self.exchange.ended.lock() = Some(Instant::now());
        if let Some((live, proof)) = self.between.take()
            && Arc::ptr_eq(&self.request, &self.exchange.unread.lock())
        {
            live.prove(proof);
        }
        self.exchange.answered.notify_one();
    }
}

/// An allowed request, whose end is recorded once its answer begins, or once nobody waits for it.
struct Asked<'a, U: Upstream, T: DnsTransport + 'static> {
    context: &'a FlowContext<U, T>,
    method: String,
    path: String,
    started: Instant,
    /// The status of its answer, or why it has none; nothing while it waits.
    end: Option<Result<u16, &'static str>>,
}

impl<U: Upstream, T: DnsTransport + 'static> Drop for Asked<'_, U, T> {
    fn drop(&mut self) {
        let context = self.context;
        let end = self.end.unwrap_or_else(|| {
            Err(match context.is_cut() {
                true => Broken::Cut.as_str(),
                false => Broken::Reset.as_str(),
            })
        });
        context.record(AuditEvent::End, AuditProtocol::Http, |record| {
            record.method = Some(std::mem::take(&mut self.method));
            record.path = Some(std::mem::take(&mut self.path));
            record.status = end.ok();
            record.reason = end.err();
            record.duration = Some(self.started.elapsed().as_millis() as u64);
        });
    }
}

impl<U: Upstream, T: DnsTransport + 'static> FlowContext<U, T> {
    /// Serves a connection recognized as HTTP, whose first bytes are `prefix`, to its end.
    pub(crate) async fn http<C>(
        &self,
        client: C,
        prefix: Vec<u8>,
        early: Option<Connecting<U::Stream>>,
    ) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        // The library's buffers of both sides beside the sockets': twice what a place stands for.
        let _second = match self.admission.budget.flows.take() {
            Ok(permit) => permit,
            Err(refusal) => return self.limited(FlowKind::Http, refusal),
        };
        let exchange = Arc::new(Exchange::default());
        let kept = tokio::sync::Mutex::new(Kept {
            early,
            sender: None,
        });
        let service = hyper::service::service_fn(|request: Request<Incoming>| async {
            let mut kept = kept.lock().await;
            let answer = self.request(request, &mut kept, &exchange).await;
            Ok::<_, std::convert::Infallible>(answer)
        });
        let serving = hyper::server::conn::http1::Builder::new()
            .half_close(true)
            .timer(TokioTimer::new())
            .header_read_timeout(HEAD_WITHIN)
            .max_buf_size(HTTP_BUFFER_BYTES)
            .serve_connection(TokioIo::new(Prefixed::new(prefix, client)), service);
        tokio::select! {
            _ = serving => {}
            () = exchange.end_unread() => {}
            () = self.guest_is_gone() => self.course.broken.store(true, Ordering::Relaxed),
        }
        FlowEnd::Http
    }

    /// Waits until the guest's connection was reset.
    async fn guest_is_gone(&self) {
        let Some(live) = &self.live else {
            return std::future::pending().await;
        };
        while !live.guest_is_gone() {
            tokio::time::sleep(LOOK_EVERY).await;
        }
    }

    /// What a request claims, verified, by the policy that stands once its name is resolved.
    async fn verify_http(&self, claim: &HttpClaim) -> Result<Option<VerifiedName>, Denial> {
        self.ready().await;
        self.judge().claimed_http(claim, self.original)?;
        let resolved = match &claim.host {
            RequestHost::Name(name) => self.resolve(name).await,
            RequestHost::Address(_) => Arc::default(),
        };
        self.ready().await;
        self.judge().http(claim, self.original, &resolved)
    }

    async fn request(
        &self,
        request: Request<Incoming>,
        kept: &mut Kept<U::Stream>,
        exchange: &Arc<Exchange>,
    ) -> Response<Body> {
        let started = Instant::now();
        let (mut head, body) = request.into_parts();
        let claim =
            match http1::check_request(&head.method, &head.uri, head.version, &mut head.headers) {
                Ok(claim) => claim,
                Err(refusal) => {
                    self.refused(FlowKind::Http, Denial::Protocol(refusal.as_str()));
                    return answer(StatusCode::BAD_REQUEST, refusal.as_str());
                }
            };
        // The name a request's record carries is its normalized host; an address literal is
        // the record's address and no name.
        let tell = |record: &mut AuditRecord| {
            record.name = match &claim.host {
                RequestHost::Name(name) => Some(name.as_str().to_owned()),
                RequestHost::Address(_) => None,
            };
            record.method = Some(head.method.to_string());
            record.path = Some(head.uri.path().to_owned());
        };
        let verified = match self.verify_http(&claim).await {
            Ok(verified) => verified,
            Err(denial) => {
                self.refused_of(FlowKind::Http, denial, tell);
                return answer(StatusCode::FORBIDDEN, denial.as_str());
            }
        };
        // Until its answer ends, the connection goes by what this request proved.
        self.prove(self.verified(verified));
        self.allowed(FlowKind::Http, |record| {
            tell(record);
            if self.judge().policy.audit() == Audit::Full {
                let names = head.headers.keys();
                record.headers = Some(names.map(|name| name.as_str().to_owned()).collect());
            }
        });
        let mut asked = self.is_audited().then(|| Asked {
            context: self,
            method: head.method.to_string(),
            path: head.uri.path().to_owned(),
            started,
            end: None,
        });
        let mut ended = |end| {
            if let Some(asked) = &mut asked {
                asked.end = Some(end);
            }
        };
        head.uri = match claim.target.parse() {
            Ok(uri) => uri,
            Err(_) => {
                self.prove(self.reached());
                ended(Err("http_target"));
                return answer(StatusCode::BAD_REQUEST, "http_target");
            }
        };
        let unread = Arc::new(AtomicBool::new(!hyper::body::Body::is_end_stream(&body)));
        // A request without a body whose method changes nothing, or the same thing once more.
        let mut repeat = (!unread.load(Ordering::Acquire) && may_repeat(&head.method))
            .then(|| (head.clone(), empty()));
        *exchange.unread.lock() = Arc::clone(&unread);
        let mut outbound = Request::from_parts(head, Upload { body, unread }.boxed());
        let failed = loop {
            let was_kept = match self.upstream_of(kept, exchange).await {
                Ok(was_kept) => was_kept,
                Err(_) => break "upstream_unreachable",
            };
            let Some(sender) = kept.sender.as_mut() else {
                break "upstream_unreachable";
            };
            let mut error = match sender.try_send_request(outbound).await {
                Ok(response) => {
                    ended(Ok(response.status().as_u16()));
                    return self.answered(response, exchange);
                }
                Err(error) => error,
            };
            kept.sender = None;
            exchange.driver.lock().take();
            let unsent = error.take_message();
            let again = unsent.or_else(|| {
                let (head, body) = repeat.take()?;
                Some(Request::from_parts(head, body))
            });
            // A new connection that fails is the server's answer, and so is a second failure: that
            // one's connection is new.
            match again.filter(|_| was_kept) {
                Some(again) => outbound = again,
                None => break "upstream_failed",
            }
        };
        self.prove(self.reached());
        ended(Err(failed));
        answer(StatusCode::BAD_GATEWAY, failed)
    }

    /// Sees that `kept` holds an upstream connection that takes a request; answers whether it is
    /// the one of the request before.
    async fn upstream_of(
        &self,
        kept: &mut Kept<U::Stream>,
        exchange: &Exchange,
    ) -> io::Result<bool> {
        let ended = *exchange.ended.lock();
        let unused = ended.is_some_and(|ended| ended.elapsed() >= KEPT);
        if self.is_left_behind() {
            kept.early = None;
            kept.sender = None;
        }
        if let Some(sender) = kept.sender.as_mut()
            && !unused
        {
            // A connection that its upstream ends after an answer may not be known to be closed
            // yet: it says so once it is asked to take a request.
            let ready = tokio::time::timeout(UNREAD, sender.ready()).await;
            if ready.is_ok_and(|ready| ready.is_ok()) {
                return Ok(true);
            }
        }
        kept.sender = None;
        exchange.driver.lock().take();
        let stream = match kept.early.take() {
            Some(connect) => connect.await.map_err(io::Error::other)??,
            None => self.reach(self.original).await?,
        };
        let (sender, connection) = hyper::client::conn::http1::Builder::new()
            .max_buf_size(HTTP_BUFFER_BYTES)
            .handshake(TokioIo::new(stream))
            .await
            .map_err(io::Error::other)?;
        let driver = AbortOnDropHandle::new(self.admission.tasks.spawn(connection));
        *exchange.driver.lock() = Some(driver);
        kept.sender = Some(sender);
        Ok(false)
    }

    fn answered(&self, response: Response<Incoming>, exchange: &Arc<Exchange>) -> Response<Body> {
        let (mut head, body) = response.into_parts();
        // The version is this hop's: an upstream's HTTP/1.0 would end the guest's connection.
        head.version = http::Version::HTTP_11;
        http1::response_headers(&mut head.headers);
        let live = self.live.as_ref();
        let body = Answer {
            body,
            exchange: Arc::clone(exchange),
            broken: Arc::clone(&self.course.broken),
            request: Arc::clone(&exchange.unread.lock()),
            between: live.map(|live| (LiveFlowRef::clone(live), self.reached())),
        };
        Response::from_parts(head, body.boxed())
    }
}

/// Whether a request of `method` that may have been carried out may be sent again.
fn may_repeat(method: &Method) -> bool {
    [
        Method::GET,
        Method::HEAD,
        Method::OPTIONS,
        Method::TRACE,
        Method::PUT,
        Method::DELETE,
    ]
    .contains(method)
}

fn empty() -> Body {
    http_body_util::Empty::new()
        .map_err(|never| match never {})
        .boxed()
}

fn answer(status: StatusCode, reason: &'static str) -> Response<Body> {
    let body = http_body_util::Full::new(Bytes::from_static(reason.as_bytes()))
        .map_err(|never| match never {})
        .boxed();
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response
}

#[cfg(test)]
#[path = "inspected.test.rs"]
mod tests;
