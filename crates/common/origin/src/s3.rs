//! The S3-compatible backend.
//!
//! Every request is signed (SigV4); a body is signed over plain HTTP and sent unsigned over TLS
//! (`UNSIGNED-PAYLOAD`). Transport errors and `408`, `425`, `429`, `5xx` are retried up to 4
//! attempts after up to 100, 200 and 400 ms, half of each drawn; a refused credential is refreshed and the request
//! sent once more without spending an attempt.

mod copy;

use std::fmt;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use http::header::{CONTENT_LENGTH, ETAG, HeaderName, IF_MATCH, IF_NONE_MATCH, LAST_MODIFIED};
use http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

use crate::client::{Authorize, OriginClient, OriginRequest, request_id};
use crate::credentials::{Credentials, CredentialsProvider, jitter};
use crate::error::{
    CredentialAwaitedSnafu, OriginError, RequestSnafu, Result, StatusSnafu, config, config_error,
    refused,
};
use crate::metrics::{METRICS, RequestOutcome};
use crate::origin::{
    Addressing, CompleteOutcome, ConditionalCreate, DeleteOutcome, ListFrom, ListPage,
    ListedObject, Metadata, ObjectMeta, PartInfo, PutOutcome, RangeStream, ReadBounds, S3Config,
    UploadSettings, WriteCondition, WriteOutcome,
};
use crate::refusal::{Refusal, name_the_clocks};
use crate::sigv4::{self, AmzDate, EMPTY_PAYLOAD_SHA256, Scope, SigningInput, UNSIGNED_PAYLOAD};
use crate::xml;

pub use copy::{CopyOutcome, CopySource, MAX_COPY_BYTES};

/// Attempts of one request that meets transient failures.
pub const ATTEMPTS: u32 = 4;
/// The waits between attempts.
pub const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(100),
    Duration::from_millis(200),
    Duration::from_millis(400),
];

/// The wait before attempt `attempt + 1`: its delay, the upper half drawn, so that the requests of a
/// node that failed together do not come back together.
fn retry_delay(attempt: u32) -> Duration {
    let last = RETRY_DELAYS.len() - 1;
    let longest = RETRY_DELAYS[(attempt as usize).saturating_sub(1).min(last)];
    longest.mul_f64(0.5 + jitter() / 2.0)
}
/// How long a request waits for the credential that a refused one is replaced by.
const RENEWAL_WAIT: Duration = Duration::from_secs(10);
/// Keys per listing page asked.
const LIST_PAGE: u32 = 1000;
/// The start of the name of a header that a signature covers wherever a request carries it.
const AMZ: &str = "x-amz-";
/// The start of the header that carries an entry of an object's [`Metadata`].
const META: &str = "x-amz-meta-";

/// Signs requests to one store with the provider's current credential.
pub struct SigV4Authorizer {
    credentials: Arc<Credentials>,
    region: String,
    unsigned_payload: bool,
}

impl SigV4Authorizer {
    /// An authorizer of `credentials` for `region`; `unsigned_payload` over TLS.
    pub fn new(credentials: Arc<Credentials>, region: &str, unsigned_payload: bool) -> Self {
        SigV4Authorizer {
            credentials,
            region: region.to_owned(),
            unsigned_payload,
        }
    }
}

impl fmt::Debug for SigV4Authorizer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SigV4Authorizer")
            .field("credentials", &self.credentials)
            .field("region", &self.region)
            .finish()
    }
}

impl Authorize for SigV4Authorizer {
    fn authorize(&self, request: &mut http::request::Parts, body: &Bytes) -> Result<()> {
        let payload_hash = if self.unsigned_payload {
            UNSIGNED_PAYLOAD.to_owned()
        } else if body.is_empty() {
            EMPTY_PAYLOAD_SHA256.to_owned()
        } else {
            hex::encode(Sha256::digest(body))
        };
        let date = AmzDate::now();
        let header = |text: &str| {
            HeaderValue::from_str(text).map_err(|_| {
                RequestSnafu {
                    reason: "a signing header that is not a header value",
                }
                .build()
            })
        };
        request.headers.insert("x-amz-date", header(date.stamp())?);
        request
            .headers
            .insert("x-amz-content-sha256", header(&payload_hash)?);
        if let Some(token) = self.credentials.session_token() {
            let mut value = header(token)?;
            value.set_sensitive(true);
            request.headers.insert("x-amz-security-token", value);
        }
        let host = request
            .headers
            .get(http::header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let mut signed: Vec<(&str, &str)> = vec![("host", host.as_str())];
        let headers = request.headers.iter();
        let amz = headers.filter(|(name, _)| name.as_str().starts_with(AMZ));
        signed.extend(amz.filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?))));
        let input = SigningInput {
            method: request.method.as_str(),
            path: request.uri.path(),
            query: request.uri.query().unwrap_or(""),
            headers: &signed,
            payload_hash: &payload_hash,
        };
        let signature = sigv4::sign(
            &input,
            &self.credentials,
            &date,
            Scope {
                region: &self.region,
                service: "s3",
            },
        );
        let mut value = header(&signature.authorization)?;
        value.set_sensitive(true);
        request.headers.insert(http::header::AUTHORIZATION, value);
        Ok(())
    }
}

/// Where a store's URLs start.
#[derive(Clone, Debug)]
struct Endpoint {
    scheme: String,
    authority: String,
    base_path: String,
}

impl Endpoint {
    fn parse(text: &str) -> Result<Endpoint> {
        let uri: Uri = text
            .parse()
            .map_err(|_| config_error(format!("endpoint {text:?} is not a URI")))?;
        let (Some(scheme), Some(authority)) = (uri.scheme_str(), uri.authority()) else {
            return config(format!("endpoint {text:?} names no scheme and host"));
        };
        if scheme != "http" && scheme != "https" {
            return config(format!("endpoint {text:?} is neither http nor https"));
        }
        if uri.query().is_some() {
            return config(format!("endpoint {text:?} carries a query"));
        }
        // It would be sent as a part of the host, and stand in every log line of the endpoint.
        if let Some((_, host)) = authority.as_str().rsplit_once('@') {
            return config(format!("the endpoint at {host} names a user"));
        }
        Ok(Endpoint {
            scheme: scheme.to_owned(),
            authority: authority.as_str().to_owned(),
            base_path: uri.path().trim_end_matches('/').to_owned(),
        })
    }
}

struct S3Inner {
    id: String,
    client: OriginClient,
    endpoint: Endpoint,
    bucket: String,
    prefix: String,
    addressing: Addressing,
    region: String,
    credentials: CredentialsProvider,
    conditional: Option<(HeaderName, HeaderValue, bool)>,
    upload: UploadSettings,
    timeout: Duration,
}

/// An S3-compatible origin.
#[derive(Clone)]
pub struct S3Origin {
    inner: Arc<S3Inner>,
}

impl fmt::Debug for S3Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("S3Origin")
            .field("id", &self.inner.id)
            .field("endpoint", &self.inner.endpoint)
            .field("bucket", &self.inner.bucket)
            .field("prefix", &self.inner.prefix)
            .finish_non_exhaustive()
    }
}

/// A completed request: its status, headers and whole body.
struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

impl Answer {
    fn header(&self, name: impl http::header::AsHeaderName) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    fn text(&self) -> &str {
        std::str::from_utf8(&self.body).unwrap_or("")
    }

    fn error_code(&self) -> Option<String> {
        xml::text(self.text(), "Code").map(|c| c.into_owned())
    }

    fn refusal(&self) -> Option<Refusal> {
        let refusal = Refusal::of(self.status.as_u16(), self.error_code().as_deref());
        if refusal == Some(Refusal::Clock) {
            name_the_clocks(self.header(http::header::DATE));
        }
        refusal
    }

    fn fail<T>(&self, what: &'static str) -> Result<T> {
        StatusSnafu {
            what,
            status: self.status.as_u16(),
            code: self.error_code(),
            request: request_id(&self.headers),
        }
        .fail()
    }
}

fn tag_value(tag: &str) -> Result<HeaderValue> {
    HeaderValue::from_str(tag).map_err(|_| {
        RequestSnafu {
            reason: "an entity tag that is not a header value",
        }
        .build()
    })
}

/// The headers that carry `metadata`.
fn metadata_headers(metadata: &Metadata) -> Result<Vec<(HeaderName, HeaderValue)>> {
    let header = |(name, value): (&String, &String)| {
        let name = HeaderName::from_bytes(format!("{META}{name}").as_bytes()).ok()?;
        Some((name, HeaderValue::from_str(value).ok()?))
    };
    let headers: Option<Vec<_>> = metadata.iter().map(header).collect();
    headers.ok_or_else(|| {
        RequestSnafu {
            reason: "an object's metadata that is no header",
        }
        .build()
    })
}

/// The metadata an answer's headers carry.
pub(crate) fn metadata_of(headers: &HeaderMap) -> Metadata {
    let entries = headers.iter().filter_map(|(name, value)| {
        let name = name.as_str().strip_prefix(META)?;
        Some((name.to_owned(), value.to_str().ok()?.to_owned()))
    });
    entries.collect()
}

fn condition_header(condition: WriteCondition<'_>) -> Result<Option<(HeaderName, HeaderValue)>> {
    Ok(match condition {
        WriteCondition::Always => None,
        WriteCondition::Absent => Some((IF_NONE_MATCH, HeaderValue::from_static("*"))),
        WriteCondition::Matches(tag) => Some((IF_MATCH, tag_value(tag)?)),
    })
}

/// Whether `answer` says that `condition` does not hold: a write over an object that is gone is
/// answered as one of a key that does not exist.
fn refuses(condition: WriteCondition<'_>, answer: &Answer) -> bool {
    match (condition, answer.status.as_u16()) {
        (WriteCondition::Always, _) => false,
        (_, 412) => true,
        (WriteCondition::Matches(_), 404) => answer.error_code().as_deref() == Some("NoSuchKey"),
        _ => false,
    }
}

impl S3Origin {
    /// An origin over `config`, sending through `client`. Its credentials provider is made (and
    /// warmed) now.
    pub fn new(config: &S3Config, client: OriginClient) -> Result<Self> {
        let credentials = CredentialsProvider::new(config.credentials.source())?;
        Self::with_credentials(config, client, credentials)
    }

    /// The same, for a process that serves without its origin too ([`CredentialsProvider::late`]).
    pub fn late(config: &S3Config, client: OriginClient) -> Result<Self> {
        let credentials = CredentialsProvider::late(config.credentials.source())?;
        Self::with_credentials(config, client, credentials)
    }

    /// An origin over `config` signing with `credentials`.
    pub fn with_credentials(
        config: &S3Config,
        client: OriginClient,
        credentials: CredentialsProvider,
    ) -> Result<Self> {
        let endpoint = Endpoint::parse(&config.endpoint)?;
        let conditional = match &config.conditional_create {
            None => None,
            Some(ConditionalCreate {
                header,
                value,
                on_multipart,
            }) => {
                let name = HeaderName::from_bytes(header.to_ascii_lowercase().as_bytes())
                    .map_err(|_| config_error(format!("conditional header {header:?}")))?;
                let value = HeaderValue::from_str(value)
                    .map_err(|_| config_error(format!("conditional value {value:?}")))?;
                Some((name, value, *on_multipart))
            }
        };
        Ok(S3Origin {
            inner: Arc::new(S3Inner {
                id: config.id.clone(),
                client,
                endpoint,
                bucket: config.bucket.clone(),
                prefix: config.prefix.clone(),
                addressing: config.addressing,
                region: config.region.clone(),
                credentials,
                conditional,
                upload: UploadSettings {
                    part_bytes: config.effective_part_bytes()?,
                    max_concurrent_parts: config.effective_concurrent_parts(),
                },
                timeout: config.effective_request_timeout(),
            }),
        })
    }

    /// The origin's ID.
    pub fn id(&self) -> &str {
        &self.inner.id
    }

    /// The settings uploads follow.
    pub fn upload_settings(&self) -> UploadSettings {
        self.inner.upload
    }

    /// The client this origin sends through.
    pub fn client(&self) -> &OriginClient {
        &self.inner.client
    }

    /// The credentials provider this origin signs with.
    pub fn credentials(&self) -> &CredentialsProvider {
        &self.inner.credentials
    }

    /// The URI of `key` (relative to the prefix) with `query`.
    pub fn object_uri(&self, key: &str, query: &str) -> Result<Uri> {
        let full = format!("{}{key}", self.inner.prefix);
        let path = match self.inner.addressing {
            Addressing::Path => format!(
                "{}/{}/{}",
                self.inner.endpoint.base_path,
                sigv4::uri_encode(&self.inner.bucket, true),
                sigv4::uri_encode(&full, false)
            ),
            Addressing::VirtualHost => format!(
                "{}/{}",
                self.inner.endpoint.base_path,
                sigv4::uri_encode(&full, false)
            ),
        };
        self.uri(&path, query)
    }

    fn bucket_uri(&self, query: &str) -> Result<Uri> {
        let path = match self.inner.addressing {
            Addressing::Path => format!(
                "{}/{}",
                self.inner.endpoint.base_path,
                sigv4::uri_encode(&self.inner.bucket, true)
            ),
            Addressing::VirtualHost => format!("{}/", self.inner.endpoint.base_path),
        };
        self.uri(&path, query)
    }

    fn uri(&self, path: &str, query: &str) -> Result<Uri> {
        let authority = match self.inner.addressing {
            Addressing::Path => self.inner.endpoint.authority.clone(),
            Addressing::VirtualHost => {
                format!("{}.{}", self.inner.bucket, self.inner.endpoint.authority)
            }
        };
        let mut text = format!("{}://{authority}{path}", self.inner.endpoint.scheme);
        if !query.is_empty() {
            text.push('?');
            text.push_str(query);
        }
        text.parse().map_err(|_| {
            RequestSnafu {
                reason: format!("{text:?} is not a URI"),
            }
            .build()
        })
    }

    fn authorizer(&self) -> Result<SigV4Authorizer> {
        let credentials = self.inner.credentials.current()?;
        Ok(SigV4Authorizer::new(
            credentials,
            &self.inner.region,
            self.inner.endpoint.scheme == "https",
        ))
    }

    /// Sends a request and reads its whole answer, retrying transient failures.
    async fn execute(
        &self,
        what: &'static str,
        make: impl Fn() -> Result<OriginRequest>,
    ) -> Result<Answer> {
        self.execute_upto(what, u64::MAX, None, make).await
    }

    /// [`S3Origin::execute`] of a request whose answer is refused once it is longer than `most`
    /// bytes, and that is not sent again after `deadline`.
    async fn execute_upto(
        &self,
        what: &'static str,
        most: u64,
        deadline: Option<Instant>,
        make: impl Fn() -> Result<OriginRequest>,
    ) -> Result<Answer> {
        let mut attempt = 0u32;
        let mut refreshed = false;
        loop {
            let auth = self.authorizer()?;
            let result = async {
                let mut response = self.inner.client.send(make()?, Some(&auth)).await?;
                if let Some(declared) = response.content_length().filter(|&length| length > most) {
                    return refused(what, format!("{declared} bytes, over the {most} asked for"));
                }
                response.body.limit_to(most);
                let body = response.body.collect().await?;
                Ok::<_, OriginError>(Answer {
                    status: response.status,
                    headers: std::mem::take(&mut response.headers),
                    body,
                })
            }
            .await;
            let retry = match &result {
                Ok(answer) => match answer.status.as_u16() {
                    status @ (401 | 403) => {
                        METRICS.requests_total.with(RequestOutcome::Refused).inc();
                        let refusal = answer.refusal().unwrap_or(Refusal::Unknown);
                        let is_awaited = self.inner.credentials.refused(&auth.credentials, refusal);
                        // A source that is read once is worth one more try: the store may have
                        // refused in error.
                        let is_worth_it = !matches!(refusal, Refusal::Object | Refusal::Clock);
                        if refreshed || !is_worth_it {
                            return if is_awaited {
                                CredentialAwaitedSnafu {
                                    what,
                                    status,
                                    code: answer.error_code(),
                                }
                                .fail()
                            } else {
                                result
                            };
                        }
                        refreshed = true;
                        if is_awaited {
                            let until = Instant::now() + RENEWAL_WAIT;
                            let until = deadline.map_or(until, |deadline| until.min(deadline));
                            self.inner
                                .credentials
                                .renewed(&auth.credentials, until)
                                .await;
                        }
                        continue;
                    }
                    408 | 425 | 429 | 500..=599 => true,
                    _ => false,
                },
                Err(error) => error.fault() == crate::Fault::NotNow,
            };
            attempt += 1;
            if !retry {
                METRICS.requests_total.with(RequestOutcome::Answered).inc();
                return result;
            }
            let over = deadline.is_some_and(|deadline| deadline <= Instant::now());
            if attempt >= ATTEMPTS || over {
                METRICS.requests_total.with(RequestOutcome::Failed).inc();
                return match result {
                    Ok(answer) => answer.fail(what),
                    Err(error) => Err(error),
                };
            }
            METRICS.retries_total.inc();
            tokio::time::sleep(retry_delay(attempt)).await;
        }
    }

    fn request(&self, method: Method, uri: Uri, what: &'static str) -> OriginRequest {
        OriginRequest::new(method, uri, self.inner.timeout, what)
    }

    /// What the store holds under `key`.
    pub async fn head(&self, key: &str) -> Result<Option<ObjectMeta>> {
        let uri = self.object_uri(key, "")?;
        let answer = self
            .execute("a stat", || {
                Ok(self.request(Method::HEAD, uri.clone(), "a stat"))
            })
            .await?;
        match answer.status.as_u16() {
            200 => Ok(Some(ObjectMeta {
                size: match answer.header(CONTENT_LENGTH).and_then(|v| v.parse().ok()) {
                    Some(size) => size,
                    None => return refused("a stat", "no size"),
                },
                etag: answer.header(ETAG).map(str::to_owned),
                last_modified: answer.header(LAST_MODIFIED).and_then(parse_http_date),
                metadata: metadata_of(&answer.headers),
            })),
            404 => Ok(None),
            _ => answer.fail("a stat"),
        }
    }

    /// Reads `length` bytes at `offset` of `key`; the broker retries, so this sends once.
    pub async fn read_range(
        &self,
        key: &str,
        offset: u64,
        length: u64,
        bounds: ReadBounds,
    ) -> Result<RangeStream> {
        self.read_range_if(key, offset, length, bounds, None).await
    }

    /// [`S3Origin::read_range`] of the object of this tag alone: where the key holds another by
    /// now, the store answers `412`.
    pub async fn read_range_if(
        &self,
        key: &str,
        offset: u64,
        length: u64,
        bounds: ReadBounds,
        if_match: Option<&str>,
    ) -> Result<RangeStream> {
        let auth = self.authorizer()?;
        let mut request = self.request(Method::GET, self.object_uri(key, "")?, "a ranged read");
        request.timeout = bounds.timeout;
        request.deadline = bounds.deadline;
        if let Some(tag) = if_match {
            request.headers.insert(IF_MATCH, tag_value(tag)?);
        }
        match self
            .inner
            .client
            .get_range(request, offset, length, Some(&auth))
            .await
        {
            Ok(body) => Ok(RangeStream::Http(Box::new(body))),
            Err(error) => self.awaiting(&auth.credentials, error),
        }
    }

    /// `error` of a request signed with `credentials`; one that a fresh credential may repair says
    /// that it is awaited, so that the read asks again and spends no attempt.
    fn awaiting<T>(&self, credentials: &Arc<Credentials>, error: OriginError) -> Result<T> {
        if let OriginError::Status {
            what, status, code, ..
        } = &error
            && let Some(refusal) = Refusal::of(*status, code.as_deref())
            && self.inner.credentials.refused(credentials, refusal)
        {
            return CredentialAwaitedSnafu {
                what: *what,
                status: *status,
                code: code.clone(),
            }
            .fail();
        }
        Err(error)
    }

    /// Reads the object at `key` whole in one request, without asking its size first; one of
    /// more than `most` bytes is refused.
    pub async fn read_whole(&self, key: &str, most: u64, bounds: ReadBounds) -> Result<Bytes> {
        let uri = self.object_uri(key, "")?;
        let what = "a whole read";
        let answer = self
            .execute_upto(what, most, bounds.deadline, || {
                let mut request = self.request(Method::GET, uri.clone(), what);
                request.timeout = bounds.timeout;
                request.deadline = bounds.deadline;
                Ok(request)
            })
            .await?;
        match answer.status.as_u16() {
            200 => Ok(answer.body),
            _ => answer.fail(what),
        }
    }

    /// Stores `body` under `key` in one request.
    pub async fn put(&self, key: &str, body: Bytes) -> Result<PutOutcome> {
        let fixed = self.inner.conditional.as_ref();
        let header = fixed.map(|(name, value, _)| (name.clone(), value.clone()));
        let headers = header.into_iter().collect();
        let answer = self.send_put(key, body, headers).await?;
        match answer.status.as_u16() {
            200..=299 => Ok(PutOutcome::Stored),
            412 if fixed.is_some() => Ok(PutOutcome::AlreadyPresent),
            _ => answer.fail("a put"),
        }
    }

    /// Stores `body` with `metadata` under `key` in one request where `condition` holds. A store
    /// that knows no such condition answers `501`, or stores the bytes as if there were none.
    pub async fn put_if(
        &self,
        key: &str,
        body: Bytes,
        metadata: &Metadata,
        condition: WriteCondition<'_>,
    ) -> Result<WriteOutcome> {
        let mut headers = metadata_headers(metadata)?;
        headers.extend(condition_header(condition)?);
        let answer = self.send_put(key, body, headers).await?;
        match answer.status.as_u16() {
            200..=299 => Ok(WriteOutcome::Stored {
                etag: answer.header(ETAG).map(str::to_owned),
            }),
            _ if refuses(condition, &answer) => Ok(WriteOutcome::Refused),
            _ => answer.fail("a put"),
        }
    }

    async fn send_put(
        &self,
        key: &str,
        body: Bytes,
        headers: Vec<(HeaderName, HeaderValue)>,
    ) -> Result<Answer> {
        let uri = self.object_uri(key, "")?;
        let answer = self
            .execute("a put", || {
                let mut request = self.request(Method::PUT, uri.clone(), "a put");
                request.body = body.clone();
                request.headers.extend(headers.iter().cloned());
                Ok(request)
            })
            .await?;
        if answer.status.is_success() {
            METRICS.uploaded_bytes_total.add(body.len() as u64);
        }
        Ok(answer)
    }

    /// Opens a multipart upload of `key`.
    pub async fn create_upload(&self, key: &str) -> Result<String> {
        self.create_upload_with(key, &Metadata::new()).await
    }

    /// Opens a multipart upload of `key` whose object will have `metadata`.
    pub async fn create_upload_with(&self, key: &str, metadata: &Metadata) -> Result<String> {
        let uri = self.object_uri(key, "uploads")?;
        let headers = metadata_headers(metadata)?;
        let answer = self
            .execute("an upload's start", || {
                let mut request = self.request(Method::POST, uri.clone(), "an upload's start");
                request.headers.extend(headers.iter().cloned());
                Ok(request)
            })
            .await?;
        if !answer.status.is_success() {
            return answer.fail("an upload's start");
        }
        match xml::text(answer.text(), "UploadId") {
            Some(id) if !id.is_empty() => Ok(id.into_owned()),
            _ => refused("an upload's start", "no UploadId"),
        }
    }

    /// Sends part `number`; answers its ETag.
    pub async fn upload_part(
        &self,
        key: &str,
        upload: &str,
        number: u32,
        body: Bytes,
    ) -> Result<String> {
        let query = format!(
            "partNumber={number}&uploadId={}",
            sigv4::uri_encode(upload, true)
        );
        let uri = self.object_uri(key, &query)?;
        let answer = self
            .execute("a part", || {
                let mut request = self.request(Method::PUT, uri.clone(), "a part");
                request.body = body.clone();
                Ok(request)
            })
            .await?;
        if !answer.status.is_success() {
            return answer.fail("a part");
        }
        match answer.header(ETAG) {
            Some(tag) if !tag.is_empty() => {
                METRICS.uploaded_bytes_total.add(body.len() as u64);
                Ok(tag.to_owned())
            }
            _ => refused("a part", "no ETag"),
        }
    }

    /// The parts an open upload holds, or `None` when it is gone.
    pub async fn list_parts(&self, key: &str, upload: &str) -> Result<Option<Vec<PartInfo>>> {
        let mut parts = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let mut query = format!("uploadId={}", sigv4::uri_encode(upload, true));
            if let Some(marker) = &marker {
                let _ = write!(query, "&part-number-marker={marker}");
            }
            let uri = self.object_uri(key, &query)?;
            let answer = self
                .execute("a part listing", || {
                    Ok(self.request(Method::GET, uri.clone(), "a part listing"))
                })
                .await?;
            match answer.status.as_u16() {
                200 => {}
                404 => return Ok(None),
                _ => return answer.fail("a part listing"),
            }
            let text = answer.text();
            for part in xml::elements(text, "Part") {
                let number = xml::text(part, "PartNumber").and_then(|n| n.parse().ok());
                let size = xml::text(part, "Size").and_then(|n| n.parse().ok());
                let tag = xml::text(part, "ETag");
                // A part that the store does not describe is no part to build on: it is sent again.
                let (Some(number), Some(size), Some(tag)) = (number, size, tag) else {
                    tracing::warn!(key, upload, "a listed part has no number, size or ETag");
                    continue;
                };
                parts.push(PartInfo {
                    number,
                    size,
                    tag: tag.into_owned(),
                });
            }
            let truncated = xml::text(text, "IsTruncated").is_some_and(|t| t == "true");
            let next = xml::text(text, "NextPartNumberMarker").map(|m| m.into_owned());
            match next {
                Some(next) if truncated && marker.as_deref() != Some(next.as_str()) => {
                    marker = Some(next);
                }
                _ => return Ok(Some(parts)),
            }
        }
    }

    /// Completes an upload. A `200` that carries `<Error>` is retried like a `5xx`.
    pub async fn complete_upload(
        &self,
        key: &str,
        upload: &str,
        parts: &[(u32, String)],
    ) -> Result<CompleteOutcome> {
        let fixed = match &self.inner.conditional {
            Some((name, value, true)) => Some((name.clone(), value.clone())),
            _ => None,
        };
        let answer = self.send_completion(key, upload, parts, fixed).await?;
        match answer.status.as_u16() {
            200 => Ok(CompleteOutcome::Stored),
            404 => Ok(CompleteOutcome::Vanished),
            412 if self.inner.conditional.is_some() => Ok(CompleteOutcome::AlreadyPresent),
            _ => answer.fail("an upload's completion"),
        }
    }

    /// Completes an upload where `condition` holds of its key.
    pub async fn complete_upload_if(
        &self,
        key: &str,
        upload: &str,
        parts: &[(u32, String)],
        condition: WriteCondition<'_>,
    ) -> Result<WriteOutcome> {
        let answer = self
            .send_completion(key, upload, parts, condition_header(condition)?)
            .await?;
        match answer.status.as_u16() {
            200 => Ok(WriteOutcome::Stored {
                etag: xml::text(answer.text(), "ETag").map(|tag| tag.into_owned()),
            }),
            _ if refuses(condition, &answer) => Ok(WriteOutcome::Refused),
            404 => Ok(WriteOutcome::Vanished),
            _ => answer.fail("an upload's completion"),
        }
    }

    async fn send_completion(
        &self,
        key: &str,
        upload: &str,
        parts: &[(u32, String)],
        header: Option<(HeaderName, HeaderValue)>,
    ) -> Result<Answer> {
        let mut document = String::from("<CompleteMultipartUpload>");
        for (number, tag) in parts {
            let _ = write!(
                document,
                "<Part><PartNumber>{number}</PartNumber><ETag>{}</ETag></Part>",
                xml::escape(tag)
            );
        }
        document.push_str("</CompleteMultipartUpload>");
        let body = Bytes::from(document);
        let uri = self.object_uri(
            key,
            &format!("uploadId={}", sigv4::uri_encode(upload, true)),
        )?;
        let mut attempt = 0;
        loop {
            attempt += 1;
            let answer = self
                .execute("an upload's completion", || {
                    let mut request =
                        self.request(Method::POST, uri.clone(), "an upload's completion");
                    request.body = body.clone();
                    if let Some((name, value)) = &header {
                        request.headers.insert(name.clone(), value.clone());
                    }
                    Ok(request)
                })
                .await?;
            let broken = answer.status.as_u16() == 200
                && xml::elements(answer.text(), "Error").next().is_some();
            if !broken {
                return Ok(answer);
            }
            if attempt >= ATTEMPTS {
                return StatusSnafu {
                    what: "an upload's completion",
                    status: 500u16,
                    code: answer.error_code(),
                    request: request_id(&answer.headers),
                }
                .fail();
            }
            METRICS.retries_total.inc();
            tokio::time::sleep(retry_delay(attempt)).await;
        }
    }

    /// Aborts an upload; one already gone answers success.
    pub async fn abort_upload(&self, key: &str, upload: &str) -> Result<()> {
        let uri = self.object_uri(
            key,
            &format!("uploadId={}", sigv4::uri_encode(upload, true)),
        )?;
        let answer = self
            .execute("an upload's abort", || {
                Ok(self.request(Method::DELETE, uri.clone(), "an upload's abort"))
            })
            .await?;
        match answer.status.as_u16() {
            200..=299 | 404 => Ok(()),
            _ => answer.fail("an upload's abort"),
        }
    }

    /// Deletes `key`; with `if_match`, only while its tag is that one.
    pub async fn delete(&self, key: &str, if_match: Option<&str>) -> Result<DeleteOutcome> {
        let uri = self.object_uri(key, "")?;
        let condition = if_match.map(tag_value).transpose()?;
        let answer = self
            .execute("a delete", || {
                let mut request = self.request(Method::DELETE, uri.clone(), "a delete");
                if let Some(tag) = &condition {
                    request.headers.insert(IF_MATCH, tag.clone());
                }
                Ok(request)
            })
            .await?;
        match answer.status.as_u16() {
            200..=299 => Ok(DeleteOutcome::Deleted),
            404 => Ok(DeleteOutcome::Absent),
            412 => Ok(DeleteOutcome::NotDeleted),
            _ => answer.fail("a delete"),
        }
    }

    /// One page of the keys under `prefix`, after `from`.
    pub async fn list(&self, prefix: &str, from: Option<ListFrom<'_>>) -> Result<ListPage> {
        self.list_page(prefix, from, "").await
    }

    /// [`S3Origin::list`] of one directory: the keys with a further `/` after `prefix` are told
    /// of by their directories alone, in [`ListPage::directories`].
    pub async fn list_directory(
        &self,
        prefix: &str,
        from: Option<ListFrom<'_>>,
    ) -> Result<ListPage> {
        self.list_page(prefix, from, "&delimiter=%2F").await
    }

    async fn list_page(
        &self,
        prefix: &str,
        from: Option<ListFrom<'_>>,
        delimiter: &str,
    ) -> Result<ListPage> {
        let full = format!("{}{prefix}", self.inner.prefix);
        let mut query = format!(
            "list-type=2&max-keys={LIST_PAGE}&prefix={}{delimiter}",
            sigv4::uri_encode(&full, true)
        );
        let _ = match from {
            None => Ok(()),
            Some(ListFrom::Page(token)) => {
                let token = sigv4::uri_encode(token, true);
                write!(query, "&continuation-token={token}")
            }
            Some(ListFrom::After(key)) => {
                let key = sigv4::uri_encode(&format!("{}{key}", self.inner.prefix), true);
                write!(query, "&start-after={key}")
            }
        };
        let uri = self.bucket_uri(&query)?;
        let answer = self
            .execute("a listing", || {
                Ok(self.request(Method::GET, uri.clone(), "a listing"))
            })
            .await?;
        if answer.status.as_u16() != 200 {
            return answer.fail("a listing");
        }
        let text = answer.text();
        let mut objects = Vec::new();
        for entry in xml::elements(text, "Contents") {
            let (Some(key), Some(size)) = (
                xml::text(entry, "Key"),
                xml::text(entry, "Size").and_then(|s| s.parse().ok()),
            ) else {
                // A collection that did not see a root would take its objects for nobody's.
                return refused("a listing", "an entry without key or size");
            };
            let Some(relative) = key.strip_prefix(self.inner.prefix.as_str()) else {
                continue;
            };
            objects.push(ListedObject {
                key: relative.to_owned(),
                size,
                etag: xml::text(entry, "ETag").map(|t| t.into_owned()),
                last_modified: xml::text(entry, "LastModified")
                    .and_then(|t| t.parse::<jiff::Timestamp>().ok())
                    .map(SystemTime::from),
            });
        }
        let directories = xml::elements(text, "CommonPrefixes")
            .filter_map(|entry| xml::text(entry, "Prefix"))
            .filter_map(|key| Some(key.strip_prefix(self.inner.prefix.as_str())?.to_owned()))
            .collect();
        let truncated = xml::text(text, "IsTruncated").is_some_and(|t| t == "true");
        let next = xml::text(text, "NextContinuationToken").map(|t| t.into_owned());
        Ok(ListPage {
            objects,
            directories,
            next: if truncated { next } else { None },
        })
    }
}

/// Parses an HTTP date (`Wed, 21 Oct 2015 07:28:00 GMT`).
pub fn parse_http_date(text: &str) -> Option<SystemTime> {
    jiff::fmt::rfc2822::parse(text)
        .ok()
        .map(|zoned| SystemTime::from(zoned.timestamp()))
}

#[cfg(test)]
#[path = "s3.test.rs"]
mod tests;
