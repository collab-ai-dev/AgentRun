//! One object whole from one named peer, into the directory that keeps it.
//!
//! - **One writer.** The object's staged file is claimed as a fill claims it (`crate::staging`), so
//!   a fill, a round's fetch and an import never write into one file at once. What an ended writer
//!   left whole is taken up again, whoever it was.
//! - **Extents in parallel, bytes in order.** At most [`EXTENTS_AT_ONCE`] extents of an object are
//!   asked for at once, and at most [`REQUESTS_AT_ONCE`] of all objects of one gathering. A
//!   blocking thread hashes and writes them in the object's order.
//! - **A fault costs one extent.** An exchange that failed is made again on another connection, a
//!   few times and never past the deadline; the extents before it stay.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_remote_reads::{CHUNK, PeerEndpoint, RequestClass, RequestScheduler};
use bytes::Bytes;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::client::{PeerClient, PeerFailure};
use super::import::PEER_EXTENT;
use super::wire::{RangePriority, RangeRead, version};
use crate::error::{RemoteError, Result};
use crate::metrics::METRICS;
use crate::records::peer::SizedDigest;
use crate::staging::{PublishError, STAGING_DIR, Staging};

/// Extents of one object asked for at once.
pub const EXTENTS_AT_ONCE: usize = 4;
/// Requests of one import or peer fetch at once: what a provider grants a node at the least.
pub const REQUESTS_AT_ONCE: usize = 8;
/// Times an exchange with a peer that failed is made again where no other holder is left to ask.
pub const TRIES_AGAIN: u32 = 4;
/// Times it is made again where another holder is left.
pub const TRIES_AGAIN_OF_MANY: u32 = 2;

/// The pause before the first repeat of a read, doubled for each later one.
const PAUSE: Duration = Duration::from_millis(50);
/// The longest pause between two repeats.
const PAUSE_MOST: Duration = Duration::from_millis(500);
/// The pause of a fetch whose object another writer of this node has claimed.
const CLAIM_PAUSE: Duration = Duration::from_millis(50);

/// How long a read is repeated.
#[derive(Clone, Copy, Debug)]
pub(super) struct Patience {
    /// A busy answer is waited out until here; an instant already past waits out none.
    pub(super) busy_until: Instant,
    /// Times a failed exchange is made again.
    pub(super) again: u32,
    /// No repeat starts at or after this.
    pub(super) until: Instant,
}

impl Patience {
    /// The patience of a read that has one holder to ask.
    pub(super) fn of_the_only_holder(until: Instant) -> Self {
        Patience {
            busy_until: until,
            again: TRIES_AGAIN,
            until,
        }
    }
}

/// Runs `read` again while the peer answers busy (its view of the members trails the cell, or
/// its share for this node is spent) and while the exchange fails or the peer refuses what it may
/// serve later, as `patience` says. Any other answer is the read's. A read that was repeated logs
/// once, with how often.
pub(super) async fn asked<T, F, Fut>(
    patience: Patience,
    what: &str,
    mut read: F,
) -> std::result::Result<T, PeerFailure>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = std::result::Result<T, PeerFailure>>,
{
    let started = Instant::now();
    let (mut pause, mut busy, mut failed) = (PAUSE, 0u32, 0u32);
    loop {
        let answer = read().await;
        let next = Instant::now() + pause;
        let repeats = match &answer {
            Ok(_) => false,
            Err(PeerFailure::Busy { .. }) => {
                busy += 1;
                next < patience.busy_until.min(patience.until)
            }
            Err(
                PeerFailure::Transport(_)
                | PeerFailure::Refused {
                    retryable: true, ..
                },
            ) => {
                failed += 1;
                failed <= patience.again && next < patience.until
            }
            Err(PeerFailure::Refused { .. } | PeerFailure::NotHeld) => false,
        };
        if repeats {
            METRICS.peer_reads_repeated_total.inc();
            if let Err(PeerFailure::Transport(reason) | PeerFailure::Refused { reason, .. }) =
                &answer
            {
                tracing::debug!(what, failed, reason, "a peer is asked again");
            }
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(PAUSE_MOST);
            continue;
        }
        if busy + failed > 0 {
            tracing::info!(
                what,
                busy,
                failed,
                waited_ms = started.elapsed().as_millis(),
                answered = answer.is_ok(),
                "a peer was asked more than once"
            );
        }
        return answer;
    }
}

/// Where a gathering reads and how its requests wait.
#[derive(Clone, Debug)]
pub(super) struct Reads {
    pub(super) client: Arc<PeerClient>,
    pub(super) peer: PeerEndpoint,
    pub(super) scheduler: RequestScheduler,
    pub(super) class: RequestClass,
    /// The requester among those of its class: requesters of one class take turns.
    pub(super) key: u64,
    /// The gathering's requests at once.
    pub(super) places: Arc<Semaphore>,
    pub(super) patience: Patience,
}

impl Reads {
    /// `length` bytes of `object` from `offset`.
    async fn extent(
        &self,
        object: SizedDigest,
        offset: u64,
        length: u64,
    ) -> std::result::Result<Bytes, PeerFailure> {
        let until = self.patience.until;
        let first = offset / CHUNK;
        let read = || RangeRead {
            version: version(),
            request_id: PeerClient::request_id(),
            artifact_id: String::new(),
            manifest_digest: vec![0; 32],
            blob: String::new(),
            object: object.digest.to_string(),
            object_size: object.size,
            first_chunk: first,
            chunk_count: (offset + length).div_ceil(CHUNK) - first,
            offset,
            length,
            tenant_id: String::new(),
            ends: Some(self.client.ends(&self.peer)),
            max_returned_bytes: length,
            deadline_ms: u64::try_from(until.saturating_duration_since(Instant::now()).as_millis())
                .unwrap_or(u64::MAX),
            priority: RangePriority::Foreground as i32,
        };
        // A pause holds no place, neither of the gathering nor among the node's requests.
        asked(self.patience, "an object", || async {
            let turn = async {
                let place = self.places.acquire().await;
                let turn = self.scheduler.acquire(self.class, self.key, false, false);
                (place, turn.await)
            };
            let _turn = tokio::time::timeout_at(until, turn)
                .await
                .map_err(|_| PeerFailure::Transport("no place before the deadline".into()))?;
            self.client.range(&self.peer, read(), until).await
        })
        .await
    }
}

/// Where a fetched object is written, and where it is kept.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub(super) staging: PathBuf,
    pub(super) target: PathBuf,
}

impl Place {
    /// The place of `object` in the store directory `dir`.
    pub(super) fn in_store(dir: &Path, object: &SizedDigest) -> Place {
        let name = ObjectName::Content(object.digest).to_string();
        Place {
            staging: dir.join(STAGING_DIR).join(&name),
            target: dir.join(name),
        }
    }

    fn holds(&self, size: u64) -> bool {
        std::fs::metadata(&self.target).is_ok_and(|held| held.is_file() && held.len() == size)
    }

    fn claim(&self, size: u64) -> std::io::Result<Claimed> {
        if self.holds(size) {
            return Ok(Claimed::Held);
        }
        let Some(staging) = Staging::claim(&self.staging, size, true)? else {
            return Ok(Claimed::Elsewhere);
        };
        // Its last writer may have given it its name between the look and the claim.
        if self.holds(size) {
            staging.discard();
            return Ok(Claimed::Held);
        }
        Ok(Claimed::Ours(Box::new(staging)))
    }
}

enum Claimed {
    /// The object is whole at its target.
    Held,
    /// Another writer of this node writes it.
    Elsewhere,
    Ours(Box<Staging>),
}

/// How a fetch ended that did not fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fetched {
    /// The object is whole at its target; so many of its bytes came from the peer now.
    Whole(u64),
    /// Another writer has it, and the fetch was asked not to wait for that one.
    Elsewhere,
}

/// Brings `object` to `place`. Where another writer of this node has it, waits for that one until
/// the reads' deadline if `waits`.
pub(super) async fn fetch_object(
    reads: &Reads,
    object: SizedDigest,
    place: &Place,
    waits: bool,
) -> Result<Fetched> {
    let mut fetched = 0;
    loop {
        let claim = place.clone();
        let claimed = blocking(move || claim.claim(object.size)).await?;
        let staging = match claimed {
            Claimed::Held => return Ok(Fetched::Whole(fetched)),
            Claimed::Ours(staging) => staging,
            Claimed::Elsewhere if !waits => return Ok(Fetched::Elsewhere),
            Claimed::Elsewhere => {
                if Instant::now() + CLAIM_PAUSE >= reads.patience.until {
                    return Err(RemoteError::refused(
                        format!("another writer of {} did not end", object.digest),
                        true,
                    ));
                }
                tokio::time::sleep(CLAIM_PAUSE).await;
                continue;
            }
        };
        let resumed = staging.whole > 0;
        let staging = transfer(reads, object, staging, &mut fetched).await?;
        let target = place.target.clone();
        let published = tokio::task::spawn_blocking(move || {
            staging.publish(&target, &ObjectName::Content(object.digest))
        })
        .await
        .map_err(|error| RemoteError::refused(error.to_string(), true))?;
        match published {
            Ok(()) => return Ok(Fetched::Whole(fetched)),
            Err(PublishError::Io(error)) => {
                return Err(RemoteError::refused(error.to_string(), true));
            }
            // The bytes an ended writer left may be the bad ones: the file is gone, and the object
            // is asked for once more from its start.
            Err(PublishError::Digest) if resumed => {
                tracing::warn!(object = %object.digest, "a resumed object did not hash to its digest");
            }
            Err(PublishError::Digest) => {
                return Err(RemoteError::refused(
                    format!(
                        "{} from the peer does not hash to its digest",
                        object.digest
                    ),
                    false,
                ));
            }
        }
    }
}

/// Reads what `staging` lacks of `object` from the peer into it, adding to `fetched`. A read that
/// fails for good leaves the staged bytes before it for the next writer.
async fn transfer(
    reads: &Reads,
    object: SizedDigest,
    mut staging: Box<Staging>,
    fetched: &mut u64,
) -> Result<Box<Staging>> {
    let mut next = staging.whole;
    let mut asked = JoinSet::new();
    let mut landed: BTreeMap<u64, Bytes> = BTreeMap::new();
    loop {
        while next < object.size && asked.len() + landed.len() < EXTENTS_AT_ONCE {
            let (offset, length) = (next, (object.size - next).min(PEER_EXTENT));
            let reads = reads.clone();
            asked.spawn(async move {
                let bytes = reads.extent(object, offset, length).await?;
                Ok::<_, PeerFailure>((offset, bytes))
            });
            next += length;
        }
        if let Some(bytes) = landed.remove(&staging.whole) {
            *fetched += bytes.len() as u64;
            staging = blocking(move || {
                staging.append(&bytes)?;
                Ok(staging)
            })
            .await?;
            continue;
        }
        match asked.join_next().await {
            None => return Ok(staging),
            Some(Ok(Ok((offset, bytes)))) => {
                landed.insert(offset, bytes);
            }
            Some(Ok(Err(failure))) => return Err(failure.into()),
            Some(Err(error)) => return Err(RemoteError::refused(error.to_string(), true)),
        }
    }
}

/// Runs `work` on a blocking thread; its failure may pass.
pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| RemoteError::refused(error.to_string(), true))?
        .map_err(|error| RemoteError::refused(error.to_string(), true))
}

#[cfg(test)]
#[path = "objects.test.rs"]
mod tests;
