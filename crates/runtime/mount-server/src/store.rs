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
//! A directory the store keeps is a marker object, its key ending in `/`; any other directory
//! is implied by the keys under it.

use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use agentrun_origin::{
    Addressing, ClientSettings, Credentials, CredentialsConfig, CredentialsProvider, Metadata,
    OriginClient, OriginConfig, RETRY_DELAYS, ReadBounds, S3Config, S3Origin, WriteCondition,
    WriteOutcome, is_bucket_name,
};
use bytes::Bytes;
use futures_util::{StreamExt, TryStreamExt, stream};
use snafu::ResultExt;

use crate::error::{DamagedSnafu, FileSnafu, InvalidSnafu, Result, StoreSnafu};
use crate::protocol::{Secret, StoreSpec};

/// The region a store that names none signs for.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The part size of a multipart upload, and the largest file sent in one put.
pub const PART_BYTES: u64 = 16 << 20;

/// The largest file the store takes: an upload has at most 10,000 parts.
pub const MAX_FILE_BYTES: u64 = PART_BYTES * 10_000;

/// The longest key a store takes, the prefix counted.
pub const MAX_KEY_BYTES: usize = 1_024;

/// The most bytes one ranged read asks for.
pub const READ_CHUNK: u64 = 16 << 20;

/// The ranged reads of one file in flight.
const READS_AT_ONCE: usize = 4;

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

/// One stored object of the prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredObject {
    /// The key, relative to the prefix.
    pub key: String,
    pub size: u64,
    /// The object's tag, where the store names one: another version has another.
    pub etag: Option<String>,
    pub modified: Option<SystemTime>,
}

/// What an upload replaces.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Replaces {
    /// Nothing: the key holds no object.
    #[default]
    Nothing,
    /// The object of this tag, or any where the store named none.
    Object(Option<String>),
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

/// How an upload or a read of one version went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Versioned<T> {
    /// It is done.
    Done(T),
    /// The key holds this object, which is another than the one named, or none.
    Changed(Option<StoredObject>),
}

/// A session's store.
#[derive(Clone, Debug)]
pub struct Store {
    origin: S3Origin,
    prefix_bytes: usize,
    /// The store answered that it knows no conditional write.
    unconditional: Arc<AtomicBool>,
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
        })
    }

    /// Whether the store takes `key`.
    pub fn takes(&self, key: &str) -> bool {
        self.prefix_bytes + key.len() <= MAX_KEY_BYTES
    }

    /// Every object of the prefix, in key order; a prefix of more than `most` is refused.
    pub async fn list(&self, most: usize) -> Result<Vec<StoredObject>> {
        let mut objects = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let page = self
                .origin
                .list("", token.as_deref().map(agentrun_origin::ListFrom::Page))
                .await
                .context(StoreSnafu { what: "a listing" })?;
            objects.extend(page.objects.into_iter().map(|object| StoredObject {
                key: object.key,
                size: object.size,
                etag: object.etag.map(quoted),
                modified: object.last_modified,
            }));
            if objects.len() > most {
                return InvalidSnafu {
                    what: "a live mount's volume",
                    reason: format!("it holds more than {most} objects"),
                }
                .fail();
            }
            match page.next {
                Some(next) => token = Some(next),
                None => return Ok(objects),
            }
        }
    }

    /// What the store holds under `key`.
    pub async fn head(&self, key: &str) -> Result<Option<StoredObject>> {
        let meta = self.origin.head(key).await.context(StoreSnafu {
            what: format!("a look at {key}"),
        })?;
        Ok(meta.map(|meta| StoredObject {
            key: key.to_owned(),
            size: meta.size,
            etag: meta.etag.map(quoted),
            modified: meta.last_modified,
        }))
    }

    /// Reads the version `etag` of `key`, of `size` bytes, into `file`: whole, or not at all.
    pub async fn get_into(
        &self,
        key: &str,
        size: u64,
        etag: Option<&str>,
        file: &Path,
    ) -> Result<Versioned<()>> {
        let out = std::fs::File::create(file).context(FileSnafu {
            what: "make",
            path: file,
        })?;
        let write = |at: u64, bytes: &[u8]| {
            out.write_all_at(bytes, at).context(FileSnafu {
                what: "write",
                path: file,
            })
        };
        if self.read(key, size, etag, &write).await? {
            return Ok(Versioned::Done(()));
        }
        Ok(Versioned::Changed(self.head(key).await?))
    }

    /// Whether `object` holds the `size` bytes that `ours` answers in ranges.
    async fn holds<F>(&self, object: &StoredObject, size: u64, ours: &F) -> Result<bool>
    where
        F: Fn(u64, &[u8]) -> Result<bool> + Sync,
    {
        if size != object.size {
            return Ok(false);
        }
        let differs = AtomicBool::new(false);
        let compare = |at: u64, bytes: &[u8]| {
            if !ours(at, bytes)? {
                differs.store(true, Ordering::Relaxed);
            }
            Ok(())
        };
        let whole = self
            .read(&object.key, size, object.etag.as_deref(), &compare)
            .await?;
        Ok(whole && !differs.into_inner())
    }

    /// Gives `take` every byte of one version of `key`, in ranges of which some are in flight at
    /// once; `false` where the key does not hold that version.
    async fn read<F>(&self, key: &str, size: u64, etag: Option<&str>, take: &F) -> Result<bool>
    where
        F: Fn(u64, &[u8]) -> Result<()> + Sync,
    {
        let starts = (0..size.div_ceil(READ_CHUNK)).map(|index| index * READ_CHUNK);
        let read: Result<()> = stream::iter(starts)
            .map(|start| {
                let length = READ_CHUNK.min(size - start);
                self.read_chunk(key, start, length, etag, take)
            })
            .buffer_unordered(READS_AT_ONCE)
            .try_collect()
            .await;
        match read {
            Ok(()) => Ok(true),
            Err(error) if matches!(error.store_status(), Some(404 | 412 | 416)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Reads one range; one that breaks goes on from the byte that arrived last.
    async fn read_chunk<F>(
        &self,
        key: &str,
        start: u64,
        length: u64,
        etag: Option<&str>,
        take: &F,
    ) -> Result<()>
    where
        F: Fn(u64, &[u8]) -> Result<()> + Sync,
    {
        let bounds = ReadBounds {
            timeout: REQUEST_TIMEOUT,
            deadline: None,
        };
        let mut got = 0u64;
        let mut failures = 0usize;
        while got < length {
            let before = got;
            let answered: agentrun_origin::Result<Result<()>> = async {
                let mut body = self
                    .origin
                    .read_range_if(key, start + got, length - got, bounds, etag)
                    .await?;
                while let Some(frame) = body.next_frame().await? {
                    if let Err(error) = take(start + got, &frame) {
                        return Ok(Err(error));
                    }
                    got += frame.len() as u64;
                }
                Ok(Ok(()))
            }
            .await;
            if got > before {
                failures = 0;
            }
            let error = match answered {
                Ok(Err(error)) => return Err(error),
                Ok(Ok(())) if got > before => continue,
                Ok(Ok(())) => {
                    return DamagedSnafu {
                        what: "a read of the store",
                        reason: format!("{key} ends {} bytes early", length - got),
                    }
                    .fail();
                }
                Err(error) => error,
            };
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
        Ok(())
    }

    /// Stores the bytes of `file` under `key` where the key holds what they replace; answers the
    /// new object's tag. Where the key holds these bytes already, an earlier upload stored them
    /// and its answer was lost. A failed upload looks for that too: a file that is renamed next
    /// leaves the object that it is known to have, and no other.
    pub async fn put_file(
        &self,
        key: &str,
        file: &Path,
        replaces: &Replaces,
    ) -> Result<Versioned<Option<String>>> {
        let reading = FileSnafu {
            what: "read",
            path: file,
        };
        let source = std::fs::File::open(file).context(reading)?;
        let size = source.metadata().context(reading)?.len();
        let source = Arc::new(source);
        let read = |offset: u64, length: u64| {
            let source = Arc::clone(&source);
            async move {
                let mut buf = vec![0u8; usize::try_from(length).unwrap_or(0)];
                let read = tokio::task::spawn_blocking(move || {
                    source.read_exact_at(&mut buf, offset).map(|()| buf)
                });
                let read = read.await.unwrap_or_else(|e| Err(std::io::Error::other(e)));
                read.map(Bytes::from).context(reading)
            }
        };
        let what = format!("an upload of {key}");
        if size <= PART_BYTES {
            let body = read(0, size).await?;
            let none = Metadata::new();
            let sent = self
                .conditioned(replaces, &what, |condition| {
                    self.origin.put_if(key, body.clone(), &none, condition)
                })
                .await;
            let ours = |at: u64, bytes: &[u8]| {
                let at = usize::try_from(at).unwrap_or(usize::MAX);
                Ok(body.get(at..at.saturating_add(bytes.len())) == Some(bytes))
            };
            return self.settled(key, size, sent, &ours).await;
        }
        let what = what.as_str();
        let upload = self
            .origin
            .create_upload(key)
            .await
            .context(StoreSnafu { what })?;
        let sent = async {
            let mut parts = Vec::new();
            let mut offset = 0u64;
            let mut number = 1u32;
            while offset < size {
                let length = PART_BYTES.min(size - offset);
                let body = read(offset, length).await?;
                let tag = self
                    .origin
                    .upload_part(key, &upload, number, body)
                    .await
                    .context(StoreSnafu { what })?;
                parts.push((number, tag));
                offset += length;
                number += 1;
            }
            self.conditioned(replaces, what, |condition| {
                self.origin
                    .complete_upload_if(key, &upload, &parts, condition)
            })
            .await
        }
        .await;
        if !matches!(sent, Ok(WriteOutcome::Stored { .. })) {
            // Parts that stay are stored and paid for, and no listing shows them.
            let _ = self.origin.abort_upload(key, &upload).await;
        }
        let ours = |at: u64, bytes: &[u8]| {
            let mut own = vec![0u8; bytes.len()];
            source.read_exact_at(&mut own, at).context(reading)?;
            Ok(own == bytes)
        };
        self.settled(key, size, sent, &ours).await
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

    /// What became of a write: one the store refused, or whose answer never came, looks at what
    /// the key holds.
    async fn settled<F>(
        &self,
        key: &str,
        size: u64,
        sent: Result<WriteOutcome>,
        ours: &F,
    ) -> Result<Versioned<Option<String>>>
    where
        F: Fn(u64, &[u8]) -> Result<bool> + Sync,
    {
        let sent = match sent {
            Ok(WriteOutcome::Stored { etag }) => return Ok(Versioned::Done(etag.map(quoted))),
            Ok(sent) => sent,
            Err(error) => {
                return match self.head(key).await {
                    Ok(Some(object)) if self.holds(&object, size, ours).await.unwrap_or(false) => {
                        Ok(Versioned::Done(object.etag))
                    }
                    _ => Err(error),
                };
            }
        };
        let held = self.head(key).await?;
        if let Some(object) = &held
            && self.holds(object, size, ours).await?
        {
            return Ok(Versioned::Done(object.etag.clone()));
        }
        if sent == WriteOutcome::Vanished {
            return DamagedSnafu {
                what: "an upload",
                reason: format!("the store forgot the upload of {key}"),
            }
            .fail();
        }
        Ok(Versioned::Changed(held))
    }

    /// Stores a directory's marker. One that fails looks whether the store has it all the same.
    pub async fn put_marker(&self, key: &str) -> Result<()> {
        let put = self.origin.put(key, Bytes::new()).await;
        let put = put.context(StoreSnafu {
            what: format!("a put of {key}"),
        });
        match put {
            Err(error) if !matches!(self.head(key).await, Ok(Some(_))) => Err(error),
            _ => Ok(()),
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
fn quoted(tag: String) -> String {
    if tag.starts_with('"') || tag.starts_with("W/") {
        tag
    } else {
        format!("\"{tag}\"")
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
