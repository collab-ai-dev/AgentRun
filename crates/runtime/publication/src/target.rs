//! What `send` stores into, and asks about: the node's durable origin and the cell's record of
//! present copies.

use std::fs::File;
use std::future::Future;
use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_error::BoxError;
use agentrun_identity::CopyId;
use agentrun_origin::{
    NoPermits, OpenUpload, Origin, OriginError, PartPermits, PhysicalCopy, PutOutcome, RootCopy,
    Upload, UploadOutcome, UploadReport,
};
use bytes::Bytes;

use crate::stop::Stop;

/// The most names one lookup of present copies carries.
pub const PRESENT_BATCH: usize = 4096;

/// The durable origin a publication stores into.
pub trait PublicationOrigin: Send + Sync + 'static {
    /// The origin's ID.
    fn id(&self) -> &str;

    /// Whether there is an origin to send to; a send that finds none reads nothing.
    fn configured(&self) -> agentrun_origin::Result<()> {
        Ok(())
    }

    /// Stores `body` (`size` bytes) as the new physical copy `copy`, resuming the multipart
    /// upload `resume` where one is given. A stat first, unless the copy was `minted` for this
    /// attempt: an equal size answers present. Once `stop` is raised the transfer ends, and its
    /// error names the upload that it left open.
    fn store_copy(
        &self,
        copy: PhysicalCopy,
        size: u64,
        resume: Option<OpenUpload>,
        body: Arc<File>,
        stop: Stop,
        minted: bool,
    ) -> impl Future<Output = agentrun_origin::Result<UploadReport>> + Send;

    /// Stores the root `bytes` as the copy `root`; a copy already stored answers present, and one
    /// `minted` for this attempt is not asked for first.
    fn store_root(
        &self,
        root: RootCopy,
        bytes: Bytes,
        minted: bool,
    ) -> impl Future<Output = agentrun_origin::Result<UploadOutcome>> + Send;

    /// Gives up the open upload `upload` of `key`; an upload already gone answers success.
    fn abort_upload(
        &self,
        key: &str,
        upload: &str,
    ) -> impl Future<Output = agentrun_origin::Result<()>> + Send;
}

/// The target of a node with no durable origin. What a handoff encodes and lays out for the node's
/// peers needs none; a send to the origin is refused, and waits for a configuration that names one.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoOrigin;

impl NoOrigin {
    fn refused<T>() -> agentrun_origin::Result<T> {
        Err(OriginError::Config {
            reason: "this node has no durable origin".to_owned(),
            location: snafu::location!(),
        })
    }
}

impl PublicationOrigin for NoOrigin {
    fn id(&self) -> &'static str {
        ""
    }

    fn configured(&self) -> agentrun_origin::Result<()> {
        NoOrigin::refused()
    }

    async fn store_copy(
        &self,
        _copy: PhysicalCopy,
        _size: u64,
        _resume: Option<OpenUpload>,
        _body: Arc<File>,
        _stop: Stop,
        _minted: bool,
    ) -> agentrun_origin::Result<UploadReport> {
        NoOrigin::refused()
    }

    async fn store_root(
        &self,
        _root: RootCopy,
        _bytes: Bytes,
        _minted: bool,
    ) -> agentrun_origin::Result<UploadOutcome> {
        NoOrigin::refused()
    }

    async fn abort_upload(&self, _key: &str, _upload: &str) -> agentrun_origin::Result<()> {
        NoOrigin::refused()
    }
}

/// The cell's record of which object names have a `present` copy on an origin.
pub trait CopyRegistry: Send + Sync + 'static {
    /// The present copy of each of `names` (at most [`PRESENT_BATCH`]) on the origin
    /// `origin`, in order, or none.
    fn present(
        &self,
        origin: &str,
        names: &[ObjectName],
    ) -> impl Future<Output = Result<Vec<Option<CopyId>>, BoxError>> + Send;
}

impl<T: CopyRegistry> CopyRegistry for Arc<T> {
    fn present(
        &self,
        origin: &str,
        names: &[ObjectName],
    ) -> impl Future<Output = Result<Vec<Option<CopyId>>, BoxError>> + Send {
        (**self).present(origin, names)
    }
}

/// A node's durable origin as a publication's target; each part takes a place from `permits`
/// (the remote scheduler's Publish class).
#[derive(Debug)]
pub struct OriginTarget<P = NoPermits> {
    origin: Origin,
    permits: Arc<P>,
}

impl OriginTarget<NoPermits> {
    /// The target of `origin`, its parts bounded by the origin's settings alone.
    pub fn new(origin: Origin) -> Self {
        OriginTarget::with_permits(origin, Arc::new(NoPermits))
    }
}

impl<P: PartPermits> OriginTarget<P> {
    /// The target of `origin`, each part taking a place from `permits`.
    pub fn with_permits(origin: Origin, permits: Arc<P>) -> Self {
        OriginTarget { origin, permits }
    }

    /// The origin.
    pub fn origin(&self) -> &Origin {
        &self.origin
    }
}

impl<P: PartPermits> PublicationOrigin for OriginTarget<P> {
    fn id(&self) -> &str {
        self.origin.id()
    }

    async fn store_copy(
        &self,
        copy: PhysicalCopy,
        size: u64,
        resume: Option<OpenUpload>,
        body: Arc<File>,
        stop: Stop,
        minted: bool,
    ) -> agentrun_origin::Result<UploadReport> {
        Upload {
            origin: &self.origin,
            copy,
            size,
            resume,
            minted,
        }
        .send_until(body, Arc::clone(&self.permits), stop.stopped())
        .await
    }

    async fn store_root(
        &self,
        root: RootCopy,
        bytes: Bytes,
        minted: bool,
    ) -> agentrun_origin::Result<UploadOutcome> {
        let key = root.key();
        if !minted && let Some(meta) = self.origin.head(&key).await? {
            if meta.size == bytes.len() as u64 {
                return Ok(UploadOutcome::AlreadyPresent);
            }
            return Err(OriginError::Integrity {
                reason: format!(
                    "{key} is stored at {} bytes, not {}",
                    meta.size,
                    bytes.len()
                ),
                location: snafu::location!(),
            });
        }
        match self.origin.put(&key, bytes).await? {
            PutOutcome::Stored => Ok(UploadOutcome::Stored),
            PutOutcome::AlreadyPresent => Ok(UploadOutcome::AlreadyPresent),
        }
    }

    async fn abort_upload(&self, key: &str, upload: &str) -> agentrun_origin::Result<()> {
        self.origin.abort_upload(key, upload).await
    }
}
