//! The one client of a durable origin.
//!
//! - Object keys and physical copies ([`PhysicalCopy`], [`RootCopy`], [`CopyKey`]): every upload
//!   writes a copy under a key no other upload uses, `objects/<name>.<copy>`.
//! - Backends ([`Origin`]): any S3-compatible store ([`S3Origin`], signed with SigV4 in
//!   [`sigv4`]) and one host's directory ([`DirectoryOrigin`]) for tests and single-host drills.
//! - Uploads ([`Upload`]): a stat first, one put or a resumable multipart upload, the content
//!   name checked while the bytes are read.
//! - Deletes ([`FencedDelete`]): one copy per delete, each batch behind a fresh read of the
//!   collector's tenure, conditional on the copy's tag where the origin keeps one.
//! - The origin's HTTP client ([`OriginClient`]): HTTP/1 over rustls, timeouts on the head and on
//!   each body frame, the addresses it may dial ([`AddressFilter`]), stalled-body give-ups, strict ranged reads, the recent times to a first byte
//!   ([`FirstByteTimes`]).

#![forbid(unsafe_code)]

mod client;
mod credentials;
mod delete;
mod directory;
mod error;
mod filter;
mod key;
mod latency;
mod metrics;
mod origin;
mod outage;
mod refusal;
mod s3;
pub mod sigv4;
mod upload;
pub mod xml;

pub use agentrun_artifact_format::ObjectName;
pub use client::{
    Authorize, BODY_STALL_PERCENT, ClientSettings, HAPPY_EYEBALLS, MAX_REDIRECTS,
    MAX_RESPONSE_BYTES, MIN_STALL, OriginClient, OriginRequest, OriginResponse, RECV_BUFFER_BYTES,
    RangeBody, ResponseBody, StaticAuthorization, is_stall, parse_content_range,
};
pub use credentials::{
    CredentialSource, Credentials, CredentialsProvider, failure_backoff, parse_credential_document,
    refresh_due,
};
pub use delete::{
    CopyDeletion, DEFAULT_DELETE_CONCURRENCY, DeleteCandidate, DeletionReport, FencedDelete, Stop,
    Tenancy, Tenure, TenureState,
};
pub use directory::DirectoryOrigin;
pub use error::{Fault, OriginError, Result};
pub use filter::AddressFilter;
pub use key::{
    CopyKey, DurableLocation, OBJECTS_DIR, PhysicalCopy, ROOTS_DIR, RootCopy, check_origin_id,
};
pub use latency::FirstByteTimes;
pub use metrics::{CredentialFetch, METRICS, OriginMetrics, RequestOutcome};
pub use origin::{
    Addressing, CompleteOutcome, ConditionalCreate, CredentialsConfig, DEFAULT_CONCURRENT_PARTS,
    DEFAULT_PART_BYTES, DEFAULT_REQUEST_TIMEOUT, DeleteOutcome, FilesystemConfig, ListFrom,
    ListPage, ListedObject, MAX_PARTS, MIN_PART_BYTES, Metadata, ObjectMeta, Origin, OriginConfig,
    PartInfo, PutOutcome, RangeStream, ReadBounds, S3Config, UploadSettings, WriteCondition,
    WriteOutcome, is_bucket_name,
};
pub use outage::{FAILURES, FOR_AT_LEAST, Outage, SPREAD, TRY_EVERY};
pub use refusal::Refusal;
pub use s3::{
    ATTEMPTS, CopyOutcome, CopySource, MAX_COPY_BYTES, RETRY_DELAYS, S3Origin, SigV4Authorizer,
    parse_http_date,
};
pub use upload::{
    NoPermits, OpenUpload, PartPermits, Upload, UploadBody, UploadOutcome, UploadReport, part_size,
};
