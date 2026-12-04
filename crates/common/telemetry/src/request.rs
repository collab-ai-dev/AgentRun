//! Request IDs and the request series of a process's HTTP edge.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use agentrun_identity::{RequestId, Uuid};
use agentrun_metrics::{
    Collection, Descriptor, LabelSet, MetricFamily, ShardedCounter, ShardedHistogram,
};
use http::header::{HeaderMap, HeaderValue};
use http::{Request, Response};
use tower::{Layer, Service};

use crate::events::{EdgeEvent, EventSeries};

/// The header that carries a request's ID, in and out.
pub const REQUEST_ID_HEADER: &str = "x-agentrun-request-id";

/// The longest inbound ID text read.
const MAX_INBOUND_ID: usize = 256;

tokio::task_local! {
    static CURRENT_REQUEST: RequestId;
}

/// What became of a request's inbound ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboundId {
    /// The request carried a UUID, which is kept.
    Kept,
    /// The request carried none; a UUIDv7 was minted.
    Minted,
    /// The request carried something that is not a UUID; a UUIDv7 was minted in its place, and
    /// the process counts `invalid_request_id`.
    Replaced,
}

/// The ID of a request whose header is `value`: a UUID in any of its standard spellings is kept;
/// otherwise a UUIDv7 is minted.
pub fn request_id_from_header(value: Option<&HeaderValue>) -> (RequestId, InboundId) {
    let Some(value) = value else {
        return (RequestId::new_v7(), InboundId::Minted);
    };
    let parsed = (value.len() <= MAX_INBOUND_ID)
        .then(|| value.to_str().ok())
        .flatten()
        .and_then(|text| uuid::Uuid::try_parse(text.trim()).ok());
    match parsed {
        Some(uuid) => (
            RequestId::from_uuid(Uuid::from_bytes(*uuid.as_bytes())),
            InboundId::Kept,
        ),
        None => (RequestId::new_v7(), InboundId::Replaced),
    }
}

/// The ID of the request this task serves, if it serves one.
pub fn current_request_id() -> Option<RequestId> {
    CURRENT_REQUEST.try_with(|id| *id).ok()
}

/// The ID of the request this task serves, or a new one for background work.
pub fn request_id_or_new() -> RequestId {
    current_request_id().unwrap_or_else(RequestId::new_v7)
}

/// Runs `future` as the work of request `id`: [`current_request_id`] answers `id` inside it.
pub async fn with_request_id<F: Future>(id: RequestId, future: F) -> F::Output {
    CURRENT_REQUEST.scope(id, future).await
}

/// Writes the ID of the request this task serves into the headers of a nested client call;
/// background work writes nothing.
pub fn propagate_request_id(headers: &mut HeaderMap) {
    if let Some(id) = current_request_id() {
        headers.insert(REQUEST_ID_HEADER, header_value(id));
    }
}

fn header_value(id: RequestId) -> HeaderValue {
    // The 32 lowercase hex digits of an ID are always a valid header value.
    HeaderValue::try_from(id.to_string()).unwrap_or(HeaderValue::from_static(""))
}

/// The class of an HTTP status, the label of `http_requests_total`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum StatusClass {
    /// 1xx, and any status below 200.
    #[label(value = "1xx")]
    Informational,
    /// 2xx.
    #[label(value = "2xx")]
    Success,
    /// 3xx.
    #[label(value = "3xx")]
    Redirection,
    /// 4xx.
    #[label(value = "4xx")]
    ClientError,
    /// 5xx, and any status above 599.
    #[label(value = "5xx")]
    ServerError,
}

impl StatusClass {
    /// The class of `status`.
    pub const fn of(status: u16) -> Self {
        match status {
            0..=199 => StatusClass::Informational,
            200..=299 => StatusClass::Success,
            300..=399 => StatusClass::Redirection,
            400..=499 => StatusClass::ClientError,
            _ => StatusClass::ServerError,
        }
    }
}

/// The bucket edges of `http_request_duration_seconds`: 1 ms to 1 s.
pub const HTTP_EDGES: [f64; 7] = [0.001, 0.005, 0.01, 0.05, 0.1, 0.5, 1.0];

/// The shards of the request series: every worker thread updates them.
pub const HTTP_SHARDS: usize = 16;

/// The descriptor of `agentrun_http_requests_total`.
pub const HTTP_REQUESTS_TOTAL: Descriptor = Descriptor::new(
    "agentrun_http_requests_total",
    "HTTP requests answered, by status class",
);

/// The descriptor of `agentrun_http_request_duration_seconds`.
pub const HTTP_REQUEST_DURATION_SECONDS: Descriptor = Descriptor::new(
    "agentrun_http_request_duration_seconds",
    "The time from a request's arrival to its answer's head",
);

/// The request series every service process exports: `http_requests_total{status_class}` and
/// `http_request_duration_seconds`, sharded so they do not slow with the thread count.
pub struct RequestSeries {
    requests: ShardedCounter<HTTP_SHARDS, StatusClass, { StatusClass::CARDINALITY }>,
    duration: ShardedHistogram<HTTP_SHARDS, 7>,
}

impl RequestSeries {
    /// The series under their standard names.
    pub const fn new() -> Self {
        Self::with_descriptors(HTTP_REQUESTS_TOTAL, HTTP_REQUEST_DURATION_SECONDS)
    }

    /// The series under the names a process's area gives them.
    pub const fn with_descriptors(requests: Descriptor, duration: Descriptor) -> Self {
        Self {
            requests: ShardedCounter::new(requests),
            duration: ShardedHistogram::new(duration, &HTTP_EDGES),
        }
    }

    /// Counts one answered request of `status` that took `elapsed`.
    #[inline]
    pub fn record(&self, status: u16, elapsed: Duration) {
        self.requests.with(StatusClass::of(status)).inc();
        self.duration.observe_duration(elapsed);
    }

    /// The requests answered with a status of `class`.
    pub fn answered(&self, class: StatusClass) -> u64 {
        self.requests.get(class)
    }

    /// The requests timed.
    pub fn timed(&self) -> u64 {
        self.duration.count()
    }
}

impl Default for RequestSeries {
    fn default() -> Self {
        Self::new()
    }
}

impl Collection for RequestSeries {
    fn visit<'a>(&'a self, visitor: &mut dyn FnMut(&'a dyn MetricFamily)) {
        visitor(&self.requests);
        visitor(&self.duration);
    }
}

impl fmt::Debug for RequestSeries {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestSeries")
            .field("requests", &self.requests.descriptor().name())
            .field("duration", &self.duration.descriptor().name())
            .finish()
    }
}

/// What counts a replaced inbound request ID: the process's [`EventSeries`], whose event set
/// names `invalid_request_id`.
pub trait InvalidIdCounter: Send + Sync {
    /// Counts one replaced inbound request ID.
    fn count_invalid_request_id(&self);
}

impl<E: EdgeEvent, const N: usize> InvalidIdCounter for EventSeries<E, N> {
    fn count_invalid_request_id(&self) {
        self.record_invalid_request_id();
    }
}

/// The edge of an HTTP service: each request gets its ID (kept or minted, and echoed in the
/// answer), runs with it as the task's request, and is counted and timed in the request series
/// when its answer's head is ready. A replaced inbound ID is counted as the process's
/// `invalid_request_id` event.
#[derive(Clone, Copy)]
pub struct RequestLayer {
    series: &'static RequestSeries,
    events: &'static dyn InvalidIdCounter,
}

impl RequestLayer {
    /// The layer over `series`, counting replaced IDs in `events`.
    pub const fn new(
        series: &'static RequestSeries,
        events: &'static dyn InvalidIdCounter,
    ) -> Self {
        Self { series, events }
    }
}

impl fmt::Debug for RequestLayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestLayer")
            .field("series", self.series)
            .finish_non_exhaustive()
    }
}

impl<S> Layer<S> for RequestLayer {
    type Service = RequestService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        RequestService {
            inner,
            layer: *self,
        }
    }
}

/// The service [`RequestLayer`] makes.
#[derive(Clone)]
pub struct RequestService<S> {
    inner: S,
    layer: RequestLayer,
}

impl<S> fmt::Debug for RequestService<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RequestService")
            .field("layer", &self.layer)
            .finish_non_exhaustive()
    }
}

impl<S, ReqBody, ResBody> Service<Request<ReqBody>> for RequestService<S>
where
    S: Service<Request<ReqBody>, Response = Response<ResBody>>,
    S::Future: Send + 'static,
    S::Error: Send + 'static,
    ResBody: Send + 'static,
{
    type Response = Response<ResBody>;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, mut request: Request<ReqBody>) -> Self::Future {
        let started = Instant::now();
        let (id, inbound) = request_id_from_header(request.headers().get(REQUEST_ID_HEADER));
        if inbound == InboundId::Replaced {
            self.layer.events.count_invalid_request_id();
        }
        request.extensions_mut().insert(id);
        let series = self.layer.series;
        // The inner service starts inside the request's scope too.
        let answer = CURRENT_REQUEST.sync_scope(id, || self.inner.call(request));
        Box::pin(CURRENT_REQUEST.scope(id, async move {
            let answer = answer.await;
            match answer {
                Ok(mut response) => {
                    series.record(response.status().as_u16(), started.elapsed());
                    response
                        .headers_mut()
                        .insert(REQUEST_ID_HEADER, header_value(id));
                    Ok(response)
                }
                Err(error) => {
                    series.record(500, started.elapsed());
                    Err(error)
                }
            }
        }))
    }
}

#[cfg(test)]
#[path = "request.test.rs"]
mod tests;
