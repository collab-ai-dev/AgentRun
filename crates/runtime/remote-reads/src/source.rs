//! Remote sources: where a fetch's bytes come from (the durable origin, an object-storage or
//! registry origin, a peer). Each is behind [`RemoteSource`], so the fetch logic is driven by fakes
//! in tests and by the origin client or the peer transport in a process.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use agentrun_origin::{
    Authorize, Fault, FirstByteTimes, Origin, OriginClient, OriginError, OriginRequest, Outage,
    RangeBody, RangeStream, ReadBounds, StaticAuthorization,
};
use bytes::Bytes;
use http::Method;
use tokio::time::Instant;

use crate::object::ObjectRef;

/// A boxed, sendable future.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// One provider of peer reads: its endpoint and incarnation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProviderKey {
    /// The endpoint ID: the provider's range identity, 64 lower-case hex digits.
    pub endpoint: String,
    /// `<node>/<instance>`.
    pub instance: String,
}

/// What kind of source a fetch reads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// A durable or object-storage origin, each request signed.
    ObjectStorage,
    /// An OCI registry blob read by range.
    Registry,
    /// Another node that holds the object complete and pinned.
    Peer(ProviderKey),
}

/// How urgently a source is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Priority {
    /// A guest waits.
    Foreground,
    /// Background work.
    Background,
}

/// One request to a source: `length` bytes at `offset` of `object`.
#[derive(Clone, Copy, Debug)]
pub struct FetchRequest {
    pub object: ObjectRef,
    pub offset: u64,
    pub length: u64,
    /// The attempt's end: the read's deadline or 5 s, whichever is first.
    pub deadline: Instant,
    pub priority: Priority,
}

impl FetchRequest {
    /// The time left to the attempt's end.
    pub fn time_left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
}

/// How a source failed, as the retry rules classify it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceFault {
    /// A timeout, a broken connection, `408`, `425`, `429`, `5xx`, an early end of body: retried
    /// within the read's deadline.
    NotNow,
    /// `404`, `416`, a wrong interval or length, a bad redirect: the source leaves the plan for
    /// the rest of the fetch.
    NotHere,
    /// A peer answered that it does not hold the object: it leaves the plan as `NotHere` does, and
    /// nothing is held against it.
    Lacks,
    /// A credential still being fetched, or a peer whose granted reads are all taken: nothing
    /// was sent, and no attempt is spent.
    NotReady,
    /// `401` or `403`: not retryable; the source leaves the plan.
    Refused,
    /// A peer answered busy: passed over, counted as no failure.
    Busy,
}

/// A failed attempt: its fault and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFailure {
    pub fault: SourceFault,
    pub reason: String,
    /// The reads in flight a peer granted this node with the failure, where it answered.
    pub granted: Option<u32>,
}

impl SourceFailure {
    /// A failure of `fault`.
    pub fn new(fault: SourceFault, reason: impl Into<String>) -> Self {
        SourceFailure {
            fault,
            reason: reason.into(),
            granted: None,
        }
    }

    /// The same failure, with the reads in flight the peer granted as it answered.
    #[must_use]
    pub fn granting(mut self, granted: Option<u32>) -> Self {
        self.granted = granted;
        self
    }
}

impl fmt::Display for SourceFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.fault, self.reason)
    }
}

impl From<OriginError> for SourceFailure {
    fn from(error: OriginError) -> Self {
        let fault = match error.fault() {
            Fault::NotNow => SourceFault::NotNow,
            Fault::NotHere | Fault::Permanent => SourceFault::NotHere,
            Fault::NotReady => SourceFault::NotReady,
            Fault::CredentialRefused => SourceFault::Refused,
        };
        SourceFailure::new(fault, error.to_string())
    }
}

/// The frames of one answer, in order from the request's offset.
pub trait SourceBody: Send {
    /// The next frame, or `None` once every byte asked arrived.
    fn next(&mut self) -> BoxFuture<'_, Result<Option<Bytes>, SourceFailure>>;

    /// The reads in flight a peer granted this node with its answer; a source that grants none
    /// says nothing.
    fn granted(&self) -> Option<u32> {
        None
    }
}

/// A source of ranges of whole objects.
pub trait RemoteSource: Send + Sync + fmt::Debug {
    /// What kind of source this is.
    fn kind(&self) -> SourceKind;

    /// Sends one request; the body streams after.
    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, Result<Box<dyn SourceBody>, SourceFailure>>;

    /// The source's recent times to a first byte, for an HTTP origin.
    fn first_byte_times(&self) -> Option<&FirstByteTimes> {
        None
    }

    /// Whether the source answers at all, as every reader of the process saw it, for an HTTP
    /// origin.
    fn outage(&self) -> Option<&Outage> {
        None
    }
}

struct StreamBody(RangeStream);

impl SourceBody for StreamBody {
    fn next(&mut self) -> BoxFuture<'_, Result<Option<Bytes>, SourceFailure>> {
        Box::pin(async move { self.0.next_frame().await.map_err(SourceFailure::from) })
    }
}

struct HttpBody(RangeBody);

impl SourceBody for HttpBody {
    fn next(&mut self) -> BoxFuture<'_, Result<Option<Bytes>, SourceFailure>> {
        Box::pin(async move { self.0.next_frame().await.map_err(SourceFailure::from) })
    }
}

/// Who is told of a copy that the origin does not hold though a root names it.
pub trait MissingReport: Send + Sync + fmt::Debug {
    /// The origin answered "no such key" for the copy `key`.
    fn missing(&self, key: &str);
}

/// The node's durable origin as a read source: an object's physical copy, by the copy its root
/// names. An object with no known copy is not here.
#[derive(Debug, Clone)]
pub struct OriginSource {
    origin: Origin,
    report: Option<Arc<dyn MissingReport>>,
}

impl OriginSource {
    /// A source over `origin`.
    pub fn new(origin: Origin) -> Self {
        OriginSource {
            origin,
            report: None,
        }
    }

    /// The same source, which tells `report` of each copy the origin does not hold.
    pub fn reporting(self, report: Option<Arc<dyn MissingReport>>) -> Self {
        OriginSource { report, ..self }
    }
}

/// Refuses an answer whose store holds an object of another size than `size` under the name: its
/// bytes are another object's, whatever a block's check would say of them.
fn of_size(total: Option<u64>, size: u64) -> Result<(), SourceFailure> {
    match total.filter(|total| *total != size) {
        None => Ok(()),
        Some(total) => Err(SourceFailure::new(
            SourceFault::NotHere,
            format!("the store holds {total} bytes under the name of an object of {size}"),
        )),
    }
}

impl RemoteSource for OriginSource {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async move {
            let Some(copy) = request.object.copy else {
                return Err(SourceFailure::new(
                    SourceFault::NotHere,
                    format!("{} has no known copy on the origin", request.object.name),
                ));
            };
            let key = agentrun_origin::PhysicalCopy::new(request.object.name, copy).key();
            let bounds = ReadBounds {
                timeout: request.time_left(),
                deadline: Some(request.deadline),
            };
            let stream = self
                .origin
                .read_range(&key, request.offset, request.length, bounds)
                .await
                .inspect_err(|error| {
                    if let Some(report) = &self.report
                        && error.is_no_such_key()
                    {
                        report.missing(&key);
                    }
                })?;
            of_size(stream.total(), request.object.size)?;
            Ok(Box::new(StreamBody(stream)) as Box<dyn SourceBody>)
        })
    }

    fn first_byte_times(&self) -> Option<&FirstByteTimes> {
        match &self.origin {
            Origin::S3(s3) => Some(s3.client().first_byte_times()),
            Origin::Directory(_) => None,
        }
    }

    fn outage(&self) -> Option<&Outage> {
        self.origin.outage()
    }
}

/// How an object-storage origin is authorized.
#[derive(Clone)]
pub enum ObjectStorageAuth {
    /// No credential.
    None,
    /// A file read whole at every open, trimmed and sent as `Authorization`; it prints as
    /// nothing, and a file that cannot be read refuses the request.
    AuthorizationFile(std::path::PathBuf),
    /// A fixed authorizer (SigV4 with a shared provider, or a static value).
    Authorizer(Arc<dyn Authorize>),
}

impl fmt::Debug for ObjectStorageAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ObjectStorageAuth::None => f.write_str("None"),
            ObjectStorageAuth::AuthorizationFile(path) => {
                f.debug_tuple("AuthorizationFile").field(path).finish()
            }
            ObjectStorageAuth::Authorizer(_) => f.write_str("Authorizer(..)"),
        }
    }
}

/// A configured `object-storage` read origin: `GET {base_url}/{prefix}<name>`, the `:` of the name
/// percent-encoded as S3 clients send it.
#[derive(Debug, Clone)]
pub struct ObjectStorageSource {
    client: OriginClient,
    base_url: String,
    prefix: String,
    auth: ObjectStorageAuth,
}

impl ObjectStorageSource {
    /// A source over `base_url` (no trailing `/`) and `prefix`.
    pub fn new(
        client: OriginClient,
        base_url: &str,
        prefix: &str,
        auth: ObjectStorageAuth,
    ) -> Self {
        ObjectStorageSource {
            client,
            base_url: base_url.trim_end_matches('/').to_owned(),
            prefix: prefix.to_owned(),
            auth,
        }
    }

    /// The URL of `object`.
    pub fn url_of(&self, object: &ObjectRef) -> String {
        let name = format!("{}{}", self.prefix, object.name);
        format!(
            "{}/{}",
            self.base_url,
            agentrun_origin::sigv4::uri_encode(&name, false)
        )
    }
}

impl RemoteSource for ObjectStorageSource {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async move {
            let uri = self.url_of(&request.object).parse().map_err(|_| {
                SourceFailure::new(SourceFault::NotHere, "the object's URL is not a URI")
            })?;
            let mut http =
                OriginRequest::new(Method::GET, uri, request.time_left(), "a ranged read");
            http.deadline = Some(request.deadline);
            let file_auth;
            let auth: Option<&dyn Authorize> = match &self.auth {
                ObjectStorageAuth::None => None,
                ObjectStorageAuth::Authorizer(auth) => Some(auth.as_ref()),
                ObjectStorageAuth::AuthorizationFile(path) => {
                    let text = std::fs::read_to_string(path).map_err(|e| {
                        SourceFailure::new(
                            SourceFault::NotReady,
                            format!("the authorization file cannot be read: {}", e.kind()),
                        )
                    })?;
                    file_auth = StaticAuthorization::new(&text).map_err(SourceFailure::from)?;
                    Some(&file_auth)
                }
            };
            let body = self
                .client
                .get_range(http, request.offset, request.length, auth)
                .await?;
            of_size(body.total(), request.object.size)?;
            Ok(Box::new(HttpBody(body)) as Box<dyn SourceBody>)
        })
    }

    fn first_byte_times(&self) -> Option<&FirstByteTimes> {
        Some(self.client.first_byte_times())
    }

    fn outage(&self) -> Option<&Outage> {
        Some(self.client.outage())
    }
}

#[cfg(test)]
#[path = "source.test.rs"]
mod tests;
