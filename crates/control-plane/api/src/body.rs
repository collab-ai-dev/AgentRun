//! Reading request bodies.
//!
//! The gate of a route reads the head only. It leaves [`BodyRules`] in the request, and the
//! handler's [`Received`] argument reads the body by them: at most the route's limit, in a bounded
//! time, and out of a memory whose shares are counted. One caller cannot fill the memory the
//! others need, and a caller nobody knows never gets here.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use agentrun_error::{HttpStatus, OperationKind, PublicAnswer, PublicCode};
use agentrun_identity::TenantId;
use ahash::AHashMap;
use axum::body::{Body, Bytes, HttpBody};
use axum::extract::{FromRequest, Request};
use axum::http::header;
use axum::response::Response;
use http_body_util::BodyExt;
use parking_lot::Mutex;

use crate::error::ApiError;

/// A small document: a verb, a lease, one record.
pub const SMALL: usize = 64 << 10;

/// A document that holds an environment, a policy or a template: 128 KiB of values take up to six
/// times that once JSON has escaped them.
pub const DOCUMENT: usize = 1 << 20;

/// A body with the manifest or the object copies of an artifact: a template's registration, a
/// node's commit of an archive or a replica. 16,384 blobs take 3 MiB. The store accepts the same.
pub const COMMIT: usize = 8 << 20;

/// The time a body has to arrive: this long, and one second more for each [`STEP`] it holds.
const ARRIVES: Duration = Duration::from_secs(30);

/// How many bytes are taken out of the memory at a time.
const STEP: usize = 64 << 10;

/// The body of an answer, with a guard that is dropped when the body is.
#[derive(Debug)]
pub struct Guarded<G> {
    body: Body,
    _guard: G,
}

impl<G> Guarded<G> {
    /// `body` with its `guard`.
    pub fn new(body: Body, guard: G) -> Self {
        Guarded {
            body,
            _guard: guard,
        }
    }
}

impl<G: Unpin> HttpBody for Guarded<G> {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<hyper::body::Frame<Bytes>, axum::Error>>> {
        Pin::new(&mut self.get_mut().body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        self.body.size_hint()
    }
}

/// Whose share of the memory a body is held in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Holder {
    /// A tenant.
    Tenant(TenantId),
    /// Every node together: a tenant's load never keeps an archive from its commit.
    Nodes,
    /// The platform's services together.
    Services,
}

#[derive(Debug, Default)]
struct Held {
    all: usize,
    of: AHashMap<Holder, usize>,
}

/// The memory a replica reads bodies into: one bound for all of them, and a quarter of it for one
/// holder.
#[derive(Debug)]
pub struct BodyMemory {
    most: usize,
    held: Mutex<Held>,
}

/// Why no more memory was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Full {
    Share,
    Memory,
}

impl BodyMemory {
    /// A memory of `most` bytes.
    pub fn new(most: usize) -> Self {
        BodyMemory {
            most,
            held: Mutex::default(),
        }
    }

    /// The most one holder has.
    fn share(&self) -> usize {
        self.most / 4
    }

    fn take(&self, holder: Holder, bytes: usize) -> Result<(), Full> {
        let mut held = self.held.lock();
        let all = held.all + bytes;
        if all > self.most {
            return Err(Full::Memory);
        }
        let share = self.share();
        let of = held.of.entry(holder).or_default();
        if *of + bytes > share {
            return Err(Full::Share);
        }
        *of += bytes;
        held.all = all;
        Ok(())
    }

    fn give_back(&self, holder: Holder, bytes: usize) {
        let mut held = self.held.lock();
        held.all = held.all.saturating_sub(bytes);
        if let Some(of) = held.of.get_mut(&holder) {
            *of = of.saturating_sub(bytes);
            if *of == 0 {
                held.of.remove(&holder);
            }
        }
    }

    /// The bytes held now.
    pub fn held(&self) -> usize {
        self.held.lock().all
    }
}

/// The part of the memory one body holds; dropping it gives the part back.
#[derive(Debug)]
struct Part {
    memory: Arc<BodyMemory>,
    holder: Holder,
    bytes: usize,
}

impl Part {
    /// Grows the part to hold `bytes`, a whole number of steps.
    fn grow(&mut self, bytes: usize) -> Result<(), Full> {
        let wanted = bytes.div_ceil(STEP) * STEP;
        if wanted > self.bytes {
            self.memory.take(self.holder, wanted - self.bytes)?;
            self.bytes = wanted;
        }
        Ok(())
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if self.bytes > 0 {
            self.memory.give_back(self.holder, self.bytes);
        }
    }
}

/// How the errors of a route's body are answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// The public error body.
    Public,
    /// The internal error body.
    Internal,
}

/// By what a route's body is read. The route's gate leaves it in the request.
#[derive(Clone, Debug)]
pub struct BodyRules {
    /// The largest body.
    pub limit: usize,
    /// Whose share holds it.
    pub holder: Holder,
    /// The memory.
    pub memory: Arc<BodyMemory>,
    /// How a refusal is answered.
    pub shape: Shape,
}

/// A request body, whole. It holds its part of the memory as long as it lives: decode it by value.
#[derive(Debug)]
pub struct Received {
    bytes: Bytes,
    _part: Option<Part>,
}

impl Received {
    /// The bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[cfg(test)]
    pub(crate) fn of(bytes: impl Into<Bytes>) -> Self {
        Received {
            bytes: bytes.into(),
            _part: None,
        }
    }
}

fn refused(status: u16, message: String) -> ApiError {
    ApiError::answer(
        PublicAnswer {
            code: PublicCode::InvalidRequest,
            status: HttpStatus(status),
            retryable: false,
        },
        message,
    )
}

fn too_large(limit: usize) -> ApiError {
    refused(413, format!("the body is larger than {limit} bytes"))
}

fn full(why: Full) -> ApiError {
    let (code, message) = match why {
        Full::Share => (
            PublicCode::RateLimited,
            "the bodies the caller sends at once are too large together",
        ),
        Full::Memory => (
            PublicCode::CapacityUnavailable,
            "the replica reads too many bodies at once",
        ),
    };
    ApiError::refused(code, message).with_retry_after(Duration::from_secs(1))
}

async fn read(request: Request, rules: &BodyRules) -> crate::error::Result<Received> {
    let declared = request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok());
    if declared.is_some_and(|length| length > rules.limit) {
        return Err(too_large(rules.limit));
    }
    let mut part = Part {
        memory: Arc::clone(&rules.memory),
        holder: rules.holder,
        bytes: 0,
    };
    let mut body = request.into_body();
    let started = tokio::time::Instant::now();
    let mut chunks: Vec<Bytes> = Vec::new();
    let mut length = 0_usize;
    loop {
        let steps = u32::try_from(length / STEP).unwrap_or(u32::MAX);
        let until = started + ARRIVES + Duration::from_secs(1) * steps;
        let frame = match tokio::time::timeout_at(until, body.frame()).await {
            Ok(None) => break,
            Ok(Some(Ok(frame))) => frame,
            Ok(Some(Err(_))) => return Err(refused(400, "the body did not arrive".to_owned())),
            Err(_) => return Err(refused(408, "the body did not arrive in time".to_owned())),
        };
        let Ok(data) = frame.into_data() else {
            continue;
        };
        length += data.len();
        if length > rules.limit {
            return Err(too_large(rules.limit));
        }
        part.grow(length).map_err(full)?;
        chunks.push(data);
    }
    let bytes = match chunks.len() {
        0 => Bytes::new(),
        1 => chunks.swap_remove(0),
        _ => chunks.concat().into(),
    };
    Ok(Received {
        bytes,
        _part: Some(part),
    })
}

/// Marks an answer that leaves its request's body unread: over HTTP/1 the connection ends with
/// it, since what is still on its way cannot be told from the next request.
pub fn close_unread(response: &mut Response, request: (axum::http::Version, bool)) {
    let (version, had_body) = request;
    if had_body && version <= axum::http::Version::HTTP_11 {
        response.headers_mut().insert(
            header::CONNECTION,
            axum::http::HeaderValue::from_static("close"),
        );
    }
}

/// The version of a request, and whether it has a body.
pub fn sends(request: &Request) -> (axum::http::Version, bool) {
    use axum::body::HttpBody;
    (request.version(), !request.body().is_end_stream())
}

impl<S: Send + Sync> FromRequest<S> for Received {
    type Rejection = Response;

    async fn from_request(request: Request, _state: &S) -> Result<Self, Response> {
        let Some(rules) = request.extensions().get::<BodyRules>().cloned() else {
            // A route without a gate reads nothing: nobody was asked who calls.
            tracing::error!(path = %request.uri().path(), "a route reads a body behind no gate");
            return Err(crate::answer::error_response(
                &ApiError::refused(PublicCode::Internal, "the route has no gate"),
                OperationKind::Other,
            ));
        };
        let sends = sends(&request);
        read(request, &rules).await.map_err(|error| {
            let mut response = match rules.shape {
                Shape::Public => crate::answer::error_response(&error, OperationKind::Other),
                Shape::Internal => crate::routes::internal_error(&error),
            };
            if let ApiError::Refused { answer, .. } = &error
                && let Ok(status) = axum::http::StatusCode::from_u16(answer.status.0)
            {
                *response.status_mut() = status;
            }
            close_unread(&mut response, sends);
            response
        })
    }
}

#[cfg(test)]
#[path = "body.test.rs"]
mod tests;
