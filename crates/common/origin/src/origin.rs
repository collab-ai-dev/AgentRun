//! A durable origin: its configuration and the operations every backend answers.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde::Deserialize;
use tokio::time::Instant;

use crate::client::{OriginClient, RangeBody};
use crate::credentials::CredentialSource;
use crate::directory::DirectoryOrigin;
use crate::error::{Result, config};
use crate::key::check_origin_id;
use crate::s3::S3Origin;

/// The default multipart part size.
pub const DEFAULT_PART_BYTES: u64 = 16 << 20;
/// The smallest part size.
pub const MIN_PART_BYTES: u64 = 5 << 20;
/// The most parts one upload has.
pub const MAX_PARTS: u64 = 10_000;
/// The default number of parts in flight per object.
pub const DEFAULT_CONCURRENT_PARTS: usize = 4;
/// The default bound on one request's head and each body frame.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// How an S3-compatible store is addressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Addressing {
    /// `{scheme}://{authority}{base_path}/{bucket}/{key}`.
    #[default]
    Path,
    /// `{scheme}://{bucket}.{authority}{base_path}/{key}`.
    VirtualHost,
}

/// The header a store honors to refuse an overwrite.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConditionalCreate {
    /// The header's name (`if-none-match` on S3).
    pub header: String,
    /// Its value (`*` on S3).
    pub value: String,
    /// Whether the store honors it when it completes a multipart upload.
    #[serde(default)]
    pub on_multipart: bool,
}

/// Credentials as configured.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CredentialsConfig {
    /// An access key and secret in the configuration (tests).
    Static {
        access_key_id: String,
        secret_access_key: String,
    },
    /// The `AWS_*` environment variables, read once.
    Environment {},
    /// A secret file in the `credential_process` JSON form.
    File { path: PathBuf },
    /// A command (program and arguments) whose output is the `credential_process` JSON form.
    Process { command: Vec<String> },
}

impl CredentialsConfig {
    /// The source these credentials come from.
    pub fn source(&self) -> CredentialSource {
        match self {
            CredentialsConfig::Static {
                access_key_id,
                secret_access_key,
            } => CredentialSource::Static {
                access_key_id: access_key_id.clone(),
                secret_access_key: secret_access_key.clone(),
            },
            CredentialsConfig::Environment {} => CredentialSource::Environment,
            CredentialsConfig::File { path } => CredentialSource::File { path: path.clone() },
            CredentialsConfig::Process { command } => CredentialSource::Process {
                command: command.clone(),
            },
        }
    }
}

/// An S3-compatible origin's configuration.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S3Config {
    /// The origin's ID.
    pub id: String,
    /// The scheme, host and optional base path, e.g. `https://s3.example.com/base`.
    pub endpoint: String,
    /// The signing region.
    pub region: String,
    /// The bucket.
    pub bucket: String,
    /// Empty, or ending in `/`.
    #[serde(default)]
    pub prefix: String,
    /// Path (the default) or virtual-host addressing.
    #[serde(default)]
    pub addressing: Addressing,
    /// Where credentials come from.
    pub credentials: CredentialsConfig,
    /// The overwrite-refusing header, if the store honors one.
    #[serde(default)]
    pub conditional_create: Option<ConditionalCreate>,
    /// The multipart part size; 0 takes 16 MiB; at least 5 MiB.
    #[serde(default)]
    pub part_bytes: u64,
    /// Parts in flight per object; 0 takes 4.
    #[serde(default)]
    pub max_concurrent_parts: usize,
    /// One request's bound; 0 takes 60 s.
    #[serde(default)]
    pub request_timeout_secs: u64,
}

impl S3Config {
    /// The part size this configuration takes.
    pub fn effective_part_bytes(&self) -> Result<u64> {
        match self.part_bytes {
            0 => Ok(DEFAULT_PART_BYTES),
            n if n < MIN_PART_BYTES => config(format!("part_bytes {n} is under 5 MiB")),
            n => Ok(n),
        }
    }

    /// The parts in flight per object this configuration takes.
    pub fn effective_concurrent_parts(&self) -> usize {
        match self.max_concurrent_parts {
            0 => DEFAULT_CONCURRENT_PARTS,
            n => n,
        }
    }

    /// The request timeout this configuration takes.
    pub fn effective_request_timeout(&self) -> Duration {
        match self.request_timeout_secs {
            0 => DEFAULT_REQUEST_TIMEOUT,
            n => Duration::from_secs(n),
        }
    }
}

/// A node's durable origin, tagged by `kind`; an unknown field refuses it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OriginConfig {
    /// Any store that speaks the S3 API.
    S3(Box<S3Config>),
    /// One host's directory, for tests and single-host drills; never a cell's durability.
    Filesystem(FilesystemConfig),
}

/// A filesystem origin's configuration.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilesystemConfig {
    /// The origin's ID.
    pub id: String,
    /// The directory.
    pub root: PathBuf,
}

impl OriginConfig {
    /// Refuses a credential file that is there and breaks the rule of a secret file.
    pub fn check_secrets(&self) -> Result<()> {
        match self {
            OriginConfig::S3(s3) => s3.credentials.source().check(),
            OriginConfig::Filesystem(_) => Ok(()),
        }
    }

    /// The origin's ID.
    pub fn id(&self) -> &str {
        match self {
            OriginConfig::S3(s3) => &s3.id,
            OriginConfig::Filesystem(fs) => &fs.id,
        }
    }

    /// Checks the configuration as a whole.
    pub fn validate(&self) -> Result<()> {
        check_origin_id(self.id())?;
        match self {
            OriginConfig::S3(s3) => {
                s3.effective_part_bytes()?;
                if !(s3.prefix.is_empty() || s3.prefix.ends_with('/')) {
                    return config("a prefix is empty or ends in /");
                }
                if s3.prefix.starts_with('/') {
                    return config("a prefix does not start with /");
                }
                check_bucket(&s3.bucket, s3.addressing)?;
                if s3.region.is_empty() {
                    return config("a signing origin names its region");
                }
                Ok(())
            }
            OriginConfig::Filesystem(fs) => {
                if fs.root.as_os_str().is_empty() {
                    return config("a filesystem origin names its root");
                }
                Ok(())
            }
        }
    }
}

/// The longest bucket name an S3-compatible store has taken in a path.
const MAX_PATH_BUCKET: usize = 255;

/// Whether `name` is a bucket's name as S3 defines it: 3 to 63 of `a-z`, `0-9`, `.` and `-`, a
/// letter or a digit at both ends, no two dots in a row, and not the form of an IPv4 address.
pub fn is_bucket_name(name: &str) -> bool {
    let edge = |b: Option<u8>| b.is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    let bytes = name.as_bytes();
    (3..=63).contains(&bytes.len())
        && bytes
            .iter()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-'))
        && edge(bytes.first().copied())
        && edge(bytes.last().copied())
        && !name.contains("..")
        && name.parse::<std::net::Ipv4Addr>().is_err()
}

/// Checks a bucket's name before a request is built from it. A bucket in the host is a part of
/// the address the request goes to, so it is one label of a DNS name; one in the path may be a
/// name an older store took, but never one that changes the path.
fn check_bucket(name: &str, addressing: Addressing) -> Result<()> {
    let fits = match addressing {
        Addressing::VirtualHost => is_bucket_name(name) && !name.contains('.'),
        Addressing::Path => {
            (1..=MAX_PATH_BUCKET).contains(&name.len())
                && !matches!(name, "." | "..")
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        }
    };
    if fits {
        return Ok(());
    }
    config(match addressing {
        Addressing::VirtualHost => {
            "a bucket in the host is 3 to 63 of a-z, 0-9 and -, with a letter or digit at both ends"
        }
        Addressing::Path => "a bucket in the path is a name of letters, digits, `.`, `-` and `_`",
    })
}

/// What a writer stored beside an object's bytes, by name: names in lower case, and values that a
/// header can carry.
pub type Metadata = BTreeMap<String, String>;

/// What an origin says of one stored object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectMeta {
    /// Its size.
    pub size: u64,
    /// Its entity tag, if the origin keeps one.
    pub etag: Option<String>,
    /// When it was stored (the origin's last-modified time).
    pub last_modified: Option<SystemTime>,
    /// Its metadata, where the origin keeps any.
    pub metadata: Metadata,
}

/// The outcome of storing one object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutOutcome {
    /// The bytes are stored.
    Stored,
    /// The key already held an object.
    AlreadyPresent,
}

/// One part an open upload holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartInfo {
    /// The part's number, from 1.
    pub number: u32,
    /// Its length.
    pub size: u64,
    /// Its tag, as the completion names it.
    pub tag: String,
}

/// The outcome of a multipart completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompleteOutcome {
    /// The object is stored.
    Stored,
    /// The key already held an object (a conditional completion refused).
    AlreadyPresent,
    /// The upload is gone: completed or aborted earlier.
    Vanished,
}

/// What has to hold of a key for a write to it to land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteCondition<'a> {
    /// Nothing: the write replaces whatever the key holds.
    Always,
    /// The key holds no object.
    Absent,
    /// The key holds the object of this tag.
    Matches(&'a str),
}

/// The outcome of a write under a [`WriteCondition`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    /// The bytes are stored, under this tag where the origin names one.
    Stored {
        /// The new object's tag.
        etag: Option<String>,
    },
    /// The condition does not hold; nothing was stored.
    Refused,
    /// The multipart upload is gone: completed or aborted earlier.
    Vanished,
}

/// The outcome of a delete of one key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteOutcome {
    /// The delete landed (an origin that does not tell an absent key apart answers this too).
    Deleted,
    /// Nothing was stored under the key: the copy is gone either way.
    Absent,
    /// A conditional delete's tag did not match; nothing was deleted.
    NotDeleted,
}

/// One stored object a listing finds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedObject {
    /// The key, relative to the origin's prefix.
    pub key: String,
    /// The size.
    pub size: u64,
    /// The entity tag, if any.
    pub etag: Option<String>,
    /// When it was stored.
    pub last_modified: Option<SystemTime>,
}

/// Where a page of a listing begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListFrom<'a> {
    /// The page this token names.
    Page(&'a str),
    /// The first key after this one.
    After(&'a str),
}

/// One page of a listing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListPage {
    /// The objects, in key order.
    pub objects: Vec<ListedObject>,
    /// The directories that stand for the keys below them, each ending in `/`, where the listing
    /// is of one directory.
    pub directories: Vec<String>,
    /// The token of the next page, if any.
    pub next: Option<String>,
}

/// The bounds of one ranged read.
#[derive(Clone, Copy, Debug)]
pub struct ReadBounds {
    /// The bound on the response head and each body frame.
    pub timeout: Duration,
    /// An end-to-end bound.
    pub deadline: Option<Instant>,
}

/// The frames of one ranged read.
#[derive(Debug)]
pub enum RangeStream {
    /// A response body.
    Http(Box<RangeBody>),
    /// Bytes a local backend read whole.
    Local(Option<Bytes>),
}

impl RangeStream {
    /// The metadata of the object that it reads.
    pub fn metadata(&self) -> Metadata {
        match self {
            RangeStream::Http(body) => crate::s3::metadata_of(body.headers()),
            RangeStream::Local(_) => Metadata::new(),
        }
    }

    /// The size of the object that it reads, where the store named one.
    pub fn total(&self) -> Option<u64> {
        match self {
            RangeStream::Http(body) => body.total(),
            RangeStream::Local(_) => None,
        }
    }

    /// The next frame, or `None` once every byte asked arrived.
    pub async fn next_frame(&mut self) -> Result<Option<Bytes>> {
        match self {
            RangeStream::Http(body) => body.next_frame().await,
            RangeStream::Local(bytes) => Ok(bytes.take()),
        }
    }

    /// The whole range.
    pub async fn collect(&mut self) -> Result<Bytes> {
        match self {
            RangeStream::Http(body) => body.collect().await,
            RangeStream::Local(bytes) => Ok(bytes.take().unwrap_or_default()),
        }
    }
}

/// The settings an upload follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadSettings {
    /// The part size before it is raised to fit the part limit.
    pub part_bytes: u64,
    /// Parts in flight per object.
    pub max_concurrent_parts: usize,
}

/// A node's durable origin: the one client every publication, restore and collection uses.
#[derive(Clone, Debug)]
pub enum Origin {
    /// An S3-compatible store.
    S3(S3Origin),
    /// One host's directory.
    Directory(DirectoryOrigin),
}

macro_rules! dispatch {
    ($self:ident, $origin:ident => $call:expr) => {
        match $self {
            Origin::S3($origin) => $call,
            Origin::Directory($origin) => $call,
        }
    };
}

impl Origin {
    /// Opens the origin `config` names; an S3 origin sends through `client`.
    pub fn open(config: &OriginConfig, client: &OriginClient) -> Result<Origin> {
        config.validate()?;
        match config {
            OriginConfig::S3(s3) => Ok(Origin::S3(S3Origin::new(s3, client.clone())?)),
            OriginConfig::Filesystem(fs) => {
                Ok(Origin::Directory(DirectoryOrigin::new(&fs.id, &fs.root)?))
            }
        }
    }

    /// The same, for a process that serves without its origin too: what may still come (a
    /// credential, a directory) is named in the log and looked at again; only a configuration
    /// that no wait repairs is refused.
    pub fn late(config: &OriginConfig, client: &OriginClient) -> Result<Origin> {
        config.validate()?;
        match config {
            OriginConfig::S3(s3) => Ok(Origin::S3(S3Origin::late(s3, client.clone())?)),
            OriginConfig::Filesystem(fs) => {
                Ok(Origin::Directory(DirectoryOrigin::late(&fs.id, &fs.root)?))
            }
        }
    }

    /// Waits until the origin can sign a request: what a tool that uploads once and ends does
    /// before its first upload ([`CredentialsProvider::warmed`]). A directory signs nothing.
    ///
    /// [`CredentialsProvider::warmed`]: crate::credentials::CredentialsProvider::warmed
    pub async fn warmed(&self) -> Result<()> {
        match self {
            Origin::S3(s3) => s3.credentials().warmed().await,
            Origin::Directory(_) => Ok(()),
        }
    }

    /// The origin's ID.
    pub fn id(&self) -> &str {
        dispatch!(self, o => o.id())
    }

    /// The settings uploads to this origin follow.
    pub fn upload_settings(&self) -> UploadSettings {
        dispatch!(self, o => o.upload_settings())
    }

    /// What the origin holds under `key`, or `None`.
    pub async fn head(&self, key: &str) -> Result<Option<ObjectMeta>> {
        dispatch!(self, o => o.head(key).await)
    }

    /// Reads `length` bytes at `offset` of `key`.
    pub async fn read_range(
        &self,
        key: &str,
        offset: u64,
        length: u64,
        bounds: ReadBounds,
    ) -> Result<RangeStream> {
        dispatch!(self, o => o.read_range(key, offset, length, bounds).await)
    }

    /// What is known of whether it is down; a directory never is.
    pub fn outage(&self) -> Option<&crate::Outage> {
        match self {
            Origin::S3(s3) => Some(s3.client().outage()),
            Origin::Directory(_) => None,
        }
    }

    /// Reads the object at `key` whole in one request, without asking its size first; one of
    /// more than `most` bytes is refused.
    pub async fn read_whole(&self, key: &str, most: u64, bounds: ReadBounds) -> Result<Bytes> {
        dispatch!(self, o => o.read_whole(key, most, bounds).await)
    }

    /// Stores `body` under `key` in one request.
    pub async fn put(&self, key: &str, body: Bytes) -> Result<PutOutcome> {
        dispatch!(self, o => o.put(key, body).await)
    }

    /// Opens a multipart upload of `key`.
    pub async fn create_upload(&self, key: &str) -> Result<String> {
        dispatch!(self, o => o.create_upload(key).await)
    }

    /// Sends part `number` of an open upload; answers its tag.
    pub async fn upload_part(
        &self,
        key: &str,
        upload: &str,
        number: u32,
        body: Bytes,
    ) -> Result<String> {
        dispatch!(self, o => o.upload_part(key, upload, number, body).await)
    }

    /// The parts an open upload holds, or `None` when the upload is gone.
    pub async fn list_parts(&self, key: &str, upload: &str) -> Result<Option<Vec<PartInfo>>> {
        dispatch!(self, o => o.list_parts(key, upload).await)
    }

    /// Completes an upload from `parts` (number and tag, in order).
    pub async fn complete_upload(
        &self,
        key: &str,
        upload: &str,
        parts: &[(u32, String)],
    ) -> Result<CompleteOutcome> {
        dispatch!(self, o => o.complete_upload(key, upload, parts).await)
    }

    /// Aborts an upload; an upload already gone answers success.
    pub async fn abort_upload(&self, key: &str, upload: &str) -> Result<()> {
        dispatch!(self, o => o.abort_upload(key, upload).await)
    }

    /// Deletes `key`; with `if_match`, only while its tag is that one.
    pub async fn delete(&self, key: &str, if_match: Option<&str>) -> Result<DeleteOutcome> {
        dispatch!(self, o => o.delete(key, if_match).await)
    }

    /// One page of the keys under `prefix` (relative to the origin's prefix), after `token`.
    pub async fn list(&self, prefix: &str, token: Option<&str>) -> Result<ListPage> {
        self.list_from(prefix, token.map(ListFrom::Page)).await
    }

    /// Lists one page of the objects under `prefix`, from the page a token names or from the
    /// first key after another: one that a reader keeps where no token of a listing outlives it.
    pub async fn list_from(&self, prefix: &str, from: Option<ListFrom<'_>>) -> Result<ListPage> {
        dispatch!(self, o => o.list(prefix, from).await)
    }
}

#[cfg(test)]
#[path = "origin.test.rs"]
mod tests;
