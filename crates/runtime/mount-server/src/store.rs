//! The store a session serves: a prefix of a bucket of an S3-compatible endpoint, signed with
//! the session's credential, which this module holds in memory alone.
//!
//! The credential is the node's credentials file as it is: `key=value` (or `key: value`) lines
//! naming `access_key_id`, `secret_access_key` and, for a credential that ends, `session_token`
//! and `expiration` (an `aws_` prefix is taken too). Any other name is refused by its line.
//!
//! A write names the object it replaces by its tag, and a new object is stored only where there
//! is none, so a write never lands over another writer's object; a store that answers that it
//! knows no such condition gets the writes without one.
//!
//! An upload of a large file may take parts of it from an object that the store has. A store that
//! copies nothing says so once ([`Store::copies`]).
//!
//! A directory the store keeps is a marker object, its key ending in `/`; any other directory
//! is implied by the keys under it.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use agentrun_origin::{
    Addressing, ClientSettings, CopyOutcome, CopySource, Credentials, CredentialsConfig,
    CredentialsProvider, ListFrom, OriginClient, OriginConfig, OriginError, RETRY_DELAYS,
    ReadBounds, S3Config, S3Origin, WriteCondition, WriteOutcome, is_bucket_name,
};
use bytes::Bytes;
use snafu::ResultExt;

use crate::error::{DamagedSnafu, InvalidSnafu, Result, StoreSnafu};
use crate::protocol::{Secret, StoreSpec};

pub use agentrun_origin::Metadata;

/// The region a store that names none signs for.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The part size of a multipart upload, and the largest file sent in one put.
pub const PART_BYTES: u64 = 16 << 20;

/// The largest file the store takes: an upload has at most 10,000 parts.
pub const MAX_FILE_BYTES: u64 = PART_BYTES * 10_000;

/// The longest key a store takes, the prefix counted.
pub const MAX_KEY_BYTES: usize = 1_024;

/// The part size of an upload that copies every byte of another object.
pub const COPY_BYTES: u64 = 256 << 20;

/// One request's bound.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Reads a credential: `key=value` or `key: value` lines; `#` starts a comment. A line that is
/// refused is named by its number, never by what it holds.
pub fn parse_credential(credential: &Secret) -> Result<Credentials> {
    let refused = |reason: String| {
        InvalidSnafu {
            what: "the credential",
            reason,
        }
        .build()
    };
    let mut access_key_id = None;
    let mut secret_access_key = None;
    let mut session_token = None;
    let mut expiration = None;
    for (index, line) in credential.expose().lines().enumerate() {
        let number = index + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(['=', ':']) else {
            return Err(refused(format!("line {number} is not `key=value`")));
        };
        let key = key.trim().to_ascii_lowercase();
        let key = key.strip_prefix("aws_").unwrap_or(&key);
        let value = value.trim().to_owned();
        let place = match key {
            "access_key_id" => &mut access_key_id,
            "secret_access_key" => &mut secret_access_key,
            "session_token" => &mut session_token,
            "expiration" => &mut expiration,
            _ => {
                return Err(refused(format!(
                    "line {number} names none of access_key_id, secret_access_key, \
                     session_token and expiration"
                )));
            }
        };
        *place = Some(value).filter(|value| !value.is_empty());
    }
    let (Some(access_key_id), Some(secret_access_key)) = (access_key_id, secret_access_key) else {
        return Err(refused(
            "it names no access_key_id and secret_access_key".to_owned(),
        ));
    };
    let expiration = match expiration {
        Some(at) => Some(at.parse::<jiff::Timestamp>().map_err(|_| {
            refused("its expiration is not a time such as 2027-01-01T00:00:00Z".to_owned())
        })?),
        None => None,
    };
    Ok(Credentials::new(
        access_key_id,
        secret_access_key,
        session_token,
        expiration.map(SystemTime::from),
    ))
}

/// An object's tag: another version of it has another.
pub type Tag = Arc<str>;

/// One stored object of the prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredObject {
    /// The key, relative to the prefix.
    pub key: String,
    pub size: u64,
    /// The object's tag, where the store names one: another version has another.
    pub etag: Option<Tag>,
    pub modified: Option<SystemTime>,
}

/// One page of a listing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub objects: Vec<StoredObject>,
    /// The directories, each ending in `/`, that stand for the keys below them where the listing
    /// is of one directory's own entries.
    pub directories: Vec<String>,
    /// The next page, where there is one.
    pub next: Option<String>,
}

/// What an upload replaces.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Replaces {
    /// Nothing: the key holds no object.
    #[default]
    Nothing,
    /// The object of this tag, or any where the store named none.
    Object(Option<Tag>),
}

impl Replaces {
    fn condition(&self) -> WriteCondition<'_> {
        match self {
            Replaces::Nothing => WriteCondition::Absent,
            Replaces::Object(Some(tag)) => WriteCondition::Matches(tag),
            Replaces::Object(None) => WriteCondition::Always,
        }
    }
}

/// How a write went that names what it replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// The store has it, as the object of this tag.
    Stored(Option<Tag>),
    /// The key holds something else than what the write replaces.
    Refused,
    /// The store knows the multipart upload no more: it completed before, or it was ended.
    Vanished,
}

impl Written {
    fn of(outcome: WriteOutcome) -> Written {
        match outcome {
            WriteOutcome::Stored { etag } => Written::Stored(etag.map(quoted)),
            WriteOutcome::Refused => Written::Refused,
            WriteOutcome::Vanished => Written::Vanished,
        }
    }
}

/// How a change of an object's metadata went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Amended {
    /// The store has them, on the object of this tag.
    Stored(Option<Tag>),
    /// The key holds another object by now, or none.
    Refused,
    /// The store changes no metadata of this object without its bytes.
    Unable,
}

/// How the copy of a part went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copied {
    /// The upload has the part, of this tag.
    Part(String),
    /// The object it was to be copied from is another by now, or gone.
    Changed,
    /// The store copies no part.
    Unable,
}

/// A session's store.
#[derive(Clone, Debug)]
pub struct Store {
    origin: S3Origin,
    prefix_bytes: usize,
    /// The store answered that it knows no conditional write.
    unconditional: Arc<AtomicBool>,
    /// The store answered that it copies no part of an object.
    copies_none: Arc<AtomicBool>,
    /// The store answered that a copy takes no condition on what it replaces.
    copies_unconditional: Arc<AtomicBool>,
}

impl Store {
    /// The store `spec` names, signed with `credential`. Builds no connection.
    pub fn open(spec: &StoreSpec, credential: Option<&Secret>) -> Result<Store> {
        let Some(credential) = credential else {
            return InvalidSnafu {
                what: "a live mount of an S3 store",
                reason: "it names no credential",
            }
            .fail();
        };
        let credentials = parse_credential(credential)?;
        if !(spec.prefix.is_empty() || spec.prefix.ends_with('/')) || spec.prefix.starts_with('/') {
            return InvalidSnafu {
                what: "a store's prefix",
                reason: "empty, or ending in / and not starting with one",
            }
            .fail();
        }
        // The bucket is the mount's volume, a word of its tenant.
        if !is_bucket_name(&spec.bucket) {
            return InvalidSnafu {
                what: "the volume of an S3 store",
                reason: "a bucket's name is 3 to 63 of a-z, 0-9, `.` and -, with a letter or \
                         digit at both ends, and no IP address",
            }
            .fail();
        }
        let addressing = match spec.product.as_deref() {
            // A certificate of the store covers one label before its host.
            Some("aws") if !spec.bucket.contains('.') => Addressing::VirtualHost,
            _ => Addressing::Path,
        };
        let config = S3Config {
            id: "live-mount".to_owned(),
            endpoint: spec.endpoint.clone(),
            region: spec
                .region
                .clone()
                .unwrap_or_else(|| DEFAULT_REGION.to_owned()),
            bucket: spec.bucket.clone(),
            prefix: spec.prefix.clone(),
            addressing,
            // The provider below signs instead.
            credentials: CredentialsConfig::Environment {},
            conditional_create: None,
            part_bytes: PART_BYTES,
            max_concurrent_parts: 0,
            request_timeout_secs: REQUEST_TIMEOUT.as_secs(),
        };
        let settings = StoreSnafu {
            what: "the store's settings",
        };
        let config = OriginConfig::S3(Box::new(config));
        config.validate().context(settings)?;
        let OriginConfig::S3(config) = config else {
            return InvalidSnafu {
                what: "a live mount's store",
                reason: "it is no S3 store",
            }
            .fail();
        };
        let client = OriginClient::new(ClientSettings {
            max_redirects: 0,
            ..ClientSettings::default()
        })
        .context(StoreSnafu {
            what: "a client of the store",
        })?;
        let provider = CredentialsProvider::fixed(credentials);
        let origin = S3Origin::with_credentials(&config, client, provider).context(settings)?;
        Ok(Store {
            origin,
            prefix_bytes: spec.prefix.len(),
            unconditional: Arc::default(),
            copies_none: Arc::default(),
            copies_unconditional: Arc::default(),
        })
    }

    /// Whether the volume is a directory of its bucket, which can have a marker as any other.
    pub fn has_root(&self) -> bool {
        self.prefix_bytes > 0
    }

    /// Whether the store takes `key`.
    pub fn takes(&self, key: &str) -> bool {
        self.prefix_bytes + key.len() <= MAX_KEY_BYTES
    }

    /// The page `from` of the keys that begin with `directory`, which is empty or ends in `/`: of
    /// `its_own` entries alone, or of everything below it.
    pub async fn page(&self, directory: &str, its_own: bool, from: Option<&str>) -> Result<Page> {
        let from = from.map(ListFrom::Page);
        let page = if its_own {
            self.origin.list_directory(directory, from).await
        } else {
            self.origin.list(directory, from).await
        };
        let page = page.context(StoreSnafu { what: "a listing" })?;
        let objects = page.objects.into_iter().map(|object| StoredObject {
            key: object.key,
            size: object.size,
            etag: object.etag.map(quoted),
            modified: object.last_modified,
        });
        Ok(Page {
            objects: objects.collect(),
            directories: page.directories,
            next: page.next,
        })
    }

    /// What the store holds under `key`, with its metadata.
    pub async fn head(&self, key: &str) -> Result<Option<(StoredObject, Metadata)>> {
        let meta = self.origin.head(key).await.context(StoreSnafu {
            what: format!("a look at {key}"),
        })?;
        Ok(meta.map(|meta| {
            let object = StoredObject {
                key: key.to_owned(),
                size: meta.size,
                etag: meta.etag.map(quoted),
                modified: meta.last_modified,
            };
            (object, meta.metadata)
        }))
    }

    /// Gives `take` `length` bytes at `start` of the version `etag` of `key`, frame by frame,
    /// until it breaks, and `tell` its metadata before them. A read that breaks goes on from the
    /// byte that arrived last. `false` where the key holds another version, or none.
    pub async fn read<T, F>(
        &self,
        key: &str,
        etag: Option<&str>,
        (start, length): (u64, u64),
        tell: T,
        mut take: F,
    ) -> Result<bool>
    where
        T: FnOnce(&Metadata) + Send,
        F: FnMut(&[u8]) -> Result<ControlFlow<()>> + Send,
    {
        let mut tell = Some(tell);
        let bounds = ReadBounds {
            timeout: REQUEST_TIMEOUT,
            deadline: None,
        };
        let mut got = 0u64;
        let mut failures = 0usize;
        while got < length {
            let before = got;
            let answered: agentrun_origin::Result<Result<ControlFlow<()>>> = async {
                let mut body = self
                    .origin
                    .read_range_if(key, start + got, length - got, bounds, etag)
                    .await?;
                if let Some(tell) = tell.take() {
                    tell(&body.metadata());
                }
                while let Some(frame) = body.next_frame().await? {
                    got += frame.len() as u64;
                    match take(&frame) {
                        Ok(ControlFlow::Continue(())) => {}
                        ended => return Ok(ended),
                    }
                }
                Ok(Ok(ControlFlow::Continue(())))
            }
            .await;
            if got > before {
                failures = 0;
            }
            let error = match answered {
                Ok(Err(error)) => return Err(error),
                Ok(Ok(ControlFlow::Break(()))) => return Ok(true),
                Ok(Ok(ControlFlow::Continue(()))) if got > before => continue,
                Ok(Ok(ControlFlow::Continue(()))) => {
                    return DamagedSnafu {
                        what: "a read of the store",
                        reason: format!("{key} ends {} bytes early", length - got),
                    }
                    .fail();
                }
                Err(error) => error,
            };
            if matches!(error.http_status(), Some(404 | 412 | 416)) {
                return Ok(false);
            }
            let Some(delay) = RETRY_DELAYS
                .get(failures)
                .filter(|_| error.fault() == agentrun_origin::Fault::NotNow)
            else {
                return Err(error).context(StoreSnafu {
                    what: format!("a read of {key}"),
                });
            };
            failures += 1;
            tokio::time::sleep(*delay).await;
        }
        Ok(true)
    }

    /// Stores `body` with `metadata` under `key` where the key holds what it replaces.
    pub async fn put(
        &self,
        key: &str,
        body: Bytes,
        metadata: &Metadata,
        replaces: &Replaces,
    ) -> Result<Written> {
        let what = format!("an upload of {key}");
        let put = self.conditioned(replaces, &what, |condition| {
            self.origin.put_if(key, body.clone(), metadata, condition)
        });
        put.await.map(Written::of)
    }

    /// Opens an upload of `key` in parts. One that is neither completed nor ended stays in the
    /// store and is paid for, and no listing shows it.
    pub async fn begin(&self, key: &str, metadata: &Metadata) -> Result<String> {
        let opened = self.origin.create_upload_with(key, metadata).await;
        opened.context(StoreSnafu {
            what: format!("an upload of {key}"),
        })
    }

    /// Sends part `number` of `upload`; answers its tag.
    pub async fn send_part(
        &self,
        key: &str,
        upload: &str,
        number: u32,
        body: Bytes,
    ) -> Result<String> {
        let sent = self.origin.upload_part(key, upload, number, body).await;
        sent.context(StoreSnafu {
            what: format!("an upload of {key}"),
        })
    }

    /// Whether the store copies parts of its objects, as far as it said.
    pub fn copies(&self) -> bool {
        !self.copies_none.load(Ordering::Relaxed)
    }

    /// Has the store take part `number` of `upload` from `range`, an offset and a length, of the
    /// version `etag` of `from`.
    pub async fn copy_part(
        &self,
        (from, etag): (&str, Option<&str>),
        range: (u64, u64),
        key: &str,
        upload: &str,
        number: u32,
    ) -> Result<Copied> {
        let source = CopySource {
            key: from,
            tag: etag,
        };
        let copied = self.origin.copy_part(source, range, key, upload, number);
        let error = match copied.await {
            Ok(CopyOutcome::Copied(tag)) => return Ok(Copied::Part(tag)),
            Ok(CopyOutcome::SourceChanged) => return Ok(Copied::Changed),
            Err(error) => error,
        };
        // One that ignores that a part is to be copied answers it as a part without bytes.
        let unable = matches!(error, OriginError::Refused { .. })
            || matches!(error.http_status(), Some(400 | 405 | 501));
        if !unable {
            return Err(error).context(StoreSnafu {
                what: format!("a copy of {from}"),
            });
        }
        if !self.copies_none.swap(true, Ordering::Relaxed) {
            tracing::warn!(%error, "the store copies no part of an object: the bytes of a renamed file go through this node");
        }
        Ok(Copied::Unable)
    }

    /// Has the store set `changes` in the metadata of the version `etag` of `key`, and leave
    /// everything else of the object as it is.
    pub async fn amend(&self, key: &str, etag: &Tag, changes: &Metadata) -> Result<Amended> {
        let change = |condition| {
            self.origin
                .change_metadata(key, Some(etag), changes, condition)
        };
        let is_plain = |flag: &AtomicBool| flag.load(Ordering::Relaxed);
        let mut condition = WriteCondition::Matches(etag);
        if is_plain(&self.unconditional) || is_plain(&self.copies_unconditional) {
            condition = WriteCondition::Always;
        }
        let mut changed = change(condition).await;
        if condition != WriteCondition::Always
            && matches!(&changed, Err(error) if error.http_status() == Some(501))
        {
            // What it copies is still the version named.
            changed = change(WriteCondition::Always).await;
            if changed.is_ok() {
                self.copies_unconditional.store(true, Ordering::Relaxed);
            }
        }
        match changed {
            Ok(WriteOutcome::Stored { etag }) => Ok(Amended::Stored(etag.map(quoted))),
            Ok(WriteOutcome::Refused | WriteOutcome::Vanished) => Ok(Amended::Refused),
            Err(error) if matches!(error.http_status(), Some(400 | 405 | 501)) => {
                tracing::warn!(%key, %error, "the store does not change this object's metadata: its bytes are sent again with them");
                Ok(Amended::Unable)
            }
            Err(error) => Err(error).context(StoreSnafu {
                what: format!("a change of the metadata of {key}"),
            }),
        }
    }

    /// Completes `upload` where the key holds what it replaces.
    pub async fn complete(
        &self,
        key: &str,
        upload: &str,
        parts: &[(u32, String)],
        replaces: &Replaces,
    ) -> Result<Written> {
        let what = format!("an upload of {key}");
        let completed = self.conditioned(replaces, &what, |condition| {
            self.origin
                .complete_upload_if(key, upload, parts, condition)
        });
        completed.await.map(Written::of)
    }

    /// Ends `upload`, with the parts it has.
    pub async fn abort(&self, key: &str, upload: &str) {
        let _ = self.origin.abort_upload(key, upload).await;
    }

    /// Sends a write under the condition of what it replaces, and once more without one where
    /// the store knows none.
    async fn conditioned<'a, F, W>(
        &self,
        replaces: &'a Replaces,
        what: &str,
        send: F,
    ) -> Result<WriteOutcome>
    where
        F: Fn(WriteCondition<'a>) -> W,
        W: Future<Output = agentrun_origin::Result<WriteOutcome>>,
    {
        let condition = if self.unconditional.load(Ordering::Relaxed) {
            WriteCondition::Always
        } else {
            replaces.condition()
        };
        let mut sent = send(condition).await;
        if condition != WriteCondition::Always
            && matches!(&sent, Err(error) if error.http_status() == Some(501))
        {
            if !self.unconditional.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    "the store takes no conditional write: a write may land over another writer's"
                );
            }
            sent = send(WriteCondition::Always).await;
        }
        sent.context(StoreSnafu { what })
    }

    /// Stores a directory's marker with `metadata`, over one that is there. One that fails looks
    /// whether the store has it all the same.
    pub async fn put_marker(&self, key: &str, metadata: &Metadata) -> Result<()> {
        let put = self.put(key, Bytes::new(), metadata, &Replaces::Object(None));
        let Err(error) = put.await else {
            return Ok(());
        };
        match self.head(key).await {
            Ok(Some((_, held))) if held == *metadata => Ok(()),
            _ => Err(error),
        }
    }

    /// Deletes the version `etag` of `key`, or whatever it holds where that is `None`; `false`
    /// where the key holds another, which stays. An absent key is deleted already.
    pub async fn delete(&self, key: &str, etag: Option<&str>) -> Result<bool> {
        let etag = etag.filter(|_| !self.unconditional.load(Ordering::Relaxed));
        let mut sent = self.origin.delete(key, etag).await;
        if etag.is_some() && matches!(&sent, Err(error) if error.http_status() == Some(501)) {
            sent = self.origin.delete(key, None).await;
        }
        let outcome = sent.context(StoreSnafu {
            what: format!("a delete of {key}"),
        })?;
        Ok(outcome != agentrun_origin::DeleteOutcome::NotDeleted)
    }
}

/// A tag as a condition names it: some listings leave the quotes out.
fn quoted(tag: String) -> Tag {
    if tag.starts_with('"') || tag.starts_with("W/") {
        tag.into()
    } else {
        format!("\"{tag}\"").into()
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
