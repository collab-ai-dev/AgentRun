//! Uploads: one object stored as a new physical copy.
//!
//! - A stat first: an equal size answers already present. A copy whose ID was made for this very
//!   store is not asked for: nothing can stand under it.
//! - An object of at most one part is one put; a larger one is a multipart upload whose part size
//!   is raised to `ceil(size / 10,000)`, with at most `max_concurrent_parts` parts in flight.
//! - A content name's SHA-256 is computed while the object is read, in order, and a mismatch is
//!   refused before any completion; an assigned name is held to its size.
//! - A resumable put returns its upload and that one's part size when it stops
//!   ([`OriginError::resumable_upload`]). A resume cuts the object as the upload did, whatever the
//!   setting is by now: the same number at another offset would be other bytes. It lists the
//!   upload's parts and reuses a part only if both its number and its length match (every part is
//!   still read to hash it); a vanished upload opens a new one.
//! - An object already present at completion aborts the upload.
//! - Every part takes a place from the caller's [`PartPermits`] while it is read and sent.

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::io;
use std::os::unix::fs::FileExt;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_error::BoxError;
use bytes::Bytes;
use sha2::{Digest, Sha256};
use snafu::{IntoError, ResultExt};
use tokio::task::JoinSet;

use crate::error::{
    GivenUpSnafu, IntegritySnafu, IoSnafu, OriginError, Result, TaskSnafu, UploadStoppedSnafu,
    VanishedSnafu,
};
use crate::key::PhysicalCopy;
use crate::metrics::METRICS;
use crate::origin::{CompleteOutcome, MAX_PARTS, Origin, PutOutcome};

/// The bytes of one object to upload, read at offsets.
pub trait UploadBody: Send + Sync + 'static {
    /// The number of bytes.
    fn size(&self) -> u64;

    /// Fills `buf` from `offset`.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
}

impl UploadBody for std::fs::File {
    fn size(&self) -> u64 {
        self.metadata().map(|m| m.len()).unwrap_or(0)
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.read_exact_at(buf, offset)
    }
}

impl UploadBody for Bytes {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let start = usize::try_from(offset).map_err(|_| io::ErrorKind::UnexpectedEof)?;
        let bytes = start
            .checked_add(buf.len())
            .and_then(|end| self.get(start..end))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        buf.copy_from_slice(bytes);
        Ok(())
    }
}

/// Places a part waits for before it is read and sent (the remote scheduler's Publish class).
pub trait PartPermits: Send + Sync + 'static {
    /// What a part holds while in flight.
    type Permit: Send + 'static;

    /// Waits for a place.
    fn acquire(&self) -> impl Future<Output = Self::Permit> + Send;
}

/// No places: parts are bounded by `max_concurrent_parts` alone.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPermits;

impl PartPermits for NoPermits {
    type Permit = ();

    async fn acquire(&self) {}
}

/// How an upload ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadOutcome {
    /// The copy is stored.
    Stored,
    /// The copy was already present.
    AlreadyPresent,
}

/// What an upload did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadReport {
    /// How it ended.
    pub outcome: UploadOutcome,
    /// The parts it sent (0 for a single put or an object already present).
    pub sent_parts: u32,
    /// The parts a resume reused.
    pub reused_parts: u32,
    /// The multipart upload it completed, if any.
    pub upload_id: Option<String>,
}

/// An upload that was left open, as whoever resumes it keeps it: `<part bytes>/<upload ID>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenUpload {
    /// The length of each of its parts but the last.
    pub part_bytes: u64,
    /// Its ID at the origin.
    pub id: String,
}

impl OpenUpload {
    /// The upload `id` of an object cut into parts of `part_bytes`.
    pub fn new(part_bytes: u64, id: impl Into<String>) -> Self {
        OpenUpload {
            part_bytes,
            id: id.into(),
        }
    }
}

impl fmt::Display for OpenUpload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.part_bytes, self.id)
    }
}

impl FromStr for OpenUpload {
    type Err = OriginError;

    fn from_str(text: &str) -> Result<Self> {
        let parsed = (text.split_once('/')).and_then(|(part_bytes, id)| {
            let part_bytes = part_bytes.parse().ok().filter(|&bytes| bytes > 0)?;
            (!id.is_empty()).then(|| OpenUpload::new(part_bytes, id))
        });
        parsed.ok_or_else(|| {
            IntegritySnafu {
                reason: format!("{text:?} names no open upload"),
            }
            .build()
        })
    }
}

/// One object to store as a new physical copy.
#[derive(Debug)]
pub struct Upload<'a> {
    /// The origin.
    pub origin: &'a Origin,
    /// The copy to store.
    pub copy: PhysicalCopy,
    /// The object's size, as the record that names it says.
    pub size: u64,
    /// The upload the job's row kept from an earlier attempt.
    pub resume: Option<OpenUpload>,
    /// Whether the copy's ID was made for this store, so that no earlier attempt used it: the
    /// origin is not asked first whether it holds the copy.
    pub minted: bool,
}

impl Upload<'_> {
    /// Stores `body` as the copy.
    pub async fn send<B: UploadBody, P: PartPermits>(
        &self,
        body: Arc<B>,
        permits: Arc<P>,
    ) -> Result<UploadReport> {
        self.send_until(body, permits, std::future::pending()).await
    }

    /// [`Upload::send`] until `given_up` ends: what is on its way is dropped then, and the error
    /// names the open upload where there is one ([`OriginError::resumable_upload`]). The request
    /// that opens an upload and the one that completes it run to their end, so none is open that
    /// nobody knows of.
    pub async fn send_until<B: UploadBody, P: PartPermits>(
        &self,
        body: Arc<B>,
        permits: Arc<P>,
        given_up: impl Future<Output = ()> + Send,
    ) -> Result<UploadReport> {
        let mut given_up = std::pin::pin!(given_up);
        let key = self.copy.key();
        if body.size() != self.size {
            return IntegritySnafu {
                reason: format!(
                    "{} holds {} bytes, not the {} its record names",
                    self.copy.name,
                    body.size(),
                    self.size
                ),
            }
            .fail();
        }
        let stored = if self.minted {
            None
        } else {
            tokio::select! {
                biased;
                () = given_up.as_mut() => return Err(self.given_up()),
                stored = self.origin.head(&key) => stored?,
            }
        };
        if let Some(meta) = stored {
            if meta.size != self.size {
                return IntegritySnafu {
                    reason: format!("{key} is stored at {} bytes, not {}", meta.size, self.size),
                }
                .fail();
            }
            if let Some(upload) = &self.resume {
                self.origin.abort_upload(&key, &upload.id).await?;
            }
            METRICS.already_present_total.inc();
            return Ok(UploadReport {
                outcome: UploadOutcome::AlreadyPresent,
                sent_parts: 0,
                reused_parts: 0,
                upload_id: None,
            });
        }
        let settings = self.origin.upload_settings();
        let part_bytes = match &self.resume {
            Some(upload) => upload.part_bytes,
            None => part_size(settings.part_bytes, self.size),
        };
        if self.size <= part_bytes {
            return tokio::select! {
                biased;
                () = given_up.as_mut() => Err(self.given_up()),
                sent = self.single(&key, body, permits) => sent,
            };
        }
        self.multipart(
            &key,
            body,
            permits,
            part_bytes,
            settings.max_concurrent_parts.max(1),
            given_up,
        )
        .await
    }

    /// The error of an upload that its caller gave up: it names the upload that it resumed.
    fn given_up(&self) -> OriginError {
        let error = GivenUpSnafu.build();
        match &self.resume {
            Some(upload) => stopped(upload.clone(), error),
            None => error,
        }
    }

    async fn single<B: UploadBody, P: PartPermits>(
        &self,
        key: &str,
        body: Arc<B>,
        permits: Arc<P>,
    ) -> Result<UploadReport> {
        let _permit = permits.acquire().await;
        let bytes = read_part(&body, 0, self.size).await?;
        let mut named = Named::new(self.copy.name);
        named.update(&bytes);
        named.check()?;
        let outcome = match self.origin.put(key, bytes).await? {
            PutOutcome::Stored => UploadOutcome::Stored,
            PutOutcome::AlreadyPresent => {
                METRICS.already_present_total.inc();
                UploadOutcome::AlreadyPresent
            }
        };
        if let Some(upload) = &self.resume {
            // The object went up whole this time; the earlier upload is left over.
            let _ = self.origin.abort_upload(key, &upload.id).await;
        }
        Ok(UploadReport {
            outcome,
            sent_parts: 0,
            reused_parts: 0,
            upload_id: None,
        })
    }

    async fn multipart<B: UploadBody, P: PartPermits>(
        &self,
        key: &str,
        body: Arc<B>,
        permits: Arc<P>,
        part_bytes: u64,
        concurrency: usize,
        mut given_up: Pin<&mut (impl Future<Output = ()> + Send)>,
    ) -> Result<UploadReport> {
        let mut held: HashMap<u32, (u64, String)> = HashMap::new();
        let stopped = |id: &str, error| stopped(OpenUpload::new(part_bytes, id), error);
        let upload = match &self.resume {
            Some(OpenUpload { id: upload, .. }) => {
                let listed = tokio::select! {
                    biased;
                    () = given_up.as_mut() => return Err(self.given_up()),
                    listed = self.origin.list_parts(key, upload) => listed,
                };
                match listed {
                    Ok(Some(parts)) => {
                        held = parts
                            .into_iter()
                            .map(|p| (p.number, (p.size, p.tag)))
                            .collect();
                        upload.clone()
                    }
                    Ok(None) => self.origin.create_upload(key).await?,
                    Err(error) => return Err(stopped(upload, error)),
                }
            }
            None => self.origin.create_upload(key).await?,
        };
        let parts = self.size.div_ceil(part_bytes);
        let mut named = Named::new(self.copy.name);
        let mut tags: Vec<Option<String>> = vec![None; usize::try_from(parts).unwrap_or(0)];
        let mut in_flight: JoinSet<(u32, Result<String>)> = JoinSet::new();
        let mut sent = 0u32;
        let mut reused = 0u32;
        let parts_sent = async {
            for index in 0..parts {
                let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
                let offset = index * part_bytes;
                let length = part_bytes.min(self.size - offset);
                let kept = held.get(&number).filter(|(size, _)| *size == length);
                if let Some((_, tag)) = kept
                    && !named.hashes()
                {
                    // The origin holds the part and nothing here hashes it: it is not read.
                    if let Some(slot) = tags.get_mut(index as usize) {
                        *slot = Some(tag.clone());
                    }
                    reused += 1;
                    continue;
                }
                while in_flight.len() >= concurrency {
                    join_one(&mut in_flight, &mut tags).await?;
                }
                let permit = permits.acquire().await;
                let bytes = read_part(&body, offset, length).await?;
                named.update(&bytes);
                if let Some((_, tag)) = kept {
                    if let Some(slot) = tags.get_mut(index as usize) {
                        *slot = Some(tag.clone());
                    }
                    reused += 1;
                    continue;
                }
                let origin = self.origin.clone();
                let key = key.to_owned();
                let upload = upload.clone();
                sent += 1;
                in_flight.spawn(async move {
                    let _permit = permit;
                    (
                        number,
                        origin.upload_part(&key, &upload, number, bytes).await,
                    )
                });
            }
            while !in_flight.is_empty() {
                join_one(&mut in_flight, &mut tags).await?;
            }
            Ok::<(), OriginError>(())
        };
        let outcome: Result<()> = tokio::select! {
            biased;
            () = given_up => GivenUpSnafu.fail(),
            outcome = parts_sent => outcome,
        };
        if let Err(error) = outcome {
            // The parts on their way go with it.
            in_flight.shutdown().await;
            return Err(stopped(&upload, error));
        }
        if let Err(error) = named.check() {
            // The bytes are not the object's: nothing of this upload may complete.
            let _ = self.origin.abort_upload(key, &upload).await;
            return Err(error);
        }
        let list: Vec<(u32, String)> = tags
            .into_iter()
            .enumerate()
            .filter_map(|(i, tag)| Some((u32::try_from(i + 1).ok()?, tag?)))
            .collect();
        if list.len() as u64 != parts {
            return Err(stopped(
                &upload,
                IntegritySnafu {
                    reason: "a part has no tag",
                }
                .build(),
            ));
        }
        let outcome = match self.origin.complete_upload(key, &upload, &list).await {
            Ok(CompleteOutcome::Stored) => UploadOutcome::Stored,
            Ok(CompleteOutcome::AlreadyPresent) => {
                self.origin
                    .abort_upload(key, &upload)
                    .await
                    .map_err(|e| stopped(&upload, e))?;
                METRICS.already_present_total.inc();
                UploadOutcome::AlreadyPresent
            }
            Ok(CompleteOutcome::Vanished) => {
                // A completion whose answer was lost, or an upload aborted meanwhile.
                match self.origin.head(key).await {
                    Ok(Some(meta)) if meta.size == self.size => UploadOutcome::Stored,
                    // The next attempt opens a new upload: nothing to resume.
                    Ok(_) => return VanishedSnafu { upload_id: upload }.fail(),
                    Err(error) => return Err(error),
                }
            }
            Err(error) => return Err(stopped(&upload, error)),
        };
        Ok(UploadReport {
            outcome,
            sent_parts: sent,
            reused_parts: reused,
            upload_id: Some(upload),
        })
    }
}

/// The part size of an object of `size` bytes: the configured size, raised to
/// `ceil(size / 10,000)` so no upload has more than 10,000 parts.
pub fn part_size(configured: u64, size: u64) -> u64 {
    configured.max(size.div_ceil(MAX_PARTS)).max(1)
}

fn stopped(upload: OpenUpload, error: OriginError) -> OriginError {
    if error.resumable_upload().is_some() {
        return error;
    }
    UploadStoppedSnafu { upload }.into_error(BoxError::new(error))
}

async fn join_one(
    in_flight: &mut JoinSet<(u32, Result<String>)>,
    tags: &mut [Option<String>],
) -> Result<()> {
    let Some(joined) = in_flight.join_next().await else {
        return Ok(());
    };
    let (number, tag) = joined.context(TaskSnafu)?;
    let tag = tag?;
    if let Some(slot) = tags.get_mut(number as usize - 1) {
        *slot = Some(tag);
    }
    Ok(())
}

async fn read_part<B: UploadBody>(body: &Arc<B>, offset: u64, length: u64) -> Result<Bytes> {
    let body = Arc::clone(body);
    tokio::task::spawn_blocking(move || {
        let mut buf = vec![0u8; usize::try_from(length).unwrap_or(usize::MAX)];
        body.read_at(offset, &mut buf).context(IoSnafu {
            what: "read",
            path: format!("the upload's body at {offset}"),
        })?;
        Ok(Bytes::from(buf))
    })
    .await
    .context(TaskSnafu)?
}

/// Checks the bytes sent against the object's name. An assigned name says nothing of them, so
/// they are not hashed.
struct Named {
    name: ObjectName,
    hasher: Option<Sha256>,
}

impl Named {
    fn new(name: ObjectName) -> Self {
        let hasher = matches!(name, ObjectName::Content(_)).then(Sha256::new);
        Named { name, hasher }
    }

    fn hashes(&self) -> bool {
        self.hasher.is_some()
    }

    fn update(&mut self, bytes: &[u8]) {
        if let Some(hasher) = &mut self.hasher {
            hasher.update(bytes);
        }
    }

    fn check(self) -> Result<()> {
        let (ObjectName::Content(expected), Some(hasher)) = (self.name, self.hasher) else {
            return Ok(());
        };
        let digest: [u8; 32] = hasher.finalize().into();
        if expected.as_bytes() == &digest {
            return Ok(());
        }
        IntegritySnafu {
            reason: format!(
                "the bytes of {} hash to sha256:{}",
                self.name,
                hex::encode(digest)
            ),
        }
        .fail()
    }
}

#[cfg(test)]
#[path = "upload.test.rs"]
mod tests;
