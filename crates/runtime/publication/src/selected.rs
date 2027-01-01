//! The selected result: one immutable result committed first, every projection installed from
//! it.
//!
//! The node has two stores that commit separately: the sandbox's shard and the node database.
//! An encode that wrote its chain to one and failed before the other, retried with new assigned
//! names, would leave one checkpoint under two chains. So the encode commits one selected
//! result first, and installs every other place that names the chain from it:
//!
//! 1. Encode the generation's objects under fresh assigned names; nothing names them yet.
//! 2. Select: a `pending` row takes the result and becomes `selected`; a row already `selected`
//!    makes this encode adopt that result (its own objects stay unnamed for the orphan sweep); a
//!    row gone means the checkpoint ended: nothing is written.
//! 3. Install the artifact projection: set where empty, leave where equal, repair where another
//!    chain stands (counted, both digests logged).
//! 4. Install the sandbox projection likewise where the sandbox is still paused at the
//!    checkpoint; where it moved on, nothing.
//! 5. Finish: the row is `installed` and removed.
//!
//! Every step is idempotent and starts from the row; a row found `selected` is installed and
//! never encoded again. The caller runs this under one singleflight keyed by the artifact.

use std::future::Future;

use agentrun_artifact_format::{Frozen, MemoryChainDocument};
use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, ChainIdentity};
use snafu::ResultExt;

use crate::error::{EncodeStoreSnafu, Result, refused};
use crate::metrics::ENCODE_METRICS;
use crate::store::StoredObject;

/// Where a pending encode stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EncodeState {
    /// No result is selected yet.
    Pending,
    /// A result is selected; projections may not name it yet.
    Selected,
    /// Every projection names the selected result.
    Installed,
}

/// Who owns a pending encode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EncodeOwner {
    /// A pause: the row ends with the paused state.
    Pause,
    /// A fork source: the row ends with its artifact.
    ForkSource,
}

/// One chain selected for a checkpoint: its document and the objects it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedResult {
    /// The chain document.
    pub document: Frozen<MemoryChainDocument>,
    /// The objects it names.
    pub objects: Vec<StoredObject>,
}

impl SelectedResult {
    /// The chain's identity.
    pub fn identity(&self) -> ChainIdentity {
        self.document.identity()
    }
}

/// A checkpoint's pending encode, as the node database keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingEncode {
    /// The checkpoint.
    pub artifact_id: ArtifactId,
    /// Who owns the row.
    pub owner: EncodeOwner,
    /// Where it stands.
    pub state: EncodeState,
    /// The selected result, once there is one.
    pub selected: Option<SelectedResult>,
}

/// What a select found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// The row took this encode's result.
    Selected,
    /// The row held another result: this encode adopts it.
    Adopted(Box<SelectedResult>),
    /// The row is gone: the checkpoint ended.
    Gone,
}

/// What an install found in a projection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    /// It was empty and now names the result.
    Installed,
    /// It named the result already.
    Equal,
    /// It named another chain and was overwritten.
    Repaired {
        /// The chain it named.
        previous: ChainIdentity,
    },
    /// The sandbox moved on from the checkpoint: nothing was written.
    Moved,
    /// Another call holds the sandbox: nothing was written, and a later settle asks again.
    Busy,
}

/// The node's stores as the selected result reaches them; each call is one transaction.
pub trait EncodeStores: Send + Sync {
    /// The checkpoint's pending encode row.
    fn pending(
        &self,
        artifact: ArtifactId,
    ) -> impl Future<Output = Result<Option<PendingEncode>, BoxError>> + Send;

    /// Step 2: selects `result` where the row is `pending`.
    fn select(
        &self,
        artifact: ArtifactId,
        result: &SelectedResult,
    ) -> impl Future<Output = Result<Selection, BoxError>> + Send;

    /// Step 3: installs `result` in the artifact row.
    fn install_artifact(
        &self,
        artifact: ArtifactId,
        result: &SelectedResult,
    ) -> impl Future<Output = Result<Projection, BoxError>> + Send;

    /// Step 4: installs `result` in the sandbox row, under the shard's writer.
    fn install_sandbox(
        &self,
        artifact: ArtifactId,
        result: &SelectedResult,
    ) -> impl Future<Output = Result<Projection, BoxError>> + Send;

    /// Step 5: marks the row `installed` and removes it.
    fn finish(&self, artifact: ArtifactId) -> impl Future<Output = Result<(), BoxError>> + Send;
}

/// How a settle ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    /// Every projection names `result`.
    Installed {
        /// The selected result.
        result: Box<SelectedResult>,
        /// Whether this call encoded it (false: adopted or already selected).
        encoded: bool,
        /// Projections repaired from it.
        repairs: u32,
    },
    /// The artifact row names `result`; the sandbox was in another call's hands. The row stays
    /// `selected`, and a later settle finishes it.
    Selected {
        /// The selected result.
        result: Box<SelectedResult>,
        /// Whether this call encoded it.
        encoded: bool,
    },
    /// No row: the checkpoint ended, or an earlier call finished; the artifact row is the truth.
    Gone,
}

/// Runs the encode of `artifact` from its row: encodes with `encoder` only where the row is
/// `pending`, selects, installs both projections and finishes.
pub async fn settle<S, E, Fut>(stores: &S, artifact: ArtifactId, encoder: E) -> Result<Settled>
where
    S: EncodeStores,
    E: FnOnce() -> Fut,
    Fut: Future<Output = Result<SelectedResult>>,
{
    let Some(row) = stores.pending(artifact).await.context(EncodeStoreSnafu)? else {
        return Ok(Settled::Gone);
    };
    let (result, encoded) = match row.state {
        EncodeState::Pending => {
            let ours = match encoder().await {
                Ok(ours) => ours,
                Err(error) => {
                    ENCODE_METRICS.failed_total.inc();
                    return Err(error);
                }
            };
            match stores
                .select(artifact, &ours)
                .await
                .context(EncodeStoreSnafu)?
            {
                Selection::Selected => {
                    ENCODE_METRICS.total.inc();
                    (ours, true)
                }
                Selection::Adopted(theirs) => {
                    tracing::info!(
                        %artifact,
                        ours = %ours.identity(),
                        selected = %theirs.identity(),
                        "an encode lost its select and adopts the selected result"
                    );
                    (*theirs, false)
                }
                Selection::Gone => return Ok(Settled::Gone),
            }
        }
        EncodeState::Selected | EncodeState::Installed => match row.selected {
            Some(selected) => (selected, false),
            None => {
                return refused(format!(
                    "a selected encode row of {artifact} with no result"
                ));
            }
        },
    };
    let mut repairs = 0u32;
    let artifact_projection = stores
        .install_artifact(artifact, &result)
        .await
        .context(EncodeStoreSnafu)?;
    repairs += repaired(artifact, "artifact", artifact_projection, &result);
    let sandbox_projection = stores
        .install_sandbox(artifact, &result)
        .await
        .context(EncodeStoreSnafu)?;
    repairs += repaired(artifact, "sandbox", sandbox_projection, &result);
    if sandbox_projection == Projection::Busy {
        return Ok(Settled::Selected {
            result: Box::new(result),
            encoded,
        });
    }
    stores.finish(artifact).await.context(EncodeStoreSnafu)?;
    Ok(Settled::Installed {
        result: Box::new(result),
        encoded,
        repairs,
    })
}

fn repaired(
    artifact: ArtifactId,
    what: &str,
    projection: Projection,
    result: &SelectedResult,
) -> u32 {
    match projection {
        Projection::Repaired { previous } => {
            ENCODE_METRICS.repairs_total.inc();
            tracing::warn!(
                %artifact,
                projection = what,
                previous = %previous,
                selected = %result.identity(),
                "a projection named another chain and was repaired from the selected result"
            );
            1
        }
        Projection::Installed | Projection::Equal | Projection::Moved | Projection::Busy => 0,
    }
}

#[cfg(test)]
#[path = "selected.test.rs"]
mod tests;
