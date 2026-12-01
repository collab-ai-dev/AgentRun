//! Readiness: bytes in the origin and the registry's readiness are separate facts.
//!
//! The `ready` request carries the manifest, its digest, the root's location and the list of
//! copies the publication stored or reused. The list must be complete before it is sent: it
//! names every blob of the manifest and the document of every chain. One call carries at most
//! 4,096 copies; a longer list is indexed first, in batches, under the artifact, and the ready
//! call names the index. A lost answer is asked again: the store answers by the artifact.

use std::collections::BTreeSet;
use std::future::Future;
use std::time::Duration;

use agentrun_artifact_format::{Frozen, Manifest, ObjectName};
use agentrun_error::{BoxError, ErrorExt};
use agentrun_identity::{ArtifactId, ChainIdentity, ContentDigest, ObjectDigest};
use agentrun_origin::DurableLocation;
use snafu::{IntoError, ResultExt};

use crate::error::{FormatSnafu, OriginSnafu, ReadinessSnafu, Result, VerifySnafu, refused};
use crate::record::{EncodedContent, SentCopy};

/// The most copies one call carries.
pub const READY_BATCH: usize = 4096;

/// The ready transition of one artifact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadyRequest {
    /// The artifact.
    pub artifact_id: ArtifactId,
    /// The content manifest.
    pub manifest: Frozen<Manifest>,
    /// The root's durable location.
    pub location: DurableLocation,
    /// The chains the root names.
    pub chains: Vec<ChainIdentity>,
    /// Every copy the root binds, sorted by name.
    pub copies: Vec<SentCopy>,
}

impl ReadyRequest {
    /// The request of `artifact`'s publication from what `encode` and `send` answered; refuses
    /// a list that is short or names a name twice.
    pub fn new(
        artifact_id: ArtifactId,
        content: &EncodedContent,
        location: &str,
        mut copies: Vec<SentCopy>,
    ) -> Result<Self> {
        let manifest = Manifest::decode(content.manifest.as_bytes()).context(FormatSnafu {
            what: "the encoded manifest",
        })?;
        if manifest.digest() != content.manifest_digest {
            return VerifySnafu {
                what: "the encoded manifest's digest",
            }
            .fail();
        }
        if manifest.artifact_id != artifact_id {
            return refused(format!(
                "a manifest of {}, not of {artifact_id}",
                manifest.artifact_id
            ));
        }
        let location = DurableLocation::parse(location).context(OriginSnafu {
            what: "the root's location",
        })?;
        copies.sort_by_key(|a| a.name);
        if copies.windows(2).any(|pair| pair[0].name == pair[1].name) {
            return refused("a copy list that names an object twice");
        }
        let chains: Vec<ChainIdentity> = [content.memory_chain, content.rootfs_chain]
            .into_iter()
            .flatten()
            .collect();
        let named: BTreeSet<ObjectName> = copies.iter().map(|c| c.name).collect();
        let needed = manifest
            .blobs
            .iter()
            .map(|b| ObjectName::Content(b.digest))
            .chain(
                chains
                    .iter()
                    .map(|c| ObjectName::Content(ObjectDigest::from_bytes(*c.as_bytes()))),
            );
        for name in needed {
            if !named.contains(&name) {
                return refused(format!("a copy list without {name}"));
            }
        }
        Ok(ReadyRequest {
            artifact_id,
            manifest,
            location,
            chains,
            copies,
        })
    }

    /// The manifest's content digest.
    pub fn manifest_digest(&self) -> ContentDigest {
        self.manifest.digest()
    }

    /// Whether the copies go first to an index under the artifact.
    pub fn indexed(&self) -> bool {
        self.copies.len() > READY_BATCH
    }

    /// The batches the index takes, in order.
    pub fn index_batches(&self) -> impl Iterator<Item = &[SentCopy]> {
        self.copies.chunks(READY_BATCH)
    }
}

/// What the store answers a ready call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadyAnswer {
    /// The artifact is `ready` with its copies (also the answer to a call asked again).
    Ready,
    /// These reused copies were condemned since the lookup: the node stores new ones and asks
    /// again.
    Condemned(Vec<ObjectName>),
}

/// The control store's side of readiness.
pub trait Readiness: Send + Sync {
    /// Indexes `batch` of the artifact's copies.
    fn index(
        &self,
        artifact: ArtifactId,
        batch: &[SentCopy],
    ) -> impl Future<Output = Result<(), BoxError>> + Send;

    /// The ready transition: one transaction of the store. With `indexed`, the copies are the
    /// artifact's index.
    fn ready(
        &self,
        request: &ReadyRequest,
        indexed: bool,
    ) -> impl Future<Output = Result<ReadyAnswer, BoxError>> + Send;
}

/// Asks the store to move `request`'s artifact to `ready`: the index first where the list is
/// long, then the ready call. A retryable failure (a lost answer among them) is asked again up
/// to `attempts` times, `pause` apart.
pub async fn commit_ready<T: Readiness>(
    readiness: &T,
    request: &ReadyRequest,
    attempts: u32,
    pause: Duration,
) -> Result<ReadyAnswer> {
    let indexed = request.indexed();
    if indexed {
        for batch in request.index_batches() {
            again(attempts, pause, || {
                readiness.index(request.artifact_id, batch)
            })
            .await?;
        }
    }
    again(attempts, pause, || readiness.ready(request, indexed)).await
}

async fn again<T, F, Fut>(attempts: u32, pause: Duration, mut call: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, BoxError>>,
{
    let mut tried = 0u32;
    loop {
        tried += 1;
        match call().await {
            Ok(answer) => return Ok(answer),
            Err(error) if error.is_retryable() && tried < attempts.max(1) => {
                tracing::debug!(%error, tried, "a readiness call is asked again");
                tokio::time::sleep(pause).await;
            }
            Err(error) => return Err(ReadinessSnafu.into_error(error)),
        }
    }
}

#[cfg(test)]
#[path = "ready.test.rs"]
mod tests;
